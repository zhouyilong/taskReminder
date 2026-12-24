//! 家庭日历（v3.2.27）的网络请求：登录信息、服务端能力、请求转发，以及把 SSE 事件交给
//! [`crate::family::FamilyService`]。数据与缓存都在那边。

use task_reminder_core::family::{FamilyEventPayload, FAMILY_FEATURE_CORE};
use task_reminder_core::inventory::InventoryEventPayload;
use tauri::Manager;

use super::inventory::InventoryApiResponse;
use super::CloudSyncService;
use crate::errors::AppError;
use crate::state::AppState;

/// 只允许转发家庭日历接口：`family/` 开头，路径与查询串只含安全字符。
pub fn checked_path(path: &str) -> Result<String, AppError> {
    let path = path.trim_start_matches('/');
    let safe = path.starts_with("family/")
        && !path.contains("..")
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.?=&%".contains(&b));
    if safe {
        Ok(path.to_string())
    } else {
        Err(AppError::Invalid("家庭日历接口路径无效".to_string()))
    }
}

/// 当前登录的账号；服务器或账号变化后镜像须清空。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilySession {
    pub server: String,
    pub user_id: String,
    pub user_name: String,
}

impl CloudSyncService {
    /// 云端模式且已登录时的账号，否则为 None。
    pub fn family_session(&self) -> Option<FamilySession> {
        let (user_id, user_name) = self.inventory_session().ok()?;
        Some(FamilySession {
            server: self.server_base_url().ok()?,
            user_id,
            user_name,
        })
    }

    /// 与云端的连接正常（正在同步也算）。
    pub fn is_online(&self) -> bool {
        self.get_status()
            .is_ok_and(|status| matches!(status.state.as_str(), "connected" | "syncing"))
    }

    /// 服务端是否支持家庭日历。连不上时返回错误。
    pub async fn family_supported(&self) -> Result<bool, AppError> {
        let base = self.server_base_url()?;
        let health = self.test_connection(&base).await?;
        Ok(health
            .family_features
            .iter()
            .any(|f| f == FAMILY_FEATURE_CORE))
    }

    /// 转发一次家庭日历请求；`source` 为请求来源（本地接口带 `local-api`，服务端据此标注动态）。网络错误返回 `Err`；服务端的业务错误放在结果里。
    pub async fn family_request(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
        source: Option<&'static str>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.inventory_session()
            .map_err(|_| AppError::Invalid("家庭日历需要云端模式并登录".to_string()))?;
        let path = checked_path(path)?;
        self.forward_api(&path, method, body, source).await
    }

    /// SSE `event: family`；`data` 为空时表示重新连上，全部核对一次。只登记，不在读流里等待。
    pub(super) fn dispatch_family_event(&self, data: &str) {
        let Some(state) = self.app.try_state::<AppState>() else {
            return;
        };
        match serde_json::from_str::<FamilyEventPayload>(data) {
            Ok(payload) => state.family.on_board_event(&payload.space_id, payload.seq),
            Err(_) => state.family.request_refresh_all(),
        }
    }

    /// 物品管理的成员变化（加入、退出、改名、解散）会影响家人与家庭列表。
    pub(super) fn dispatch_family_members(&self, data: &str) {
        let changed = serde_json::from_str::<InventoryEventPayload>(data)
            .is_ok_and(|payload| matches!(payload.kind.as_str(), "members" | "removed"));
        if changed {
            if let Some(state) = self.app.try_state::<AppState>() {
                state.family.request_refresh_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_family_paths_are_forwarded() {
        assert_eq!(
            checked_path("/family/spaces/abc/activities?before=3").unwrap(),
            "family/spaces/abc/activities?before=3"
        );
        assert!(checked_path("inventory/spaces").is_err());
        assert!(checked_path("family/../admin/users").is_err());
        assert!(checked_path("family/spaces x").is_err());
    }
}
