//! 收纳照片：秒传查询、上传（只收 WebP / JPEG / PNG，前端已压缩）与按空间鉴权下载。
//!
//! 同一内容只存一份：`<INVENTORY_FILES_STORAGE_DIR>/<哈希前两位>/<哈希>`。下载须该空间有物品引用此文件
//! （`inventory_item_files`，含回收站里的物品）。未被引用超过 24 小时的文件由清理任务删除。

use axum::{
    extract::{
        multipart::{Field, MultipartError},
        Multipart, Path, State,
    },
    http::StatusCode,
    response::Response,
    Json,
};
use sha2::{Digest, Sha256};
use sqlx::Row;
use task_reminder_core::chat::is_sha256_hex;
use task_reminder_core::inventory::{photo_mime, InventoryFileLookup, InventoryUploadedFile};
use tempfile::{NamedTempFile, TempPath};
use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
};

use super::{now_utc, require_member, InventoryUser};
use crate::error::{ServerError, ServerResult};
use crate::routes::chat::files::{relpath_for, stream_file};
use crate::state::AppState;

const HEAD_BYTES: usize = 32;
/// 每 10 秒最多上传的文件数（一件物品 6 张照片 × 大图与缩略图）。
const UPLOADS_PER_10S: usize = 30;

pub(crate) fn storage_error(err: std::io::Error) -> ServerError {
    ServerError::Internal(format!("访问收纳照片存储失败: {err}"))
}

fn too_large(state: &AppState) -> ServerError {
    ServerError::PayloadTooLarge(format!(
        "照片不能超过 {} MB",
        state.config.inventory_photo_max_bytes / 1024 / 1024
    ))
}

async fn find(state: &AppState, sha256: &str) -> ServerResult<Option<(i64, String)>> {
    let row = sqlx::query("SELECT size, mime FROM inventory_files WHERE sha256 = ?")
        .bind(sha256)
        .fetch_optional(&state.pool)
        .await?;
    row.map(|row| Ok((row.try_get("size")?, row.try_get("mime")?)))
        .transpose()
}

async fn touch(state: &AppState, sha256: &str, user_id: &str) -> ServerResult<()> {
    sqlx::query(
        "UPDATE inventory_files SET last_uploaded_at = ?, uploaded_by = ? WHERE sha256 = ?",
    )
    .bind(now_utc())
    .bind(user_id)
    .bind(sha256)
    .execute(&state.pool)
    .await?;
    Ok(())
}

/// `POST /inventory/files/lookup`：服务端已有同一内容时不必再上传。
pub async fn lookup_file(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Json(body): Json<InventoryFileLookup>,
) -> ServerResult<Json<InventoryUploadedFile>> {
    let sha256 = body.sha256.trim().to_ascii_lowercase();
    if !is_sha256_hex(&sha256) {
        return Err(ServerError::BadRequest("文件哈希格式无效".to_string()));
    }
    let (size, mime) = find(&state, &sha256)
        .await?
        .filter(|(size, _)| *size == body.size)
        .ok_or_else(|| ServerError::NotFound("服务端还没有这张照片".to_string()))?;
    let path = state
        .config
        .inventory_files_storage_dir
        .join(relpath_for(&sha256));
    if !fs::try_exists(&path).await.unwrap_or(false) {
        return Err(ServerError::NotFound("服务端还没有这张照片".to_string()));
    }
    touch(&state, &sha256, &auth.user_id).await?;
    Ok(Json(InventoryUploadedFile {
        sha256,
        size,
        mime,
        deduplicated: true,
    }))
}

struct Staged {
    path: TempPath,
    size: i64,
    sha256: String,
    head: Vec<u8>,
}

async fn stage(state: &AppState, mut field: Field<'_>) -> ServerResult<Staged> {
    let root = state.config.inventory_files_storage_dir.join("tmp");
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
        if size > state.config.inventory_photo_max_bytes {
            return Err(too_large(state));
        }
        if head.len() < HEAD_BYTES {
            let take = (HEAD_BYTES - head.len()).min(chunk.len());
            head.extend_from_slice(&chunk[..take]);
        }
        file.write_all(&chunk).await.map_err(storage_error)?;
        hash.update(&chunk);
    }
    if size == 0 {
        return Err(ServerError::BadRequest("照片不能为空".to_string()));
    }
    file.sync_all().await.map_err(storage_error)?;
    Ok(Staged {
        path,
        size: size as i64,
        sha256: hex::encode(hash.finalize()),
        head,
    })
}

