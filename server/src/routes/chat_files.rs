//! 后台“聊天文件”管理（v3.2.6）：统计、列表、下载、删除与清理未引用文件。
//!
//! 删除文件只删 `chat_files` 记录与磁盘文件，消息保留，客户端显示“文件已被清理”。

use std::collections::HashSet;
use std::io::ErrorKind;

use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{MySql, QueryBuilder, Row};
use task_reminder_core::chat::like_pattern;
use task_reminder_core::console::{
    AdminChatFile, AdminChatFileStats, ChatFileBatchDeleteRequest, ChatFileDeleteResponse,
    PagedResponse,
};
use task_reminder_core::permissions;
use tokio::fs;

use crate::audit::{self, AuditEvent};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::routes::auth::format_utc_datetime;
use crate::routes::chat::files::{relpath_for, storage_error, stream_file};
use crate::routes::{clamp_page, DEFAULT_PAGE_SIZE};
use crate::state::AppState;

/// 上传后这么久之内即使还没有消息引用，也不算可清理（给发送留出时间）。
pub const ORPHAN_GRACE_HOURS: i64 = 24;
/// 一次批量删除的上限。
const MAX_BATCH: usize = 200;

/// 统计“近期上传”的天数（v3.2.7）。
const RECENT_DAYS: i64 = 7;

fn recent_cutoff() -> NaiveDateTime {
    Utc::now().naive_utc() - Duration::days(RECENT_DAYS)
}

fn grace_cutoff() -> NaiveDateTime {
    Utc::now().naive_utc() - Duration::hours(ORPHAN_GRACE_HOURS)
}

/// 引用数：消息、收藏（v3.2.17）与微盘（v3.2.18，含回收站）都算，原消息被清理后收藏与微盘里的文件仍然保留。
const REF_COUNT: &str = "((SELECT COUNT(*) FROM chat_messages m WHERE m.file_id = f.id)
    + (SELECT COUNT(*) FROM chat_favorites v WHERE v.file_id = f.id)
    + (SELECT COUNT(*) FROM drive_nodes d WHERE d.file_id = f.id))";

