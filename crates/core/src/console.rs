//! Web 管理后台（v3.1.0）专用 REST DTO：角色、会话、概览、数据维护与审计日志。
//!
//! 同步协议（`/sync/*`）不受影响，`SCHEMA_VERSION` 保持不变。

use serde::{Deserialize, Serialize};

use crate::protocol::SyncChangeSet;

/// 分页响应。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PagedResponse<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub page_size: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleSummary {
    pub key: String,
    pub name: String,
    pub description: String,
    /// 有效权限集合（`admin` 为全部权限点）。
    pub permissions: Vec<String>,
    pub is_system: bool,
    pub user_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateRoleRequest {
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub permissions: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateRoleRequest {
    pub name: Option<String>,
    pub description: Option<String>,
    pub permissions: Option<Vec<String>>,
}

/// 登录会话（设备）信息。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub created_at: String,
    pub last_used_at: String,
    pub expires_at: String,
    pub is_current: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RevokeSessionsResponse {
    pub revoked: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewRelease {
    pub version: String,
    pub platform: String,
    pub published_at: String,
}

/// 后台概览（`GET /admin/overview`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminOverview {
    pub server_version: String,
    pub schema_version: String,
    pub started_at: String,
    pub uptime_seconds: i64,
    pub data_access_enabled: bool,
    pub business_timezone: String,
    pub user_count: i64,
    pub enabled_user_count: i64,
    pub disabled_user_count: i64,
    pub admin_count: i64,
    pub active_users_7d: i64,
    pub online_session_count: i64,
    pub task_count: i64,
    pub recurring_count: i64,
    pub record_count: i64,
    pub latest_releases: Vec<OverviewRelease>,
    /// v3.2.9：物品管理统计（关闭收纳时为空）；旧服务端不返回该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory: Option<crate::inventory::InventoryStats>,
    /// v3.2.14：阅读成长统计（关闭时为空）；旧服务端不返回该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading: Option<crate::reading::ReadingStats>,
}

/// 指定账号的数据概况（`GET /admin/users/{id}/data/summary`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDataSummary {
    pub task_count: i64,
    pub completed_task_count: i64,
    pub recurring_count: i64,
    pub paused_recurring_count: i64,
    pub record_count: i64,
    pub trash_task_count: i64,
    pub trash_recurring_count: i64,
    pub trash_record_count: i64,
    pub last_updated_at: Option<String>,
    pub sync_seq: i64,
    /// v3.2.9：账号所在的收纳家庭（不含物品内容）；旧服务端不返回该字段。
    #[serde(default)]
    pub inventory_families: Vec<crate::inventory::UserFamilyInfo>,
}

/// 后台编辑待办与便签（字段省略表示不修改；时间与文本类字段传空字符串表示清空）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminTaskPatch {
    /// 界面打开时看到的 `updatedAt`；与当前值不一致时返回 409。
    pub expected_updated_at: Option<String>,
    pub description: Option<String>,
    pub completed: Option<bool>,
    pub reminder_time: Option<String>,
    pub due_at: Option<String>,
    pub tags: Option<Vec<String>>,
    pub project: Option<String>,
    pub priority: Option<i64>,
    pub urgent: Option<bool>,
    pub sticky_color: Option<String>,
    pub sticky_content: Option<String>,
}

/// 后台编辑循环提醒（不支持修改重复规则）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminRecurringPatch {
    pub expected_updated_at: Option<String>,
    pub description: Option<String>,
    pub tags: Option<Vec<String>>,
    pub is_paused: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataBatchAction {
    /// 待办：标记完成。
    Complete,
    /// 待办：取消完成。
    Uncomplete,
    /// 循环提醒：暂停。
    Pause,
    /// 循环提醒：恢复。
    Resume,
    /// 删除到回收站（写墓碑）。
    Delete,
    /// 从回收站恢复。
    Restore,
    /// 永久删除（仅回收站中的条目，写过期墓碑）。
    Purge,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBatchRequest {
    pub ids: Vec<String>,
    pub action: DataBatchAction,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordsCleanupRequest {
    /// 删除 `trigger_time` 早于该时间的全部提醒记录（`YYYY-MM-DDTHH:MM[:SS]`）。
    pub before: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBatchResponse {
    pub affected: usize,
    pub server_seq: i64,
}

/// 审计日志条目。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogEntry {
    pub id: u64,
    pub actor_user_id: Option<String>,
    pub actor_username: String,
    pub action: String,
    pub target_type: String,
    pub target_user_id: Option<String>,
    pub target_username: Option<String>,
    pub target_id: Option<String>,
    pub summary: Option<serde_json::Value>,
    pub ip: String,
    pub user_agent: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedUser {
    pub id: String,
    pub username: String,
    pub nickname: String,
}

/// 账号业务数据导出（含墓碑，结构与同步变更集一致）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDataExport {
    pub schema_version: String,
    pub exported_at: String,
    pub user: ExportedUser,
    pub server_seq: i64,
    pub changes: SyncChangeSet,
}

/// 后台“聊天文件”列表项（v3.2.6）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminChatFile {
    pub id: String,
    /// 首次上传时的文件名。
    pub name: String,
    pub size: i64,
    pub mime: String,
    /// `image` 或 `file`。
    pub kind: String,
    pub sha256: String,
    pub uploaded_by: Option<String>,
    pub uploader_name: Option<String>,
    pub created_at: String,
    pub last_uploaded_at: String,
    /// 引用该文件的消息条数（未撤回）。
    pub ref_count: i64,
    pub last_referenced_at: Option<String>,
}

/// 后台“聊天文件”统计（v3.2.6）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminChatFileStats {
    pub total_count: i64,
    pub total_bytes: i64,
    pub image_count: i64,
    /// 没有任何消息引用的文件（含刚上传、还没发出的）。
    pub orphan_count: i64,
    pub orphan_bytes: i64,
    /// 可以一键清理的：没有引用且上传超过保护期。
    pub cleanable_count: i64,
    pub cleanable_bytes: i64,
    /// 图片与文件的大小上限（字节）。
    pub image_max_bytes: u64,
    pub file_max_bytes: u64,
    /// v3.2.7：图片占用的空间。
    #[serde(default)]
    pub image_bytes: i64,
    /// v3.2.7：近 7 天上传的文件数与大小。
    #[serde(default)]
    pub recent_count: i64,
    #[serde(default)]
    pub recent_bytes: i64,
    /// v3.2.7：最近一次上传时间（UTC RFC 3339）。
    #[serde(default)]
    pub last_uploaded_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileBatchDeleteRequest {
    pub ids: Vec<String>,
}

/// 删除或清理聊天文件的结果。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileDeleteResponse {
    pub deleted_count: i64,
    pub freed_bytes: i64,
}
