//! 客户端与服务端 REST & SSE 协议 DTO 定义。
//!
//! 4 张业务同步行结构（`SyncTaskRow`、`SyncRecurringTaskRow`、`SyncReminderRecordRow`、
//! `SyncTimeSessionRow`）与 SQLite `SYNC_TABLES` 以及 MySQL 业务表字段 1:1 对齐。

use serde::{Deserialize, Serialize};

use crate::kinds::{
    ReminderAction, ReminderKind, RepeatMode, TaskStatus, TaskType, TimeSessionKind, UserRole,
};
use crate::lww::effective_compare_time;
use crate::presence::Presence;

/// 当前协议与库结构版本。
pub const SCHEMA_VERSION: &str = "3.0.0";

/// Windows 客户端写死的平台名，不得修改。
pub const WINDOWS_X86_64: &str = "windows-x86_64";
/// v3.2.29：Apple 芯片 Mac 的更新包平台。
pub const DARWIN_AARCH64: &str = "darwin-aarch64";

/// 服务端接受的更新包平台。
pub const RELEASE_PLATFORMS: &[&str] = &[WINDOWS_X86_64, DARWIN_AARCH64];

pub fn is_release_platform(platform: &str) -> bool {
    RELEASE_PLATFORMS.contains(&platform)
}

/// 更新包在服务端保存与下发时使用的文件名。Windows 的名字被 3.2.28 客户端写死，不得修改。
pub fn release_file_name(platform: &str, version: &str) -> Option<String> {
    match platform {
        WINDOWS_X86_64 => Some(format!("TaskReminderApp_{version}_x64_zh-CN.msi")),
        DARWIN_AARCH64 => Some(format!("TaskReminderApp_{version}_aarch64.app.tar.gz")),
        _ => None,
    }
}

/// 上传文件名必须带的后缀。
pub fn release_upload_suffix(platform: &str) -> Option<&'static str> {
    match platform {
        WINDOWS_X86_64 => Some(".msi"),
        DARWIN_AARCH64 => Some(".tar.gz"),
        _ => None,
    }
}

/// v3.2.0：待办多次提醒（`tasks.reminder_offsets`）。
pub const SYNC_FEATURE_TASK_REMINDER_OFFSETS: &str = "task.reminderOffsets";
/// v3.2.0：循环提醒附加参数（`recurring_tasks.repeat_options`）。
pub const SYNC_FEATURE_RECURRING_REPEAT_OPTIONS: &str = "recurring.repeatOptions";
/// v3.2.2：计时记录同步表（`time_sessions`）。客户端只在服务端声明支持时推送计时记录。
pub const SYNC_FEATURE_TIME_SESSIONS: &str = "time.sessions";
/// v3.2.5：记事便签（`tasks.is_note`）。
pub const SYNC_FEATURE_TASK_NOTE: &str = "task.note";
/// 本版本服务端支持的同步字段，经健康接口 `syncFeatures` 声明；客户端据此决定云端模式下能否使用对应功能。
pub const SYNC_FEATURES: &[&str] = &[
    SYNC_FEATURE_TASK_REMINDER_OFFSETS,
    SYNC_FEATURE_RECURRING_REPEAT_OPTIONS,
    SYNC_FEATURE_TIME_SESSIONS,
    SYNC_FEATURE_TASK_NOTE,
];