pub async fn stats(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<AdminChatFileStats>> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let row = sqlx::query(&format!(
        "SELECT COUNT(*) AS total_count,
                CAST(COALESCE(SUM(f.size + f.thumbnail_size), 0) AS SIGNED) AS total_bytes,
                CAST(COALESCE(SUM(f.kind = 'image'), 0) AS SIGNED) AS image_count,
                CAST(COALESCE(SUM({REF_COUNT} = 0), 0) AS SIGNED) AS orphan_count,
                CAST(COALESCE(SUM(IF({REF_COUNT} = 0, f.size + f.thumbnail_size, 0)), 0) AS SIGNED) AS orphan_bytes,
                CAST(COALESCE(SUM({REF_COUNT} = 0 AND f.last_uploaded_at < ?), 0) AS SIGNED) AS cleanable_count,
                CAST(COALESCE(SUM(IF({REF_COUNT} = 0 AND f.last_uploaded_at < ?, f.size + f.thumbnail_size, 0)), 0) AS SIGNED) AS cleanable_bytes,
                CAST(COALESCE(SUM(IF(f.kind = 'image', f.size + f.thumbnail_size, 0)), 0) AS SIGNED) AS image_bytes,
                CAST(COALESCE(SUM(f.created_at >= ?), 0) AS SIGNED) AS recent_count,
                CAST(COALESCE(SUM(IF(f.created_at >= ?, f.size + f.thumbnail_size, 0)), 0) AS SIGNED) AS recent_bytes,
                MAX(f.last_uploaded_at) AS last_uploaded_at
         FROM chat_files f"
    ))
    .bind(grace_cutoff())
    .bind(grace_cutoff())
    .bind(recent_cutoff())
    .bind(recent_cutoff())
    .fetch_one(&state.pool)
    .await?;
    let last_uploaded_at: Option<NaiveDateTime> = row.try_get("last_uploaded_at")?;
    Ok(Json(AdminChatFileStats {
        total_count: row.try_get("total_count")?,
        total_bytes: row.try_get("total_bytes")?,
        image_count: row.try_get("image_count")?,
        orphan_count: row.try_get("orphan_count")?,
        orphan_bytes: row.try_get("orphan_bytes")?,
        cleanable_count: row.try_get("cleanable_count")?,
        cleanable_bytes: row.try_get("cleanable_bytes")?,
        image_max_bytes: state.config.chat_image_max_bytes,
        file_max_bytes: state.config.chat_file_max_bytes,
        image_bytes: row.try_get("image_bytes")?,
        recent_count: row.try_get("recent_count")?,
        recent_bytes: row.try_get("recent_bytes")?,
        last_uploaded_at: last_uploaded_at.map(format_utc_datetime),
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    /// 文件名或哈希前缀。
    #[serde(default)]
    keyword: Option<String>,
    /// `image` / `file`。
    #[serde(default)]
    kind: Option<String>,
    /// 只看没有消息引用的文件。
    #[serde(default)]
    orphan: Option<bool>,
    /// `created`（默认，最新在前）/ `size`（最大在前）。
    #[serde(default)]
    sort: Option<String>,
}

fn push_filters(qb: &mut QueryBuilder<'_, MySql>, query: &ListQuery) {
    qb.push(" WHERE 1 = 1");
    if let Some(keyword) = query
        .keyword
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        qb.push(" AND (f.original_name LIKE ")
            .push_bind(like_pattern(keyword))
            .push(" ESCAPE '!' OR f.sha256 LIKE ")
            .push_bind(format!(
                "{}%",
                keyword.to_ascii_lowercase().replace(['%', '_', '!'], "")
            ))
            .push(")");
    }
    if let Some(kind) = query
        .kind
        .as_deref()
        .filter(|k| matches!(*k, "image" | "file"))
    {
        qb.push(" AND f.kind = ").push_bind(kind.to_string());
    }
    if query.orphan == Some(true) {
        qb.push(format!(" AND {REF_COUNT} = 0"));
    }
}

pub async fn list(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<ListQuery>,
) -> ServerResult<Json<PagedResponse<AdminChatFile>>> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let (page, page_size) =
        clamp_page(query.page.or(Some(1)), query.page_size).unwrap_or((1, DEFAULT_PAGE_SIZE));

    let mut count = QueryBuilder::new("SELECT COUNT(*) FROM chat_files f");
    push_filters(&mut count, &query);
    let total: i64 = count.build().fetch_one(&state.pool).await?.try_get(0)?;

    let mut qb = QueryBuilder::new(format!(
        "SELECT f.id, f.original_name, f.size, f.mime, f.kind, f.sha256, f.uploaded_by,
                u.username, u.nickname, f.created_at, f.last_uploaded_at,
                {REF_COUNT} AS ref_count,
                (SELECT MAX(m.created_at) FROM chat_messages m WHERE m.file_id = f.id) AS last_referenced_at
         FROM chat_files f
         LEFT JOIN users u ON u.id = f.uploaded_by"
    ));
    push_filters(&mut qb, &query);
    qb.push(match query.sort.as_deref() {
        Some("size") => " ORDER BY f.size DESC, f.id",
        _ => " ORDER BY f.created_at DESC, f.id",
    });
    qb.push(" LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let rows = qb.build().fetch_all(&state.pool).await?;
    let items = rows
        .iter()
        .map(|row| {
            let username: Option<String> = row.try_get("username")?;
            let nickname: Option<String> = row.try_get("nickname")?;
            let uploader_name = match (nickname, username) {
                (Some(nick), _) if !nick.trim().is_empty() => Some(nick.trim().to_string()),
                (_, name) => name,
            };
            Ok(AdminChatFile {
                id: row.try_get("id")?,
                name: row.try_get("original_name")?,
                size: row.try_get("size")?,
                mime: row.try_get("mime")?,
                kind: row.try_get("kind")?,
                sha256: row.try_get("sha256")?,
                uploaded_by: row.try_get("uploaded_by")?,
                uploader_name,
                created_at: format_utc_datetime(row.try_get("created_at")?),
                last_uploaded_at: format_utc_datetime(row.try_get("last_uploaded_at")?),
                ref_count: row.try_get("ref_count")?,
                last_referenced_at: row
                    .try_get::<Option<NaiveDateTime>, _>("last_referenced_at")?
                    .map(format_utc_datetime),
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    }))
}

pub async fn download(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<String>,
) -> ServerResult<Response> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let row = sqlx::query(
        "SELECT storage_relpath, size, mime, sha256, original_name FROM chat_files WHERE id = ?",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("文件不存在".to_string()))?;
    stream_file(
        &state.config.chat_files_storage_dir,
        &row.try_get::<String, _>("storage_relpath")?,
        row.try_get("size")?,
        &row.try_get::<String, _>("mime")?,
        &row.try_get::<String, _>("sha256")?,
        &row.try_get::<String, _>("original_name")?,
    )
    .await
}

/// 删除文件记录后再删磁盘文件；同一内容在此间隙又被上传（新记录）时保留磁盘文件。
async fn delete_one(state: &AppState, id: &str) -> ServerResult<Option<(String, i64)>> {
    let mut tx = state.pool.begin().await?;
    let Some(row) =
        sqlx::query("SELECT sha256, size + thumbnail_size AS size, original_name FROM chat_files WHERE id = ? FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
    else {
        return Ok(None);
    };
    let sha256: String = row.try_get("sha256")?;
    let size: i64 = row.try_get("size")?;
    let name: String = row.try_get("original_name")?;
    sqlx::query("DELETE FROM chat_files WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    let reuploaded = sqlx::query("SELECT 1 FROM chat_files WHERE sha256 = ?")
        .bind(&sha256)
        .fetch_optional(&state.pool)
        .await?
        .is_some();
    if !reuploaded {
        let path = state
            .config
            .chat_files_storage_dir
            .join(relpath_for(&sha256));
        for file in [&path, &path.with_extension("preview.jpg")] {
            match fs::remove_file(file).await {
                Ok(()) => {}
                Err(err) if err.kind() == ErrorKind::NotFound => {}
                Err(err) => return Err(storage_error(err)),
            }
        }
        if let Some(dir) = path.parent() {
            let _ = fs::remove_dir(dir).await;
        }
    }
    Ok(Some((name, size)))
}

async fn delete_many(
    state: &AppState,
    ids: &[String],
) -> ServerResult<(ChatFileDeleteResponse, Vec<String>)> {
    let mut result = ChatFileDeleteResponse::default();
    let mut names = Vec::new();
    for id in ids {
        if let Some((name, size)) = delete_one(state, id).await? {
            result.deleted_count += 1;
            result.freed_bytes += size;
            names.push(name);
        }
    }
    Ok((result, names))
}

fn normalize_ids(ids: &[String]) -> ServerResult<Vec<String>> {
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids
        .iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .collect();
    if ids.is_empty() {
        return Err(ServerError::BadRequest("请选择要删除的文件".to_string()));
    }
    if ids.len() > MAX_BATCH {
        return Err(ServerError::BadRequest(format!(
            "一次最多删除 {MAX_BATCH} 个文件"
        )));
    }
    Ok(ids)
}

fn audit_event(
    auth: &AuthUser,
    client: &ClientMeta,
    action: &str,
    target: Option<&str>,
    result: &ChatFileDeleteResponse,
    names: &[String],
) -> AuditEvent {
    AuditEvent::new(auth, client, action)
        .target("chat_file", target)
        .summary(json!({
            "deletedCount": result.deleted_count,
            "freedBytes": result.freed_bytes,
            "names": names.iter().take(20).collect::<Vec<_>>(),
        }))
}

pub async fn delete(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(id): Path<String>,
) -> ServerResult<Json<ChatFileDeleteResponse>> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let (result, names) = delete_many(&state, std::slice::from_ref(&id)).await?;
    if result.deleted_count == 0 {
        return Err(ServerError::NotFound("文件不存在".to_string()));
    }
    audit::record(
        &state.pool,
        audit_event(
            &auth,
            &client,
            "chat_file.delete",
            Some(&id),
            &result,
            &names,
        ),
    )
    .await;
    Ok(Json(result))
}

pub async fn batch_delete(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Json(payload): Json<ChatFileBatchDeleteRequest>,
) -> ServerResult<Json<ChatFileDeleteResponse>> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let ids = normalize_ids(&payload.ids)?;
    let (result, names) = delete_many(&state, &ids).await?;
    audit::record(
        &state.pool,
        audit_event(&auth, &client, "chat_file.delete", None, &result, &names),
    )
    .await;
    Ok(Json(result))
}

/// 一键清理：没有任何消息、收藏或微盘引用、且上传超过 24 小时的文件。
pub async fn cleanup(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
) -> ServerResult<Json<ChatFileDeleteResponse>> {
    auth.require(permissions::CHAT_FILES_MANAGE)?;
    let ids: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT f.id FROM chat_files f WHERE {REF_COUNT} = 0 AND f.last_uploaded_at < ?"
    ))
    .bind(grace_cutoff())
    .fetch_all(&state.pool)
    .await?;
    // 删除前逐个复查引用：清理期间刚被发出的文件不删。
    let mut result = ChatFileDeleteResponse::default();
    let mut names = Vec::new();
    for id in ids {
        let references: Option<i64> = sqlx::query_scalar(&format!(
            "SELECT {REF_COUNT} FROM chat_files f WHERE f.id = ?"
        ))
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?;
        if references != Some(0) {
            continue;
        }
        if let Some((name, size)) = delete_one(&state, &id).await? {
            result.deleted_count += 1;
            result.freed_bytes += size;
            names.push(name);
        }
    }
    audit::record(
        &state.pool,
        audit_event(&auth, &client, "chat_file.cleanup", None, &result, &names),
    )
    .await;
    Ok(Json(result))
}
