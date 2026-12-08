//! 计时记录（v3.2.2，`time_sessions`）：番茄钟专注段与正计时，每行是一个已结束的计时段。

use super::*;
use crate::models::{TimeSession, TimeSessionKind};

/// 写入一个已结束的计时段所需的数据。
#[derive(Clone, Debug)]
pub struct NewTimeSession {
    pub task_id: Option<String>,
    pub description: String,
    pub kind: TimeSessionKind,
    pub started_at: NaiveDateTime,
    pub ended_at: NaiveDateTime,
    pub duration_seconds: i64,
    pub planned_seconds: Option<i64>,
    pub completed: bool,
}

pub(super) const SESSION_COLUMNS: &str =
    "id, task_id, description, kind, started_at, ended_at, duration_seconds, planned_seconds,
     completed, updated_at, deleted_at";

pub(super) fn session_from_row(row: &rusqlite::Row<'_>) -> Result<TimeSession, rusqlite::Error> {
    Ok(TimeSession {
        id: row.get(0)?,
        task_id: row.get(1)?,
        description: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        kind: TimeSessionKind::parse(&row.get::<_, Option<String>>(3)?.unwrap_or_default()),
        started_at: row.get(4)?,
        ended_at: row.get(5)?,
        duration_seconds: row.get::<_, Option<i64>>(6)?.unwrap_or(0),
        planned_seconds: row.get(7)?,
        completed: row.get::<_, Option<i64>>(8)?.unwrap_or(1) != 0,
        updated_at: row.get(9)?,
        deleted_at: row.get(10)?,
    })
}

