//! 聊天图片与文件（v3.2.6）：先算 SHA-256 秒传，服务端没有时再上传；下载结果按哈希缓存在本机。
//!
//! 缓存目录 `<数据目录>/cache/chat-files/<sha256>`，写入前校验哈希，总大小超过上限时删除最旧的文件。

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use axum::body::Bytes;
use reqwest::{multipart, Method, StatusCode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use task_reminder_core::chat::{
    is_sha256_hex, normalize_file_name, ChatFileLookupRequest, ChatUploadedFile,
};
use tauri::Emitter;

use super::downloads::DownloadHandle;
use super::{format_network_error, parse_response, status_to_error, CloudSyncService};
use crate::errors::AppError;
use crate::paths;

/// 上传与下载的超时：50 MB 在慢速网络下也够用。
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// 读入内存上传的单个文件上限（服务端上限另行校验）。
const MAX_LOCAL_READ_BYTES: u64 = 1024 * 1024 * 1024;
/// 本机缓存的总大小上限。
pub const CACHE_LIMIT_BYTES: u64 = 500 * 1024 * 1024;

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex_encode(&Sha256::digest(bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn checked_sha(sha256: &str) -> Result<&str, AppError> {
    if is_sha256_hex(sha256) {
        Ok(sha256)
    } else {
        Err(AppError::Invalid("文件哈希无效".to_string()))
    }
}

/// 缓存总大小超过 `limit` 时，按修改时间从旧到新删除，直到不超过上限（`keep` 不删）。
pub fn prune_cache(dir: &Path, limit: u64, keep: &str) -> std::io::Result<u64> {
    let mut files: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        files.push((modified, meta.len(), entry.path()));
    }
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut removed = 0;
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if path.file_name().is_some_and(|name| name == keep) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= size;
            removed += 1;
        }
    }
    Ok(removed)
}

/// 本机缓存中已有且内容完整的文件。
pub(super) fn read_cached(path: &Path, sha256: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok()?;
    if sha256_hex(&bytes) == sha256 {
        Some(bytes)
    } else {
        let _ = std::fs::remove_file(path);
        None
    }
}

/// 写入缓存并按 `limit` 修剪（聊天 500 MB，收纳照片 300 MB）。
pub(super) fn write_cache(
    dir: &Path,
    sha256: &str,
    bytes: &[u8],
    limit: u64,
) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!("{sha256}.part"));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dir.join(sha256))?;
    let _ = prune_cache(dir, limit, sha256);
    Ok(())
}

/// 以网络层拉取请求体的速度报告进度。重建请求（401）时从头计数，最多约 100 次事件。
fn upload_body(bytes: Bytes, progress: impl Fn(usize) + Send + Sync + 'static) -> reqwest::Body {
    let total = bytes.len();
    let mut last = 0;
    let chunks = (0..total).step_by(64 * 1024).map(move |start| {
        let end = (start + 64 * 1024).min(total);
        if end == total || end - last >= total.div_ceil(100) {
            progress(end);
            last = end;
        }
        Ok::<_, std::io::Error>(bytes.slice(start..end))
    });
    reqwest::Body::wrap_stream(futures_util::stream::iter(chunks))
}

/// 文件从哪里取：会话里的消息、本人的收藏（v3.2.17，原消息可能已看不到）、微盘（v3.2.18），
/// 或别人分享的链接（v3.2.23，`token` 为输对提取码后拿到的访问令牌）。
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum ChatFileSource {
    Share {
        share_code: String,
        node_id: String,
        token: String,
    },
    Favorite {
        favorite_id: i64,
    },
    Drive {
        /// `personal` 或会话 ID。
        drive_key: String,
        node_id: String,
    },
    Message {
        conversation_id: String,
        message_id: i64,
    },
}

