use std::str::FromStr;

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Timelike};
use cron::Schedule;

use crate::errors::AppError;
use crate::holidays;
use crate::kinds::RepeatMode;
use crate::models::{RecurringTask, RepeatOptions};
use crate::time;

mod extended;
mod rest;
mod todo;

pub use extended::{advance_alert_time, advance_avoids_holidays, anniversary};
pub use rest::describe_rest;
pub use todo::{is_todo_on_trigger, recurring_todo_due, recurring_todo_id};

/// 重复次数的上限（“共 N 次”）。
pub const MAX_REPEAT_COUNT: i64 = 9999;

/// 每周多天的位掩码：周一 = bit0 … 周日 = bit6。
pub const WEEKDAY_MASK_ALL: i64 = 0b111_1111;

/// 周几（1 = 周一 … 7 = 周日）对应的位。
pub fn weekday_bit(weekday: i64) -> i64 {
    1 << (weekday - 1)
}

/// 位掩码中最早的一天（1–7），用于兼容只认 `schedule_weekday` 的旧版本。
fn first_weekday(mask: i64) -> Option<i64> {
    (1..=7).find(|day| mask & weekday_bit(*day) != 0)
}

/// 读取任务的每周位掩码；旧数据只有 `schedule_weekday` 时由它换算。
pub fn weekday_mask(task: &RecurringTask) -> Option<i64> {
    match task.schedule_weekdays {
        Some(mask) if mask & WEEKDAY_MASK_ALL != 0 => Some(mask & WEEKDAY_MASK_ALL),
        _ => task
            .schedule_weekday
            .filter(|day| (1..=7).contains(day))
            .map(weekday_bit),
    }
}

/// 本版本不认识的循环模式（通常来自更新版本的设备）：不计算、不触发，也不改写。
fn unsupported_mode(mode: &str) -> AppError {
    AppError::Invalid(format!("此版本不支持的循环模式：{}，请升级应用", mode))
}

pub fn sanitize_recurring_task(task: &mut RecurringTask) -> Result<(), AppError> {
    // 不认识的模式原样保留：先报错返回，不清理任何字段（新版本的模式可能用到它们）。
    // 以前会回退成区间间隔并清掉其他字段，写回后经同步改坏新版本设备上的数据。
    if let RepeatMode::Unknown(mode) = &task.repeat_mode {
        return Err(unsupported_mode(mode));
    }
    task.description = task.description.trim().to_string();
    task.interval_minutes = task.interval_minutes.max(1);
    task.start_time = normalize_time_field(task.start_time.as_deref(), "开始时间")?;
    task.end_time = normalize_time_field(task.end_time.as_deref(), "结束时间")?;
    task.schedule_time = normalize_time_field(task.schedule_time.as_deref(), "触发时间")?;
    task.cron_expression = normalize_text(task.cron_expression.as_deref());
    task.ends_on = normalize_end_date(task.ends_on.as_deref())?;
    task.remaining_count = task
        .remaining_count
        .map(|count| count.clamp(0, MAX_REPEAT_COUNT));

    if let (Some(start), Some(end)) = (task.start_time.as_deref(), task.end_time.as_deref()) {
        if parse_time(start)? > parse_time(end)? {
            return Err(AppError::Invalid(
                "间隔模式中开始时间不能晚于结束时间".to_string(),
            ));
        }
    }

    match &task.repeat_mode {
        RepeatMode::IntervalRange => {
            task.schedule_time = None;
            task.schedule_weekday = None;
            task.schedule_weekdays = None;
            task.schedule_day = None;
            task.cron_expression = None;
        }
        RepeatMode::Daily => {
            if task.schedule_time.is_none() {
                return Err(AppError::Invalid("每日模式需要设置触发时间".to_string()));
            }
            task.start_time = None;
            task.end_time = None;
            task.schedule_weekday = None;
            task.schedule_weekdays = None;
            task.schedule_day = None;
            task.cron_expression = None;
        }
        RepeatMode::Weekly => {
            if task.schedule_time.is_none() {
                return Err(AppError::Invalid("每周模式需要设置触发时间".to_string()));
            }
            if let Some(mask) = task.schedule_weekdays {
                if mask & !WEEKDAY_MASK_ALL != 0 {
                    return Err(AppError::Invalid("每周模式中的周几无效".to_string()));
                }
            }
            if let Some(weekday) = task.schedule_weekday {
                if !(1..=7).contains(&weekday) {
                    return Err(AppError::Invalid(
                        "每周模式中的周几必须在 1 到 7 之间".to_string(),
                    ));
                }
            }
            let mask = weekday_mask(task)
                .ok_or_else(|| AppError::Invalid("每周模式需要至少选择一天".to_string()))?;
            task.schedule_weekdays = Some(mask);
            task.schedule_weekday = first_weekday(mask);
            task.start_time = None;
            task.end_time = None;
            task.schedule_day = None;
            task.cron_expression = None;
        }
        RepeatMode::Monthly => {
            if task.schedule_time.is_none() {
                return Err(AppError::Invalid("每月模式需要设置触发时间".to_string()));
            }
            let day = task
                .schedule_day
                .ok_or_else(|| AppError::Invalid("每月模式需要设置几号".to_string()))?;
            if !(1..=31).contains(&day) {
                return Err(AppError::Invalid(
                    "每月模式中的几号必须在 1 到 31 之间".to_string(),
                ));
            }
            task.start_time = None;
            task.end_time = None;
            task.schedule_weekday = None;
            task.schedule_weekdays = None;
            task.cron_expression = None;
        }
        RepeatMode::Workday | RepeatMode::MonthlyLastDay | RepeatMode::MonthlyLastWorkday => {
            if task.schedule_time.is_none() {
                return Err(AppError::Invalid(format!(
                    "{}模式需要设置触发时间",
                    match task.repeat_mode {
                        RepeatMode::Workday => "工作日",
                        RepeatMode::MonthlyLastDay => "每月最后一天",
                        _ => "每月最后一个工作日",
                    }
                )));
            }
            task.start_time = None;
            task.end_time = None;
            task.schedule_weekday = None;
            task.schedule_weekdays = None;
            task.schedule_day = None;
            task.cron_expression = None;
        }
        RepeatMode::Cron => {
            let expr = task
                .cron_expression
                .as_deref()
                .ok_or_else(|| AppError::Invalid("Cron 模式需要表达式".to_string()))?;
            task.cron_expression = Some(sanitize_cron_expression(expr)?);
            task.start_time = None;
            task.end_time = None;
            task.schedule_time = None;
            task.schedule_weekday = None;
            task.schedule_weekdays = None;
            task.schedule_day = None;
        }
        RepeatMode::Yearly => extended::sanitize_yearly(task)?,
        RepeatMode::LunarYearly => extended::sanitize_lunar_yearly(task)?,
        RepeatMode::EveryNWeeks => extended::sanitize_every_n_weeks(task)?,
        RepeatMode::EveryNMonths => extended::sanitize_every_n_months(task)?,
        RepeatMode::Unknown(mode) => return Err(unsupported_mode(mode)),
    }
    // v3.2.0 之前的模式：清掉用不到的规则键，每月类保留提前提醒（其他键原样保留）。
    if !matches!(
        task.repeat_mode,
        RepeatMode::Yearly
            | RepeatMode::LunarYearly
            | RepeatMode::EveryNWeeks
            | RepeatMode::EveryNMonths
    ) {
        extended::sanitize_legacy_options(task)?;
    }
    Ok(())
}

pub fn compute_next_trigger(
    task: &RecurringTask,
    base: Option<NaiveDateTime>,
) -> Result<String, AppError> {
    let mut normalized = task.clone();
    sanitize_recurring_task(&mut normalized)?;

    let base = base.unwrap_or_else(time::now);
    let mut next = compute_by_mode(&normalized, base)?;
    if is_workday_only(&normalized) {
        // 仅法定工作日（v3.2.3）：落在非工作日的那一次跳过，从当天结束后继续找。
        let limit = base.date() + Duration::days(workday_search_days(&normalized.repeat_mode));
        while !holidays::is_workday(next.date()) {
            if next.date() > limit {
                return Err(AppError::Invalid(NO_WORKDAY_OCCURRENCE.to_string()));
            }
            let day_end = NaiveDateTime::new(next.date(), end_of_day());
            let candidate = compute_by_mode(&normalized, day_end.max(next))?;
            if candidate <= next {
                return Err(AppError::Invalid(NO_WORKDAY_OCCURRENCE.to_string()));
            }
            next = candidate;
        }
    }
    Ok(time::format_datetime(&next))
}

