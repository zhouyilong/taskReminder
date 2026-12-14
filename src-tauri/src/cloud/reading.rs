//! 阅读成长（v3.2.14）：转发 `/api/v1/reading/*` 请求、封面秒传上传与本机缓存，
//! 以及把 SSE `event: reading` 转给前端（`reading-changed`）。
//!
//! 阅读数据只存云端；离线快照由前端存在本机存储里，这里只缓存封面
//! （按哈希存 `<数据目录>/cache/reading-covers`，100 MB 修剪）。

use std::path::PathBuf;

use serde::Serialize;
use task_reminder_core::reading::{ReadingEventPayload, READING_FEATURE_CORE};
use tauri::Emitter;

use super::inventory::{checked_key, InventoryApiResponse};
use super::CloudSyncService;
use crate::errors::AppError;
use crate::paths;

/// 前端收到后重新拉取对应读者（载荷为 [`ReadingEventPayload`]，空为“重新连上，全部重新拉取”）。
pub const READING_CHANGED_EVENT: &str = "reading-changed";
const COVER_CACHE_LIMIT_BYTES: u64 = 100 * 1024 * 1024;

/// 阅读成长是否可用（前端据此显示说明页或离线提示）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStatus {
    /// 云端模式且已登录。
    pub cloud: bool,
    pub user_id: String,
    pub user_name: String,
    /// 连得上服务端。
    pub online: bool,
    /// 服务端声明支持阅读成长。
    pub supported: bool,
}

/// 只允许转发阅读接口：`reading/` 开头，路径与查询串只含安全字符。
pub fn checked_path(path: &str) -> Result<String, AppError> {
    let path = path.trim_start_matches('/');
    let safe = path.starts_with("reading/")
        && !path.contains("..")
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.?=&%".contains(&b));
    if safe {
        Ok(path.to_string())
    } else {
        Err(AppError::Invalid("阅读接口路径无效".to_string()))
    }
}

impl CloudSyncService {
    fn reading_session(&self) -> Result<(String, String), AppError> {
        self.inventory_session()
            .map_err(|_| AppError::Invalid("阅读成长需要云端模式并登录".to_string()))
    }

    pub async fn reading_status(&self) -> Result<ReadingStatus, AppError> {
        let Ok((user_id, user_name)) = self.reading_session() else {
            return Ok(ReadingStatus {
                cloud: false,
                user_id: String::new(),
                user_name: String::new(),
                online: false,
                supported: false,
            });
        };
        let base = self.server_base_url()?;
        let health = self.test_connection(&base).await.ok();
        Ok(ReadingStatus {
            cloud: true,
            user_id,
            user_name,
            online: health.is_some(),
            supported: health.is_some_and(|health| {
                health
                    .reading_features
                    .iter()
                    .any(|f| f == READING_FEATURE_CORE)
            }),
        })
    }

    /// 转发一次阅读接口请求。网络错误返回 `Err`；服务端的业务错误放在结果里。
    pub async fn reading_api(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.reading_api_from(method, path, body, None).await
    }

    /// 同 [`Self::reading_api`]，可带来源（本地接口为 `local-api`，服务端在动态里标“经本地 AI”，v3.2.15）。
    pub async fn reading_api_from(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
        source: Option<&'static str>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.reading_session()?;
        let path = checked_path(path)?;
        self.forward_api(&path, method, body, source).await
    }

    fn reading_cover_dir(&self) -> Result<PathBuf, AppError> {
        Ok(paths::resolve_data_dir(&self.app)?
            .join("cache")
            .join("reading-covers"))
    }

    /// 上传一张（已压缩的）封面：服务端已有同一内容时直接复用。
    pub async fn reading_upload_cover(
        &self,
        bytes: Vec<u8>,
    ) -> Result<task_reminder_core::inventory::InventoryUploadedFile, AppError> {
        self.reading_session()?;
        let dir = self.reading_cover_dir()?;
        self.upload_image("reading/files", &dir, COVER_CACHE_LIMIT_BYTES, bytes)
            .await
    }

    /// 封面字节：先查本机缓存，没有再按读者下载并校验哈希。
    pub async fn reading_cover(&self, reader_id: &str, sha256: &str) -> Result<Vec<u8>, AppError> {
        let reader_id = checked_key(reader_id)?.to_string();
        let dir = self.reading_cover_dir()?;
        self.cached_image(
            &format!("reading/readers/{}/files/{}", reader_id, sha256),
            &dir,
            COVER_CACHE_LIMIT_BYTES,
            sha256,
            || self.reading_session().map(|_| ()),
        )
        .await
    }

    /// SSE `event: reading`；`data` 为空时表示重新连上，前端重新拉取已加载的读者。
    pub(super) fn dispatch_reading_event(&self, data: &str) {
        let payload = serde_json::from_str::<ReadingEventPayload>(data).ok();
        let _ = self.app.emit(READING_CHANGED_EVENT, payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_reading_paths_are_forwarded() {
        assert_eq!(
            checked_path("/reading/readers/abc/logs?year=2026").unwrap(),
            "reading/readers/abc/logs?year=2026"
        );
        assert!(checked_path("inventory/spaces").is_err());
        assert!(checked_path("reading/../admin/users").is_err());
        assert!(checked_path("reading/readers x").is_err());
    }
}
