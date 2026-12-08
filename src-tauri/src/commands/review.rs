//! 今日回顾 / 每周回顾（v3.2.2）。

use tauri::State;

use super::{into_api, ApiResult};
use crate::review::{self, ReviewPrefs, ReviewStatus};
use crate::state::AppState;

#[tauri::command]
pub fn get_review_status(state: State<AppState>) -> ApiResult<ReviewStatus> {
    Ok(review::status(&state.db))
}

#[tauri::command]
pub fn save_review_prefs(state: State<AppState>, prefs: ReviewPrefs) -> ApiResult<ReviewStatus> {
    into_api(state.db.save_review_prefs(&prefs.normalized()))?;
    state.review.reschedule();
    Ok(review::status(&state.db))
}

/// 记下看过的回顾：`scope` 为 `day` / `week`，`key` 为那一天或那一周周一的 `YYYY-MM-DD`。
#[tauri::command]
pub fn mark_review_shown(
    state: State<AppState>,
    scope: String,
    key: String,
) -> ApiResult<ReviewStatus> {
    let mut current = into_api(state.db.review_state())?;
    current.mark(&scope, &key);
    into_api(state.db.save_review_state(&current))?;
    Ok(review::status(&state.db))
}
