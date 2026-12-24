//! 本机设备级设置的读写（始终存于主库 `taskreminder.db`，不受云端账号业务库切换影响）。

use std::collections::BTreeMap;

use super::*;
use crate::cloud::ChatPreferences;
use crate::models::LocalApiConfig;
use crate::windows::family_sticky::FamilyStickies;
use crate::windows::standalone::StandaloneState;

pub(super) fn normalize_sticky_note_opacity(opacity: Option<f64>) -> f64 {
    let value = opacity.filter(|v| v.is_finite()).unwrap_or(1.0);
    value.clamp(0.3, 1.0)
}

pub(super) fn normalize_window_opacity(opacity: Option<f64>) -> f64 {
    let value = opacity.filter(|v| v.is_finite()).unwrap_or(1.0);
    value.clamp(0.3, 1.0)
}

impl DbManager {
    /// 待办清单便签的窗口状态（本机设置）。
    pub fn todo_sticky_state(&self) -> Result<TodoStickyState, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<String> = conn
            .query_row(
                "SELECT todo_sticky_state FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(TodoStickyState::parse(value.as_deref().unwrap_or("")))
    }

    /// 读取、修改并保存待办清单便签的窗口状态，返回修改后的状态。
    pub fn update_todo_sticky_state(
        &self,
        change: impl FnOnce(&mut TodoStickyState),
    ) -> Result<TodoStickyState, AppError> {
        let mut state = self.todo_sticky_state()?;
        change(&mut state);
        let json = serde_json::to_string(&state)
            .map_err(|e| AppError::System(format!("保存待办清单便签状态失败: {}", e)))?;
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET todo_sticky_state = ? WHERE id = 1",
            [json],
        )?;
        Ok(state)
    }

    /// 各独立窗口的锚定、位置与大小（v3.2.21，本机设置），键为窗口标签。读不懂的内容按没有保存过处理。
    pub fn standalone_windows(&self) -> Result<BTreeMap<String, StandaloneState>, AppError> {
        let value = self.settings_text("standalone_windows")?;
        Ok(serde_json::from_str(&value).unwrap_or_default())
    }

    /// 读取、修改并保存一个独立窗口的状态，返回修改后的状态。
    pub fn update_standalone_window(
        &self,
        label: &str,
        change: impl FnOnce(&mut StandaloneState),
    ) -> Result<StandaloneState, AppError> {
        let mut all = self.standalone_windows()?;
        let state = all.entry(label.to_string()).or_default();
        let before = *state;
        change(state);
        let after = *state;
        if after != before {
            self.save_settings_json("standalone_windows", &all)?;
        }
        Ok(after)
    }

    /// 关闭了家庭日历提醒的家庭（v3.2.27，本机设置）。
    pub fn family_muted(&self) -> Result<std::collections::BTreeSet<String>, AppError> {
        let value = self.settings_text("family_muted")?;
        Ok(serde_json::from_str(&value).unwrap_or_default())
    }

    pub fn save_family_muted(
        &self,
        spaces: &std::collections::BTreeSet<String>,
    ) -> Result<(), AppError> {
        self.save_settings_json("family_muted", spaces)
    }

    /// 某个账号的家庭便签（v3.2.27，本机设置），键为内容 ID。
    pub fn family_stickies(&self, user_id: &str) -> Result<FamilyStickies, AppError> {
        Ok(self
            .all_family_stickies()?
            .remove(user_id)
            .unwrap_or_default())
    }

    fn all_family_stickies(&self) -> Result<BTreeMap<String, FamilyStickies>, AppError> {
        let value = self.settings_text("family_stickies")?;
        Ok(serde_json::from_str(&value).unwrap_or_default())
    }

    /// 读取、修改并保存一个账号的家庭便签，返回修改后的结果；没有变化时不写。
    pub fn update_family_stickies(
        &self,
        user_id: &str,
        change: impl FnOnce(&mut FamilyStickies),
    ) -> Result<FamilyStickies, AppError> {
        // 窗口事件与命令在不同线程里读改写同一列。
        static WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WRITE.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.all_family_stickies()?;
        let mut stickies = all.remove(user_id).unwrap_or_default();
        let before = stickies.clone();
        change(&mut stickies);
        if stickies != before {
            if !stickies.is_empty() {
                all.insert(user_id.to_string(), stickies.clone());
            }
            self.save_settings_json("family_stickies", &all)?;
        }
        Ok(stickies)
    }

    fn settings_text(&self, column: &str) -> Result<String, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<String> = conn
            .query_row(
                &format!("SELECT {} FROM settings WHERE id = 1", column),
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(value.unwrap_or_default())
    }

    fn save_settings_json<T: serde::Serialize>(
        &self,
        column: &str,
        value: &T,
    ) -> Result<(), AppError> {
        let json = serde_json::to_string(value)
            .map_err(|e| AppError::System(format!("保存设置失败: {}", e)))?;
        let conn = self.get_settings_conn()?;
        conn.execute(
            &format!("UPDATE settings SET {} = ? WHERE id = 1", column),
            [json],
        )?;
        Ok(())
    }

    /// 番茄钟偏好（v3.2.2，本机设置）。
    pub fn focus_prefs(&self) -> Result<crate::focus::FocusPrefs, AppError> {
        Ok(crate::focus::FocusPrefs::parse(
            &self.settings_text("focus_prefs")?,
        ))
    }

    pub fn save_focus_prefs(&self, prefs: &crate::focus::FocusPrefs) -> Result<(), AppError> {
        self.save_settings_json("focus_prefs", prefs)
    }

    /// 进行中的计时（v3.2.2，本机设置）。
    pub fn focus_state(&self) -> Result<crate::focus::FocusState, AppError> {
        Ok(crate::focus::FocusState::parse(
            &self.settings_text("focus_state")?,
        ))
    }

    pub fn save_focus_state(&self, state: &crate::focus::FocusState) -> Result<(), AppError> {
        self.save_settings_json("focus_state", state)
    }

    /// 回顾偏好（v3.2.2，本机设置）。
    pub fn review_prefs(&self) -> Result<crate::review::ReviewPrefs, AppError> {
        Ok(crate::review::ReviewPrefs::parse(
            &self.settings_text("review_prefs")?,
        ))
    }

    pub fn save_review_prefs(&self, prefs: &crate::review::ReviewPrefs) -> Result<(), AppError> {
        self.save_settings_json("review_prefs", prefs)
    }

    /// 已看过哪天、哪周的回顾（v3.2.2，本机设置）。
    pub fn review_state(&self) -> Result<crate::review::ReviewState, AppError> {
        Ok(crate::review::ReviewState::parse(
            &self.settings_text("review_state")?,
        ))
    }

    pub fn save_review_state(&self, state: &crate::review::ReviewState) -> Result<(), AppError> {
        self.save_settings_json("review_state", state)
    }

    /// 是否开启便签贴边吸附。
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn sticky_snap_enabled(&self) -> Result<bool, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<i64> = conn
            .query_row(
                "SELECT sticky_snap_enabled FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.unwrap_or(1) == 1)
    }

    /// 是否开启节假日数据在线更新。
    pub fn holiday_auto_update_enabled(&self) -> Result<bool, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<i64> = conn
            .query_row(
                "SELECT holiday_auto_update FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(value.unwrap_or(1) == 1)
    }

    /// 已完成待办的保留天数（0 为永久）。
    pub fn completed_retention_days(&self) -> Result<i64, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<i64> = conn
            .query_row(
                "SELECT completed_retention_days FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(normalize_completed_retention_days(
            value.unwrap_or(DEFAULT_COMPLETED_RETENTION_DAYS),
        ))
    }

    /// 每日自动备份保留的份数。
    pub fn auto_backup_keep(&self) -> Result<i64, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<i64> = conn
            .query_row(
                "SELECT auto_backup_keep FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(normalize_auto_backup_keep(
            value.unwrap_or(DEFAULT_AUTO_BACKUP_KEEP),
        ))
    }

    /// 提醒弹出与再次提醒用到的设置。
    pub fn notification_prefs(&self) -> Result<NotificationPrefs, AppError> {
        let conn = self.get_settings_conn()?;
        let prefs = conn
            .query_row(
                "SELECT sound_enabled, quiet_hours_enabled, quiet_hours_start, quiet_hours_end,
                        notification_theme, attention_effect, attention_until_handled,
                        attention_repeat_minutes, notification_screen, attention_intensity,
                        attention_color, attention_repeat_limit, notification_scale
                 FROM settings WHERE id = 1",
                [],
                |row| {
                    Ok(NotificationPrefs {
                        sound_enabled: row.get::<_, Option<i64>>(0)?.unwrap_or(1) == 1,
                        quiet_hours_enabled: row.get::<_, Option<i64>>(1)?.unwrap_or(0) == 1,
                        quiet_hours_start: quiet_hours::normalize_clock(
                            &row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                            quiet_hours::DEFAULT_START,
                        ),
                        quiet_hours_end: quiet_hours::normalize_clock(
                            &row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                            quiet_hours::DEFAULT_END,
                        ),
                        notification_theme: row
                            .get::<_, Option<String>>(4)?
                            .unwrap_or_else(|| "app".to_string()),
                        attention_effect: attention::normalize_effect(
                            &row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                        ),
                        attention_until_handled: row.get::<_, Option<i64>>(6)?.unwrap_or(0) == 1,
                        attention_repeat_minutes: normalize_attention_repeat_minutes(
                            row.get::<_, Option<i64>>(7)?.unwrap_or(0),
                        ),
                        notification_screen: attention::normalize_screen(
                            &row.get::<_, Option<String>>(8)?.unwrap_or_default(),
                        ),
                        attention_intensity: attention::normalize_intensity(
                            row.get::<_, Option<i64>>(9)?
                                .unwrap_or(attention::INTENSITY_DEFAULT),
                        ),
                        attention_color: attention::normalize_color(
                            &row.get::<_, Option<String>>(10)?.unwrap_or_default(),
                        ),
                        attention_repeat_limit: normalize_attention_repeat_limit(
                            row.get::<_, Option<i64>>(11)?.unwrap_or(0),
                        ),
                        notification_scale: normalize_notification_scale(row.get(12)?),
                    })
                },
            )
            .optional()?;
        Ok(prefs.unwrap_or_default())
    }

    /// 聊天新消息提醒开关；单独读写，避免被整份设置的保存覆盖。
    pub fn chat_preferences(&self) -> Result<ChatPreferences, AppError> {
        let conn = self.get_settings_conn()?;
        let prefs = conn
            .query_row(
                "SELECT chat_notification_enabled, chat_sound_enabled, chat_show_content,
                        chat_open_in_main
                 FROM settings WHERE id = 1",
                [],
                |row| {
                    Ok(ChatPreferences {
                        notification_enabled: row.get(0)?,
                        sound_enabled: row.get(1)?,
                        show_content: row.get(2)?,
                        open_in_main: row.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(prefs.unwrap_or_default())
    }

    pub fn save_chat_preferences(&self, prefs: ChatPreferences) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings
             SET chat_notification_enabled = ?, chat_sound_enabled = ?, chat_show_content = ?,
                 chat_open_in_main = ?
             WHERE id = 1",
            params![
                prefs.notification_enabled,
                prefs.sound_enabled,
                prefs.show_content,
                prefs.open_in_main
            ],
        )?;
        Ok(())
    }

    /// 网络代理模式（v3.2.5，本机设置）：`system` 跟随系统、`none` 不使用代理。
    pub fn network_proxy_mode(&self) -> Result<crate::http::ProxyMode, AppError> {
        let conn = self.get_settings_conn()?;
        let value: Option<String> = conn
            .query_row(
                "SELECT network_proxy_mode FROM settings WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        Ok(crate::http::ProxyMode::parse(
            value.as_deref().unwrap_or(""),
        ))
    }

    pub fn save_network_proxy_mode(&self, mode: crate::http::ProxyMode) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET network_proxy_mode = ? WHERE id = 1",
            params![mode.as_str()],
        )?;
        Ok(())
    }

    pub fn load_settings(&self) -> Result<AppSettings, AppError> {
        let conn = self.get_settings_conn()?;
        let sql = "SELECT auto_start_enabled, sound_enabled, snooze_minutes,
                   sticky_note_enabled, sticky_note_content, sticky_note_width, sticky_note_height,
                   sticky_note_x, sticky_note_y, sticky_note_opacity, window_opacity,
                   webdav_device_id, notification_theme, quick_add_enabled, quick_add_shortcut,
                   quiet_hours_enabled, quiet_hours_start, quiet_hours_end,
                   native_notification_enabled, sticky_toggle_shortcut, secret_storage,
                   sticky_snap_enabled, holiday_auto_update, completed_retention_days,
                   attention_effect, attention_until_handled, attention_repeat_minutes,
                   notification_screen, attention_intensity, attention_color,
                   auto_backup_keep, app_mode, cloud_server_url, cloud_user_id,
                   cloud_username, cloud_nickname, cloud_user_role, cloud_must_change_password,
                   last_merged_account_id, last_merged_username, auto_update_enabled,
                   attention_repeat_limit, main_window_shortcut, chat_shortcut,
                   screenshot_shortcut, notification_scale
                   FROM settings WHERE id = 1";
        let mut stmt = conn.prepare(sql)?;
        let settings = stmt.query_row([], |row| {
            let sticky_note_width = row.get::<_, Option<i64>>(5)?.unwrap_or(360).max(260);
            let sticky_note_height = row.get::<_, Option<i64>>(6)?.unwrap_or(520).max(320);
            let sticky_note_opacity = normalize_sticky_note_opacity(row.get(9)?);
            let window_opacity = normalize_window_opacity(row.get(10)?);
            let device_id: String = row
                .get::<_, Option<String>>(11)?
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let notification_theme: String = row
                .get::<_, Option<String>>(12)?
                .unwrap_or_else(|| "app".to_string());
            let quick_add_shortcut: String = row
                .get::<_, Option<String>>(14)?
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(default_quick_add_shortcut);
            let app_mode = AppMode::parse(&row.get::<_, Option<String>>(31)?.unwrap_or_default());
            Ok(AppSettings {
                auto_start_enabled: row.get::<_, i64>(0)? == 1,
                sound_enabled: row.get::<_, i64>(1)? == 1,
                snooze_minutes: row.get(2)?,
                sticky_note_enabled: row.get::<_, i64>(3)? == 1,
                sticky_note_content: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                sticky_note_width,
                sticky_note_height,
                sticky_note_x: row.get(7)?,
                sticky_note_y: row.get(8)?,
                sticky_note_opacity,
                window_opacity,
                device_id,
                notification_theme,
                quick_add_enabled: row.get::<_, Option<i64>>(13)?.unwrap_or(1) == 1,
                quick_add_shortcut,
                quiet_hours_enabled: row.get::<_, Option<i64>>(15)?.unwrap_or(0) == 1,
                quiet_hours_start: quiet_hours::normalize_clock(
                    &row.get::<_, Option<String>>(16)?.unwrap_or_default(),
                    quiet_hours::DEFAULT_START,
                ),
                quiet_hours_end: quiet_hours::normalize_clock(
                    &row.get::<_, Option<String>>(17)?.unwrap_or_default(),
                    quiet_hours::DEFAULT_END,
                ),
                native_notification_enabled: row.get::<_, Option<i64>>(18)?.unwrap_or(0) == 1,
                sticky_toggle_shortcut: row
                    .get::<_, Option<String>>(19)?
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                secret_storage: row
                    .get::<_, Option<String>>(20)?
                    .unwrap_or_else(|| secrets::STORAGE_DB.to_string()),
                sticky_snap_enabled: row.get::<_, Option<i64>>(21)?.unwrap_or(1) == 1,
                holiday_auto_update: row.get::<_, Option<i64>>(22)?.unwrap_or(1) == 1,
                completed_retention_days: normalize_completed_retention_days(
                    row.get::<_, Option<i64>>(23)?
                        .unwrap_or(DEFAULT_COMPLETED_RETENTION_DAYS),
                ),
                attention_effect: attention::normalize_effect(
                    &row.get::<_, Option<String>>(24)?.unwrap_or_default(),
                ),
                attention_until_handled: row.get::<_, Option<i64>>(25)?.unwrap_or(0) == 1,
                attention_repeat_minutes: normalize_attention_repeat_minutes(
                    row.get::<_, Option<i64>>(26)?.unwrap_or(0),
                ),
                notification_screen: attention::normalize_screen(
                    &row.get::<_, Option<String>>(27)?.unwrap_or_default(),
                ),
                attention_intensity: attention::normalize_intensity(
                    row.get::<_, Option<i64>>(28)?
                        .unwrap_or(attention::INTENSITY_DEFAULT),
                ),
                attention_color: attention::normalize_color(
                    &row.get::<_, Option<String>>(29)?.unwrap_or_default(),
                ),
                auto_backup_keep: normalize_auto_backup_keep(
                    row.get::<_, Option<i64>>(30)?
                        .unwrap_or(DEFAULT_AUTO_BACKUP_KEEP),
                ),
                app_mode,
                cloud_server_url: row.get::<_, Option<String>>(32)?.unwrap_or_default(),
                cloud_user_id: row.get::<_, Option<String>>(33)?.unwrap_or_default(),
                cloud_username: row.get::<_, Option<String>>(34)?.unwrap_or_default(),
                cloud_nickname: row.get::<_, Option<String>>(35)?.unwrap_or_default(),
                cloud_user_role: row.get::<_, Option<String>>(36)?.unwrap_or_default(),
                cloud_must_change_password: row.get::<_, Option<i64>>(37)?.unwrap_or(0) == 1,
                last_merged_account_id: row.get::<_, Option<String>>(38)?.unwrap_or_default(),
                last_merged_username: row.get::<_, Option<String>>(39)?.unwrap_or_default(),
                auto_update_enabled: row.get(40)?,
                attention_repeat_limit: normalize_attention_repeat_limit(
                    row.get::<_, Option<i64>>(41)?.unwrap_or(0),
                ),
                // NULL 为从未设置过（使用默认值），空字符串为用户清除了快捷键。
                main_window_shortcut: row
                    .get::<_, Option<String>>(42)?
                    .map(|value| value.trim().to_string())
                    .unwrap_or_else(default_main_window_shortcut),
                chat_shortcut: row
                    .get::<_, Option<String>>(43)?
                    .map(|value| value.trim().to_string())
                    .unwrap_or_else(default_chat_shortcut),
                screenshot_shortcut: row
                    .get::<_, Option<String>>(44)?
                    .map(|value| value.trim().to_string())
                    .unwrap_or_else(default_screenshot_shortcut),
                notification_scale: normalize_notification_scale(row.get(45)?),
            })
        })?;
        Ok(settings)
    }

    /// 保存常规应用设置（不覆盖由云端引擎管理的账号/模式/合并元数据字段）。
    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings
             SET auto_start_enabled = ?, sound_enabled = ?, snooze_minutes = ?,
                 sticky_note_enabled = ?, sticky_note_content = ?, sticky_note_width = ?, sticky_note_height = ?,
                 sticky_note_x = ?, sticky_note_y = ?, sticky_note_opacity = ?, window_opacity = ?,
                 notification_theme = ?,
                 quick_add_enabled = ?, quick_add_shortcut = ?,
                 quiet_hours_enabled = ?, quiet_hours_start = ?, quiet_hours_end = ?,
                 native_notification_enabled = ?, sticky_toggle_shortcut = ?,
                 sticky_snap_enabled = ?, holiday_auto_update = ?, completed_retention_days = ?,
                 attention_effect = ?, attention_until_handled = ?, attention_repeat_minutes = ?,
                 notification_screen = ?, attention_intensity = ?, attention_color = ?,
                 auto_backup_keep = ?, auto_update_enabled = ?, attention_repeat_limit = ?,
                 main_window_shortcut = ?, chat_shortcut = ?, screenshot_shortcut = ?,
                 notification_scale = ?
             WHERE id = 1",
            params![
                if settings.auto_start_enabled { 1 } else { 0 },
                if settings.sound_enabled { 1 } else { 0 },
                settings.snooze_minutes,
                if settings.sticky_note_enabled { 1 } else { 0 },
                settings.sticky_note_content,
                settings.sticky_note_width.max(260),
                settings.sticky_note_height.max(320),
                settings.sticky_note_x,
                settings.sticky_note_y,
                normalize_sticky_note_opacity(Some(settings.sticky_note_opacity)),
                normalize_window_opacity(Some(settings.window_opacity)),
                settings.notification_theme,
                if settings.quick_add_enabled { 1 } else { 0 },
                settings.quick_add_shortcut.trim(),
                if settings.quiet_hours_enabled { 1 } else { 0 },
                quiet_hours::normalize_clock(&settings.quiet_hours_start, quiet_hours::DEFAULT_START),
                quiet_hours::normalize_clock(&settings.quiet_hours_end, quiet_hours::DEFAULT_END),
                if settings.native_notification_enabled { 1 } else { 0 },
                settings.sticky_toggle_shortcut.trim(),
                if settings.sticky_snap_enabled { 1 } else { 0 },
                if settings.holiday_auto_update { 1 } else { 0 },
                normalize_completed_retention_days(settings.completed_retention_days),
                attention::normalize_effect(&settings.attention_effect),
                if settings.attention_until_handled { 1 } else { 0 },
                normalize_attention_repeat_minutes(settings.attention_repeat_minutes),
                attention::normalize_screen(&settings.notification_screen),
                attention::normalize_intensity(settings.attention_intensity),
                attention::normalize_color(&settings.attention_color),
                normalize_auto_backup_keep(settings.auto_backup_keep),
                settings.auto_update_enabled,
                normalize_attention_repeat_limit(settings.attention_repeat_limit),
                settings.main_window_shortcut.trim(),
                settings.chat_shortcut.trim(),
                settings.screenshot_shortcut.trim(),
                normalize_notification_scale(settings.notification_scale),
            ],
        )?;
        Ok(())
    }

    pub fn set_app_mode(&self, mode: AppMode) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET app_mode = ? WHERE id = 1",
            [mode.as_str()],
        )?;
        Ok(())
    }

    pub fn set_cloud_server_url(&self, url: &str) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET cloud_server_url = ? WHERE id = 1",
            [url.trim()],
        )?;
        Ok(())
    }

    pub fn save_cloud_account(
        &self,
        user_id: &str,
        username: &str,
        nickname: &str,
        role: &str,
        must_change_password: bool,
    ) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings
             SET cloud_user_id = ?, cloud_username = ?, cloud_nickname = ?,
                 cloud_user_role = ?, cloud_must_change_password = ?
             WHERE id = 1",
            params![
                user_id,
                username,
                nickname,
                role,
                if must_change_password { 1 } else { 0 }
            ],
        )?;
        Ok(())
    }

    pub fn clear_cloud_account(&self) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings
             SET cloud_user_id = '', cloud_username = '', cloud_nickname = '',
                 cloud_user_role = '', cloud_must_change_password = 0
             WHERE id = 1",
            [],
        )?;
        Ok(())
    }

    /// 云端登录失效的原因（v3.2.3）：刷新令牌被服务端拒绝时写入，登录成功后清空。
    pub fn cloud_auth_lost_reason(&self) -> Result<String, AppError> {
        let conn = self.get_settings_conn()?;
        Ok(conn.query_row(
            "SELECT COALESCE(cloud_auth_lost_reason, '') FROM settings WHERE id = 1",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn set_cloud_auth_lost_reason(&self, reason: &str) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET cloud_auth_lost_reason = ? WHERE id = 1",
            [reason],
        )?;
        Ok(())
    }

    /// 本地接口（v3.2.3）的开关、端口与权限。
    pub fn load_local_api_config(&self) -> Result<LocalApiConfig, AppError> {
        let conn = self.get_settings_conn()?;
        Ok(conn.query_row(
            "SELECT local_api_enabled, local_api_port, local_api_allow_write, local_api_allow_delete,
                    local_api_inventory_scope, local_api_reading_scope, local_api_family_scope
             FROM settings WHERE id = 1",
            [],
            |row| {
                Ok(LocalApiConfig {
                    enabled: row.get::<_, i64>(0)? != 0,
                    port: u16::try_from(row.get::<_, i64>(1)?).unwrap_or(LocalApiConfig::DEFAULT_PORT),
                    allow_write: row.get::<_, i64>(2)? != 0,
                    allow_delete: row.get::<_, i64>(3)? != 0,
                    inventory_scope: crate::models::InventoryScope::parse(&row.get::<_, String>(4)?),
                    reading_scope: crate::models::ReadingScope::parse(&row.get::<_, String>(5)?),
                    family_scope: crate::models::FamilyScope::parse(&row.get::<_, String>(6)?),
                })
            },
        )?)
    }

    pub fn save_local_api_config(&self, config: &LocalApiConfig) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings
             SET local_api_enabled = ?, local_api_port = ?, local_api_allow_write = ?,
                 local_api_allow_delete = ?, local_api_inventory_scope = ?,
                 local_api_reading_scope = ?, local_api_family_scope = ?
             WHERE id = 1",
            params![
                config.enabled as i64,
                i64::from(config.port),
                config.allow_write as i64,
                config.allow_delete as i64,
                config.inventory_scope.as_str(),
                config.reading_scope.as_str(),
                config.family_scope.as_str()
            ],
        )?;
        Ok(())
    }

    /// 本地接口访问令牌：Windows 存系统凭据管理器，其他平台或写入失败时存本机设置；没有时为空字符串。
    pub fn load_local_api_token(&self) -> Result<String, AppError> {
        let conn = self.get_settings_conn()?;
        let (device_id, db_token): (String, String) = conn.query_row(
            "SELECT webdav_device_id, COALESCE(local_api_token, '') FROM settings WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !db_token.is_empty() {
            return Ok(db_token);
        }
        if let Some(store) = &self.secret_store {
            return secrets::read_local_api_token(store.as_ref(), &device_id)
                .map(Option::unwrap_or_default)
                .map_err(|err| AppError::System(format!("无法读取系统凭据：{}", err)));
        }
        Ok(String::new())
    }

    pub fn save_local_api_token(&self, token: &str) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        let device_id: String = conn.query_row(
            "SELECT webdav_device_id FROM settings WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        if let Some(store) = &self.secret_store {
            match secrets::write_local_api_token(store.as_ref(), &device_id, token) {
                Ok(()) => {
                    conn.execute("UPDATE settings SET local_api_token = '' WHERE id = 1", [])?;
                    return Ok(());
                }
                Err(err) => eprintln!("[secrets] 写入本地接口令牌失败，改存本地数据库: {}", err),
            }
        }
        conn.execute(
            "UPDATE settings SET local_api_token = ? WHERE id = 1",
            [token],
        )?;
        Ok(())
    }

    pub fn record_last_merged_account(
        &self,
        account_id: &str,
        username: &str,
    ) -> Result<(), AppError> {
        let conn = self.get_settings_conn()?;
        conn.execute(
            "UPDATE settings SET last_merged_account_id = ?, last_merged_username = ? WHERE id = 1",
            params![account_id, username],
        )?;
        Ok(())
    }
}
