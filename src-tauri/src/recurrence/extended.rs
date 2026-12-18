//! v3.2.0 新增的重复规则：每年（公历 / 农历）、每隔 N 周、每隔 N 个月。
//!
//! 日、时间、周几沿用 `schedule_day` / `schedule_time` / `schedule_weekdays`，
//! 月份、间隔、锚点与闰月选项在 `repeat_options`（见 [`RepeatOptions`]）。
//! 日期超出当月天数时取月末，与“每月 31 号”一致：公历平年 2 月 29 日取 28 日，农历小月三十取廿九。

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime};
use task_reminder_core::lunar;

use super::{
    first_weekday, month_datetime, parse_time, weekday_bit, weekday_mask, WEEKDAY_MASK_ALL,
};
use crate::errors::AppError;
use crate::holidays;
use crate::kinds::RepeatMode;
use crate::models::{RecurringTask, RepeatOptions};
use crate::time;

pub const MIN_INTERVAL: u32 = 2;
pub const MAX_WEEK_INTERVAL: u32 = 52;
pub const MAX_MONTH_INTERVAL: u32 = 12;

fn invalid(message: impl Into<String>) -> AppError {
    AppError::Invalid(message.into())
}

fn options_of(task: &RecurringTask) -> RepeatOptions {
    task.repeat_options.clone().unwrap_or_default()
}

/// 提前提醒（`advanceDays`，v3.2.0）最多可提前的天数；本模式不支持时为 None。
/// 提前天数要小于提醒周期，否则会早于上一次提醒：每月类最多 14 天（每月最后一个工作日遇长假
/// 两次间隔可能不足 28 天），每隔 N 周为 7N - 1 天，其余（每隔几个月、每年）最多 30 天。
pub(super) fn max_advance_days(task: &RecurringTask, options: &RepeatOptions) -> Option<u32> {
    match task.repeat_mode {
        RepeatMode::Monthly | RepeatMode::MonthlyLastDay | RepeatMode::MonthlyLastWorkday => {
            Some(14)
        }
        RepeatMode::EveryNWeeks => {
            let weeks = options
                .get_u32(RepeatOptions::INTERVAL)
                .unwrap_or(MIN_INTERVAL);
            Some((weeks * 7 - 1).min(MAX_ADVANCE_DAYS))
        }
        RepeatMode::EveryNMonths | RepeatMode::Yearly | RepeatMode::LunarYearly => {
            Some(MAX_ADVANCE_DAYS)
        }
        _ => None,
    }
}

pub const MAX_ADVANCE_DAYS: u32 = 30;

/// 写回附加参数：只保留本模式用到的规则键（其他未知键原样保留），为空时存 NULL。
/// 本模式支持提前提醒时一并校验并保留 `advanceDays`，不支持时删掉。
fn store_options(
    task: &mut RecurringTask,
    mut options: RepeatOptions,
    keep: &[&str],
) -> Result<(), AppError> {
    let mut keep = keep.to_vec();
    // 提前提醒避开非工作日（v3.2.22）：只认 true，设置了提前天数才保留。
    let advance_workday = options.get_bool(RepeatOptions::ADVANCE_WORKDAY);
    options.set_bool(RepeatOptions::ADVANCE_WORKDAY, advance_workday);
    if let Some(max) = max_advance_days(task, &options) {
        if options.0.contains_key(RepeatOptions::ADVANCE_DAYS) {
            options
                .get_u32(RepeatOptions::ADVANCE_DAYS)
                .filter(|days| (1..=max).contains(days))
                .ok_or_else(|| invalid(format!("提前天数需为 1 到 {} 天", max)))?;
            keep.push(RepeatOptions::ADVANCE_WORKDAY);
        }
        keep.push(RepeatOptions::ADVANCE_DAYS);
    }
    // 仅法定工作日（v3.2.3）：只认 true，支持的模式才保留。
    let workday_only = options.get_bool(RepeatOptions::WORKDAY_ONLY);
    options.set_bool(RepeatOptions::WORKDAY_ONLY, workday_only);
    if task.repeat_mode.supports_workday_only() {
        keep.push(RepeatOptions::WORKDAY_ONLY);
    }
    // 到点生成便签待办（v3.2.8）：同样只认 true；区间间隔模式不保留。
    let todo_on_trigger = options.get_bool(RepeatOptions::TODO_ON_TRIGGER);
    options.set_bool(RepeatOptions::TODO_ON_TRIGGER, todo_on_trigger);
    if task.repeat_mode.supports_todo_on_trigger() {
        keep.push(RepeatOptions::TODO_ON_TRIGGER);
    }
    // 休息时段（v3.2.19）：只有区间间隔模式保留。
    if task.repeat_mode == RepeatMode::IntervalRange {
        super::rest::normalize(&mut options)?;
        keep.push(RepeatOptions::REST_PERIODS);
    }
    options.retain_rule_keys(&keep);
    task.repeat_options = (!options.is_empty()).then_some(options);
    Ok(())
}

