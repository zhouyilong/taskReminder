//! 本地接口（v3.2.3）的设置命令：状态、开关与端口、权限、令牌、最近调用。

use tauri::State;

use crate::commands::{into_api, ApiResult};
use crate::local_api::{CallRecord, LocalApiStatus};
use crate::models::LocalApiConfig;
use crate::state::AppState;

#[tauri::command]
pub async fn get_local_api_status(state: State<'_, AppState>) -> ApiResult<LocalApiStatus> {
    Ok(state.local_api.status().await)
}

/// 保存开关、端口与权限；开关或端口变化时重启服务，返回新的状态。
#[tauri::command]
pub async fn save_local_api_config(
    state: State<'_, AppState>,
    config: LocalApiConfig,
) -> ApiResult<LocalApiStatus> {
    into_api(state.local_api.update_config(config).await)
}

/// 当前访问令牌（还没有时生成）。
#[tauri::command]
pub fn reveal_local_api_token(state: State<AppState>) -> ApiResult<String> {
    into_api(state.local_api.reveal_token())
}

/// 重新生成访问令牌，旧令牌立即失效。
#[tauri::command]
pub fn regenerate_local_api_token(state: State<AppState>) -> ApiResult<String> {
    into_api(state.local_api.regenerate_token())
}

#[tauri::command]
pub fn list_local_api_calls(state: State<AppState>) -> Vec<CallRecord> {
    state.local_api.recent_calls()
}
