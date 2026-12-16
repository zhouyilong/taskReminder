//! 区间间隔提醒的休息时段（v3.2.19）：`repeatOptions.restPeriods`，如 `[{"start":"12:00","end":"14:00"}]`。
//!
//! 时段含开始、不含结束（12:00 不提醒，14:00 提醒）；开始晚于结束表示跨午夜。落在休息时段里的
//! 那一次推到休息结束时提醒，之后从那一刻起重新按间隔计时，与每天的开始时间规则一致。

use chrono::{NaiveDateTime, NaiveTime};
use serde_json::{json, Value};

use super::{compute_interval_next, midnight_time, minute_of_day, next_date, parse_time};
use crate::errors::AppError;
use crate::kinds::RepeatMode;
use crate::models::{RecurringTask, RepeatOptions};

/// 最多可以设置的休息时段数，前端 `recurring.ts` 的 `MAX_REST_PERIODS` 须一致。
pub const MAX_REST_PERIODS: usize = 6;

const ALL_RESTING: &str = "休息时段覆盖了全部提醒时间，请缩短休息时段";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct RestPeriod {
    start: NaiveTime,
    end: NaiveTime,
}

impl RestPeriod {
    fn contains(self, time: NaiveTime) -> bool {
        let (start, end) = (minute_of_day(self.start), minute_of_day(self.end));
        let minute = minute_of_day(time);
        if start < end {
            (start..end).contains(&minute)
        } else {
            minute >= start || minute < end
        }
    }

    /// `at`（在本时段内）之后休息结束的时刻；跨午夜且还没过零点时在第二天。
    fn end_after(self, at: NaiveDateTime) -> NaiveDateTime {
        let date = if self.start > self.end && minute_of_day(at.time()) >= minute_of_day(self.start)
        {
            next_date(at.date())
        } else {
            at.date()
        };
        NaiveDateTime::new(date, self.end)
    }
}

fn parse_periods(value: &Value) -> Result<Vec<RestPeriod>, AppError> {
    let invalid = || AppError::Invalid("休息时段格式无效".to_string());
    let items = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(items) => items,
        _ => return Err(invalid()),
    };
    let mut periods = Vec::with_capacity(items.len());
    for item in items {
        let clock = |key: &str| {
            item.get(key)
                .and_then(Value::as_str)
                .and_then(|text| parse_time(text.trim()).ok())
                .ok_or_else(invalid)
        };
        let period = RestPeriod {
            start: clock("start")?,
            end: clock("end")?,
        };
        if minute_of_day(period.start) == minute_of_day(period.end) {
            return Err(AppError::Invalid(
                "休息时段的开始和结束不能相同".to_string(),
            ));
        }
        periods.push(period);
    }
    periods.sort();
    periods.dedup();
    if periods.len() > MAX_REST_PERIODS {
        return Err(AppError::Invalid(format!(
            "休息时段最多 {} 段",
            MAX_REST_PERIODS
        )));
    }
    Ok(periods)
}

fn periods_of(task: &RecurringTask) -> Result<Vec<RestPeriod>, AppError> {
    match &task.repeat_options {
        Some(options) if task.repeat_mode == RepeatMode::IntervalRange => options
            .0
            .get(RepeatOptions::REST_PERIODS)
            .map_or_else(|| Ok(Vec::new()), parse_periods),
        _ => Ok(Vec::new()),
    }
}

/// 校验并统一格式（`HH:mm`、按开始时间排序、去重）；没有时段时删掉这个键。
pub(super) fn normalize(options: &mut RepeatOptions) -> Result<(), AppError> {
    let Some(value) = options.0.get(RepeatOptions::REST_PERIODS) else {
        return Ok(());
    };
    let periods = parse_periods(value)?;
    if periods.is_empty() {
        options.0.remove(RepeatOptions::REST_PERIODS);
        return Ok(());
    }
    let value = periods
        .iter()
        .map(|period| json!({ "start": clock_text(period.start), "end": clock_text(period.end) }))
        .collect::<Vec<_>>();
    options
        .0
        .insert(RepeatOptions::REST_PERIODS.to_string(), value.into());
    Ok(())
}

fn clock_text(time: NaiveTime) -> String {
    time.format("%H:%M").to_string()
}

/// 规则说明中的休息时段，如“12:00 - 14:00、18:00 - 19:00 不提醒”；没有时为 None。
pub fn describe_rest(task: &RecurringTask) -> Option<String> {
    let periods = periods_of(task).ok()?;
    (!periods.is_empty()).then(|| {
        let text = periods
            .iter()
            .map(|period| format!("{} - {}", clock_text(period.start), clock_text(period.end)))
            .collect::<Vec<_>>()
            .join("、");
        format!("{} 不提醒", text)
    })
}

