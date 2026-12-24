//! 增量同步（Pull / Push）、模式切换全量合并（Merge）与 SSE 实时事件推送。

use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::time::Duration;

use axum::{
    extract::{Query, State},
    response::sse::{Event, KeepAlive, Sse},
    Json,
};
use chrono::Utc;
use futures_core::Stream;
use serde::Deserialize;
use sqlx::{MySql, QueryBuilder, Row, Transaction};
use task_reminder_core::kinds::{
    ReminderAction, ReminderKind, RepeatMode, TaskStatus, TaskType, TimeSessionKind,
};
use task_reminder_core::lww::is_incoming_newer;
use task_reminder_core::presence::Presence;
use task_reminder_core::protocol::{
    SyncChangeSet, SyncEventPayload, SyncMergeRequest, SyncMergeResponse, SyncMergeSummary,
    SyncPullResponse, SyncPushRequest, SyncPushResponse, SyncRecurringTaskRow,
    SyncReminderRecordRow, SyncTaskRow, SyncTimeSessionRow,
};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::state::AppState;

const DEFAULT_PULL_LIMIT: i64 = 500;
const MAX_PULL_LIMIT: i64 = 2000;
const SQL_IN_CHUNK_SIZE: usize = 500;
const SQL_UPSERT_MAX_ROWS: usize = 200;
const SQL_UPSERT_MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Deserialize)]
pub struct PullQuery {
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub limit: Option<i64>,
}

pub(crate) fn task_from_row(
    row: &sqlx::mysql::MySqlRow,
) -> Result<(SyncTaskRow, i64), sqlx::Error> {
    let type_str: String = row.try_get("type")?;
    let status_str: String = row.try_get("status")?;
    let sticky_is_open: i8 = row.try_get("sticky_is_open")?;
    let urgent: i8 = row.try_get("urgent")?;
    let priority: i32 = row.try_get("priority")?;
    let server_seq: i64 = row.try_get("server_seq")?;
    Ok((
        SyncTaskRow {
            id: row.try_get("id")?,
            description: row.try_get("description")?,
            task_type: TaskType::parse(&type_str),
            status: TaskStatus::parse(&status_str),
            created_at: row.try_get("created_at")?,
            completed_at: row.try_get("completed_at")?,
            reminder_time: row.try_get("reminder_time")?,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
            sticky_content: row.try_get("sticky_content")?,
            sticky_pos_x: row.try_get("sticky_pos_x")?,
            sticky_pos_y: row.try_get("sticky_pos_y")?,
            sticky_is_open: sticky_is_open != 0,
            sticky_width: row.try_get("sticky_width")?,
            sticky_height: row.try_get("sticky_height")?,
            tags: row.try_get("tags")?,
            priority: i64::from(priority),
            due_at: row.try_get("due_at")?,
            sticky_color: row.try_get("sticky_color")?,
            sort_order: row.try_get("sort_order")?,
            project: row.try_get("project")?,
            urgent: urgent != 0,
            reminder_offsets: Presence::from_option(row.try_get("reminder_offsets")?),
            is_note: note_from_db(row.try_get("is_note")?),
        },
        server_seq,
    ))
}

/// 记事标记只有“是”与 NULL 两种规范形式，0 与 NULL 都按待办处理，避免比较时把两者当成变化。
fn note_from_db(value: Option<i8>) -> Presence<bool> {
    if value.is_some_and(|v| v != 0) {
        Presence::Value(true)
    } else {
        Presence::Null
    }
}

fn note_to_db(row: &SyncTaskRow) -> Option<i8> {
    row.note_flag().then_some(1)
}

pub(crate) fn recurring_from_row(
    row: &sqlx::mysql::MySqlRow,
) -> Result<(SyncRecurringTaskRow, i64), sqlx::Error> {
    let type_str: String = row.try_get("type")?;
    let status_str: String = row.try_get("status")?;
    let repeat_mode_str: String = row.try_get("repeat_mode")?;
    let interval_minutes: i32 = row.try_get("interval_minutes")?;
    let is_paused: i8 = row.try_get("is_paused")?;
    let schedule_weekday: Option<i32> = row.try_get("schedule_weekday")?;
    let schedule_day: Option<i32> = row.try_get("schedule_day")?;
    let schedule_weekdays: Option<i32> = row.try_get("schedule_weekdays")?;
    let remaining_count: Option<i32> = row.try_get("remaining_count")?;
    let server_seq: i64 = row.try_get("server_seq")?;
    Ok((
        SyncRecurringTaskRow {
            id: row.try_get("id")?,
            description: row.try_get("description")?,
            task_type: TaskType::parse(&type_str),
            status: TaskStatus::parse(&status_str),
            created_at: row.try_get("created_at")?,
            completed_at: row.try_get("completed_at")?,
            interval_minutes: i64::from(interval_minutes),
            last_triggered: row.try_get("last_triggered")?,
            next_trigger: row.try_get("next_trigger")?,
            is_paused: is_paused != 0,
            start_time: row.try_get("start_time")?,
            end_time: row.try_get("end_time")?,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
            repeat_mode: RepeatMode::parse(&repeat_mode_str),
            schedule_time: row.try_get("schedule_time")?,
            schedule_weekday: schedule_weekday.map(i64::from),
            schedule_day: schedule_day.map(i64::from),
            cron_expression: row.try_get("cron_expression")?,
            schedule_weekdays: schedule_weekdays.map(i64::from),
            tags: row.try_get("tags")?,
            ends_on: row.try_get("ends_on")?,
            remaining_count: remaining_count.map(i64::from),
            temp_trigger: row.try_get("temp_trigger")?,
            temp_replaces: row.try_get("temp_replaces")?,
            repeat_options: Presence::from_option(row.try_get("repeat_options")?),
        },
        server_seq,
    ))
}

