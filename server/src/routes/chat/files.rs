//! 聊天图片与文件（v3.2.6）：秒传查询、上传、按消息鉴权下载，以及“正在输入”。
//!
//! 同一内容（SHA-256）只存一份：`<CHAT_FILES_STORAGE_DIR>/<哈希前两位>/<哈希>`，`chat_files.sha256` 唯一。
//! 消息经 `chat_messages.file_id` 引用文件；下载必须经过一条本人可见、未撤回的消息。

use std::io::ErrorKind;
use std::path::{Path as FsPath, PathBuf};

use axum::{
    body::Body,
    extract::{
        multipart::{Field, MultipartError},
        Multipart, Path, Query, State,
    },
    http::{header, StatusCode},
    response::Response,
    Json,
};
use sha2::{Digest, Sha256};
use sqlx::Row;
use task_reminder_core::chat::{
    detect_image_mime, is_sha256_hex, normalize_file_name, ChatEventPayload, ChatFileLimits,
    ChatFileLookupRequest, ChatMessageType, ChatUploadedFile,
};
use tempfile::{NamedTempFile, TempPath};
use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
};
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use super::messages::{fetch_rows, visible_messages};
use super::{now_utc, recipient_ids, require_access, user_display_name, ChatUser};
use crate::config::ServerConfig;
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 识别图片格式只需要文件头。
const HEAD_BYTES: usize = 32;
pub(crate) const OCTET_STREAM: &str = "application/octet-stream";

pub fn file_limits(config: &ServerConfig) -> ChatFileLimits {
    ChatFileLimits {
        image_max_bytes: config.chat_image_max_bytes,
        file_max_bytes: config.chat_file_max_bytes,
    }
}

/// 文件当前可以发成的消息类型：图片格式且不超过图片上限的是图片，其余按文件。
fn effective_kind(mime: &str, size: i64, config: &ServerConfig) -> ChatMessageType {
    if mime.starts_with("image/") && size as u64 <= config.chat_image_max_bytes {
        ChatMessageType::Image
    } else {
        ChatMessageType::File
    }
}

fn ensure_size(size: i64, config: &ServerConfig) -> ServerResult<()> {
    if size <= 0 {
        return Err(ServerError::BadRequest("文件不能为空".to_string()));
    }
    if size as u64 > config.chat_file_max_bytes {
        return Err(ServerError::PayloadTooLarge(format!(
            "文件不能超过 {} MB",
            config.chat_file_max_bytes / 1024 / 1024
        )));
    }
    Ok(())
}

/// 文件相对存储目录的路径。
pub(crate) fn relpath_for(sha256: &str) -> String {
    format!("{}/{}", &sha256[..2], sha256)
}

pub(crate) fn storage_error(err: std::io::Error) -> ServerError {
    ServerError::Internal(format!("访问聊天文件存储失败: {err}"))
}

fn join_error(err: tokio::task::JoinError) -> ServerError {
    ServerError::Internal(format!("聊天文件任务失败: {err}"))
}

fn upload_limited(state: &AppState, user_id: &str) -> ServerResult<()> {
    if state
        .chat_upload_limiter
        .try_acquire(user_id, state.config.chat_rate_limit_per_10s)
    {
        Ok(())
    } else {
        Err(ServerError::TooManyRequests(
            "上传过于频繁，请稍后再试".to_string(),
        ))
    }
}

/// 发送图片 / 文件消息前校验文件存在、类型匹配。
pub(super) async fn require_sendable(
    state: &AppState,
    file_id: &str,
    msg_type: ChatMessageType,
) -> ServerResult<()> {
    let row = sqlx::query("SELECT mime, size FROM chat_files WHERE id = ?")
        .bind(file_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::BadRequest("文件不存在或已被清理，请重新上传".to_string()))?;
    let mime: String = row.try_get("mime")?;
    let size: i64 = row.try_get("size")?;
    ensure_size(size, &state.config)?;
    if msg_type == ChatMessageType::Image
        && effective_kind(&mime, size, &state.config) != ChatMessageType::Image
    {
        return Err(ServerError::BadRequest(
            "该文件不是可直接显示的图片，请作为文件发送".to_string(),
        ));
    }
    Ok(())
}

struct StoredFile {
    id: String,
    size: i64,
    mime: String,
}

