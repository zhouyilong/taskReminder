//! 云端镜像库的同步状态（`cloud_sync_state`）、待推送队列（`pending_mutations`）、
//! 全量导出与远端增量 LWW 应用。

use super::*;
use task_reminder_core::lww::is_incoming_newer;
use task_reminder_core::presence::Presence;
use task_reminder_core::protocol::{
    SyncChangeSet, SyncRecurringTaskRow, SyncReminderRecordRow, SyncTaskRow, SyncTimeSessionRow,
};

#[derive(Clone, Debug, Default)]
pub struct CloudSyncStateRow {
    pub last_server_seq: i64,
    pub last_sync_time: Option<String>,
}

/// 远端变更按表细分的实际写入（新增或内容有变化的覆盖）行数。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppliedChanges {
    pub tasks: usize,
    pub recurring_tasks: usize,
    pub reminder_records: usize,
    pub time_sessions: usize,
}

impl AppliedChanges {
    pub fn total(&self) -> usize {
        self.tasks + self.recurring_tasks + self.reminder_records + self.time_sessions
    }

    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }

    pub fn merge(&mut self, other: AppliedChanges) {
        self.tasks += other.tasks;
        self.recurring_tasks += other.recurring_tasks;
        self.reminder_records += other.reminder_records;
        self.time_sessions += other.time_sessions;
    }
}

/// 浮点同步列的比较容差：SQLite 与 MySQL 往返后的尾差不算内容变化。
const FLOAT_TOLERANCE: f64 = 1e-6;

impl DbManager {
    pub fn get_cloud_sync_state(&self) -> Result<CloudSyncStateRow, AppError> {
        let conn = self.get_conn()?;
        let row = conn
            .query_row(
                "SELECT last_server_seq, last_sync_time
                 FROM cloud_sync_state WHERE id = 1",
                [],
                |row| {
                    Ok(CloudSyncStateRow {
                        last_server_seq: row.get::<_, Option<i64>>(0)?.unwrap_or(0),
                        last_sync_time: row.get(1)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_default())
    }

    pub fn set_last_server_seq(&self, seq: i64) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        conn.execute(
            "UPDATE cloud_sync_state SET last_server_seq = MAX(last_server_seq, ?), last_sync_time = ? WHERE id = 1",
            params![seq, now_string()],
        )?;
        Ok(())
    }

    pub fn set_cloud_sync_status(&self, status: &str, error: Option<&str>) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        conn.execute(
            "UPDATE cloud_sync_state SET last_sync_status = ?, last_sync_error = ?, last_sync_time = ? WHERE id = 1",
            params![status, error, now_string()],
        )?;
        Ok(())
    }

    pub fn set_clock_offset_ms(&self, offset_ms: i64) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        conn.execute(
            "UPDATE cloud_sync_state SET clock_offset_ms = ? WHERE id = 1",
            [offset_ms],
        )?;
        Ok(())
    }