/// v3.2.0 之前的模式：删掉用不到的规则键（例如从“每年”改成“每天”），每月类保留提前提醒，
/// 支持的模式保留“仅法定工作日”，其他键原样保留。
pub(super) fn sanitize_legacy_options(task: &mut RecurringTask) -> Result<(), AppError> {
    let options = options_of(task);
    store_options(task, options, &[])
}

/// 周期提醒的提前提醒时间（v3.2.0）：下次触发往前推 `advanceDays` 天的同一时刻。
/// 勾选了“避开非工作日”（v3.2.22）时，那天不是法定工作日就继续往前挪到最近的工作日。
/// 已删除、暂停、已结束、不认识的模式、本模式不支持或没有设置时为 None。
pub fn advance_alert_time(task: &RecurringTask) -> Option<NaiveDateTime> {
    advance_alert_time_with(task, holidays::is_workday)
}

/// 是否勾选了“提前提醒避开非工作日”（v3.2.22）且设置了提前天数：节假日数据更新后要重新计时。
pub fn advance_avoids_holidays(task: &RecurringTask) -> bool {
    task.repeat_options.as_ref().is_some_and(|options| {
        options.get_bool(RepeatOptions::ADVANCE_WORKDAY)
            && options.get_u32(RepeatOptions::ADVANCE_DAYS).is_some()
    })
}

/// 同 [`advance_alert_time`]，工作日判定由调用方给出（单测用固定的日历）。
fn advance_alert_time_with(
    task: &RecurringTask,
    is_workday: impl Fn(NaiveDate) -> bool,
) -> Option<NaiveDateTime> {
    if task.deleted_at.is_some()
        || task.is_paused
        || !task.repeat_mode.is_known()
        || super::has_ended(task)
    {
        return None;
    }
    let options = task.repeat_options.as_ref()?;
    let max = max_advance_days(task, options)?;
    let days = options
        .get_u32(RepeatOptions::ADVANCE_DAYS)
        .filter(|days| (1..=max).contains(days))?;
    let next = time::parse_datetime_any(&task.next_trigger)?;
    let at = next - Duration::days(i64::from(days));
    if !options.get_bool(RepeatOptions::ADVANCE_WORKDAY) {
        return Some(at);
    }
    Some(shift_to_workday(at, days, max, is_workday))
}

/// 从 `at` 往前找最近的法定工作日（同一时刻）。总的提前天数不超过本模式的上限 `max`，
/// 以免早于上一次提醒；上限内找不到工作日（例如提前 14 天又遇长假）时仍用原来那天。
fn shift_to_workday(
    at: NaiveDateTime,
    days: u32,
    max: u32,
    is_workday: impl Fn(NaiveDate) -> bool,
) -> NaiveDateTime {
    (0..=max.saturating_sub(days))
        .map(|extra| at - Duration::days(i64::from(extra)))
        .find(|candidate| is_workday(candidate.date()))
        .unwrap_or(at)
}

fn require_time(task: &RecurringTask, mode_label: &str) -> Result<(), AppError> {
    if task.schedule_time.is_none() {
        return Err(invalid(format!("{}模式需要设置触发时间", mode_label)));
    }
    Ok(())
}

fn require_interval(options: &RepeatOptions, max: u32, unit: &str) -> Result<u32, AppError> {
    options
        .get_u32(RepeatOptions::INTERVAL)
        .filter(|value| (MIN_INTERVAL..=max).contains(value))
        .ok_or_else(|| invalid(format!("间隔需为 {} 到 {} {}", MIN_INTERVAL, max, unit)))
}

