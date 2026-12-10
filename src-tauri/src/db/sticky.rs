//! 便签（待办的便签内容、窗口位置与尺寸）的读写。

use super::*;

pub(super) const STICKY_NOTE_DEFAULT_POS_X: f64 = 48.0;

pub(super) const STICKY_NOTE_DEFAULT_POS_Y: f64 = 76.0;

pub(super) const STICKY_NOTE_ITEM_DEFAULT_WIDTH: f64 = crate::models::STICKY_NOTE_WIDTH;

pub(super) const STICKY_NOTE_ITEM_DEFAULT_HEIGHT: f64 = crate::models::STICKY_NOTE_HEIGHT;

pub(super) const STICKY_NOTE_ITEM_MIN_WIDTH: f64 = crate::models::STICKY_NOTE_MIN_WIDTH;

pub(super) const STICKY_NOTE_ITEM_MIN_HEIGHT: f64 = crate::models::STICKY_NOTE_MIN_HEIGHT;

pub(super) fn normalize_sticky_item_width(width: Option<f64>) -> f64 {
    width
        .filter(|value| value.is_finite())
        .unwrap_or(STICKY_NOTE_ITEM_DEFAULT_WIDTH)
        .max(STICKY_NOTE_ITEM_MIN_WIDTH)
}

pub(super) fn normalize_sticky_item_height(height: Option<f64>) -> f64 {
    height
        .filter(|value| value.is_finite())
        .unwrap_or(STICKY_NOTE_ITEM_DEFAULT_HEIGHT)
        .max(STICKY_NOTE_ITEM_MIN_HEIGHT)
}

