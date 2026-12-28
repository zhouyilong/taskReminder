use std::collections::HashSet;

use axum::{
    extract::{
        multipart::{Field, MultipartError},
        Multipart, State,
    },
    http::StatusCode,
    Json,
};
use sha2::{Digest, Sha256};
use task_reminder_core::{
    protocol::{release_file_name, release_upload_suffix, AdminReleaseSummary, WINDOWS_X86_64},
    version::parse_version,
};
use tempfile::{NamedTempFile, TempPath};
use tokio::{
    fs::{self, File},
    io::AsyncWriteExt,
};
use uuid::Uuid;

use super::{
    admin_summary, join_error, remove_package, storage_error, validate_platform, MAX_NOTES_BYTES,
};
use crate::{
    audit,
    auth::{ClientMeta, ReleaseAdmin},
    error::ServerError,
    error::ServerResult,
    state::AppState,
};
use serde_json::json;

struct StagedFile {
    path: TempPath,
    size: u64,
    sha256: String,
    upload_name: String,
}

struct ReleaseUpload {
    file: StagedFile,
    version: String,
    platform: String,
    notes: String,
    published: bool,
    overwrite: bool,
}

pub(in crate::routes) async fn upload(
    State(state): State<AppState>,
    admin: ReleaseAdmin,
    client: ClientMeta,
    multipart: Multipart,
) -> ServerResult<(StatusCode, Json<AdminReleaseSummary>)> {
    let upload = read_upload(&state, multipart).await?;
    let uploaded_by = admin.user_id();
    let pool = state.pool.clone();
    // 文件与数据库更新在同一任务内完成，请求断开时也能完成清理。
    let result = tokio::spawn(async move { publish_upload(&state, upload, uploaded_by).await })
        .await
        .map_err(join_error)??;
    let release = &result.1 .0.release;
    audit::record(
        &pool,
        super::release_audit(&admin, &client, "release.upload")
            .target("release", Some(&release.id))
            .summary(json!({
                "version": release.version,
                "platform": release.platform,
                "fileName": release.file_name,
                "fileSize": release.file_size,
                "isPublished": result.1 .0.is_published,
            })),
    )
    .await;
    Ok(result)
}

async fn read_upload(state: &AppState, mut multipart: Multipart) -> ServerResult<ReleaseUpload> {
    let mut seen = HashSet::new();
    let mut file = None;
    let mut version = None;
    let mut platform = WINDOWS_X86_64.to_string();
    let mut notes = String::new();
    let mut published = true;
    let mut overwrite = false;

    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        let name = field.name().unwrap_or_default().to_string();
        if !seen.insert(name.clone()) {
            return Err(ServerError::BadRequest(format!("表单字段重复: {name}")));
        }
        match name.as_str() {
            "file" => file = Some(stage_file(state, field).await?),
            "version" => version = Some(read_text(field, 32).await?),
            "platform" => platform = read_text(field, 32).await?,
            "notes" => notes = read_text(field, MAX_NOTES_BYTES).await?,
            "is_published" => published = read_flag(field).await?,
            "overwrite" => overwrite = read_flag(field).await?,
            _ => return Err(ServerError::BadRequest("包含未知的上传字段".to_string())),
        }
    }

    let version = version.ok_or_else(|| ServerError::BadRequest("缺少版本号".to_string()))?;
    parse_version(&version)
        .ok()
        .filter(|parsed| parsed.build.is_empty())
        .ok_or_else(|| {
            ServerError::BadRequest("版本号须为合法的 SemVer，可带预发布后缀".to_string())
        })?;
    validate_platform(&platform)?;
    let file = file.ok_or_else(|| ServerError::BadRequest("请选择安装包".to_string()))?;
    let suffix = release_upload_suffix(&platform).expect("平台已校验");
    if !file.upload_name.to_ascii_lowercase().ends_with(suffix) {
        let message = if platform == WINDOWS_X86_64 {
            "请选择 .msi 安装包"
        } else {
            "请选择 .tar.gz 更新包"
        };
        return Err(ServerError::BadRequest(message.to_string()));
    }
    let path = file.path.to_path_buf();
    let check_platform = platform.clone();
    let check_version = version.clone();
    let checked = tokio::task::spawn_blocking(move || {
        if check_platform == WINDOWS_X86_64 {
            if msi::open(&path)
                .is_ok_and(|package| package.package_type() == msi::PackageType::Installer)
            {
                Ok(())
            } else {
                Err(ServerError::BadRequest(
                    "文件不是有效的 MSI 安装包".to_string(),
                ))
            }
        } else {
            super::macos_package::validate(&path, &check_version)
        }
    })
    .await
    .map_err(join_error)?;
    checked?;

    Ok(ReleaseUpload {
        file,
        version,
        platform,
        notes,
        published,
        overwrite,
    })
}

async fn stage_file(state: &AppState, mut field: Field<'_>) -> ServerResult<StagedFile> {
    // 平台字段可能在文件之后才出现，后缀与内容等全部字段读完再按平台校验。
    let upload_name = field.file_name().unwrap_or_default().to_string();

    let root = &state.config.updates_storage_dir;
    fs::create_dir_all(root).await.map_err(storage_error)?;
    let (file, path) = NamedTempFile::with_suffix_in(".tmp", root)
        .map_err(storage_error)?
        .into_parts();
    let mut file = File::from_std(file);
    let mut hash = Sha256::new();
    let mut size = 0;
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        size += chunk.len() as u64;
        if size > state.config.updates_max_upload_bytes as u64 {
            return Err(ServerError::PayloadTooLarge(
                "安装包超过上传大小限制".to_string(),
            ));
        }
        file.write_all(&chunk).await.map_err(storage_error)?;
        hash.update(&chunk);
    }
    if size == 0 {
        return Err(ServerError::BadRequest("安装包不能为空".to_string()));
    }
    file.sync_all().await.map_err(storage_error)?;
    Ok(StagedFile {
        path,
        size,
        sha256: hex::encode(hash.finalize()),
        upload_name,
    })
}