/// 公历月份的最多天数（按闰年算，2 月为 29 天）。
fn max_solar_day(month: u32) -> u32 {
    match month {
        2 => 29,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn clear_unused_fields(task: &mut RecurringTask) {
    task.start_time = None;
    task.end_time = None;
    task.cron_expression = None;
}

pub(super) fn sanitize_yearly(task: &mut RecurringTask) -> Result<(), AppError> {
    require_time(task, "每年")?;
    let options = options_of(task);
    let month = options
        .get_u32(RepeatOptions::MONTH)
        .filter(|month| (1..=12).contains(month))
        .ok_or_else(|| invalid("每年模式需要设置月份（1 到 12）"))?;
    let day = task
        .schedule_day
        .ok_or_else(|| invalid("每年模式需要设置几号"))?;
    if !(1..=i64::from(max_solar_day(month))).contains(&day) {
        return Err(invalid(format!("{} 月没有 {} 日", month, day)));
    }
    validate_since_year(&options)?;
    clear_unused_fields(task);
    task.schedule_weekday = None;
    task.schedule_weekdays = None;
    store_options(
        task,
        options,
        &[RepeatOptions::MONTH, RepeatOptions::SINCE_YEAR],
    )?;
    Ok(())
}

pub(super) fn sanitize_lunar_yearly(task: &mut RecurringTask) -> Result<(), AppError> {
    require_time(task, "农历每年")?;
    let mut options = options_of(task);
    options
        .get_u32(RepeatOptions::MONTH)
        .filter(|month| (1..=12).contains(month))
        .ok_or_else(|| invalid("农历每年模式需要设置月份（正月到腊月）"))?;
    let day = task
        .schedule_day
        .ok_or_else(|| invalid("农历每年模式需要设置日期"))?;
    if !(1..=30).contains(&day) {
        return Err(invalid("农历日期需在初一到三十之间"));
    }
    // 目标本身是闰月时，“闰月也提醒”没有意义。
    if options.get_bool(RepeatOptions::LEAP) {
        options.set_bool(RepeatOptions::INCLUDE_LEAP, false);
    }
    validate_since_year(&options)?;
    clear_unused_fields(task);
    task.schedule_weekday = None;
    task.schedule_weekdays = None;
    store_options(
        task,
        options,
        &[
            RepeatOptions::MONTH,
            RepeatOptions::LEAP,
            RepeatOptions::INCLUDE_LEAP,
            RepeatOptions::SINCE_YEAR,
        ],
    )?;
    Ok(())
}

/// 起始年份（可选）须为 1 到 9999 的整数。
fn validate_since_year(options: &RepeatOptions) -> Result<(), AppError> {
    if options.0.contains_key(RepeatOptions::SINCE_YEAR)
        && !options
            .get_u32(RepeatOptions::SINCE_YEAR)
            .is_some_and(|year| (1..=9999).contains(&year))
    {
        return Err(invalid("起始年份无效"));
    }
    Ok(())
}

/// 每年类提醒在某次触发时是第几周年（v3.2.0）：公历按年份、农历按农历年，减去起始年份。
/// 没有起始年份、不是每年类模式或不足一年时为 None。
pub fn anniversary(task: &RecurringTask, occurrence: NaiveDateTime) -> Option<u32> {
    let since = task
        .repeat_options
        .as_ref()?
        .get_u32(RepeatOptions::SINCE_YEAR)?;
    let year = match task.repeat_mode {
        RepeatMode::Yearly => occurrence.year(),
        RepeatMode::LunarYearly => lunar::solar_to_lunar(occurrence.date())?.year,
        _ => return None,
    };
    u32::try_from(year)
        .ok()
        .and_then(|year| year.checked_sub(since))
        .filter(|years| *years > 0)
}

/// 某天所在周的周一。
fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

fn week_anchor(options: &RepeatOptions) -> Option<NaiveDate> {
    options
        .get_str(RepeatOptions::ANCHOR)
        .and_then(time::parse_date)
        .map(monday_of)
}

pub(super) fn sanitize_every_n_weeks(task: &mut RecurringTask) -> Result<(), AppError> {
    require_time(task, "每隔几周")?;
    let mut options = options_of(task);
    require_interval(&options, MAX_WEEK_INTERVAL, "周")?;
    if let Some(mask) = task.schedule_weekdays {
        if mask & !WEEKDAY_MASK_ALL != 0 {
            return Err(invalid("每隔几周模式中的周几无效"));
        }
    }
    let mask = weekday_mask(task).ok_or_else(|| invalid("每隔几周模式需要至少选择一天"))?;
    // 锚点统一成所在周的周一；没有时从本周开始。
    let anchor = match options.get_str(RepeatOptions::ANCHOR) {
        None => monday_of(time::now().date()),
        Some(_) => week_anchor(&options).ok_or_else(|| invalid("起始周格式无效"))?,
    };
    options.set_str(RepeatOptions::ANCHOR, Some(time::format_date(&anchor)));
    task.schedule_weekdays = Some(mask);
    task.schedule_weekday = first_weekday(mask);
    task.schedule_day = None;
    clear_unused_fields(task);
    store_options(
        task,
        options,
        &[RepeatOptions::INTERVAL, RepeatOptions::ANCHOR],
    )?;
    Ok(())
}

/// `YYYY-MM` 形式的锚点月。
fn month_anchor(options: &RepeatOptions) -> Option<(i32, u32)> {
    let text = options.get_str(RepeatOptions::ANCHOR)?;
    let (year, month) = text.trim().split_once('-')?;
    let year: i32 = year.parse().ok()?;
    let month: u32 = month.parse().ok()?;
    ((1..=12).contains(&month) && (1900..=9999).contains(&year)).then_some((year, month))
}

pub(super) fn sanitize_every_n_months(task: &mut RecurringTask) -> Result<(), AppError> {
    require_time(task, "每隔几个月")?;
    let mut options = options_of(task);
    require_interval(&options, MAX_MONTH_INTERVAL, "个月")?;
    let day = task
        .schedule_day
        .ok_or_else(|| invalid("每隔几个月模式需要设置几号"))?;
    if !(1..=31).contains(&day) {
        return Err(invalid("几号必须在 1 到 31 之间"));
    }
    let (year, month) = match options.get_str(RepeatOptions::ANCHOR) {
        None => {
            let today = time::now().date();
            (today.year(), today.month())
        }
        Some(_) => month_anchor(&options).ok_or_else(|| invalid("起始月格式无效"))?,
    };
    options.set_str(
        RepeatOptions::ANCHOR,
        Some(format!("{:04}-{:02}", year, month)),
    );
    clear_unused_fields(task);
    task.schedule_weekday = None;
    task.schedule_weekdays = None;
    store_options(
        task,
        options,
        &[RepeatOptions::INTERVAL, RepeatOptions::ANCHOR],
    )?;
    Ok(())
}

fn schedule_clock(task: &RecurringTask) -> Result<chrono::NaiveTime, AppError> {
    parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| invalid("缺少触发时间"))?,
    )
}