async fn find_by_sha(state: &AppState, sha256: &str) -> ServerResult<Option<StoredFile>> {
    let row = sqlx::query("SELECT id, size, mime FROM chat_files WHERE sha256 = ?")
        .bind(sha256)
        .fetch_optional(&state.pool)
        .await?;
    row.map(|row| {
        Ok(StoredFile {
            id: row.try_get("id")?,
            size: row.try_get("size")?,
            mime: row.try_get("mime")?,
        })
    })
    .transpose()
}

async fn touch(state: &AppState, id: &str) -> ServerResult<()> {
    sqlx::query("UPDATE chat_files SET last_uploaded_at = ? WHERE id = ?")
        .bind(now_utc())
        .bind(id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

fn uploaded(
    state: &AppState,
    file: StoredFile,
    name: String,
    sha256: String,
    deduplicated: bool,
) -> ChatUploadedFile {
    ChatUploadedFile {
        kind: effective_kind(&file.mime, file.size, &state.config),
        id: file.id,
        name,
        size: file.size,
        mime: file.mime,
        sha256,
        deduplicated,
    }
}

/// 秒传：服务端已有同一内容（哈希与大小都一致）时直接返回文件，不必再上传。
pub async fn lookup_file(
    State(state): State<AppState>,
    ChatUser(_auth): ChatUser,
    Json(payload): Json<ChatFileLookupRequest>,
) -> ServerResult<Json<ChatUploadedFile>> {
    let sha256 = payload.sha256.trim().to_ascii_lowercase();
    if !is_sha256_hex(&sha256) {
        return Err(ServerError::BadRequest("文件哈希格式无效".to_string()));
    }
    ensure_size(payload.size, &state.config)?;
    let file = find_by_sha(&state, &sha256)
        .await?
        .filter(|file| file.size == payload.size)
        .ok_or_else(|| ServerError::NotFound("服务端还没有这个文件".to_string()))?;
    // 存储中的文件被手工删掉时退回到正常上传。
    let path = state
        .config
        .chat_files_storage_dir
        .join(relpath_for(&sha256));
    if !fs::try_exists(&path).await.unwrap_or(false) {
        return Err(ServerError::NotFound("服务端还没有这个文件".to_string()));
    }
    touch(&state, &file.id).await?;
    let name = normalize_file_name(&payload.name);
    Ok(Json(uploaded(&state, file, name, sha256, true)))
}

struct Staged {
    path: TempPath,
    size: i64,
    sha256: String,
    head: Vec<u8>,
    name: String,
}

/// 上传文件（multipart：`file` 必填，`sha256` 可选，填写时须与内容一致）。
pub async fn upload_file(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    mut multipart: Multipart,
) -> ServerResult<(StatusCode, Json<ChatUploadedFile>)> {
    upload_limited(&state, &auth.user_id)?;
    let mut staged: Option<Staged> = None;
    let mut expected: Option<String> = None;
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name().unwrap_or_default() {
            "file" if staged.is_none() => staged = Some(stage(&state, field).await?),
            "sha256" if expected.is_none() => {
                let text = field.text().await.map_err(multipart_error)?;
                expected = Some(text.trim().to_ascii_lowercase());
            }
            _ => {
                return Err(ServerError::BadRequest(
                    "包含未知或重复的上传字段".to_string(),
                ))
            }
        }
    }
    let staged = staged.ok_or_else(|| ServerError::BadRequest("请选择文件".to_string()))?;
    if expected.is_some_and(|expected| expected != staged.sha256) {
        return Err(ServerError::BadRequest(
            "文件校验失败（内容与哈希不一致），请重试".to_string(),
        ));
    }
    let user_id = auth.user_id.clone();
    // 落盘与入库在独立任务里完成，请求中途断开也不会留下半截状态。
    let task_state = state.clone();
    let (file, sha256, name, deduplicated) =
        tokio::spawn(async move { persist(&task_state, staged, &user_id).await })
            .await
            .map_err(join_error)??;
    let status = if deduplicated {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((
        status,
        Json(uploaded(&state, file, name, sha256, deduplicated)),
    ))
}

async fn stage(state: &AppState, mut field: Field<'_>) -> ServerResult<Staged> {
    let name = normalize_file_name(field.file_name().unwrap_or_default());
    let root = state.config.chat_files_storage_dir.join("tmp");
    fs::create_dir_all(&root).await.map_err(storage_error)?;
    let (file, path) = NamedTempFile::with_suffix_in(".part", &root)
        .map_err(storage_error)?
        .into_parts();
    let mut file = File::from_std(file);
    let mut hash = Sha256::new();
    let mut size: u64 = 0;
    let mut head = Vec::with_capacity(HEAD_BYTES);
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        size += chunk.len() as u64;
        if size > state.config.chat_file_max_bytes {
            return Err(ServerError::PayloadTooLarge(format!(
                "文件不能超过 {} MB",
                state.config.chat_file_max_bytes / 1024 / 1024
            )));
        }
        if head.len() < HEAD_BYTES {
            let take = (HEAD_BYTES - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..take]);
        }
        file.write_all(&chunk).await.map_err(storage_error)?;
        hash.update(&chunk);
    }
    if size == 0 {
        return Err(ServerError::BadRequest("文件不能为空".to_string()));
    }
    file.sync_all().await.map_err(storage_error)?;
    Ok(Staged {
        path,
        size: size as i64,
        sha256: hex::encode(hash.finalize()),
        head,
        name,
    })
}