/// 此刻是否在休息时段内。
pub(super) fn is_resting(task: &RecurringTask, time: NaiveTime) -> Result<bool, AppError> {
    Ok(periods_of(task)?.iter().any(|period| period.contains(time)))
}

/// 区间间隔的下一次：在 [`compute_interval_next`] 之上避开休息时段。
pub(super) fn compute_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let periods = periods_of(task)?;
    let rest_end = |at: NaiveDateTime| {
        periods
            .iter()
            .find(|period| period.contains(at.time()))
            .map(|period| period.end_after(at))
    };
    // 现在就在休息：休息结束时提醒，不再多等一个间隔。
    let mut next = match rest_end(base) {
        Some(end) => clamp_to_range(task, end)?,
        None => compute_interval_next(task, base)?,
    };
    // 每一步至少推到一个时段的结束或第二天的开始，两天之内还找不到就是全部被覆盖。
    for _ in 0..=3 * (periods.len() + 1) {
        match rest_end(next) {
            Some(end) => next = clamp_to_range(task, end)?,
            None => return Ok(next),
        }
    }
    Err(AppError::Invalid(ALL_RESTING.to_string()))
}

/// 不在每天的起止时间内时，推到当天或第二天的开始时间。
fn clamp_to_range(task: &RecurringTask, at: NaiveDateTime) -> Result<NaiveDateTime, AppError> {
    let start = task.start_time.as_deref().map(parse_time).transpose()?;
    let end = task.end_time.as_deref().map(parse_time).transpose()?;
    let minute = minute_of_day(at.time());
    if let Some(start) = start.filter(|start| minute < minute_of_day(*start)) {
        return Ok(NaiveDateTime::new(at.date(), start));
    }
    if end.is_some_and(|end| minute > minute_of_day(end)) {
        return Ok(NaiveDateTime::new(
            next_date(at.date()),
            start.unwrap_or_else(midnight_time),
        ));
    }
    Ok(at)
}

#[cfg(test)]
mod tests {
    use super::super::{
        compute_next_trigger, sanitize_recurring_task, should_trigger_now, upcoming_triggers,
    };
    use super::*;
    use crate::kinds::{TaskStatus, TaskType};
    use crate::time;

    fn dt(value: &str) -> NaiveDateTime {
        time::parse_datetime_any(value).unwrap()
    }

    fn task(minutes: i64, range: Option<(&str, &str)>, rest: Value) -> RecurringTask {
        RecurringTask {
            id: "t".to_string(),
            description: "喝水".to_string(),
            task_type: TaskType::Recurring,
            status: TaskStatus::Pending,
            created_at: "2026-12-01T00:00:00".to_string(),
            completed_at: None,
            interval_minutes: minutes,
            start_time: range.map(|(start, _)| start.to_string()),
            end_time: range.map(|(_, end)| end.to_string()),
            last_triggered: None,
            next_trigger: "2026-12-16T08:00:00".to_string(),
            is_paused: false,
            repeat_mode: RepeatMode::IntervalRange,
            schedule_time: None,
            schedule_weekday: None,
            schedule_weekdays: None,
            schedule_day: None,
            cron_expression: None,
            updated_at: None,
            deleted_at: None,
            tags: Vec::new(),
            ends_on: None,
            remaining_count: None,
            temp_trigger: None,
            temp_replaces: None,
            reminder_time: None,
            repeat_options: RepeatOptions::from_json(&json!({ "restPeriods": rest }).to_string()),
        }
    }

    fn lunch() -> Value {
        json!([{ "start": "12:00", "end": "14:00" }])
    }

    fn next(task: &RecurringTask, base: &str) -> String {
        compute_next_trigger(task, Some(dt(base))).unwrap()
    }

    #[test]
    fn occurrences_inside_rest_move_to_its_end() {
        let task = task(60, Some(("08:00", "17:30")), lunch());
        assert_eq!(next(&task, "2026-12-16T10:00"), "2026-12-16T11:00:00");
        assert_eq!(next(&task, "2026-12-16T11:00"), "2026-12-16T14:00:00");
        assert_eq!(next(&task, "2026-12-16T14:00"), "2026-12-16T15:00:00");
        // 休息期间保存或改规则：休息结束就提醒。
        assert_eq!(next(&task, "2026-12-16T13:50"), "2026-12-16T14:00:00");
        // 一天的预估里没有 12 点与 13 点。
        let clocks: Vec<String> = upcoming_triggers(&task, dt("2026-12-16T23:59"), 20)
            .unwrap()
            .iter()
            .map(|at| at[11..16].to_string())
            .collect();
        assert_eq!(
            clocks,
            ["08:00", "09:00", "10:00", "11:00", "14:00", "15:00", "16:00", "17:00"]
        );
    }

