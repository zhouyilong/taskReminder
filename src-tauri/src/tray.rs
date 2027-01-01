use std::sync::{Mutex, OnceLock};

use chrono::{Datelike, Duration, NaiveDateTime};
use tauri::{
    image::Image,
    menu::{Menu, MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Listener, Manager, Wry,
};

use crate::commands::sticky::{create_custom_sticky_note_via_app, CreateStickyNotePayload};
use crate::commands::tasks::{complete_task_by_id, reschedule_task_reminder};
use crate::kinds::TaskStatus;
use crate::models::{RecurringTask, Task};
use crate::paths;
use crate::quiet_hours;
use crate::state::AppState;
use crate::time::{self, format_datetime, parse_datetime_any};
use crate::tray_flash;
use crate::windows::sticky;

const TRAY_ID: &str = "main-tray";
/// 托盘定时刷新间隔：跨天后“明天”变“今天”、勿扰状态变化等不依赖数据变更的情况。
const REFRESH_INTERVAL_SECONDS: u64 = 30;
/// 托盘“推迟”的分钟数。
const TRAY_SNOOZE_MINUTES: i64 = 15;
/// 托盘中待办描述的最大显示字数（Windows 托盘提示最多约 127 个字符）。
const DESCRIPTION_MAX_CHARS: usize = 18;
const NEXT_COMPLETE_PREFIX: &str = "next_complete:";
const NEXT_SNOOZE_PREFIX: &str = "next_snooze:";

/// 托盘展示的下一条提醒。
#[derive(Debug, Clone, PartialEq)]
pub struct NextReminder {
    pub id: String,
    /// 一次性待办可在托盘中完成或推迟；循环提醒只展示。
    pub is_task: bool,
    pub description: String,
    pub time: NaiveDateTime,
}

/// 未来最近的一条提醒：未完成待办的提醒时间与循环提醒（未暂停的下次触发、临时提醒）中最早的一个。
pub fn find_next_reminder(
    tasks: &[Task],
    recurring: &[RecurringTask],
    now: NaiveDateTime,
) -> Option<NextReminder> {
    let task_items = tasks.iter().filter_map(|task| {
        if task.deleted_at.is_some() || task.status == TaskStatus::Completed {
            return None;
        }
        let time = task.reminder_time.as_deref().and_then(parse_datetime_any)?;
        (time > now).then(|| NextReminder {
            id: task.id.clone(),
            is_task: true,
            description: task.description.clone(),
            time,
        })
    });
    let recurring_items = recurring.iter().filter_map(|task| {
        // 不认识的循环模式本机不会触发，不作为“下一条提醒”；临时提醒在暂停时也算。
        let time = crate::recurrence::next_alert_time(task)?;
        (time > now).then(|| NextReminder {
            id: task.id.clone(),
            is_task: false,
            description: task.description.clone(),
            time,
        })
    });
    task_items
        .chain(recurring_items)
        .min_by_key(|item| item.time)
}

/// 今天只显示钟点，明天显示“明天”，今年内显示月日，更远的显示完整日期。
pub fn format_when(time: NaiveDateTime, now: NaiveDateTime) -> String {
    let clock = time::format_clock(&time.time());
    let date = time.date();
    if date == now.date() {
        clock.to_string()
    } else if date == now.date() + Duration::days(1) {
        format!("明天 {}", clock)
    } else if date.year() == now.year() {
        format!("{}月{}日 {}", date.month(), date.day(), clock)
    } else {
        format!("{} {}", time::format_date(&date), clock)
    }
}

/// 压成一行并截断过长的描述。
fn short_description(value: &str) -> String {
    let single_line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = single_line.chars();
    let head: String = chars.by_ref().take(DESCRIPTION_MAX_CHARS).collect();
    if chars.next().is_some() {
        format!("{}…", head)
    } else if head.is_empty() {
        "（无标题）".to_string()
    } else {
        head
    }
}

fn next_line(next: Option<&NextReminder>, now: NaiveDateTime) -> String {
    match next {
        Some(item) => format!(
            "下一条：{} · {}",
            short_description(&item.description),
            format_when(item.time, now)
        ),
        None => "暂无待提醒事项".to_string(),
    }
}

/// 托盘提示文字。有待处理的提醒时附带数量（勿扰时段内为“待查看”）。
pub fn tooltip_text(
    title: &str,
    next: Option<&NextReminder>,
    now: NaiveDateTime,
    quiet: bool,
    pending: usize,
) -> String {
    let mut lines = vec![title.to_string(), next_line(next, now)];
    if quiet {
        lines.push(if pending > 0 {
            format!("勿扰中 · {} 条待查看", pending)
        } else {
            "勿扰中".to_string()
        });
    } else if pending > 0 {
        lines.push(format!("{} 条提醒待处理", pending));
    }
    lines.join("\n")
}

fn app_title() -> String {
    if paths::is_dev_mode() {
        "任务提醒 [开发]".to_string()
    } else {
        "任务提醒".to_string()
    }
}

fn dev_tag() -> &'static str {
    if paths::is_dev_mode() {
        " [开发]"
    } else {
        ""
    }
}