const NO_WORKDAY_OCCURRENCE: &str =
    "该规则在可预见的时间内都不会落在法定工作日，请取消“仅法定工作日生效”或修改规则";

/// 是否勾选了“仅法定工作日生效”且本模式支持（v3.2.3）。
pub fn is_workday_only(task: &RecurringTask) -> bool {
    task.repeat_mode.supports_workday_only()
        && task
            .repeat_options
            .as_ref()
            .is_some_and(|options| options.get_bool(RepeatOptions::WORKDAY_ONLY))
}

/// 找落在工作日的下一次时最多往后看多少天：每年类 30 年，其余 2 年。
fn workday_search_days(mode: &RepeatMode) -> i64 {
    match mode {
        RepeatMode::Yearly | RepeatMode::LunarYearly => 30 * 366,
        _ => 2 * 366,
    }
}

fn end_of_day() -> NaiveTime {
    NaiveTime::from_hms_opt(23, 59, 59).unwrap_or_default()
}

/// 按模式计算 `base` 之后的下一次（不考虑“仅法定工作日”）。
fn compute_by_mode(
    normalized: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    Ok(match &normalized.repeat_mode {
        RepeatMode::IntervalRange => rest::compute_next(normalized, base)?,
        RepeatMode::Daily => compute_daily_next(normalized, base)?,
        RepeatMode::Weekly => compute_weekly_next(normalized, base)?,
        RepeatMode::Monthly => compute_monthly_next(normalized, base)?,
        RepeatMode::Cron => compute_cron_next(normalized, base)?,
        RepeatMode::Workday => compute_workday_next(normalized, base)?,
        RepeatMode::MonthlyLastDay => compute_month_end_next(normalized, base, false)?,
        RepeatMode::MonthlyLastWorkday => compute_month_end_next(normalized, base, true)?,
        RepeatMode::Yearly => extended::compute_yearly_next(normalized, base)?,
        RepeatMode::LunarYearly => extended::compute_lunar_yearly_next(normalized, base)?,
        RepeatMode::EveryNWeeks => extended::compute_every_n_weeks_next(normalized, base)?,
        RepeatMode::EveryNMonths => extended::compute_every_n_months_next(normalized, base)?,
        RepeatMode::Unknown(mode) => return Err(unsupported_mode(mode)),
    })
}

/// 结束日期（含当天）；没有设置或无法解析时返回 None。
fn end_date(task: &RecurringTask) -> Option<NaiveDate> {
    task.ends_on.as_deref().and_then(time::parse_date)
}

/// 是否已到结束条件（v2.2）：剩余次数用完，或下次触发晚于结束日期当天。
pub fn has_ended(task: &RecurringTask) -> bool {
    if task.remaining_count.is_some_and(|count| count <= 0) {
        return true;
    }
    match (end_date(task), time::parse_datetime_any(&task.next_trigger)) {
        (Some(end), Some(next)) => next.date() > end,
        _ => false,
    }
}

/// 到达结束条件时写入暂停：不认识结束条件的旧版本也会因暂停而停止提醒。返回是否已结束。
pub fn apply_end_condition(task: &mut RecurringTask) -> bool {
    let ended = has_ended(task);
    if ended {
        task.is_paused = true;
    }
    ended
}

/// 触发一次之后推进：记下触发时间、扣减剩余次数、计算下次触发，下一次超出结束条件时
/// 写入暂停。返回是否已结束。
pub fn advance_after_trigger(
    task: &mut RecurringTask,
    now: NaiveDateTime,
) -> Result<bool, AppError> {
    task.last_triggered = Some(time::format_datetime(&now));
    task.remaining_count = task.remaining_count.map(|count| (count - 1).max(0));
    task.next_trigger = compute_next_trigger(task, Some(now))?;
    Ok(apply_end_condition(task))
}

/// 结束条件的说明，如“到 2026-12-31 为止”“还剩 3 次”；没有结束条件时返回 None。
pub fn describe_end(task: &RecurringTask) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(end) = end_date(task) {
        parts.push(format!("到 {} 为止", time::format_date(&end)));
    }
    if let Some(count) = task.remaining_count {
        parts.push(format!("还剩 {} 次", count.max(0)));
    }
    (!parts.is_empty()).then(|| parts.join("，"))
}

/// “跳过本次”：返回跳过即将到来的这一次之后的下一次触发时间。
///
/// 要跳过的是当前的 `next_trigger`（已过期还没触发的也算这一次）；按当前规则从
/// `max(next_trigger, now)` 往后推算。暂停或不认识模式的提醒不能跳过。
pub fn skipped_trigger(task: &RecurringTask, now: NaiveDateTime) -> Result<String, AppError> {
    if task.is_paused {
        return Err(AppError::Invalid("已暂停的循环提醒不需要跳过".to_string()));
    }
    let current = time::parse_datetime_any(&task.next_trigger).unwrap_or(now);
    let base = current.max(now);
    let next = compute_next_trigger(task, Some(base))?;
    match time::parse_datetime_any(&next) {
        Some(value) if value > current => Ok(next),
        _ => Err(AppError::Invalid("无法计算下一次提醒时间".to_string())),
    }
}

/// 推算替代目标时最多向后推算的次数（例如每分钟一次的区间提醒，推算一周以内足够）。
const TEMP_TARGET_MAX_STEPS: usize = 20_000;

/// 临时提醒（v2.2.4）替代的那一次常规提醒：从下次触发起逐个推算，取离临时提醒时间最近的一次
/// （距离相同取较早的一次）。提前（9:00 → 8:45）与推迟（9:00 → 9:30）都会选中当天 9:00。
/// 已暂停、已结束、不认识的模式，或推算不到任何一次时返回 `None`。
pub fn temp_replace_target(
    task: &RecurringTask,
    temp: NaiveDateTime,
) -> Result<Option<String>, AppError> {
    if task.is_paused || !task.repeat_mode.is_known() || has_ended(task) {
        return Ok(None);
    }
    let Some(mut current) = time::parse_datetime_any(&task.next_trigger) else {
        return Ok(None);
    };
    let end = end_date(task);
    let mut remaining = task.remaining_count;
    let mut before: Option<NaiveDateTime> = None;
    let mut after: Option<NaiveDateTime> = None;
    for _ in 0..TEMP_TARGET_MAX_STEPS {
        if end.is_some_and(|end| current.date() > end) || remaining.is_some_and(|c| c <= 0) {
            break;
        }
        if current > temp {
            after = Some(current);
            break;
        }
        before = Some(current);
        remaining = remaining.map(|count| count - 1);
        let next = compute_next_trigger(task, Some(current))?;
        match time::parse_datetime_any(&next) {
            Some(value) if value > current => current = value,
            _ => break,
        }
    }
    let target = match (before, after) {
        (Some(b), Some(a)) => Some(if temp - b <= a - temp { b } else { a }),
        (b, a) => b.or(a),
    };
    Ok(target.map(|value| time::format_datetime(&value)))
}

/// 下次触发正是临时提醒要替代的那一次（且临时提醒还在）。
pub fn next_is_replaced(task: &RecurringTask) -> bool {
    if task.temp_trigger.is_none() {
        return false;
    }
    match (
        task.temp_replaces
            .as_deref()
            .and_then(time::parse_datetime_any),
        time::parse_datetime_any(&task.next_trigger),
    ) {
        (Some(replaced), Some(next)) => replaced == next,
        _ => false,
    }
}

/// 被临时提醒替代的这一次不再提醒：推进到之后的那一次。替代算作提醒过一次，扣减剩余次数；
/// 不改上次触发时间。临时提醒比原定时间早时（8:45 替代 9:00）从原定时间往后推算。
/// 返回是否因此到达结束条件。
pub fn consume_replaced_occurrence(
    task: &mut RecurringTask,
    now: NaiveDateTime,
) -> Result<bool, AppError> {
    let current = time::parse_datetime_any(&task.next_trigger).unwrap_or(now);
    task.remaining_count = task.remaining_count.map(|count| (count - 1).max(0));
    task.next_trigger = compute_next_trigger(task, Some(current.max(now)))?;
    Ok(apply_end_condition(task))
}

