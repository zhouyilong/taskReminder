//! 提醒弹窗与提醒记录：知道了、完成、稍后提醒、队列读取与记录删除。

use serde::Deserialize;
use tauri::{Emitter, State};

use crate::attention::{self, AttentionPayload, EffectOptions};
use crate::commands::{into_api, ApiResult};
use crate::family::FamilyReminder;
use crate::kinds::{ReminderAction, ReminderKind, TaskStatus};
use crate::models::{NotificationPayload, ReminderRecord};
use crate::state::AppState;
use crate::windows::sticky::{emit_sticky_note_reminder, hide_sticky_note_window};
use crate::{scheduler, time};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AckPayload {
    record_id: String,
    action: ReminderAction,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnoozePayload {
    record_id: String,
    reminder_id: String,
    reminder_type: ReminderKind,
    minutes: i64,
    /// 推迟到指定时间（如“明早 9 点”），优先于 `minutes`。
    #[serde(default)]
    until: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompleteNotificationPayload {
    record_id: String,
    reminder_id: String,
}

#[tauri::command]
pub fn list_reminder_records(state: State<AppState>) -> ApiResult<Vec<ReminderRecord>> {
    into_api(state.db.list_reminder_records())
}

#[tauri::command]
pub fn delete_reminder_record(state: State<AppState>, id: String) -> ApiResult<()> {
    into_api(state.db.delete_reminder_record(&id))?;
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

#[tauri::command]
pub fn delete_reminder_records(state: State<AppState>, ids: Vec<String>) -> ApiResult<()> {
    into_api(state.db.delete_reminder_records(&ids))?;
    into_api(state.sync.notify_local_change())?;
    Ok(())
}

/// 一键清理（v2.2.8）：删除触发时间早于 `before`（界面算好的截止时间，如半年前的当天零点）的提醒记录，
/// 返回删除的条数。截止时间不能晚于当前时间，避免误删全部记录。
#[tauri::command]
pub fn delete_reminder_records_before(state: State<AppState>, before: String) -> ApiResult<usize> {
    let cutoff = into_api(parse_cleanup_cutoff(&before))?;
    let changed = into_api(state.db.delete_reminder_records_before(&cutoff))?;
    if changed > 0 {
        into_api(state.sync.notify_local_change())?;
    }
    Ok(changed)
}

fn parse_cleanup_cutoff(value: &str) -> Result<chrono::NaiveDateTime, crate::errors::AppError> {
    use crate::errors::AppError;
    let cutoff = time::parse_datetime_any(value)
        .ok_or_else(|| AppError::Invalid(format!("无效的截止时间：{value}")))?;
    if cutoff > time::now() {
        return Err(AppError::Invalid("截止时间不能晚于当前时间".to_string()));
    }
    Ok(cutoff)
}

/// 处理完弹窗中的一条提醒后，从队列移除并广播剩余队列；返回剩余队列供弹窗直接使用。
fn finish_notification(
    app: &tauri::AppHandle,
    state: &AppState,
    record_id: &str,
) -> Vec<NotificationPayload> {
    let remaining = state.scheduler.queue().remove_record(record_id);
    scheduler::publish_queue(app, &remaining);
    remaining
}

#[tauri::command]
pub fn ack_notification(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: AckPayload,
) -> ApiResult<Vec<NotificationPayload>> {
    if into_api(state.db.get_reminder_record(&payload.record_id))?.is_some() {
        into_api(
            state
                .db
                .update_reminder_record_action(&payload.record_id, payload.action.clone()),
        )?;
        into_api(state.sync.notify_local_change())?;
    }
    Ok(finish_notification(&app, &state, &payload.record_id))
}

/// 一次性关闭队列中的全部提醒（均记为“已关闭”）。
#[tauri::command]
pub fn ack_all_notifications(app: tauri::AppHandle, state: State<AppState>) -> ApiResult<()> {
    let drained = state.scheduler.queue().drain();
    for item in &drained {
        into_api(
            state
                .db
                .update_reminder_record_action(&item.record_id, ReminderAction::Dismissed),
        )?;
    }
    if !drained.is_empty() {
        into_api(state.sync.notify_local_change())?;
    }
    scheduler::publish_queue(&app, &[]);
    Ok(())
}

/// 在提醒弹窗中直接完成一次性待办：记录标记为“已完成”，任务完成并关闭其便签。
#[tauri::command]
pub fn complete_notification(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: CompleteNotificationPayload,
) -> ApiResult<Vec<NotificationPayload>> {
    into_api(
        state
            .db
            .update_reminder_record_action(&payload.record_id, ReminderAction::Completed),
    )?;
    if let Some(task) = into_api(state.db.get_task(&payload.reminder_id))? {
        if task.status != TaskStatus::Completed && task.deleted_at.is_none() {
            into_api(state.db.complete_task(&task.id))?;
        }
        state.scheduler.cancel_task(&task.id);
        // `complete_task` 已在同一次更新中清掉 `sticky_is_open`，这里只收起窗口。
        hide_sticky_note_window(&app, &task.id);
    }
    // 同一任务可能还有其他排队中的提醒，一并撤下。
    let _ = state
        .scheduler
        .queue()
        .remove_reminder(&payload.reminder_id);
    into_api(state.sync.notify_local_change())?;
    let remaining = finish_notification(&app, &state, &payload.record_id);
    let _ = app.emit("data-updated", ());
    Ok(remaining)
}

fn queued_family(state: &AppState, record_id: &str) -> Option<FamilyReminder> {
    state
        .scheduler
        .queue()
        .snapshot()
        .into_iter()
        .find(|item| item.record_id == record_id)?
        .family
}

/// 在提醒弹窗中完成家庭待办（v3.2.27）：服务端成功后才改记录并撤下；失败时返回原因，弹窗保留。
#[tauri::command]
pub async fn complete_family_notification(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    record_id: String,
) -> ApiResult<Vec<NotificationPayload>> {
    if let Some(reminder) = queued_family(&state, &record_id) {
        into_api(state.family.complete(&reminder).await)?;
        into_api(
            state
                .db
                .update_reminder_record_action(&record_id, ReminderAction::Completed),
        )?;
        into_api(state.sync.notify_local_change())?;
    }
    Ok(finish_notification(&app, &state, &record_id))
}

#[tauri::command]
pub fn snooze_notification(
    app: tauri::AppHandle,
    state: State<AppState>,
    payload: SnoozePayload,
) -> ApiResult<Vec<NotificationPayload>> {
    let snooze_until = snooze_target(payload.until.as_deref(), payload.minutes);
    into_api(
        state
            .db
            .update_reminder_record_action(&payload.record_id, ReminderAction::Snoozed),
    )?;
    match payload.reminder_type {
        ReminderKind::Task => {
            if let Some(mut task) = into_api(state.db.get_task(&payload.reminder_id))? {
                // 多次提醒（v3.2.0）：推迟不越过下一个提醒点。
                let reminder_time = into_api(crate::commands::tasks::postpone_target(
                    &state,
                    &task.id,
                    &snooze_until,
                ))?;
                into_api(state.db.update_task(
                    &task.id,
                    &task.description,
                    task.sticky_content.clone(),
                    Some(reminder_time.clone()),
                    None,
                ))?;
                task.reminder_time = Some(reminder_time);
                state.scheduler.cancel_task(&task.id);
                emit_sticky_note_reminder(&app, &task.id, task.reminder_time.clone());
                into_api(state.scheduler.schedule_task(task))?;
            }
        }
        ReminderKind::Recurring => {
            if let Some(mut task) = into_api(state.db.get_recurring_task(&payload.reminder_id))? {
                if task.temp_trigger.is_none() {
                    // 推迟记为一次临时提醒（v2.2.4）：不改常规的下次触发，也不恢复已暂停（含已结束）的循环；
                    // 被临时提醒替代的那一次也不会因为推迟重新出现。
                    into_api(
                        state
                            .db
                            .set_recurring_temp(&task.id, Some(&snooze_until), None),
                    )?;
                    if let Some(task) = into_api(state.db.get_recurring_task(&task.id))? {
                        into_api(state.scheduler.schedule_temp(&task))?;
                    }
                } else {
                    // 已有另一条临时提醒时不覆盖它，按原方式把下次触发改到推迟后的时间。
                    task.next_trigger = snooze_until.clone();
                    task.is_paused = false;
                    into_api(state.db.update_recurring_task(&task))?;
                    into_api(state.scheduler.schedule_recurring(task))?;
                }
            }
        }
        ReminderKind::Family => {
            if let Some(reminder) = queued_family(&state, &payload.record_id) {
                state.family.snooze(&reminder, &snooze_until);
            }
        }
        ReminderKind::Unknown(_) => {}
    }
    into_api(state.sync.notify_local_change())?;
    Ok(finish_notification(&app, &state, &payload.record_id))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttentionPreviewPayload {
    effect: String,
    until_handled: bool,
    #[serde(default = "default_intensity")]
    intensity: i64,
    #[serde(default)]
    color: String,
    screen: String,
    theme: String,
}

fn default_intensity() -> i64 {
    attention::INTENSITY_DEFAULT
}

/// 设置中的“预览”：按草稿在每块屏幕上播放一次全屏效果（不弹提醒、不写记录）。
#[tauri::command]
pub async fn preview_attention(
    app: tauri::AppHandle,
    payload: AttentionPreviewPayload,
) -> ApiResult<()> {
    if !attention::supported() {
        return Err("全屏提醒效果目前只支持 Windows".to_string());
    }
    let options = EffectOptions {
        effect: payload.effect,
        until_handled: payload.until_handled,
        intensity: payload.intensity,
        color: payload.color,
        theme: payload.theme,
    };
    let popup = attention::target_screen(&app, &payload.screen);
    attention::play(&app, AttentionPayload::preview(&options), popup);
    Ok(())
}

/// 设置中的弹窗大小“预览”（v3.2.19）：按草稿的大小显示几秒示例卡片（不写记录、不响铃）。
#[tauri::command]
pub async fn preview_notification_popup(
    state: State<'_, AppState>,
    scale: i64,
    screen: String,
) -> ApiResult<()> {
    into_api(state.scheduler.preview_popup(scale, &screen))
}

/// 点了示例卡片：立即结束预览。
#[tauri::command]
pub async fn end_notification_preview(state: State<'_, AppState>) -> ApiResult<()> {
    state.scheduler.end_preview(None);
    Ok(())
}

/// 是否正在预览（弹窗页面第一次加载时事件可能已经错过）。
#[tauri::command]
pub fn is_notification_previewing(state: State<AppState>) -> bool {
    state.scheduler.previewing()
}

#[tauri::command]
pub fn get_notification_queue(state: State<AppState>) -> ApiResult<Vec<NotificationPayload>> {
    Ok(state.scheduler.queue().snapshot())
}

/// 稍后提醒的目标时间：指定了未来的时间（如“明早 9 点”）就用它，否则从现在起推迟
/// `minutes` 分钟（至少 1 分钟）。
fn snooze_target(until: Option<&str>, minutes: i64) -> String {
    let now = time::now();
    let target = until
        .and_then(time::parse_datetime_any)
        .filter(|value| *value > now)
        .unwrap_or_else(|| now + chrono::Duration::minutes(minutes.max(1)));
    time::format_datetime(&target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snooze_target_uses_future_until_or_minutes() {
        let _now = time::fix_now("2026-09-30T21:50");
        assert_eq!(
            snooze_target(Some("2026-10-01T09:00"), 15),
            "2026-10-01T09:00:00"
        );
        // 指定的时间已过或无法解析：按分钟推迟。
        assert_eq!(
            snooze_target(Some("2026-09-30T21:00"), 15),
            "2026-09-30T22:05:00"
        );
        assert_eq!(snooze_target(Some("明早"), 15), "2026-09-30T22:05:00");
        assert_eq!(snooze_target(None, 0), "2026-09-30T21:51:00");
    }

    #[test]
    fn cleanup_cutoff_rejects_invalid_and_future_values() {
        let _now = time::fix_now("2026-11-06T10:00");
        assert_eq!(
            parse_cleanup_cutoff("2026-05-06T00:00:00").unwrap(),
            time::parse_datetime_any("2026-05-06T00:00").unwrap()
        );
        assert!(parse_cleanup_cutoff("半年前").is_err());
        assert!(parse_cleanup_cutoff("2026-11-07T00:00:00").is_err());
    }
}