fn build_menu(
    app: &AppHandle,
    next: Option<&NextReminder>,
    now: NaiveDateTime,
    pending: usize,
    update_version: Option<&str>,
    cloud_mode: bool,
) -> tauri::Result<Menu<Wry>> {
    let mut builder = MenuBuilder::new(app);
    if pending > 0 {
        builder = builder
            .text("show_pending", format!("查看待处理提醒（{}）", pending))
            .separator();
    }
    builder = builder.item(
        &MenuItemBuilder::with_id("next_info", next_line(next, now))
            .enabled(false)
            .build(app)?,
    );
    if let Some(item) = next.filter(|item| item.is_task) {
        builder = builder
            .text(format!("{}{}", NEXT_COMPLETE_PREFIX, item.id), "完成此待办")
            .text(
                format!("{}{}", NEXT_SNOOZE_PREFIX, item.id),
                format!("推迟 {} 分钟", TRAY_SNOOZE_MINUTES),
            );
    }
    builder = builder
        .separator()
        .text("open", format!("打开{}", dev_tag()));
    if cloud_mode {
        builder = builder.text("open_chat", "打开独立聊天");
    }
    builder
        .text("quick_add", "快速添加待办")
        .text("new_note", "新建便签")
        .text("sticky_show", "显示全部便签")
        .text("sticky_hide", "隐藏全部便签")
        .text(
            "check_update",
            update_version.map_or_else(
                || "检查更新".to_string(),
                |version| format!("立即更新至 v{version}"),
            ),
        )
        .text("sync_now", "立即同步")
        .separator()
        .text("quit", "退出")
        .build()
}

#[derive(Default)]
struct TrayCache {
    tooltip: String,
    menu_key: String,
    /// 当前图标是否带待处理角标；`None` 表示还没设置过。
    badged: Option<bool>,
}

/// 角标颜色（红）与描边（白）。
const BADGE_COLOR: [u8; 3] = [0xe5, 0x48, 0x4d];
const BADGE_RING: [u8; 3] = [0xff, 0xff, 0xff];