    #[test]
    fn several_and_adjacent_periods_are_all_skipped() {
        let task = task(
            30,
            Some(("08:00", "20:00")),
            json!([
                { "start": "18:00", "end": "19:00" },
                { "start": "12:00", "end": "13:00" },
                { "start": "13:00", "end": "14:00" }
            ]),
        );
        assert_eq!(next(&task, "2026-12-16T11:30"), "2026-12-16T14:00:00");
        assert_eq!(next(&task, "2026-12-16T17:30"), "2026-12-16T19:00:00");
    }

    #[test]
    fn overnight_rest_and_rest_past_the_daily_end() {
        let overnight = task(90, None, json!([{ "start": "22:00", "end": "07:00" }]));
        assert_eq!(next(&overnight, "2026-12-16T21:00"), "2026-12-17T07:00:00");
        assert_eq!(next(&overnight, "2026-12-17T03:00"), "2026-12-17T07:00:00");
        let late = task(
            60,
            Some(("08:00", "17:30")),
            json!([{ "start": "17:00", "end": "19:00" }]),
        );
        assert_eq!(next(&late, "2026-12-16T16:00"), "2026-12-17T08:00:00");
    }

    #[test]
    fn workday_only_still_skips_weekends() {
        let mut task = task(60, Some(("08:00", "15:00")), lunch());
        if let Some(options) = task.repeat_options.as_mut() {
            options.set_bool(RepeatOptions::WORKDAY_ONLY, true);
        }
        // 2026-12-18 是周五，下一次在周一。
        assert_eq!(next(&task, "2026-12-18T15:00"), "2026-12-21T08:00:00");
        assert_eq!(next(&task, "2026-12-18T11:00"), "2026-12-18T14:00:00");
    }

    #[test]
    fn does_not_fire_while_resting() {
        let task = task(60, Some(("08:00", "17:30")), lunch());
        assert!(should_trigger_now(&task, dt("2026-12-16T11:59")).unwrap());
        assert!(!should_trigger_now(&task, dt("2026-12-16T12:00")).unwrap());
        assert!(!should_trigger_now(&task, dt("2026-12-16T13:59")).unwrap());
        assert!(should_trigger_now(&task, dt("2026-12-16T14:00")).unwrap());
    }

    #[test]
    fn rest_covering_everything_is_rejected() {
        for rest in [
            json!([{ "start": "08:00", "end": "18:00" }]),
            json!([{ "start": "00:00", "end": "12:00" }, { "start": "12:00", "end": "00:00" }]),
        ] {
            let task = task(60, Some(("08:00", "17:30")), rest);
            let error = compute_next_trigger(&task, Some(dt("2026-12-16T10:00"))).unwrap_err();
            assert!(error.to_string().contains("覆盖了全部"));
        }
    }

    #[test]
    fn options_are_validated_normalized_and_dropped_for_other_modes() {
        let mut valid = task(
            60,
            None,
            json!([{ "start": "18:00", "end": "19:00" }, { "start": "12:00:00", "end": "14:00" }]),
        );
        sanitize_recurring_task(&mut valid).unwrap();
        assert_eq!(
            valid.repeat_options.as_ref().unwrap().0["restPeriods"],
            json!([{ "start": "12:00", "end": "14:00" }, { "start": "18:00", "end": "19:00" }])
        );
        assert_eq!(
            describe_rest(&valid).unwrap(),
            "12:00 - 14:00、18:00 - 19:00 不提醒"
        );

        valid.repeat_mode = RepeatMode::Daily;
        valid.schedule_time = Some("09:00".to_string());
        sanitize_recurring_task(&mut valid).unwrap();
        assert!(valid.repeat_options.is_none());

        let mut empty = task(60, None, json!([]));
        sanitize_recurring_task(&mut empty).unwrap();
        assert!(empty.repeat_options.is_none());

        for rest in [
            json!("12:00"),
            json!([{ "start": "12:00" }]),
            json!([{ "start": "25:00", "end": "26:00" }]),
            json!([{ "start": "12:00", "end": "12:00" }]),
        ] {
            assert!(sanitize_recurring_task(&mut task(60, None, rest)).is_err());
        }
    }
}