fn schedule_day(task: &RecurringTask) -> Result<u32, AppError> {
    task.schedule_day
        .and_then(|day| u32::try_from(day).ok())
        .filter(|day| *day >= 1)
        .ok_or_else(|| invalid("缺少日期"))
}

pub(super) fn compute_yearly_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = schedule_clock(task)?;
    let day = schedule_day(task)?;
    let month = options_of(task)
        .get_u32(RepeatOptions::MONTH)
        .ok_or_else(|| invalid("每年模式缺少月份"))?;
    for year in base.year()..=base.year() + 1 {
        let candidate = month_datetime(year, month, day, time)?;
        if candidate > base {
            return Ok(candidate);
        }
    }
    Err(invalid("每年模式无法计算下次触发时间"))
}

/// 农历某月某日对应的公历日期；超出当月天数时取月末，当年没有该月（闰月）时为 None。
fn lunar_date(year: i32, month: u32, day: u32, is_leap: bool) -> Option<NaiveDate> {
    let days = lunar::month_days(year, month, is_leap)?;
    lunar::lunar_to_solar(year, month, day.min(days), is_leap)
}

/// 某个农历年里要提醒的日期（按先后）：常规月，或目标闰月（当年没有时用同名常规月），
/// 以及勾选“闰月也提醒”时的同名闰月。
fn lunar_occurrences(year: i32, month: u32, day: u32, options: &RepeatOptions) -> Vec<NaiveDate> {
    let has_leap = lunar::leap_month(year) == Some(month);
    let mut dates = Vec::with_capacity(2);
    if options.get_bool(RepeatOptions::LEAP) && has_leap {
        dates.extend(lunar_date(year, month, day, true));
    } else {
        dates.extend(lunar_date(year, month, day, false));
        if options.get_bool(RepeatOptions::INCLUDE_LEAP) && has_leap {
            dates.extend(lunar_date(year, month, day, true));
        }
    }
    dates
}

pub(super) fn compute_lunar_yearly_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = schedule_clock(task)?;
    let day = schedule_day(task)?;
    let options = options_of(task);
    let month = options
        .get_u32(RepeatOptions::MONTH)
        .ok_or_else(|| invalid("农历每年模式缺少月份"))?;
    // 公历年初的日期属于上一个农历年，从上一年开始找。
    let first_year = lunar::solar_to_lunar(base.date()).map_or(base.year(), |date| date.year) - 1;
    for year in first_year..=first_year + 3 {
        for date in lunar_occurrences(year, month, day, &options) {
            let candidate = NaiveDateTime::new(date, time);
            if candidate > base {
                return Ok(candidate);
            }
        }
    }
    Err(invalid(format!(
        "超出农历数据支持范围（{}–{} 年）",
        lunar::MIN_YEAR,
        lunar::MAX_YEAR
    )))
}