impl ChatFileSource {
    fn path(&self) -> Result<String, AppError> {
        Ok(match self {
            Self::Share {
                share_code,
                node_id,
                token,
            } => format!(
                "/api/v1/shares/{}/nodes/{}/file?t={}",
                super::chat::path_id(share_code)?,
                super::chat::path_id(node_id)?,
                super::chat::path_id(token)?
            ),
            Self::Favorite { favorite_id } => {
                format!("/api/v1/chat/favorites/{}/file", favorite_id)
            }
            Self::Drive { drive_key, node_id } => format!(
                "/api/v1/drive/spaces/{}/nodes/{}/file",
                super::chat::path_id(drive_key)?,
                super::chat::path_id(node_id)?
            ),
            Self::Message {
                conversation_id,
                message_id,
            } => format!(
                "/api/v1/chat/conversations/{}/messages/{}/file",
                super::chat::path_id(conversation_id)?,
                message_id
            ),
        })
    }
}

impl CloudSyncService {
    fn chat_cache_dir(&self) -> Result<PathBuf, AppError> {
        Ok(paths::resolve_data_dir(&self.app)?
            .join("cache")
            .join("chat-files"))
    }

    /// 发送带访问令牌的请求，401 时换新令牌重发一次。`build` 每次都重新构造请求体。
    pub(super) async fn authed_send<F>(&self, build: F) -> Result<reqwest::Response, AppError>
    where
        F: Fn(&reqwest::Client, &str, &str) -> reqwest::RequestBuilder,
    {
        let base = self.server_base_url()?;
        let token = self.ensure_access_token().await?;
        let client = self.client.get();
        let resp = build(&client, &base, &token)
            .send()
            .await
            .map_err(|e| format_network_error("网络请求失败", &e))?;
        if resp.status() != StatusCode::UNAUTHORIZED {
            return Ok(resp);
        }
        let fresh = self.refresh_token_after_rejected(&token).await?;
        build(&client, &base, &fresh)
            .send()
            .await
            .map_err(|e| format_network_error("网络请求失败", &e))
    }

    /// 上传一个文件：服务端已有同一内容时直接复用（秒传）。
    pub async fn chat_upload(
        &self,
        name: &str,
        bytes: Vec<u8>,
        upload_id: &str,
    ) -> Result<ChatUploadedFile, AppError> {
        self.ensure_chat_session()?;
        if bytes.is_empty() {
            return Err(AppError::Invalid("不能发送空文件".to_string()));
        }
        let name = normalize_file_name(name);
        let (bytes, sha256) = tauri::async_runtime::spawn_blocking(move || {
            let sha = sha256_hex(&bytes);
            (bytes, sha)
        })
        .await
        .map_err(|e| AppError::System(format!("计算文件哈希失败: {}", e)))?;

        let lookup = ChatFileLookupRequest {
            sha256: sha256.clone(),
            size: bytes.len() as i64,
            name: name.clone(),
        };
        let resp = self
            .authed_send(|client, base, token| {
                client
                    .post(format!("{}/api/v1/chat/files/lookup", base))
                    .bearer_auth(token)
                    .json(&lookup)
            })
            .await?;
        if resp.status() != StatusCode::NOT_FOUND {
            return parse_response(resp).await;
        }

        // 缓存一份：自己发的图片不必再下载一次。
        if let Ok(dir) = self.chat_cache_dir() {
            let _ = write_cache(&dir, &sha256, &bytes, CACHE_LIMIT_BYTES);
        }
        let bytes = Bytes::from(bytes);
        let total = bytes.len();
        let resp = self
            .authed_send(|client, base, token| {
                let app = self.app.clone();
                let id = upload_id.to_owned();
                let body = upload_body(bytes.clone(), move |sent| {
                    let _ = app.emit("chat-upload-progress", (&id, sent, total));
                });
                let part = multipart::Part::stream_with_length(body, total as u64)
                    .file_name(name.clone())
                    .mime_str("application/octet-stream")
                    .expect("固定的 MIME 类型有效");
                let form = multipart::Form::new()
                    .text("sha256", sha256.clone())
                    .part("file", part);
                client
                    .post(format!("{}/api/v1/chat/files", base))
                    .bearer_auth(token)
                    .timeout(TRANSFER_TIMEOUT)
                    .multipart(form)
            })
            .await?;
        parse_response(resp).await
    }

