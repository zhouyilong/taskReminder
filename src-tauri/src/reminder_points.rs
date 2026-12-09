//! 待办的多次提醒（v3.2.0）：截止时间前的多个提醒点。
//!
//! `reminder_offsets` 记录各提醒点相对截止时间提前的分钟数；`reminder_time` 是“下一个待触发的提醒点”
//! （游标），与循环提醒的 `next_trigger` 同一思路。旧版本客户端只认 `reminder_time`，照常提醒一次。
//!
//! - 截止时间或提醒点变化时，游标取第一个还没到的提醒点（[`cursor_for`]）；
//! - 提醒弹出后，游标推进到下一个还没到的提醒点（[`next_point_after`]）；
//! - 稍后提醒、托盘推迟不越过下一个提醒点（[`cap_postpone`]）。

use chrono::{Duration, NaiveDateTime};

use crate::models::{normalize_reminder_offsets, Task};
use crate::time;

/// 截止时间与提醒点对应的全部提醒时间，按先后；没有截止时间或不是多次提醒时为空。
pub fn points_of(due_at: Option<&str>, offsets: Option<&[i64]>) -> Vec<NaiveDateTime> {
    let Some(due) = due_at.and_then(time::parse_datetime_any) else {
        return Vec::new();
    };
    let Some(offsets) = offsets.and_then(normalize_reminder_offsets) else {
        return Vec::new();
    };
    // 提前量从大到小，对应的时间从早到晚。
    offsets
        .iter()
        .map(|minutes| due - Duration::minutes(*minutes))
        .collect()
}

/// 待办的全部提醒点。
pub fn points(task: &Task) -> Vec<NaiveDateTime> {
    points_of(task.due_at.as_deref(), task.reminder_offsets.as_deref())
}

pub fn is_multi(task: &Task) -> bool {
    !points(task).is_empty()
}

/// 晚于 `after` 的第一个提醒点。
pub fn next_point_after(task: &Task, after: NaiveDateTime) -> Option<NaiveDateTime> {
    points(task).into_iter().find(|point| *point > after)
}

/// 截止时间或提醒点变化后的游标：第一个还没到的提醒点；都已过去时取最后一个
/// （与设置了过去的提醒时间一致，由巡检按“错过的提醒”补发一次）。不是多次提醒时为 None。
pub fn cursor_for(task: &Task, now: NaiveDateTime) -> Option<NaiveDateTime> {
    let points = points(task);
    points
        .iter()
        .copied()
        .find(|point| *point > now)
        .or_else(|| points.last().copied())
}

/// 推迟提醒（稍后提醒、托盘推迟）的目标：多次提醒时不越过下一个提醒点，避免把它跳过。
pub fn cap_postpone(task: &Task, target: NaiveDateTime, now: NaiveDateTime) -> NaiveDateTime {
    match next_point_after(task, now) {
        Some(next) if next < target => next,
        _ => target,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{TaskStatus, TaskType};

    fn dt(value: &str) -> NaiveDateTime {
        time::parse_datetime_any(value).unwrap()
    }

    fn task(due: Option<&str>, offsets: Option<Vec<i64>>) -> Task {
        Task {
            id: "t".to_string(),
            description: "开会".to_string(),
            sticky_content: None,
            task_type: TaskType::OneTime,
            status: TaskStatus::Pending,
            created_at: "2026-12-01T00:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: None,
            deleted_at: None,
            tags: Vec::new(),
            priority: 0,
            due_at: due.map(str::to_string),
            sticky_color: String::new(),
            sort_order: None,
            project: String::new(),
            urgent: false,
            reminder_offsets: offsets,
            is_note: Default::default(),
        }
    }

    #[test]
    fn points_follow_due_and_offsets() {
        let t = task(Some("2026-12-10T15:00:00"), Some(vec![60, 1440, 0]));
        assert_eq!(
            points(&t),
            [
                dt("2026-12-09T15:00:00"),
                dt("2026-12-10T14:00:00"),
                dt("2026-12-10T15:00:00")
            ]
        );
        assert!(is_multi(&t));
        assert!(points(&task(None, Some(vec![60, 0]))).is_empty());
        assert!(points(&task(Some("2026-12-10T15:00:00"), Some(vec![60]))).is_empty());
        assert!(!is_multi(&task(Some("2026-12-10T15:00:00"), None)));
    }

    #[test]
    fn cursor_and_advance() {
        let t = task(Some("2026-12-10T15:00:00"), Some(vec![1440, 60, 0]));
        assert_eq!(
            cursor_for(&t, dt("2026-12-01T00:00:00")),
            Some(dt("2026-12-09T15:00:00"))
        );
        // 已过第一个提醒点：从下一个开始。
        assert_eq!(
            cursor_for(&t, dt("2026-12-10T09:00:00")),
            Some(dt("2026-12-10T14:00:00"))
        );
        // 全部过去：取最后一个，由巡检补发。
        assert_eq!(
            cursor_for(&t, dt("2026-12-11T00:00:00")),
            Some(dt("2026-12-10T15:00:00"))
        );
        // 离线错过前两个：只推进到将来的那个。
        assert_eq!(
            next_point_after(&t, dt("2026-12-10T14:30:00")),
            Some(dt("2026-12-10T15:00:00"))
        );
        assert_eq!(next_point_after(&t, dt("2026-12-10T15:00:00")), None);
        assert_eq!(
            cursor_for(&task(None, None), dt("2026-12-01T00:00:00")),
            None
        );
    }

    #[test]
    fn postpone_never_skips_the_next_point() {
        let t = task(Some("2026-12-10T15:00:00"), Some(vec![60, 0]));
        let now = dt("2026-12-10T14:00:00");
        assert_eq!(
            cap_postpone(&t, dt("2026-12-10T16:00:00"), now),
            dt("2026-12-10T15:00:00")
        );
        assert_eq!(
            cap_postpone(&t, dt("2026-12-10T14:10:00"), now),
            dt("2026-12-10T14:10:00")
        );
        let single = task(Some("2026-12-10T15:00:00"), None);
        assert_eq!(
            cap_postpone(&single, dt("2026-12-10T16:00:00"), now),
            dt("2026-12-10T16:00:00")
        );
    }
}