/// 把临时提醒并入预估的触发时间：去掉被替代的那一次，加入 `until`（含）之前的临时提醒并按先后排列。
/// 返回新的列表与其中的临时提醒时间。
pub fn with_temp_reminder(
    task: &RecurringTask,
    times: Vec<String>,
    until: NaiveDateTime,
) -> (Vec<String>, Option<String>) {
    if task.deleted_at.is_some() || !task.repeat_mode.is_known() {
        return (times, None);
    }
    let replaced = task
        .temp_replaces
        .as_deref()
        .and_then(time::parse_datetime_any)
        .filter(|_| task.temp_trigger.is_some());
    let mut parsed: Vec<NaiveDateTime> = times
        .iter()
        .filter_map(|value| time::parse_datetime_any(value))
        .filter(|value| Some(*value) != replaced)
        .collect();
    let temp = task
        .temp_trigger
        .as_deref()
        .and_then(time::parse_datetime_any)
        .filter(|temp| *temp <= until);
    if let Some(temp) = temp {
        parsed.push(temp);
        parsed.sort();
        parsed.dedup();
    }
    (
        parsed.iter().map(time::format_datetime).collect(),
        temp.map(|value| time::format_datetime(&value)),
    )
}

/// 本机接下来提醒这一条的时间（托盘“下一条提醒”用）：临时提醒与常规下次触发中较早的一个，
/// 被临时提醒替代的那一次不算。临时提醒在暂停时也会提醒。
pub fn next_alert_time(task: &RecurringTask) -> Option<NaiveDateTime> {
    if task.deleted_at.is_some() || !task.repeat_mode.is_known() {
        return None;
    }
    let temp = task
        .temp_trigger
        .as_deref()
        .and_then(time::parse_datetime_any);
    let regular = if task.is_paused || next_is_replaced(task) {
        None
    } else {
        time::parse_datetime_any(&task.next_trigger)
    };
    // 提前提醒（v3.2.0）还没到时也算一次即将到来的提醒。
    let advance = if next_is_replaced(task) {
        None
    } else {
        advance_alert_time(task).filter(|at| *at > time::now())
    };
    [temp, regular, advance].into_iter().flatten().min()
}

/// 节假日数据更新后，“法定工作日”与勾选了“仅法定工作日生效”的提醒的下次触发可能变化（例如新公布的调休上班日）。
/// 返回需要改成的时间；不是运行中的法定工作日提醒、已经到点等待触发（交给巡检处理，
/// 避免跳过一次提醒）或时间不变时返回 None。
pub fn refreshed_workday_trigger(
    task: &RecurringTask,
    now: NaiveDateTime,
) -> Result<Option<String>, AppError> {
    let depends_on_holidays = matches!(
        task.repeat_mode,
        RepeatMode::Workday | RepeatMode::MonthlyLastWorkday
    ) || is_workday_only(task);
    if task.is_paused || task.deleted_at.is_some() || !depends_on_holidays {
        return Ok(None);
    }
    let pending = time::parse_datetime_any(&task.next_trigger);
    if pending.is_some_and(|scheduled| scheduled <= now) {
        return Ok(None);
    }
    let next = compute_next_trigger(task, Some(now))?;
    let unchanged = match (pending, time::parse_datetime_any(&next)) {
        (Some(current), Some(recomputed)) => current == recomputed,
        _ => next == task.next_trigger,
    };
    Ok(if unchanged { None } else { Some(next) })
}

/// 预估 `until`（含）之前的触发时间，用于“今天”视图展示即将到来的循环提醒。
///
/// 从任务当前的 `next_trigger` 开始，按调度器的方式（以上一次触发时间为基准）
/// 逐个推算，最多返回 `limit` 个。暂停的任务返回空列表。
pub fn upcoming_triggers(
    task: &RecurringTask,
    until: NaiveDateTime,
    limit: usize,
) -> Result<Vec<String>, AppError> {
    let mut result = Vec::new();
    // 不认识的模式本机不会触发，也不预估。
    if task.is_paused || limit == 0 || !task.repeat_mode.is_known() || has_ended(task) {
        return Ok(result);
    }
    let Some(mut current) = time::parse_datetime_any(&task.next_trigger) else {
        return Ok(result);
    };
    // 结束条件：结束日期之后、剩余次数用完后不再预估。
    let end = end_date(task);
    let limit = task
        .remaining_count
        .map_or(limit, |count| limit.min(count.max(0) as usize));
    while current <= until && result.len() < limit {
        if end.is_some_and(|end| current.date() > end) {
            break;
        }
        result.push(time::format_datetime(&current));
        let next = compute_next_trigger(task, Some(current))?;
        match time::parse_datetime_any(&next) {
            Some(value) if value > current => current = value,
            _ => break,
        }
    }
    Ok(result)
}

pub fn should_trigger_now(task: &RecurringTask, now: NaiveDateTime) -> Result<bool, AppError> {
    let mut normalized = task.clone();
    sanitize_recurring_task(&mut normalized)?;
    // 仅法定工作日（v3.2.3）：这一次落在非工作日时不提醒（例如旧版本设备写来的下次触发时间，
    // 或节假日数据更新后还没重算）。调用方会重新计算下次触发。
    if is_workday_only(&normalized) {
        let occurrence = time::parse_datetime_any(&normalized.next_trigger).unwrap_or(now);
        if !holidays::is_workday(occurrence.date()) {
            return Ok(false);
        }
    }
    if normalized.repeat_mode != RepeatMode::IntervalRange {
        return Ok(true);
    }
    let now_time = now.time();
    if let Some(start) = normalized.start_time.as_deref() {
        if minute_of_day(now_time) < minute_of_day(parse_time(start)?) {
            return Ok(false);
        }
    }
    if let Some(end) = normalized.end_time.as_deref() {
        if minute_of_day(now_time) > minute_of_day(parse_time(end)?) {
            return Ok(false);
        }
    }
    // 休息时段（v3.2.19）：此刻在休息，或这一次本来就落在休息时段（旧版本设备写来的）时不提醒，也不补。
    let occurrence = time::parse_datetime_any(&normalized.next_trigger).unwrap_or(now);
    Ok(!rest::is_resting(&normalized, now_time)?
        && !rest::is_resting(&normalized, occurrence.time())?)
}

fn compute_interval_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let current_time = base.time();
    if let Some(start) = task.start_time.as_deref() {
        let start_time = parse_time(start)?;
        if minute_of_day(current_time) < minute_of_day(start_time) {
            return Ok(NaiveDateTime::new(base.date(), start_time));
        }
    }

    if let Some(end) = task.end_time.as_deref() {
        let end_time = parse_time(end)?;
        if minute_of_day(current_time) > minute_of_day(end_time) {
            let next_date = next_date(base.date());
            let next_time = task
                .start_time
                .as_deref()
                .map(parse_time)
                .transpose()?
                .unwrap_or_else(midnight_time);
            return Ok(NaiveDateTime::new(next_date, next_time));
        }
    }

    let mut next = base + Duration::minutes(task.interval_minutes.max(1));
    if let Some(end) = task.end_time.as_deref() {
        let end_time = parse_time(end)?;
        if minute_of_day(next.time()) > minute_of_day(end_time) {
            let next_date = next_date(base.date());
            let start_time = task
                .start_time
                .as_deref()
                .map(parse_time)
                .transpose()?
                .unwrap_or_else(midnight_time);
            next = NaiveDateTime::new(next_date, start_time);
        }
    }
    if let Some(start) = task.start_time.as_deref() {
        let start_time = parse_time(start)?;
        if minute_of_day(next.time()) < minute_of_day(start_time) {
            next = NaiveDateTime::new(next.date(), start_time);
        }
    }
    if next <= base {
        next = base + Duration::minutes(task.interval_minutes.max(1));
    }
    Ok(next)
}

fn compute_daily_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| AppError::Invalid("每日模式缺少触发时间".to_string()))?,
    )?;
    let mut next = NaiveDateTime::new(base.date(), time);
    if next <= base {
        next = NaiveDateTime::new(next_date(base.date()), time);
    }
    Ok(next)
}

fn compute_weekly_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| AppError::Invalid("每周模式缺少触发时间".to_string()))?,
    )?;
    let mask =
        weekday_mask(task).ok_or_else(|| AppError::Invalid("每周模式缺少周几".to_string()))?;

    // 从今天起最多看 8 天，一定能找到下一个选中的日子。
    for offset in 0..=7 {
        let date = base.date() + Duration::days(offset);
        let weekday = date.weekday().number_from_monday() as i64;
        let candidate = NaiveDateTime::new(date, time);
        if mask & weekday_bit(weekday) != 0 && candidate > base {
            return Ok(candidate);
        }
    }
    Err(AppError::Invalid(
        "每周模式无法计算下次触发时间".to_string(),
    ))
}

fn compute_workday_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| AppError::Invalid("工作日模式缺少触发时间".to_string()))?,
    )?;
    // 最长的法定假期（含调休）不超过两周，向后查找 60 天足够。
    for offset in 0..=60 {
        let date = base.date() + Duration::days(offset);
        let candidate = NaiveDateTime::new(date, time);
        if candidate > base && holidays::is_workday(date) {
            return Ok(candidate);
        }
    }
    Err(AppError::Invalid(
        "工作日模式无法计算下次触发时间".to_string(),
    ))
}