pub(crate) fn record_from_row(
    row: &sqlx::mysql::MySqlRow,
) -> Result<(SyncReminderRecordRow, i64), sqlx::Error> {
    let type_str: String = row.try_get("type")?;
    let action_str: String = row.try_get("action")?;
    let server_seq: i64 = row.try_get("server_seq")?;
    Ok((
        SyncReminderRecordRow {
            id: row.try_get("id")?,
            reminder_id: row.try_get("reminder_id")?,
            description: row.try_get("description")?,
            reminder_type: ReminderKind::parse(&type_str),
            trigger_time: row.try_get("trigger_time")?,
            close_time: row.try_get("close_time")?,
            action: ReminderAction::parse(&action_str),
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
        },
        server_seq,
    ))
}

pub(crate) fn session_from_row(
    row: &sqlx::mysql::MySqlRow,
) -> Result<(SyncTimeSessionRow, i64), sqlx::Error> {
    let kind_str: String = row.try_get("kind")?;
    let duration_seconds: i32 = row.try_get("duration_seconds")?;
    let planned_seconds: Option<i32> = row.try_get("planned_seconds")?;
    let completed: i8 = row.try_get("completed")?;
    let server_seq: i64 = row.try_get("server_seq")?;
    Ok((
        SyncTimeSessionRow {
            id: row.try_get("id")?,
            task_id: row.try_get("task_id")?,
            description: row.try_get("description")?,
            kind: TimeSessionKind::parse(&kind_str),
            started_at: row.try_get("started_at")?,
            ended_at: row.try_get("ended_at")?,
            duration_seconds: i64::from(duration_seconds),
            planned_seconds: planned_seconds.map(i64::from),
            completed: completed != 0,
            updated_at: row.try_get("updated_at")?,
            deleted_at: row.try_get("deleted_at")?,
        },
        server_seq,
    ))
}

pub(crate) const SELECT_TASK_COLS: &str =
    "id, description, type, status, created_at, completed_at, reminder_time,
    updated_at, deleted_at, sticky_content, sticky_pos_x, sticky_pos_y, sticky_is_open,
    sticky_width, sticky_height, tags, priority, due_at, sticky_color, sort_order,
    project, urgent, reminder_offsets, is_note, server_seq";

pub(crate) const SELECT_RECURRING_COLS: &str =
    "id, description, type, status, created_at, completed_at,
    interval_minutes, last_triggered, next_trigger, is_paused, start_time, end_time,
    updated_at, deleted_at, repeat_mode, schedule_time, schedule_weekday, schedule_day,
    cron_expression, schedule_weekdays, tags, ends_on, remaining_count, temp_trigger,
    temp_replaces, repeat_options, server_seq";

pub(crate) const SELECT_RECORD_COLS: &str =
    "id, reminder_id, description, type, trigger_time, close_time,
    action, updated_at, deleted_at, server_seq";

pub(crate) const SELECT_SESSION_COLS: &str =
    "id, task_id, description, kind, started_at, ended_at, duration_seconds,
    planned_seconds, completed, updated_at, deleted_at, server_seq";

/// MySQL `INT` 列的取值范围内截断（计时秒数来自客户端，防止溢出导致整批写入失败）。
fn clamp_i32(value: i64) -> i32 {
    value.clamp(0, i64::from(i32::MAX)) as i32
}

struct PendingUpserts<'a, T> {
    rows: Vec<(&'a T, i64)>,
    index_by_id: HashMap<&'a str, usize>,
}

impl<'a, T> Default for PendingUpserts<'a, T> {
    fn default() -> Self {
        Self {
            rows: Vec::new(),
            index_by_id: HashMap::new(),
        }
    }
}

impl<'a, T> PendingUpserts<'a, T> {
    fn record(&mut self, id: &'a str, row: &'a T, seq: i64) {
        if let Some(&idx) = self.index_by_id.get(id) {
            self.rows[idx] = (row, seq);
        } else {
            let idx = self.rows.len();
            self.rows.push((row, seq));
            self.index_by_id.insert(id, idx);
        }
    }
}

fn slice_sql_batches<'a, T, F>(
    rows: &'a [(&'a T, i64)],
    max_rows: usize,
    max_bytes: usize,
    mut estimate: F,
) -> Vec<&'a [(&'a T, i64)]>
where
    F: FnMut(&T) -> usize,
{
    if rows.is_empty() {
        return Vec::new();
    }
    let max_rows = max_rows.max(1);
    let max_bytes = max_bytes.max(1);
    let mut batches = Vec::new();
    let mut start = 0usize;
    let mut count = 0usize;
    let mut bytes = 0usize;

    for (idx, (row, _)) in rows.iter().enumerate() {
        let row_bytes = estimate(row);
        if count > 0 && (count >= max_rows || bytes.saturating_add(row_bytes) > max_bytes) {
            batches.push(&rows[start..idx]);
            start = idx;
            count = 0;
            bytes = 0;
        }
        count += 1;
        bytes = bytes.saturating_add(row_bytes);
    }
    if start < rows.len() {
        batches.push(&rows[start..]);
    }
    batches
}

/// 推送与合并前校验 v3.2.0 新增列（JSON 格式与长度），不合格时拒绝整个请求。
fn validate_extensions(changes: &SyncChangeSet) -> ServerResult<()> {
    for row in &changes.tasks {
        row.validate_extensions()
            .map_err(|err| ServerError::BadRequest(format!("待办 {}：{}", row.id, err)))?;
    }
    for row in &changes.recurring_tasks {
        row.validate_extensions()
            .map_err(|err| ServerError::BadRequest(format!("循环提醒 {}：{}", row.id, err)))?;
    }
    Ok(())
}

/// 旧版本客户端不认识的新增列在推送中缺省：继承库中现值，避免整行覆盖时被抹成 NULL。
/// 须在 LWW 比较之前调用，这样“内容相同”的判断也不受缺省影响。
fn inherit_absent_tasks(rows: &mut [SyncTaskRow], existing: &HashMap<String, SyncTaskRow>) {
    for row in rows {
        if let Some(current) = existing.get(&row.id) {
            row.inherit_absent_from(current);
        }
    }
}

fn inherit_absent_recurring(
    rows: &mut [SyncRecurringTaskRow],
    existing: &HashMap<String, SyncRecurringTaskRow>,
) {
    for row in rows {
        if let Some(current) = existing.get(&row.id) {
            row.inherit_absent_from(current);
        }
    }
}