impl DbManager {
    pub fn list_sticky_notes(&self) -> Result<Vec<StickyNote>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, description, sticky_content, sticky_pos_x, sticky_pos_y, sticky_width, sticky_height, sticky_is_open, sticky_is_pinned, created_at, updated_at, reminder_time, sticky_color, due_at, is_note, priority, urgent
             FROM tasks
             WHERE deleted_at IS NULL AND status != 'COMPLETED'
             ORDER BY created_at ASC",
        )?;
        let rows = stmt.query_map([], sticky_note_from_task_row)?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn get_sticky_note(&self, note_id: &str) -> Result<Option<StickyNote>, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT id, description, sticky_content, sticky_pos_x, sticky_pos_y, sticky_width, sticky_height, sticky_is_open, sticky_is_pinned, created_at, updated_at, reminder_time, sticky_color, due_at, is_note, priority, urgent
             FROM tasks
             WHERE id = ?",
        )?;
        stmt.query_row([note_id], sticky_note_from_task_row)
            .optional()
            .map_err(AppError::from)
    }

    pub fn open_sticky_note(
        &self,
        note_id: &str,
        title: Option<String>,
        default_x: Option<f64>,
        default_y: Option<f64>,
    ) -> Result<StickyNote, AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let existing = self.get_sticky_note(note_id)?;
        let keep_existing_position = existing
            .as_ref()
            .map(|note| {
                note.is_open
                    || (note.pos_x - STICKY_NOTE_DEFAULT_POS_X).abs() > f64::EPSILON
                    || (note.pos_y - STICKY_NOTE_DEFAULT_POS_Y).abs() > f64::EPSILON
            })
            .unwrap_or(false);
        let x = if keep_existing_position {
            existing
                .as_ref()
                .map(|note| note.pos_x)
                .unwrap_or(STICKY_NOTE_DEFAULT_POS_X)
        } else {
            default_x
                .filter(|value| value.is_finite())
                .or_else(|| existing.as_ref().map(|note| note.pos_x))
                .unwrap_or(STICKY_NOTE_DEFAULT_POS_X)
        };
        // 负坐标（主屏左侧 / 上方的副屏）原样保留；屏幕外的位置在显示窗口时校正。
        let y = if keep_existing_position {
            existing
                .as_ref()
                .map(|note| note.pos_y)
                .unwrap_or(STICKY_NOTE_DEFAULT_POS_Y)
        } else {
            default_y
                .filter(|value| value.is_finite())
                .or_else(|| existing.as_ref().map(|note| note.pos_y))
                .unwrap_or(STICKY_NOTE_DEFAULT_POS_Y)
        };
        // 关闭状态下仍是旧默认尺寸（从没打开过或没调整过大小）的便签改用新的默认尺寸；
        // 已打开的便签保持当前窗口大小。
        let (width, height) = match existing.as_ref() {
            Some(note)
                if !note.is_open
                    && crate::models::is_legacy_sticky_size(note.width, note.height) =>
            {
                (
                    STICKY_NOTE_ITEM_DEFAULT_WIDTH,
                    STICKY_NOTE_ITEM_DEFAULT_HEIGHT,
                )
            }
            Some(note) => (
                normalize_sticky_item_width(Some(note.width)),
                normalize_sticky_item_height(Some(note.height)),
            ),
            None => (
                STICKY_NOTE_ITEM_DEFAULT_WIDTH,
                STICKY_NOTE_ITEM_DEFAULT_HEIGHT,
            ),
        };
        // 已有标题以库里为准（v3.2.1）：调用方传来的标题可能取自没刷新的列表，
        // 用它覆盖会把便签里刚改好的标题改回旧值；只在库里标题为空时才采用。
        let resolved_title = existing
            .as_ref()
            .map(|note| note.title.trim().to_string())
            .filter(|value| !value.is_empty())
            .or_else(|| {
                title
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
            })
            .unwrap_or_else(|| "待办便签".to_string());
        conn.execute(
            "UPDATE tasks
             SET description = ?, sticky_pos_x = ?, sticky_pos_y = ?, sticky_width = ?, sticky_height = ?, sticky_is_open = 1, updated_at = ?
             WHERE id = ? AND deleted_at IS NULL",
            params![resolved_title, x, y, width, height, now, note_id],
        )?;
        self.mark_pending(&conn, "tasks", note_id)?;
        if let Some(note) = existing {
            return Ok(StickyNote {
                title: resolved_title,
                pos_x: x,
                pos_y: y,
                width,
                height,
                is_open: true,
                updated_at: now,
                ..note
            });
        }
        self.get_sticky_note(note_id)?
            .ok_or_else(|| AppError::Database("找不到对应待办".to_string()))
    }

    pub fn create_custom_sticky_note(
        &self,
        title: &str,
        content: Option<&str>,
        default_x: Option<f64>,
        default_y: Option<f64>,
        default_width: Option<f64>,
        default_height: Option<f64>,
    ) -> Result<StickyNote, AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let id = Uuid::new_v4().to_string();
        let x = default_x
            .filter(|value| value.is_finite())
            .unwrap_or(STICKY_NOTE_DEFAULT_POS_X)
            .max(0.0);
        let y = default_y
            .filter(|value| value.is_finite())
            .unwrap_or(STICKY_NOTE_DEFAULT_POS_Y)
            .max(0.0);
        let width = default_width
            .filter(|v| v.is_finite() && *v >= STICKY_NOTE_ITEM_MIN_WIDTH)
            .unwrap_or(STICKY_NOTE_ITEM_DEFAULT_WIDTH);
        let height = default_height
            .filter(|v| v.is_finite() && *v >= STICKY_NOTE_ITEM_MIN_HEIGHT)
            .unwrap_or(STICKY_NOTE_ITEM_DEFAULT_HEIGHT);
        let resolved_title = if title.trim().is_empty() {
            "新便签".to_string()
        } else {
            title.trim().to_string()
        };
        let resolved_content = content.unwrap_or("").to_string();
        conn.execute(
            "INSERT INTO tasks (
                id, description, type, status, created_at, completed_at, reminder_time, updated_at, deleted_at,
                sticky_content, sticky_pos_x, sticky_pos_y, sticky_width, sticky_height, sticky_is_open
            )
             VALUES (?, ?, 'ONE_TIME', 'PENDING', ?, NULL, NULL, ?, NULL, ?, ?, ?, ?, ?, 1)",
            params![id, resolved_title, now, now, resolved_content, x, y, width, height],
        )?;
        self.mark_pending(&conn, "tasks", &id)?;
        Ok(StickyNote {
            task_id: id,
            title: resolved_title,
            note_type: "TASK".to_string(),
            content: resolved_content,
            pos_x: x,
            pos_y: y,
            width,
            height,
            is_open: true,
            is_pinned: false,
            created_at: now.clone(),
            updated_at: now,
            reminder_time: None,
            color: String::new(),
            due_at: None,
            is_note: false,
            priority: 0,
            urgent: false,
        })
    }

    /// 设置便签颜色（调用方先用 `normalize_sticky_color` 校验）。颜色不变时不写库。
    pub fn set_sticky_note_color(&self, task_id: &str, color: &str) -> Result<bool, AppError> {
        let conn = self.get_conn()?;
        let changed = conn.execute(
            "UPDATE tasks SET sticky_color = ?1, updated_at = ?2
             WHERE id = ?3 AND deleted_at IS NULL AND sticky_color IS NOT ?1",
            params![color, now_string(), task_id],
        )?;
        if changed > 0 {
            self.mark_pending(&conn, "tasks", task_id)?;
        }
        Ok(changed > 0)
    }

    /// 保存便签正文。不改打开状态（v2.2.6）：便签关闭时最后一次保存可能晚于关闭到达，
    /// 便签页清空已关闭便签的内容也不应把它记为打开。
    pub fn save_sticky_note_content(&self, task_id: &str, content: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE tasks
             SET sticky_content = ?, updated_at = ?
             WHERE id = ?",
            params![content, now, task_id],
        )?;
        self.mark_pending(&conn, "tasks", task_id)?;
        Ok(())
    }

    pub fn update_sticky_note_title(&self, task_id: &str, title: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let resolved_title = if title.trim().is_empty() {
            "便签".to_string()
        } else {
            title.trim().to_string()
        };
        conn.execute(
            "UPDATE tasks
             SET description = ?,
                 sticky_content = CASE
                     WHEN TRIM(COALESCE(sticky_content, '')) = '' THEN ?
                     ELSE sticky_content
                 END,
                 updated_at = ?
             WHERE id = ?",
            params![resolved_title, resolved_title, now, task_id],
        )?;
        self.mark_pending(&conn, "tasks", task_id)?;
        Ok(())
    }

    pub fn move_sticky_note(&self, task_id: &str, x: f64, y: f64) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let changed = conn.execute(
            "UPDATE tasks
             SET sticky_pos_x = ?1, sticky_pos_y = ?2, sticky_is_open = 1, updated_at = ?3
             WHERE id = ?4
               AND (ABS(sticky_pos_x - ?1) >= 0.5 OR ABS(sticky_pos_y - ?2) >= 0.5 OR sticky_is_open != 1)",
            params![x, y, now, task_id],
        )?;
        if changed > 0 {
            self.mark_pending(&conn, "tasks", task_id)?;
        }
        Ok(())
    }

    pub fn resize_sticky_note(
        &self,
        task_id: &str,
        width: f64,
        height: f64,
    ) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        let changed = conn.execute(
            "UPDATE tasks
             SET sticky_width = ?1, sticky_height = ?2, sticky_is_open = 1, updated_at = ?3
             WHERE id = ?4
               AND (ABS(sticky_width - ?1) >= 0.5 OR ABS(sticky_height - ?2) >= 0.5 OR sticky_is_open != 1)",
            params![
                normalize_sticky_item_width(Some(width)),
                normalize_sticky_item_height(Some(height)),
                now,
                task_id
            ],
        )?;
        if changed > 0 {
            self.mark_pending(&conn, "tasks", task_id)?;
        }
        Ok(())
    }

    pub fn set_sticky_note_pinned(&self, task_id: &str, pinned: bool) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE tasks
             SET sticky_is_pinned = ?, sticky_is_open = 1, updated_at = ?
             WHERE id = ?",
            params![if pinned { 1 } else { 0 }, now, task_id],
        )?;
        self.mark_pending(&conn, "tasks", task_id)?;
        Ok(())
    }

    pub fn get_sticky_note_pinned(&self, task_id: &str) -> Result<bool, AppError> {
        let conn = self.get_conn()?;
        let mut stmt = conn.prepare(
            "SELECT sticky_is_pinned
             FROM tasks
             WHERE id = ?",
        )?;
        let pinned = stmt
            .query_row([task_id], |row| row.get::<_, Option<i64>>(0))
            .optional()?
            .flatten()
            .unwrap_or(0);
        Ok(pinned == 1)
    }

    pub fn close_sticky_note(&self, task_id: &str) -> Result<(), AppError> {
        let conn = self.get_conn()?;
        let now = now_string();
        conn.execute(
            "UPDATE tasks SET sticky_is_open = 0, updated_at = ? WHERE id = ?",
            params![now, task_id],
        )?;
        self.mark_pending(&conn, "tasks", task_id)?;
        Ok(())
    }
}

