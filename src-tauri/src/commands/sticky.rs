//! 便签命令：管理列表、打开、新建、编辑内容/标题/提醒、移动、关闭与置顶，以及待办清单便签。

use serde::{Deserialize, Serialize};
use tauri::{Emitter, Manager, State};

use crate::commands::tasks::normalize_reminder_time;
use crate::commands::{into_api, ApiResult};
use crate::db::DbManager;
use crate::errors::AppError;
use crate::models::{StickyNote, TodoStickyState};
use crate::scheduler;
use crate::state::AppState;
use crate::windows::sticky::{
    apply_sticky_item_layer, beside_position, emit_sticky_note_reminder, note_id_from_item_label,
    promote_sticky_item_over_peers, show_sticky_note_item_window,
    show_sticky_note_item_window_with, sticky_note_item_label,
};
use crate::windows::todo_sticky;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenStickyNotePayload {
    task_id: String,
    title: Option<String>,
    default_x: Option<f64>,
    default_y: Option<f64>,
    /// 打开后取得焦点并把光标放进正文（v2.2.5，待办清单添加待办后补充内容）。
    #[serde(default)]
    focus: bool,
    /// 从哪个便签类窗口打开（v2.2.7，目前是待办清单）：便签放到它旁边（不沿用记住的位置），
    /// 清单锚定时便签也锚定。
    #[serde(default)]
    beside_window: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveStickyNoteContentPayload {
    task_id: String,
    content: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStickyNoteTitlePayload {
    task_id: String,
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStickyNoteReminderPayload {
    task_id: String,
    reminder_time: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveStickyNotePayload {
    task_id: String,
    x: f64,
    y: f64,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateStickyNotePayload {
    pub title: Option<String>,
    pub content: Option<String>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub default_x: Option<f64>,
    pub default_y: Option<f64>,
    /// 从哪个便签类窗口新建（v2.2.7）：新便签放到它旁边（右、左、下、上），代替 `default_x` / `default_y`。
    #[serde(default)]
    pub beside_window: Option<String>,
    /// 新建记事便签（v3.2.5）。省略时：从某张便签旁新建则沿用它的类型，否则为待办。
    #[serde(default)]
    pub is_note: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStickyNoteDuePayload {
    task_id: String,
    due_at: Option<String>,
}

/// 便签管理列表的一行：便签本身加上窗口此刻是否可见。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyNoteSummary {
    #[serde(flatten)]
    note: StickyNote,
    visible: bool,
}

/// 管理列表只列出真正在用的便签：已打开，或写过内容。
fn is_listed_sticky_note(note: &StickyNote) -> bool {
    note.is_open || !note.content.trim().is_empty()
}

#[tauri::command]
pub fn list_sticky_note_summaries(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> ApiResult<Vec<StickyNoteSummary>> {
    let notes = into_api(state.db.list_sticky_notes())?;
    Ok(notes
        .into_iter()
        .filter(is_listed_sticky_note)
        .map(|note| {
            let visible = note.is_open
                && app
                    .get_webview_window(&sticky_note_item_label(&note.task_id))
                    .and_then(|window| window.is_visible().ok())
                    .unwrap_or(false);
            StickyNoteSummary { note, visible }
        })
        .collect())
}

/// 显示已打开（可能被“隐藏全部便签”隐藏）的便签并置前。只操作窗口，不写库，
/// 避免在管理列表里点“置前”产生同步改动；未打开的便签走 `open_sticky_note`。
#[tauri::command]
pub fn show_sticky_note(
    app: tauri::AppHandle,
    state: State<AppState>,
    task_id: String,
) -> ApiResult<()> {
    let Some(note) = into_api(state.db.get_sticky_note(&task_id))? else {
        return Err("找不到对应便签".to_string());
    };
    // 与 `open_sticky_note` 相同：窗口可能需要新建，不能在同步命令里直接创建（Windows 上会卡死），
    // 先换到后台线程，再调度到主线程。
    std::thread::spawn(move || {
        let app_in_main = app.clone();
        if let Err(err) = app.run_on_main_thread(move || {
            if let Err(err) = show_sticky_note_item_window(&app_in_main, &note) {
                eprintln!("[sticky-note] 显示便签窗口失败: {}", err);
                return;
            }
            let label = sticky_note_item_label(&note.task_id);
            if let Some(window) = app_in_main.get_webview_window(&label) {
                let _ = window.set_focus();
            }
            let _ = app_in_main.emit("sticky-note-changed", note.task_id.clone());
        }) {
            eprintln!("[sticky-note] 主线程调度显示便签失败: {}", err);
        }
    });
    Ok(())
}

#[tauri::command]
pub fn get_sticky_note_by_window_label(
    state: State<AppState>,
    label: String,
) -> ApiResult<Option<StickyNote>> {
    let Some(note_id) = note_id_from_item_label(&label) else {
        return Ok(None);
    };
    into_api(state.db.get_sticky_note(&note_id))
}

#[tauri::command]
pub fn get_sticky_note(state: State<AppState>, note_id: String) -> ApiResult<Option<StickyNote>> {
    into_api(state.db.get_sticky_note(&note_id))
}

#[tauri::command]
pub fn open_sticky_note(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: OpenStickyNotePayload,
) -> ApiResult<StickyNote> {
    let mut note = into_api(state.db.open_sticky_note(
        &payload.task_id,
        payload.title,
        payload.default_x,
        payload.default_y,
    ))?;
    if let Some(anchor) = payload.beside_window.as_deref() {
        into_api(place_beside_anchor(&app, state.inner(), &mut note, anchor))?;
        // 清单锚定时，从清单打开（含添加后打开）的便签也锚定（v2.2.7）。
        into_api(inherit_anchor_pin(&state.db, &mut note, anchor))?;
    }
    {
        let app_for_show = app.clone();
        let note_for_show = note.clone();
        let focus = payload.focus;
        std::thread::spawn(move || {
            let app_in_main = app_for_show.clone();
            let note_in_main = note_for_show.clone();
            if let Err(err) = app_for_show.run_on_main_thread(move || {
                if let Err(show_err) =
                    show_sticky_note_item_window_with(&app_in_main, &note_in_main, focus)
                {
                    eprintln!("[sticky-note] 打开便签项窗口失败: {}", show_err);
                }
            }) {
                eprintln!("[sticky-note] 主线程调度打开便签项窗口失败: {}", err);
            }
        });
    }
    let _ = app.emit("sticky-note-changed", note.task_id.clone());
    let sync = state.sync.clone();
    tauri::async_runtime::spawn(async move {
        let _ = sync.notify_local_change();
    });
    Ok(note)
}

/// 把便签放到参照窗口旁边并保存位置（v2.2.7）；参照窗口不可用时保持原位置。
fn place_beside_anchor(
    app: &tauri::AppHandle,
    state: &AppState,
    note: &mut StickyNote,
    anchor: &str,
) -> Result<(), AppError> {
    let target = sticky_note_item_label(&note.task_id);
    let Some((x, y)) = beside_position(app, anchor, Some(&target), note.width, note.height) else {
        return Ok(());
    };
    state.db.move_sticky_note(&note.task_id, x, y)?;
    note.pos_x = x;
    note.pos_y = y;
    Ok(())
}

/// 参照窗口是否锚定（v2.2.7）：待办清单看清单的状态，便签看这张便签自己的锚定；其他窗口不算。
fn is_anchor_pinned(db: &DbManager, anchor: &str) -> Result<bool, AppError> {
    if anchor == todo_sticky::TODO_STICKY_LABEL {
        return Ok(db.todo_sticky_state()?.pinned);
    }
    match note_id_from_item_label(anchor) {
        Some(note_id) => db.get_sticky_note_pinned(&note_id),
        None => Ok(false),
    }
}

/// 同 [`is_anchor_pinned`]，另外认得家庭便签（v3.2.27）。
pub(crate) fn is_sticky_anchor_pinned(state: &AppState, anchor: &str) -> Result<bool, AppError> {
    match crate::windows::family_sticky::entry_id_of(anchor) {
        Some(entry_id) => Ok(crate::windows::family_sticky::is_pinned(state, entry_id)),
        None => is_anchor_pinned(&state.db, anchor),
    }
}

/// 参照窗口锚定时把便签也锚定（v2.2.7）；参照窗口没锚定时不取消便签原有的锚定。
fn inherit_anchor_pin(db: &DbManager, note: &mut StickyNote, anchor: &str) -> Result<(), AppError> {
    if note.is_pinned || !is_anchor_pinned(db, anchor)? {
        return Ok(());
    }
    db.set_sticky_note_pinned(&note.task_id, true)?;
    note.is_pinned = true;
    Ok(())
}

#[tauri::command]
pub fn create_sticky_note(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: CreateStickyNotePayload,
) -> ApiResult<StickyNote> {
    into_api(create_custom_sticky_note_via_app(
        &app,
        state.inner(),
        &payload,
    ))
}

pub(crate) fn create_custom_sticky_note_via_app(
    app: &tauri::AppHandle,
    state: &AppState,
    payload: &CreateStickyNotePayload,
) -> Result<StickyNote, AppError> {
    let mut note = state.db.create_custom_sticky_note(
        payload.title.as_deref().unwrap_or(""),
        payload.content.as_deref(),
        payload.default_x,
        payload.default_y,
        payload.width,
        payload.height,
    )?;
    let is_note = payload.is_note.unwrap_or_else(|| {
        payload
            .beside_window
            .as_deref()
            .and_then(note_id_from_item_label)
            .and_then(|id| state.db.get_sticky_note(&id).ok().flatten())
            .is_some_and(|anchor| anchor.is_note)
    });
    if is_note {
        state.db.set_task_note(&note.task_id, true)?;
        note.is_note = true;
    }
    if let Some(anchor) = payload.beside_window.as_deref() {
        place_beside_anchor(app, state, &mut note, anchor)?;
        // 从锚定的便签新建的便签也锚定（v2.2.7）。
        inherit_anchor_pin(&state.db, &mut note, anchor)?;
    }
    {
        let app_for_show = app.clone();
        let note_for_show = note.clone();
        std::thread::spawn(move || {
            let app_in_main = app_for_show.clone();
            let note_in_main = note_for_show.clone();
            if let Err(err) = app_for_show.run_on_main_thread(move || {
                if let Err(show_err) = show_sticky_note_item_window(&app_in_main, &note_in_main) {
                    eprintln!("[sticky-note] 新增便签窗口显示失败: {}", show_err);
                }
            }) {
                eprintln!("[sticky-note] 主线程调度新增便签窗口失败: {}", err);
            }
        });
    }
    let _ = app.emit("sticky-note-changed", note.task_id.clone());
    let sync = state.sync.clone();
    tauri::async_runtime::spawn(async move {
        let _ = sync.notify_local_change();
    });
    Ok(note)
}

#[tauri::command]
pub fn save_sticky_note_content(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: SaveStickyNoteContentPayload,
) -> ApiResult<()> {
    into_api(
        state
            .db
            .save_sticky_note_content(&payload.task_id, &payload.content),
    )?;
    let _ = app.emit("sticky-note-changed", payload.task_id.clone());
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

/// 设置便签颜色（空字符串为默认颜色）；不认识的颜色拒绝写入。
#[tauri::command]
pub fn set_sticky_note_color(
    app: tauri::AppHandle,
    state: State<AppState>,
    task_id: String,
    color: String,
) -> ApiResult<()> {
    let Some(color) = crate::models::normalize_sticky_color(&color) else {
        return Err("不支持的便签颜色".to_string());
    };
    if into_api(state.db.set_sticky_note_color(&task_id, &color))? {
        crate::windows::sticky::emit_sticky_note_color(&app, &task_id, &color);
        let _ = app.emit("sticky-note-changed", task_id.clone());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(())
}

#[tauri::command]
pub fn update_sticky_note_title(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: UpdateStickyNoteTitlePayload,
) -> ApiResult<()> {
    into_api(
        state
            .db
            .update_sticky_note_title(&payload.task_id, &payload.title),
    )?;
    let _ = app.emit("sticky-note-changed", payload.task_id.clone());
    // 标题即待办描述，通知主窗口与待办清单便签刷新（v3.2.1），否则列表里一直是旧标题。
    let _ = app.emit("data-updated", ());
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn update_sticky_note_reminder(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: UpdateStickyNoteReminderPayload,
) -> ApiResult<()> {
    let reminder_time = normalize_reminder_time(payload.reminder_time);
    if let Some(value) = reminder_time.as_deref() {
        into_api(scheduler::is_future(value))?;
    }
    // 在便签上指定提醒时间即改回单次提醒（v3.2.0）。
    into_api(state.db.set_task_reminder_offsets(&payload.task_id, None))?;
    into_api(
        state
            .db
            .set_task_reminder_time(&payload.task_id, reminder_time.as_deref()),
    )?;
    state.scheduler.cancel_task(&payload.task_id);
    if let Some(value) = reminder_time.as_deref() {
        if scheduler::is_future(value).unwrap_or(false) {
            if let Some(task) = into_api(state.db.get_task(&payload.task_id))? {
                into_api(state.scheduler.schedule_task(task))?;
            }
        }
    }
    emit_sticky_note_reminder(&app, &payload.task_id, reminder_time);
    let _ = app.emit("sticky-note-changed", payload.task_id);
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

/// 在便签上修改或清除截止时间（v3.2.5）。清除时一并去掉多次提醒点（它们依赖截止时间），
/// 提醒时间保留；有多次提醒点时按新的截止时间重算下一个提醒点。
#[tauri::command]
pub fn update_sticky_note_due(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: UpdateStickyNoteDuePayload,
) -> ApiResult<()> {
    let due_at = normalize_reminder_time(payload.due_at);
    into_api(set_sticky_note_due(
        state.inner(),
        &payload.task_id,
        due_at.as_deref(),
    ))?;
    let _ = app.emit("sticky-note-changed", payload.task_id.clone());
    let _ = app.emit("data-updated", ());
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

pub(crate) fn set_sticky_note_due(
    state: &AppState,
    task_id: &str,
    due_at: Option<&str>,
) -> Result<(), AppError> {
    let task = state
        .db
        .get_task(task_id)?
        .ok_or_else(|| AppError::Invalid("找不到对应便签".to_string()))?;
    if !state.db.set_task_due(task_id, due_at)? {
        return Ok(());
    }
    if task.reminder_offsets.is_none() {
        return Ok(());
    }
    match due_at {
        None => {
            state.db.set_task_reminder_offsets(task_id, None)?;
        }
        Some(_) => {
            let Some(fresh) = state.db.get_task(task_id)? else {
                return Ok(());
            };
            let next = crate::reminder_points::cursor_for(&fresh, crate::time::now())
                .map(|point| crate::time::format_datetime(&point));
            state.db.set_task_reminder_time(task_id, next.as_deref())?;
            state.scheduler.cancel_task(task_id);
            if let Some(fresh) = state.db.get_task(task_id)? {
                if fresh.reminder_time.is_some() {
                    state.scheduler.schedule_task(fresh)?;
                }
            }
        }
    }
    Ok(())
}

#[tauri::command]
pub fn move_sticky_note(state: State<AppState>, payload: MoveStickyNotePayload) -> ApiResult<()> {
    into_api(
        state
            .db
            .move_sticky_note(&payload.task_id, payload.x, payload.y),
    )?;
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn close_sticky_note(
    app: tauri::AppHandle,
    state: State<AppState>,
    task_id: String,
) -> ApiResult<()> {
    if let Some(window) = app.get_webview_window(&sticky_note_item_label(&task_id)) {
        let _ = window.hide();
    }
    into_api(state.db.close_sticky_note(&task_id))?;
    let _ = app.emit("sticky-note-changed", task_id);
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn close_sticky_note_by_window_label(
    app: tauri::AppHandle,
    state: State<AppState>,
    label: String,
) -> ApiResult<()> {
    let Some(note_id) = note_id_from_item_label(&label) else {
        return Ok(());
    };
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.hide();
    }
    into_api(state.db.close_sticky_note(&note_id))?;
    let _ = app.emit("sticky-note-changed", note_id);
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn set_sticky_note_pinned_by_window_label(
    app: tauri::AppHandle,
    state: State<AppState>,
    label: String,
    pinned: bool,
) -> ApiResult<bool> {
    let Some(note_id) = note_id_from_item_label(&label) else {
        return Ok(false);
    };
    into_api(state.db.set_sticky_note_pinned(&note_id, pinned))?;
    if let Some(window) = app.get_webview_window(&label) {
        apply_sticky_item_layer(&window, pinned);
    }
    promote_sticky_item_over_peers(&app, &label);
    Ok(pinned)
}

#[tauri::command]
pub fn get_sticky_note_pinned_by_window_label(
    state: State<AppState>,
    label: String,
) -> ApiResult<bool> {
    let Some(note_id) = note_id_from_item_label(&label) else {
        return Ok(false);
    };
    into_api(state.db.get_sticky_note_pinned(&note_id))
}

/// 待办清单便签（v2.2.4）的窗口状态。
#[tauri::command]
pub fn get_todo_sticky_state(state: State<AppState>) -> ApiResult<TodoStickyState> {
    into_api(state.db.todo_sticky_state())
}

/// 打开待办清单便签（已打开时置前）。
#[tauri::command]
pub fn open_todo_sticky(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> ApiResult<TodoStickyState> {
    into_api(todo_sticky::open_todo_sticky(&app, &state.db))
}

#[tauri::command]
pub fn close_todo_sticky(
    app: tauri::AppHandle,
    state: State<AppState>,
) -> ApiResult<TodoStickyState> {
    into_api(todo_sticky::close_todo_sticky(&app, &state.db))
}

/// 锚定（置顶，不锁定位置）或取消，返回新的状态。
#[tauri::command]
pub fn set_todo_sticky_pinned(
    app: tauri::AppHandle,
    state: State<AppState>,
    pinned: bool,
) -> ApiResult<TodoStickyState> {
    into_api(todo_sticky::set_todo_sticky_pinned(&app, &state.db, pinned))
}

/// 设置清单颜色（v2.2.5，空字符串为默认颜色），返回新的状态；不认识的颜色拒绝写入。
#[tauri::command]
pub fn set_todo_sticky_color(
    app: tauri::AppHandle,
    state: State<AppState>,
    color: String,
) -> ApiResult<TodoStickyState> {
    let Some(color) = crate::models::normalize_sticky_color(&color) else {
        return Err("不支持的清单颜色".to_string());
    };
    into_api(todo_sticky::set_todo_sticky_color(&app, &state.db, color))
}

/// 便签集合里是否显示家庭待办（v3.2.27），返回新的状态。
#[tauri::command]
pub fn set_todo_sticky_family(
    app: tauri::AppHandle,
    state: State<AppState>,
    visible: bool,
) -> ApiResult<TodoStickyState> {
    into_api(todo_sticky::set_todo_sticky_family(
        &app, &state.db, visible,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(is_open: bool, content: &str) -> StickyNote {
        StickyNote {
            task_id: "t".to_string(),
            title: "标题".to_string(),
            note_type: "TASK".to_string(),
            content: content.to_string(),
            pos_x: 0.0,
            pos_y: 0.0,
            width: 284.0,
            height: 280.0,
            is_open,
            is_pinned: false,
            created_at: String::new(),
            updated_at: String::new(),
            reminder_time: None,
            color: String::new(),
            due_at: None,
            is_note: false,
            priority: 0,
            urgent: false,
        }
    }

    fn temp_db() -> DbManager {
        let dir = std::env::temp_dir().join(format!("taskreminder-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        DbManager::new(dir.join("test.db")).unwrap()
    }

    fn new_note(db: &DbManager) -> StickyNote {
        db.create_custom_sticky_note("便签", None, None, None, None, None)
            .unwrap()
    }

    #[test]
    fn new_note_from_pinned_note_is_pinned() {
        let db = temp_db();
        let source = new_note(&db);
        let label = sticky_note_item_label(&source.task_id);
        // 来源便签没锚定：新便签保持不锚定。
        let mut plain = new_note(&db);
        inherit_anchor_pin(&db, &mut plain, &label).unwrap();
        assert!(!plain.is_pinned);
        assert!(!db.get_sticky_note_pinned(&plain.task_id).unwrap());
        // 来源便签锚定：新便签也锚定，并写入库中。
        db.set_sticky_note_pinned(&source.task_id, true).unwrap();
        let mut copied = new_note(&db);
        inherit_anchor_pin(&db, &mut copied, &label).unwrap();
        assert!(copied.is_pinned);
        assert!(db.get_sticky_note_pinned(&copied.task_id).unwrap());
    }

    #[test]
    fn note_opened_from_pinned_list_is_pinned() {
        let db = temp_db();
        let mut note = new_note(&db);
        inherit_anchor_pin(&db, &mut note, todo_sticky::TODO_STICKY_LABEL).unwrap();
        assert!(!note.is_pinned);
        db.update_todo_sticky_state(|state| state.pinned = true)
            .unwrap();
        inherit_anchor_pin(&db, &mut note, todo_sticky::TODO_STICKY_LABEL).unwrap();
        assert!(note.is_pinned);
        assert!(db.get_sticky_note_pinned(&note.task_id).unwrap());
    }

    #[test]
    fn unpinned_anchor_keeps_existing_pin() {
        let db = temp_db();
        let mut note = new_note(&db);
        db.set_sticky_note_pinned(&note.task_id, true).unwrap();
        note.is_pinned = true;
        inherit_anchor_pin(&db, &mut note, todo_sticky::TODO_STICKY_LABEL).unwrap();
        assert!(note.is_pinned);
        assert!(db.get_sticky_note_pinned(&note.task_id).unwrap());
        // 不认识的窗口不算锚定。
        assert!(!is_anchor_pinned(&db, "main").unwrap());
    }

    #[test]
    fn lists_open_or_written_notes_only() {
        assert!(is_listed_sticky_note(&note(true, "")));
        assert!(is_listed_sticky_note(&note(false, "内容")));
        assert!(!is_listed_sticky_note(&note(false, "  \n ")));
    }

    #[test]
    fn summary_flattens_note_fields() {
        let summary = StickyNoteSummary {
            note: note(true, "内容"),
            visible: true,
        };
        let json = serde_json::to_value(&summary).unwrap();
        assert_eq!(json["taskId"], "t");
        assert_eq!(json["isOpen"], true);
        assert_eq!(json["visible"], true);
    }
}
