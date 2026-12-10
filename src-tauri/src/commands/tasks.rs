//! 待办相关命令：列表、新建（含快速添加）、编辑、完成与删除、批量操作。

use serde::Deserialize;
use tauri::{Emitter, State};

use crate::commands::{into_api, ApiResult};
use crate::db::{TaskBatchOp, TaskMeta};
use crate::errors::AppError;
use crate::kinds::{ReminderAction, TaskStatus};
use crate::models::{normalize_reminder_offsets, Task};
use crate::state::AppState;
use crate::windows::sticky::{emit_sticky_note_reminder, hide_sticky_note_window};
use crate::{reminder_points, scheduler, time};

pub fn normalize_reminder_time(value: Option<String>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskUpdatePayload {
    id: String,
    description: String,
    sticky_content: Option<String>,
    reminder_time: Option<String>,
    /// 为空时保留原有标签与优先级。
    #[serde(default)]
    tags: Option<Vec<String>>,
    #[serde(default)]
    priority: Option<i64>,
    /// 截止时间：省略时保留原值，`null` 清除。
    #[serde(default, deserialize_with = "present")]
    due_at: Option<Option<String>>,
    /// 项目（v2.2）：省略时保留原值，空字符串移出项目。
    #[serde(default)]
    project: Option<String>,
    /// 多次提醒的提醒点（v3.2.0）：省略时保留原值，`null` 或少于两个时改回单次提醒。
    #[serde(default, deserialize_with = "present")]
    reminder_offsets: Option<Option<Vec<i64>>>,
}

/// 区分“字段省略”（外层 `None`，由 `default` 提供）与“显式为 null”（`Some(None)`）。
fn present<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// 校验截止时间格式（`YYYY-MM-DDTHH:MM[:SS]`）并规范化，空字符串视为清除。
fn normalize_due(value: Option<String>) -> Result<Option<String>, String> {
    match normalize_reminder_time(value) {
        None => Ok(None),
        Some(raw) => crate::time::parse_datetime_any(&raw)
            .map(|parsed| Some(crate::time::format_datetime(&parsed)))
            .ok_or_else(|| "截止时间格式无效".to_string()),
    }
}

impl TaskUpdatePayload {
    fn meta(&self) -> Option<TaskMeta> {
        if self.tags.is_none() && self.priority.is_none() {
            return None;
        }
        Some(TaskMeta {
            tags: self.tags.clone().unwrap_or_default(),
            priority: self.priority.unwrap_or(0),
            // 更新时项目单独处理（`set_task_project`），这里不使用。
            project: String::new(),
        })
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateTaskPayload {
    description: String,
    sticky_content: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    priority: i64,
    /// 创建时一并设置提醒（自然语言输入识别出的时间）。
    #[serde(default)]
    reminder_time: Option<String>,
    /// 截止时间（v2.1）。
    #[serde(default)]
    due_at: Option<String>,
    /// 项目（v2.2）。
    #[serde(default)]
    project: String,
    /// 多次提醒的提醒点（v3.2.0），需有截止时间。
    #[serde(default)]
    reminder_offsets: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickAddPayload {
    description: String,
    reminder_time: Option<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    priority: i64,
    #[serde(default)]
    due_at: Option<String>,
    #[serde(default)]
    project: String,
    #[serde(default)]
    reminder_offsets: Vec<i64>,
}

#[tauri::command]
pub fn list_active_tasks(state: State<AppState>) -> ApiResult<Vec<Task>> {
    into_api(state.db.list_active_tasks())
}

#[tauri::command]
pub fn list_completed_tasks(state: State<AppState>) -> ApiResult<Vec<Task>> {
    into_api(state.db.list_completed_tasks())
}

#[tauri::command]
pub fn create_task(state: State<AppState>, payload: CreateTaskPayload) -> ApiResult<Task> {
    let meta = TaskMeta {
        tags: payload.tags,
        priority: payload.priority,
        project: payload.project,
    };
    create_task_with_reminder(
        &state,
        payload.description.trim(),
        payload.sticky_content.as_deref(),
        payload.reminder_time,
        payload.due_at,
        &payload.reminder_offsets,
        &meta,
    )
}

/// 快速添加窗口：一次完成创建待办与设置提醒，并通知主窗口刷新。
#[tauri::command]
pub fn quick_add_task(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: QuickAddPayload,
) -> ApiResult<Task> {
    let meta = TaskMeta {
        tags: payload.tags,
        priority: payload.priority,
        project: payload.project,
    };
    let task = create_task_with_reminder(
        &state,
        payload.description.trim(),
        None,
        payload.reminder_time,
        payload.due_at,
        &payload.reminder_offsets,
        &meta,
    )?;
    let _ = app.emit("data-updated", ());
    Ok(task)
}

fn create_task_with_reminder(
    state: &AppState,
    description: &str,
    sticky_content: Option<&str>,
    reminder_time: Option<String>,
    due_at: Option<String>,
    reminder_offsets: &[i64],
    meta: &TaskMeta,
) -> ApiResult<Task> {
    if description.is_empty() {
        return Err("待办内容不能为空".to_string());
    }
    let due_at = normalize_due(due_at)?;
    // 多次提醒（v3.2.0）：提醒时间取第一个还没到的提醒点，不用界面算的值。
    let offsets = due_at
        .as_ref()
        .and_then(|_| normalize_reminder_offsets(reminder_offsets));
    let reminder_time = match &offsets {
        Some(offsets) => {
            let first = reminder_points::points_of(due_at.as_deref(), Some(offsets))
                .into_iter()
                .find(|point| *point > time::now())
                .ok_or_else(|| "提醒时间都已过去".to_string())?;
            Some(time::format_datetime(&first))
        }
        None => normalize_reminder_time(reminder_time),
    };
    if let Some(value) = reminder_time.as_deref() {
        if !into_api(scheduler::is_future(value))? {
            return Err("提醒时间需晚于当前时间".to_string());
        }
    }
    let mut task = into_api(
        state
            .db
            .create_task_with_meta(description, sticky_content, meta),
    )?;
    if let Some(reminder_time) = reminder_time {
        into_api(
            state
                .db
                .set_task_reminder_time(&task.id, Some(reminder_time.as_str())),
        )?;
        task.reminder_time = Some(reminder_time);
        into_api(state.scheduler.schedule_task(task.clone()))?;
    }
    if let Some(due) = due_at {
        into_api(state.db.set_task_due(&task.id, Some(due.as_str())))?;
        task.due_at = Some(due);
    }
    if let Some(offsets) = offsets {
        into_api(state.db.set_task_reminder_offsets(&task.id, Some(&offsets)))?;
        task.reminder_offsets = Some(offsets);
    }
    into_api(state.sync.notify_local_change())?;
    Ok(task)
}

/// 编辑后多次提醒（v3.2.0）的提醒时间：
/// - 只改时间的调用（稍后提醒等，没带截止时间与提醒点）：按推迟处理，不越过下一个提醒点；清除提醒时改回单次提醒；
/// - 截止时间或提醒点有变化：取第一个还没到的提醒点；
/// - 都没变：保留原来的游标（界面提交的是打开时的值，可能已被推进）。
///
/// 返回最终的提醒时间；不是多次提醒时返回 `requested`。
fn settle_multi_reminder(
    state: &AppState,
    before: Option<&Task>,
    after: &Task,
    requested: Option<String>,
    schedule_fields_sent: bool,
) -> Result<Option<String>, AppError> {
    if !reminder_points::is_multi(after) {
        return Ok(requested);
    }
    let now = time::now();
    let desired = if !schedule_fields_sent {
        match requested.as_deref().and_then(time::parse_datetime_any) {
            Some(target) => Some(reminder_points::cap_postpone(after, target, now)),
            None => {
                state.db.set_task_reminder_offsets(&after.id, None)?;
                None
            }
        }
        .map(|value| time::format_datetime(&value))
    } else {
        let changed = before.is_none_or(|before| {
            before.due_at != after.due_at || before.reminder_offsets != after.reminder_offsets
        });
        if changed {
            reminder_points::cursor_for(after, now).map(|value| time::format_datetime(&value))
        } else {
            before.and_then(|before| before.reminder_time.clone())
        }
    };
    if desired != after.reminder_time {
        state
            .db
            .set_task_reminder_time(&after.id, desired.as_deref())?;
    }
    Ok(desired)
}

#[tauri::command]
pub fn update_task(
    app: tauri::AppHandle,
    state: State<AppState>,
    task: TaskUpdatePayload,
) -> ApiResult<()> {
    let reminder_time = normalize_reminder_time(task.reminder_time.clone());
    let meta = task.meta();
    let due_at = match task.due_at.clone() {
        Some(value) => Some(normalize_due(value)?),
        None => None,
    };
    let before = into_api(state.db.get_task(&task.id))?;
    into_api(state.db.update_task(
        &task.id,
        task.description.trim(),
        task.sticky_content.clone(),
        reminder_time.clone(),
        meta.as_ref(),
    ))?;
    if let Some(due) = due_at {
        into_api(state.db.set_task_due(&task.id, due.as_deref()))?;
    }
    if let Some(project) = task.project.as_deref() {
        into_api(state.db.set_task_project(&task.id, project))?;
    }
    if let Some(offsets) = &task.reminder_offsets {
        into_api(
            state
                .db
                .set_task_reminder_offsets(&task.id, offsets.as_deref()),
        )?;
    }
    let mut reminder_time = reminder_time;
    if let Some(mut after) = into_api(state.db.get_task(&task.id))? {
        // 没有截止时间就没有提醒点。
        if after.due_at.is_none() && after.reminder_offsets.is_some() {
            into_api(state.db.set_task_reminder_offsets(&task.id, None))?;
            after.reminder_offsets = None;
        }
        let schedule_fields_sent = task.due_at.is_some() || task.reminder_offsets.is_some();
        reminder_time = into_api(settle_multi_reminder(
            &state,
            before.as_ref(),
            &after,
            reminder_time,
            schedule_fields_sent,
        ))?;
    }
    state.scheduler.cancel_task(&task.id);
    if let Some(reminder_time) = reminder_time.clone() {
        if scheduler::is_future(&reminder_time).unwrap_or(false) {
            if let Some(updated) = into_api(state.db.get_task(&task.id))? {
                into_api(state.scheduler.schedule_task(updated))?;
            }
        }
    }
    emit_sticky_note_reminder(&app, &task.id, reminder_time);
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn complete_task(app: tauri::AppHandle, state: State<AppState>, id: String) -> ApiResult<()> {
    into_api(complete_task_by_id(&app, &state, &id))
}

/// 完成待办：取消计时器、撤下弹窗中该待办的提醒并收起它的便签。托盘菜单也会调用。
pub(crate) fn complete_task_by_id(
    app: &tauri::AppHandle,
    state: &AppState,
    id: &str,
) -> Result<(), AppError> {
    state.db.complete_task(id)?;
    hide_sticky_note_window(app, id);
    state.scheduler.cancel_task(id);
    state
        .scheduler
        .withdraw_notifications(id, ReminderAction::Completed)?;
    // 便签卡片、待办清单便签与托盘也会走这里完成待办，需通知主窗口与清单便签刷新。
    let _ = app.emit("data-updated", ());
    state.sync.notify_local_change()
}

/// 把待办的提醒改到 `until`，只改时间、保留标签与优先级。托盘菜单“推迟”使用。
/// 多次提醒时不越过下一个提醒点。
pub(crate) fn reschedule_task_reminder(
    app: &tauri::AppHandle,
    state: &AppState,
    id: &str,
    until: &str,
) -> Result<(), AppError> {
    let until = postpone_target(state, id, until)?;
    let until = until.as_str();
    state.db.set_task_reminder_time(id, Some(until))?;
    state.scheduler.cancel_task(id);
    if let Some(task) = state.db.get_task(id)? {
        state.scheduler.schedule_task(task)?;
    }
    emit_sticky_note_reminder(app, id, Some(until.to_string()));
    state.sync.notify_local_change()
}

/// 推迟提醒的实际目标时间（v3.2.0）：多次提醒时不越过下一个提醒点；时间无法解析时原样返回。
pub(crate) fn postpone_target(state: &AppState, id: &str, until: &str) -> Result<String, AppError> {
    let Some(target) = time::parse_datetime_any(until) else {
        return Ok(until.to_string());
    };
    let Some(task) = state.db.get_task(id)? else {
        return Ok(until.to_string());
    };
    let capped = reminder_points::cap_postpone(&task, target, time::now());
    Ok(time::format_datetime(&capped))
}

#[tauri::command]
pub fn uncomplete_task(state: State<AppState>, id: String) -> ApiResult<()> {
    into_api(state.db.uncomplete_task(&id))?;
    if let Some(task) = into_api(state.db.get_task(&id))? {
        if let Some(reminder_time) = &task.reminder_time {
            if scheduler::is_future(reminder_time).unwrap_or(false) {
                into_api(state.scheduler.schedule_task(task))?;
            }
        }
    }
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn delete_task(app: tauri::AppHandle, state: State<AppState>, id: String) -> ApiResult<()> {
    into_api(state.db.delete_task(&id))?;
    hide_sticky_note_window(&app, &id);
    state.scheduler.cancel_task(&id);
    into_api(
        state
            .scheduler
            .withdraw_notifications(&id, ReminderAction::Dismissed),
    )?;
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "action"
)]
pub enum TaskBatchPayload {
    Complete,
    Delete,
    AddTags { tags: Vec<String> },
    SetPriority { priority: i64 },
    SetProject { project: String },
    SetReminder { reminder_time: Option<String> },
}

impl TaskBatchPayload {
    fn into_op(self) -> TaskBatchOp {
        match self {
            TaskBatchPayload::Complete => TaskBatchOp::Complete,
            TaskBatchPayload::Delete => TaskBatchOp::Delete,
            TaskBatchPayload::AddTags { tags } => TaskBatchOp::AddTags(tags),
            TaskBatchPayload::SetPriority { priority } => TaskBatchOp::SetPriority(priority),
            TaskBatchPayload::SetProject { project } => TaskBatchOp::SetProject(project),
            TaskBatchPayload::SetReminder { reminder_time } => {
                TaskBatchOp::SetReminder(normalize_reminder_time(reminder_time))
            }
        }
    }
}

/// 批量操作待办：数据库改动在一个事务中完成，随后逐条处理计时器、弹窗与便签窗口，
/// 只标记一次本地变更。返回实际改动的条数。
#[tauri::command]
pub fn batch_update_tasks(
    app: tauri::AppHandle,
    state: State<AppState>,
    ids: Vec<String>,
    payload: TaskBatchPayload,
) -> ApiResult<usize> {
    let op = payload.into_op();
    let changed = into_api(state.db.batch_update_tasks(&ids, &op))?;
    for id in &changed {
        match &op {
            TaskBatchOp::Complete | TaskBatchOp::Delete => {
                let action = if op == TaskBatchOp::Complete {
                    ReminderAction::Completed
                } else {
                    ReminderAction::Dismissed
                };
                hide_sticky_note_window(&app, id);
                state.scheduler.cancel_task(id);
                into_api(state.scheduler.withdraw_notifications(id, action))?;
            }
            TaskBatchOp::SetReminder(reminder) => {
                state.scheduler.cancel_task(id);
                if let Some(task) = into_api(state.db.get_task(id))? {
                    let future = reminder
                        .as_deref()
                        .is_some_and(|value| scheduler::is_future(value).unwrap_or(false));
                    if future && task.status == TaskStatus::Pending {
                        into_api(state.scheduler.schedule_task(task))?;
                    }
                }
                emit_sticky_note_reminder(&app, id, reminder.clone());
            }
            TaskBatchOp::AddTags(_) | TaskBatchOp::SetPriority(_) | TaskBatchOp::SetProject(_) => {}
        }
    }
    if !changed.is_empty() {
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed.len())
}

/// 标签、项目改名或移除后，有改动时标记一次本地变更。
fn after_label_change(state: &AppState, changed: usize) -> ApiResult<usize> {
    if changed > 0 {
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}

/// 把标签改名（新名称已存在即合并），作用于所有未删除的待办与循环提醒。返回改动的条数。
#[tauri::command]
pub fn rename_tag(state: State<AppState>, old_name: String, new_name: String) -> ApiResult<usize> {
    let changed = into_api(state.db.rename_tag(&old_name, &new_name))?;
    after_label_change(&state, changed)
}

/// 从所有未删除的待办与循环提醒上去掉标签。返回改动的条数。
#[tauri::command]
pub fn remove_tag(state: State<AppState>, name: String) -> ApiResult<usize> {
    let changed = into_api(state.db.remove_tag(&name))?;
    after_label_change(&state, changed)
}

/// 把项目中的待办移到另一个项目（已存在即合并，空字符串为移出到未分组）。返回改动的条数。
#[tauri::command]
pub fn rename_project(
    state: State<AppState>,
    old_name: String,
    new_name: String,
) -> ApiResult<usize> {
    let changed = into_api(state.db.rename_project(&old_name, &new_name))?;
    after_label_change(&state, changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(json: &str) -> TaskBatchOp {
        serde_json::from_str::<TaskBatchPayload>(json)
            .unwrap()
            .into_op()
    }

    #[test]
    fn update_payload_distinguishes_missing_and_null_due() {
        let parse = |json: &str| {
            serde_json::from_str::<TaskUpdatePayload>(json)
                .unwrap()
                .due_at
        };
        let base = r#""id":"t","description":"d","stickyContent":null,"reminderTime":null"#;
        assert_eq!(parse(&format!("{{{}}}", base)), None);
        assert_eq!(parse(&format!(r#"{{{},"dueAt":null}}"#, base)), Some(None));
        assert_eq!(
            parse(&format!(r#"{{{},"dueAt":"2026-10-09T18:00"}}"#, base)),
            Some(Some("2026-10-09T18:00".to_string()))
        );
        assert_eq!(
            normalize_due(Some("2026-10-09T18:00".into()))
                .unwrap()
                .as_deref(),
            Some("2026-10-09T18:00:00")
        );
        assert!(normalize_due(Some("明天".into())).is_err());
        assert_eq!(normalize_due(Some("  ".into())).unwrap(), None);
    }

    #[test]
    fn update_payload_keeps_project_when_missing() {
        let parse = |json: &str| {
            serde_json::from_str::<TaskUpdatePayload>(json)
                .unwrap()
                .project
        };
        let base = r#""id":"t","description":"d","stickyContent":null,"reminderTime":null"#;
        assert_eq!(parse(&format!("{{{}}}", base)), None);
        assert_eq!(
            parse(&format!(r#"{{{},"project":""}}"#, base)),
            Some(String::new())
        );
        assert_eq!(
            parse(&format!(r#"{{{},"project":"装修"}}"#, base)),
            Some("装修".to_string())
        );
    }

    #[test]
    fn batch_payload_matches_frontend_json() {
        assert_eq!(op(r#"{"action":"complete"}"#), TaskBatchOp::Complete);
        assert_eq!(op(r#"{"action":"delete"}"#), TaskBatchOp::Delete);
        assert_eq!(
            op(r#"{"action":"addTags","tags":["周报"]}"#),
            TaskBatchOp::AddTags(vec!["周报".to_string()])
        );
        assert_eq!(
            op(r#"{"action":"setPriority","priority":2}"#),
            TaskBatchOp::SetPriority(2)
        );
        assert_eq!(
            op(r#"{"action":"setProject","project":"装修"}"#),
            TaskBatchOp::SetProject("装修".to_string())
        );
        assert_eq!(
            op(r#"{"action":"setReminder","reminderTime":"2026-10-03T15:00:00"}"#),
            TaskBatchOp::SetReminder(Some("2026-10-03T15:00:00".to_string()))
        );
        assert_eq!(
            op(r#"{"action":"setReminder","reminderTime":null}"#),
            TaskBatchOp::SetReminder(None)
        );
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOrderPayload {
    id: String,
    sort_order: f64,
}

/// 设置或取消加急（v2.2.5）。
#[tauri::command]
pub fn set_task_urgent(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
    urgent: bool,
) -> ApiResult<bool> {
    let changed = into_api(state.db.set_task_urgent(&id, urgent))?;
    if changed {
        let _ = app.emit("data-updated", ());
        let _ = app.emit("sticky-note-changed", id.clone());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}

/// 只改优先级（v3.2.7，便签与便签集合）。
#[tauri::command]
pub fn set_task_priority(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
    priority: i64,
) -> ApiResult<bool> {
    let changed = into_api(state.db.set_task_priority(&id, priority))?;
    if changed {
        let _ = app.emit("data-updated", ());
        let _ = app.emit("sticky-note-changed", id.clone());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}

/// 转为记事或待办（v3.2.5）。
#[tauri::command]
pub fn set_task_note(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
    is_note: bool,
) -> ApiResult<bool> {
    let changed = into_api(set_task_note_via_app(&app, state.inner(), &id, is_note))?;
    Ok(changed)
}

pub(crate) fn set_task_note_via_app(
    app: &tauri::AppHandle,
    state: &AppState,
    id: &str,
    is_note: bool,
) -> Result<bool, AppError> {
    let changed = state.db.set_task_note(id, is_note)?;
    if changed {
        let _ = app.emit("data-updated", ());
        let _ = app.emit("sticky-note-changed", id.to_string());
        state.sync.notify_local_change()?;
    }
    Ok(changed)
}

/// 四象限拖动（v3.2.2）：同时写入优先级与加急。
#[tauri::command]
pub fn set_task_quadrant(
    app: tauri::AppHandle,
    state: State<AppState>,
    id: String,
    priority: i64,
    urgent: bool,
) -> ApiResult<bool> {
    let changed = into_api(state.db.set_task_quadrant(&id, priority, urgent))?;
    if changed {
        let _ = app.emit("data-updated", ());
        let _ = app.emit("sticky-note-changed", id.clone());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}

/// 拖拽排序：写入一条或多条（重新编号时）待办的手动排序位置。
#[tauri::command]
pub fn set_task_order(
    app: tauri::AppHandle,
    state: State<AppState>,
    orders: Vec<TaskOrderPayload>,
) -> ApiResult<usize> {
    let orders: Vec<(String, f64)> = orders
        .into_iter()
        .map(|item| (item.id, item.sort_order))
        .collect();
    let changed = into_api(state.db.set_task_sort_orders(&orders))?;
    if changed > 0 {
        let _ = app.emit("data-updated", ());
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}