/// 在图标右上角画一个带白边的红点，返回新的 RGBA 像素（边缘做抗锯齿）。
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn add_badge(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
    let mut out = rgba.to_vec();
    if out.len() != (width as usize) * (height as usize) * 4 {
        return out;
    }
    let size = width.min(height) as f64;
    let radius = size * 0.22;
    let ring = (size * 0.06).max(1.0);
    let outer = radius + ring;
    let cx = width as f64 - outer;
    let cy = outer;
    for y in 0..height {
        for x in 0..width {
            let dx = x as f64 + 0.5 - cx;
            let dy = y as f64 + 0.5 - cy;
            let distance = (dx * dx + dy * dy).sqrt();
            let coverage = (outer + 0.5 - distance).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let inner = (radius + 0.5 - distance).clamp(0.0, 1.0);
            let index = ((y * width + x) * 4) as usize;
            let dst_alpha = out[index + 3] as f64 / 255.0;
            let out_alpha = coverage + dst_alpha * (1.0 - coverage);
            for channel in 0..3 {
                let color = BADGE_COLOR[channel] as f64 * inner
                    + BADGE_RING[channel] as f64 * (1.0 - inner);
                let dst = out[index + channel] as f64;
                let value = if out_alpha > 0.0 {
                    (color * coverage + dst * dst_alpha * (1.0 - coverage)) / out_alpha
                } else {
                    0.0
                };
                out[index + channel] = value.round().clamp(0.0, 255.0) as u8;
            }
            out[index + 3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// 应用图标是否按单色模板绘制：Mac 菜单栏图标随深浅色与高亮状态由系统上色（v3.2.31）。
pub(crate) const APP_ICON_TEMPLATED: bool = cfg!(target_os = "macos");

/// 菜单栏图标：单色铃铛，有待处理的提醒时右上角带圆点（图形见 `icons/source/tray-mac*.svg`）。
#[cfg(target_os = "macos")]
pub(crate) fn app_icon(_app: &AppHandle, badged: bool) -> Option<Image<'static>> {
    Some(if badged {
        tauri::include_image!("icons/tray-mac-badge.png")
    } else {
        tauri::include_image!("icons/tray-mac.png")
    })
}

/// 托盘图标：有待处理的提醒时在默认图标上加角标。
#[cfg(not(target_os = "macos"))]
pub(crate) fn app_icon(app: &AppHandle, badged: bool) -> Option<Image<'static>> {
    let icon = app.default_window_icon()?;
    let rgba = if badged {
        add_badge(icon.rgba(), icon.width(), icon.height())
    } else {
        icon.rgba().to_vec()
    };
    Some(Image::new_owned(rgba, icon.width(), icon.height()))
}

fn set_icon(tray: &TrayIcon, icon: Image<'static>, templated: bool) -> tauri::Result<()> {
    if templated {
        tray.set_icon_templated(Some(icon))
    } else {
        tray.set_icon(Some(icon))
    }
}

/// 闪动的一帧（见 `tray_flash`）。
pub(crate) fn set_flash_frame(app: &AppHandle, icon: Image<'static>, templated: bool) {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return;
    };
    let _ = set_icon(&tray, icon, templated);
    // 闪动期间图标已不是缓存记录的样子，停止后须重新设置。
    tray_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .badged = None;
}

/// 停止闪动后恢复正常图标。
pub fn restore_icon(app: &AppHandle) {
    tray_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .badged = None;
    request_refresh(app);
}

fn tray_cache() -> &'static Mutex<TrayCache> {
    static CACHE: OnceLock<Mutex<TrayCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(TrayCache::default()))
}

/// 按当前数据刷新托盘提示与菜单；内容没变时不重建菜单。
fn refresh(app: &AppHandle) {
    let (Some(state), Some(tray)) = (app.try_state::<AppState>(), app.tray_by_id(TRAY_ID)) else {
        return;
    };
    let now = time::now();
    let tasks = state.db.list_active_tasks().unwrap_or_default();
    let recurring = state.db.list_recurring_tasks().unwrap_or_default();
    let next = find_next_reminder(&tasks, &recurring, now);
    let (quiet, cloud_mode) = state
        .db
        .load_settings()
        .map(|settings| {
            (
                quiet_hours::is_quiet_now(&settings),
                settings.app_mode == crate::kinds::AppMode::Cloud,
            )
        })
        .unwrap_or_default();
    let pending = state.scheduler.queue().snapshot().len();
    let update_version = state.updater.ready_version();
    let mut tooltip = tooltip_text(&app_title(), next.as_ref(), now, quiet, pending);
    if let Some(version) = &update_version {
        tooltip.push_str(&format!("\n新版本 v{version} 已就绪"));
    }
    let chat_unseen = state.sync.chat_alerts().total_unseen();
    if chat_unseen > 0 {
        tooltip.push_str(&format!("\n{} 条聊天新消息", chat_unseen));
    }
    let menu_key = format!(
        "{}|{}|{}|{}|{}",
        cloud_mode,
        pending,
        next_line(next.as_ref(), now),
        next.as_ref()
            .filter(|item| item.is_task)
            .map(|item| item.id.as_str())
            .unwrap_or(""),
        update_version.as_deref().unwrap_or("")
    );

    let mut cache = tray_cache().lock().unwrap_or_else(|e| e.into_inner());
    if cache.tooltip != tooltip && tray.set_tooltip(Some(&tooltip)).is_ok() {
        cache.tooltip = tooltip;
    }
    if cache.menu_key != menu_key {
        match build_menu(
            app,
            next.as_ref(),
            now,
            pending,
            update_version.as_deref(),
            cloud_mode,
        )
        .and_then(|menu| tray.set_menu(Some(menu)))
        {
            Ok(()) => cache.menu_key = menu_key,
            Err(err) => eprintln!("[tray] 更新托盘菜单失败: {}", err),
        }
    }
    let badged = pending > 0;
    tray_flash::update(
        app,
        tray_flash::choose(state.sync.chat_alerts().flash_source(), pending, quiet),
    );
    // 闪动期间由闪动线程设置图标。
    if cache.badged != Some(badged) && !tray_flash::active() {
        if let Some(icon) = app_icon(app, badged) {
            match set_icon(&tray, icon, APP_ICON_TEMPLATED) {
                Ok(()) => cache.badged = Some(badged),
                Err(err) => eprintln!("[tray] 更新托盘图标失败: {}", err),
            }
        }
    }
}