impl DbManager {
    /// 未删除的计时记录，按开始时间倒序；`since` 为开始时间下限（含）。
    pub fn list_time_sessions(&self, since: Option<&str>) -> Result<Vec<TimeSession>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM time_sessions
             WHERE deleted_at IS NULL AND (?1 IS NULL OR started_at >= ?1)
             ORDER BY started_at DESC",
            SESSION_COLUMNS
        ))?;
        let rows = stmt.query_map([since], session_from_row)?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn create_time_session(&self, session: &NewTimeSession) -> Result<TimeSession, AppError> {
        let conn = self.get_conn()?;
        let id = Uuid::new_v4().to_string();
        let now = now_string();
        let description = session.description.trim();
        conn.execute(
            "INSERT INTO time_sessions (
                id, task_id, description, kind, started_at, ended_at, duration_seconds,
                planned_seconds, completed, updated_at, deleted_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL)",
            params![
                id,
                session
                    .task_id
                    .as_deref()
                    .filter(|value| !value.trim().is_empty()),
                description,
                session.kind.as_str(),
                format_datetime(&session.started_at),
                format_datetime(&session.ended_at),
                session.duration_seconds.max(0),
                session.planned_seconds.map(|value| value.max(0)),
                i64::from(session.completed),
                now,
            ],
        )?;
        self.mark_pending(&conn, "time_sessions", &id)?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {} FROM time_sessions WHERE id = ?",
            SESSION_COLUMNS
        ))?;
        Ok(stmt.query_row([id], session_from_row)?)
    }

    /// 按 id 合并导入 JSON 备份中的计时记录（较新的版本胜出，与其他表一致）。
    pub fn import_time_sessions(
        &self,
        sessions: &[TimeSession],
    ) -> Result<ImportSummary, AppError> {
        let mut conn = self.get_conn()?;
        let tx = conn.transaction()?;
        let mut summary = ImportSummary::default();
        for session in sessions {
            let valid = !session.id.trim().is_empty()
                && parse_datetime_any(&session.started_at).is_some()
                && parse_datetime_any(&session.ended_at).is_some();
            let outcome = if valid {
                super::import::import_outcome(
                    &tx,
                    "time_sessions",
                    &session.id,
                    &session.updated_at,
                    &session.started_at,
                )?
            } else {
                super::import::ImportOutcome::Skipped
            };
            match outcome {
                super::import::ImportOutcome::Skipped => {
                    summary.skipped += 1;
                    continue;
                }
                super::import::ImportOutcome::Inserted => summary.inserted += 1,
                super::import::ImportOutcome::Updated => summary.updated += 1,
            }
            tx.execute(
                "INSERT INTO time_sessions (
                    id, task_id, description, kind, started_at, ended_at, duration_seconds,
                    planned_seconds, completed, updated_at, deleted_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(id) DO UPDATE SET
                    task_id = excluded.task_id, description = excluded.description,
                    kind = excluded.kind, started_at = excluded.started_at,
                    ended_at = excluded.ended_at, duration_seconds = excluded.duration_seconds,
                    planned_seconds = excluded.planned_seconds, completed = excluded.completed,
                    updated_at = excluded.updated_at, deleted_at = excluded.deleted_at",
                params![
                    session.id,
                    session.task_id,
                    session.description,
                    session.kind.as_str(),
                    session.started_at,
                    session.ended_at,
                    session.duration_seconds.max(0),
                    session.planned_seconds,
                    i64::from(session.completed),
                    session
                        .updated_at
                        .clone()
                        .unwrap_or_else(|| session.started_at.clone()),
                    session.deleted_at,
                ],
            )?;
            self.mark_pending(&tx, "time_sessions", &session.id)?;
        }
        tx.commit()?;
        Ok(summary)
    }

    /// 删除计时记录（写墓碑），返回是否有变化。
    pub fn delete_time_session(&self, id: &str) -> Result<bool, AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let changed = conn.execute(
            "UPDATE time_sessions SET deleted_at = ?1, updated_at = ?1
             WHERE id = ?2 AND deleted_at IS NULL",
            params![now, id],
        )?;
        if changed > 0 {
            self.mark_pending(&conn, "time_sessions", id)?;
        }
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (DbManager, PathBuf) {
        let dir = std::env::temp_dir().join(format!("taskreminder-sessions-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        (DbManager::new(dir.join("taskreminder.db")).unwrap(), dir)
    }

    fn sample(started: &str, minutes: i64) -> NewTimeSession {
        let started_at = parse_datetime_any(started).unwrap();
        NewTimeSession {
            task_id: Some("t-1".to_string()),
            description: " 写周报 ".to_string(),
            kind: TimeSessionKind::Pomodoro,
            started_at,
            ended_at: started_at + chrono::Duration::minutes(minutes),
            duration_seconds: minutes * 60,
            planned_seconds: Some(1500),
            completed: true,
        }
    }

    #[test]
    fn sessions_are_listed_newest_first_and_deleted_as_tombstones() {
        let (db, dir) = temp_db();
        let first = db
            .create_time_session(&sample("2026-12-06T09:00:00", 25))
            .unwrap();
        let second = db
            .create_time_session(&sample("2026-12-07T09:00:00", 25))
            .unwrap();
        assert_eq!(first.description, "写周报");
        assert_eq!(first.kind, TimeSessionKind::Pomodoro);

        let all = db.list_time_sessions(None).unwrap();
        assert_eq!(
            all.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            [second.id.as_str(), first.id.as_str()]
        );
        let recent = db.list_time_sessions(Some("2026-12-07T00:00:00")).unwrap();
        assert_eq!(recent.len(), 1);

        assert!(db.delete_time_session(&first.id).unwrap());
        assert!(!db.delete_time_session(&first.id).unwrap());
        assert_eq!(db.list_time_sessions(None).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn import_merges_sessions_by_updated_at() {
        let (db, dir) = temp_db();
        let session = db
            .create_time_session(&sample("2026-12-07T09:00:00", 25))
            .unwrap();
        let mut newer = session.clone();
        newer.duration_seconds = 60;
        newer.updated_at = Some("2099-01-01T00:00:00".to_string());
        let mut fresh = session.clone();
        fresh.id = "imported".to_string();
        let mut broken = session.clone();
        broken.id = "broken".to_string();
        broken.started_at = "不是时间".to_string();

        let summary = db
            .import_time_sessions(&[session.clone(), newer, fresh, broken])
            .unwrap();
        assert_eq!(
            (summary.inserted, summary.updated, summary.skipped),
            (1, 1, 2)
        );
        let stored = db.list_time_sessions(None).unwrap();
        assert_eq!(stored.len(), 2);
        assert!(stored
            .iter()
            .any(|s| s.id == session.id && s.duration_seconds == 60));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cloud_mode_records_pending_mutations_for_sessions() {
        let (db, dir) = temp_db();
        db.switch_to_account("user-1").unwrap();
        let session = db
            .create_time_session(&sample("2026-12-07T09:00:00", 25))
            .unwrap();
        let pending = db.list_pending_mutations().unwrap();
        assert!(pending.contains(&("time_sessions".to_string(), session.id.clone())));
        let rows = db.load_sync_rows_for_keys(&pending).unwrap();
        assert_eq!(rows.time_sessions.len(), 1);
        assert_eq!(rows.time_sessions[0].duration_seconds, 1500);
        let _ = std::fs::remove_dir_all(dir);
    }
}