pub(crate) async fn fetch_existing_tasks(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    ids: &[&str],
) -> Result<HashMap<String, SyncTaskRow>, sqlx::Error> {
    let mut existing = HashMap::new();
    if ids.is_empty() {
        return Ok(existing);
    }
    for chunk in ids.chunks(SQL_IN_CHUNK_SIZE) {
        let mut qb = QueryBuilder::<MySql>::new(format!(
            "SELECT {} FROM tasks WHERE user_id = ",
            SELECT_TASK_COLS
        ));
        qb.push_bind(user_id);
        qb.push(" AND id IN (");
        let mut separated = qb.separated(", ");
        for id in chunk {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let rows = qb.build().fetch_all(&mut **tx).await?;
        for r in &rows {
            let (item, _) = task_from_row(r)?;
            existing.insert(item.id.clone(), item);
        }
    }
    Ok(existing)
}

pub(crate) async fn fetch_existing_recurring(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    ids: &[&str],
) -> Result<HashMap<String, SyncRecurringTaskRow>, sqlx::Error> {
    let mut existing = HashMap::new();
    if ids.is_empty() {
        return Ok(existing);
    }
    for chunk in ids.chunks(SQL_IN_CHUNK_SIZE) {
        let mut qb = QueryBuilder::<MySql>::new(format!(
            "SELECT {} FROM recurring_tasks WHERE user_id = ",
            SELECT_RECURRING_COLS
        ));
        qb.push_bind(user_id);
        qb.push(" AND id IN (");
        let mut separated = qb.separated(", ");
        for id in chunk {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let rows = qb.build().fetch_all(&mut **tx).await?;
        for r in &rows {
            let (item, _) = recurring_from_row(r)?;
            existing.insert(item.id.clone(), item);
        }
    }
    Ok(existing)
}

pub(crate) async fn fetch_existing_records(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    ids: &[&str],
) -> Result<HashMap<String, SyncReminderRecordRow>, sqlx::Error> {
    let mut existing = HashMap::new();
    if ids.is_empty() {
        return Ok(existing);
    }
    for chunk in ids.chunks(SQL_IN_CHUNK_SIZE) {
        let mut qb = QueryBuilder::<MySql>::new(format!(
            "SELECT {} FROM reminder_records WHERE user_id = ",
            SELECT_RECORD_COLS
        ));
        qb.push_bind(user_id);
        qb.push(" AND id IN (");
        let mut separated = qb.separated(", ");
        for id in chunk {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let rows = qb.build().fetch_all(&mut **tx).await?;
        for r in &rows {
            let (item, _) = record_from_row(r)?;
            existing.insert(item.id.clone(), item);
        }
    }
    Ok(existing)
}

pub(crate) async fn fetch_existing_sessions(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    ids: &[&str],
) -> Result<HashMap<String, SyncTimeSessionRow>, sqlx::Error> {
    let mut existing = HashMap::new();
    if ids.is_empty() {
        return Ok(existing);
    }
    for chunk in ids.chunks(SQL_IN_CHUNK_SIZE) {
        let mut qb = QueryBuilder::<MySql>::new(format!(
            "SELECT {} FROM time_sessions WHERE user_id = ",
            SELECT_SESSION_COLS
        ));
        qb.push_bind(user_id);
        qb.push(" AND id IN (");
        let mut separated = qb.separated(", ");
        for id in chunk {
            separated.push_bind(*id);
        }
        separated.push_unseparated(")");
        let rows = qb.build().fetch_all(&mut **tx).await?;
        for r in &rows {
            let (item, _) = session_from_row(r)?;
            existing.insert(item.id.clone(), item);
        }
    }
    Ok(existing)
}

pub(crate) async fn upsert_tasks_batch(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    rows: &[(&SyncTaskRow, i64)],
) -> Result<(), sqlx::Error> {
    for batch in slice_sql_batches(
        rows,
        SQL_UPSERT_MAX_ROWS,
        SQL_UPSERT_MAX_BYTES,
        SyncTaskRow::estimated_json_bytes,
    ) {
        let mut qb = QueryBuilder::<MySql>::new(
            "INSERT INTO tasks (
                user_id, id, description, type, status, created_at, completed_at, reminder_time,
                updated_at, deleted_at, sticky_content, sticky_pos_x, sticky_pos_y, sticky_is_open,
                sticky_width, sticky_height, tags, priority, due_at, sticky_color, sort_order,
                project, urgent, reminder_offsets, is_note, server_seq
            ) ",
        );
        qb.push_values(batch, |mut b, (row, seq)| {
            b.push_bind(user_id)
                .push_bind(&row.id)
                .push_bind(&row.description)
                .push_bind(row.task_type.as_str())
                .push_bind(row.status.as_str())
                .push_bind(&row.created_at)
                .push_bind(&row.completed_at)
                .push_bind(&row.reminder_time)
                .push_bind(&row.updated_at)
                .push_bind(&row.deleted_at)
                .push_bind(&row.sticky_content)
                .push_bind(row.sticky_pos_x)
                .push_bind(row.sticky_pos_y)
                .push_bind(if row.sticky_is_open { 1i8 } else { 0i8 })
                .push_bind(row.sticky_width)
                .push_bind(row.sticky_height)
                .push_bind(&row.tags)
                .push_bind(row.priority as i32)
                .push_bind(&row.due_at)
                .push_bind(&row.sticky_color)
                .push_bind(row.sort_order)
                .push_bind(&row.project)
                .push_bind(if row.urgent { 1i8 } else { 0i8 })
                .push_bind(row.reminder_offsets.to_option())
                .push_bind(note_to_db(row))
                .push_bind(*seq);
        });
        qb.push(
            " ON DUPLICATE KEY UPDATE
                description = VALUES(description),
                type = VALUES(type),
                status = VALUES(status),
                created_at = VALUES(created_at),
                completed_at = VALUES(completed_at),
                reminder_time = VALUES(reminder_time),
                updated_at = VALUES(updated_at),
                deleted_at = VALUES(deleted_at),
                sticky_content = VALUES(sticky_content),
                sticky_pos_x = VALUES(sticky_pos_x),
                sticky_pos_y = VALUES(sticky_pos_y),
                sticky_is_open = VALUES(sticky_is_open),
                sticky_width = VALUES(sticky_width),
                sticky_height = VALUES(sticky_height),
                tags = VALUES(tags),
                priority = VALUES(priority),
                due_at = VALUES(due_at),
                sticky_color = VALUES(sticky_color),
                sort_order = VALUES(sort_order),
                project = VALUES(project),
                urgent = VALUES(urgent),
                reminder_offsets = VALUES(reminder_offsets),
                is_note = VALUES(is_note),
                server_seq = VALUES(server_seq)",
        );
        qb.build().execute(&mut **tx).await?;
    }
    Ok(())
}

pub(crate) async fn upsert_recurring_batch(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    rows: &[(&SyncRecurringTaskRow, i64)],
) -> Result<(), sqlx::Error> {
    for batch in slice_sql_batches(
        rows,
        SQL_UPSERT_MAX_ROWS,
        SQL_UPSERT_MAX_BYTES,
        SyncRecurringTaskRow::estimated_json_bytes,
    ) {
        let mut qb = QueryBuilder::<MySql>::new(
            "INSERT INTO recurring_tasks (
                user_id, id, description, type, status, created_at, completed_at,
                interval_minutes, last_triggered, next_trigger, is_paused, start_time, end_time,
                updated_at, deleted_at, repeat_mode, schedule_time, schedule_weekday, schedule_day,
                cron_expression, schedule_weekdays, tags, ends_on, remaining_count, temp_trigger,
                temp_replaces, repeat_options, server_seq
            ) ",
        );
        qb.push_values(batch, |mut b, (row, seq)| {
            b.push_bind(user_id)
                .push_bind(&row.id)
                .push_bind(&row.description)
                .push_bind(row.task_type.as_str())
                .push_bind(row.status.as_str())
                .push_bind(&row.created_at)
                .push_bind(&row.completed_at)
                .push_bind(row.interval_minutes as i32)
                .push_bind(&row.last_triggered)
                .push_bind(&row.next_trigger)
                .push_bind(if row.is_paused { 1i8 } else { 0i8 })
                .push_bind(&row.start_time)
                .push_bind(&row.end_time)
                .push_bind(&row.updated_at)
                .push_bind(&row.deleted_at)
                .push_bind(row.repeat_mode.as_str())
                .push_bind(&row.schedule_time)
                .push_bind(row.schedule_weekday.map(|v| v as i32))
                .push_bind(row.schedule_day.map(|v| v as i32))
                .push_bind(&row.cron_expression)
                .push_bind(row.schedule_weekdays.map(|v| v as i32))
                .push_bind(&row.tags)
                .push_bind(&row.ends_on)
                .push_bind(row.remaining_count.map(|v| v as i32))
                .push_bind(&row.temp_trigger)
                .push_bind(&row.temp_replaces)
                .push_bind(row.repeat_options.to_option())
                .push_bind(*seq);
        });
        qb.push(
            " ON DUPLICATE KEY UPDATE
                description = VALUES(description),
                type = VALUES(type),
                status = VALUES(status),
                created_at = VALUES(created_at),
                completed_at = VALUES(completed_at),
                interval_minutes = VALUES(interval_minutes),
                last_triggered = VALUES(last_triggered),
                next_trigger = VALUES(next_trigger),
                is_paused = VALUES(is_paused),
                start_time = VALUES(start_time),
                end_time = VALUES(end_time),
                updated_at = VALUES(updated_at),
                deleted_at = VALUES(deleted_at),
                repeat_mode = VALUES(repeat_mode),
                schedule_time = VALUES(schedule_time),
                schedule_weekday = VALUES(schedule_weekday),
                schedule_day = VALUES(schedule_day),
                cron_expression = VALUES(cron_expression),
                schedule_weekdays = VALUES(schedule_weekdays),
                tags = VALUES(tags),
                ends_on = VALUES(ends_on),
                remaining_count = VALUES(remaining_count),
                temp_trigger = VALUES(temp_trigger),
                temp_replaces = VALUES(temp_replaces),
                repeat_options = VALUES(repeat_options),
                server_seq = VALUES(server_seq)",
        );
        qb.build().execute(&mut **tx).await?;
    }
    Ok(())
}

pub(crate) async fn upsert_records_batch(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    rows: &[(&SyncReminderRecordRow, i64)],
) -> Result<(), sqlx::Error> {
    for batch in slice_sql_batches(
        rows,
        SQL_UPSERT_MAX_ROWS,
        SQL_UPSERT_MAX_BYTES,
        SyncReminderRecordRow::estimated_json_bytes,
    ) {
        let mut qb = QueryBuilder::<MySql>::new(
            "INSERT INTO reminder_records (
                user_id, id, reminder_id, description, type, trigger_time, close_time,
                action, updated_at, deleted_at, server_seq
            ) ",
        );
        qb.push_values(batch, |mut b, (row, seq)| {
            b.push_bind(user_id)
                .push_bind(&row.id)
                .push_bind(&row.reminder_id)
                .push_bind(&row.description)
                .push_bind(row.reminder_type.as_str())
                .push_bind(&row.trigger_time)
                .push_bind(&row.close_time)
                .push_bind(row.action.as_str())
                .push_bind(&row.updated_at)
                .push_bind(&row.deleted_at)
                .push_bind(*seq);
        });
        qb.push(
            " ON DUPLICATE KEY UPDATE
                reminder_id = VALUES(reminder_id),
                description = VALUES(description),
                type = VALUES(type),
                trigger_time = VALUES(trigger_time),
                close_time = VALUES(close_time),
                action = VALUES(action),
                updated_at = VALUES(updated_at),
                deleted_at = VALUES(deleted_at),
                server_seq = VALUES(server_seq)",
        );
        qb.build().execute(&mut **tx).await?;
    }
    Ok(())
}

