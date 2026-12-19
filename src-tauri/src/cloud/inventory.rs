//! 物品管理（v3.2.9）：转发 `/api/v1/inventory/*` 请求、照片秒传上传与本机缓存、离线快照缓存，
//! 以及把 SSE `event: inventory` 转给前端（`inventory-changed`）。
//!
//! 收纳数据只存云端，本机只缓存：照片按哈希存 `<数据目录>/cache/inventory-photos`（300 MB 修剪），
//! 离线快照按账号存 `<数据目录>/cache/inventory/<用户>/<空间>.json`。

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use reqwest::{multipart, Method, StatusCode};
use serde::Serialize;
use sha2::{Digest, Sha256};
use task_reminder_core::chat::is_sha256_hex;
use task_reminder_core::inventory::{
    photo_mime, InventoryEventPayload, InventoryFileLookup, InventoryUploadedFile,
    INVENTORY_FEATURE_CORE,
};
use tauri::Emitter;
use uuid::Uuid;

use super::chat_files::{read_cached, sha256_hex, write_cache};
use super::{format_network_error, parse_response, CloudSyncService};
use crate::errors::AppError;
use crate::kinds::AppMode;
use crate::paths;

/// 前端收到后补拉对应空间（载荷为 [`InventoryEventPayload`]，空为“重新连上，全部补拉”）。
pub const INVENTORY_CHANGED_EVENT: &str = "inventory-changed";
const PHOTO_CACHE_LIMIT_BYTES: u64 = 300 * 1024 * 1024;
const PHOTO_TIMEOUT: Duration = Duration::from_secs(2 * 60);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// 离线快照文件上限。
const MAX_CACHE_JSON_BYTES: usize = 32 * 1024 * 1024;
/// 本机上传的单张照片上限（前端已压缩；服务端另有上限）。
const MAX_PHOTO_BYTES: usize = 8 * 1024 * 1024;
/// 生成的待办 ID 的命名空间（**不得修改**，否则同一提醒会生成两条）。
const TODO_ID_NAMESPACE: &str = "task-reminder/inventory-todo/v1";

/// 收纳是否可用（前端据此显示说明页或离线提示）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryStatus {
    /// 云端模式且已登录。
    pub cloud: bool,
    pub user_id: String,
    pub user_name: String,
    /// 连得上服务端。
    pub online: bool,
    /// 服务端声明支持收纳（离线时为上次的结果未知，按 `false`）。
    pub supported: bool,
    pub photo_max_bytes: Option<u64>,
    /// 服务端声明的全部能力（如 `inventory.purchase`，v3.2.24）；离线时为空。
    pub features: Vec<String>,
}

/// 转发请求的结果：非 2xx 时 `ok = false`，`body` 为服务端的错误体。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryApiResponse {
    pub status: u16,
    pub ok: bool,
    pub body: serde_json::Value,
}

/// 只允许转发收纳接口：`inventory/` 开头，路径与查询串只含安全字符。
pub fn checked_path(path: &str) -> Result<String, AppError> {
    let path = path.trim_start_matches('/');
    let safe = path.starts_with("inventory/")
        && !path.contains("..")
        && path.len() <= 512
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/-_.?=&%".contains(&b));
    if safe {
        Ok(path.to_string())
    } else {
        Err(AppError::Invalid("收纳接口路径无效".to_string()))
    }
}

pub(super) fn checked_key(key: &str) -> Result<&str, AppError> {
    if !key.is_empty()
        && key.len() <= 64
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        Ok(key)
    } else {
        Err(AppError::Invalid("缓存键无效".to_string()))
    }
}