pub(super) fn sticky_note_from_task_row(
    row: &rusqlite::Row<'_>,
) -> Result<StickyNote, rusqlite::Error> {
    Ok(StickyNote {
        task_id: row.get(0)?,
        title: row
            .get::<_, Option<String>>(1)?
            .unwrap_or_else(|| "便签".to_string()),
        note_type: "TASK".to_string(),
        content: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
        pos_x: row
            .get::<_, Option<f64>>(3)?
            .unwrap_or(STICKY_NOTE_DEFAULT_POS_X),
        pos_y: row
            .get::<_, Option<f64>>(4)?
            .unwrap_or(STICKY_NOTE_DEFAULT_POS_Y),
        width: normalize_sticky_item_width(row.get(5)?),
        height: normalize_sticky_item_height(row.get(6)?),
        is_open: row.get::<_, i64>(7)? == 1,
        is_pinned: row.get::<_, Option<i64>>(8)?.unwrap_or(0) == 1,
        created_at: row.get(9)?,
        updated_at: row.get::<_, Option<String>>(10)?.unwrap_or_else(now_string),
        reminder_time: row.get(11)?,
        color: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
        due_at: row.get(13)?,
        is_note: row.get::<_, Option<i64>>(14)?.unwrap_or(0) != 0,
        priority: normalize_priority(row.get::<_, Option<i64>>(15)?.unwrap_or(0)),
        urgent: row.get::<_, Option<i64>>(16)?.unwrap_or(0) != 0,
    })
}