pub(crate) async fn upsert_sessions_batch(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
    rows: &[(&SyncTimeSessionRow, i64)],
) -> Result<(), sqlx::Error> {
    for batch in slice_sql_batches(
        rows,
        SQL_UPSERT_MAX_ROWS,
        SQL_UPSERT_MAX_BYTES,
        SyncTimeSessionRow::estimated_json_bytes,
    ) {
        let mut qb = QueryBuilder::<MySql>::new(
            "INSERT INTO time_sessions (
                user_id, id, task_id, description, kind, started_at, ended_at,
                duration_seconds, planned_seconds, completed, updated_at, deleted_at, server_seq
            ) ",
        );
        qb.push_values(batch, |mut b, (row, seq)| {
            b.push_bind(user_id)
                .push_bind(&row.id)
                .push_bind(&row.task_id)
                .push_bind(&row.description)
                .push_bind(row.kind.as_str())
                .push_bind(&row.started_at)
                .push_bind(&row.ended_at)
                .push_bind(clamp_i32(row.duration_seconds))
                .push_bind(row.planned_seconds.map(clamp_i32))
                .push_bind(if row.completed { 1i8 } else { 0i8 })
                .push_bind(&row.updated_at)
                .push_bind(&row.deleted_at)
                .push_bind(*seq);
        });
        qb.push(
            " ON DUPLICATE KEY UPDATE
                task_id = VALUES(task_id),
                description = VALUES(description),
                kind = VALUES(kind),
                started_at = VALUES(started_at),
                ended_at = VALUES(ended_at),
                duration_seconds = VALUES(duration_seconds),
                planned_seconds = VALUES(planned_seconds),
                completed = VALUES(completed),
                updated_at = VALUES(updated_at),
                deleted_at = VALUES(deleted_at),
                server_seq = VALUES(server_seq)",
        );
        qb.build().execute(&mut **tx).await?;
    }
    Ok(())
}