pub(super) fn compute_every_n_weeks_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = schedule_clock(task)?;
    let options = options_of(task);
    let interval = i64::from(
        options
            .get_u32(RepeatOptions::INTERVAL)
            .filter(|value| *value >= 1)
            .ok_or_else(|| invalid("每隔几周模式缺少间隔"))?,
    );
    let anchor = week_anchor(&options).ok_or_else(|| invalid("每隔几周模式缺少起始周"))?;
    let mask = weekday_mask(task).ok_or_else(|| invalid("每隔几周模式缺少周几"))?;
    let start = base.date().max(anchor);
    // 最多看一个完整周期再多一周，一定能找到下一个选中的日子。
    for offset in 0..(7 * interval + 7) {
        let date = start + Duration::days(offset);
        let weeks = (monday_of(date) - anchor).num_days() / 7;
        let weekday = i64::from(date.weekday().number_from_monday());
        let candidate = NaiveDateTime::new(date, time);
        if weeks % interval == 0 && mask & weekday_bit(weekday) != 0 && candidate > base {
            return Ok(candidate);
        }
    }
    Err(invalid("每隔几周模式无法计算下次触发时间"))
}

pub(super) fn compute_every_n_months_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = schedule_clock(task)?;
    let day = schedule_day(task)?;
    let options = options_of(task);
    let interval = i64::from(
        options
            .get_u32(RepeatOptions::INTERVAL)
            .filter(|value| *value >= 1)
            .ok_or_else(|| invalid("每隔几个月模式缺少间隔"))?,
    );
    let (anchor_year, anchor_month) =
        month_anchor(&options).ok_or_else(|| invalid("每隔几个月模式缺少起始月"))?;
    let anchor_index = i64::from(anchor_year) * 12 + i64::from(anchor_month) - 1;
    let base_index = i64::from(base.year()) * 12 + i64::from(base.month()) - 1;
    let first = base_index.max(anchor_index);
    // 当前合格月份的这一天已过时，下一个合格月份在一个周期之后。
    for index in first..=first + 2 * interval {
        if (index - anchor_index) % interval == 0 {
            let year = i32::try_from(index.div_euclid(12)).map_err(|_| invalid("年份超出范围"))?;
            let month = (index.rem_euclid(12) + 1) as u32;
            let candidate = month_datetime(year, month, day, time)?;
            if candidate > base {
                return Ok(candidate);
            }
        }
    }
    Err(invalid("每隔几个月模式无法计算下次触发时间"))
}

#[cfg(test)]
mod tests {
    use super::super::{compute_next_trigger, sanitize_recurring_task, upcoming_triggers};
    use super::*;
    use crate::kinds::{RepeatMode, TaskStatus, TaskType};

    fn dt(value: &str) -> NaiveDateTime {
        time::parse_datetime_any(value).unwrap()
    }

    fn task(mode: RepeatMode, day: Option<i64>, options: serde_json::Value) -> RecurringTask {
        RecurringTask {
            id: "t".to_string(),
            description: "test".to_string(),
            task_type: TaskType::Recurring,
            status: TaskStatus::Pending,
            created_at: "2026-01-01T00:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: None,
            deleted_at: None,
            interval_minutes: 60,
            last_triggered: None,
            next_trigger: String::new(),
            is_paused: false,
            start_time: Some("08:00".to_string()),
            end_time: None,
            repeat_mode: mode,
            schedule_time: Some("09:00".to_string()),
            schedule_weekday: None,
            schedule_weekdays: None,
            schedule_day: day,
            cron_expression: None,
            tags: Vec::new(),
            ends_on: None,
            remaining_count: None,
            temp_trigger: None,
            temp_replaces: None,
            repeat_options: serde_json::from_value(options).unwrap(),
        }
    }

    fn next(task: &RecurringTask, base: &str) -> String {
        compute_next_trigger(task, Some(dt(base))).unwrap()
    }

    fn series(task: &RecurringTask, from: &str, count: usize) -> Vec<String> {
        let mut current = dt(from);
        (0..count)
            .map(|_| {
                let value = next(task, &time::format_datetime(&current));
                current = dt(&value);
                value[..10].to_string()
            })
            .collect()
    }

    #[test]
    fn yearly_follows_month_and_day_and_clamps_feb_29() {
        let t = task(
            RepeatMode::Yearly,
            Some(15),
            serde_json::json!({ "month": 3 }),
        );
        assert_eq!(next(&t, "2026-03-15T08:59:00"), "2026-03-15T09:00:00");
        assert_eq!(next(&t, "2026-03-15T09:00:00"), "2027-03-15T09:00:00");
        assert_eq!(next(&t, "2026-12-31T23:00:00"), "2027-03-15T09:00:00");

        let leap_day = task(
            RepeatMode::Yearly,
            Some(29),
            serde_json::json!({ "month": 2 }),
        );
        assert_eq!(
            series(&leap_day, "2027-01-01T00:00:00", 3),
            ["2027-02-28", "2028-02-29", "2029-02-28"]
        );
    }

