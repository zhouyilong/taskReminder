//! 公开更新分发与管理员版本管理。每次上传使用独立的文件路径和下载 ID。

mod macos_package;
mod upload;

use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::Path;

use axum::{
    body::Body,
    extract::{Path as UrlPath, Query, State},
    http::{header, Method, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{NaiveDateTime, SecondsFormat};
use serde::Deserialize;
use sqlx::{MySql, Row, Transaction};
use task_reminder_core::{
    protocol::{
        is_release_platform, AdminReleaseSummary, LatestReleaseResponse, ReleaseInfo,
        UpdateAdminReleaseRequest,
    },
    version::{compare_versions, parse_version, Version},
};
use tokio::fs::{self, File};
use tokio_util::io::ReaderStream;

use crate::audit::{self, AuditEvent};
use crate::auth::{ClientMeta, ReleaseAdmin};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

pub(super) use upload::upload;

const MAX_NOTES_BYTES: usize = 65535;

#[derive(sqlx::FromRow)]
struct ReleaseRow {
    id: String,
    version: String,
    platform: String,
    file_name: String,
    storage_relpath: String,
    file_size: u64,
    sha256: String,
    notes: String,
    is_published: bool,
    download_count: u64,
    published_at: NaiveDateTime,
}

impl ReleaseRow {
    fn info(self) -> ReleaseInfo {
        ReleaseInfo {
            download_url: format!("/api/v1/updates/download/{}", self.id),
            id: self.id,
            version: self.version,
            platform: self.platform,
            file_name: self.file_name,
            file_size: self.file_size,
            sha256: self.sha256,
            notes: self.notes,
            published_at: self
                .published_at
                .and_utc()
                .to_rfc3339_opts(SecondsFormat::Millis, true),
        }
    }

    fn summary(self, is_latest_published: bool) -> AdminReleaseSummary {
        AdminReleaseSummary {
            is_published: self.is_published,
            is_latest_published,
            download_count: self.download_count,
            release: self.info(),
        }
    }
}

#[derive(Deserialize)]
pub(super) struct LatestQuery {
    platform: String,
    current_version: String,
}

pub(super) async fn latest(
    State(state): State<AppState>,
    Query(query): Query<LatestQuery>,
) -> ServerResult<impl IntoResponse> {
    validate_platform(&query.platform)?;
    let current = parse_version(&query.current_version)
        .map_err(|_| ServerError::BadRequest("当前版本号不是合法的 SemVer".to_string()))?;
    let published = sqlx::query_as::<_, ReleaseRow>(
        "SELECT * FROM app_releases WHERE platform = ? AND is_published = 1",
    )
    .bind(&query.platform)
    .fetch_all(&state.pool)
    .await?;
    let mut latest = sorted_releases(published)?.into_iter();
    let candidate = latest.next();
    let has_update = candidate
        .as_ref()
        .is_some_and(|(version, _)| compare_versions(version, &current).is_gt());
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(LatestReleaseResponse {
            has_update,
            release: candidate.map(|(_, row)| row.info()),
        }),
    ))
}

pub(super) async fn download(
    State(state): State<AppState>,
    UrlPath(id): UrlPath<String>,
    method: Method,
) -> ServerResult<Response> {
    let mut tx = state.pool.begin().await?;
    let release = sqlx::query_as::<_, ReleaseRow>(
        "SELECT * FROM app_releases WHERE id = ? AND is_published = 1 FOR SHARE",
    )
    .bind(&id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(release_not_found)?;
    // 打开文件前持有行锁，避免覆盖或删除在此间隙回收旧文件。
    let path = state
        .config
        .updates_storage_dir
        .join(&release.storage_relpath);
    let file = File::open(path).await.map_err(|err| match err.kind() {
        ErrorKind::NotFound => release_not_found(),
        _ => storage_error(err),
    })?;
    if file.metadata().await.map_err(storage_error)?.len() != release.file_size {
        return Err(ServerError::Internal(format!("更新包大小不匹配: {id}")));
    }
    tx.commit().await?;

    let response = Response::builder()
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, release.file_size)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{}\"", release.file_name),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ETAG, format!("\"{}\"", release.sha256))
        .header("x-content-sha256", release.sha256)
        .body(Body::from_stream(ReaderStream::new(file)))
        .map_err(|err| ServerError::Internal(format!("构造下载响应失败: {err}")))?;
    if method == Method::GET {
        tokio::spawn(async move {
            if let Err(err) = sqlx::query(
                "UPDATE app_releases SET download_count = download_count + 1 WHERE id = ?",
            )
            .bind(&id)
            .execute(&state.pool)
            .await
            {
                tracing::warn!(%id, error = %err, "记录更新包下载次数失败");
            }
        });
    }
    Ok(response)
}

pub(super) async fn list(
    State(state): State<AppState>,
    _admin: ReleaseAdmin,
) -> ServerResult<Json<Vec<AdminReleaseSummary>>> {
    let rows = sqlx::query_as::<_, ReleaseRow>("SELECT * FROM app_releases")
        .fetch_all(&state.pool)
        .await?;
    let mut latest_platforms = HashSet::new();
    let summaries = sorted_releases(rows)?
        .into_iter()
        .map(|(_, row)| {
            let latest = row.is_published && latest_platforms.insert(row.platform.clone());
            row.summary(latest)
        })
        .collect();
    Ok(Json(summaries))
}

/// 更新包操作的审计事件（发布令牌操作记为 `release-token`）。
pub(super) fn release_audit(admin: &ReleaseAdmin, client: &ClientMeta, action: &str) -> AuditEvent {
    match &admin.0 {
        Some(user) => AuditEvent::new(user, client, action),
        None => AuditEvent::anonymous("release-token", client, action),
    }
}

