//! 微盘（v3.2.18）：聊天页与工作台的微盘应用共用，下载与另存走 `commands/chat.rs`。

use tauri::State;

use super::{into_api, ApiResult};
use crate::cloud::{DriveStatus, InventoryApiResponse};
use crate::state::AppState;

#[tauri::command]
pub async fn drive_status(state: State<'_, AppState>) -> ApiResult<DriveStatus> {
    into_api(state.sync.drive_status().await)
}

#[tauri::command]
pub async fn drive_api(
    state: State<'_, AppState>,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> ApiResult<InventoryApiResponse> {
    into_api(state.sync.drive_api(&method, &path, body).await)
}
