//! 更新服务和更新包管理的桌面 IPC。

use std::{
    path::Path,
    time::{Duration, Instant},
};

use futures_util::TryStreamExt;
use reqwest::{
    multipart::{Form, Part},
    Body, Method, StatusCode,
};
use serde::{Deserialize, Serialize};
use task_reminder_core::{
    protocol::{
        is_release_platform, release_upload_suffix, AdminReleaseSummary, UpdateAdminReleaseRequest,
    },
    version::parse_version,
};
use tauri::{AppHandle, Emitter, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::io::AsyncReadExt;
use tokio_util::io::ReaderStream;
use uuid::Uuid;

use crate::{
    cloud::parse_response,
    commands::{into_api, ApiResult},
    errors::AppError,
    state::AppState,
    updater::{client, UpdaterSnapshot},
};

const RELEASES: &str = "/api/v1/admin/releases";

#[tauri::command]
pub fn get_updater_status(state: State<AppState>) -> UpdaterSnapshot {
    state.updater.snapshot()
}

#[tauri::command]
pub async fn check_for_updates(
    state: State<'_, AppState>,
    download_if_available: Option<bool>,
) -> ApiResult<UpdaterSnapshot> {
    let updater = state.updater.clone();
    let download_if_available = download_if_available.unwrap_or_default();
    tauri::async_runtime::spawn(async move { updater.check(download_if_available).await })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn download_update(state: State<'_, AppState>) -> ApiResult<UpdaterSnapshot> {
    let updater = state.updater.clone();
    tauri::async_runtime::spawn(async move { updater.download().await })
        .await
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn cancel_update_download(state: State<AppState>) -> UpdaterSnapshot {
    state.updater.cancel()
}

#[tauri::command]
pub async fn install_ready_update(
    state: State<'_, AppState>,
    release_id: Option<String>,
) -> ApiResult<()> {
    let updater = state.updater.clone();
    tauri::async_runtime::spawn(
        async move { into_api(updater.install(release_id.as_deref()).await) },
    )
    .await
    .map_err(|err| err.to_string())?
}

#[tauri::command]
pub fn acknowledge_updater_quit(
    state: State<AppState>,
    window: WebviewWindow,
    id: String,
    saved: bool,
) {
    state.updater.acknowledge_quit(window.label(), &id, saved);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedReleaseFile {
    path: String,
    file_name: String,
    file_size: u64,
    guessed_version: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadRelease {
    file_path: String,
    version: String,
    platform: String,
    notes: String,
    is_published: bool,
    overwrite: bool,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UploadProgress {
    uploaded_bytes: u64,
    total_bytes: u64,
}

fn release_target(state: &AppState) -> Result<String, AppError> {
    let settings = state.db.load_settings()?;
    if settings.cloud_user_id.is_empty() || settings.cloud_user_role != "admin" {
        return Err(AppError::Auth("需要管理员权限".into()));
    }
    let target = crate::cloud::resolve_server_url(&settings.cloud_server_url)?;
    client::require_update_server(&target)?;
    Ok(target)
}

fn release_path(id: &str) -> ApiResult<String> {
    let id = Uuid::parse_str(id).map_err(|_| "更新包 ID 无效".to_string())?;
    Ok(format!("{RELEASES}/{id}"))
}

fn package_name(path: &Path) -> Result<String, AppError> {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| AppError::Invalid("无法读取安装包文件名".into()))?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".msi") || lower.ends_with(".tar.gz") {
        Ok(name.to_owned())
    } else {
        Err(AppError::Invalid("请选择 .msi 或 .tar.gz 更新包".into()))
    }
}

fn guess_version(name: &str) -> Option<String> {
    name.rsplit_once('.')?
        .0
        .split('_')
        .find(|value| parse_version(value).is_ok_and(|version| version.build.is_empty()))
        .map(str::to_owned)
}

#[tauri::command]
pub async fn admin_pick_release_file(
    app: AppHandle,
    state: State<'_, AppState>,
) -> ApiResult<Option<PickedReleaseFile>> {
    into_api(release_target(&state))?;
    let Some(path) = app
        .dialog()
        .file()
        .set_title("选择更新包")
        .add_filter("更新包", &["msi", "gz"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = path.into_path().map_err(|err| err.to_string())?;
    let file_name = into_api(package_name(&path))?;
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|err| err.to_string())?;
    Ok(Some(PickedReleaseFile {
        path: path.to_string_lossy().into_owned(),
        guessed_version: guess_version(&file_name),
        file_name,
        file_size: meta.len(),
    }))
}

#[tauri::command]
pub async fn admin_list_releases(
    state: State<'_, AppState>,
) -> ApiResult<Vec<AdminReleaseSummary>> {
    into_api(release_target(&state))?;
    into_api(
        state
            .sync
            .authed_json::<(), _>(Method::GET, RELEASES, None)
            .await,
    )
}

#[tauri::command]
pub async fn admin_update_release(
    state: State<'_, AppState>,
    id: String,
    update: UpdateAdminReleaseRequest,
) -> ApiResult<AdminReleaseSummary> {
    into_api(release_target(&state))?;
    let path = release_path(&id)?;
    into_api(
        state
            .sync
            .authed_json(Method::PATCH, &path, Some(&update))
            .await,
    )
}

#[tauri::command]
pub async fn admin_delete_release(state: State<'_, AppState>, id: String) -> ApiResult<()> {
    into_api(release_target(&state))?;
    let path = release_path(&id)?;
    into_api(state.sync.authed_empty(Method::DELETE, &path).await)
}

#[tauri::command]
pub async fn admin_upload_release(
    app: AppHandle,
    state: State<'_, AppState>,
    upload: UploadRelease,
) -> ApiResult<AdminReleaseSummary> {
    let server = into_api(release_target(&state))?;
    let token = into_api(state.sync.ensure_access_token().await)?;
    let client = client::client().map_err(|err| err.to_string())?;
    let mut response = into_api(send_upload(&app, &client, &server, &token, &upload).await)?;
    if response.status() == StatusCode::UNAUTHORIZED {
        if server != into_api(release_target(&state))? {
            return Err("更新服务地址已变更".to_string());
        }
        let token = into_api(state.sync.refresh_token_after_rejected(&token).await)?;
        response = into_api(send_upload(&app, &client, &server, &token, &upload).await)?;
    }
    into_api(parse_response(response).await)
}

async fn send_upload(
    app: &AppHandle,
    client: &reqwest::Client,
    server: &str,
    token: &str,
    upload: &UploadRelease,
) -> Result<reqwest::Response, AppError> {
    let path = Path::new(&upload.file_path);
    let name = package_name(path)?;
    let suffix = release_upload_suffix(&upload.platform).unwrap_or("");
    if !name.to_ascii_lowercase().ends_with(suffix) {
        return Err(AppError::Invalid("安装包与所选平台不一致".into()));
    }
    let file = tokio::fs::File::open(path).await?;
    let metadata = file.metadata().await?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(AppError::Invalid("请选择非空的更新包".into()));
    }
    if !is_release_platform(&upload.platform)
        || upload.version.len() > 32
        || !parse_version(&upload.version).is_ok_and(|version| version.build.is_empty())
    {
        return Err(AppError::Invalid(
            "平台或版本号无效，请输入合法的 SemVer".into(),
        ));
    }
    if upload.notes.len() > 65535 {
        return Err(AppError::Invalid("更新说明过长".into()));
    }
    let total_bytes = metadata.len();
    let app = app.clone();
    let progress = move |uploaded_bytes| {
        let _ = app.emit(
            "admin-release-upload-progress",
            UploadProgress {
                total_bytes,
                uploaded_bytes,
            },
        );
    };
    progress(0);
    let mut uploaded = 0;
    let mut reported = Instant::now();
    let stream = ReaderStream::new(file.take(total_bytes)).map_ok(move |chunk| {
        uploaded += chunk.len() as u64;
        if uploaded == total_bytes || reported.elapsed() >= Duration::from_millis(120) {
            progress(uploaded);
            reported = Instant::now();
        }
        chunk
    });
    let part = Part::stream_with_length(Body::wrap_stream(stream), total_bytes).file_name(name);
    let form = Form::new()
        .text("version", upload.version.clone())
        .text("platform", upload.platform.clone())
        .text("notes", upload.notes.clone())
        .text("is_published", upload.is_published.to_string())
        .text("overwrite", upload.overwrite.to_string())
        .part("file", part);
    client
        .post(format!("{server}{RELEASES}"))
        .bearer_auth(token)
        .multipart(form)
        .send()
        .await
        .map_err(|err| AppError::Sync(format!("上传更新包失败: {}", err.without_url())))
}