fn month_end_date(year: i32, month: u32) -> Option<NaiveDate> {
    let (next_year, next_month) = next_month(year, month);
    NaiveDate::from_ymd_opt(next_year, next_month, 1).and_then(|first| first.pred_opt())
}

/// 每月最后一天 / 最后一个法定工作日（遇节假日或周末向前找；没有节假日数据的年份按周一至周五）。
fn compute_month_end_next(
    task: &RecurringTask,
    base: NaiveDateTime,
    workday_only: bool,
) -> Result<NaiveDateTime, AppError> {
    let time = parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| AppError::Invalid("每月最后一天模式缺少触发时间".to_string()))?,
    )?;
    let (mut year, mut month) = (base.date().year(), base.date().month());
    // 当月的已过去时看下个月；向前找工作日最多跨过一个长假，3 个月足够。
    for _ in 0..3 {
        let mut date = month_end_date(year, month)
            .ok_or_else(|| AppError::Invalid("无法计算月末日期".to_string()))?;
        if workday_only {
            let mut steps = 0;
            while !holidays::is_workday(date) && steps < 31 {
                date = date.pred_opt().unwrap_or(date);
                steps += 1;
            }
        }
        let candidate = NaiveDateTime::new(date, time);
        if candidate > base {
            return Ok(candidate);
        }
        (year, month) = next_month(year, month);
    }
    Err(AppError::Invalid(
        "每月最后一天模式无法计算下次触发时间".to_string(),
    ))
}

fn compute_monthly_next(
    task: &RecurringTask,
    base: NaiveDateTime,
) -> Result<NaiveDateTime, AppError> {
    let time = parse_time(
        task.schedule_time
            .as_deref()
            .ok_or_else(|| AppError::Invalid("每月模式缺少触发时间".to_string()))?,
    )?;
    let day = task
        .schedule_day
        .ok_or_else(|| AppError::Invalid("每月模式缺少几号".to_string()))?;
    if !(1..=31).contains(&day) {
        return Err(AppError::Invalid(
            "每月模式中的几号必须在 1 到 31 之间".to_string(),
        ));
    }

    let mut candidate = month_datetime(base.date().year(), base.date().month(), day as u32, time)?;
    if candidate <= base {
        let (next_year, next_month) = next_month(base.date().year(), base.date().month());
        candidate = month_datetime(next_year, next_month, day as u32, time)?;
    }
    Ok(candidate)
}

fn compute_cron_next(task: &RecurringTask, base: NaiveDateTime) -> Result<NaiveDateTime, AppError> {
    let expr = task
        .cron_expression
        .as_deref()
        .ok_or_else(|| AppError::Invalid("Cron 模式缺少表达式".to_string()))?;
    let schedule_expr = cron_schedule_expr(expr)?;
    let schedule = Schedule::from_str(&schedule_expr)
        .map_err(|e| AppError::Invalid(format!("Cron 表达式无效: {}", e)))?;
    let local_base = Local
        .from_local_datetime(&base)
        .single()
        .or_else(|| Local.from_local_datetime(&base).earliest())
        .or_else(|| Local.from_local_datetime(&base).latest())
        .ok_or_else(|| AppError::Invalid("无法解析本地时间".to_string()))?;
    let next = schedule
        .after(&local_base)
        .next()
        .ok_or_else(|| AppError::Invalid("Cron 表达式没有未来触发时间".to_string()))?;
    Ok(next.naive_local())
}

fn sanitize_cron_expression(value: &str) -> Result<String, AppError> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(AppError::Invalid("Cron 表达式不能为空".to_string()));
    }
    let schedule_expr = cron_schedule_expr(trimmed)?;
    let _ = Schedule::from_str(&schedule_expr)
        .map_err(|e| AppError::Invalid(format!("Cron 表达式无效: {}", e)))?;
    Ok(trimmed.to_string())
}

/// 转成 `cron` crate 的表达式（秒 分 时 日 月 周 [年]）。
///
/// 5 段按标准 Unix Cron 理解：周字段 0 和 7 都是周日、1 是周一。`cron` crate 的数字周几是
/// 1 = 周日 … 7 = 周六，直接透传会让 `1-5` 变成周日到周四，所以把数字周几换成英文缩写。
/// 6、7 段沿用 `cron` crate 的写法，原样透传。
fn cron_schedule_expr(value: &str) -> Result<String, AppError> {
    let parts = value.split_whitespace().collect::<Vec<_>>();
    match parts.len() {
        5 => {
            let weekday = unix_weekday_field(parts[4])?;
            Ok(format!(
                "0 {} {} {} {} {}",
                parts[0], parts[1], parts[2], parts[3], weekday
            ))
        }
        6 | 7 => Ok(parts.join(" ")),
        _ => Err(AppError::Invalid(
            "Cron 表达式需为 5、6 或 7 段".to_string(),
        )),
    }
}

const CRON_WEEKDAY_NAMES: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];

/// 把 Unix Cron 的周字段（0/7 = 周日）中的数字换成英文缩写；`*`、`?` 与英文缩写原样保留。
fn unix_weekday_field(field: &str) -> Result<String, AppError> {
    let invalid = || AppError::Invalid(format!("Cron 表达式的周字段无效: {}", field));
    let mut items = Vec::new();
    for item in field.split(',') {
        if item.is_empty() {
            return Err(invalid());
        }
        let (base, step) = match item.split_once('/') {
            Some((base, step)) => (
                base,
                Some(
                    step.parse::<u32>()
                        .ok()
                        .filter(|v| *v > 0)
                        .ok_or_else(invalid)?,
                ),
            ),
            None => (item, None),
        };
        let numeric = base
            .chars()
            .all(|c| c.is_ascii_digit() || c == '-' || c == '*');
        if !numeric || (base == "*" && step.is_none()) || base == "?" {
            items.push(item.to_string());
            continue;
        }
        let parse_day = |raw: &str| {
            raw.parse::<u32>()
                .ok()
                .filter(|v| *v <= 7)
                .ok_or_else(invalid)
        };
        let (start, end) = if base == "*" {
            (0, 6)
        } else if let Some((a, b)) = base.split_once('-') {
            (parse_day(a)?, parse_day(b)?)
        } else {
            let day = parse_day(base)?;
            // 单个数字带步长（如 1/2）表示从该天起到周六。
            (day, if step.is_some() { 6 } else { day })
        };
        if start > end {
            return Err(invalid());
        }
        let step = step.unwrap_or(1) as usize;
        for day in (start..=end).step_by(step) {
            items.push(CRON_WEEKDAY_NAMES[(day % 7) as usize].to_string());
        }
    }
    Ok(items.join(","))
}

fn normalize_time_field(value: Option<&str>, field: &str) -> Result<Option<String>, AppError> {
    let Some(raw) = value else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let parsed = parse_time(trimmed)
        .map_err(|_| AppError::Invalid(format!("{}格式错误，应为 HH:mm，例如 08:30", field)))?;
    Ok(Some(time::format_clock(&parsed)))
}

/// 结束日期规范化为 `YYYY-MM-DD`（也接受带时间的写法，只取日期）；空为不限。
fn normalize_end_date(value: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(raw) = normalize_text(value) else {
        return Ok(None);
    };
    time::parse_date(&raw)
        .or_else(|| time::parse_datetime_any(&raw).map(|value| value.date()))
        .map(|date| Some(time::format_date(&date)))
        .ok_or_else(|| AppError::Invalid("结束日期格式无效".to_string()))
}