fn multipart_error(error: MultipartError) -> ServerError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ServerError::PayloadTooLarge("上传请求超过大小限制".to_string())
    } else {
        ServerError::BadRequest("上传表单不完整或格式无效".to_string())
    }
}

/// `POST /inventory/files`：multipart（`file` 必填，`sha256` 必填且须与内容一致）。
pub async fn upload_file(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    mut multipart: Multipart,
) -> ServerResult<(StatusCode, Json<InventoryUploadedFile>)> {
    if !state
        .inventory_upload_limiter
        .try_acquire(&auth.user_id, UPLOADS_PER_10S)
    {
        return Err(ServerError::TooManyRequests(
            "上传过于频繁，请稍后再试".to_string(),
        ));
    }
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
    let staged = staged.ok_or_else(|| ServerError::BadRequest("请选择照片".to_string()))?;
    if expected.as_deref() != Some(staged.sha256.as_str()) {
        return Err(ServerError::BadRequest(
            "照片校验失败（内容与哈希不一致），请重试".to_string(),
        ));
    }
    let mime = photo_mime(&staged.head)
        .ok_or_else(|| ServerError::BadRequest("只支持 WebP、JPEG、PNG 格式的照片".to_string()))?;
    let sha256 = staged.sha256.clone();
    let final_path = state
        .config
        .inventory_files_storage_dir
        .join(relpath_for(&sha256));
    if find(&state, &sha256).await?.is_some() && fs::try_exists(&final_path).await.unwrap_or(false)
    {
        touch(&state, &sha256, &auth.user_id).await?;
        return Ok((
            StatusCode::OK,
            Json(InventoryUploadedFile {
                sha256,
                size: staged.size,
                mime: mime.to_string(),
                deduplicated: true,
            }),
        ));
    }
    let dir = final_path.parent().expect("文件总在哈希前缀目录下");
    fs::create_dir_all(dir).await.map_err(storage_error)?;
    staged
        .path
        .persist(&final_path)
        .map_err(|err| storage_error(err.error))?;
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_files (sha256, size, mime, uploaded_by, created_at, last_uploaded_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON DUPLICATE KEY UPDATE last_uploaded_at = VALUES(last_uploaded_at), uploaded_by = VALUES(uploaded_by)",
    )
    .bind(&sha256)
    .bind(staged.size)
    .bind(mime)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&state.pool)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(InventoryUploadedFile {
            sha256,
            size: staged.size,
            mime: mime.to_string(),
            deduplicated: false,
        }),
    ))
}

/// `GET /inventory/spaces/{id}/files/{sha256}`：该空间有物品引用此照片时才能下载。
pub async fn download_file(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, sha256)): Path<(String, String)>,
) -> ServerResult<Response> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let sha256 = sha256.to_ascii_lowercase();
    if !is_sha256_hex(&sha256) {
        return Err(ServerError::NotFound("照片不存在".to_string()));
    }
    let referenced: Option<String> = sqlx::query_scalar(
        "SELECT sha256 FROM inventory_item_files WHERE sha256 = ? AND space_id = ? LIMIT 1",
    )
    .bind(&sha256)
    .bind(&space_id)
    .fetch_optional(&state.pool)
    .await?;
    if referenced.is_none() {
        return Err(ServerError::NotFound("照片不存在".to_string()));
    }
    let (size, mime) = find(&state, &sha256)
        .await?
        .ok_or_else(|| ServerError::NotFound("照片已被清理".to_string()))?;
    let extension = mime.rsplit('/').next().unwrap_or("bin");
    stream_file(
        &state.config.inventory_files_storage_dir,
        &relpath_for(&sha256),
        size,
        &mime,
        &sha256,
        &format!("{}.{}", &sha256[..12], extension),
    )
    .await
}
