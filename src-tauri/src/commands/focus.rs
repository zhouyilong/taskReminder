//! 专注计时与计时记录（v3.2.2）。

use serde::Deserialize;
use tauri::{Emitter, State};

use super::{into_api, ApiResult};
use crate::focus::{FocusMode, FocusPrefs, FocusSnapshot};
use crate::models::TimeSession;
use crate::state::AppState;

#[tauri::command]
pub fn get_focus_state(state: State<AppState>) -> ApiResult<FocusSnapshot> {
    Ok(state.focus.snapshot())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusStartPayload {
    mode: FocusMode,
    #[serde(default)]
    task_id: Option<String>,
    /// 不关联待办时的说明；关联待办时以待办标题为准。
    #[serde(default)]
    description: String,
}

/// 开始番茄钟或正计时；正在进行的计时先结束并记录。
#[tauri::command]
pub fn focus_start(state: State<AppState>, payload: FocusStartPayload) -> ApiResult<FocusSnapshot> {
    let task_id = payload
        .task_id
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty());
    let description = match &task_id {
        Some(id) => into_api(state.db.get_task(id))?
            .map(|task| task.description)
            .ok_or_else(|| "待办不存在或已删除".to_string())?,
        None => payload.description,
    };
    into_api(state.focus.start(payload.mode, task_id, description))
}

#[tauri::command]
pub fn focus_pause(state: State<AppState>) -> ApiResult<FocusSnapshot> {
    Ok(state.focus.pause())
}

#[tauri::command]
pub fn focus_resume(state: State<AppState>) -> ApiResult<FocusSnapshot> {
    Ok(state.focus.resume())
}

#[tauri::command]
pub fn focus_stop(state: State<AppState>) -> ApiResult<FocusSnapshot> {
    Ok(state.focus.stop())
}

#[tauri::command]
pub fn focus_skip_break(state: State<AppState>) -> ApiResult<FocusSnapshot> {
    Ok(state.focus.skip_break())
}

#[tauri::command]
pub fn save_focus_prefs(state: State<AppState>, prefs: FocusPrefs) -> ApiResult<FocusSnapshot> {
    into_api(state.focus.save_prefs(prefs))
}

/// 未删除的计时记录；`since` 为开始时间下限（含）。
#[tauri::command]
pub fn list_time_sessions(
    state: State<AppState>,
    since: Option<String>,
) -> ApiResult<Vec<TimeSession>> {
    into_api(state.db.list_time_sessions(since.as_deref()))
}

#[tauri::command]
pub fn delete_time_session(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
) -> ApiResult<bool> {
    let changed = into_api(state.db.delete_time_session(&id))?;
    if changed {
        let _ = app.emit("data-updated", ());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}