async fn read_text(mut field: Field<'_>, max_bytes: usize) -> ServerResult<String> {
    let mut bytes = Vec::new();
    while let Some(chunk) = field.chunk().await.map_err(multipart_error)? {
        if chunk.len() > max_bytes - bytes.len() {
            return Err(ServerError::BadRequest("上传表单字段过长".to_string()));
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes)
        .map_err(|_| ServerError::BadRequest("上传表单必须使用 UTF-8".to_string()))
}

async fn read_flag(field: Field<'_>) -> ServerResult<bool> {
    read_text(field, 5)
        .await?
        .parse()
        .map_err(|_| ServerError::BadRequest("发布和覆盖选项必须为 true 或 false".to_string()))
}

fn multipart_error(error: MultipartError) -> ServerError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ServerError::PayloadTooLarge("上传请求超过大小限制".to_string())
    } else {
        ServerError::BadRequest("上传表单不完整或格式无效".to_string())
    }
}

async fn publish_upload(
    state: &AppState,
    upload: ReleaseUpload,
    uploaded_by: Option<String>,
) -> ServerResult<(StatusCode, Json<AdminReleaseSummary>)> {
    let id = Uuid::new_v4().to_string();
    let file_name = release_file_name(&upload.platform, &upload.version)
        .ok_or_else(|| ServerError::BadRequest("更新包平台无效".to_string()))?;
    let relpath = format!("{}/{}/{id}/{file_name}", upload.platform, upload.version);
    let final_path = state.config.updates_storage_dir.join(&relpath);

    let mut tx = state.pool.begin().await?;
    // MySQL 通过版本/平台唯一键串行化同一版本的发布，包括并发首次上传。
    sqlx::query(
        "INSERT INTO app_releases
         (id, version, platform, file_name, storage_relpath, file_size, sha256, notes,
          is_published, uploaded_by, published_at, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, UTC_TIMESTAMP(3), UTC_TIMESTAMP(3), UTC_TIMESTAMP(3))
         ON DUPLICATE KEY UPDATE id = app_releases.id",
    )
    .bind(&id)
    .bind(&upload.version)
    .bind(&upload.platform)
    .bind(&file_name)
    .bind(&relpath)
    .bind(upload.file.size)
    .bind(&upload.file.sha256)
    .bind(&upload.notes)
    .bind(upload.published)
    .bind(&uploaded_by)
    .execute(&mut *tx)
    .await?;
    let (stored_id, stored_relpath): (String, String) = sqlx::query_as(
        "SELECT id, storage_relpath FROM app_releases WHERE version = ? AND platform = ? FOR UPDATE",
    )
    .bind(&upload.version)
    .bind(&upload.platform)
    .fetch_one(&mut *tx)
    .await?;
    let replaced = stored_id != id;
    if replaced {
        if !upload.overwrite {
            return Err(ServerError::Conflict("该平台的版本已存在".to_string()));
        }
        sqlx::query(
            "UPDATE app_releases
             SET id = ?, file_name = ?, storage_relpath = ?, file_size = ?, sha256 = ?, notes = ?,
                 is_published = ?, uploaded_by = ?, download_count = 0,
                 published_at = UTC_TIMESTAMP(3), updated_at = UTC_TIMESTAMP(3)
             WHERE id = ?",
        )
        .bind(&id)
        .bind(&file_name)
        .bind(&relpath)
        .bind(upload.file.size)
        .bind(&upload.file.sha256)
        .bind(&upload.notes)
        .bind(upload.published)
        .bind(uploaded_by)
        .bind(&stored_id)
        .execute(&mut *tx)
        .await?;
    }

    let summary = admin_summary(&mut tx, &id).await?;
    let dir = final_path.parent().expect("每个更新包都有独立的目录");
    fs::create_dir_all(dir).await.map_err(storage_error)?;
    if let Err(error) = upload.file.path.persist(&final_path) {
        let _ = fs::remove_dir(dir).await;
        return Err(storage_error(error.error));
    }
    if let Err(error) = tx.commit().await {
        // COMMIT 响应丢失时，用锁定读等待原事务结束再决定是否清理文件。
        let stored = async {
            let mut check = state.pool.begin().await?;
            let result = sqlx::query_scalar::<_, String>(
                "SELECT id FROM app_releases WHERE id = ? FOR SHARE",
            )
            .bind(&id)
            .fetch_optional(&mut *check)
            .await?;
            check.commit().await?;
            Ok::<_, sqlx::Error>(result)
        }
        .await;
        match stored {
            Ok(Some(_)) => {}
            Ok(None) => {
                remove_package(&final_path).await;
                return Err(error.into());
            }
            Err(_) => return Err(error.into()),
        }
    }

    let status = if replaced {
        remove_package(&state.config.updates_storage_dir.join(stored_relpath)).await;
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    Ok((status, Json(summary)))
}