pub async fn pull(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<PullQuery>,
) -> ServerResult<Json<SyncPullResponse>> {
    let since = query.since.max(0);
    let limit = query
        .limit
        .unwrap_or(DEFAULT_PULL_LIMIT)
        .clamp(1, MAX_PULL_LIMIT);
    let fetch_limit = limit + 1;

    let current_user_seq: i64 = sqlx::query("SELECT sync_seq FROM users WHERE id = ?")
        .bind(&auth.user_id)
        .fetch_one(&state.pool)
        .await?
        .try_get("sync_seq")?;

    let task_sql = format!(
        "SELECT {} FROM tasks WHERE user_id = ? AND server_seq > ? ORDER BY server_seq ASC LIMIT ?",
        SELECT_TASK_COLS
    );
    let recurring_sql = format!(
        "SELECT {} FROM recurring_tasks WHERE user_id = ? AND server_seq > ? ORDER BY server_seq ASC LIMIT ?",
        SELECT_RECURRING_COLS
    );
    let record_sql = format!(
        "SELECT {} FROM reminder_records WHERE user_id = ? AND server_seq > ? ORDER BY server_seq ASC LIMIT ?",
        SELECT_RECORD_COLS
    );

    let task_rows = sqlx::query(&task_sql)
        .bind(&auth.user_id)
        .bind(since)
        .bind(fetch_limit)
        .fetch_all(&state.pool)
        .await?;
    let recurring_rows = sqlx::query(&recurring_sql)
        .bind(&auth.user_id)
        .bind(since)
        .bind(fetch_limit)
        .fetch_all(&state.pool)
        .await?;
    let record_rows = sqlx::query(&record_sql)
        .bind(&auth.user_id)
        .bind(since)
        .bind(fetch_limit)
        .fetch_all(&state.pool)
        .await?;
    let session_sql = format!(
        "SELECT {} FROM time_sessions WHERE user_id = ? AND server_seq > ? ORDER BY server_seq ASC LIMIT ?",
        SELECT_SESSION_COLS
    );
    let session_rows = sqlx::query(&session_sql)
        .bind(&auth.user_id)
        .bind(since)
        .bind(fetch_limit)
        .fetch_all(&state.pool)
        .await?;

    let mut tasks = Vec::with_capacity(task_rows.len());
    for r in &task_rows {
        tasks.push(task_from_row(r)?);
    }
    let mut recurring = Vec::with_capacity(recurring_rows.len());
    for r in &recurring_rows {
        recurring.push(recurring_from_row(r)?);
    }
    let mut records = Vec::with_capacity(record_rows.len());
    for r in &record_rows {
        records.push(record_from_row(r)?);
    }
    let mut sessions = Vec::with_capacity(session_rows.len());
    for r in &session_rows {
        sessions.push(session_from_row(r)?);
    }

    let limit_usize = limit as usize;
    let mut cutoffs = Vec::new();
    if tasks.len() > limit_usize {
        cutoffs.push(tasks[limit_usize - 1].1);
    }
    if recurring.len() > limit_usize {
        cutoffs.push(recurring[limit_usize - 1].1);
    }
    if records.len() > limit_usize {
        cutoffs.push(records[limit_usize - 1].1);
    }
    if sessions.len() > limit_usize {
        cutoffs.push(sessions[limit_usize - 1].1);
    }

    let (server_seq, has_more) = if let Some(cutoff) = cutoffs.into_iter().min() {
        tasks.retain(|(_, seq)| *seq <= cutoff);
        recurring.retain(|(_, seq)| *seq <= cutoff);
        records.retain(|(_, seq)| *seq <= cutoff);
        sessions.retain(|(_, seq)| *seq <= cutoff);
        (cutoff, true)
    } else {
        let max_seen = tasks
            .iter()
            .map(|(_, s)| *s)
            .chain(recurring.iter().map(|(_, s)| *s))
            .chain(records.iter().map(|(_, s)| *s))
            .chain(sessions.iter().map(|(_, s)| *s))
            .max()
            .unwrap_or(since);
        (max_seen.max(current_user_seq).max(since), false)
    };

    Ok(Json(SyncPullResponse {
        server_seq,
        has_more,
        changes: SyncChangeSet {
            tasks: tasks.into_iter().map(|(row, _)| row).collect(),
            recurring_tasks: recurring.into_iter().map(|(row, _)| row).collect(),
            reminder_records: records.into_iter().map(|(row, _)| row).collect(),
            time_sessions: sessions.into_iter().map(|(row, _)| row).collect(),
        },
    }))
}