    /// 读取本机文件并上传。
    pub async fn chat_upload_path(
        &self,
        path: PathBuf,
        upload_id: &str,
    ) -> Result<ChatUploadedFile, AppError> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        let size = tokio::fs::metadata(&path)
            .await
            .map_err(|e| AppError::Invalid(format!("读取文件失败：{}", e)))?
            .len();
        if size > MAX_LOCAL_READ_BYTES {
            return Err(AppError::Invalid("文件过大，无法发送".to_string()));
        }
        let bytes = tokio::fs::read(&path)
            .await
            .map_err(|e| AppError::Invalid(format!("读取文件失败：{}", e)))?;
        let uploaded = self.chat_upload(&name, bytes, upload_id).await?;
        // 记住原文件的位置，“打开文件夹”时直接定位到它。
        if let Ok(dir) = paths::resolve_data_dir(&self.app) {
            crate::local_files::remember(&dir, &uploaded.sha256, &path);
        }
        Ok(uploaded)
    }

    /// 登记一个可取消的下载，`report` 收到已下载的字节数（v3.2.26）。
    pub fn begin_download(
        &self,
        id: &str,
        report: impl Fn(u64) + Send + Sync + 'static,
    ) -> DownloadHandle {
        self.downloads.begin(id, report)
    }

    pub fn cancel_download(&self, id: &str) -> bool {
        self.downloads.cancel(id)
    }

    /// 取得消息或收藏里的文件内容：先查本机缓存，没有再下载并校验哈希。
    pub async fn chat_file_bytes(
        &self,
        source: &ChatFileSource,
        sha256: &str,
        thumbnail: bool,
    ) -> Result<Vec<u8>, AppError> {
        self.chat_file_download(source, sha256, thumbnail, None)
            .await?
            .ok_or_else(|| AppError::System("下载已取消".to_string()))
    }

    /// 同 [`Self::chat_file_bytes`]；给了 `download` 时报告进度并可取消（v3.2.26），取消时返回 `None`。
    /// 本机已有缓存时不报告进度。
    pub async fn chat_file_download(
        &self,
        source: &ChatFileSource,
        sha256: &str,
        thumbnail: bool,
        download: Option<&DownloadHandle>,
    ) -> Result<Option<Vec<u8>>, AppError> {
        self.ensure_chat_session()?;
        let sha256 = checked_sha(sha256)?.to_string();
        let dir = self.chat_cache_dir()?;
        let cached = dir.join(&sha256);
        if let Some(bytes) = {
            let (path, sha) = (cached.clone(), sha256.clone());
            tauri::async_runtime::spawn_blocking(move || read_cached(&path, &sha))
                .await
                .ok()
                .flatten()
        } {
            // 更新修改时间，让常看的文件不被修剪掉。
            let _ = std::fs::File::options()
                .append(true)
                .open(&cached)
                .and_then(|file| file.set_modified(SystemTime::now()));
            return Ok(Some(bytes));
        }

        let mut path = source.path()?;
        if thumbnail {
            path.push_str(if path.contains('?') {
                "&thumbnail=true"
            } else {
                "?thumbnail=true"
            });
        }
        let request = self.authed_send(|client, base, token| {
            client
                .request(Method::GET, format!("{}{}", base, path))
                .bearer_auth(token)
                .timeout(TRANSFER_TIMEOUT)
        });
        let resp = match download {
            Some(download) => {
                download.started();
                match download.guard(request).await {
                    Some(resp) => resp?,
                    None => return Ok(None),
                }
            }
            None => request.await?,
        };
        if !resp.status().is_success() {
            return Err(status_to_error(resp).await);
        }
        let received = match download {
            Some(download) => download.collect(resp.bytes_stream()).await,
            None => resp.bytes().await.map(|bytes| Some(bytes.to_vec())),
        };
        let Some(bytes) = received.map_err(|e| format_network_error("下载文件失败", &e))?
        else {
            return Ok(None);
        };
        let (bytes, ok) = {
            let expected = sha256.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let ok = sha256_hex(&bytes) == expected;
                (bytes, ok)
            })
            .await
            .map_err(|e| AppError::System(format!("校验文件失败: {}", e)))?
        };
        if !ok {
            return Err(AppError::Sync("文件校验失败，请重试".to_string()));
        }
        if let Err(err) = write_cache(&dir, &sha256, &bytes, CACHE_LIMIT_BYTES) {
            eprintln!("[chat] 缓存聊天文件失败: {}", err);
        }
        Ok(Some(bytes))
    }

    /// 上报“正在输入”（v3.2.6），失败不重试。
    pub async fn chat_typing(&self, conversation_id: &str) -> Result<(), AppError> {
        self.ensure_chat_session()?;
        let path = format!(
            "/api/v1/chat/conversations/{}/typing",
            super::chat::path_id(conversation_id)?
        );
        self.authed_empty(Method::POST, &path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    #[tokio::test]
    async fn upload_reports_actual_bytes_including_partial_final_chunk() {
        use futures_util::StreamExt;
        use http_body_util::BodyExt;
        let data = Bytes::from(vec![42; 3 * 65536 + 1]);
        let (tx, rx) = std::sync::mpsc::channel();
        let body = upload_body(data.clone(), move |sent| tx.send(sent).unwrap());
        let mut stream = body.into_data_stream();
        let mut received = Vec::new();
        while let Some(part) = stream.next().await {
            received.extend_from_slice(&part.unwrap());
            assert_eq!(rx.try_recv().unwrap(), received.len());
        }
        assert_eq!(received, data);
    }

    #[test]
    fn file_sources_map_to_their_own_endpoints() {
        let path = |value: serde_json::Value| {
            serde_json::from_value::<ChatFileSource>(value)
                .map_err(|e| e.to_string())
                .and_then(|source| source.path().map_err(|e| e.to_string()))
        };
        assert_eq!(
            path(json!({ "conversationId": "c1", "messageId": 7 })).unwrap(),
            "/api/v1/chat/conversations/c1/messages/7/file"
        );
        assert!(path(json!({ "conversationId": "../x", "messageId": 7 })).is_err());
        assert_eq!(
            path(json!({ "favoriteId": 3 })).unwrap(),
            "/api/v1/chat/favorites/3/file"
        );
        assert_eq!(
            path(json!({ "driveKey": "personal", "nodeId": "n-1" })).unwrap(),
            "/api/v1/drive/spaces/personal/nodes/n-1/file"
        );
        assert_eq!(
            path(json!({ "shareCode": "Ab12Cd34Ef", "nodeId": "n-1", "token": "0af3" })).unwrap(),
            "/api/v1/shares/Ab12Cd34Ef/nodes/n-1/file?t=0af3"
        );
        assert!(path(json!({ "shareCode": "Ab12", "nodeId": "n", "token": "a&b" })).is_err());
        assert!(path(json!({ "conversationId": "c1" })).is_err());
    }

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(checked_sha("../x").is_err());
    }

    #[test]
    fn cache_is_verified_and_pruned_oldest_first() {
        let dir = tempfile::tempdir().unwrap();
        let a = b"aaaa".to_vec();
        let sha_a = sha256_hex(&a);
        write_cache(dir.path(), &sha_a, &a, CACHE_LIMIT_BYTES).unwrap();
        assert_eq!(read_cached(&dir.path().join(&sha_a), &sha_a), Some(a));
        // 内容被改坏的缓存会被丢弃。
        std::fs::write(dir.path().join(&sha_a), b"bad").unwrap();
        assert_eq!(read_cached(&dir.path().join(&sha_a), &sha_a), None);
        assert!(!dir.path().join(&sha_a).exists());

        let old = dir.path().join("old");
        let new = dir.path().join("new");
        std::fs::write(&old, vec![0u8; 60]).unwrap();
        std::fs::write(&new, vec![0u8; 60]).unwrap();
        let earlier = SystemTime::now() - Duration::from_secs(3600);
        std::fs::File::options()
            .append(true)
            .open(&old)
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        assert_eq!(prune_cache(dir.path(), 100, "new").unwrap(), 1);
        assert!(!old.exists());
        assert!(new.exists());
        // 被保护的文件即使最旧也保留。
        std::fs::write(&old, vec![0u8; 60]).unwrap();
        std::fs::File::options()
            .append(true)
            .open(&old)
            .unwrap()
            .set_modified(earlier)
            .unwrap();
        assert_eq!(prune_cache(dir.path(), 100, "old").unwrap(), 1);
        assert!(old.exists() && !new.exists());
    }
}
