//! 微盘（v3.2.18）：转发 `/api/v1/drive/*` 请求，把 SSE `event: drive` 转给前端（`drive-changed`）。
//!
//! 上传、下载与本机缓存复用聊天文件（`chat_files.rs`）：微盘文件与聊天共用一份存储。

use serde::Serialize;
use task_reminder_core::chat::ChatFileLimits;
use task_reminder_core::drive::{DriveEventPayload, CHAT_FEATURE_DRIVE};
use task_reminder_core::drive_share::CHAT_FEATURE_DRIVE_SHARE;
use tauri::Emitter;

use super::inventory::InventoryApiResponse;
use super::CloudSyncService;
use crate::errors::AppError;

/// 前端收到后重新拉取对应微盘（载荷为 [`DriveEventPayload`]，空为“重新连上，全部重新拉取”）。
pub const DRIVE_CHANGED_EVENT: &str = "drive-changed";

/// 微盘是否可用（前端据此显示说明页或离线提示）。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveStatus {
    /// 云端模式且已登录。
    pub cloud: bool,
    pub user_id: String,
    /// 连得上服务端。
    pub online: bool,
    /// 服务端声明支持微盘。
    pub supported: bool,
    /// 单个图片与文件的大小上限。
    pub file_limits: Option<ChatFileLimits>,
    /// 服务端支持分享链接（v3.2.23）。
    pub share_supported: bool,
    /// 连接的服务器地址（不带末尾 `/`）：服务端没有配置分享地址时，用它拼出分享链接。
    pub server_url: String,
}

/// 只允许转发微盘接口：`drive/` 开头，路径与查询串只含安全字符。
fn checked_path(path: &str) -> Result<String, AppError> {
    let path = path.trim_start_matches('/');
    let safe = path.starts_with("drive/")
        && !path.contains("..")
        && path.len() <= 2048
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.?=&%".contains(&b));
    if safe {
        Ok(path.to_string())
    } else {
        Err(AppError::Invalid("微盘接口路径无效".to_string()))
    }
}

impl CloudSyncService {
    fn drive_session(&self) -> Result<String, AppError> {
        self.inventory_session()
            .map(|(user_id, _)| user_id)
            .map_err(|_| AppError::Invalid("微盘需要云端模式并登录".to_string()))
    }

    pub async fn drive_status(&self) -> Result<DriveStatus, AppError> {
        let Ok(user_id) = self.drive_session() else {
            return Ok(DriveStatus::default());
        };
        let base = self.server_base_url()?;
        let health = self.test_connection(&base).await.ok();
        let declares = |feature: &str| {
            health
                .as_ref()
                .is_some_and(|h| h.chat_features.iter().any(|f| f == feature))
        };
        Ok(DriveStatus {
            cloud: true,
            user_id,
            online: health.is_some(),
            supported: declares(CHAT_FEATURE_DRIVE),
            share_supported: declares(CHAT_FEATURE_DRIVE_SHARE),
            server_url: base.trim_end_matches('/').to_string(),
            file_limits: health.and_then(|h| h.chat_file_limits),
        })
    }

    /// 转发一次微盘接口请求。网络错误返回 `Err`；服务端的业务错误放在结果里。
    pub async fn drive_api(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.drive_session()?;
        let path = checked_path(path)?;
        self.forward_api(&path, method, body, None).await
    }

    /// SSE `event: drive`；`data` 为空时表示重新连上，前端重新拉取已打开的微盘。
    pub(super) fn dispatch_drive_event(&self, data: &str) {
        let payload = serde_json::from_str::<DriveEventPayload>(data).ok();
        let _ = self.app.emit(DRIVE_CHANGED_EVENT, payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_drive_paths_are_forwarded() {
        assert_eq!(
            checked_path("/drive/spaces/personal/chat-files?q=%E5%91%A8").unwrap(),
            "drive/spaces/personal/chat-files?q=%E5%91%A8"
        );
        assert!(checked_path("chat/conversations").is_err());
        assert!(checked_path("drive/../admin/users").is_err());
        assert!(checked_path("drive/spaces x").is_err());
    }
}