async fn persist(
    state: &AppState,
    staged: Staged,
    user_id: &str,
) -> ServerResult<(StoredFile, String, String, bool)> {
    let sha256 = staged.sha256.clone();
    let final_path: PathBuf = state
        .config
        .chat_files_storage_dir
        .join(relpath_for(&sha256));
    if let Some(existing) = find_by_sha(state, &sha256).await? {
        if fs::try_exists(&final_path).await.unwrap_or(false) {
            touch(state, &existing.id).await?;
            return Ok((existing, sha256, staged.name, true));
        }
    }
    let dir = final_path.parent().expect("文件总在哈希前缀目录下");
    fs::create_dir_all(dir).await.map_err(storage_error)?;
    // 同一内容并发上传时 rename 只是以相同内容覆盖，结果一致。
    staged
        .path
        .persist(&final_path)
        .map_err(|err| storage_error(err.error))?;

    let mime = detect_image_mime(&staged.head).unwrap_or(OCTET_STREAM);
    let kind = if mime == OCTET_STREAM {
        ChatMessageType::File
    } else {
        ChatMessageType::Image
    };
    let thumbnail = if effective_kind(mime, staged.size, &state.config) == ChatMessageType::Image {
        super::thumbnail::create(final_path).await
    } else {
        None
    };
    let now = now_utc();
    sqlx::query(
        "INSERT INTO chat_files
           (id, sha256, size, mime, kind, original_name, storage_relpath, uploaded_by, created_at, last_uploaded_at, thumbnail_sha256, thumbnail_size)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON DUPLICATE KEY UPDATE last_uploaded_at = VALUES(last_uploaded_at),
             thumbnail_sha256 = VALUES(thumbnail_sha256), thumbnail_size = VALUES(thumbnail_size)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&sha256)
    .bind(staged.size)
    .bind(mime)
    .bind(kind.as_str())
    .bind(&staged.name)
    .bind(relpath_for(&sha256))
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(thumbnail.as_ref().map(|(hash, _)| hash))
    .bind(thumbnail.as_ref().map_or(0, |(_, size)| *size))
    .execute(&state.pool)
    .await?;
    let stored = find_by_sha(state, &sha256)
        .await?
        .ok_or_else(|| ServerError::Internal("写入聊天文件记录失败".to_string()))?;
    Ok((stored, sha256, staged.name, false))
}

fn multipart_error(error: MultipartError) -> ServerError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ServerError::PayloadTooLarge("上传请求超过大小限制".to_string())
    } else {
        ServerError::BadRequest("上传表单不完整或格式无效".to_string())
    }
}

/// `Content-Disposition` 的文件名：ASCII 回退名 + RFC 5987 编码的原名。
pub(crate) fn content_disposition(name: &str) -> String {
    let fallback: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{:02X}", b)
            }
        })
        .collect();
    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}