/// `tasks.reminder_offsets` 的最大字节数（JSON 整数数组）。
pub const MAX_REMINDER_OFFSETS_BYTES: usize = 256;
/// `recurring_tasks.repeat_options` 的最大字节数（JSON 对象）。
pub const MAX_REPEAT_OPTIONS_BYTES: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestReleaseResponse {
    pub has_update: bool,
    pub release: Option<ReleaseInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub id: String,
    pub version: String,
    pub platform: String,
    pub file_name: String,
    pub file_size: u64,
    pub sha256: String,
    pub notes: String,
    pub published_at: String,
    /// API path relative to the origin of the update service.
    pub download_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminReleaseSummary {
    #[serde(flatten)]
    pub release: ReleaseInfo,
    pub is_published: bool,
    pub is_latest_published: bool,
    pub download_count: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAdminReleaseRequest {
    pub notes: Option<String>,
    pub is_published: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthResponse {
    pub status: String,
    pub version: String,
    pub schema_version: String,
    /// v3.1.1：服务端是否开启在线聊天；旧服务端不返回该字段。
    #[serde(default)]
    pub chat_enabled: bool,
    /// v3.2.0：服务端支持的同步字段（[`SYNC_FEATURES`]）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub sync_features: Vec<String>,
    /// v3.2.4：服务端支持的聊天能力（[`crate::chat::CHAT_FEATURES`]）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub chat_features: Vec<String>,
    /// v3.2.6：聊天图片与文件的大小上限；旧服务端不返回该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat_file_limits: Option<crate::chat::ChatFileLimits>,
    /// v3.2.7：服务端支持的认证能力（[`crate::qr_login::AUTH_FEATURES`]）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub auth_features: Vec<String>,
    /// v3.2.8：服务端支持的工作台能力（[`crate::workbench::WORKBENCH_FEATURES`]）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub workbench_features: Vec<String>,
    /// v3.2.9：服务端支持的物品管理能力（[`crate::inventory::INVENTORY_FEATURES`]，关闭时为空）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub inventory_features: Vec<String>,
    /// v3.2.9：收纳照片单张上限（字节）；旧服务端不返回该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_photo_max_bytes: Option<u64>,
    /// v3.2.14：服务端支持的阅读成长能力（[`crate::reading::READING_FEATURES`]，关闭时为空）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub reading_features: Vec<String>,
    /// v3.2.27：服务端支持的家庭日历能力（[`crate::family::FAMILY_FEATURES`]，关闭时为空）；旧服务端不返回该字段，视为空。
    #[serde(default)]
    pub family_features: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerTimeResponse {
    pub unix_millis: i64,
    pub iso_utc: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInfo {
    pub id: String,
    pub username: String,
    pub nickname: String,
    /// 旧版两级角色字段：仅 `admin` 角色输出 `admin`，其他角色一律输出 `user`（兼容 v3.0.x 客户端）。
    pub role: UserRole,
    pub enabled: bool,
    pub must_change_password: bool,
    pub last_login_at: Option<String>,
    pub created_at: String,
    /// v3.1.0：真实角色 key（含自定义角色）。
    #[serde(default)]
    pub role_key: String,
    /// v3.1.0：角色显示名。
    #[serde(default)]
    pub role_name: String,
    /// v3.1.0：有效后台权限点。
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthTokenResponse {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in_seconds: i64,
    pub user: UserInfo,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogoutRequest {
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileRequest {
    pub nickname: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserSummary {
    pub id: String,
    pub username: String,
    pub nickname: String,
    pub role: UserRole,
    pub enabled: bool,
    pub must_change_password: bool,
    pub last_login_at: Option<String>,
    pub created_at: String,
    #[serde(default)]
    pub task_count: i64,
    #[serde(default)]
    pub recurring_count: i64,
    #[serde(default)]
    pub record_count: i64,
    /// v3.1.0：真实角色 key（含自定义角色）。
    #[serde(default)]
    pub role_key: String,
    /// v3.1.0：角色显示名。
    #[serde(default)]
    pub role_name: String,
    /// v3.1.0：未吊销且未过期的登录会话数。
    #[serde(default)]
    pub active_session_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminCreateUserRequest {
    pub username: String,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub role: UserRole,
    pub password: String,
    #[serde(default)]
    pub must_change_password: bool,
    /// v3.1.0：角色 key（优先于旧字段 `role`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_key: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUpdateUserRequest {
    pub nickname: Option<String>,
    /// 旧版两级角色字段：仅当与目标账号的旧字段映射值不同时才生效。
    pub role: Option<UserRole>,
    pub enabled: Option<bool>,
    /// v3.1.0：角色 key（优先于旧字段 `role`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role_key: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminResetPasswordRequest {
    pub new_password: String,
    #[serde(default = "default_true")]
    pub must_change_password: bool,
}

fn default_true() -> bool {
    true
}

/// 参与同步的 `tasks` 完整行（23 个同步列，不含本机专用的 `sticky_is_pinned`）。
///
/// v3.2.0 起新增的列用 [`Presence`] 承载：缺省表示发送方不认识该列，接收方保留现值。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTaskRow {
    pub id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub task_type: TaskType,
    pub status: TaskStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub reminder_time: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub sticky_content: String,
    #[serde(default = "default_sticky_pos_x")]
    pub sticky_pos_x: f64,
    #[serde(default = "default_sticky_pos_y")]
    pub sticky_pos_y: f64,
    #[serde(default)]
    pub sticky_is_open: bool,
    #[serde(default = "default_sticky_width")]
    pub sticky_width: f64,
    #[serde(default = "default_sticky_height")]
    pub sticky_height: f64,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub due_at: Option<String>,
    #[serde(default)]
    pub sticky_color: String,
    #[serde(default)]
    pub sort_order: Option<f64>,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub urgent: bool,
    /// 多次提醒的提前量（v3.2.0，JSON 整数数组，单位分钟）；数据库原样存取，同步层不解析。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub reminder_offsets: Presence<String>,
    /// 记事便签（v3.2.5）；缺省时保留库里的现值，库里为 NULL 视为待办。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub is_note: Presence<bool>,
}

fn default_sticky_pos_x() -> f64 {
    48.0
}

fn default_sticky_pos_y() -> f64 {
    76.0
}

fn default_sticky_width() -> f64 {
    420.0
}

fn default_sticky_height() -> f64 {
    300.0
}

impl SyncTaskRow {
    pub fn compare_time(&self) -> Option<chrono::NaiveDateTime> {
        effective_compare_time(
            self.updated_at.as_deref(),
            self.deleted_at.as_deref(),
            Some(self.created_at.as_str()),
        )
    }

    pub fn estimated_json_bytes(&self) -> usize {
        512 + self.id.len()
            + self.description.len()
            + self.sticky_content.len()
            + (self.sticky_content.len() / 4)
            + self.tags.len()
            + self.sticky_color.len()
            + self.project.len()
            + self.reminder_offsets.as_option().map_or(0, String::len)
    }

    /// 缺省的新增列继承库里现有行的值（见 [`Presence`]）。
    pub fn inherit_absent_from(&mut self, existing: &SyncTaskRow) {
        self.reminder_offsets.inherit(&existing.reminder_offsets);
        self.is_note.inherit(&existing.is_note);
    }

    /// 是否记事便签（`NULL` 与缺省都视为待办）。
    pub fn note_flag(&self) -> bool {
        matches!(self.is_note, Presence::Value(true))
    }

    /// 校验新增列的格式与长度，返回不合格的原因。
    pub fn validate_extensions(&self) -> Result<(), String> {
        validate_json_column(
            "reminderOffsets",
            self.reminder_offsets.as_option(),
            MAX_REMINDER_OFFSETS_BYTES,
            serde_json::Value::is_array,
            "整数数组",
        )
    }
}

/// 参与同步的 `recurring_tasks` 完整行（26 个同步列）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRecurringTaskRow {
    pub id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub task_type: TaskType,
    pub status: TaskStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub interval_minutes: i64,
    pub last_triggered: Option<String>,
    pub next_trigger: String,
    #[serde(default)]
    pub is_paused: bool,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
    #[serde(default = "default_repeat_mode")]
    pub repeat_mode: RepeatMode,
    pub schedule_time: Option<String>,
    pub schedule_weekday: Option<i64>,
    pub schedule_day: Option<i64>,
    pub cron_expression: Option<String>,
    #[serde(default)]
    pub schedule_weekdays: Option<i64>,
    #[serde(default)]
    pub tags: String,
    #[serde(default)]
    pub ends_on: Option<String>,
    #[serde(default)]
    pub remaining_count: Option<i64>,
    #[serde(default)]
    pub temp_trigger: Option<String>,
    #[serde(default)]
    pub temp_replaces: Option<String>,
    /// 新重复规则的附加参数（v3.2.0，JSON 对象）；数据库原样存取，同步层不解析。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub repeat_options: Presence<String>,
}

fn default_repeat_mode() -> RepeatMode {
    RepeatMode::IntervalRange
}

impl SyncRecurringTaskRow {
    pub fn compare_time(&self) -> Option<chrono::NaiveDateTime> {
        effective_compare_time(
            self.updated_at.as_deref(),
            self.deleted_at.as_deref(),
            Some(self.created_at.as_str()),
        )
    }

    pub fn estimated_json_bytes(&self) -> usize {
        512 + self.id.len()
            + self.description.len()
            + self.tags.len()
            + self.cron_expression.as_deref().map_or(0, str::len)
            + self.repeat_options.as_option().map_or(0, String::len)
    }

    /// 缺省的新增列继承库里现有行的值（见 [`Presence`]）。
    pub fn inherit_absent_from(&mut self, existing: &SyncRecurringTaskRow) {
        self.repeat_options.inherit(&existing.repeat_options);
    }

    /// 校验新增列的格式与长度，返回不合格的原因。
    pub fn validate_extensions(&self) -> Result<(), String> {
        validate_json_column(
            "repeatOptions",
            self.repeat_options.as_option(),
            MAX_REPEAT_OPTIONS_BYTES,
            serde_json::Value::is_object,
            "对象",
        )
    }
}

/// 以 JSON 文本存放的同步列：为空时合格；否则须不超过长度上限，并能解析为期望的 JSON 类型。
fn validate_json_column(
    name: &str,
    value: Option<&String>,
    max_bytes: usize,
    expected: fn(&serde_json::Value) -> bool,
    expected_label: &str,
) -> Result<(), String> {
    let Some(text) = value else {
        return Ok(());
    };
    if text.len() > max_bytes {
        return Err(format!("{} 超过 {} 字节", name, max_bytes));
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(parsed) if expected(&parsed) => Ok(()),
        _ => Err(format!("{} 必须是 JSON {}", name, expected_label)),
    }
}

/// 参与同步的 `reminder_records` 完整行（9 个同步列）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReminderRecordRow {
    pub id: String,
    pub reminder_id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub reminder_type: ReminderKind,
    pub trigger_time: String,
    pub close_time: Option<String>,
    pub action: ReminderAction,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
}

impl SyncReminderRecordRow {
    pub fn compare_time(&self) -> Option<chrono::NaiveDateTime> {
        effective_compare_time(
            self.updated_at.as_deref(),
            self.deleted_at.as_deref(),
            Some(self.trigger_time.as_str()),
        )
    }

    pub fn estimated_json_bytes(&self) -> usize {
        320 + self.id.len() + self.reminder_id.len() + self.description.len()
    }
}

/// 参与同步的 `time_sessions` 完整行（11 个同步列，v3.2.2）：一个已结束的专注 / 计时段。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncTimeSessionRow {
    pub id: String,
    #[serde(default)]
    pub task_id: Option<String>,
    #[serde(default)]
    pub description: String,
    pub kind: TimeSessionKind,
    pub started_at: String,
    pub ended_at: String,
    #[serde(default)]
    pub duration_seconds: i64,
    #[serde(default)]
    pub planned_seconds: Option<i64>,
    #[serde(default = "default_true")]
    pub completed: bool,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
}

impl SyncTimeSessionRow {
    pub fn compare_time(&self) -> Option<chrono::NaiveDateTime> {
        effective_compare_time(
            self.updated_at.as_deref(),
            self.deleted_at.as_deref(),
            Some(self.started_at.as_str()),
        )
    }

    pub fn estimated_json_bytes(&self) -> usize {
        320 + self.id.len() + self.task_id.as_deref().map_or(0, str::len) + self.description.len()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncChangeSet {
    #[serde(default)]
    pub tasks: Vec<SyncTaskRow>,
    #[serde(default)]
    pub recurring_tasks: Vec<SyncRecurringTaskRow>,
    #[serde(default)]
    pub reminder_records: Vec<SyncReminderRecordRow>,
    /// v3.2.2：计时记录。为空时不输出，旧版本的客户端与服务端会忽略该字段
    /// （客户端只在服务端声明 [`SYNC_FEATURE_TIME_SESSIONS`] 时推送）。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_sessions: Vec<SyncTimeSessionRow>,
}

impl SyncChangeSet {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
            && self.recurring_tasks.is_empty()
            && self.reminder_records.is_empty()
            && self.time_sessions.is_empty()
    }

    pub fn total_rows(&self) -> usize {
        self.tasks.len()
            + self.recurring_tasks.len()
            + self.reminder_records.len()
            + self.time_sessions.len()
    }

    /// 按单批最大行数与估算 JSON 字节上限拆分变更集，保证大数据集分批上传且单条超大记录不被丢弃。
    pub fn split_into_batches(&self, max_rows: usize, max_bytes: usize) -> Vec<SyncChangeSet> {
        let max_rows = max_rows.max(1);
        let max_bytes = max_bytes.max(1);

        let mut batches = Vec::new();
        let mut current = SyncChangeSet::default();
        let mut current_rows = 0usize;
        let mut current_bytes = 0usize;

        let flush_if_needed = |row_bytes: usize,
                               batches: &mut Vec<SyncChangeSet>,
                               current: &mut SyncChangeSet,
                               current_rows: &mut usize,
                               current_bytes: &mut usize| {
            if *current_rows > 0
                && (*current_rows >= max_rows
                    || current_bytes.saturating_add(row_bytes) > max_bytes)
            {
                batches.push(std::mem::take(current));
                *current_rows = 0;
                *current_bytes = 0;
            }
        };

        for row in &self.tasks {
            let row_bytes = row.estimated_json_bytes();
            flush_if_needed(
                row_bytes,
                &mut batches,
                &mut current,
                &mut current_rows,
                &mut current_bytes,
            );
            current.tasks.push(row.clone());
            current_rows += 1;
            current_bytes = current_bytes.saturating_add(row_bytes);
        }

        for row in &self.recurring_tasks {
            let row_bytes = row.estimated_json_bytes();
            flush_if_needed(
                row_bytes,
                &mut batches,
                &mut current,
                &mut current_rows,
                &mut current_bytes,
            );
            current.recurring_tasks.push(row.clone());
            current_rows += 1;
            current_bytes = current_bytes.saturating_add(row_bytes);
        }

        for row in &self.reminder_records {
            let row_bytes = row.estimated_json_bytes();
            flush_if_needed(
                row_bytes,
                &mut batches,
                &mut current,
                &mut current_rows,
                &mut current_bytes,
            );
            current.reminder_records.push(row.clone());
            current_rows += 1;
            current_bytes = current_bytes.saturating_add(row_bytes);
        }
        for row in &self.time_sessions {
            let row_bytes = row.estimated_json_bytes();
            flush_if_needed(
                row_bytes,
                &mut batches,
                &mut current,
                &mut current_rows,
                &mut current_bytes,
            );
            current.time_sessions.push(row.clone());
            current_rows += 1;
            current_bytes = current_bytes.saturating_add(row_bytes);
        }

        if !current.is_empty() {
            batches.push(current);
        }
        batches
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPullResponse {
    pub server_seq: i64,
    pub has_more: bool,
    pub changes: SyncChangeSet,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushRequest {
    pub device_id: String,
    pub changes: SyncChangeSet,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPushResponse {
    pub server_seq: i64,
    pub accepted: usize,
    pub rejected: usize,
    /// 客户端提交的行落后于服务端时，返回服务端胜出的最新版本供客户端覆盖。
    pub server_wins: SyncChangeSet,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeRequest {
    pub device_id: String,
    pub changes: SyncChangeSet,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeSummary {
    pub uploaded: usize,
    pub updated_on_server: usize,
    pub server_wins: usize,
    pub server_only: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMergeResponse {
    pub server_seq: i64,
    pub summary: SyncMergeSummary,
    /// 合并后需要下发到客户端的行（服务端胜出 + 仅服务端存在）。
    pub remote_changes: SyncChangeSet,
}

/// SSE 推送的轻量级变更通知载荷。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncEventPayload {
    pub server_seq: i64,
    pub device_id: String,
}

/// 统一的 API 错误体。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_task(id: &str, sticky_len: usize) -> SyncTaskRow {
        SyncTaskRow {
            id: id.to_string(),
            description: format!("task-{id}"),
            task_type: TaskType::OneTime,
            status: TaskStatus::Pending,
            created_at: "2026-11-30T09:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: Some("2026-11-30T09:00:00".to_string()),
            deleted_at: None,
            sticky_content: "a".repeat(sticky_len),
            sticky_pos_x: 48.0,
            sticky_pos_y: 76.0,
            sticky_is_open: false,
            sticky_width: 420.0,
            sticky_height: 300.0,
            tags: String::new(),
            priority: 0,
            due_at: None,
            sticky_color: String::new(),
            sort_order: None,
            project: String::new(),
            urgent: false,
            reminder_offsets: Presence::Null,
            is_note: Presence::Null,
        }
    }

    fn make_record(id: &str) -> SyncReminderRecordRow {
        SyncReminderRecordRow {
            id: id.to_string(),
            reminder_id: "r-1".to_string(),
            description: "喝水提醒".to_string(),
            reminder_type: ReminderKind::Recurring,
            trigger_time: "2026-11-30T09:00:00".to_string(),
            close_time: Some("2026-11-30T09:01:00".to_string()),
            action: ReminderAction::Dismissed,
            updated_at: Some("2026-11-30T09:01:00".to_string()),
            deleted_at: None,
        }
    }

    /// v3.1.x 客户端推送的待办行（没有 v3.2.0 新增的列）。
    const LEGACY_TASK_JSON: &str = r#"{
        "id": "t-1", "description": "旧版本", "type": "ONE_TIME", "status": "PENDING",
        "createdAt": "2026-12-01T09:00:00", "completedAt": null, "reminderTime": null,
        "updatedAt": "2026-12-02T09:00:00", "deletedAt": null, "urgent": true
    }"#;

    #[test]
    fn legacy_rows_leave_new_columns_absent_and_inherit_existing_values() {
        let mut incoming: SyncTaskRow = serde_json::from_str(LEGACY_TASK_JSON).unwrap();
        assert!(incoming.reminder_offsets.is_absent());
        let mut existing = make_task("t-1", 0);
        existing.reminder_offsets = Presence::Value("[1440,60]".to_string());
        incoming.inherit_absent_from(&existing);
        assert_eq!(
            incoming.reminder_offsets,
            Presence::Value("[1440,60]".to_string())
        );

        let mut cleared: SyncTaskRow = serde_json::from_str(&LEGACY_TASK_JSON.replace(
            r#""urgent": true"#,
            r#""urgent": true, "reminderOffsets": null"#,
        ))
        .unwrap();
        cleared.inherit_absent_from(&existing);
        assert_eq!(cleared.reminder_offsets, Presence::Null);
    }

    #[test]
    fn legacy_rows_keep_the_note_flag() {
        let mut incoming: SyncTaskRow = serde_json::from_str(LEGACY_TASK_JSON).unwrap();
        assert!(incoming.is_note.is_absent());
        assert!(!incoming.note_flag());
        let mut existing = make_task("t-1", 0);
        existing.is_note = Presence::Value(true);
        incoming.inherit_absent_from(&existing);
        assert!(incoming.note_flag());

        let explicit: SyncTaskRow = serde_json::from_str(
            &LEGACY_TASK_JSON.replace(r#""urgent": true"#, r#""urgent": true, "isNote": false"#),
        )
        .unwrap();
        assert_eq!(explicit.is_note, Presence::Value(false));
        assert!(SYNC_FEATURES.contains(&SYNC_FEATURE_TASK_NOTE));
    }

    #[test]
    fn rows_read_from_a_database_always_carry_new_columns() {
        let json = serde_json::to_value(make_task("t-1", 0)).unwrap();
        assert!(json.get("reminderOffsets").unwrap().is_null());

        let recurring: SyncRecurringTaskRow = serde_json::from_value(serde_json::json!({
            "id": "r-1", "description": "生日", "type": "RECURRING", "status": "PENDING",
            "createdAt": "2026-12-01T09:00:00", "completedAt": null, "intervalMinutes": 1,
            "lastTriggered": null, "nextTrigger": "2027-03-15T09:00:00", "startTime": null,
            "endTime": null, "updatedAt": null, "deletedAt": null, "repeatMode": "YEARLY",
            "scheduleTime": "09:00", "scheduleWeekday": null, "scheduleDay": 15,
            "cronExpression": null, "repeatOptions": "{\"month\":3}"
        }))
        .unwrap();
        let round_trip: SyncRecurringTaskRow =
            serde_json::from_str(&serde_json::to_string(&recurring).unwrap()).unwrap();
        assert_eq!(round_trip, recurring);
        assert_eq!(
            round_trip.repeat_options,
            Presence::Value(r#"{"month":3}"#.to_string())
        );
    }

    #[test]
    fn extension_columns_must_be_small_well_formed_json() {
        let mut task = make_task("t-1", 0);
        assert!(task.validate_extensions().is_ok());
        task.reminder_offsets = Presence::Value("[1440,60,0]".to_string());
        assert!(task.validate_extensions().is_ok());
        task.reminder_offsets = Presence::Value(r#"{"a":1}"#.to_string());
        assert!(task.validate_extensions().is_err());
        task.reminder_offsets = Presence::Value("[1,".to_string());
        assert!(task.validate_extensions().is_err());
        task.reminder_offsets = Presence::Value(format!("[{}]", vec!["1"; 200].join(",")));
        assert!(task
            .validate_extensions()
            .unwrap_err()
            .contains(&MAX_REMINDER_OFFSETS_BYTES.to_string()));
    }

    fn make_session(id: &str) -> SyncTimeSessionRow {
        SyncTimeSessionRow {
            id: id.to_string(),
            task_id: Some("t-1".to_string()),
            description: "写周报".to_string(),
            kind: TimeSessionKind::Pomodoro,
            started_at: "2026-12-07T09:00:00".to_string(),
            ended_at: "2026-12-07T09:25:00".to_string(),
            duration_seconds: 1500,
            planned_seconds: Some(1500),
            completed: true,
            updated_at: Some("2026-12-07T09:25:00".to_string()),
            deleted_at: None,
        }
    }

    #[test]
    fn change_sets_without_time_sessions_stay_compatible() {
        // v3.2.1 及更早版本的变更集没有 timeSessions。
        let legacy: SyncChangeSet =
            serde_json::from_str(r#"{"tasks":[],"recurringTasks":[],"reminderRecords":[]}"#)
                .unwrap();
        assert!(legacy.time_sessions.is_empty());
        // 没有计时记录时不输出该字段，与旧版本的载荷完全一致。
        let json = serde_json::to_value(SyncChangeSet::default()).unwrap();
        assert!(json.get("timeSessions").is_none());

        let set = SyncChangeSet {
            time_sessions: vec![make_session("s-1")],
            ..Default::default()
        };
        assert_eq!(set.total_rows(), 1);
        assert!(!set.is_empty());
        let round_trip: SyncChangeSet =
            serde_json::from_str(&serde_json::to_string(&set).unwrap()).unwrap();
        assert_eq!(round_trip, set);
    }

    #[test]
    fn unknown_session_kinds_are_preserved() {
        let mut row = serde_json::to_value(make_session("s-1")).unwrap();
        row["kind"] = serde_json::json!("FLOW");
        let parsed: SyncTimeSessionRow = serde_json::from_value(row).unwrap();
        assert_eq!(parsed.kind, TimeSessionKind::Unknown("FLOW".to_string()));
        assert_eq!(serde_json::to_value(&parsed).unwrap()["kind"], "FLOW");
    }

    #[test]
    fn split_includes_time_sessions() {
        let mut set = SyncChangeSet::default();
        for i in 0..5 {
            set.time_sessions.push(make_session(&format!("s-{i}")));
        }
        let batches = set.split_into_batches(2, 1024 * 1024);
        assert_eq!(batches.len(), 3);
        let total: usize = batches.iter().map(|b| b.time_sessions.len()).sum();
        assert_eq!(total, 5);
    }

    #[test]
    fn health_from_an_older_server_has_no_sync_features() {
        let health: HealthResponse = serde_json::from_str(
            r#"{"status":"ok","version":"3.1.2","schemaVersion":"3.0.0","chatEnabled":true}"#,
        )
        .unwrap();
        assert!(health.sync_features.is_empty());
    }

    #[test]
    fn split_empty_change_set_returns_no_batches() {
        let batches = SyncChangeSet::default().split_into_batches(200, 1024 * 1024);
        assert!(batches.is_empty());
    }

    #[test]
    fn split_large_dataset_respects_row_limit_and_preserves_all_rows() {
        let mut set = SyncChangeSet::default();
        for i in 0..27 {
            set.tasks.push(make_task(&format!("t-{i}"), 64));
        }
        for i in 0..3284 {
            set.reminder_records.push(make_record(&format!("rec-{i}")));
        }

        let batches = set.split_into_batches(200, 1024 * 1024);
        assert_eq!(batches.len(), 17);
        assert!(batches
            .iter()
            .all(|b| !b.is_empty() && b.total_rows() <= 200));
        let total: usize = batches.iter().map(SyncChangeSet::total_rows).sum();
        assert_eq!(total, 27 + 3284);
        assert_eq!(batches[0].tasks.len(), 27);
        assert_eq!(batches[0].reminder_records.len(), 173);
    }

    #[test]
    fn split_respects_byte_limit_and_keeps_oversized_row() {
        let set = SyncChangeSet {
            tasks: vec![
                make_task("small-1", 100),
                make_task("huge-1", 80_000),
                make_task("small-2", 100),
                make_task("small-3", 100),
            ],
            ..Default::default()
        };

        let batches = set.split_into_batches(200, 4_096);
        assert_eq!(batches.len(), 3);
        assert_eq!(batches[0].tasks.len(), 1);
        assert_eq!(batches[0].tasks[0].id, "small-1");
        assert_eq!(batches[1].tasks.len(), 1);
        assert_eq!(batches[1].tasks[0].id, "huge-1");
        assert_eq!(batches[2].tasks.len(), 2);
        assert_eq!(batches[2].tasks[0].id, "small-2");
        assert_eq!(batches[2].tasks[1].id, "small-3");
    }

    #[test]
    fn windows_release_names_stay_what_3_2_28_clients_require() {
        assert_eq!(WINDOWS_X86_64, "windows-x86_64");
        assert_eq!(
            release_file_name("windows-x86_64", "3.2.29").as_deref(),
            Some("TaskReminderApp_3.2.29_x64_zh-CN.msi")
        );
        assert_eq!(release_upload_suffix("windows-x86_64"), Some(".msi"));
        assert!(is_release_platform(DARWIN_AARCH64));
        assert_eq!(
            release_file_name(DARWIN_AARCH64, "3.2.29").as_deref(),
            Some("TaskReminderApp_3.2.29_aarch64.app.tar.gz")
        );
        assert!(!is_release_platform("darwin-universal"));
        assert!(release_file_name("linux-x86_64", "3.2.29").is_none());
    }
}
