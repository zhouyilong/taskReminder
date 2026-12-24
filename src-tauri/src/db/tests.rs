use super::*;
use crate::kinds::RepeatMode;

fn temp_db() -> (DbManager, PathBuf) {
    let dir = std::env::temp_dir().join(format!("taskreminder-test-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = DbManager::new(dir.join("test.db")).unwrap();
    (db, dir)
}

fn days_ago(days: i64) -> String {
    format_datetime(&(time::now() - chrono::Duration::days(days)))
}

fn task_row(db: &DbManager, id: &str) -> Option<(String, Option<String>)> {
    let conn = db.get_conn().unwrap();
    conn.query_row(
        "SELECT status, deleted_at FROM tasks WHERE id = ?",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .unwrap()
}

fn sample_recurring() -> RecurringTask {
    RecurringTask {
        id: String::new(),
        description: "weekly".to_string(),
        task_type: TaskType::Recurring,
        status: TaskStatus::Pending,
        created_at: String::new(),
        completed_at: None,
        reminder_time: None,
        updated_at: None,
        deleted_at: None,
        interval_minutes: 60,
        last_triggered: None,
        next_trigger: String::new(),
        is_paused: false,
        start_time: None,
        end_time: None,
        repeat_mode: RepeatMode::Daily,
        schedule_time: Some("09:00".to_string()),
        schedule_weekday: None,
        schedule_weekdays: None,
        schedule_day: None,
        cron_expression: None,
        tags: Vec::new(),
        ends_on: None,
        remaining_count: None,
        temp_trigger: None,
        temp_replaces: None,
        repeat_options: None,
    }
}

#[test]
fn cleanup_tombstones_old_completed_tasks_instead_of_deleting() {
    let (db, dir) = temp_db();
    let old = db.create_task("old", None).unwrap();
    let recent = db.create_task("recent", None).unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'COMPLETED', completed_at = ? WHERE id = ?",
            params![days_ago(40), old.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE tasks SET status = 'COMPLETED', completed_at = ? WHERE id = ?",
            params![days_ago(1), recent.id],
        )
        .unwrap();
    }

    db.cleanup_data(
        TOMBSTONE_RETENTION_DAYS_LOCAL,
        DEFAULT_COMPLETED_RETENTION_DAYS,
    )
    .unwrap();

    // 过期的已完成任务仍保留一行墓碑，云同步才能把删除传播到其他设备。
    let (_, deleted_at) = task_row(&db, &old.id).expect("old task row kept as tombstone");
    assert!(deleted_at.is_some());
    let (_, deleted_at) = task_row(&db, &recent.id).unwrap();
    assert!(deleted_at.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn purge_removes_only_expired_tombstones() {
    let (db, dir) = temp_db();
    let expired = db.create_task("expired", None).unwrap();
    let fresh = db.create_task("fresh", None).unwrap();
    let alive = db.create_task("alive", None).unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE tasks SET deleted_at = ? WHERE id = ?",
            params![days_ago(10), expired.id],
        )
        .unwrap();
        conn.execute(
            "UPDATE tasks SET deleted_at = ? WHERE id = ?",
            params![days_ago(2), fresh.id],
        )
        .unwrap();
    }

    db.purge_expired_tombstones(7).unwrap();
    assert!(task_row(&db, &expired.id).is_none());
    assert!(task_row(&db, &fresh.id).is_some());
    assert!(task_row(&db, &alive.id).is_some());

    // 开启同步时保留期更长，10 天前的墓碑不应被删除。
    let kept = db.create_task("kept", None).unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE tasks SET deleted_at = ? WHERE id = ?",
            params![days_ago(10), kept.id],
        )
        .unwrap();
    }
    db.purge_expired_tombstones(tombstone_retention_days(true))
        .unwrap();
    assert!(task_row(&db, &kept.id).is_some());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn trash_lists_restores_and_expires_tombstones() {
    let (db, dir) = temp_db();
    let task = db.create_task("trash me", None).unwrap();
    let too_old = db.create_task("too old", None).unwrap();
    let alive = db.create_task("alive", None).unwrap();
    db.delete_task(&task.id).unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE tasks SET deleted_at = ? WHERE id = ?",
            params![days_ago(10), too_old.id],
        )
        .unwrap();
    }

    // 只列出保留期内的墓碑，不含正常行。
    let ids: Vec<String> = db
        .list_deleted_tasks(7)
        .unwrap()
        .into_iter()
        .map(|t| t.id)
        .collect();
    assert_eq!(ids, vec![task.id.clone()]);
    assert!(!ids.contains(&alive.id));

    db.restore_task(&task.id).unwrap();
    let (_, deleted_at) = task_row(&db, &task.id).unwrap();
    assert!(deleted_at.is_none());
    assert!(db.list_deleted_tasks(7).unwrap().is_empty());

    // 永久删除：从回收站消失，行仍在（等待同步传播），清理后物理删除。
    db.delete_task(&task.id).unwrap();
    let before = db.get_task(&task.id).unwrap().unwrap().updated_at;
    db.expire_tombstones(TrashTable::Tasks, std::slice::from_ref(&task.id))
        .unwrap();
    assert!(db.list_deleted_tasks(7).unwrap().is_empty());
    let expired = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!(expired.deleted_at.as_deref(), Some(EXPIRED_TOMBSTONE_TIME));
    assert!(expired.updated_at >= before);
    db.purge_expired_tombstones(60).unwrap();
    assert!(db.get_task(&task.id).unwrap().is_none());

    // 不能用“永久删除”删掉正常行。
    db.expire_tombstones(TrashTable::Tasks, std::slice::from_ref(&alive.id))
        .unwrap();
    assert!(db
        .get_task(&alive.id)
        .unwrap()
        .unwrap()
        .deleted_at
        .is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn trash_handles_recurring_tasks() {
    let (db, dir) = temp_db();
    let mut draft = sample_recurring();
    draft.next_trigger = "2026-01-01T09:00:00".to_string();
    let task = db.create_recurring_task(&draft).unwrap();
    db.delete_recurring_task(&task.id).unwrap();
    assert!(db.list_recurring_tasks().unwrap().is_empty());
    assert_eq!(db.list_deleted_recurring_tasks(7).unwrap().len(), 1);

    db.restore_recurring_task(&task.id).unwrap();
    assert_eq!(db.list_recurring_tasks().unwrap().len(), 1);
    assert!(db.list_deleted_recurring_tasks(7).unwrap().is_empty());

    db.delete_recurring_task(&task.id).unwrap();
    db.expire_tombstones(TrashTable::RecurringTasks, std::slice::from_ref(&task.id))
        .unwrap();
    assert!(db.list_deleted_recurring_tasks(60).unwrap().is_empty());
    db.purge_expired_tombstones(60).unwrap();
    assert!(db.get_recurring_task(&task.id).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn purge_also_clears_deleted_reminder_records() {
    let (db, dir) = temp_db();
    let record = db
        .create_reminder_record("task-1", "desc", ReminderKind::Task)
        .unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE reminder_records SET deleted_at = ? WHERE id = ?",
            params![days_ago(30), record.id],
        )
        .unwrap();
    }
    db.purge_expired_tombstones(7).unwrap();
    assert!(db.get_reminder_record(&record.id).unwrap().is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recurring_weekday_mask_roundtrip_and_quick_add_defaults() {
    let (db, dir) = temp_db();
    let mut draft = sample_recurring();
    draft.next_trigger = "2026-09-28T09:00:00".to_string();
    draft.repeat_mode = RepeatMode::Weekly;
    draft.schedule_weekday = Some(1);
    draft.schedule_weekdays = Some(0b10101);
    let created = db.create_recurring_task(&draft).unwrap();
    let loaded = db.get_recurring_task(&created.id).unwrap().unwrap();
    assert_eq!(loaded.schedule_weekdays, Some(0b10101));

    let mut updated = loaded.clone();
    updated.schedule_weekdays = Some(0b1100000);
    db.update_recurring_task(&updated).unwrap();
    let loaded = db.get_recurring_task(&created.id).unwrap().unwrap();
    assert_eq!(loaded.schedule_weekdays, Some(0b1100000));

    let mut settings = db.load_settings().unwrap();
    assert!(settings.quick_add_enabled);
    assert_eq!(settings.quick_add_shortcut, "CommandOrControl+Alt+N");
    settings.quick_add_enabled = false;
    settings.quick_add_shortcut = "Alt+Space".to_string();
    db.save_settings(&settings).unwrap();
    let settings = db.load_settings().unwrap();
    assert!(!settings.quick_add_enabled);
    assert_eq!(settings.quick_add_shortcut, "Alt+Space");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn task_tags_and_priority_roundtrip() {
    let (db, dir) = temp_db();
    let meta = TaskMeta {
        tags: vec![
            "#工作".to_string(),
            " 周报 ".to_string(),
            "工作".to_string(),
            "a,b".to_string(),
            String::new(),
        ],
        priority: 7,
        project: String::new(),
    };
    let task = db.create_task_with_meta("写周报", None, &meta).unwrap();
    assert_eq!(task.tags, vec!["工作", "周报", "ab"]);
    assert_eq!(task.priority, 3);
    let loaded = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!(loaded.tags, task.tags);
    assert_eq!(loaded.priority, 3);

    // 不传 meta 时保留原有标签与优先级。
    db.update_task(&task.id, "写周报 v2", None, None, None)
        .unwrap();
    let loaded = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!(loaded.description, "写周报 v2");
    assert_eq!(loaded.tags, vec!["工作", "周报", "ab"]);
    assert_eq!(loaded.priority, 3);

    let cleared = TaskMeta {
        tags: Vec::new(),
        priority: -1,
        project: String::new(),
    };
    db.update_task(&task.id, "写周报 v2", None, None, Some(&cleared))
        .unwrap();
    let loaded = db.get_task(&task.id).unwrap().unwrap();
    assert!(loaded.tags.is_empty());
    assert_eq!(loaded.priority, 0);

    // 旧版本创建的行没有标签：默认空。
    let plain = db.create_task("plain", None).unwrap();
    let loaded = db.get_task(&plain.id).unwrap().unwrap();
    assert!(loaded.tags.is_empty());
    assert_eq!(loaded.priority, 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn delete_reminder_records_before_tombstones_only_older_live_rows() {
    let (db, dir) = temp_db();
    let old = db
        .create_reminder_record("task-1", "old", ReminderKind::Task)
        .unwrap();
    let older_deleted = db
        .create_reminder_record("task-2", "older", ReminderKind::Task)
        .unwrap();
    let recent = db
        .create_reminder_record("task-3", "recent", ReminderKind::Recurring)
        .unwrap();
    {
        let conn = db.get_conn().unwrap();
        for (id, trigger) in [
            (&old.id, "2026-05-05T23:59:59"),
            (&older_deleted.id, "2026-01-01T08:00:00"),
            (&recent.id, "2026-05-06T00:00:00"),
        ] {
            conn.execute(
                "UPDATE reminder_records SET trigger_time = ? WHERE id = ?",
                params![trigger, id],
            )
            .unwrap();
        }
    }
    db.delete_reminder_record(&older_deleted.id).unwrap();
    let deleted_at = db
        .get_reminder_record(&older_deleted.id)
        .unwrap()
        .unwrap()
        .deleted_at;

    let cutoff = parse_datetime_any("2026-05-06T00:00").unwrap();
    assert_eq!(db.delete_reminder_records_before(&cutoff).unwrap(), 1);

    let old = db.get_reminder_record(&old.id).unwrap().unwrap();
    assert!(old.deleted_at.is_some());
    assert_eq!(old.updated_at, old.deleted_at);
    // 已删除的不重写墓碑时间，边界上（等于截止时间）的保留。
    assert_eq!(
        db.get_reminder_record(&older_deleted.id)
            .unwrap()
            .unwrap()
            .deleted_at,
        deleted_at
    );
    let remaining: Vec<String> = db
        .list_reminder_records()
        .unwrap()
        .into_iter()
        .map(|record| record.id)
        .collect();
    assert_eq!(remaining, vec![recent.id]);
    assert_eq!(db.delete_reminder_records_before(&cutoff).unwrap(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn has_reminder_record_since_compares_trigger_time() {
    let (db, dir) = temp_db();
    let record = db
        .create_reminder_record("task-1", "desc", ReminderKind::Task)
        .unwrap();
    let trigger = parse_datetime_any(&record.trigger_time).unwrap();

    assert!(db
        .has_reminder_record_since("task-1", &(trigger - chrono::Duration::minutes(5)))
        .unwrap());
    assert!(db.has_reminder_record_since("task-1", &trigger).unwrap());
    assert!(!db
        .has_reminder_record_since("task-1", &(trigger + chrono::Duration::minutes(5)))
        .unwrap());
    assert!(!db
        .has_reminder_record_since("task-2", &(trigger - chrono::Duration::minutes(5)))
        .unwrap());

    // 已软删除的记录也算触发过，删除记录不应导致重复弹出。
    db.delete_reminder_record(&record.id).unwrap();
    assert!(db.has_reminder_record_since("task-1", &trigger).unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

fn sticky_row(db: &DbManager, id: &str) -> (f64, f64, f64, f64, String) {
    let conn = db.get_conn().unwrap();
    conn.query_row(
        "SELECT sticky_pos_x, sticky_pos_y, sticky_width, sticky_height, updated_at FROM tasks WHERE id = ?",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
    )
    .unwrap()
}

fn backdate_task(db: &DbManager, id: &str) {
    let conn = db.get_conn().unwrap();
    conn.execute(
        "UPDATE tasks SET updated_at = '2020-01-01 00:00:00' WHERE id = ?",
        [id],
    )
    .unwrap();
}

#[test]
fn sticky_move_keeps_negative_coordinates_and_skips_unchanged() {
    let (db, dir) = temp_db();
    let note = db
        .create_custom_sticky_note("note", None, Some(48.0), Some(76.0), None, None)
        .unwrap();
    let id = note.task_id.clone();

    // 主屏左侧副屏的负坐标原样保存。
    db.move_sticky_note(&id, -1500.0, -100.0).unwrap();
    let (x, y, _, _, _) = sticky_row(&db, &id);
    assert_eq!((x, y), (-1500.0, -100.0));

    // 位置不变（打开窗口时 set_position 触发的 Moved）不改 updated_at，避免产生同步改动。
    backdate_task(&db, &id);
    db.move_sticky_note(&id, -1500.2, -100.0).unwrap();
    let (_, _, _, _, updated_at) = sticky_row(&db, &id);
    assert_eq!(updated_at, "2020-01-01 00:00:00");

    db.move_sticky_note(&id, 200.0, -100.0).unwrap();
    let (x, _, _, _, updated_at) = sticky_row(&db, &id);
    assert_eq!(x, 200.0);
    assert_ne!(updated_at, "2020-01-01 00:00:00");

    // 尺寸同理。
    let (_, _, width, height, _) = sticky_row(&db, &id);
    backdate_task(&db, &id);
    db.resize_sticky_note(&id, width, height).unwrap();
    assert_eq!(sticky_row(&db, &id).4, "2020-01-01 00:00:00");
    db.resize_sticky_note(&id, width + 40.0, height).unwrap();
    assert_eq!(sticky_row(&db, &id).2, width + 40.0);
    assert_ne!(sticky_row(&db, &id).4, "2020-01-01 00:00:00");

    // 已关闭的便签被移动时重新记为打开。
    db.close_sticky_note(&id).unwrap();
    backdate_task(&db, &id);
    db.move_sticky_note(&id, 200.0, -100.0).unwrap();
    assert!(db.get_sticky_note(&id).unwrap().unwrap().is_open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn unknown_repeat_mode_survives_read_and_write() {
    // 模拟 v2.1 新增的模式经同步写入本机数据库。
    let (db, dir) = temp_db();
    let created = db.create_recurring_task(&sample_recurring()).unwrap();
    {
        let conn = db.get_conn().unwrap();
        conn.execute(
            "UPDATE recurring_tasks SET repeat_mode = 'BIWEEKLY', schedule_time = '09:00', cron_expression = 'custom' WHERE id = ?",
            [&created.id],
        )
        .unwrap();
    }
    let mut task = db.get_recurring_task(&created.id).unwrap().unwrap();
    assert_eq!(
        task.repeat_mode,
        RepeatMode::Unknown("BIWEEKLY".to_string())
    );
    // 暂停等只改其他字段的写入不会改动模式与规则字段。
    task.is_paused = true;
    db.update_recurring_task(&task).unwrap();
    let conn = db.get_conn().unwrap();
    let (mode, time, cron): (String, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT repeat_mode, schedule_time, cron_expression FROM recurring_tasks WHERE id = ?",
            [&created.id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!(mode, "BIWEEKLY");
    assert_eq!(time.as_deref(), Some("09:00"));
    assert_eq!(cron.as_deref(), Some("custom"));
    drop(conn);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ipc_json_is_unchanged_by_typed_fields() {
    let (db, dir) = temp_db();
    let task = db.create_task("待办", None).unwrap();
    let json = serde_json::to_value(&task).unwrap();
    assert_eq!(json["type"], "ONE_TIME");
    assert_eq!(json["status"], "PENDING");
    db.complete_task(&task.id).unwrap();
    let done = serde_json::to_value(db.get_task(&task.id).unwrap().unwrap()).unwrap();
    assert_eq!(done["status"], "COMPLETED");

    let recurring = db.create_recurring_task(&sample_recurring()).unwrap();
    let json = serde_json::to_value(&recurring).unwrap();
    assert_eq!(json["type"], "RECURRING");
    assert_eq!(json["repeatMode"], recurring.repeat_mode.as_str());

    let record = db
        .create_reminder_record("task-1", "desc", ReminderKind::Task)
        .unwrap();
    let json = serde_json::to_value(&record).unwrap();
    assert_eq!(json["type"], "TASK");
    assert_eq!(json["action"], "PENDING");

    // 前端发来的字符串照常解析。
    let parsed: ReminderRecord = serde_json::from_value(json).unwrap();
    assert_eq!(parsed.action, ReminderAction::Pending);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tombstone_cutoff_counts_back_from_now() {
    let _now = time::fix_now("2026-09-30T12:00:00");
    assert_eq!(tombstone_cutoff(7), "2026-09-23T12:00:00");
    assert_eq!(tombstone_cutoff(60), "2026-08-01T12:00:00");
    // 至少保留 1 天。
    assert_eq!(tombstone_cutoff(0), "2026-09-29T12:00:00");
}

#[test]
fn deleting_or_completing_task_closes_its_sticky_note() {
    let (db, dir) = temp_db();
    let deleted = db
        .create_custom_sticky_note("删除", Some("内容"), None, None, None, None)
        .unwrap();
    let completed = db
        .create_custom_sticky_note("完成", Some("内容"), None, None, None, None)
        .unwrap();
    assert!(
        db.get_sticky_note(&deleted.task_id)
            .unwrap()
            .unwrap()
            .is_open
    );

    db.delete_task(&deleted.task_id).unwrap();
    assert!(
        !db.get_sticky_note(&deleted.task_id)
            .unwrap()
            .unwrap()
            .is_open
    );
    // 从回收站恢复时不会重新弹出便签。
    db.restore_task(&deleted.task_id).unwrap();
    assert!(
        !db.get_sticky_note(&deleted.task_id)
            .unwrap()
            .unwrap()
            .is_open
    );

    db.complete_task(&completed.task_id).unwrap();
    assert!(
        !db.get_sticky_note(&completed.task_id)
            .unwrap()
            .unwrap()
            .is_open
    );
    db.uncomplete_task(&completed.task_id).unwrap();
    assert!(
        !db.get_sticky_note(&completed.task_id)
            .unwrap()
            .unwrap()
            .is_open
    );
    // 便签内容保留，可以手动重新打开。
    assert_eq!(
        db.get_sticky_note(&completed.task_id)
            .unwrap()
            .unwrap()
            .content,
        "内容"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reopening_sticky_note_keeps_negative_coordinates() {
    let (db, dir) = temp_db();
    let note = db
        .create_custom_sticky_note("note", None, Some(48.0), Some(76.0), None, None)
        .unwrap();
    db.move_sticky_note(&note.task_id, -1500.0, -100.0).unwrap();
    db.close_sticky_note(&note.task_id).unwrap();
    let reopened = db
        .open_sticky_note(&note.task_id, None, Some(48.0), Some(76.0))
        .unwrap();
    assert_eq!((reopened.pos_x, reopened.pos_y), (-1500.0, -100.0));
    let stored = db.get_sticky_note(&note.task_id).unwrap().unwrap();
    assert_eq!((stored.pos_x, stored.pos_y), (-1500.0, -100.0));
    assert!(stored.is_open);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn reopening_sticky_note_keeps_renamed_title() {
    let (db, dir) = temp_db();
    let note = db
        .create_custom_sticky_note("旧标题", None, None, None, None, None)
        .unwrap();
    db.update_sticky_note_title(&note.task_id, "新标题")
        .unwrap();
    db.close_sticky_note(&note.task_id).unwrap();
    // 清单或主窗口的列表还没刷新时会带着旧标题打开，不能把改好的标题覆盖回去（v3.2.1）。
    let reopened = db
        .open_sticky_note(&note.task_id, Some("旧标题".to_string()), None, None)
        .unwrap();
    assert_eq!(reopened.title, "新标题");
    let stored = db.get_sticky_note(&note.task_id).unwrap().unwrap();
    assert_eq!(stored.title, "新标题");
    let task = db.get_task(&note.task_id).unwrap().unwrap();
    assert_eq!(task.description, "新标题");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sticky_note_default_size_is_landscape_and_upgrades_legacy_default() {
    let (db, dir) = temp_db();
    let created = db
        .create_custom_sticky_note("note", None, None, None, None, None)
        .unwrap();
    assert_eq!((created.width, created.height), (420.0, 300.0));
    assert!(created.width > created.height);

    // 2.2.6 之前的默认尺寸（列默认值）在关闭状态下重新打开时改用新的默认尺寸。
    db.resize_sticky_note(&created.task_id, 284.0, 280.0)
        .unwrap();
    db.close_sticky_note(&created.task_id).unwrap();
    let reopened = db
        .open_sticky_note(&created.task_id, None, None, None)
        .unwrap();
    assert_eq!((reopened.width, reopened.height), (420.0, 300.0));
    let stored = db.get_sticky_note(&created.task_id).unwrap().unwrap();
    assert_eq!((stored.width, stored.height), (420.0, 300.0));

    // 调整过的尺寸保持不变。
    db.resize_sticky_note(&created.task_id, 300.0, 260.0)
        .unwrap();
    db.close_sticky_note(&created.task_id).unwrap();
    let reopened = db
        .open_sticky_note(&created.task_id, None, None, None)
        .unwrap();
    assert_eq!((reopened.width, reopened.height), (300.0, 260.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_sticky_note_does_not_reopen_closed_note() {
    let (db, dir) = temp_db();
    let note = db
        .create_custom_sticky_note("note", None, None, None, None, None)
        .unwrap();
    db.close_sticky_note(&note.task_id).unwrap();
    // 关闭时最后一次保存晚于关闭到达，便签仍保持关闭。
    db.save_sticky_note_content(&note.task_id, "最后的输入")
        .unwrap();
    db.update_sticky_note_title(&note.task_id, "新标题")
        .unwrap();
    let stored = db.get_sticky_note(&note.task_id).unwrap().unwrap();
    assert!(!stored.is_open);
    assert_eq!(stored.content, "最后的输入");
    assert_eq!(stored.title, "新标题");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sticky_snap_setting_defaults_on_and_roundtrips() {
    let (db, dir) = temp_db();
    assert!(db.sticky_snap_enabled().unwrap());
    let mut settings = db.load_settings().unwrap();
    assert!(settings.sticky_snap_enabled);
    settings.sticky_snap_enabled = false;
    db.save_settings(&settings).unwrap();
    assert!(!db.load_settings().unwrap().sticky_snap_enabled);
    assert!(!db.sticky_snap_enabled().unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn migration_skips_columns_already_adopted_by_sync() {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch("CREATE TABLE tasks (id TEXT PRIMARY KEY, due_at TEXT)")
        .unwrap();
    // 同步已把 due_at 补到本机，之后的迁移再加这一列时跳过；其他语句照常执行。
    execute_sql_script(
        &conn,
        "-- 迁移\nALTER TABLE tasks ADD COLUMN due_at TEXT;\nALTER TABLE tasks ADD lead_minutes INTEGER NOT NULL DEFAULT 0;",
    )
    .unwrap();
    let columns = crate::sync_schema::table_columns(&conn, "tasks").unwrap();
    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["id", "due_at", "lead_minutes"]);
    // 其他错误仍然报出。
    assert!(execute_sql_script(&conn, "ALTER TABLE missing ADD COLUMN x TEXT").is_err());
}

#[test]
fn import_keeps_columns_unknown_to_this_version() {
    let (db, dir) = temp_db();
    let recurring = db.create_recurring_task(&sample_recurring()).unwrap();
    {
        let conn = Connection::open(db.db_path()).unwrap();
        conn.execute_batch(&format!(
            "ALTER TABLE recurring_tasks ADD COLUMN category TEXT;
             UPDATE recurring_tasks SET category = '健身' WHERE id = '{}';",
            recurring.id
        ))
        .unwrap();
    }
    let mut imported = db.get_recurring_task(&recurring.id).unwrap().unwrap();
    imported.description = "imported".to_string();
    imported.updated_at = Some("2999-01-01T00:00:00".to_string());
    db.import_rows(&[], &[imported], &[]).unwrap();

    let conn = Connection::open(db.db_path()).unwrap();
    let (description, category): (String, Option<String>) = conn
        .query_row(
            "SELECT description, category FROM recurring_tasks WHERE id = ?",
            [&recurring.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(description, "imported");
    assert_eq!(category.as_deref(), Some("健身"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn holiday_auto_update_defaults_on_and_roundtrips() {
    let (db, dir) = temp_db();
    assert!(db.holiday_auto_update_enabled().unwrap());
    let mut settings = db.load_settings().unwrap();
    assert!(settings.holiday_auto_update);
    settings.holiday_auto_update = false;
    db.save_settings(&settings).unwrap();
    assert!(!db.load_settings().unwrap().holiday_auto_update);
    assert!(!db.holiday_auto_update_enabled().unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn batch_update_tasks_changes_only_live_rows_that_differ() {
    let (db, dir) = temp_db();
    let _now = time::fix_now("2026-10-02T10:00");
    let a = db
        .create_task_with_meta(
            "a",
            None,
            &TaskMeta {
                tags: vec!["工作".to_string()],
                priority: 1,
                project: String::new(),
            },
        )
        .unwrap();
    let b = db.create_task("b", None).unwrap();
    let gone = db.create_task("gone", None).unwrap();
    db.delete_task(&gone.id).unwrap();
    let ids = vec![
        a.id.clone(),
        b.id.clone(),
        gone.id.clone(),
        "missing".to_string(),
    ];

    let changed = db
        .batch_update_tasks(
            &ids,
            &TaskBatchOp::AddTags(vec!["#周报".into(), "工作".into()]),
        )
        .unwrap();
    assert_eq!(changed, vec![a.id.clone(), b.id.clone()]);
    assert_eq!(
        db.get_task(&a.id).unwrap().unwrap().tags,
        vec!["工作", "周报"]
    );
    assert_eq!(
        db.get_task(&b.id).unwrap().unwrap().tags,
        vec!["周报", "工作"]
    );
    // 再加一次相同的标签：没有变化，不写入。
    assert!(db
        .batch_update_tasks(&ids, &TaskBatchOp::AddTags(vec!["周报".into()]))
        .unwrap()
        .is_empty());

    let changed = db
        .batch_update_tasks(&ids, &TaskBatchOp::SetPriority(1))
        .unwrap();
    assert_eq!(changed, vec![b.id.clone()], "a 本来就是 1");
    let changed = db
        .batch_update_tasks(
            &ids,
            &TaskBatchOp::SetReminder(Some("2026-10-03T09:00:00".into())),
        )
        .unwrap();
    assert_eq!(changed.len(), 2);
    assert_eq!(
        db.get_task(&b.id)
            .unwrap()
            .unwrap()
            .reminder_time
            .as_deref(),
        Some("2026-10-03T09:00:00")
    );

    db.complete_task(&a.id).unwrap();
    let changed = db.batch_update_tasks(&ids, &TaskBatchOp::Complete).unwrap();
    assert_eq!(changed, vec![b.id.clone()], "已完成的跳过");
    let changed = db.batch_update_tasks(&ids, &TaskBatchOp::Delete).unwrap();
    assert_eq!(changed, vec![a.id.clone(), b.id.clone()]);
    assert!(db.list_active_tasks().unwrap().is_empty());
    assert!(db.list_completed_tasks().unwrap().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn urgent_flag_roundtrips_and_only_writes_changes() {
    let (db, dir) = temp_db();
    let task = db.create_task("加急", None).unwrap();
    assert!(!task.urgent);
    let before = db.get_task(&task.id).unwrap().unwrap().updated_at;
    assert!(db.set_task_urgent(&task.id, true).unwrap());
    assert!(!db.set_task_urgent(&task.id, true).unwrap(), "不变不写");
    let saved = db.get_task(&task.id).unwrap().unwrap();
    assert!(saved.urgent);
    assert!(saved.updated_at >= before);
    assert!(db.list_active_tasks().unwrap()[0].urgent);
    assert!(db.set_task_urgent(&task.id, false).unwrap());
    assert!(!db.get_task(&task.id).unwrap().unwrap().urgent);
    db.delete_task(&task.id).unwrap();
    assert!(!db.set_task_urgent(&task.id, true).unwrap(), "已删除的不改");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn priority_only_changes_priority_and_shows_on_sticky() {
    let (db, dir) = temp_db();
    let task = db.create_task("便签优先级", None).unwrap();
    assert!(db.set_task_urgent(&task.id, true).unwrap());
    assert!(db.set_task_priority(&task.id, 3).unwrap());
    assert!(!db.set_task_priority(&task.id, 3).unwrap(), "不变不写");
    let saved = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!((saved.priority, saved.urgent), (3, true), "不动加急");
    let note = db.get_sticky_note(&task.id).unwrap().unwrap();
    assert_eq!((note.priority, note.urgent), (3, true));
    assert!(db.set_task_priority(&task.id, 1).unwrap());
    assert!(db.set_task_priority(&task.id, 9).unwrap());
    assert_eq!(
        db.get_task(&task.id).unwrap().unwrap().priority,
        3,
        "超出范围夹紧"
    );
    assert!(db.set_task_priority(&task.id, 0).unwrap());
    assert_eq!(db.list_sticky_notes().unwrap()[0].priority, 0);
    db.delete_task(&task.id).unwrap();
    assert!(!db.set_task_priority(&task.id, 2).unwrap(), "已删除的不改");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn quadrant_writes_priority_and_urgent_together() {
    let (db, dir) = temp_db();
    db.switch_to_account("user-1").unwrap();
    let task = db.create_task("四象限", None).unwrap();
    db.clear_pending_mutations(&db.list_pending_mutations().unwrap())
        .unwrap();

    assert!(db.set_task_quadrant(&task.id, 3, true).unwrap());
    let saved = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!((saved.priority, saved.urgent), (3, true));
    assert_eq!(
        db.list_pending_mutations().unwrap(),
        vec![("tasks".to_string(), task.id.clone())]
    );
    assert!(
        !db.set_task_quadrant(&task.id, 3, true).unwrap(),
        "不变不写"
    );
    // 超出范围的优先级按上限处理。
    assert!(db.set_task_quadrant(&task.id, 9, false).unwrap());
    let saved = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!((saved.priority, saved.urgent), (3, false));
    db.delete_task(&task.id).unwrap();
    assert!(
        !db.set_task_quadrant(&task.id, 1, true).unwrap(),
        "已删除的不改"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sort_orders_due_and_sticky_color_roundtrip() {
    let (db, dir) = temp_db();
    let a = db.create_task("a", None).unwrap();
    let b = db.create_task("b", None).unwrap();
    let orders = vec![(a.id.clone(), 2048.0), (b.id.clone(), 1024.0)];
    assert_eq!(db.set_task_sort_orders(&orders).unwrap(), 2);
    assert_eq!(db.set_task_sort_orders(&orders).unwrap(), 0, "不变不写");
    assert!(db
        .set_task_sort_orders(&[(a.id.clone(), f64::NAN)])
        .is_err());
    assert_eq!(
        db.get_task(&b.id).unwrap().unwrap().sort_order,
        Some(1024.0)
    );

    assert!(db.set_task_due(&a.id, Some("2026-10-09T18:00:00")).unwrap());
    assert!(!db.set_task_due(&a.id, Some("2026-10-09T18:00:00")).unwrap());
    assert!(db.set_task_due(&a.id, None).unwrap());
    assert_eq!(db.get_task(&a.id).unwrap().unwrap().due_at, None);

    assert!(db.set_sticky_note_color(&a.id, "blue").unwrap());
    assert_eq!(db.get_sticky_note(&a.id).unwrap().unwrap().color, "blue");
    assert_eq!(db.get_task(&a.id).unwrap().unwrap().sticky_color, "blue");
    assert_eq!(
        crate::models::normalize_sticky_color(" Blue "),
        Some("blue".to_string())
    );
    assert_eq!(crate::models::normalize_sticky_color("teal"), None);
    let _ = std::fs::remove_dir_all(dir);
}

fn complete_days_ago(db: &DbManager, title: &str, days: i64) -> String {
    let task = db.create_task(title, None).unwrap();
    db.get_conn()
        .unwrap()
        .execute(
            "UPDATE tasks SET status = 'COMPLETED', completed_at = ? WHERE id = ?",
            params![days_ago(days), task.id],
        )
        .unwrap();
    task.id
}

fn is_tombstoned(db: &DbManager, id: &str) -> bool {
    task_row(db, id).unwrap().1.is_some()
}

#[test]
fn completed_retention_follows_the_setting() {
    for (retention, kept_days, cleaned_days) in [(30, 29, 31), (90, 89, 91), (365, 364, 366)] {
        let (db, dir) = temp_db();
        let kept = complete_days_ago(&db, "kept", kept_days);
        let cleaned = complete_days_ago(&db, "cleaned", cleaned_days);
        db.cleanup_data(TOMBSTONE_RETENTION_DAYS_LOCAL, retention)
            .unwrap();
        assert!(!is_tombstoned(&db, &kept), "{} 天", retention);
        assert!(is_tombstoned(&db, &cleaned), "{} 天", retention);
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn permanent_retention_never_cleans_completed_tasks() {
    let (db, dir) = temp_db();
    let old = complete_days_ago(&db, "old", 1000);
    db.cleanup_data(TOMBSTONE_RETENTION_DAYS_LOCAL, 0).unwrap();
    assert!(!is_tombstoned(&db, &old));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completed_count_limit_only_applies_to_default_retention() {
    let (db, dir) = temp_db();
    let ids: Vec<String> = (0..102)
        .map(|i| complete_days_ago(&db, &format!("t{}", i), 1))
        .collect();
    db.cleanup_data(TOMBSTONE_RETENTION_DAYS_LOCAL, 90).unwrap();
    assert_eq!(ids.iter().filter(|id| is_tombstoned(&db, id)).count(), 0);
    db.cleanup_data(TOMBSTONE_RETENTION_DAYS_LOCAL, 30).unwrap();
    assert_eq!(ids.iter().filter(|id| is_tombstoned(&db, id)).count(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn completed_retention_setting_roundtrips_and_rejects_unknown_values() {
    let (db, dir) = temp_db();
    assert_eq!(db.completed_retention_days().unwrap(), 30);
    let mut settings = db.load_settings().unwrap();
    assert_eq!(settings.completed_retention_days, 30);
    settings.completed_retention_days = 0;
    db.save_settings(&settings).unwrap();
    assert_eq!(db.load_settings().unwrap().completed_retention_days, 0);
    assert_eq!(db.completed_retention_days().unwrap(), 0);
    settings.completed_retention_days = 45;
    db.save_settings(&settings).unwrap();
    assert_eq!(db.completed_retention_days().unwrap(), 30);
    // 不认识的值（如更新版本写入的档位）读出时按默认处理。
    db.get_conn()
        .unwrap()
        .execute("UPDATE settings SET completed_retention_days = 7", [])
        .unwrap();
    assert_eq!(db.completed_retention_days().unwrap(), 30);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn auto_backup_keep_roundtrips_and_rejects_unknown_values() {
    let (db, dir) = temp_db();
    assert_eq!(db.auto_backup_keep().unwrap(), 7);
    let mut settings = db.load_settings().unwrap();
    assert_eq!(settings.auto_backup_keep, 7);
    settings.auto_backup_keep = 30;
    db.save_settings(&settings).unwrap();
    assert_eq!(db.load_settings().unwrap().auto_backup_keep, 30);
    assert_eq!(db.auto_backup_keep().unwrap(), 30);
    settings.auto_backup_keep = 0;
    db.save_settings(&settings).unwrap();
    assert_eq!(db.auto_backup_keep().unwrap(), 7);
    db.get_conn()
        .unwrap()
        .execute("UPDATE settings SET auto_backup_keep = 100", [])
        .unwrap();
    assert_eq!(db.auto_backup_keep().unwrap(), 7);
    assert_eq!(db.load_settings().unwrap().auto_backup_keep, 7);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn attention_settings_roundtrip_with_defaults_and_light_read() {
    let (db, dir) = temp_db();
    let mut settings = db.load_settings().unwrap();
    assert_eq!(settings.attention_effect, "banner");
    assert!(!settings.attention_until_handled);
    assert_eq!(settings.attention_repeat_minutes, 0);
    assert_eq!(settings.notification_screen, "cursor");
    assert_eq!(settings.attention_intensity, 2);
    assert_eq!(settings.attention_color, "");

    settings.attention_effect = "edge".to_string();
    settings.attention_intensity = 5;
    settings.attention_color = "#FF3B30".to_string();
    settings.attention_until_handled = true;
    settings.attention_repeat_minutes = 5;
    settings.attention_repeat_limit = 3;
    settings.notification_screen = "primary".to_string();
    settings.sound_enabled = false;
    settings.quiet_hours_enabled = true;
    db.save_settings(&settings).unwrap();
    let loaded = db.load_settings().unwrap();
    assert_eq!(loaded.attention_effect, "edge");
    assert!(loaded.attention_until_handled);
    assert_eq!(loaded.attention_repeat_minutes, 5);
    assert_eq!(loaded.attention_repeat_limit, 3);
    assert_eq!(loaded.notification_screen, "primary");
    assert_eq!(loaded.attention_intensity, 5);
    assert_eq!(loaded.attention_color, "#ff3b30");

    // 巡检用的轻量读取与完整设置一致。
    let prefs = db.notification_prefs().unwrap();
    assert_eq!(prefs.attention_effect, "edge");
    assert!(prefs.attention_until_handled);
    assert_eq!(prefs.attention_repeat_minutes, 5);
    assert_eq!(prefs.attention_repeat_limit, 3);
    assert_eq!(prefs.notification_screen, "primary");
    assert_eq!(prefs.attention_intensity, 5);
    assert_eq!(prefs.attention_color, "#ff3b30");
    assert!(!prefs.sound_enabled);
    assert!(prefs.quiet_hours_enabled);
    assert_eq!(prefs.quiet_hours_start, "22:00");

    // 不认识的值（如更新版本写入的选项）按默认处理。
    settings.attention_repeat_minutes = 7;
    settings.attention_repeat_limit = 4;
    settings.attention_effect = "fireworks".to_string();
    db.save_settings(&settings).unwrap();
    db.get_conn()
        .unwrap()
        .execute(
            "UPDATE settings SET notification_screen = 'left', attention_intensity = 9,
             attention_color = 'red'",
            [],
        )
        .unwrap();
    let loaded = db.load_settings().unwrap();
    assert_eq!(loaded.attention_intensity, 2);
    assert_eq!(db.notification_prefs().unwrap().attention_intensity, 2);
    assert_eq!(loaded.attention_color, "");
    assert_eq!(loaded.attention_repeat_minutes, 0);
    assert_eq!(loaded.attention_repeat_limit, 0, "不认识的次数按不限处理");
    assert_eq!(loaded.attention_effect, "banner");
    assert_eq!(loaded.notification_screen, "cursor");
    assert_eq!(
        db.notification_prefs().unwrap().notification_screen,
        "cursor"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn chat_preferences_default_on_and_survive_saving_settings() {
    let (db, dir) = temp_db();
    assert_eq!(db.chat_preferences().unwrap(), Default::default());
    let prefs = crate::cloud::ChatPreferences {
        notification_enabled: false,
        sound_enabled: true,
        show_content: true,
        open_in_main: true,
    };
    db.save_chat_preferences(prefs).unwrap();
    let settings = db.load_settings().unwrap();
    db.save_settings(&settings).unwrap();
    assert_eq!(db.chat_preferences().unwrap(), prefs);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn notification_scale_defaults_roundtrips_and_is_clamped() {
    let (db, dir) = temp_db();
    assert_eq!(db.load_settings().unwrap().notification_scale, 100);
    for (input, saved) in [(150, 150), (500, 200), (10, 80), (0, 100)] {
        let mut settings = db.load_settings().unwrap();
        settings.notification_scale = input;
        db.save_settings(&settings).unwrap();
        assert_eq!(db.load_settings().unwrap().notification_scale, saved);
        assert_eq!(db.notification_prefs().unwrap().notification_scale, saved);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn task_project_roundtrip_batch_and_import() {
    let (db, dir) = temp_db();
    let meta = TaskMeta {
        project: "  @装修  ".to_string(),
        ..TaskMeta::default()
    };
    let a = db.create_task_with_meta("买瓷砖", None, &meta).unwrap();
    assert_eq!(a.project, "装修");
    assert_eq!(db.get_task(&a.id).unwrap().unwrap().project, "装修");
    let b = db.create_task("写周报", None).unwrap();
    assert_eq!(b.project, "");

    // 只改时间的更新（meta 为 None）不影响项目。
    db.update_task(&a.id, "买瓷砖", None, None, None).unwrap();
    assert_eq!(db.get_task(&a.id).unwrap().unwrap().project, "装修");
    assert!(!db.set_task_project(&a.id, "装修").unwrap(), "不变不写");
    assert!(db.set_task_project(&a.id, "").unwrap());
    assert_eq!(db.get_task(&a.id).unwrap().unwrap().project, "");

    let ids = vec![a.id.clone(), b.id.clone()];
    let changed = db
        .batch_update_tasks(&ids, &TaskBatchOp::SetProject("工作".to_string()))
        .unwrap();
    assert_eq!(changed.len(), 2);
    let changed = db
        .batch_update_tasks(&ids, &TaskBatchOp::SetProject("＠工作".to_string()))
        .unwrap();
    assert!(changed.is_empty(), "规范化后相同不写");

    let mut imported = db.get_task(&b.id).unwrap().unwrap();
    imported.project = "家务".to_string();
    imported.updated_at = Some("2099-01-01T00:00:00".to_string());
    db.import_rows(&[imported], &[], &[]).unwrap();
    assert_eq!(db.get_task(&b.id).unwrap().unwrap().project, "家务");

    assert_eq!(
        crate::models::normalize_project(&"长".repeat(40))
            .chars()
            .count(),
        32
    );
    assert_eq!(crate::models::normalize_project(" @ "), "");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recurring_end_condition_roundtrip_and_import() {
    let (db, dir) = temp_db();
    let mut draft = sample_recurring();
    draft.ends_on = Some("2026-12-31".to_string());
    draft.remaining_count = Some(5);
    let created = db.create_recurring_task(&draft).unwrap();
    assert_eq!(created.remaining_count, Some(5));
    let mut loaded = db.get_recurring_task(&created.id).unwrap().unwrap();
    assert_eq!(loaded.ends_on.as_deref(), Some("2026-12-31"));
    assert_eq!(loaded.remaining_count, Some(5));

    loaded.ends_on = None;
    loaded.remaining_count = Some(0);
    loaded.is_paused = true;
    db.update_recurring_task(&loaded).unwrap();
    let mut loaded = db.get_recurring_task(&created.id).unwrap().unwrap();
    assert_eq!(
        (loaded.ends_on.clone(), loaded.remaining_count),
        (None, Some(0))
    );
    assert!(crate::recurrence::has_ended(&loaded));

    loaded.remaining_count = Some(-2);
    loaded.updated_at = Some("2099-01-01T00:00:00".to_string());
    db.import_rows(&[], &[loaded], &[]).unwrap();
    assert_eq!(
        db.get_recurring_task(&created.id)
            .unwrap()
            .unwrap()
            .remaining_count,
        Some(0)
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn task_with(db: &DbManager, title: &str, tags: &[&str], project: &str) -> String {
    let meta = TaskMeta {
        tags: tags.iter().map(|tag| tag.to_string()).collect(),
        priority: 0,
        project: project.to_string(),
    };
    db.create_task_with_meta(title, None, &meta).unwrap().id
}

fn set_updated_at(db: &DbManager, table: &str, id: &str, value: &str) {
    db.get_conn()
        .unwrap()
        .execute(
            &format!("UPDATE {table} SET updated_at = ?1 WHERE id = ?2"),
            params![value, id],
        )
        .unwrap();
}

#[test]
fn rename_tag_merges_case_insensitively_and_touches_only_changed_rows() {
    let (db, dir) = temp_db();
    let a = task_with(&db, "a", &["Work", "家务"], "");
    let b = task_with(&db, "b", &["work", "重要"], "");
    let c = task_with(&db, "c", &["其他"], "");
    let mut recurring = sample_recurring();
    recurring.tags = vec!["work".to_string()];
    let r = db.create_recurring_task(&recurring).unwrap().id;
    let old = "2026-01-01T00:00:00";
    for id in [&a, &b, &c] {
        set_updated_at(&db, "tasks", id, old);
    }
    set_updated_at(&db, "recurring_tasks", &r, old);

    // 改成已存在的“重要”：b 上合并为一个。
    assert_eq!(db.rename_tag("#WORK", "重要").unwrap(), 3);
    assert_eq!(db.get_task(&a).unwrap().unwrap().tags, vec!["重要", "家务"]);
    assert_eq!(db.get_task(&b).unwrap().unwrap().tags, vec!["重要"]);
    assert_eq!(
        db.get_recurring_task(&r).unwrap().unwrap().tags,
        vec!["重要"]
    );
    let untouched = db.get_task(&c).unwrap().unwrap();
    assert_eq!(untouched.updated_at.as_deref(), Some(old));
    assert_ne!(
        db.get_task(&a).unwrap().unwrap().updated_at.as_deref(),
        Some(old)
    );

    // 没有用到的标签、只改大小写。
    assert_eq!(db.rename_tag("不存在", "x").unwrap(), 0);
    assert_eq!(db.rename_tag("其他", "其他").unwrap(), 0);
    assert!(db.rename_tag("其他", " # ").is_err());
    assert!(db.rename_tag("", "x").is_err());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn remove_tag_skips_deleted_rows_and_keeps_completed_ones() {
    let (db, dir) = temp_db();
    let done = task_with(&db, "done", &["旧", "保留"], "");
    db.complete_task(&done).unwrap();
    let gone = task_with(&db, "gone", &["旧"], "");
    db.delete_task(&gone).unwrap();
    assert_eq!(db.remove_tag("旧").unwrap(), 1);
    assert_eq!(db.get_task(&done).unwrap().unwrap().tags, vec!["保留"]);
    let deleted_tags: String = db
        .get_conn()
        .unwrap()
        .query_row("SELECT tags FROM tasks WHERE id = ?", [&gone], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(deleted_tags, "旧");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn rename_project_moves_merges_and_clears() {
    let (db, dir) = temp_db();
    let a = task_with(&db, "a", &[], "装修");
    let b = task_with(&db, "b", &[], "@装修");
    let c = task_with(&db, "c", &[], "搬家");
    let gone = task_with(&db, "gone", &[], "装修");
    db.delete_task(&gone).unwrap();
    let project = |id: &str| db.get_task(id).unwrap().unwrap().project;

    assert_eq!(db.rename_project("@装修", "新家").unwrap(), 2);
    assert_eq!(project(&a), "新家");
    assert_eq!(project(&b), "新家");
    // 合并到已有项目。
    assert_eq!(db.rename_project("搬家", "新家").unwrap(), 1);
    assert_eq!(project(&c), "新家");
    // 移出到未分组。
    assert_eq!(db.rename_project("新家", "").unwrap(), 3);
    assert_eq!(project(&a), "");
    assert_eq!(db.rename_project("新家", "x").unwrap(), 0);
    assert!(db.rename_project(" @ ", "x").is_err());
    let deleted: String = db
        .get_conn()
        .unwrap()
        .query_row("SELECT project FROM tasks WHERE id = ?", [&gone], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(deleted, "装修");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn recurring_temp_reminder_roundtrips_and_survives_edits() {
    let (db, dir) = temp_db();
    let mut draft = sample_recurring();
    draft.next_trigger = "2026-11-05T09:00:00".to_string();
    let task = db.create_recurring_task(&draft).unwrap();
    assert_eq!(task.temp_trigger, None);

    db.set_recurring_temp(
        &task.id,
        Some("2026-11-05T08:45:00"),
        Some("2026-11-05T09:00:00"),
    )
    .unwrap();
    let saved = db.get_recurring_task(&task.id).unwrap().unwrap();
    assert_eq!(saved.temp_trigger.as_deref(), Some("2026-11-05T08:45:00"));
    assert_eq!(saved.temp_replaces.as_deref(), Some("2026-11-05T09:00:00"));
    assert!(saved.updated_at >= task.updated_at);

    // 编辑规则（`update_recurring_task`）不改临时提醒。
    let mut edited = saved.clone();
    edited.description = "晨会".to_string();
    edited.temp_trigger = None;
    edited.temp_replaces = None;
    db.update_recurring_task(&edited).unwrap();
    let after_edit = db.get_recurring_task(&task.id).unwrap().unwrap();
    assert_eq!(after_edit.description, "晨会");
    assert_eq!(after_edit.temp_trigger, saved.temp_trigger);
    assert_eq!(after_edit.temp_replaces, saved.temp_replaces);

    // JSON 导出、导入保留临时提醒（同一 id、同一 updated_at 时不覆盖，换新库导入）。
    let (other, other_dir) = temp_db();
    other
        .import_rows(&[], std::slice::from_ref(&after_edit), &[])
        .unwrap();
    let imported = other.get_recurring_task(&task.id).unwrap().unwrap();
    assert_eq!(imported.temp_trigger, after_edit.temp_trigger);
    assert_eq!(imported.temp_replaces, after_edit.temp_replaces);

    // 清除时一并清掉替代的那一次；只设置替代、不设时间的不保存替代。
    db.set_recurring_temp(&task.id, None, Some("2026-11-05T09:00:00"))
        .unwrap();
    let cleared = db.get_recurring_task(&task.id).unwrap().unwrap();
    assert_eq!((cleared.temp_trigger, cleared.temp_replaces), (None, None));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other_dir);
}

#[test]
fn todo_sticky_state_defaults_and_roundtrips() {
    let (db, dir) = temp_db();
    assert_eq!(db.todo_sticky_state().unwrap(), TodoStickyState::default());
    let saved = db
        .update_todo_sticky_state(|state| {
            state.open = true;
            state.x = Some(-120.0);
            state.y = Some(40.0);
            state.pinned = true;
            state.color = "green".to_string();
        })
        .unwrap();
    assert_eq!(db.todo_sticky_state().unwrap(), saved);
    assert_eq!(saved.x, Some(-120.0));
    let closed = db
        .update_todo_sticky_state(|state| state.open = false)
        .unwrap();
    assert!(!closed.open && closed.pinned);
    assert_eq!(closed.color, "green", "颜色随其他状态保留");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn family_stickies_are_kept_per_account() {
    let (db, dir) = temp_db();
    db.update_family_stickies("u-dad", |all| {
        all.entry("a".into()).or_default().open = true;
        all.entry("b".into()).or_default().color = "blue".into();
    })
    .unwrap();
    db.update_family_stickies("u-mom", |all| {
        all.entry("a".into()).or_default().pinned = true;
    })
    .unwrap();
    let dad = db.family_stickies("u-dad").unwrap();
    assert!(dad["a"].open && !dad["a"].pinned);
    assert!(db.family_stickies("u-mom").unwrap()["a"].pinned);
    assert!(db.family_stickies("nobody").unwrap().is_empty());
    // 清掉一个账号的全部便签，不影响另一个。
    db.update_family_stickies("u-dad", |all| all.clear())
        .unwrap();
    assert!(db.family_stickies("u-dad").unwrap().is_empty());
    assert_eq!(db.family_stickies("u-mom").unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn v2_2_6_upgrades_losslessly_to_v3_0_0_local_mode_and_clears_webdav_secrets() {
    let dir = std::env::temp_dir().join(format!("taskreminder-v3-upgrade-{}", Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("taskreminder.db");
    {
        let conn = Connection::open(&path).unwrap();
        create_schema_up_to(&conn, "2.2.6").unwrap();
        conn.execute(
            "UPDATE settings
             SET webdav_enabled = 1, webdav_url = 'https://dav.example.com',
                 webdav_username = 'olduser', webdav_password = 'secret-pw',
                 webdav_root_path = '/tasks', webdav_sync_interval_minutes = 60,
                 webdav_device_id = 'dev-keep-me', sync_passphrase = 'secret-passphrase'
             WHERE id = 1",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tasks (id, description, type, status, created_at, updated_at)
             VALUES ('legacy-task-1', '升级前待办', 'ONE_TIME', 'PENDING', '2026-11-26T09:00:00', '2026-11-26T09:00:00')",
            [],
        )
        .unwrap();
    }

    let db = DbManager::new(path.clone()).unwrap();
    let settings = db.load_settings().unwrap();
    assert_eq!(
        settings.app_mode,
        AppMode::Local,
        "老版本升级后默认进入本地模式"
    );
    assert_eq!(settings.device_id, "dev-keep-me", "保留原设备 ID");

    let tasks = db.list_active_tasks().unwrap();
    assert_eq!(tasks.len(), 1);
    assert_eq!(tasks[0].id, "legacy-task-1");

    // 确认敏感 WebDAV 字段已在升级迁移中清空
    let conn = Connection::open(&path).unwrap();
    let (enabled, pw, pp): (i64, String, String) = conn
        .query_row(
            "SELECT webdav_enabled, COALESCE(webdav_password, ''), COALESCE(sync_passphrase, '') FROM settings WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(enabled, 0);
    assert!(pw.is_empty());
    assert!(pp.is_empty());

    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn v302_migration_defaults_auto_update_on_and_persists_opt_out() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("legacy.db");
    let connection = rusqlite::Connection::open(&path).unwrap();
    super::migrations::create_schema_up_to(&connection, "3.0.0").unwrap();
    drop(connection);

    let db = DbManager::new(path.clone()).unwrap();
    let mut settings = db.load_settings().unwrap();
    assert!(settings.auto_update_enabled);
    settings.auto_update_enabled = false;
    db.save_settings(&settings).unwrap();
    drop(db);
    assert!(
        !DbManager::new(path)
            .unwrap()
            .load_settings()
            .unwrap()
            .auto_update_enabled
    );
}

#[test]
fn reminder_offsets_round_trip_and_batch_reminder_clears_them() {
    let (db, dir) = temp_db();
    let task = db.create_task("开会", None).unwrap();
    db.set_task_due(&task.id, Some("2026-12-10T15:00:00"))
        .unwrap();
    assert!(db
        .set_task_reminder_offsets(&task.id, Some(&[0, 1440, 60]))
        .unwrap());
    let stored = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!(stored.reminder_offsets, Some(vec![1440, 60, 0]));
    // 相同的提醒点不重复写库。
    assert!(!db
        .set_task_reminder_offsets(&task.id, Some(&[60, 0, 1440]))
        .unwrap());
    // 只剩一个提醒点即改回单次提醒。
    assert!(db.set_task_reminder_offsets(&task.id, Some(&[60])).unwrap());
    assert_eq!(
        db.get_task(&task.id).unwrap().unwrap().reminder_offsets,
        None
    );

    db.set_task_reminder_offsets(&task.id, Some(&[1440, 60]))
        .unwrap();
    let changed = db
        .batch_update_tasks(
            std::slice::from_ref(&task.id),
            &TaskBatchOp::SetReminder(Some("2026-12-09T09:00:00".into())),
        )
        .unwrap();
    assert_eq!(changed, vec![task.id.clone()]);
    let stored = db.get_task(&task.id).unwrap().unwrap();
    assert_eq!(stored.reminder_time.as_deref(), Some("2026-12-09T09:00:00"));
    assert_eq!(
        stored.reminder_offsets, None,
        "批量指定提醒时间即改回单次提醒"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recurring_todo_created_once_and_not_revived() {
    let (db, _dir) = temp_db();
    let id = crate::recurrence::recurring_todo_id(
        "rt-1",
        chrono::NaiveDate::from_ymd_opt(2026, 12, 11).unwrap(),
    );
    let tags = vec!["工作".to_string()];
    let created = db
        .create_recurring_todo(&id, "提交日报", &tags, "2026-12-11 17:30:00")
        .unwrap()
        .expect("first time creates");
    assert_eq!(created.description, "提交日报");
    assert_eq!(created.due_at.as_deref(), Some("2026-12-11 17:30:00"));
    let stored = db.get_task(&id).unwrap().unwrap();
    assert_eq!(stored.tags, tags);
    assert!(stored.reminder_time.is_none());
    assert!(!stored.is_note);
    assert!(db
        .create_recurring_todo(&id, "提交日报", &tags, "2026-12-11 17:30:00")
        .unwrap()
        .is_none());
    db.delete_task(&id).unwrap();
    assert!(db
        .create_recurring_todo(&id, "提交日报", &tags, "2026-12-11 17:30:00")
        .unwrap()
        .is_none());
    assert!(db.get_task(&id).unwrap().unwrap().deleted_at.is_some());
}

/// v3.2.18：便签透明度拆出来单独设置，升级时沿用原来的整体透明度，外观不变。
#[test]
fn sticky_opacity_starts_from_the_old_window_opacity() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("taskreminder.db");
    {
        let conn = Connection::open(&path).unwrap();
        create_schema_up_to(&conn, "3.2.16").unwrap();
        conn.execute("INSERT OR IGNORE INTO settings (id) VALUES (1)", [])
            .unwrap();
        conn.execute(
            "UPDATE settings SET sticky_note_opacity = 0.95, window_opacity = 0.6",
            [],
        )
        .unwrap();
    }
    let db = DbManager::new(path.clone()).unwrap();
    let mut settings = db.load_settings().unwrap();
    assert_eq!(
        (settings.sticky_note_opacity, settings.window_opacity),
        (0.6, 0.6)
    );
    settings.window_opacity = 1.0;
    settings.sticky_note_opacity = 0.4;
    db.save_settings(&settings).unwrap();
    drop(db);
    let settings = DbManager::new(path).unwrap().load_settings().unwrap();
    assert_eq!(
        (settings.sticky_note_opacity, settings.window_opacity),
        (0.4, 1.0)
    );

    let fresh = DbManager::new(dir.path().join("fresh.db")).unwrap();
    assert_eq!(fresh.load_settings().unwrap().sticky_note_opacity, 1.0);
}