    pub fn pending_mutation_count(&self) -> Result<usize, AppError> {
        if !self.is_cloud_active() {
            return Ok(0);
        }
        let conn = self.get_conn()?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM pending_mutations", [], |row| {
            row.get(0)
        })?;
        Ok(count.max(0) as usize)
    }

    pub fn list_pending_mutations(&self) -> Result<Vec<(String, String)>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn
            .prepare("SELECT table_name, row_id FROM pending_mutations ORDER BY updated_at ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    /// 把指定的行登记为待推送（不论当前活动库是否为云端库都写入队列，调用方保证是账号镜像库）。
    pub fn mark_pending_keys(&self, keys: &[(String, String)]) -> Result<(), AppError> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut conn = self.get_conn()?;
        let tx = conn.transaction()?;
        let now = now_string();
        for (table, id) in keys {
            tx.execute(
                "INSERT INTO pending_mutations (table_name, row_id, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(table_name, row_id) DO UPDATE SET updated_at = excluded.updated_at",
                params![table, id, now],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_pending_mutations(&self, keys: &[(String, String)]) -> Result<(), AppError> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut conn = self.get_conn()?;
        let tx = conn.transaction()?;
        for (table, id) in keys {
            tx.execute(
                "DELETE FROM pending_mutations WHERE table_name = ? AND row_id = ?",
                params![table, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// 按待推送键列表从当前活动库加载完整的同步行载荷。
    pub fn load_sync_rows_for_keys(
        &self,
        keys: &[(String, String)],
    ) -> Result<SyncChangeSet, AppError> {
        let conn = self.get_conn()?;
        let mut set = SyncChangeSet::default();
        for (table, id) in keys {
            match table.as_str() {
                "tasks" => {
                    if let Some(row) = load_sync_task_by_id(&conn, id)? {
                        set.tasks.push(row);
                    }
                }
                "recurring_tasks" => {
                    if let Some(row) = load_sync_recurring_by_id(&conn, id)? {
                        set.recurring_tasks.push(row);
                    }
                }
                "reminder_records" => {
                    if let Some(row) = load_sync_record_by_id(&conn, id)? {
                        set.reminder_records.push(row);
                    }
                }
                "time_sessions" => {
                    if let Some(row) = load_sync_session_by_id(&conn, id)? {
                        set.time_sessions.push(row);
                    }
                }
                _ => {}
            }
        }
        Ok(set)
    }

    /// 从指定 SQLite 文件导出全部 4 张业务表（含墓碑），用于模式切换全量合并。
    pub fn export_all_sync_rows_from(db_path: &Path) -> Result<SyncChangeSet, AppError> {
        let conn = Connection::open(db_path)?;
        let mut set = SyncChangeSet::default();

        {
            let mut stmt = conn.prepare(SELECT_SYNC_TASK_SQL)?;
            let rows = stmt.query_map([], sync_task_from_row)?;
            for row in rows {
                set.tasks.push(row?);
            }
        }
        {
            let mut stmt = conn.prepare(SELECT_SYNC_RECURRING_SQL)?;
            let rows = stmt.query_map([], sync_recurring_from_row)?;
            for row in rows {
                set.recurring_tasks.push(row?);
            }
        }
        {
            let mut stmt = conn.prepare(SELECT_SYNC_RECORD_SQL)?;
            let rows = stmt.query_map([], sync_record_from_row)?;
            for row in rows {
                set.reminder_records.push(row?);
            }
        }
        if crate::sync_schema::has_table(&conn, "time_sessions")? {
            let mut stmt = conn.prepare(SELECT_SYNC_SESSION_SQL)?;
            let rows = stmt.query_map([], sync_session_from_row)?;
            for row in rows {
                set.time_sessions.push(row?);
            }
        }
        Ok(set)
    }

    /// 统计指定 SQLite 文件中未删除的业务数据条数（用于模式切换确认弹窗）。
    pub fn count_business_data_in(db_path: &Path) -> Result<BusinessDataCounts, AppError> {
        let conn = Connection::open(db_path)?;
        let active_tasks: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE deleted_at IS NULL AND status != 'COMPLETED'",
            [],
            |r| r.get(0),
        )?;
        let completed_tasks: i64 = conn.query_row(
            "SELECT COUNT(*) FROM tasks WHERE deleted_at IS NULL AND status = 'COMPLETED'",
            [],
            |r| r.get(0),
        )?;
        let recurring_tasks: i64 = conn.query_row(
            "SELECT COUNT(*) FROM recurring_tasks WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        let reminder_records: i64 = conn.query_row(
            "SELECT COUNT(*) FROM reminder_records WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(BusinessDataCounts {
            active_tasks: active_tasks.max(0) as usize,
            completed_tasks: completed_tasks.max(0) as usize,
            recurring_tasks: recurring_tasks.max(0) as usize,
            reminder_records: reminder_records.max(0) as usize,
        })
    }

    /// 将服务端拉取/合并返回的远端行按 LWW 写入当前活动库（不写 `pending_mutations`，避免回声循环）。
    /// 返回按表细分的实际写入行数；与本地内容完全一致的回声行（本机刚推送又被拉回）不写入、不计数。
    pub fn apply_remote_changes(
        &self,
        changes: &SyncChangeSet,
    ) -> Result<AppliedChanges, AppError> {
        let mut applied = AppliedChanges::default();
        if changes.is_empty() {
            return Ok(applied);
        }
        let mut conn = self.get_conn()?;
        let tx = conn.transaction()?;

        // 旧版本服务端不认识 v3.2.0 新增的列，返回的行里缺省：继承本地现值，不当作清空。
        for incoming in &changes.tasks {
            let existing = load_sync_task_by_id(&tx, &incoming.id)?;
            let mut row = incoming.clone();
            if let Some(existing) = &existing {
                row.inherit_absent_from(existing);
            }
            let should = should_apply_remote(
                existing.as_ref(),
                &row,
                SyncTaskRow::compare_time,
                same_task_row,
            );
            if should {
                upsert_sync_task(&tx, &row)?;
                applied.tasks += 1;
            }
        }
        for incoming in &changes.recurring_tasks {
            let existing = load_sync_recurring_by_id(&tx, &incoming.id)?;
            let mut row = incoming.clone();
            if let Some(existing) = &existing {
                row.inherit_absent_from(existing);
            }
            let should = should_apply_remote(
                existing.as_ref(),
                &row,
                SyncRecurringTaskRow::compare_time,
                |a, b| a == b,
            );
            if should {
                upsert_sync_recurring(&tx, &row)?;
                applied.recurring_tasks += 1;
            }
        }
        for row in &changes.reminder_records {
            let existing = load_sync_record_by_id(&tx, &row.id)?;
            let should = should_apply_remote(
                existing.as_ref(),
                row,
                SyncReminderRecordRow::compare_time,
                |a, b| a == b,
            );
            if should {
                upsert_sync_record(&tx, row)?;
                applied.reminder_records += 1;
            }
        }
        for row in &changes.time_sessions {
            let existing = load_sync_session_by_id(&tx, &row.id)?;
            let should = should_apply_remote(
                existing.as_ref(),
                row,
                SyncTimeSessionRow::compare_time,
                |a, b| a == b,
            );
            if should {
                upsert_sync_session(&tx, row)?;
                applied.time_sessions += 1;
            }
        }

        tx.commit()?;
        Ok(applied)
    }
}

/// 远端行是否需要写入：本地没有、远端较新，或时间戳相同但内容不同（以远端权威版本为准）。
fn should_apply_remote<T>(
    existing: Option<&T>,
    incoming: &T,
    compare_time: impl Fn(&T) -> Option<NaiveDateTime>,
    same_content: impl Fn(&T, &T) -> bool,
) -> bool {
    let Some(existing) = existing else {
        return true;
    };
    let existing_time = compare_time(existing);
    let incoming_time = compare_time(incoming);
    if is_incoming_newer(existing_time, incoming_time) {
        return true;
    }
    existing_time == incoming_time && !same_content(existing, incoming)
}

fn close_enough(a: f64, b: f64) -> bool {
    (a - b).abs() <= FLOAT_TOLERANCE
}

/// 待办同步行的内容等价比较：浮点列按容差比较，其余列要求完全一致。
fn same_task_row(existing: &SyncTaskRow, incoming: &SyncTaskRow) -> bool {
    let sort_order_same = match (existing.sort_order, incoming.sort_order) {
        (Some(a), Some(b)) => close_enough(a, b),
        (None, None) => true,
        _ => false,
    };
    if !(sort_order_same
        && close_enough(existing.sticky_pos_x, incoming.sticky_pos_x)
        && close_enough(existing.sticky_pos_y, incoming.sticky_pos_y)
        && close_enough(existing.sticky_width, incoming.sticky_width)
        && close_enough(existing.sticky_height, incoming.sticky_height))
    {
        return false;
    }
    let mut normalized = incoming.clone();
    normalized.sort_order = existing.sort_order;
    normalized.sticky_pos_x = existing.sticky_pos_x;
    normalized.sticky_pos_y = existing.sticky_pos_y;
    normalized.sticky_width = existing.sticky_width;
    normalized.sticky_height = existing.sticky_height;
    *existing == normalized
}

const SELECT_SYNC_TASK_SQL: &str =
    "SELECT id, description, type, status, created_at, completed_at, reminder_time,
            updated_at, deleted_at, sticky_content, sticky_pos_x, sticky_pos_y, sticky_is_open,
            sticky_width, sticky_height, tags, priority, due_at, sticky_color, sort_order,
            project, urgent, reminder_offsets, is_note
     FROM tasks";

const SELECT_SYNC_RECURRING_SQL: &str =
    "SELECT id, description, type, status, created_at, completed_at, interval_minutes,
            last_triggered, next_trigger, is_paused, start_time, end_time,
            updated_at, deleted_at, repeat_mode, schedule_time, schedule_weekday, schedule_day,
            cron_expression, schedule_weekdays, tags, ends_on, remaining_count,
            temp_trigger, temp_replaces, repeat_options
     FROM recurring_tasks";

const SELECT_SYNC_RECORD_SQL: &str =
    "SELECT id, reminder_id, description, type, trigger_time, close_time, action,
            updated_at, deleted_at
     FROM reminder_records";

const SELECT_SYNC_SESSION_SQL: &str =
    "SELECT id, task_id, description, kind, started_at, ended_at, duration_seconds,
            planned_seconds, completed, updated_at, deleted_at
     FROM time_sessions";

fn sync_session_from_row(row: &rusqlite::Row<'_>) -> Result<SyncTimeSessionRow, rusqlite::Error> {
    super::time_sessions::session_from_row(row)
}

fn load_sync_session_by_id(
    conn: &Connection,
    id: &str,
) -> Result<Option<SyncTimeSessionRow>, AppError> {
    let sql = format!("{} WHERE id = ?", SELECT_SYNC_SESSION_SQL);
    Ok(conn
        .query_row(&sql, [id], sync_session_from_row)
        .optional()?)
}

fn upsert_sync_session(conn: &Connection, row: &SyncTimeSessionRow) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO time_sessions (
            id, task_id, description, kind, started_at, ended_at, duration_seconds,
            planned_seconds, completed, updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(id) DO UPDATE SET
            task_id = excluded.task_id,
            description = excluded.description,
            kind = excluded.kind,
            started_at = excluded.started_at,
            ended_at = excluded.ended_at,
            duration_seconds = excluded.duration_seconds,
            planned_seconds = excluded.planned_seconds,
            completed = excluded.completed,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.task_id,
            row.description,
            row.kind.as_str(),
            row.started_at,
            row.ended_at,
            row.duration_seconds,
            row.planned_seconds,
            i64::from(row.completed),
            row.updated_at,
            row.deleted_at,
        ],
    )?;
    Ok(())
}

fn sync_task_from_row(row: &rusqlite::Row<'_>) -> Result<SyncTaskRow, rusqlite::Error> {
    Ok(SyncTaskRow {
        id: row.get(0)?,
        description: row.get(1)?,
        task_type: TaskType::parse(&row.get::<_, Option<String>>(2)?.unwrap_or_default()),
        status: TaskStatus::parse(&row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        created_at: row.get(4)?,
        completed_at: row.get(5)?,
        reminder_time: row.get(6)?,
        updated_at: row.get(7)?,
        deleted_at: row.get(8)?,
        sticky_content: row.get::<_, Option<String>>(9)?.unwrap_or_default(),
        sticky_pos_x: row.get::<_, Option<f64>>(10)?.unwrap_or(48.0),
        sticky_pos_y: row.get::<_, Option<f64>>(11)?.unwrap_or(76.0),
        sticky_is_open: row.get::<_, Option<i64>>(12)?.unwrap_or(0) != 0,
        sticky_width: row.get::<_, Option<f64>>(13)?.unwrap_or(420.0),
        sticky_height: row.get::<_, Option<f64>>(14)?.unwrap_or(300.0),
        tags: row.get::<_, Option<String>>(15)?.unwrap_or_default(),
        priority: row.get::<_, Option<i64>>(16)?.unwrap_or(0),
        due_at: row.get(17)?,
        sticky_color: row.get::<_, Option<String>>(18)?.unwrap_or_default(),
        sort_order: row.get(19)?,
        project: row.get::<_, Option<String>>(20)?.unwrap_or_default(),
        urgent: row.get::<_, Option<i64>>(21)?.unwrap_or(0) != 0,
        reminder_offsets: Presence::from_option(row.get(22)?),
        // 记事只有“是”与 NULL 两种规范形式（与服务端一致），比较回声时 0 与 NULL 不算变化。
        is_note: if row.get::<_, Option<i64>>(23)?.unwrap_or(0) != 0 {
            Presence::Value(true)
        } else {
            Presence::Null
        },
    })
}

fn sync_recurring_from_row(
    row: &rusqlite::Row<'_>,
) -> Result<SyncRecurringTaskRow, rusqlite::Error> {
    Ok(SyncRecurringTaskRow {
        id: row.get(0)?,
        description: row.get(1)?,
        task_type: TaskType::parse(&row.get::<_, Option<String>>(2)?.unwrap_or_default()),
        status: TaskStatus::parse(&row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        created_at: row.get(4)?,
        completed_at: row.get(5)?,
        interval_minutes: row.get(6)?,
        last_triggered: row.get(7)?,
        next_trigger: row.get(8)?,
        is_paused: row.get::<_, Option<i64>>(9)?.unwrap_or(0) != 0,
        start_time: row.get(10)?,
        end_time: row.get(11)?,
        updated_at: row.get(12)?,
        deleted_at: row.get(13)?,
        repeat_mode: RepeatMode::parse(&row.get::<_, Option<String>>(14)?.unwrap_or_default()),
        schedule_time: row.get(15)?,
        schedule_weekday: row.get(16)?,
        schedule_day: row.get(17)?,
        cron_expression: row.get(18)?,
        schedule_weekdays: row.get(19)?,
        tags: row.get::<_, Option<String>>(20)?.unwrap_or_default(),
        ends_on: row.get(21)?,
        remaining_count: row.get(22)?,
        temp_trigger: row.get(23)?,
        temp_replaces: row.get(24)?,
        repeat_options: Presence::from_option(row.get(25)?),
    })
}

fn sync_record_from_row(row: &rusqlite::Row<'_>) -> Result<SyncReminderRecordRow, rusqlite::Error> {
    Ok(SyncReminderRecordRow {
        id: row.get(0)?,
        reminder_id: row.get(1)?,
        description: row.get(2)?,
        reminder_type: ReminderKind::parse(&row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        trigger_time: row.get(4)?,
        close_time: row.get(5)?,
        action: ReminderAction::parse(&row.get::<_, Option<String>>(6)?.unwrap_or_default()),
        updated_at: row.get(7)?,
        deleted_at: row.get(8)?,
    })
}

fn load_sync_task_by_id(conn: &Connection, id: &str) -> Result<Option<SyncTaskRow>, AppError> {
    let sql = format!("{} WHERE id = ?", SELECT_SYNC_TASK_SQL);
    Ok(conn.query_row(&sql, [id], sync_task_from_row).optional()?)
}

fn load_sync_recurring_by_id(
    conn: &Connection,
    id: &str,
) -> Result<Option<SyncRecurringTaskRow>, AppError> {
    let sql = format!("{} WHERE id = ?", SELECT_SYNC_RECURRING_SQL);
    Ok(conn
        .query_row(&sql, [id], sync_recurring_from_row)
        .optional()?)
}

fn load_sync_record_by_id(
    conn: &Connection,
    id: &str,
) -> Result<Option<SyncReminderRecordRow>, AppError> {
    let sql = format!("{} WHERE id = ?", SELECT_SYNC_RECORD_SQL);
    Ok(conn
        .query_row(&sql, [id], sync_record_from_row)
        .optional()?)
}

fn upsert_sync_task(conn: &Connection, row: &SyncTaskRow) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO tasks (
            id, description, type, status, created_at, completed_at, reminder_time,
            updated_at, deleted_at, sticky_content, sticky_pos_x, sticky_pos_y, sticky_is_open,
            sticky_width, sticky_height, tags, priority, due_at, sticky_color, sort_order,
            project, urgent, reminder_offsets, is_note
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24)
        ON CONFLICT(id) DO UPDATE SET
            description = excluded.description,
            type = excluded.type,
            status = excluded.status,
            created_at = excluded.created_at,
            completed_at = excluded.completed_at,
            reminder_time = excluded.reminder_time,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at,
            sticky_content = excluded.sticky_content,
            sticky_pos_x = excluded.sticky_pos_x,
            sticky_pos_y = excluded.sticky_pos_y,
            sticky_is_open = excluded.sticky_is_open,
            sticky_width = excluded.sticky_width,
            sticky_height = excluded.sticky_height,
            tags = excluded.tags,
            priority = excluded.priority,
            due_at = excluded.due_at,
            sticky_color = excluded.sticky_color,
            sort_order = excluded.sort_order,
            project = excluded.project,
            urgent = excluded.urgent,
            reminder_offsets = excluded.reminder_offsets,
            is_note = excluded.is_note",
        params![
            row.id,
            row.description,
            row.task_type.as_str(),
            row.status.as_str(),
            row.created_at,
            row.completed_at,
            row.reminder_time,
            row.updated_at,
            row.deleted_at,
            row.sticky_content,
            row.sticky_pos_x,
            row.sticky_pos_y,
            i64::from(row.sticky_is_open),
            row.sticky_width,
            row.sticky_height,
            row.tags,
            row.priority,
            row.due_at,
            row.sticky_color,
            row.sort_order,
            row.project,
            i64::from(row.urgent),
            row.reminder_offsets.as_option(),
            row.note_flag().then_some(1i64),
        ],
    )?;
    Ok(())
}

fn upsert_sync_recurring(conn: &Connection, row: &SyncRecurringTaskRow) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO recurring_tasks (
            id, description, type, status, created_at, completed_at, interval_minutes,
            last_triggered, next_trigger, is_paused, start_time, end_time,
            updated_at, deleted_at, repeat_mode, schedule_time, schedule_weekday, schedule_day,
            cron_expression, schedule_weekdays, tags, ends_on, remaining_count,
            temp_trigger, temp_replaces, repeat_options
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)
        ON CONFLICT(id) DO UPDATE SET
            description = excluded.description,
            type = excluded.type,
            status = excluded.status,
            created_at = excluded.created_at,
            completed_at = excluded.completed_at,
            interval_minutes = excluded.interval_minutes,
            last_triggered = excluded.last_triggered,
            next_trigger = excluded.next_trigger,
            is_paused = excluded.is_paused,
            start_time = excluded.start_time,
            end_time = excluded.end_time,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at,
            repeat_mode = excluded.repeat_mode,
            schedule_time = excluded.schedule_time,
            schedule_weekday = excluded.schedule_weekday,
            schedule_day = excluded.schedule_day,
            cron_expression = excluded.cron_expression,
            schedule_weekdays = excluded.schedule_weekdays,
            tags = excluded.tags,
            ends_on = excluded.ends_on,
            remaining_count = excluded.remaining_count,
            temp_trigger = excluded.temp_trigger,
            temp_replaces = excluded.temp_replaces,
            repeat_options = excluded.repeat_options",
        params![
            row.id,
            row.description,
            row.task_type.as_str(),
            row.status.as_str(),
            row.created_at,
            row.completed_at,
            row.interval_minutes,
            row.last_triggered,
            row.next_trigger,
            i64::from(row.is_paused),
            row.start_time,
            row.end_time,
            row.updated_at,
            row.deleted_at,
            row.repeat_mode.as_str(),
            row.schedule_time,
            row.schedule_weekday,
            row.schedule_day,
            row.cron_expression,
            row.schedule_weekdays,
            row.tags,
            row.ends_on,
            row.remaining_count,
            row.temp_trigger,
            row.temp_replaces,
            row.repeat_options.as_option(),
        ],
    )?;
    Ok(())
}

