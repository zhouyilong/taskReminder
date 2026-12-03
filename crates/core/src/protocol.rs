//! 客户端与服务端 REST & SSE 协议 DTO 定义。
//!
//! 3 张业务同步行结构（`SyncTaskRow`、`SyncRecurringTaskRow`、`SyncReminderRecordRow`）与
//! SQLite `SYNC_TABLES` 以及 MySQL 业务表字段 1:1 对齐。

use serde::{Deserialize, Serialize};

use crate::kinds::{ReminderAction, ReminderKind, RepeatMode, TaskStatus, TaskType, UserRole};
use crate::lww::effective_compare_time;

/// 当前协议与库结构版本。
pub const SCHEMA_VERSION: &str = "3.0.0";

pub const WINDOWS_X86_64: &str = "windows-x86_64";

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

/// 参与同步的 `tasks` 完整行（22 个同步列，不含本机专用的 `sticky_is_pinned`）。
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
    }
}

/// 参与同步的 `recurring_tasks` 完整行（25 个同步列）。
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

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncChangeSet {
    #[serde(default)]
    pub tasks: Vec<SyncTaskRow>,
    #[serde(default)]
    pub recurring_tasks: Vec<SyncRecurringTaskRow>,
    #[serde(default)]
    pub reminder_records: Vec<SyncReminderRecordRow>,
}

impl SyncChangeSet {
    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty() && self.recurring_tasks.is_empty() && self.reminder_records.is_empty()
    }

    pub fn total_rows(&self) -> usize {
        self.tasks.len() + self.recurring_tasks.len() + self.reminder_records.len()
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
}