/// 在后台刷新托盘，避免在持有锁或主线程中等待菜单更新。
pub fn request_refresh(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || refresh(&app));
}

/// 显示主窗口（恢复最小化、移回屏幕内、页面无响应时重新加载，见 `windows::main_window`）。
pub(crate) fn show_main(app: &AppHandle) {
    crate::windows::main_window::show(app);
}

/// 主窗口当前是否在最前面（可见、未最小化且有焦点）。
pub(crate) fn main_in_front(visible: bool, minimized: bool, focused: bool) -> bool {
    visible && !minimized && focused
}

/// 全局快捷键“显示/隐藏主窗口”（v3.2.6）：主窗口在最前面时隐藏到托盘，否则显示并置前。
pub(crate) fn toggle_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let in_front = main_in_front(
            window.is_visible().unwrap_or(false),
            window.is_minimized().unwrap_or(false),
            window.is_focused().unwrap_or(false),
        );
        if in_front {
            crate::windows::hide(&window.as_ref().window());
            return;
        }
    }
    show_main(app);
}

/// 显示待处理的提醒。弹窗可能还没创建（勿扰中积压），不在菜单与托盘事件所在的主线程中创建窗口。
fn reveal_pending(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        let scheduler = state.scheduler.clone();
        std::thread::spawn(move || {
            if let Err(err) = scheduler.reveal_pending() {
                eprintln!("[tray] 显示待处理提醒失败: {}", err);
            }
        });
    }
}

fn create_sticky_note(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        if let Err(err) = create_custom_sticky_note_via_app(
            app,
            state.inner(),
            &CreateStickyNotePayload::default(),
        ) {
            eprintln!("[tray] 新建便签失败: {}", err);
        }
    } else {
        let _ = app.emit("tray-create-sticky-note", ());
    }
}

fn complete_next(app: &AppHandle, task_id: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    if let Err(err) = complete_task_by_id(app, &state, task_id) {
        eprintln!("[tray] 完成待办失败: {}", err);
    }
}

fn snooze_next(app: &AppHandle, task_id: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let until = format_datetime(&(time::now() + Duration::minutes(TRAY_SNOOZE_MINUTES)));
    if let Err(err) = reschedule_task_reminder(app, &state, task_id, &until) {
        eprintln!("[tray] 推迟待办失败: {}", err);
    }
}

