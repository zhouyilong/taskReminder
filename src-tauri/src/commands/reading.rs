//! 阅读成长（v3.2.14）：只给工作台子应用经 `src/workbench/sdk.ts` 使用。

use tauri::State;

use super::{into_api, ApiResult};
use crate::cloud::{InventoryApiResponse, ReadingStatus};
use crate::state::AppState;

#[tauri::command]
pub async fn reading_status(state: State<'_, AppState>) -> ApiResult<ReadingStatus> {
    into_api(state.sync.reading_status().await)
}

#[tauri::command]
pub async fn reading_api(
    state: State<'_, AppState>,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> ApiResult<InventoryApiResponse> {
    into_api(state.sync.reading_api(&method, &path, body).await)
}

/// 上传一张已压缩的封面（请求体为原始字节）。
#[tauri::command]
pub async fn reading_upload_cover(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<task_reminder_core::inventory::InventoryUploadedFile> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("封面内容格式无效".to_string());
    };
    into_api(state.sync.reading_upload_cover(bytes.clone()).await)
}

#[tauri::command]
pub async fn reading_cover(
    state: State<'_, AppState>,
    reader_id: String,
    sha256: String,
) -> ApiResult<tauri::ipc::Response> {
    let bytes = into_api(state.sync.reading_cover(&reader_id, &sha256).await)?;
    Ok(tauri::ipc::Response::new(bytes))
}