/// 以流的形式返回存储中的文件。
pub(crate) async fn stream_file(
    root: &FsPath,
    relpath: &str,
    size: i64,
    mime: &str,
    sha256: &str,
    name: &str,
) -> ServerResult<Response> {
    let file = File::open(root.join(relpath))
        .await
        .map_err(|err| match err.kind() {
            ErrorKind::NotFound => ServerError::NotFound("文件已被清理".to_string()),
            _ => storage_error(err),
        })?;
    // 只有识别出的图片按原类型返回，其余一律按二进制下载，避免被当成网页执行。
    let content_type = if mime.starts_with("image/") {
        mime
    } else {
        OCTET_STREAM
    };
    Response::builder()
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, size)
        .header(header::CONTENT_DISPOSITION, content_disposition(name))
        .header(
            header::CACHE_CONTROL,
            "private, max-age=31536000, immutable",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ETAG, format!("\"{sha256}\""))
        .header("x-content-sha256", sha256)
        .body(Body::from_stream(ReaderStream::new(file)))
        .map_err(|err| ServerError::Internal(format!("构造下载响应失败: {err}")))
}

#[derive(serde::Deserialize)]
pub struct DownloadQuery {
    #[serde(default)]
    pub(super) thumbnail: bool,
}

/// 下载消息里的图片或文件：须为会话成员，消息对本人可见且未撤回。
pub async fn download_file(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path((id, message_id)): Path<(String, i64)>,
    Query(query): Query<DownloadQuery>,
) -> ServerResult<Response> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let mut qb = visible_messages(&access, &auth.user_id);
    qb.push(" AND id = ");
    qb.push_bind(message_id);
    qb.push(" AND recalled_at IS NULL");
    let message = fetch_rows(&state.pool, qb)
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("消息不存在".to_string()))?;
    let attachment = message
        .attachment
        .ok_or_else(|| ServerError::NotFound("这条消息没有文件".to_string()))?;
    serve_attachment(&state, &attachment.id, &attachment.name, query.thumbnail).await
}

/// 返回一个聊天文件（或它的缩略图）；调用方已校验访问权限。
pub(super) async fn serve_attachment(
    state: &AppState,
    file_id: &str,
    name: &str,
    thumbnail: bool,
) -> ServerResult<Response> {
    let row =
        sqlx::query("SELECT storage_relpath, size, mime, sha256, thumbnail_sha256, thumbnail_size FROM chat_files WHERE id = ?")
            .bind(file_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| ServerError::NotFound("文件已被清理".to_string()))?;
    let path: String = row.try_get("storage_relpath")?;
    if thumbnail {
        let hash: Option<String> = row.try_get("thumbnail_sha256")?;
        let hash = hash.ok_or_else(|| ServerError::NotFound("没有缩略图".to_string()))?;
        return stream_file(
            &state.config.chat_files_storage_dir,
            &format!("{path}.preview.jpg"),
            row.try_get("thumbnail_size")?,
            "image/jpeg",
            &hash,
            "preview.jpg",
        )
        .await;
    }
    stream_file(
        &state.config.chat_files_storage_dir,
        &path,
        row.try_get("size")?,
        &row.try_get::<String, _>("mime")?,
        &row.try_get::<String, _>("sha256")?,
        name,
    )
    .await
}

/// “正在输入”：转发给会话里的其他在线成员，不落库；同一人同一会话 2 秒内只转发一次。
pub async fn typing(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<StatusCode> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    if !state
        .typing_throttle
        .allow(&format!("{}:{}", auth.user_id, access.id))
    {
        return Ok(StatusCode::NO_CONTENT);
    }
    let user_name = user_display_name(&state.pool, &auth.user_id).await?;
    let ids: Vec<String> = recipient_ids(&state, &access.id, access.kind)
        .await?
        .into_iter()
        .filter(|user_id| user_id != &auth.user_id)
        .collect();
    state.events.publish_chat_to_users(
        &ids,
        ChatEventPayload::Typing {
            conversation_id: access.id.clone(),
            user_id: auth.user_id.clone(),
            user_name,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_disposition_keeps_unicode_names_safely() {
        let header = content_disposition("报告 v1.pdf");
        assert!(header.starts_with("attachment; filename=\"___v1.pdf\""));
        assert!(header.contains("filename*=UTF-8''%E6%8A%A5%E5%91%8A%20v1.pdf"));
        assert!(!content_disposition("a\"b").contains("a\"b"));
    }

    #[test]
    fn files_are_sharded_by_hash_prefix() {
        let sha = "ab".repeat(32);
        assert_eq!(relpath_for(&sha), format!("ab/{sha}"));
    }
}
