//! 循环提醒的读写。

use super::*;

impl DbManager {
    pub fn list_recurring_tasks(&self) -> Result<Vec<RecurringTask>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, description, type, status, created_at, completed_at,
                    interval_minutes, last_triggered, next_trigger, is_paused, start_time, end_time,
                    repeat_mode, schedule_time, schedule_weekday, schedule_day, cron_expression,
                    updated_at, deleted_at, schedule_weekdays, tags, ends_on, remaining_count,
                    temp_trigger, temp_replaces, repeat_options
             FROM recurring_tasks
             WHERE deleted_at IS NULL
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], recurring_from_row)?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn get_recurring_task(&self, task_id: &str) -> Result<Option<RecurringTask>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, description, type, status, created_at, completed_at,
                    interval_minutes, last_triggered, next_trigger, is_paused, start_time, end_time,
                    repeat_mode, schedule_time, schedule_weekday, schedule_day, cron_expression,
                    updated_at, deleted_at, schedule_weekdays, tags, ends_on, remaining_count,
                    temp_trigger, temp_replaces, repeat_options
             FROM recurring_tasks WHERE id = ?",
        )?;
        let task = stmt.query_row([task_id], recurring_from_row).optional()?;
        Ok(task)
    }

    pub fn create_recurring_task(&self, task: &RecurringTask) -> Result<RecurringTask, AppError> {
        let conn = self.get_conn()?;
        let id = Uuid::new_v4().to_string();
        let now = now_string();
        conn.execute(
            "INSERT INTO recurring_tasks (
                id, description, type, status, created_at, completed_at, interval_minutes,
                last_triggered, next_trigger, is_paused, start_time, end_time,
                repeat_mode, schedule_time, schedule_weekday, schedule_day, cron_expression,
                updated_at, deleted_at, schedule_weekdays, tags, ends_on, remaining_count,
                repeat_options
            )
             VALUES (?, ?, 'RECURRING', 'PENDING', ?, NULL, ?, NULL, ?, 0, ?, ?,
                     ?, ?, ?, ?, ?, ?, NULL, ?, ?, ?, ?, ?)",
            params![
                id,
                task.description.as_str(),
                now,
                task.interval_minutes,
                task.next_trigger.as_str(),
                task.start_time.as_deref(),
                task.end_time.as_deref(),
                task.repeat_mode.as_str(),
                task.schedule_time.as_deref(),
                task.schedule_weekday,
                task.schedule_day,
                task.cron_expression.as_deref(),
                now,
                task.schedule_weekdays,
                tags_to_db(&task.tags),
                task.ends_on.as_deref(),
                task.remaining_count,
                repeat_options_to_db(task.repeat_options.as_ref()),
            ],
        )?;
        self.mark_pending(&conn, "recurring_tasks", &id)?;
        Ok(RecurringTask {
            id,
            description: task.description.clone(),
            task_type: TaskType::Recurring,
            status: TaskStatus::Pending,
            created_at: now.clone(),
            completed_at: None,
            reminder_time: None,
            updated_at: Some(now),
            deleted_at: None,
            interval_minutes: task.interval_minutes,
            last_triggered: None,
            next_trigger: task.next_trigger.clone(),
            is_paused: false,
            start_time: task.start_time.clone(),
            end_time: task.end_time.clone(),
            repeat_mode: task.repeat_mode.clone(),
            schedule_time: task.schedule_time.clone(),
            schedule_weekday: task.schedule_weekday,
            schedule_weekdays: task.schedule_weekdays,
            schedule_day: task.schedule_day,
            cron_expression: task.cron_expression.clone(),
            tags: crate::models::normalize_tags(&task.tags),
            ends_on: task.ends_on.clone(),
            remaining_count: task.remaining_count,
            temp_trigger: None,
            temp_replaces: None,
            repeat_options: task.repeat_options.clone(),
        })
    }

    pub fn update_recurring_task(&self, task: &RecurringTask) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE recurring_tasks
             SET description = ?, interval_minutes = ?, start_time = ?, end_time = ?,
                 repeat_mode = ?, schedule_time = ?, schedule_weekday = ?, schedule_weekdays = ?,
                 schedule_day = ?, cron_expression = ?, tags = ?, ends_on = ?, remaining_count = ?,
                 is_paused = ?, next_trigger = ?, last_triggered = ?, repeat_options = ?, updated_at = ?
             WHERE id = ?",
            params![
                task.description.as_str(),
                task.interval_minutes,
                task.start_time.as_deref(),
                task.end_time.as_deref(),
                task.repeat_mode.as_str(),
                task.schedule_time.as_deref(),
                task.schedule_weekday,
                task.schedule_weekdays,
                task.schedule_day,
                task.cron_expression.as_deref(),
                tags_to_db(&task.tags),
                task.ends_on.as_deref(),
                task.remaining_count,
                if task.is_paused { 1 } else { 0 },
                task.next_trigger.as_str(),
                task.last_triggered.as_deref(),
                repeat_options_to_db(task.repeat_options.as_ref()),
                now,
                task.id.as_str()
            ],
        )?;
        self.mark_pending(&conn, "recurring_tasks", &task.id)?;
        Ok(())
    }

    /// 设置或清除临时提醒（`trigger` 为空即清除，同时清掉替代的那一次）。
    pub fn set_recurring_temp(
        &self,
        task_id: &str,
        trigger: Option<&str>,
        replaces: Option<&str>,
    ) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let replaces = trigger.and(replaces);
        conn.execute(
            "UPDATE recurring_tasks SET temp_trigger = ?, temp_replaces = ?, updated_at = ?
             WHERE id = ? AND deleted_at IS NULL",
            params![trigger, replaces, now, task_id],
        )?;
        self.mark_pending(&conn, "recurring_tasks", task_id)?;
        Ok(())
    }

    pub fn pause_recurring_task(&self, task_id: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE recurring_tasks SET is_paused = 1, updated_at = ? WHERE id = ?",
            params![now, task_id],
        )?;
        self.mark_pending(&conn, "recurring_tasks", task_id)?;
        Ok(())
    }

    pub fn delete_recurring_task(&self, task_id: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE recurring_tasks SET deleted_at = ?, updated_at = ? WHERE id = ?",
            params![now, now, task_id],
        )?;
        self.mark_pending(&conn, "recurring_tasks", task_id)?;
        Ok(())
    }

    pub fn list_deleted_recurring_tasks(
        &self,
        retention_days: i64,
    ) -> Result<Vec<RecurringTask>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, description, type, status, created_at, completed_at,
                    interval_minutes, last_triggered, next_trigger, is_paused, start_time, end_time,
                    repeat_mode, schedule_time, schedule_weekday, schedule_day, cron_expression,
                    updated_at, deleted_at, schedule_weekdays, tags, ends_on, remaining_count,
                    temp_trigger, temp_replaces, repeat_options
             FROM recurring_tasks
             WHERE deleted_at IS NOT NULL AND deleted_at >= ?
             ORDER BY deleted_at DESC",
        )?;
        let cutoff = tombstone_cutoff(retention_days);
        let rows = stmt.query_map([cutoff.as_str()], recurring_from_row)?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    /// 从回收站恢复循环提醒。调用方负责重新计算下次触发时间并写回。
    pub fn restore_recurring_task(&self, task_id: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE recurring_tasks SET deleted_at = NULL, updated_at = ? WHERE id = ? AND deleted_at IS NOT NULL",
            params![now, task_id],
        )?;
        self.mark_pending(&conn, "recurring_tasks", task_id)?;
        Ok(())
    }
}

