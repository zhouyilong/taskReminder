//! 家庭日历（v3.2.27）：工作台子应用与主窗口共用。数据在 [`crate::family::FamilyService`]。

use std::collections::BTreeSet;

use serde::Serialize;
use tauri::{AppHandle, State};

use super::{into_api, ApiResult};
use crate::cloud::InventoryApiResponse;
use crate::errors::AppError;
use crate::family::{FamilyOccurrenceRow, FamilyState, FamilyStatus, FamilyTodoCard};
use crate::state::AppState;
use crate::time;
use crate::windows::family_sticky;

#[tauri::command]
pub async fn family_status(state: State<'_, AppState>) -> ApiResult<FamilyStatus> {
    Ok(state.family.status())
}

/// 全部家庭的内容、家人与未完成的待办。
#[tauri::command]
pub async fn family_state(state: State<'_, AppState>) -> ApiResult<FamilyState> {
    into_api(state.family.state())
}

/// 展开 `[from, to]` 内的每一次（前端不再实现一遍重复规则）。
#[tauri::command]
pub async fn family_occurrences(
    state: State<'_, AppState>,
    from: String,
    to: String,
) -> ApiResult<Vec<FamilyOccurrenceRow>> {
    let (Some(from), Some(to)) = (time::parse_date(&from), time::parse_date(&to)) else {
        return into_api(Err(AppError::Invalid("日期无效".to_string())));
    };
    into_api(state.family.occurrences(from, to))
}

#[tauri::command]
pub async fn family_api(
    state: State<'_, AppState>,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> ApiResult<InventoryApiResponse> {
    into_api(state.family.api(&method, &path, body).await)
}

/// 重新核对（界面上的“重试”）。
#[tauri::command]
pub async fn family_refresh(state: State<'_, AppState>) -> ApiResult<()> {
    state.family.request_refresh_all();
    Ok(())
}

/// 在本机开关某个家庭的提醒，返回已关闭的家庭。
#[tauri::command]
pub async fn family_set_muted(
    state: State<'_, AppState>,
    space_id: String,
    muted: bool,
) -> ApiResult<BTreeSet<String>> {
    into_api(state.family.set_muted(&space_id, muted))
}

/// 便签集合里的家庭待办。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyStickyTodos {
    online: bool,
    /// 有多个家庭时每行显示家庭名。
    multiple: bool,
    items: Vec<FamilyTodoCard>,
}

#[tauri::command]
pub async fn family_sticky_todos(state: State<'_, AppState>) -> ApiResult<FamilyStickyTodos> {
    let items = state.family.sticky_todos();
    Ok(FamilyStickyTodos {
        online: state.family.status().online,
        multiple: state.family.space_count() > 1,
        items,
    })
}

/// “便签”页的一行：待办、便签状态与窗口此刻是否可见。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyStickyRow {
    #[serde(flatten)]
    card: FamilyTodoCard,
    is_open: bool,
    visible: bool,
    sticky_color: String,
}

/// 打开着的家庭便签，以及与自己有关、写过备注且没完成的家庭待办。
#[tauri::command]
pub async fn list_family_stickies(
    app: AppHandle,
    state: State<'_, AppState>,
) -> ApiResult<Vec<FamilyStickyRow>> {
    let mut stickies = into_api(family_sticky::stickies(&state))?;
    Ok(state
        .family
        .todo_cards()
        .into_iter()
        .filter_map(|card| {
            let sticky = stickies.remove(&card.entry_id).unwrap_or_default();
            let written = card.mine && card.occurrence.is_some() && !card.note.trim().is_empty();
            (sticky.open || written).then(|| FamilyStickyRow {
                is_open: sticky.open,
                visible: sticky.open && family_sticky::is_visible(&app, &card.entry_id),
                sticky_color: sticky.color,
                card,
            })
        })
        .collect())
}

/// 家庭便签窗口要显示的内容。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyStickyNote {
    #[serde(flatten)]
    card: FamilyTodoCard,
    online: bool,
    pinned: bool,
    sticky_color: String,
    /// 传入的那一次已经完成。
    done: bool,
}

/// 内容不存在（已删除或已退出家庭）时返回空。
#[tauri::command]
pub async fn get_family_sticky(
    state: State<'_, AppState>,
    entry_id: String,
    occurrence: Option<String>,
) -> ApiResult<Option<FamilyStickyNote>> {
    let online = state.family.status().online;
    let sticky = into_api(family_sticky::stickies(&state))?
        .remove(&entry_id)
        .unwrap_or_default();
    Ok(state
        .family
        .todo_card(&entry_id, occurrence.as_deref())
        .map(|(card, done)| FamilyStickyNote {
            card,
            online,
            pinned: sticky.pinned,
            sticky_color: sticky.color,
            done,
        }))
}

/// 打开（或置前）家庭便签；`beside_window` 为参照窗口的标签。
#[tauri::command]
pub async fn open_family_sticky(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
    beside_window: Option<String>,
) -> ApiResult<()> {
    into_api(family_sticky::open(
        &app,
        &state,
        &entry_id,
        beside_window.as_deref(),
    ))
}

#[tauri::command]
pub async fn close_family_sticky(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
) -> ApiResult<()> {
    into_api(family_sticky::close(&app, &state, &entry_id))
}

#[tauri::command]
pub async fn set_family_sticky_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
    pinned: bool,
) -> ApiResult<()> {
    into_api(family_sticky::set_pinned(&app, &state, &entry_id, pinned))
}

#[tauri::command]
pub async fn set_family_sticky_color(
    app: AppHandle,
    state: State<'_, AppState>,
    entry_id: String,
    color: String,
) -> ApiResult<()> {
    into_api(family_sticky::set_color(&app, &state, &entry_id, &color))
}