pub(super) async fn patch(
    State(state): State<AppState>,
    admin: ReleaseAdmin,
    client: ClientMeta,
    UrlPath(id): UrlPath<String>,
    Json(request): Json<UpdateAdminReleaseRequest>,
) -> ServerResult<Json<AdminReleaseSummary>> {
    if request.notes.is_none() && request.is_published.is_none() {
        return Err(ServerError::BadRequest(
            "请指定要修改的更新说明或发布状态".to_string(),
        ));
    }
    if let Some(notes) = &request.notes {
        validate_notes(notes)?;
    }

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE app_releases
         SET notes = COALESCE(?, notes),
             published_at = IF(? = TRUE AND is_published = FALSE, UTC_TIMESTAMP(3), published_at),
             is_published = COALESCE(?, is_published),
             updated_at = UTC_TIMESTAMP(3)
         WHERE id = ?",
    )
    .bind(request.notes.as_deref())
    .bind(request.is_published)
    .bind(request.is_published)
    .bind(&id)
    .execute(&mut *tx)
    .await?;
    let summary = admin_summary(&mut tx, &id).await?;
    tx.commit().await?;
    audit::record(
        &state.pool,
        release_audit(&admin, &client, "release.update")
            .target("release", Some(&id))
            .summary(serde_json::json!({
                "version": summary.release.version,
                "platform": summary.release.platform,
                "notesChanged": request.notes.is_some(),
                "isPublished": request.is_published,
            })),
    )
    .await;
    Ok(Json(summary))
}

pub(super) async fn delete(
    State(state): State<AppState>,
    admin: ReleaseAdmin,
    client: ClientMeta,
    UrlPath(id): UrlPath<String>,
) -> ServerResult<StatusCode> {
    let event = release_audit(&admin, &client, "release.delete").target("release", Some(&id));
    // 请求断开后仍完成数据库与文件的清理。
    tokio::spawn(async move {
        let mut tx = state.pool.begin().await?;
        let row = sqlx::query(
            "SELECT storage_relpath, version, platform FROM app_releases WHERE id = ? FOR UPDATE",
        )
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(release_not_found)?;
        let relpath: String = row.try_get("storage_relpath")?;
        let version: String = row.try_get("version")?;
        let platform: String = row.try_get("platform")?;
        sqlx::query("DELETE FROM app_releases WHERE id = ?")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        remove_package(&state.config.updates_storage_dir.join(relpath)).await;
        audit::record(
            &state.pool,
            event.summary(serde_json::json!({ "version": version, "platform": platform })),
        )
        .await;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
    .map_err(join_error)?
}

async fn admin_summary(
    tx: &mut Transaction<'_, MySql>,
    id: &str,
) -> ServerResult<AdminReleaseSummary> {
    let row = sqlx::query_as::<_, ReleaseRow>("SELECT * FROM app_releases WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(release_not_found)?;
    let is_latest = if row.is_published {
        let version = stored_version(&row.version)?;
        let other_versions: Vec<String> = sqlx::query_scalar(
            "SELECT version FROM app_releases WHERE platform = ? AND is_published = 1 AND id <> ?",
        )
        .bind(&row.platform)
        .bind(id)
        .fetch_all(&mut **tx)
        .await?;
        let parsed = other_versions
            .iter()
            .map(|value| stored_version(value))
            .collect::<ServerResult<Vec<_>>>()?;
        !parsed
            .iter()
            .any(|other| compare_versions(other, &version).is_gt())
    } else {
        false
    };
    Ok(row.summary(is_latest))
}

fn sorted_releases(rows: Vec<ReleaseRow>) -> ServerResult<Vec<(Version, ReleaseRow)>> {
    let mut versions = rows
        .into_iter()
        .map(|row| Ok((stored_version(&row.version)?, row)))
        .collect::<ServerResult<Vec<_>>>()?;
    versions.sort_unstable_by(|(left, a), (right, b)| {
        compare_versions(right, left).then_with(|| a.platform.cmp(&b.platform))
    });
    Ok(versions)
}

fn stored_version(value: &str) -> ServerResult<Version> {
    parse_version(value)
        .map_err(|err| ServerError::Internal(format!("存储的版本号无效 {value}: {err}")))
}

fn validate_platform(platform: &str) -> ServerResult<()> {
    if !is_release_platform(platform) {
        return Err(ServerError::BadRequest(
            "更新包平台仅支持 windows-x86_64 与 darwin-aarch64".to_string(),
        ));
    }
    Ok(())
}

fn validate_notes(notes: &str) -> ServerResult<()> {
    if notes.len() > MAX_NOTES_BYTES {
        return Err(ServerError::BadRequest("更新说明过长".to_string()));
    }
    Ok(())
}

fn release_not_found() -> ServerError {
    ServerError::NotFound("更新包不存在或已下架".to_string())
}

fn storage_error(err: std::io::Error) -> ServerError {
    ServerError::Internal(format!("访问更新包存储失败: {err}"))
}

fn join_error(err: tokio::task::JoinError) -> ServerError {
    ServerError::Internal(format!("更新包任务失败: {err}"))
}

async fn remove_package(path: &Path) {
    if let Err(err) = fs::remove_file(path).await {
        if err.kind() != ErrorKind::NotFound {
            tracing::error!(path = %path.display(), error = %err, "回收更新包文件失败");
            return;
        }
    }
    if let Some(dir) = path.parent() {
        // 每次上传使用独立的 UUID 子目录。
        let _ = fs::remove_dir(dir).await;
    }
}