pub(super) fn recurring_from_row(
    row: &rusqlite::Row<'_>,
) -> Result<RecurringTask, rusqlite::Error> {
    Ok(RecurringTask {
        id: row.get(0)?,
        description: row.get(1)?,
        task_type: TaskType::parse(&row.get::<_, Option<String>>(2)?.unwrap_or_default()),
        status: TaskStatus::parse(&row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        created_at: row.get(4)?,
        completed_at: row.get(5)?,
        reminder_time: None,
        interval_minutes: row.get(6)?,
        last_triggered: row.get(7)?,
        next_trigger: row.get(8)?,
        is_paused: row.get::<_, i64>(9)? == 1,
        start_time: row.get(10)?,
        end_time: row.get(11)?,
        // 空值按区间间隔（V1.4.1 迁移的默认值），不认识的模式原样保留。
        repeat_mode: row
            .get::<_, Option<String>>(12)?
            .as_deref()
            .map(RepeatMode::parse)
            .unwrap_or(RepeatMode::IntervalRange),
        schedule_time: row.get(13)?,
        schedule_weekday: row.get(14)?,
        schedule_weekdays: row.get(19)?,
        schedule_day: row.get(15)?,
        cron_expression: row.get(16)?,
        updated_at: row.get(17)?,
        deleted_at: row.get(18)?,
        tags: tags_from_db(row.get::<_, Option<String>>(20)?),
        ends_on: row.get(21)?,
        remaining_count: row.get(22)?,
        temp_trigger: row.get(23)?,
        temp_replaces: row.get(24)?,
        repeat_options: repeat_options_from_db(row.get(25)?),
    })
}

/// 附加参数（v3.2.0）写库：没有或为空对象时存 NULL。
pub(super) fn repeat_options_to_db(options: Option<&RepeatOptions>) -> Option<String> {
    options
        .filter(|options| !options.is_empty())
        .map(RepeatOptions::to_json)
}

/// 附加参数读库：不是 JSON 对象（损坏的数据）时按没有参数处理并记日志。
pub(super) fn repeat_options_from_db(value: Option<String>) -> Option<RepeatOptions> {
    let text = value?;
    let parsed = RepeatOptions::from_json(&text);
    if parsed.is_none() {
        eprintln!("[db] 忽略无法解析的循环提醒附加参数: {}", text);
    }
    parsed.filter(|options| !options.is_empty())
}