/// “物品 + 类型 + 日期”确定的待办 ID（SHA-256 前 16 字节标成 v8 UUID），重复点击或多台设备不会生成两条。
pub fn inventory_todo_id(item_id: &str, kind: &str, date: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [TODO_ID_NAMESPACE, item_id, kind, date] {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

impl CloudSyncService {
    pub(super) fn inventory_session(&self) -> Result<(String, String), AppError> {
        let settings = self.db.load_settings()?;
        if settings.app_mode == AppMode::Cloud && !settings.cloud_user_id.trim().is_empty() {
            let name = if settings.cloud_nickname.trim().is_empty() {
                settings.cloud_username.clone()
            } else {
                settings.cloud_nickname.trim().to_string()
            };
            Ok((settings.cloud_user_id, name))
        } else {
            Err(AppError::Invalid("物品管理需要云端模式并登录".to_string()))
        }
    }

    pub async fn inventory_status(&self) -> Result<InventoryStatus, AppError> {
        let Ok((user_id, user_name)) = self.inventory_session() else {
            return Ok(InventoryStatus {
                cloud: false,
                user_id: String::new(),
                user_name: String::new(),
                online: false,
                supported: false,
                photo_max_bytes: None,
                features: Vec::new(),
            });
        };
        let base = self.server_base_url()?;
        match self.test_connection(&base).await {
            Ok(health) => Ok(InventoryStatus {
                cloud: true,
                user_id,
                user_name,
                online: true,
                supported: health
                    .inventory_features
                    .iter()
                    .any(|f| f == INVENTORY_FEATURE_CORE),
                photo_max_bytes: health.inventory_photo_max_bytes,
                features: health.inventory_features.clone(),
            }),
            Err(_) => Ok(InventoryStatus {
                cloud: true,
                user_id,
                user_name,
                online: false,
                supported: false,
                photo_max_bytes: None,
                features: Vec::new(),
            }),
        }
    }

    /// 转发一次收纳接口请求。网络错误返回 `Err`；服务端的业务错误放在结果里（含 410 等状态码）。
    pub async fn inventory_api(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.inventory_api_from(method, path, body, None).await
    }

    /// 同上，`source` 写入请求头 `X-Client-Source`（本地接口为 `local-api`，服务端据此在动态里标注，v3.2.10）。
    pub async fn inventory_api_from(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
        source: Option<&'static str>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.inventory_session()?;
        let path = checked_path(path)?;
        self.forward_api(&path, method, body, source).await
    }

    /// 转发一次已校验过路径的 JSON 请求（收纳与阅读成长共用）。
    pub(super) async fn forward_api(
        &self,
        path: &str,
        method: &str,
        body: Option<serde_json::Value>,
        source: Option<&'static str>,
    ) -> Result<InventoryApiResponse, AppError> {
        let method = Method::from_bytes(method.to_ascii_uppercase().as_bytes())
            .map_err(|_| AppError::Invalid("请求方法无效".to_string()))?;
        let resp = self
            .authed_send(|client, base, token| {
                let mut builder = client
                    .request(method.clone(), format!("{}/api/v1/{}", base, path))
                    .bearer_auth(token)
                    .timeout(REQUEST_TIMEOUT);
                if let Some(source) = source {
                    builder = builder.header("x-client-source", source);
                }
                match body.as_ref() {
                    Some(body) => builder.json(body),
                    None => builder,
                }
            })
            .await?;
        let status = resp.status();
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format_network_error("读取响应失败", &e))?;
        let body = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
        };
        if status == StatusCode::UNAUTHORIZED {
            return Err(AppError::Auth("登录已失效，请重新登录".to_string()));
        }
        Ok(InventoryApiResponse {
            status: status.as_u16(),
            ok: status.is_success(),
            body,
        })
    }

    fn inventory_photo_dir(&self) -> Result<PathBuf, AppError> {
        Ok(paths::resolve_data_dir(&self.app)?
            .join("cache")
            .join("inventory-photos"))
    }

    /// 上传一张（已压缩的）照片：服务端已有同一内容时直接复用。
    pub async fn inventory_upload_photo(
        &self,
        bytes: Vec<u8>,
    ) -> Result<InventoryUploadedFile, AppError> {
        self.inventory_session()?;
        let dir = self.inventory_photo_dir()?;
        self.upload_image("inventory/files", &dir, PHOTO_CACHE_LIMIT_BYTES, bytes)
            .await
    }

    /// 秒传查询 + 上传一张已压缩的图片（收纳照片与阅读封面共用），并先在本机缓存一份。
    pub(super) async fn upload_image(
        &self,
        files_path: &'static str,
        cache_dir: &std::path::Path,
        cache_limit: u64,
        bytes: Vec<u8>,
    ) -> Result<InventoryUploadedFile, AppError> {
        if bytes.is_empty() || bytes.len() > MAX_PHOTO_BYTES {
            return Err(AppError::Invalid("图片为空或过大".to_string()));
        }
        if photo_mime(&bytes[..bytes.len().min(32)]).is_none() {
            return Err(AppError::Invalid(
                "只支持 WebP、JPEG、PNG 格式的图片".to_string(),
            ));
        }
        let (bytes, sha256) = tauri::async_runtime::spawn_blocking(move || {
            let sha = sha256_hex(&bytes);
            (bytes, sha)
        })
        .await
        .map_err(|e| AppError::System(format!("计算图片哈希失败: {}", e)))?;
        // 先缓存一份：自己拍的照片不必再下载。
        let _ = write_cache(cache_dir, &sha256, &bytes, cache_limit);
        let lookup = InventoryFileLookup {
            sha256: sha256.clone(),
            size: bytes.len() as i64,
        };
        let resp = self
            .authed_send(|client, base, token| {
                client
                    .post(format!("{}/api/v1/{}/lookup", base, files_path))
                    .bearer_auth(token)
                    .json(&lookup)
            })
            .await?;
        if resp.status() != StatusCode::NOT_FOUND {
            return parse_response(resp).await;
        }
        let resp = self
            .authed_send(|client, base, token| {
                let part = multipart::Part::bytes(bytes.clone())
                    .file_name("photo")
                    .mime_str("application/octet-stream")
                    .expect("固定的 MIME 类型有效");
                let form = multipart::Form::new()
                    .text("sha256", sha256.clone())
                    .part("file", part);
                client
                    .post(format!("{}/api/v1/{}", base, files_path))
                    .bearer_auth(token)
                    .timeout(PHOTO_TIMEOUT)
                    .multipart(form)
            })
            .await?;
        parse_response(resp).await
    }

    /// 照片字节：先查本机缓存，没有再按空间下载并校验哈希。
    pub async fn inventory_photo(&self, space_id: &str, sha256: &str) -> Result<Vec<u8>, AppError> {
        let space_id = checked_key(space_id)?.to_string();
        let dir = self.inventory_photo_dir()?;
        self.cached_image(
            &format!("inventory/spaces/{}/files/{}", space_id, sha256),
            &dir,
            PHOTO_CACHE_LIMIT_BYTES,
            sha256,
            || self.inventory_session().map(|_| ()),
        )
        .await
    }

    /// 按哈希取图片：先查本机缓存，没有再从 `api_path` 下载并校验哈希（收纳照片与阅读封面共用）。
    pub(super) async fn cached_image(
        &self,
        api_path: &str,
        cache_dir: &std::path::Path,
        cache_limit: u64,
        sha256: &str,
        session: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<Vec<u8>, AppError> {
        if !is_sha256_hex(sha256) {
            return Err(AppError::Invalid("图片标识无效".to_string()));
        }
        let sha256 = sha256.to_string();
        let cached = cache_dir.join(&sha256);
        if let Some(bytes) = {
            let (path, sha) = (cached.clone(), sha256.clone());
            tauri::async_runtime::spawn_blocking(move || read_cached(&path, &sha))
                .await
                .ok()
                .flatten()
        } {
            let _ = std::fs::File::options()
                .append(true)
                .open(&cached)
                .and_then(|file| file.set_modified(SystemTime::now()));
            return Ok(bytes);
        }
        session()?;
        let resp = self
            .authed_send(|client, base, token| {
                client
                    .get(format!("{}/api/v1/{}", base, api_path))
                    .bearer_auth(token)
                    .timeout(PHOTO_TIMEOUT)
            })
            .await?;
        if !resp.status().is_success() {
            return Err(super::status_to_error(resp).await);
        }
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format_network_error("下载图片失败", &e))?
            .to_vec();
        if sha256_hex(&bytes) != sha256 {
            return Err(AppError::Sync("图片校验失败，请重试".to_string()));
        }
        if let Err(err) = write_cache(cache_dir, &sha256, &bytes, cache_limit) {
            eprintln!("[cloud] 缓存图片失败: {}", err);
        }
        Ok(bytes)
    }

    fn inventory_cache_file(&self, key: &str) -> Result<PathBuf, AppError> {
        let (user_id, _) = self.inventory_session()?;
        Ok(paths::resolve_data_dir(&self.app)?
            .join("cache")
            .join("inventory")
            .join(checked_key(&user_id)?)
            .join(format!("{}.json", checked_key(key)?)))
    }

    /// 读本账号的离线缓存（空间列表或某个空间的快照），没有时为 `None`。
    pub fn inventory_cache_load(&self, key: &str) -> Result<Option<String>, AppError> {
        let path = self.inventory_cache_file(key)?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(Some(text)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err.into()),
        }
    }

    pub fn inventory_cache_save(&self, key: &str, json: &str) -> Result<(), AppError> {
        if json.len() > MAX_CACHE_JSON_BYTES {
            return Err(AppError::Invalid("离线缓存过大".to_string()));
        }
        let path = self.inventory_cache_file(key)?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("part");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn inventory_cache_remove(&self, key: &str) -> Result<(), AppError> {
        let path = self.inventory_cache_file(key)?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    /// SSE `event: inventory`；`data` 为空时表示重新连上，前端补拉全部已加载的空间。
    pub(super) fn dispatch_inventory_event(&self, data: &str) {
        let payload = serde_json::from_str::<InventoryEventPayload>(data).ok();
        let _ = self.app.emit(INVENTORY_CHANGED_EVENT, payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inventory_paths_are_forwarded() {
        assert_eq!(
            checked_path("/inventory/spaces/abc/changes?after=3").unwrap(),
            "inventory/spaces/abc/changes?after=3"
        );
        assert!(checked_path("auth/me").is_err());
        assert!(checked_path("inventory/../admin/users").is_err());
        assert!(checked_path("inventory/spaces x").is_err());
        assert!(checked_path("inventory/spaces#frag").is_err());
    }

    #[test]
    fn cache_keys_are_safe() {
        assert!(checked_key("0f8fad5b-d9cb-469f").is_ok());
        assert!(checked_key("../x").is_err());
        assert!(checked_key("").is_err());
    }

    #[test]
    fn todo_id_is_stable_and_distinct() {
        let a = inventory_todo_id("item-1", "expire", "2026-12-31");
        assert_eq!(a, inventory_todo_id("item-1", "expire", "2026-12-31"));
        assert_ne!(a, inventory_todo_id("item-1", "expire", "2027-01-01"));
        assert_ne!(a, inventory_todo_id("item-1", "lent", "2026-12-31"));
        assert_eq!(a.len(), 36);
        assert_eq!(&a[14..15], "8");
    }
}