    #[test]
    fn yearly_validation() {
        let mut t = task(
            RepeatMode::Yearly,
            Some(31),
            serde_json::json!({ "month": 4 }),
        );
        assert!(sanitize_recurring_task(&mut t).is_err(), "4 月没有 31 日");
        let mut t = task(
            RepeatMode::Yearly,
            Some(29),
            serde_json::json!({ "month": 2 }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.start_time, None);
        let mut t = task(RepeatMode::Yearly, Some(1), serde_json::json!({}));
        assert!(sanitize_recurring_task(&mut t).is_err(), "缺少月份");
    }

    #[test]
    fn lunar_yearly_regular_month_and_lunar_new_year_boundary() {
        // 农历八月十五（中秋）。
        let t = task(
            RepeatMode::LunarYearly,
            Some(15),
            serde_json::json!({ "month": 8 }),
        );
        assert_eq!(
            series(&t, "2025-01-01T00:00:00", 3),
            ["2025-10-06", "2026-09-25", "2027-09-15"]
        );
        // 正月初一：公历年初仍属上一农历年，要找到当年的春节。
        let spring = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 1 }),
        );
        assert_eq!(next(&spring, "2026-01-10T00:00:00"), "2026-02-17T09:00:00");
        assert_eq!(next(&spring, "2026-02-17T09:00:00"), "2027-02-06T09:00:00");
    }

    #[test]
    fn lunar_yearly_small_month_and_leap_options() {
        // 腊月三十：小月取廿九（除夕）。2025 年腊月为小月。
        let eve = task(
            RepeatMode::LunarYearly,
            Some(30),
            serde_json::json!({ "month": 12 }),
        );
        assert_eq!(next(&eve, "2026-01-01T00:00:00"), "2026-02-16T09:00:00");

        // 2025 年闰六月：默认只在常规六月提醒。
        let june = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 6 }),
        );
        assert_eq!(next(&june, "2025-06-26T00:00:00"), "2026-07-14T09:00:00");
        let both = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 6, "includeLeap": true }),
        );
        assert_eq!(
            series(&both, "2025-06-01T00:00:00", 3),
            ["2025-06-25", "2025-07-25", "2026-07-14"]
        );
        // 目标为闰六月：有闰六月的年份在闰月，其他年份在常规六月。
        let leap = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 6, "leap": true }),
        );
        assert_eq!(
            series(&leap, "2025-01-01T00:00:00", 2),
            ["2025-07-25", "2026-07-14"]
        );
    }

    #[test]
    fn lunar_yearly_validation_and_range() {
        let mut t = task(
            RepeatMode::LunarYearly,
            Some(31),
            serde_json::json!({ "month": 1 }),
        );
        assert!(sanitize_recurring_task(&mut t).is_err());
        let mut t = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 6, "leap": true, "includeLeap": true }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        assert!(!t
            .repeat_options
            .as_ref()
            .unwrap()
            .get_bool(RepeatOptions::INCLUDE_LEAP));
        let t = task(
            RepeatMode::LunarYearly,
            Some(1),
            serde_json::json!({ "month": 1 }),
        );
        assert!(compute_next_trigger(&t, Some(dt("2101-03-01T00:00:00"))).is_err());
    }

    #[test]
    fn every_n_weeks_skips_off_weeks() {
        // 2026-12-07 是周一；每 2 周的周一、周四。
        let mut t = task(
            RepeatMode::EveryNWeeks,
            None,
            serde_json::json!({ "interval": 2, "anchor": "2026-12-09" }),
        );
        t.schedule_weekdays = Some(weekday_bit(1) | weekday_bit(4));
        sanitize_recurring_task(&mut t).unwrap();
        let options = t.repeat_options.clone().unwrap();
        assert_eq!(options.get_str(RepeatOptions::ANCHOR), Some("2026-12-07"));
        assert_eq!(t.schedule_weekday, Some(1));
        assert_eq!(
            series(&t, "2026-12-01T00:00:00", 5),
            [
                "2026-12-07",
                "2026-12-10",
                "2026-12-21",
                "2026-12-24",
                "2027-01-04"
            ]
        );
    }

    #[test]
    fn every_n_weeks_validation() {
        let mut t = task(
            RepeatMode::EveryNWeeks,
            None,
            serde_json::json!({ "interval": 1, "anchor": "2026-12-07" }),
        );
        t.schedule_weekdays = Some(1);
        assert!(
            sanitize_recurring_task(&mut t).is_err(),
            "间隔 1 周应使用每周模式"
        );
        let mut t = task(
            RepeatMode::EveryNWeeks,
            None,
            serde_json::json!({ "interval": 2, "anchor": "2026-12-07" }),
        );
        assert!(sanitize_recurring_task(&mut t).is_err(), "未选周几");
    }

    #[test]
    fn every_n_months_quarterly_and_month_end() {
        let t = task(
            RepeatMode::EveryNMonths,
            Some(15),
            serde_json::json!({ "interval": 3, "anchor": "2026-01" }),
        );
        assert_eq!(
            series(&t, "2026-02-01T00:00:00", 4),
            ["2026-04-15", "2026-07-15", "2026-10-15", "2027-01-15"]
        );
        // 锚点在将来：从锚点月开始。
        assert_eq!(next(&t, "2025-06-01T00:00:00"), "2026-01-15T09:00:00");

        let end = task(
            RepeatMode::EveryNMonths,
            Some(31),
            serde_json::json!({ "interval": 2, "anchor": "2026-12" }),
        );
        assert_eq!(
            series(&end, "2026-12-01T00:00:00", 3),
            ["2026-12-31", "2027-02-28", "2027-04-30"]
        );
    }

    #[test]
    fn sanitize_keeps_unknown_keys_and_drops_other_rule_keys() {
        let mut t = task(
            RepeatMode::EveryNMonths,
            Some(1),
            serde_json::json!({ "interval": 6, "month": 3, "advanceDays": 3 }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        let options = serde_json::to_value(t.repeat_options.as_ref().unwrap()).unwrap();
        assert_eq!(options["interval"], 6);
        assert_eq!(options["advanceDays"], 3);
        assert!(options.get("month").is_none());
        assert!(options["anchor"].is_string(), "缺省时补上起始月");

        // 改回不支持提前提醒的旧模式：规则键清掉，只剩不认识的键；全空时为 None。
        let mut daily = t.clone();
        daily.repeat_mode = RepeatMode::Daily;
        daily
            .repeat_options
            .as_mut()
            .unwrap()
            .0
            .insert("future".to_string(), true.into());
        sanitize_recurring_task(&mut daily).unwrap();
        assert_eq!(
            serde_json::to_value(daily.repeat_options.unwrap()).unwrap(),
            serde_json::json!({ "future": true })
        );
        let mut plain = task(RepeatMode::Daily, None, serde_json::json!({ "month": 1 }));
        sanitize_recurring_task(&mut plain).unwrap();
        assert_eq!(plain.repeat_options, None);
    }

    #[test]
    fn advance_days_are_validated_per_mode() {
        // 每月：最多 14 天，旧模式也保留。
        let mut monthly = task(
            RepeatMode::Monthly,
            Some(10),
            serde_json::json!({ "advanceDays": 3 }),
        );
        sanitize_recurring_task(&mut monthly).unwrap();
        assert_eq!(
            monthly
                .repeat_options
                .as_ref()
                .unwrap()
                .get_u32(RepeatOptions::ADVANCE_DAYS),
            Some(3)
        );
        let mut too_far = task(
            RepeatMode::Monthly,
            Some(10),
            serde_json::json!({ "advanceDays": 30 }),
        );
        assert!(sanitize_recurring_task(&mut too_far).is_err());
        // 每 2 周：最多 13 天。
        let mut weeks = task(
            RepeatMode::EveryNWeeks,
            None,
            serde_json::json!({ "interval": 2, "anchor": "2026-12-07", "advanceDays": 14 }),
        );
        weeks.schedule_weekdays = Some(1);
        assert!(sanitize_recurring_task(&mut weeks).is_err());
        // 每年：最多 30 天。
        let mut yearly = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "advanceDays": 30 }),
        );
        sanitize_recurring_task(&mut yearly).unwrap();
        // 每天不支持：删掉。
        let mut daily = task(
            RepeatMode::Daily,
            None,
            serde_json::json!({ "advanceDays": 3 }),
        );
        sanitize_recurring_task(&mut daily).unwrap();
        assert_eq!(daily.repeat_options, None);
    }

    #[test]
    fn advance_alert_time_is_days_before_next_trigger() {
        let mut t = task(
            RepeatMode::LunarYearly,
            Some(15),
            serde_json::json!({ "month": 8, "advanceDays": 3 }),
        );
        t.next_trigger = "2027-09-15T20:00:00".to_string();
        assert_eq!(advance_alert_time(&t), Some(dt("2027-09-12T20:00:00")));
        t.is_paused = true;
        assert_eq!(advance_alert_time(&t), None, "暂停时不提前提醒");
        t.is_paused = false;
        t.remaining_count = Some(0);
        assert_eq!(advance_alert_time(&t), None, "已结束");
        let plain = task(
            RepeatMode::Yearly,
            Some(1),
            serde_json::json!({ "month": 1 }),
        );
        assert_eq!(advance_alert_time(&plain), None);
    }

    #[test]
    fn advance_alert_moves_back_to_a_workday() {
        // 每月 8 号 09:00，提前 1 天：2026-10-07 是国庆假期，往前直到 9 月 30 日（周三）。
        let mut t = task(
            RepeatMode::Monthly,
            Some(8),
            serde_json::json!({ "advanceDays": 1, "advanceWorkday": true }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        t.next_trigger = "2026-10-08T09:00:00".to_string();
        assert_eq!(advance_alert_time(&t), Some(dt("2026-09-30T09:00:00")));
        // 提前的那天本来就是工作日：不变。
        t.next_trigger = "2026-12-08T09:00:00".to_string();
        assert_eq!(advance_alert_time(&t), Some(dt("2026-12-07T09:00:00")));
        // 周一的提醒提前 1 天落在周日：挪到周五。
        let weekend = |date: NaiveDate| date.weekday().number_from_monday() <= 5;
        t.next_trigger = "2026-12-14T09:00:00".to_string();
        assert_eq!(
            advance_alert_time_with(&t, weekend),
            Some(dt("2026-12-11T09:00:00"))
        );
        // 不勾选：仍是周日。
        let mut plain = t.clone();
        plain
            .repeat_options
            .as_mut()
            .unwrap()
            .set_bool(RepeatOptions::ADVANCE_WORKDAY, false);
        assert_eq!(
            advance_alert_time_with(&plain, weekend),
            Some(dt("2026-12-13T09:00:00"))
        );
        // 总提前天数不超过本模式上限（每月 14 天）；上限内都不是工作日时用原来那天。
        let never = |_: NaiveDate| false;
        assert_eq!(
            advance_alert_time_with(&t, never),
            Some(dt("2026-12-13T09:00:00"))
        );
        let only_far = |date: NaiveDate| date == NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        assert_eq!(
            advance_alert_time_with(&t, only_far),
            Some(dt("2026-11-30T09:00:00")),
            "正好提前 14 天"
        );
        let too_far = |date: NaiveDate| date == NaiveDate::from_ymd_opt(2026, 11, 29).unwrap();
        assert_eq!(
            advance_alert_time_with(&t, too_far),
            Some(dt("2026-12-13T09:00:00"))
        );
    }

    #[test]
    fn advance_workday_is_kept_only_with_advance_days() {
        let mut t = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "advanceWorkday": true }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        assert!(t
            .repeat_options
            .as_ref()
            .is_none_or(|options| !options.0.contains_key(RepeatOptions::ADVANCE_WORKDAY)));
        let mut t = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "advanceDays": 3, "advanceWorkday": "yes" }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        assert!(!t
            .repeat_options
            .as_ref()
            .unwrap()
            .0
            .contains_key(RepeatOptions::ADVANCE_WORKDAY));
        let mut t = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "advanceDays": 3, "advanceWorkday": true }),
        );
        sanitize_recurring_task(&mut t).unwrap();
        assert!(t
            .repeat_options
            .as_ref()
            .unwrap()
            .get_bool(RepeatOptions::ADVANCE_WORKDAY));
        // 改成不支持提前提醒的模式：一并删掉。
        t.repeat_mode = RepeatMode::Daily;
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.repeat_options, None);
    }

    #[test]
    fn anniversaries_follow_solar_or_lunar_years() {
        let mut yearly = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "sinceYear": 2016 }),
        );
        sanitize_recurring_task(&mut yearly).unwrap();
        assert_eq!(anniversary(&yearly, dt("2026-12-08T09:00:00")), Some(10));
        assert_eq!(
            anniversary(&yearly, dt("2016-12-08T09:00:00")),
            None,
            "当年不算周年"
        );
        // 农历正月初一落在公历 2 月：按农历年算。腊月的日子落在次年公历 1 月时仍属上一农历年。
        let lunar = task(
            RepeatMode::LunarYearly,
            Some(23),
            serde_json::json!({ "month": 12, "sinceYear": 2000 }),
        );
        assert_eq!(anniversary(&lunar, dt("2027-01-30T09:00:00")), Some(26));
        let mut bad = task(
            RepeatMode::Yearly,
            Some(8),
            serde_json::json!({ "month": 12, "sinceYear": 0 }),
        );
        assert!(sanitize_recurring_task(&mut bad).is_err());
        let daily = task(
            RepeatMode::Daily,
            None,
            serde_json::json!({ "sinceYear": 2000 }),
        );
        assert_eq!(anniversary(&daily, dt("2026-12-08T09:00:00")), None);
    }

    #[test]
    fn upcoming_triggers_work_for_new_modes() {
        let mut t = task(
            RepeatMode::Yearly,
            Some(1),
            serde_json::json!({ "month": 1 }),
        );
        t.next_trigger = "2027-01-01T09:00:00".to_string();
        let times = upcoming_triggers(&t, dt("2029-12-31T00:00:00"), 10).unwrap();
        assert_eq!(
            times,
            [
                "2027-01-01T09:00:00",
                "2028-01-01T09:00:00",
                "2029-01-01T09:00:00"
            ]
        );
    }
}
