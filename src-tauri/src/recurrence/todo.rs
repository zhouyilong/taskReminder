//! 循环提醒到点生成便签待办（v3.2.8）：待办 ID 与截止时间的纯函数。

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::models::{RecurringTask, RepeatOptions};

/// 生成的待办默认截止钟点，与便签集合输入框的默认截止时间（前端 `DEFAULT_TODO_DUE_*`）一致。
pub const TODO_DUE_HOUR: u32 = 17;
pub const TODO_DUE_MINUTE: u32 = 30;

/// 命名空间前缀：改了会让已生成的待办在新版本里重复生成，不要修改。
const TODO_ID_NAMESPACE: &str = "taskreminder:recurring-todo:v1";

/// 是否勾选了“到点生成便签待办”且本模式支持。
pub fn is_todo_on_trigger(task: &RecurringTask) -> bool {
    task.repeat_mode.supports_todo_on_trigger()
        && task
            .repeat_options
            .as_ref()
            .is_some_and(|options| options.get_bool(RepeatOptions::TODO_ON_TRIGGER))
}

/// 某条循环提醒某一天生成的待办 ID：由“循环提醒 ID + 日期”确定（SHA-256 截取 16 字节，
/// 按 RFC 9562 标成 v8 UUID）。多台设备同时触发会得到同一行，经 LWW 合并为一条；
/// 一条循环提醒一天最多一条，用户删掉后墓碑仍在，不会再生成。
pub fn recurring_todo_id(recurring_id: &str, date: NaiveDate) -> String {
    let mut hasher = Sha256::new();
    hasher.update(TODO_ID_NAMESPACE.as_bytes());
    hasher.update(b"\n");
    hasher.update(recurring_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(date.format("%Y-%m-%d").to_string().as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

/// 生成的待办的截止时间：这一次触发早于当天 17:30 时为当天 17:30，否则为次日 17:30。
pub fn recurring_todo_due(occurrence: NaiveDateTime) -> NaiveDateTime {
    let time = NaiveTime::from_hms_opt(TODO_DUE_HOUR, TODO_DUE_MINUTE, 0).unwrap_or_default();
    let due = NaiveDateTime::new(occurrence.date(), time);
    if occurrence < due {
        due
    } else {
        due + Duration::days(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::RepeatMode;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    #[test]
    fn todo_id_is_stable_per_day() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let id = recurring_todo_id("rt-1", day);
        assert_eq!(id, recurring_todo_id("rt-1", day));
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "8");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(id, recurring_todo_id("rt-1", day.succ_opt().unwrap()));
        assert_ne!(id, recurring_todo_id("rt-2", day));
        assert!(Uuid::parse_str(&id).is_ok());
    }

    #[test]
    fn todo_due_is_today_or_tomorrow_1730() {
        assert_eq!(
            recurring_todo_due(at("2026-12-11 09:00:00")),
            at("2026-12-11 17:30:00")
        );
        assert_eq!(
            recurring_todo_due(at("2026-12-11 17:29:59")),
            at("2026-12-11 17:30:00")
        );
        assert_eq!(
            recurring_todo_due(at("2026-12-11 17:30:00")),
            at("2026-12-12 17:30:00")
        );
        assert_eq!(
            recurring_todo_due(at("2026-12-31 23:59:00")),
            at("2027-01-01 17:30:00")
        );
    }

    #[test]
    fn interval_mode_never_generates() {
        let mut options = RepeatOptions::default();
        options.set_bool(RepeatOptions::TODO_ON_TRIGGER, true);
        let mut task = crate::recurrence::tests::task(RepeatMode::Daily);
        task.repeat_options = Some(options);
        assert!(is_todo_on_trigger(&task));
        task.repeat_mode = RepeatMode::IntervalRange;
        assert!(!is_todo_on_trigger(&task));
    }
}