pub fn setup_tray(app: &AppHandle) -> Result<(), tauri::Error> {
    let menu = build_menu(app, None, time::now(), 0, None, false)?;

    let mut tray_builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(app_title())
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => {
                show_main(app);
            }
            "open_chat" => {
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) =
                        crate::windows::standalone::open_standalone(handle, None, None, None).await
                    {
                        eprintln!("[tray] 打开聊天失败: {error}");
                    }
                });
            }
            "show_pending" => reveal_pending(app),
            "quick_add" => {
                if let Err(err) = crate::quick_add::show_window(app) {
                    eprintln!("[tray] 打开快速添加失败: {}", err);
                }
            }
            "new_note" => {
                create_sticky_note(app);
            }
            "sticky_show" => {
                sticky::show_all_sticky_windows(app);
            }
            "sticky_hide" => {
                sticky::hide_all_sticky_windows(app);
            }
            "check_update" => {
                show_main(app);
                let ready = app
                    .try_state::<AppState>()
                    .and_then(|state| state.updater.ready_version())
                    .is_some();
                let event = if ready {
                    "tray-ready-update"
                } else {
                    "tray-check-update"
                };
                let _ = app.emit(event, ());
            }
            "sync_now" => {
                if let Some(state) = app.try_state::<AppState>() {
                    let _ = state.sync.request_sync("tray");
                }
            }
            "quit" => {
                app.exit(0);
            }
            id => {
                if let Some(task_id) = id.strip_prefix(NEXT_COMPLETE_PREFIX) {
                    complete_next(app, task_id);
                } else if let Some(task_id) = id.strip_prefix(NEXT_SNOOZE_PREFIX) {
                    snooze_next(app, task_id);
                }
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                // 有未查看的聊天新消息（图标在闪动）时直接打开最新的会话。
                let latest = app
                    .try_state::<AppState>()
                    .and_then(|state| state.sync.chat_alerts().latest_conversation());
                match latest {
                    Some(conversation_id) => {
                        crate::cloud::open_chat_from_alert(app, Some(conversation_id))
                    }
                    None => {
                        show_main(app);
                        // 待处理的提醒在闪动：同时把提醒弹窗显示到最前面（v3.2.17）。
                        if tray_flash::active() {
                            reveal_pending(app);
                        }
                    }
                }
            }
        });

    if let Some(icon) = app_icon(app, false) {
        tray_builder = if APP_ICON_TEMPLATED {
            tray_builder.icon_templated(icon)
        } else {
            tray_builder.icon(icon)
        };
    }

    let _ = tray_builder.build(app)?;

    // 数据变化（本机修改、提醒触发、同步合并都会发出 data-updated）时刷新，另加定时刷新。
    let handle = app.clone();
    app.listen_any("data-updated", move |_| request_refresh(&handle));
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            request_refresh(&handle);
            tokio::time::sleep(std::time::Duration::from_secs(REFRESH_INTERVAL_SECONDS)).await;
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{RepeatMode, TaskType};

    fn dt(value: &str) -> NaiveDateTime {
        parse_datetime_any(value).unwrap()
    }

    fn task(id: &str, reminder: Option<&str>) -> Task {
        Task {
            id: id.to_string(),
            description: format!("待办 {}", id),
            task_type: TaskType::OneTime,
            status: TaskStatus::Pending,
            created_at: "2026-09-01T00:00:00".to_string(),
            completed_at: None,
            reminder_time: reminder.map(str::to_string),
            updated_at: None,
            deleted_at: None,
            sticky_content: None,
            tags: Vec::new(),
            priority: 0,
            due_at: None,
            sticky_color: String::new(),
            sort_order: None,
            project: String::new(),
            urgent: false,
            reminder_offsets: None,
            is_note: Default::default(),
        }
    }

    fn recurring(id: &str, next: &str, paused: bool) -> RecurringTask {
        RecurringTask {
            id: id.to_string(),
            description: format!("循环 {}", id),
            task_type: TaskType::Recurring,
            status: TaskStatus::Pending,
            created_at: "2026-09-01T00:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: None,
            deleted_at: None,
            interval_minutes: 60,
            last_triggered: None,
            next_trigger: next.to_string(),
            is_paused: paused,
            start_time: None,
            end_time: None,
            repeat_mode: RepeatMode::Daily,
            schedule_time: Some("09:00".to_string()),
            schedule_weekday: None,
            schedule_weekdays: None,
            schedule_day: None,
            cron_expression: None,
            tags: Vec::new(),
            ends_on: None,
            remaining_count: None,
            temp_trigger: None,
            temp_replaces: None,
            repeat_options: None,
        }
    }

    #[test]
    fn next_reminder_picks_earliest_future_item() {
        let now = dt("2026-09-27T10:00:00");
        let tasks = vec![
            task("past", Some("2026-09-27T09:00:00")),
            task("later", Some("2026-09-27T15:00:00")),
            task("none", None),
        ];
        let recurring_items = vec![
            recurring("paused", "2026-09-27T10:30:00", true),
            recurring("soon", "2026-09-27T11:00:00", false),
        ];
        let next = find_next_reminder(&tasks, &recurring_items, now).unwrap();
        assert_eq!(next.id, "soon");

        // 更早的、本版本不认识的循环模式：本机不会触发，不作为下一条。
        let mut unknown = recurring("unknown", "2026-09-27T10:15:00", false);
        unknown.repeat_mode = RepeatMode::Unknown("BIWEEKLY".to_string());
        let with_unknown = vec![unknown, recurring("soon", "2026-09-27T11:00:00", false)];
        let next = find_next_reminder(&tasks, &with_unknown, now).unwrap();
        assert_eq!(next.id, "soon");
        assert!(!next.is_task);

        let next = find_next_reminder(&tasks, &[], now).unwrap();
        assert_eq!(next.id, "later");
        assert!(next.is_task);

        let mut done = task("done", Some("2026-09-27T10:10:00"));
        done.status = TaskStatus::Completed;
        assert_eq!(
            find_next_reminder(&[done], &[], now).map(|item| item.id),
            None
        );
    }

    #[test]
    fn when_is_relative_to_today() {
        let now = dt("2026-09-27T10:00:00");
        assert_eq!(format_when(dt("2026-09-27T15:30:00"), now), "15:30");
        assert_eq!(format_when(dt("2026-09-28T09:00:00"), now), "明天 09:00");
        assert_eq!(format_when(dt("2026-10-08T09:00:00"), now), "10月8日 09:00");
        assert_eq!(
            format_when(dt("2027-01-02T09:00:00"), now),
            "2027-01-02 09:00"
        );
    }

    #[test]
    fn tooltip_truncates_and_shows_quiet_state() {
        let now = dt("2026-09-27T10:00:00");
        let item = NextReminder {
            id: "t".to_string(),
            is_task: true,
            description: "一个非常非常非常非常非常非常非常长的待办描述\n第二行".to_string(),
            time: dt("2026-09-27T15:30:00"),
        };
        // 截断到 18 个字，换行压成空格。
        assert_eq!(
            tooltip_text("任务提醒", Some(&item), now, false, 0),
            "任务提醒\n下一条：一个非常非常非常非常非常非常非常长的… · 15:30"
        );
        assert_eq!(
            tooltip_text("任务提醒", None, now, true, 3),
            "任务提醒\n暂无待提醒事项\n勿扰中 · 3 条待查看"
        );
        assert_eq!(
            tooltip_text("任务提醒", None, now, true, 0),
            "任务提醒\n暂无待提醒事项\n勿扰中"
        );
        assert_eq!(
            tooltip_text("任务提醒", None, now, false, 2),
            "任务提醒\n暂无待提醒事项\n2 条提醒待处理"
        );
    }

    #[test]
    fn badge_paints_the_top_right_corner_only() {
        let (width, height) = (32u32, 32u32);
        // 半透明的蓝色图标。
        let icon: Vec<u8> = (0..width * height)
            .flat_map(|_| [0x40, 0x80, 0xff, 0x80])
            .collect();
        let badged = add_badge(&icon, width, height);
        assert_eq!(badged.len(), icon.len());
        let pixel = |x: u32, y: u32| {
            let i = ((y * width + x) * 4) as usize;
            [badged[i], badged[i + 1], badged[i + 2], badged[i + 3]]
        };
        // 角标中心为不透明的红色。
        let size = 32.0_f64;
        let center = (size - size * 0.28) as u32;
        assert_eq!(
            pixel(center, (size * 0.28) as u32),
            [0xe5, 0x48, 0x4d, 0xff]
        );
        // 左下角与图标中心不变。
        assert_eq!(pixel(0, 31), [0x40, 0x80, 0xff, 0x80]);
        assert_eq!(pixel(12, 16), [0x40, 0x80, 0xff, 0x80]);
        // 尺寸不符的数据原样返回。
        assert_eq!(add_badge(&icon[..8], width, height), icon[..8].to_vec());
    }
}

#[cfg(test)]
mod toggle_tests {
    use super::main_in_front;

    #[test]
    fn only_a_visible_focused_window_is_hidden() {
        assert!(main_in_front(true, false, true));
        assert!(!main_in_front(true, false, false), "在后面时置前而不是隐藏");
        assert!(!main_in_front(true, true, true), "最小化时恢复");
        assert!(!main_in_front(false, false, false));
    }
}
