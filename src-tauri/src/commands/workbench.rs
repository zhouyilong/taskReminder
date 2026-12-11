//! 工作台（v3.2.8）：子应用目录与常用应用。

use task_reminder_core::workbench::WorkbenchPrefs;
use tauri::State;

use super::{into_api, ApiResult};
use crate::cloud::WorkbenchCatalogResult;
use crate::state::AppState;

#[tauri::command]
pub async fn workbench_catalog(state: State<'_, AppState>) -> ApiResult<WorkbenchCatalogResult> {
    into_api(state.sync.workbench_catalog().await)
}

#[tauri::command]
pub async fn workbench_get_prefs(state: State<'_, AppState>) -> ApiResult<WorkbenchPrefs> {
    into_api(state.sync.workbench_get_prefs().await)
}

#[tauri::command]
pub async fn workbench_save_prefs(
    state: State<'_, AppState>,
    favorites: Vec<String>,
) -> ApiResult<WorkbenchPrefs> {
    into_api(state.sync.workbench_save_prefs(favorites).await)
}