fn upsert_sync_record(conn: &Connection, row: &SyncReminderRecordRow) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO reminder_records (
            id, reminder_id, description, type, trigger_time, close_time, action,
            updated_at, deleted_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
        ON CONFLICT(id) DO UPDATE SET
            reminder_id = excluded.reminder_id,
            description = excluded.description,
            type = excluded.type,
            trigger_time = excluded.trigger_time,
            close_time = excluded.close_time,
            action = excluded.action,
            updated_at = excluded.updated_at,
            deleted_at = excluded.deleted_at",
        params![
            row.id,
            row.reminder_id,
            row.description,
            row.reminder_type.as_str(),
            row.trigger_time,
            row.close_time,
            row.action.as_str(),
            row.updated_at,
            row.deleted_at,
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (DbManager, PathBuf) {
        let dir = std::env::temp_dir().join(format!("taskreminder-echo-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DbManager::new(dir.join("taskreminder.db")).unwrap();
        db.switch_to_account("user-1").unwrap();
        (db, dir)
    }

    fn pending_rows(db: &DbManager) -> SyncChangeSet {
        db.load_sync_rows_for_keys(&db.list_pending_mutations().unwrap())
            .unwrap()
    }

    #[test]
    fn identical_echo_rows_are_not_counted_as_changes() {
        let (db, dir) = temp_db();
        let task = db.create_task("echo", None).unwrap();
        db.create_reminder_record(&task.id, "echo", ReminderKind::Task)
            .unwrap();
        db.create_task("another", None).unwrap();
        let echo = pending_rows(&db);
        assert!(echo.total_rows() >= 3);

        assert_eq!(db.apply_remote_changes(&echo).unwrap().total(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn float_round_trip_noise_is_still_an_echo() {
        let (db, dir) = temp_db();
        db.create_task("float", None).unwrap();
        let mut echo = pending_rows(&db);
        echo.tasks[0].sticky_pos_x += 1e-9;
        assert!(db.apply_remote_changes(&echo).unwrap().is_empty());

        echo.tasks[0].sticky_pos_x += 1.0;
        assert_eq!(db.apply_remote_changes(&echo).unwrap().tasks, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_timestamp_with_different_content_takes_the_remote_row() {
        let (db, dir) = temp_db();
        let record = db
            .create_reminder_record("task-1", "desc", ReminderKind::Task)
            .unwrap();
        let mut remote = pending_rows(&db);
        remote.reminder_records[0].action = ReminderAction::Dismissed;

        let applied = db.apply_remote_changes(&remote).unwrap();
        assert_eq!(
            applied,
            AppliedChanges {
                reminder_records: 1,
                ..AppliedChanges::default()
            }
        );
        let stored = db.get_reminder_record(&record.id).unwrap().unwrap();
        assert_eq!(stored.action, ReminderAction::Dismissed);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const OFFSETS: &str = "[1440,60]";
    const OPTIONS: &str = r#"{"month":3}"#;

    /// 本地已有带 v3.2.0 新列的待办与循环提醒，返回两行的同步载荷。
    fn rows_with_new_columns(db: &DbManager) -> SyncChangeSet {
        let task = db.create_task("开会", None).unwrap();
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE tasks SET reminder_offsets = ?1 WHERE id = ?2",
            params![OFFSETS, task.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO recurring_tasks (id, description, type, status, created_at,
                interval_minutes, next_trigger, updated_at, repeat_mode, schedule_time,
                schedule_day, repeat_options)
             VALUES ('r-1', '生日', 'RECURRING', 'PENDING', '2026-12-01T08:00:00', 1,
                '2027-03-15T09:00:00', '2026-12-01T08:00:00', 'YEARLY', '09:00', 15, ?1)",
            [OPTIONS],
        )
        .unwrap();
        db.load_sync_rows_for_keys(&[
            ("tasks".to_string(), task.id),
            ("recurring_tasks".to_string(), "r-1".to_string()),
        ])
        .unwrap()
    }

    #[test]
    fn local_rows_carry_new_columns_for_push() {
        let (db, dir) = temp_db();
        let rows = rows_with_new_columns(&db);
        assert_eq!(
            rows.tasks[0].reminder_offsets,
            Presence::Value(OFFSETS.to_string())
        );
        assert_eq!(
            rows.recurring_tasks[0].repeat_options,
            Presence::Value(OPTIONS.to_string())
        );
        let other = db.create_task("没有提醒点", None).unwrap();
        let plain = db
            .load_sync_rows_for_keys(&[("tasks".to_string(), other.id)])
            .unwrap();
        // 显式为空也要发出去，服务端才能区分“清空”与“旧客户端不认识”。
        assert_eq!(plain.tasks[0].reminder_offsets, Presence::Null);
        let json = serde_json::to_value(&plain).unwrap();
        assert!(json["tasks"][0]["reminderOffsets"].is_null());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rows_from_an_older_server_keep_local_new_columns() {
        let (db, dir) = temp_db();
        let mut remote = rows_with_new_columns(&db);
        remote.tasks[0].description = "开会（远端修改）".to_string();
        remote.tasks[0].updated_at = Some("2099-01-01T00:00:00".to_string());
        remote.tasks[0].reminder_offsets = Presence::Absent;
        remote.recurring_tasks[0].description = "生日（远端修改）".to_string();
        remote.recurring_tasks[0].updated_at = Some("2099-01-01T00:00:00".to_string());
        remote.recurring_tasks[0].repeat_options = Presence::Absent;

        let applied = db.apply_remote_changes(&remote).unwrap();
        assert_eq!((applied.tasks, applied.recurring_tasks), (1, 1));
        let keys = [
            ("tasks".to_string(), remote.tasks[0].id.clone()),
            ("recurring_tasks".to_string(), "r-1".to_string()),
        ];
        let stored = db.load_sync_rows_for_keys(&keys).unwrap();
        assert_eq!(stored.tasks[0].description, "开会（远端修改）");
        assert_eq!(
            stored.tasks[0].reminder_offsets,
            Presence::Value(OFFSETS.to_string())
        );
        assert_eq!(stored.recurring_tasks[0].description, "生日（远端修改）");
        assert_eq!(
            stored.recurring_tasks[0].repeat_options,
            Presence::Value(OPTIONS.to_string())
        );

        // 只缺新列、其余与本地一致的行是回声，不计为变化。
        let mut echo = stored.clone();
        echo.tasks[0].reminder_offsets = Presence::Absent;
        echo.recurring_tasks[0].repeat_options = Presence::Absent;
        assert!(db.apply_remote_changes(&echo).unwrap().is_empty());

        // 显式 null 才清空。
        let mut cleared = stored;
        cleared.tasks[0].reminder_offsets = Presence::Null;
        cleared.tasks[0].updated_at = Some("2099-01-02T00:00:00".to_string());
        assert_eq!(db.apply_remote_changes(&cleared).unwrap().tasks, 1);
        let stored = db.load_sync_rows_for_keys(&keys[..1]).unwrap();
        assert_eq!(stored.tasks[0].reminder_offsets, Presence::Null);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_rows_are_ignored_and_new_rows_are_inserted() {
        let (db, dir) = temp_db();
        db.create_task("current", None).unwrap();
        let mut remote = pending_rows(&db);
        remote.tasks[0].description = "stale".to_string();
        remote.tasks[0].updated_at = Some("2000-01-01T00:00:00".to_string());
        assert!(db.apply_remote_changes(&remote).unwrap().is_empty());

        remote.tasks[0].id = "brand-new".to_string();
        assert_eq!(db.apply_remote_changes(&remote).unwrap().tasks, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