pub async fn push(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut payload): Json<SyncPushRequest>,
) -> ServerResult<Json<SyncPushResponse>> {
    validate_extensions(&payload.changes)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq: i64 = sqlx::query("SELECT sync_seq FROM users WHERE id = ? FOR UPDATE")
        .bind(&auth.user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::Unauthorized("账号不存在".to_string()))?
        .try_get("sync_seq")?;

    let mut seq = initial_seq;
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    let mut server_wins = SyncChangeSet::default();

    // 1. tasks
    let task_ids: Vec<&str> = {
        let mut seen = HashSet::new();
        payload
            .changes
            .tasks
            .iter()
            .filter_map(|r| {
                if !r.id.trim().is_empty() && seen.insert(r.id.as_str()) {
                    Some(r.id.as_str())
                } else {
                    None
                }
            })
            .collect()
    };
    let mut existing_tasks = fetch_existing_tasks(&mut tx, &auth.user_id, &task_ids).await?;
    inherit_absent_tasks(&mut payload.changes.tasks, &existing_tasks);
    let mut task_upserts = PendingUpserts::default();
    for incoming in &payload.changes.tasks {
        if incoming.id.trim().is_empty() {
            continue;
        }
        match existing_tasks.get(&incoming.id) {
            None => {
                seq += 1;
                task_upserts.record(&incoming.id, incoming, seq);
                existing_tasks.insert(incoming.id.clone(), incoming.clone());
                accepted += 1;
            }
            Some(existing_row) => {
                if is_incoming_newer(existing_row.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    task_upserts.record(&incoming.id, incoming, seq);
                    existing_tasks.insert(incoming.id.clone(), incoming.clone());
                    accepted += 1;
                } else if existing_row == incoming {
                    accepted += 1;
                } else {
                    rejected += 1;
                    server_wins.tasks.push(existing_row.clone());
                }
            }
        }
    }
    upsert_tasks_batch(&mut tx, &auth.user_id, &task_upserts.rows).await?;

    // 2. recurring_tasks
    let rec_ids: Vec<&str> = {
        let mut seen = HashSet::new();
        payload
            .changes
            .recurring_tasks
            .iter()
            .filter_map(|r| {
                if !r.id.trim().is_empty() && seen.insert(r.id.as_str()) {
                    Some(r.id.as_str())
                } else {
                    None
                }
            })
            .collect()
    };
    let mut existing_recs = fetch_existing_recurring(&mut tx, &auth.user_id, &rec_ids).await?;
    inherit_absent_recurring(&mut payload.changes.recurring_tasks, &existing_recs);
    let mut rec_upserts = PendingUpserts::default();
    for incoming in &payload.changes.recurring_tasks {
        if incoming.id.trim().is_empty() {
            continue;
        }
        match existing_recs.get(&incoming.id) {
            None => {
                seq += 1;
                rec_upserts.record(&incoming.id, incoming, seq);
                existing_recs.insert(incoming.id.clone(), incoming.clone());
                accepted += 1;
            }
            Some(existing_row) => {
                if is_incoming_newer(existing_row.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    rec_upserts.record(&incoming.id, incoming, seq);
                    existing_recs.insert(incoming.id.clone(), incoming.clone());
                    accepted += 1;
                } else if existing_row == incoming {
                    accepted += 1;
                } else {
                    rejected += 1;
                    server_wins.recurring_tasks.push(existing_row.clone());
                }
            }
        }
    }
    upsert_recurring_batch(&mut tx, &auth.user_id, &rec_upserts.rows).await?;

    // 3. reminder_records
    let record_ids: Vec<&str> = {
        let mut seen = HashSet::new();
        payload
            .changes
            .reminder_records
            .iter()
            .filter_map(|r| {
                if !r.id.trim().is_empty() && seen.insert(r.id.as_str()) {
                    Some(r.id.as_str())
                } else {
                    None
                }
            })
            .collect()
    };
    let mut existing_records = fetch_existing_records(&mut tx, &auth.user_id, &record_ids).await?;
    let mut record_upserts = PendingUpserts::default();
    for incoming in &payload.changes.reminder_records {
        if incoming.id.trim().is_empty() {
            continue;
        }
        match existing_records.get(&incoming.id) {
            None => {
                seq += 1;
                record_upserts.record(&incoming.id, incoming, seq);
                existing_records.insert(incoming.id.clone(), incoming.clone());
                accepted += 1;
            }
            Some(existing_row) => {
                if is_incoming_newer(existing_row.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    record_upserts.record(&incoming.id, incoming, seq);
                    existing_records.insert(incoming.id.clone(), incoming.clone());
                    accepted += 1;
                } else if existing_row == incoming {
                    accepted += 1;
                } else {
                    rejected += 1;
                    server_wins.reminder_records.push(existing_row.clone());
                }
            }
        }
    }
    upsert_records_batch(&mut tx, &auth.user_id, &record_upserts.rows).await?;

    // 4. time_sessions（v3.2.2）
    let session_ids: Vec<&str> = {
        let mut seen = HashSet::new();
        payload
            .changes
            .time_sessions
            .iter()
            .filter_map(|r| {
                if !r.id.trim().is_empty() && seen.insert(r.id.as_str()) {
                    Some(r.id.as_str())
                } else {
                    None
                }
            })
            .collect()
    };
    let mut existing_sessions =
        fetch_existing_sessions(&mut tx, &auth.user_id, &session_ids).await?;
    let mut session_upserts = PendingUpserts::default();
    for incoming in &payload.changes.time_sessions {
        if incoming.id.trim().is_empty() {
            continue;
        }
        match existing_sessions.get(&incoming.id) {
            None => {
                seq += 1;
                session_upserts.record(&incoming.id, incoming, seq);
                existing_sessions.insert(incoming.id.clone(), incoming.clone());
                accepted += 1;
            }
            Some(existing_row) => {
                if is_incoming_newer(existing_row.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    session_upserts.record(&incoming.id, incoming, seq);
                    existing_sessions.insert(incoming.id.clone(), incoming.clone());
                    accepted += 1;
                } else if existing_row == incoming {
                    accepted += 1;
                } else {
                    rejected += 1;
                    server_wins.time_sessions.push(existing_row.clone());
                }
            }
        }
    }
    upsert_sessions_batch(&mut tx, &auth.user_id, &session_upserts.rows).await?;

    if seq != initial_seq {
        sqlx::query("UPDATE users SET sync_seq = ? WHERE id = ?")
            .bind(seq)
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    if seq != initial_seq {
        state.events.publish(
            &auth.user_id,
            SyncEventPayload {
                server_seq: seq,
                device_id: payload.device_id,
            },
        );
    }

    Ok(Json(SyncPushResponse {
        server_seq: seq,
        accepted,
        rejected,
        server_wins,
    }))
}

pub async fn merge(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(mut payload): Json<SyncMergeRequest>,
) -> ServerResult<Json<SyncMergeResponse>> {
    validate_extensions(&payload.changes)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq: i64 = sqlx::query("SELECT sync_seq FROM users WHERE id = ? FOR UPDATE")
        .bind(&auth.user_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::Unauthorized("账号不存在".to_string()))?
        .try_get("sync_seq")?;

    let mut seq = initial_seq;
    let mut summary = SyncMergeSummary::default();
    let mut remote_changes = SyncChangeSet::default();

    // 1. tasks
    let existing_task_rows = sqlx::query(&format!(
        "SELECT {} FROM tasks WHERE user_id = ?",
        SELECT_TASK_COLS
    ))
    .bind(&auth.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing_tasks: HashMap<String, SyncTaskRow> = HashMap::new();
    for r in &existing_task_rows {
        let (item, _) = task_from_row(r)?;
        existing_tasks.insert(item.id.clone(), item);
    }
    inherit_absent_tasks(&mut payload.changes.tasks, &existing_tasks);
    let mut seen_tasks = HashSet::new();
    let mut tasks_to_upsert = Vec::new();
    for incoming in &payload.changes.tasks {
        if incoming.id.trim().is_empty() || !seen_tasks.insert(incoming.id.clone()) {
            continue;
        }
        match existing_tasks.get(&incoming.id) {
            None => {
                seq += 1;
                tasks_to_upsert.push((incoming, seq));
                summary.uploaded += 1;
            }
            Some(existing) => {
                if is_incoming_newer(existing.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    tasks_to_upsert.push((incoming, seq));
                    summary.updated_on_server += 1;
                } else {
                    remote_changes.tasks.push(existing.clone());
                    if existing != incoming {
                        summary.server_wins += 1;
                    }
                }
            }
        }
    }
    upsert_tasks_batch(&mut tx, &auth.user_id, &tasks_to_upsert).await?;
    for (id, row) in existing_tasks {
        if !seen_tasks.contains(&id) {
            remote_changes.tasks.push(row);
            summary.server_only += 1;
        }
    }

    // 2. recurring_tasks
    let existing_rec_rows = sqlx::query(&format!(
        "SELECT {} FROM recurring_tasks WHERE user_id = ?",
        SELECT_RECURRING_COLS
    ))
    .bind(&auth.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing_recs: HashMap<String, SyncRecurringTaskRow> = HashMap::new();
    for r in &existing_rec_rows {
        let (item, _) = recurring_from_row(r)?;
        existing_recs.insert(item.id.clone(), item);
    }
    inherit_absent_recurring(&mut payload.changes.recurring_tasks, &existing_recs);
    let mut seen_recs = HashSet::new();
    let mut recs_to_upsert = Vec::new();
    for incoming in &payload.changes.recurring_tasks {
        if incoming.id.trim().is_empty() || !seen_recs.insert(incoming.id.clone()) {
            continue;
        }
        match existing_recs.get(&incoming.id) {
            None => {
                seq += 1;
                recs_to_upsert.push((incoming, seq));
                summary.uploaded += 1;
            }
            Some(existing) => {
                if is_incoming_newer(existing.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    recs_to_upsert.push((incoming, seq));
                    summary.updated_on_server += 1;
                } else {
                    remote_changes.recurring_tasks.push(existing.clone());
                    if existing != incoming {
                        summary.server_wins += 1;
                    }
                }
            }
        }
    }
    upsert_recurring_batch(&mut tx, &auth.user_id, &recs_to_upsert).await?;
    for (id, row) in existing_recs {
        if !seen_recs.contains(&id) {
            remote_changes.recurring_tasks.push(row);
            summary.server_only += 1;
        }
    }

    // 3. reminder_records
    let existing_record_rows = sqlx::query(&format!(
        "SELECT {} FROM reminder_records WHERE user_id = ?",
        SELECT_RECORD_COLS
    ))
    .bind(&auth.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing_records: HashMap<String, SyncReminderRecordRow> = HashMap::new();
    for r in &existing_record_rows {
        let (item, _) = record_from_row(r)?;
        existing_records.insert(item.id.clone(), item);
    }
    let mut seen_records = HashSet::new();
    let mut records_to_upsert = Vec::new();
    for incoming in &payload.changes.reminder_records {
        if incoming.id.trim().is_empty() || !seen_records.insert(incoming.id.clone()) {
            continue;
        }
        match existing_records.get(&incoming.id) {
            None => {
                seq += 1;
                records_to_upsert.push((incoming, seq));
                summary.uploaded += 1;
            }
            Some(existing) => {
                if is_incoming_newer(existing.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    records_to_upsert.push((incoming, seq));
                    summary.updated_on_server += 1;
                } else {
                    remote_changes.reminder_records.push(existing.clone());
                    if existing != incoming {
                        summary.server_wins += 1;
                    }
                }
            }
        }
    }
    upsert_records_batch(&mut tx, &auth.user_id, &records_to_upsert).await?;
    for (id, row) in existing_records {
        if !seen_records.contains(&id) {
            remote_changes.reminder_records.push(row);
            summary.server_only += 1;
        }
    }

    // 4. time_sessions（v3.2.2）
    let existing_session_rows = sqlx::query(&format!(
        "SELECT {} FROM time_sessions WHERE user_id = ?",
        SELECT_SESSION_COLS
    ))
    .bind(&auth.user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing_sessions: HashMap<String, SyncTimeSessionRow> = HashMap::new();
    for r in &existing_session_rows {
        let (item, _) = session_from_row(r)?;
        existing_sessions.insert(item.id.clone(), item);
    }
    let mut seen_sessions = HashSet::new();
    let mut sessions_to_upsert = Vec::new();
    for incoming in &payload.changes.time_sessions {
        if incoming.id.trim().is_empty() || !seen_sessions.insert(incoming.id.clone()) {
            continue;
        }
        match existing_sessions.get(&incoming.id) {
            None => {
                seq += 1;
                sessions_to_upsert.push((incoming, seq));
                summary.uploaded += 1;
            }
            Some(existing) => {
                if is_incoming_newer(existing.compare_time(), incoming.compare_time()) {
                    seq += 1;
                    sessions_to_upsert.push((incoming, seq));
                    summary.updated_on_server += 1;
                } else {
                    remote_changes.time_sessions.push(existing.clone());
                    if existing != incoming {
                        summary.server_wins += 1;
                    }
                }
            }
        }
    }
    upsert_sessions_batch(&mut tx, &auth.user_id, &sessions_to_upsert).await?;
    for (id, row) in existing_sessions {
        if !seen_sessions.contains(&id) {
            remote_changes.time_sessions.push(row);
            summary.server_only += 1;
        }
    }

    if seq != initial_seq {
        sqlx::query("UPDATE users SET sync_seq = ? WHERE id = ?")
            .bind(seq)
            .bind(&auth.user_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    if seq != initial_seq {
        state.events.publish(
            &auth.user_id,
            SyncEventPayload {
                server_seq: seq,
                device_id: payload.device_id,
            },
        );
    }

    Ok(Json(SyncMergeResponse {
        server_seq: seq,
        summary,
        remote_changes,
    }))
}

/// SSE 长连接里复核登录会话是否仍然有效的间隔：账号被禁用、设备被下线或退出登录后断开推送。
const SSE_SESSION_RECHECK: Duration = Duration::from_secs(15);
/// 单条连接的待发送事件缓冲。
const SSE_BUFFER: usize = 64;

async fn session_is_active(pool: &sqlx::MySqlPool, session_id: &str) -> bool {
    let found = sqlx::query(
        "SELECT 1 FROM user_sessions s
         INNER JOIN users u ON u.id = s.user_id
         WHERE s.id = ? AND s.revoked_at IS NULL AND s.expires_at > ? AND u.status = 1",
    )
    .bind(session_id)
    .bind(Utc::now().naive_utc())
    .fetch_optional(pool)
    .await;
    // 数据库抖动时保留连接，下一轮再查。
    !matches!(found, Ok(None))
}

fn to_sse_event(event: ServerEvent) -> Event {
    match event {
        ServerEvent::Sync(payload) => Event::default()
            .event("sync")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Chat(payload) => Event::default()
            .event("chat")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Workbench(payload) => Event::default()
            .event("workbench")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Inventory(payload) => Event::default()
            .event("inventory")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Reading(payload) => Event::default()
            .event("reading")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Drive(payload) => Event::default()
            .event("drive")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
        ServerEvent::Family(payload) => Event::default()
            .event("family")
            .data(serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())),
    }
}

pub async fn events(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let current_seq: i64 = sqlx::query("SELECT sync_seq FROM users WHERE id = ?")
        .bind(&auth.user_id)
        .fetch_one(&state.pool)
        .await?
        .try_get("sync_seq")?;

    let mut subscription = state
        .events
        .subscribe(&auth.user_id, state.config.chat_enabled);
    let initial_payload = serde_json::to_string(&SyncEventPayload {
        server_seq: current_seq,
        device_id: String::new(),
    })
    .unwrap_or_else(|_| "{}".to_string());

    let initial = tokio_stream::once(Ok(Event::default()
        .event("connected")
        .data(initial_payload)));

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(SSE_BUFFER);
    let pool = state.pool.clone();
    let session_id = auth.session_id.clone();
    tokio::spawn(async move {
        let mut recheck = tokio::time::interval(SSE_SESSION_RECHECK);
        recheck.tick().await;
        loop {
            let event = tokio::select! {
                // 客户端断开：结束任务并释放订阅（在线状态随之更新）。
                _ = tx.closed() => break,
                _ = recheck.tick() => {
                    if session_is_active(&pool, &session_id).await {
                        continue;
                    }
                    break;
                }
                message = subscription.recv() => match message {
                    Ok(event) => to_sse_event(event),
                    // 消费端滞后丢消息时，发出 resync 事件触发客户端拉取最新增量。
                    Err(RecvError::Lagged(_)) => Event::default().event("resync").data("{}"),
                    Err(RecvError::Closed) => break,
                },
            };
            if tx.send(Ok(event)).await.is_err() {
                break;
            }
        }
    });

    Ok(Sse::new(initial.chain(ReceiverStream::new(rx))).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_upserts_overwrites_duplicate_id_in_place() {
        let first = "v1";
        let second = "v2";
        let other = "v3";
        let mut pending = PendingUpserts::default();
        pending.record("id-1", &first, 1);
        pending.record("id-2", &other, 2);
        pending.record("id-1", &second, 3);

        assert_eq!(pending.rows.len(), 2);
        assert_eq!(*pending.rows[0].0, "v2");
        assert_eq!(pending.rows[0].1, 3);
        assert_eq!(*pending.rows[1].0, "v3");
        assert_eq!(pending.rows[1].1, 2);
    }

    #[test]
    fn slice_sql_batches_splits_by_rows_and_bytes() {
        let items: Vec<usize> = vec![100, 100, 5_000, 100, 100, 100];
        let pairs: Vec<(&usize, i64)> = items
            .iter()
            .enumerate()
            .map(|(i, v)| (v, i as i64 + 1))
            .collect();

        let batches = slice_sql_batches(&pairs, 2, 1_000, |v| *v);
        assert_eq!(batches.len(), 4);
        assert_eq!(batches[0].len(), 2);
        assert_eq!(batches[1].len(), 1);
        assert_eq!(*batches[1][0].0, 5_000);
        assert_eq!(batches[2].len(), 2);
        assert_eq!(batches[3].len(), 1);
    }
}