fn normalize_text(value: Option<&str>) -> Option<String> {
    value.and_then(|raw| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn parse_time(value: &str) -> Result<NaiveTime, AppError> {
    time::parse_clock(value).ok_or_else(|| AppError::Invalid(format!("无法解析时间: {}", value)))
}

fn month_datetime(
    year: i32,
    month: u32,
    day: u32,
    time: NaiveTime,
) -> Result<NaiveDateTime, AppError> {
    let max_day = last_day_of_month(year, month)?;
    let actual_day = day.min(max_day);
    let date = NaiveDate::from_ymd_opt(year, month, actual_day)
        .ok_or_else(|| AppError::Invalid("无法生成每月触发日期".to_string()))?;
    Ok(NaiveDateTime::new(date, time))
}

fn last_day_of_month(year: i32, month: u32) -> Result<u32, AppError> {
    let (next_year, next_month) = next_month(year, month);
    let first_of_next = NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .ok_or_else(|| AppError::Invalid("无法解析月份".to_string()))?;
    Ok((first_of_next - Duration::days(1)).day())
}

fn next_month(year: i32, month: u32) -> (i32, u32) {
    if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    }
}

fn next_date(date: NaiveDate) -> NaiveDate {
    date.succ_opt().unwrap_or(date)
}

fn midnight_time() -> NaiveTime {
    NaiveTime::from_hms_opt(0, 0, 0).unwrap_or(NaiveTime::MIN)
}

fn minute_of_day(time: NaiveTime) -> i32 {
    (time.hour() as i32) * 60 + (time.minute() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{TaskStatus, TaskType};

    fn dt(value: &str) -> NaiveDateTime {
        time::parse_datetime_any(value).unwrap()
    }

    pub(crate) fn task(mode: RepeatMode) -> RecurringTask {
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
            start_time: None,
            end_time: None,
            repeat_mode: mode,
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

    fn next(task: &RecurringTask, base: &str) -> String {
        compute_next_trigger(task, Some(dt(base))).unwrap()
    }

    #[test]
    fn todo_on_trigger_kept_only_for_supported_modes() {
        let mut options = RepeatOptions::default();
        options.set_bool(RepeatOptions::TODO_ON_TRIGGER, true);
        options.0.insert("futureKey".to_string(), 1.into());
        let mut daily = task(RepeatMode::Daily);
        daily.repeat_options = Some(options.clone());
        sanitize_recurring_task(&mut daily).unwrap();
        assert!(is_todo_on_trigger(&daily));

        let mut yearly = task(RepeatMode::Yearly);
        let mut yearly_options = options.clone();
        yearly_options.set_u32(RepeatOptions::MONTH, Some(3));
        yearly.schedule_day = Some(1);
        yearly.repeat_options = Some(yearly_options);
        sanitize_recurring_task(&mut yearly).unwrap();
        assert!(is_todo_on_trigger(&yearly));

        let mut interval = task(RepeatMode::IntervalRange);
        interval.repeat_options = Some(options);
        sanitize_recurring_task(&mut interval).unwrap();
        let kept = interval.repeat_options.unwrap();
        assert!(!kept.0.contains_key(RepeatOptions::TODO_ON_TRIGGER));
        assert!(kept.0.contains_key("futureKey"));
    }

    #[test]
    fn weekly_multiple_days() {
        let mut t = task(RepeatMode::Weekly);
        // 周一、三、五
        t.schedule_weekdays = Some(weekday_bit(1) | weekday_bit(3) | weekday_bit(5));
        // 2026-09-21 为周一
        assert_eq!(next(&t, "2026-09-21T08:00"), "2026-09-21T09:00:00");
        assert_eq!(next(&t, "2026-09-21T09:00"), "2026-09-23T09:00:00");
        assert_eq!(next(&t, "2026-09-25T10:00"), "2026-09-28T09:00:00");
    }

    #[test]
    fn weekly_legacy_single_weekday_still_works() {
        let mut t = task(RepeatMode::Weekly);
        t.schedule_weekday = Some(7); // 周日
        assert_eq!(next(&t, "2026-09-21T08:00"), "2026-09-27T09:00:00");
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.schedule_weekdays, Some(weekday_bit(7)));
    }

    #[test]
    fn weekly_sanitize_keeps_first_day_for_old_clients() {
        let mut t = task(RepeatMode::Weekly);
        t.schedule_weekday = Some(1);
        t.schedule_weekdays = Some(weekday_bit(3) | weekday_bit(6));
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.schedule_weekday, Some(3));
        assert_eq!(t.schedule_weekdays, Some(weekday_bit(3) | weekday_bit(6)));
    }

    #[test]
    fn weekly_requires_a_day() {
        let mut t = task(RepeatMode::Weekly);
        t.schedule_weekdays = Some(0);
        assert!(sanitize_recurring_task(&mut t).is_err());
        t.schedule_weekdays = Some(1 << 7);
        assert!(sanitize_recurring_task(&mut t).is_err());
    }

    #[test]
    fn other_modes_clear_weekday_mask() {
        let mut t = task(RepeatMode::Daily);
        t.schedule_weekdays = Some(WEEKDAY_MASK_ALL);
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.schedule_weekdays, None);
    }

    #[test]
    fn workday_skips_holidays_and_includes_makeup_days() {
        let t = task(RepeatMode::Workday);
        // 2026-09-18（周五）之后：19 日周六、20 日周日调休上班。
        assert_eq!(next(&t, "2026-09-18T10:00"), "2026-09-20T09:00:00");
        // 9 月 24 日（周四）之后：25–27 中秋放假，28 日（周一）上班。
        assert_eq!(next(&t, "2026-09-24T10:00"), "2026-09-28T09:00:00");
        // 9 月 30 日之后：10 月 1–7 日国庆放假，8 日上班。
        assert_eq!(next(&t, "2026-09-30T10:00"), "2026-10-08T09:00:00");
        // 10 月 9 日（周五）之后：10 日周六调休上班。
        assert_eq!(next(&t, "2026-10-09T10:00"), "2026-10-10T09:00:00");
    }

    #[test]
    fn refreshed_workday_trigger_picks_up_new_holiday_data() {
        let mut t = task(RepeatMode::Workday);
        // 按没有节假日数据时算出的下次触发：10 月 9 日之后为 10 月 12 日（周一）。
        // 有了数据后，10 日周六调休上班，应改到 10 日。
        t.next_trigger = "2026-10-12T09:00:00".to_string();
        assert_eq!(
            refreshed_workday_trigger(&t, dt("2026-10-09T10:00")).unwrap(),
            Some("2026-10-10T09:00:00".to_string())
        );
        // 已是正确时间：不改，避免产生同步改动。
        t.next_trigger = "2026-10-10T09:00:00".to_string();
        assert_eq!(
            refreshed_workday_trigger(&t, dt("2026-10-09T10:00")).unwrap(),
            None
        );
        // 已经到点、等待巡检触发：不改，免得跳过这次提醒。
        t.next_trigger = "2026-10-09T09:00:00".to_string();
        assert_eq!(
            refreshed_workday_trigger(&t, dt("2026-10-09T10:00")).unwrap(),
            None
        );
        // 暂停的、其他模式的不处理。
        t.next_trigger = "2026-10-12T09:00:00".to_string();
        t.is_paused = true;
        assert_eq!(
            refreshed_workday_trigger(&t, dt("2026-10-09T10:00")).unwrap(),
            None
        );
        let mut daily = task(RepeatMode::Daily);
        daily.next_trigger = "2026-10-12T09:00:00".to_string();
        assert_eq!(
            refreshed_workday_trigger(&daily, dt("2026-10-09T10:00")).unwrap(),
            None
        );
    }

    #[test]
    fn unknown_mode_is_rejected_without_touching_the_task() {
        // 例如 v2.1 新增的模式经同步来到本机：以前会被改成区间间隔、清掉其他字段并写回。
        let mut t = task(RepeatMode::Unknown("BIWEEKLY".to_string()));
        t.schedule_time = Some("09:00".to_string());
        t.schedule_weekdays = Some(0b1);
        t.cron_expression = Some("custom".to_string());
        t.next_trigger = "2026-10-12T09:00:00".to_string();
        let before = serde_json::to_string(&t).unwrap();

        let mut sanitized = t.clone();
        let err = sanitize_recurring_task(&mut sanitized)
            .unwrap_err()
            .to_string();
        assert!(err.contains("BIWEEKLY") && err.contains("升级"), "{}", err);
        assert_eq!(serde_json::to_string(&sanitized).unwrap(), before);

        assert!(compute_next_trigger(&t, Some(dt("2026-10-09T10:00"))).is_err());
        assert!(should_trigger_now(&t, dt("2026-10-09T10:00")).is_err());
        assert!(upcoming_triggers(&t, dt("2026-12-31T00:00"), 10)
            .unwrap()
            .is_empty());
        assert_eq!(
            refreshed_workday_trigger(&t, dt("2026-10-09T10:00")).unwrap(),
            None
        );
    }

    #[test]
    fn workday_mode_is_normalized_and_requires_time() {
        assert_eq!(RepeatMode::parse("workday"), RepeatMode::Workday);
        let mut t = task(RepeatMode::Workday);
        t.schedule_time = None;
        assert!(sanitize_recurring_task(&mut t).is_err());
    }

    #[test]
    fn upcoming_triggers_until_end_of_day() {
        let mut t = task(RepeatMode::IntervalRange);
        t.interval_minutes = 120;
        t.start_time = Some("08:00".to_string());
        t.end_time = Some("17:00".to_string());
        t.next_trigger = "2026-09-21T13:00:00".to_string();
        let times = upcoming_triggers(&t, dt("2026-09-21T23:59"), 10).unwrap();
        assert_eq!(
            times,
            vec![
                "2026-09-21T13:00:00",
                "2026-09-21T15:00:00",
                "2026-09-21T17:00:00"
            ]
        );
        assert_eq!(
            upcoming_triggers(&t, dt("2026-09-21T23:59"), 2)
                .unwrap()
                .len(),
            2
        );

        let mut daily = task(RepeatMode::Daily);
        daily.next_trigger = "2026-09-22T09:00:00".to_string();
        assert!(upcoming_triggers(&daily, dt("2026-09-21T23:59"), 10)
            .unwrap()
            .is_empty());

        t.is_paused = true;
        assert!(upcoming_triggers(&t, dt("2026-09-21T23:59"), 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn monthly_clamps_to_month_end() {
        let mut t = task(RepeatMode::Monthly);
        t.schedule_day = Some(31);
        assert_eq!(next(&t, "2026-02-10T10:00"), "2026-02-28T09:00:00");
        assert_eq!(next(&t, "2026-02-28T10:00"), "2026-03-31T09:00:00");
    }

    fn cron(expr: &str) -> RecurringTask {
        let mut t = task(RepeatMode::Cron);
        t.schedule_time = None;
        t.cron_expression = Some(expr.to_string());
        t
    }

    #[test]
    fn cron_five_fields_use_unix_weekdays() {
        // 2026-10-01 为周四。
        assert_eq!(
            next(&cron("0 9 * * 1-5"), "2026-10-01T10:00"),
            "2026-10-02T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * 1-5"), "2026-10-02T10:00"),
            "2026-10-05T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * 5"), "2026-10-01T10:00"),
            "2026-10-02T09:00:00"
        );
        // 0 与 7 都是周日。
        assert_eq!(
            next(&cron("0 9 * * 0"), "2026-10-01T10:00"),
            "2026-10-04T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * 7"), "2026-10-01T10:00"),
            "2026-10-04T09:00:00"
        );
        // 跨到周日的区间、列表与步长（*/3 为周日、周三、周六）。
        assert_eq!(
            next(&cron("0 9 * * 6-7"), "2026-10-01T10:00"),
            "2026-10-03T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * 1,3,5"), "2026-10-01T10:00"),
            "2026-10-02T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * 1-5/2"), "2026-10-02T10:00"),
            "2026-10-05T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * */3"), "2026-10-01T10:00"),
            "2026-10-03T09:00:00"
        );
        // 英文缩写不受影响。
        assert_eq!(
            next(&cron("0 9 * * MON-FRI"), "2026-10-01T10:00"),
            "2026-10-02T09:00:00"
        );
        assert_eq!(
            next(&cron("0 9 * * SUN"), "2026-10-01T10:00"),
            "2026-10-04T09:00:00"
        );
    }

    #[test]
    fn cron_weekday_field_translation() {
        assert_eq!(unix_weekday_field("*").unwrap(), "*");
        assert_eq!(unix_weekday_field("?").unwrap(), "?");
        assert_eq!(unix_weekday_field("1-5").unwrap(), "MON,TUE,WED,THU,FRI");
        assert_eq!(unix_weekday_field("0,7").unwrap(), "SUN,SUN");
        assert_eq!(unix_weekday_field("*/2").unwrap(), "SUN,TUE,THU,SAT");
        assert_eq!(unix_weekday_field("MON-FRI").unwrap(), "MON-FRI");
        assert!(unix_weekday_field("8").is_err());
        assert!(unix_weekday_field("5-1").is_err());
        assert!(unix_weekday_field("1/0").is_err());
        assert!(unix_weekday_field("1,,2").is_err());
    }

    #[test]
    fn cron_six_and_seven_fields_pass_through() {
        // 6 段带秒，沿用 cron crate 写法。
        assert_eq!(
            next(&cron("30 0 9 * * *"), "2026-10-01T10:00"),
            "2026-10-02T09:00:30"
        );
        // 7 段带年份（cron crate 对跨到未来年份的计算不可靠，这里只验证包含当年的范围）。
        assert_eq!(
            next(&cron("0 0 9 * * * 2026-2030"), "2026-10-01T10:00"),
            "2026-10-02T09:00:00"
        );
    }

    #[test]
    fn cron_calendar_edges() {
        // 每月 31 日跳过小月。
        assert_eq!(
            next(&cron("0 9 31 * *"), "2026-09-01T10:00"),
            "2026-10-31T09:00:00"
        );
        // 2 月 29 日只在闰年触发。
        assert_eq!(
            next(&cron("0 9 29 2 *"), "2026-10-01T10:00"),
            "2028-02-29T09:00:00"
        );
        // 跨年。
        assert_eq!(
            next(&cron("0 0 1 1 *"), "2026-12-31T23:30"),
            "2027-01-01T00:00:00"
        );
        // 分钟步长；恰好在触发时刻时取下一次。
        assert_eq!(
            next(&cron("*/15 * * * *"), "2026-10-01T10:00"),
            "2026-10-01T10:15:00"
        );
        assert_eq!(
            next(&cron("*/15 * * * *"), "2026-10-01T10:07"),
            "2026-10-01T10:15:00"
        );
    }

    #[test]
    fn cron_sanitize_rejects_invalid_expressions() {
        for expr in [
            "",
            "   ",
            "0 9 * *",
            "0 9 * * * * * *",
            "61 9 * * *",
            "0 25 * * *",
            "0 9 * * 8",
            "abc def ghi jkl mno",
        ] {
            let mut t = cron(expr);
            assert!(sanitize_recurring_task(&mut t).is_err(), "{expr:?}");
        }
        // 缺少表达式。
        let mut t = task(RepeatMode::Cron);
        t.cron_expression = None;
        assert!(sanitize_recurring_task(&mut t).is_err());
        // 没有未来触发时间。
        assert!(
            compute_next_trigger(&cron("0 0 9 1 1 * 2020"), Some(dt("2026-10-01T10:00"))).is_err()
        );
    }

    #[test]
    fn cron_sanitize_trims_and_clears_other_fields() {
        let mut t = cron("  0 9 * * 1-5  ");
        t.schedule_time = Some("08:00".to_string());
        t.schedule_day = Some(3);
        t.start_time = Some("08:00".to_string());
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.cron_expression.as_deref(), Some("0 9 * * 1-5"));
        assert_eq!(t.schedule_time, None);
        assert_eq!(t.schedule_day, None);
        assert_eq!(t.start_time, None);
    }

    #[test]
    fn skip_moves_to_the_occurrence_after_next() {
        // 每天 09:00，下一次是明天 09:00：跳过后为后天。
        let mut daily = task(RepeatMode::Daily);
        daily.next_trigger = "2026-09-22T09:00:00".to_string();
        assert_eq!(
            skipped_trigger(&daily, dt("2026-09-21T20:00")).unwrap(),
            "2026-09-23T09:00:00"
        );
        // 已到点还没触发的那一次也算“本次”。
        daily.next_trigger = "2026-09-21T09:00:00".to_string();
        assert_eq!(
            skipped_trigger(&daily, dt("2026-09-21T09:00:30")).unwrap(),
            "2026-09-22T09:00:00"
        );

        // 每周一、三、五：周一的这次跳过后是周三。
        let mut weekly = task(RepeatMode::Weekly);
        weekly.schedule_weekdays = Some(weekday_bit(1) | weekday_bit(3) | weekday_bit(5));
        weekly.next_trigger = "2026-09-21T09:00:00".to_string();
        assert_eq!(
            skipped_trigger(&weekly, dt("2026-09-20T12:00")).unwrap(),
            "2026-09-23T09:00:00"
        );

        // 法定工作日：9 月 30 日之后是国庆假期，跳过后到 10 月 8 日。
        let mut workday = task(RepeatMode::Workday);
        workday.next_trigger = "2026-09-30T09:00:00".to_string();
        assert_eq!(
            skipped_trigger(&workday, dt("2026-09-29T18:00")).unwrap(),
            "2026-10-08T09:00:00"
        );

        // 区间间隔：每 60 分钟，跳过 10:00 的这一次。
        let mut interval = task(RepeatMode::IntervalRange);
        interval.schedule_time = None;
        interval.next_trigger = "2026-09-21T10:00:00".to_string();
        assert_eq!(
            skipped_trigger(&interval, dt("2026-09-21T09:30")).unwrap(),
            "2026-09-21T11:00:00"
        );

        // Cron：工作日 9 点（5 段，1-5 为周一到周五）；周五的这次跳过后到下周一。
        let mut cron = task(RepeatMode::Cron);
        cron.schedule_time = None;
        cron.cron_expression = Some("0 9 * * 1-5".to_string());
        cron.next_trigger = "2026-09-25T09:00:00".to_string();
        assert_eq!(
            skipped_trigger(&cron, dt("2026-09-24T12:00")).unwrap(),
            "2026-09-28T09:00:00"
        );
    }

    #[test]
    fn skip_rejects_paused_and_unknown_modes() {
        let mut paused = task(RepeatMode::Daily);
        paused.next_trigger = "2026-09-22T09:00:00".to_string();
        paused.is_paused = true;
        assert!(skipped_trigger(&paused, dt("2026-09-21T20:00")).is_err());

        let mut unknown = task(RepeatMode::parse("BIWEEKLY"));
        unknown.next_trigger = "2026-09-22T09:00:00".to_string();
        assert!(skipped_trigger(&unknown, dt("2026-09-21T20:00")).is_err());
    }

    #[test]
    fn monthly_last_day_handles_short_and_leap_months() {
        let t = task(RepeatMode::MonthlyLastDay);
        assert_eq!(next(&t, "2026-02-10T08:00"), "2026-02-28T09:00:00");
        assert_eq!(next(&t, "2026-02-28T09:00"), "2026-03-31T09:00:00");
        assert_eq!(next(&t, "2028-02-01T00:00"), "2028-02-29T09:00:00");
        assert_eq!(next(&t, "2026-12-31T10:00"), "2027-01-31T09:00:00");
    }

    #[test]
    fn monthly_last_workday_skips_weekends_and_holidays() {
        let t = task(RepeatMode::MonthlyLastWorkday);
        // 2026-10-31 是周六 → 10-30 周五。
        assert_eq!(next(&t, "2026-10-01T08:00"), "2026-10-30T09:00:00");
        // 2026-02-28 是周六，但为调休上班日。
        assert_eq!(next(&t, "2026-02-01T08:00"), "2026-02-28T09:00:00");
        // 2025-01-31 在春节假期中（1-28 至 2-4），向前到 1-27 周一。
        assert_eq!(next(&t, "2025-01-02T08:00"), "2025-01-27T09:00:00");
        // 当月最后一个工作日已过 → 下个月。
        assert_eq!(next(&t, "2026-10-30T09:00"), "2026-11-30T09:00:00");
    }

    #[test]
    fn month_end_modes_require_a_time_and_clear_other_fields() {
        let mut t = task(RepeatMode::MonthlyLastDay);
        t.schedule_day = Some(5);
        t.cron_expression = Some("0 9 * * *".to_string());
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!((t.schedule_day, t.cron_expression.as_deref()), (None, None));
        t.schedule_time = None;
        assert!(sanitize_recurring_task(&mut t).is_err());
    }

    #[test]
    fn end_condition_by_count_and_date() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-10-05T09:00:00".to_string();
        assert!(!has_ended(&t));
        assert_eq!(describe_end(&t), None);

        t.remaining_count = Some(1);
        assert!(!has_ended(&t));
        t.remaining_count = Some(0);
        assert!(has_ended(&t));
        assert!(apply_end_condition(&mut t));
        assert!(t.is_paused);

        // 结束日期含当天：当天的提醒照常，下一次落在次日时结束。
        let mut t = task(RepeatMode::Daily);
        t.ends_on = Some("2026-10-05".to_string());
        t.next_trigger = "2026-10-05T09:00:00".to_string();
        assert!(!apply_end_condition(&mut t));
        assert!(!t.is_paused);
        t.next_trigger = "2026-10-06T09:00:00".to_string();
        assert!(apply_end_condition(&mut t));
        assert!(t.is_paused);
        assert_eq!(describe_end(&t).as_deref(), Some("到 2026-10-05 为止"));
    }

    #[test]
    fn sanitize_normalizes_end_condition() {
        let mut t = task(RepeatMode::Daily);
        t.ends_on = Some(" 2026-12-31T00:00:00 ".to_string());
        t.remaining_count = Some(-3);
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.ends_on.as_deref(), Some("2026-12-31"));
        assert_eq!(t.remaining_count, Some(0));

        t.ends_on = Some("  ".to_string());
        t.remaining_count = Some(MAX_REPEAT_COUNT + 1);
        sanitize_recurring_task(&mut t).unwrap();
        assert_eq!(t.ends_on, None);
        assert_eq!(t.remaining_count, Some(MAX_REPEAT_COUNT));

        t.ends_on = Some("年底".to_string());
        assert!(sanitize_recurring_task(&mut t).is_err());
    }

    #[test]
    fn upcoming_triggers_stop_at_end_condition() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-10-05T09:00:00".to_string();
        t.ends_on = Some("2026-10-07".to_string());
        let times = upcoming_triggers(&t, dt("2026-10-31T23:59"), 50).unwrap();
        assert_eq!(
            times,
            vec![
                "2026-10-05T09:00:00",
                "2026-10-06T09:00:00",
                "2026-10-07T09:00:00"
            ]
        );

        t.ends_on = None;
        t.remaining_count = Some(2);
        assert_eq!(
            upcoming_triggers(&t, dt("2026-10-31T23:59"), 50)
                .unwrap()
                .len(),
            2
        );
        t.remaining_count = Some(0);
        assert!(upcoming_triggers(&t, dt("2026-10-31T23:59"), 50)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn triggering_consumes_count_and_respects_end_date() {
        let mut t = task(RepeatMode::Daily);
        t.remaining_count = Some(2);
        t.next_trigger = "2026-10-05T09:00:00".to_string();
        assert!(!advance_after_trigger(&mut t, dt("2026-10-05T09:00")).unwrap());
        assert_eq!(t.remaining_count, Some(1));
        assert_eq!(t.next_trigger, "2026-10-06T09:00:00");
        assert_eq!(t.last_triggered.as_deref(), Some("2026-10-05T09:00:00"));
        assert!(!t.is_paused);
        // 最后一次：触发后次数为 0，写入暂停。
        assert!(advance_after_trigger(&mut t, dt("2026-10-06T09:00")).unwrap());
        assert_eq!(t.remaining_count, Some(0));
        assert!(t.is_paused);

        let mut t = task(RepeatMode::Weekly);
        t.schedule_weekdays = Some(weekday_bit(1)); // 每周一
        t.ends_on = Some("2026-10-12".to_string());
        // 2026-10-05 周一触发后下一次是 10-12，仍在结束日期当天。
        assert!(!advance_after_trigger(&mut t, dt("2026-10-05T09:00")).unwrap());
        assert_eq!(t.next_trigger, "2026-10-12T09:00:00");
        assert!(advance_after_trigger(&mut t, dt("2026-10-12T09:00")).unwrap());
        assert_eq!(t.next_trigger, "2026-10-19T09:00:00");
        assert!(t.is_paused);
    }

    #[test]
    fn skipping_does_not_consume_count_but_can_pass_end_date() {
        let mut t = task(RepeatMode::Daily);
        t.remaining_count = Some(3);
        t.ends_on = Some("2026-10-06".to_string());
        t.next_trigger = "2026-10-05T09:00:00".to_string();
        t.next_trigger = skipped_trigger(&t, dt("2026-10-04T12:00")).unwrap();
        assert_eq!(t.next_trigger, "2026-10-06T09:00:00");
        assert_eq!(t.remaining_count, Some(3));
        assert!(!apply_end_condition(&mut t));
        t.next_trigger = skipped_trigger(&t, dt("2026-10-04T12:00")).unwrap();
        assert!(apply_end_condition(&mut t));
    }

    #[test]
    fn temp_reminder_replaces_the_nearest_occurrence() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-11-05T09:00:00".to_string();
        // 提前与推迟都替代当天 9:00。
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-05T08:45"))
                .unwrap()
                .as_deref(),
            Some("2026-11-05T09:00:00")
        );
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-05T09:30"))
                .unwrap()
                .as_deref(),
            Some("2026-11-05T09:00:00")
        );
        // 隔几天的临时提醒替代那一天的常规提醒。
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-07T08:30"))
                .unwrap()
                .as_deref(),
            Some("2026-11-07T09:00:00")
        );
        // 距离相同取较早的一次。
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-05T21:00"))
                .unwrap()
                .as_deref(),
            Some("2026-11-05T09:00:00")
        );
        // 早于下次触发很多时，替代的仍是下次触发。
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-04T20:00"))
                .unwrap()
                .as_deref(),
            Some("2026-11-05T09:00:00")
        );
    }

    #[test]
    fn temp_reminder_target_respects_end_conditions_and_pause() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-11-05T09:00:00".to_string();
        t.ends_on = Some("2026-11-05".to_string());
        // 结束日期之后没有常规提醒，只能替代最后一次。
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-08T09:00"))
                .unwrap()
                .as_deref(),
            Some("2026-11-05T09:00:00")
        );
        t.ends_on = None;
        t.remaining_count = Some(2);
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-09T09:00"))
                .unwrap()
                .as_deref(),
            Some("2026-11-06T09:00:00")
        );
        t.is_paused = true;
        assert_eq!(
            temp_replace_target(&t, dt("2026-11-05T08:45")).unwrap(),
            None
        );
        let unknown = task(RepeatMode::parse("BIWEEKLY"));
        assert_eq!(
            temp_replace_target(&unknown, dt("2026-11-05T08:45")).unwrap(),
            None
        );
    }

    #[test]
    fn consuming_the_replaced_occurrence_moves_past_it_and_counts() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-11-05T09:00:00".to_string();
        t.temp_trigger = Some("2026-11-05T08:45:00".to_string());
        t.temp_replaces = Some("2026-11-05T09:00:00".to_string());
        t.remaining_count = Some(3);
        assert!(next_is_replaced(&t));
        // 8:45 临时提醒触发时，从原定的 9:00 往后推算。
        assert!(!consume_replaced_occurrence(&mut t, dt("2026-11-05T08:45")).unwrap());
        assert_eq!(t.next_trigger, "2026-11-06T09:00:00");
        assert_eq!(t.remaining_count, Some(2));
        assert_eq!(t.last_triggered, None);
        assert!(!next_is_replaced(&t));
        // 替代最后一次后结束（写入暂停）。
        t.remaining_count = Some(1);
        assert!(consume_replaced_occurrence(&mut t, dt("2026-11-06T09:00")).unwrap());
        assert!(t.is_paused);
    }

    #[test]
    fn next_alert_time_prefers_the_earlier_temp_reminder() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-11-05T09:00:00".to_string();
        assert_eq!(next_alert_time(&t), Some(dt("2026-11-05T09:00")));
        t.temp_trigger = Some("2026-11-04T18:00:00".to_string());
        assert_eq!(next_alert_time(&t), Some(dt("2026-11-04T18:00")));
        // 替代的那一次不算；暂停时临时提醒照常。
        t.temp_trigger = Some("2026-11-05T09:30:00".to_string());
        t.temp_replaces = Some("2026-11-05T09:00:00".to_string());
        assert_eq!(next_alert_time(&t), Some(dt("2026-11-05T09:30")));
        t.temp_replaces = None;
        assert_eq!(next_alert_time(&t), Some(dt("2026-11-05T09:00")));
        t.is_paused = true;
        assert_eq!(next_alert_time(&t), Some(dt("2026-11-05T09:30")));
    }

    #[test]
    fn preview_swaps_the_replaced_occurrence_for_the_temp_reminder() {
        let mut t = task(RepeatMode::Daily);
        t.next_trigger = "2026-11-05T09:00:00".to_string();
        let times = vec![
            "2026-11-05T09:00:00".to_string(),
            "2026-11-06T09:00:00".to_string(),
        ];
        let until = dt("2026-11-06T23:59");
        assert_eq!(
            with_temp_reminder(&t, times.clone(), until),
            (times.clone(), None)
        );
        t.temp_trigger = Some("2026-11-05T08:45:00".to_string());
        t.temp_replaces = Some("2026-11-05T09:00:00".to_string());
        assert_eq!(
            with_temp_reminder(&t, times.clone(), until),
            (
                vec![
                    "2026-11-05T08:45:00".to_string(),
                    "2026-11-06T09:00:00".to_string()
                ],
                Some("2026-11-05T08:45:00".to_string())
            )
        );
        // 不替代时多一次；超出预估范围的不加入。
        t.temp_replaces = None;
        assert_eq!(with_temp_reminder(&t, times.clone(), until).0.len(), 3);
        t.temp_trigger = Some("2026-11-08T08:45:00".to_string());
        assert_eq!(with_temp_reminder(&t, times.clone(), until), (times, None));
    }

    fn workday_only(mut t: RecurringTask) -> RecurringTask {
        let mut options = t.repeat_options.clone().unwrap_or_default();
        options.set_bool(RepeatOptions::WORKDAY_ONLY, true);
        t.repeat_options = Some(options);
        t
    }

    #[test]
    fn workday_only_skips_holidays_in_every_supported_mode() {
        // 每天 + 仅工作日：与“法定工作日”模式一致（含调休上班的周日）。
        let daily = workday_only(task(RepeatMode::Daily));
        assert_eq!(next(&daily, "2026-09-18T10:00"), "2026-09-20T09:00:00");
        assert_eq!(next(&daily, "2026-09-30T10:00"), "2026-10-08T09:00:00");

        // 每周一、三、五：国庆期间的 2、5、7 日跳过。
        let mut weekly = task(RepeatMode::Weekly);
        weekly.schedule_weekdays = Some(weekday_bit(1) | weekday_bit(3) | weekday_bit(5));
        let weekly = workday_only(weekly);
        assert_eq!(next(&weekly, "2026-09-30T10:00"), "2026-10-09T09:00:00");

        // 每月 1 号：10 月 1 日国庆、11 月 1 日周日都跳过。
        let mut monthly = task(RepeatMode::Monthly);
        monthly.schedule_day = Some(1);
        let monthly = workday_only(monthly);
        assert_eq!(next(&monthly, "2026-09-15T10:00"), "2026-12-01T09:00:00");

        // 区间间隔：节假日整天不提醒，下一个工作日从开始时间起。
        let mut interval = task(RepeatMode::IntervalRange);
        interval.schedule_time = None;
        interval.start_time = Some("09:00".to_string());
        interval.end_time = Some("18:00".to_string());
        let interval = workday_only(interval);
        assert_eq!(next(&interval, "2026-09-30T17:30"), "2026-10-08T09:00:00");
        assert_eq!(next(&interval, "2026-10-08T09:00"), "2026-10-08T10:00:00");

        // Cron：每天 9 点，与每天一致。
        let mut cron = task(RepeatMode::Cron);
        cron.schedule_time = None;
        cron.cron_expression = Some("0 9 * * *".to_string());
        let cron = workday_only(cron);
        assert_eq!(next(&cron, "2026-09-30T10:00"), "2026-10-08T09:00:00");

        // 没勾选时照常落在节假日。
        assert_eq!(
            next(&task(RepeatMode::Daily), "2026-09-30T10:00"),
            "2026-10-01T09:00:00"
        );
    }

    #[test]
    fn workday_only_rejects_rules_that_never_hit_a_workday() {
        // 只有周日：选在没有调休数据的年份（按周一至周五），两年内找不到工作日。
        // 不用临近年份，否则追加新一年的节假日数据（周日调休上班）后会找到工作日。
        let mut t = task(RepeatMode::Weekly);
        t.schedule_weekdays = Some(weekday_bit(7));
        let t = workday_only(t);
        let err = compute_next_trigger(&t, Some(dt("2040-01-01T10:00"))).unwrap_err();
        assert!(err.to_string().contains("法定工作日"));
    }

    #[test]
    fn workday_only_option_is_kept_only_where_supported() {
        let mut daily = workday_only(task(RepeatMode::Daily));
        sanitize_recurring_task(&mut daily).unwrap();
        assert!(is_workday_only(&daily));

        let mut workday = workday_only(task(RepeatMode::Workday));
        sanitize_recurring_task(&mut workday).unwrap();
        assert!(workday.repeat_options.is_none());

        // 不是 true 的值去掉。
        let mut odd = task(RepeatMode::Daily);
        let mut options = RepeatOptions::default();
        options
            .0
            .insert(RepeatOptions::WORKDAY_ONLY.to_string(), "yes".into());
        odd.repeat_options = Some(options);
        sanitize_recurring_task(&mut odd).unwrap();
        assert!(odd.repeat_options.is_none());
    }

    #[test]
    fn workday_only_does_not_fire_on_a_holiday_occurrence() {
        let mut t = workday_only(task(RepeatMode::Daily));
        // 旧版本设备把下次触发写成了国庆当天。
        t.next_trigger = "2026-10-01T09:00:00".to_string();
        assert!(!should_trigger_now(&t, dt("2026-10-01T09:00")).unwrap());
        t.next_trigger = "2026-10-08T09:00:00".to_string();
        assert!(should_trigger_now(&t, dt("2026-10-08T09:00")).unwrap());
    }
}
