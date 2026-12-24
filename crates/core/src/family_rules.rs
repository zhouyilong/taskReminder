//! 家庭日历的重复规则、提醒对象与提醒时刻（v3.2.27），全部是纯函数，服务端与桌面端共用。
//!
//! 与客户端的循环提醒（`recurrence/`）各算各的：那边围绕 `next_trigger` 推进，并依赖节假日数据。
//! 共同部分的约定相同：当月没有那一天取月末，农历小月没有三十取廿九，农历以 [`crate::lunar`] 为准。

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};

use crate::family::{
    format_date, format_datetime, parse_date, parse_time, FamilyCompletion, FamilyEntry,
    FamilyOccurrence, FamilyPerson, FamilyRule, FREQ_DAILY, FREQ_LUNAR_YEARLY, FREQ_MONTHLY,
    FREQ_WEEKLY, FREQ_YEARLY, MAX_REMIND_MINUTES, OCCURRENCE_ONCE,
};
use crate::lunar;

/// 一次最多展开多少天。
pub const MAX_RANGE_DAYS: i64 = 400;
/// 往后找下一次最多找多少天（隔一年且遇农历闰月时约 385 天）。
const LOOKAHEAD_DAYS: i64 = 800;

/// 一次：`key` 为完成情况里的“哪一次”，`start` / `end` 为首尾两天（含）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub key: String,
    pub start: NaiveDate,
    pub end: NaiveDate,
}

/// 一个提醒时刻。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderPoint {
    pub occurrence: Occurrence,
    pub at: NaiveDateTime,
}

/// 待办当前要做的那一次。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoState {
    pub key: String,
    /// 没有日期的待办为空。
    pub date: Option<NaiveDate>,
}

fn monday_of(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

fn month_end_day(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    next.and_then(|date| date.pred_opt())
        .map_or(28, |date| date.day())
}

/// 某天是否符合重复规则（不看跳过的日期）。
fn rule_hits(rule: &FamilyRule, start: NaiveDate, date: NaiveDate) -> bool {
    if date < start
        || rule
            .until
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|until| date > until)
    {
        return false;
    }
    // 开始那天总是第一次（农历闰月开始时，按同名常规月推算会漏掉它）。
    if date == start {
        return true;
    }
    let interval = i64::from(rule.interval.max(1));
    match rule.freq.as_str() {
        FREQ_DAILY => true,
        FREQ_WEEKLY => {
            rule.weekdays.contains(&date.weekday().number_from_monday())
                && (monday_of(date) - monday_of(start)).num_days() / 7 % interval == 0
        }
        FREQ_MONTHLY => {
            let months = i64::from(date.year() - start.year()) * 12 + i64::from(date.month())
                - i64::from(start.month());
            months % interval == 0
                && date.day() == start.day().min(month_end_day(date.year(), date.month()))
        }
        FREQ_YEARLY => {
            date.month() == start.month()
                && date.day() == start.day().min(month_end_day(date.year(), date.month()))
        }
        FREQ_LUNAR_YEARLY => {
            let (Some(from), Some(to)) =
                (lunar::solar_to_lunar(start), lunar::solar_to_lunar(date))
            else {
                return false;
            };
            !to.is_leap
                && to.month == from.month
                && lunar::month_days(to.year, to.month, false)
                    .is_some_and(|days| to.day == from.day.min(days))
        }
        _ => false,
    }
}

/// 某天是否是这条重复内容的一次（含已跳过的）。
pub fn matches_rule(entry: &FamilyEntry, date: NaiveDate) -> bool {
    match (&entry.rule, entry.start()) {
        (Some(rule), Some(start)) => rule_hits(rule, start, date),
        _ => false,
    }
}

fn is_skipped(entry: &FamilyEntry, date: NaiveDate) -> bool {
    let text = format_date(date);
    entry.skipped_dates.contains(&text)
}

/// `key` 确实是这条内容现有的一次（没有被跳过）。
pub fn is_occurrence(entry: &FamilyEntry, key: &str) -> bool {
    if !entry.is_repeating() {
        return key == OCCURRENCE_ONCE;
    }
    parse_date(key).is_some_and(|date| {
        format_date(date) == key && matches_rule(entry, date) && !is_skipped(entry, date)
    })
}

/// 某一次的首尾两天。
pub fn occurrence_of(entry: &FamilyEntry, key: &str) -> Option<Occurrence> {
    let start = if entry.is_repeating() {
        parse_date(key)?
    } else {
        entry.start()?
    };
    Some(Occurrence {
        key: key.to_string(),
        start,
        end: start + Duration::days(entry.span_days()),
    })
}

/// 展开与 `[from, to]`（含首尾）有重叠的每一次，按先后排列；没有日期的返回空。
pub fn occurrences(entry: &FamilyEntry, from: NaiveDate, to: NaiveDate) -> Vec<Occurrence> {
    let Some(start) = entry.start() else {
        return Vec::new();
    };
    let to = to.min(from + Duration::days(MAX_RANGE_DAYS));
    let span = entry.span_days();
    if entry.rule.is_none() {
        let end = start + Duration::days(span);
        return if start <= to && end >= from {
            vec![Occurrence {
                key: OCCURRENCE_ONCE.to_string(),
                start,
                end,
            }]
        } else {
            Vec::new()
        };
    }
    let mut out = Vec::new();
    let mut date = (from - Duration::days(span)).max(start);
    while date <= to {
        if matches_rule(entry, date) && !is_skipped(entry, date) {
            out.push(Occurrence {
                key: format_date(date),
                start: date,
                end: date + Duration::days(span),
            });
        }
        date += Duration::days(1);
    }
    out
}

/// 某天或之前最近的一次（只用于重复内容）。
fn latest_until(entry: &FamilyEntry, date: NaiveDate) -> Option<NaiveDate> {
    let start = entry.start()?;
    let mut day = match entry
        .rule
        .as_ref()
        .and_then(|rule| rule.until.as_deref())
        .and_then(parse_date)
    {
        Some(until) => date.min(until),
        None => date,
    };
    let limit = start.max(day - Duration::days(LOOKAHEAD_DAYS));
    while day >= limit {
        if matches_rule(entry, day) && !is_skipped(entry, day) {
            return Some(day);
        }
        day -= Duration::days(1);
    }
    None
}

/// 待办当前要做的那一次；已经做完（或重复已结束）时为 None。
///
/// 重复的只看最近到期的一次：没做就是它，更早的算错过；做了则是之后第一次还没做的。
pub fn current_todo(
    entry: &FamilyEntry,
    is_done: impl Fn(&str) -> bool,
    today: NaiveDate,
) -> Option<TodoState> {
    if !entry.is_repeating() {
        return (!is_done(OCCURRENCE_ONCE)).then(|| TodoState {
            key: OCCURRENCE_ONCE.to_string(),
            date: entry.start(),
        });
    }
    if let Some(date) = latest_until(entry, today) {
        let key = format_date(date);
        if !is_done(&key) {
            return Some(TodoState {
                key,
                date: Some(date),
            });
        }
    }
    let mut day = entry.start()?.max(today + Duration::days(1));
    let limit = day + Duration::days(LOOKAHEAD_DAYS);
    while day <= limit {
        if matches_rule(entry, day) && !is_skipped(entry, day) {
            let key = format_date(day);
            if !is_done(&key) {
                return Some(TodoState {
                    key,
                    date: Some(day),
                });
            }
        }
        day += Duration::days(1);
    }
    None
}

/// 提醒谁（账号 ID）：相关的人里还在家且有账号的；一个都没有时提醒全家。
pub fn reminder_targets(entry: &FamilyEntry, people: &[FamilyPerson]) -> Vec<String> {
    let chosen: Vec<String> = people
        .iter()
        .filter(|person| entry.people.contains(&person.id))
        .filter_map(|person| person.active_user().map(str::to_string))
        .collect();
    if !chosen.is_empty() {
        return chosen;
    }
    people
        .iter()
        .filter_map(|person| person.active_user().map(str::to_string))
        .collect()
}

/// 某一次的开始时刻（全天为当天 0 点）。
pub fn starts_at(entry: &FamilyEntry, occurrence: &Occurrence) -> NaiveDateTime {
    occurrence.start.and_time(
        entry
            .start_time
            .as_deref()
            .and_then(parse_time)
            .unwrap_or(NaiveTime::MIN),
    )
}

/// 某一次的结束时刻：全天到最后一天结束；只有开始时间的日程按 1 小时算；待办为截止时刻。
pub fn ends_at(entry: &FamilyEntry, occurrence: &Occurrence) -> NaiveDateTime {
    if entry.is_all_day() {
        return (occurrence.end + Duration::days(1)).and_time(NaiveTime::MIN);
    }
    if entry.is_todo() {
        return starts_at(entry, occurrence);
    }
    match entry.end_time.as_deref().and_then(parse_time) {
        Some(end) => occurrence.end.and_time(end),
        None => starts_at(entry, occurrence) + Duration::hours(1),
    }
}

fn points_of(entry: &FamilyEntry, occurrence: &Occurrence) -> Vec<NaiveDateTime> {
    let start = starts_at(entry, occurrence);
    let mut points: Vec<NaiveDateTime> = entry
        .reminders
        .iter()
        .map(|minutes| start - Duration::minutes(i64::from(*minutes)))
        .collect();
    points.sort_unstable();
    points
}

/// 落在 `[from, to]`（含首尾）内的提醒时刻，按先后排列。
pub fn reminder_points(
    entry: &FamilyEntry,
    from: NaiveDateTime,
    to: NaiveDateTime,
) -> Vec<ReminderPoint> {
    if entry.reminders.is_empty() || entry.deleted_at.is_some() {
        return Vec::new();
    }
    // 提醒最多提前 30 天，全天的最晚在当天 23:59。
    let first = from.date() - Duration::days(entry.span_days() + 1);
    let last = to.date() + Duration::days(i64::from(MAX_REMIND_MINUTES) / (24 * 60) + 1);
    let mut out: Vec<ReminderPoint> = occurrences(entry, first, last)
        .into_iter()
        .flat_map(|occurrence| {
            points_of(entry, &occurrence)
                .into_iter()
                .filter(|at| *at >= from && *at <= to)
                .map(|at| ReminderPoint {
                    occurrence: occurrence.clone(),
                    at,
                })
                .collect::<Vec<_>>()
        })
        .collect();
    out.sort_by_key(|point| point.at);
    out
}

/// 完成情况按“内容 ID + 哪一次”索引，只含已完成的。
#[derive(Debug, Default)]
pub struct DoneIndex<'a>(HashMap<(&'a str, &'a str), &'a FamilyCompletion>);

impl<'a> DoneIndex<'a> {
    pub fn new(completions: impl IntoIterator<Item = &'a FamilyCompletion>) -> Self {
        Self(
            completions
                .into_iter()
                .filter(|row| row.done_at.is_some())
                .map(|row| ((row.entry_id.as_str(), row.occurrence.as_str()), row))
                .collect(),
        )
    }

    pub fn get(&self, entry_id: &str, occurrence: &str) -> Option<&'a FamilyCompletion> {
        self.0.get(&(entry_id, occurrence)).copied()
    }

    pub fn is_done(&self, entry_id: &str, occurrence: &str) -> bool {
        self.get(entry_id, occurrence).is_some()
    }
}

/// 展开全部内容在一段日期内的每一次，带完成情况与提醒时刻，按开始时刻排列（全天的在前）。
pub fn expand<'a>(
    entries: impl IntoIterator<Item = &'a FamilyEntry>,
    done: &DoneIndex<'_>,
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> Vec<FamilyOccurrence> {
    let mut rows: Vec<(NaiveDateTime, bool, FamilyOccurrence)> = Vec::new();
    for entry in entries.into_iter().filter(|e| e.deleted_at.is_none()) {
        let latest = (entry.is_todo() && entry.is_repeating())
            .then(|| latest_until(entry, today))
            .flatten();
        for occurrence in occurrences(entry, from, to) {
            let completion = done.get(&entry.id, &occurrence.key);
            rows.push((
                starts_at(entry, &occurrence),
                !entry.is_all_day(),
                FamilyOccurrence {
                    entry_id: entry.id.clone(),
                    start_date: format_date(occurrence.start),
                    end_date: format_date(occurrence.end),
                    done_by: completion.and_then(|row| row.done_by.clone()),
                    done_at: completion.and_then(|row| row.done_at.clone()),
                    missed: completion.is_none() && latest.is_some_and(|d| occurrence.start < d),
                    remind_at: points_of(entry, &occurrence)
                        .into_iter()
                        .map(format_datetime)
                        .collect(),
                    occurrence: occurrence.key,
                },
            ));
        }
    }
    rows.sort_by(|a, b| {
        (a.0.date(), a.1, a.0, &a.2.entry_id).cmp(&(b.0.date(), b.1, b.0, &b.2.entry_id))
    });
    rows.into_iter().map(|(_, _, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::family::{sample, KIND_EVENT, KIND_TODO};

    fn ymd(text: &str) -> NaiveDate {
        parse_date(text).unwrap()
    }

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").unwrap()
    }

    fn repeating(kind: &str, start: &str, freq: &str) -> FamilyEntry {
        let mut entry = sample(kind, Some(start), None);
        entry.rule = Some(FamilyRule {
            freq: freq.into(),
            interval: 1,
            weekdays: Vec::new(),
            until: None,
        });
        entry
    }

    fn set_rule(entry: &mut FamilyEntry, interval: u32, weekdays: &[u32], until: Option<&str>) {
        let rule = entry.rule.as_mut().unwrap();
        rule.interval = interval;
        rule.weekdays = weekdays.to_vec();
        rule.until = until.map(Into::into);
    }

    fn keys(entry: &FamilyEntry, from: &str, to: &str) -> Vec<String> {
        occurrences(entry, ymd(from), ymd(to))
            .into_iter()
            .map(|o| o.key)
            .collect()
    }

    fn person(id: &str, user: Option<&str>) -> FamilyPerson {
        FamilyPerson {
            id: id.into(),
            user_id: user.map(Into::into),
            name: id.into(),
            color: "blue".into(),
            left_at: None,
            seq: 1,
            deleted_at: None,
        }
    }

    #[test]
    fn single_entry_overlaps_range() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.end_date = Some("2027-01-11".into());
        assert_eq!(keys(&entry, "2027-01-11", "2027-01-20"), vec!["once"]);
        assert!(keys(&entry, "2027-01-12", "2027-01-20").is_empty());
        assert!(keys(&sample(KIND_TODO, None, None), "2027-01-01", "2027-12-31").is_empty());
    }

    #[test]
    fn every_other_week_keeps_its_anchor() {
        // 2027-01-06 是周三；每两周的周三、五。
        let mut entry = repeating(KIND_EVENT, "2027-01-06", FREQ_WEEKLY);
        set_rule(&mut entry, 2, &[3, 5], None);
        assert_eq!(
            keys(&entry, "2027-01-01", "2027-02-05"),
            vec![
                "2027-01-06",
                "2027-01-08",
                "2027-01-20",
                "2027-01-22",
                "2027-02-03",
                "2027-02-05"
            ]
        );
        // 从中间开始展开，结果不变。
        assert_eq!(keys(&entry, "2027-01-10", "2027-01-21"), vec!["2027-01-20"]);
    }

    #[test]
    fn monthly_and_yearly_use_month_end() {
        let mut entry = repeating(KIND_EVENT, "2027-01-31", FREQ_MONTHLY);
        assert_eq!(
            keys(&entry, "2027-01-01", "2027-04-30"),
            vec!["2027-01-31", "2027-02-28", "2027-03-31", "2027-04-30"]
        );
        set_rule(&mut entry, 3, &[], None);
        assert_eq!(
            keys(&entry, "2027-02-01", "2027-08-01"),
            vec!["2027-04-30", "2027-07-31"]
        );
        let leap = repeating(KIND_EVENT, "2028-02-29", FREQ_YEARLY);
        assert_eq!(keys(&leap, "2029-01-01", "2029-12-31"), vec!["2029-02-28"]);
        assert_eq!(keys(&leap, "2032-01-01", "2032-12-31"), vec!["2032-02-29"]);
    }

    #[test]
    fn lunar_yearly_follows_the_lunar_table() {
        // 农历八月十五：2026-09-25、2027-09-15。
        let entry = repeating(KIND_EVENT, "2026-09-25", FREQ_LUNAR_YEARLY);
        assert_eq!(keys(&entry, "2027-01-01", "2027-12-31"), vec!["2027-09-15"]);

        // 每年都恰好一次；小月没有三十时取廿九。
        let start = (2020..2030)
            .find_map(|year| lunar::lunar_to_solar(year, 12, 30, false))
            .unwrap();
        let entry = repeating(KIND_EVENT, &format_date(start), FREQ_LUNAR_YEARLY);
        let first = lunar::solar_to_lunar(start).unwrap().year;
        let mut saw_short = false;
        for year in first + 1..first + 12 {
            let from = lunar::new_year(year).unwrap();
            let to = lunar::new_year(year + 1).unwrap() - Duration::days(1);
            let hits = occurrences(&entry, from, to);
            assert_eq!(hits.len(), 1, "{year}");
            assert_eq!(hits[0].start, to, "除夕");
            saw_short |= lunar::solar_to_lunar(to).unwrap().day == 29;
        }
        assert!(saw_short);
    }

    #[test]
    fn lunar_yearly_started_in_a_leap_month() {
        // 2025 年闰六月。开始那天本身算第一次，之后按常规六月。
        let start = lunar::lunar_to_solar(2025, 6, 5, true).unwrap();
        let entry = repeating(KIND_EVENT, &format_date(start), FREQ_LUNAR_YEARLY);
        let next = lunar::lunar_to_solar(2026, 6, 5, false).unwrap();
        assert_eq!(
            keys(&entry, &format_date(start), &format_date(next)),
            vec![format_date(start), format_date(next)]
        );
    }

    #[test]
    fn skipped_until_and_spans() {
        let mut entry = repeating(KIND_EVENT, "2027-01-01", FREQ_DAILY);
        set_rule(&mut entry, 1, &[], Some("2027-01-05"));
        entry.skipped_dates = vec!["2027-01-03".into()];
        assert_eq!(
            keys(&entry, "2026-12-01", "2027-02-01"),
            vec!["2027-01-01", "2027-01-02", "2027-01-04", "2027-01-05"]
        );
        assert!(is_occurrence(&entry, "2027-01-04"));
        assert!(!is_occurrence(&entry, "2027-01-03"));
        assert!(!is_occurrence(&entry, "2027-01-06"));
        assert!(!is_occurrence(&entry, "2027-1-4"));
        assert!(!is_occurrence(&entry, "once"));
        assert!(is_occurrence(&sample(KIND_TODO, None, None), "once"));

        // 跨天的重复日程：从中间那天开始也能展开到。
        let mut trip = repeating(KIND_EVENT, "2027-01-08", FREQ_WEEKLY);
        set_rule(&mut trip, 1, &[5], None);
        trip.end_date = Some("2027-01-10".into());
        let hits = occurrences(&trip, ymd("2027-01-17"), ymd("2027-01-18"));
        assert_eq!(hits.len(), 1);
        assert_eq!(
            (hits[0].start, hits[0].end),
            (ymd("2027-01-15"), ymd("2027-01-17"))
        );
    }

    #[test]
    fn range_is_capped() {
        let entry = repeating(KIND_EVENT, "2027-01-01", FREQ_DAILY);
        let hits = occurrences(&entry, ymd("2027-01-01"), ymd("2099-01-01"));
        assert_eq!(hits.len() as i64, MAX_RANGE_DAYS + 1);
    }

    #[test]
    fn repeating_todo_keeps_only_the_latest_missed_one() {
        let entry = repeating(KIND_TODO, "2027-01-01", FREQ_DAILY);
        let today = ymd("2027-01-05");
        let state =
            |done: &[&str]| current_todo(&entry, |key| done.contains(&key), today).map(|s| s.key);
        assert_eq!(state(&[]).as_deref(), Some("2027-01-05"));
        assert_eq!(state(&["2027-01-05"]).as_deref(), Some("2027-01-06"));
        assert_eq!(
            state(&["2027-01-05", "2027-01-06"]).as_deref(),
            Some("2027-01-07")
        );

        // 每周一次、这周的没做：到下一次之前一直是它。
        let mut weekly = repeating(KIND_TODO, "2027-01-06", FREQ_WEEKLY);
        set_rule(&mut weekly, 1, &[3], Some("2027-01-13"));
        let frozen = weekly.clone();
        let of = |done: &[&str], day: &str| {
            current_todo(&frozen, |key| done.contains(&key), ymd(day)).map(|s| s.key)
        };
        assert_eq!(of(&[], "2027-01-05").as_deref(), Some("2027-01-06"));
        assert_eq!(of(&[], "2027-01-12").as_deref(), Some("2027-01-06"));
        assert_eq!(of(&[], "2027-01-13").as_deref(), Some("2027-01-13"));
        // 结束后没做的仍留着，做了就没有了。
        assert_eq!(of(&[], "2027-03-01").as_deref(), Some("2027-01-13"));
        assert_eq!(of(&["2027-01-13"], "2027-03-01"), None);
        // 结束日期不是重复日、而且已经过去很久，仍能找到最后一次。
        set_rule(&mut weekly, 1, &[3], Some("2027-01-15"));
        assert_eq!(
            current_todo(&weekly, |_| false, ymd("2031-01-01")).map(|s| s.key),
            Some("2027-01-13".to_string())
        );
    }

    #[test]
    fn single_todo_state() {
        let undated = sample(KIND_TODO, None, None);
        let today = ymd("2027-01-05");
        assert_eq!(
            current_todo(&undated, |_| false, today),
            Some(TodoState {
                key: "once".into(),
                date: None
            })
        );
        assert_eq!(current_todo(&undated, |_| true, today), None);
    }

    #[test]
    fn targets_fall_back_to_the_whole_family() {
        let mut dad = person("dad", Some("u1"));
        let people =
            |dad: &FamilyPerson| vec![dad.clone(), person("mum", Some("u2")), person("kid", None)];
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        assert_eq!(reminder_targets(&entry, &people(&dad)), vec!["u1", "u2"]);
        entry.people = vec!["kid".into()];
        assert_eq!(reminder_targets(&entry, &people(&dad)), vec!["u1", "u2"]);
        entry.people = vec!["kid".into(), "dad".into()];
        assert_eq!(reminder_targets(&entry, &people(&dad)), vec!["u1"]);
        // 选中的人退出后，改为提醒还在的全家。
        dad.left_at = Some("2027-01-01T00:00:00.000Z".into());
        assert_eq!(reminder_targets(&entry, &people(&dad)), vec!["u2"]);
    }

    #[test]
    fn reminder_points_for_timed_and_all_day() {
        let mut timed = sample(KIND_EVENT, Some("2027-01-09"), Some("15:00"));
        timed.reminders = vec![1440, 30];
        let points = |entry: &FamilyEntry, from: &str, to: &str| {
            reminder_points(entry, at(from), at(to))
                .into_iter()
                .map(|p| p.at)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            points(&timed, "2027-01-01 00:00", "2027-01-31 00:00"),
            vec![at("2027-01-08 15:00"), at("2027-01-09 14:30")]
        );
        assert_eq!(
            points(&timed, "2027-01-09 14:30", "2027-01-09 14:30"),
            vec![at("2027-01-09 14:30")]
        );

        let mut all_day = repeating(KIND_EVENT, "2027-01-09", FREQ_YEARLY);
        // 当天 9:00、前一天 20:00、提前 3 天 9:00。
        all_day.reminders = vec![-540, 240, 3 * 1440 - 540];
        assert_eq!(
            points(&all_day, "2028-01-01 00:00", "2028-01-31 00:00"),
            vec![
                at("2028-01-06 09:00"),
                at("2028-01-08 20:00"),
                at("2028-01-09 09:00")
            ]
        );

        // 提前 30 天的也能找到；删除后没有提醒。
        timed.reminders = vec![MAX_REMIND_MINUTES];
        assert_eq!(
            points(&timed, "2026-12-10 00:00", "2026-12-11 00:00"),
            vec![at("2026-12-10 15:00")]
        );
        timed.deleted_at = Some("x".into());
        assert!(points(&timed, "2026-12-10 00:00", "2026-12-11 00:00").is_empty());
    }

    #[test]
    fn end_moments() {
        let occurrence = |entry: &FamilyEntry| occurrence_of(entry, "once").unwrap();
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), Some("15:00"));
        assert_eq!(ends_at(&entry, &occurrence(&entry)), at("2027-01-09 16:00"));
        entry.end_time = Some("15:30".into());
        assert_eq!(ends_at(&entry, &occurrence(&entry)), at("2027-01-09 15:30"));
        entry.end_date = Some("2027-01-10".into());
        assert_eq!(ends_at(&entry, &occurrence(&entry)), at("2027-01-10 15:30"));
        entry.start_time = None;
        assert_eq!(ends_at(&entry, &occurrence(&entry)), at("2027-01-11 00:00"));
    }

    #[test]
    fn expand_marks_done_missed_and_sorts() {
        let mut daily = repeating(KIND_TODO, "2027-01-01", FREQ_DAILY);
        daily.id = "daily-0001".into();
        daily.start_time = Some("21:00".into());
        daily.reminders = vec![0];
        let mut party = sample(KIND_EVENT, Some("2027-01-04"), None);
        party.id = "party-0001".into();
        let mut gone = sample(KIND_EVENT, Some("2027-01-04"), None);
        gone.deleted_at = Some("x".into());
        let completions = vec![
            FamilyCompletion {
                entry_id: "daily-0001".into(),
                occurrence: "2027-01-03".into(),
                done_by: Some("mum".into()),
                done_at: Some("2027-01-03T13:00:00.000Z".into()),
                seq: 3,
            },
            FamilyCompletion {
                entry_id: "daily-0001".into(),
                occurrence: "2027-01-04".into(),
                done_by: Some("mum".into()),
                done_at: None,
                seq: 4,
            },
        ];
        let done = DoneIndex::new(&completions);
        let entries = [daily, party, gone];
        let rows = expand(
            &entries,
            &done,
            ymd("2027-01-02"),
            ymd("2027-01-05"),
            ymd("2027-01-04"),
        );
        let view: Vec<_> = rows
            .iter()
            .map(|r| {
                (
                    r.start_date.as_str(),
                    r.entry_id.as_str(),
                    r.done_at.is_some(),
                    r.missed,
                )
            })
            .collect();
        assert_eq!(
            view,
            vec![
                ("2027-01-02", "daily-0001", false, true),
                ("2027-01-03", "daily-0001", true, false),
                ("2027-01-04", "party-0001", false, false),
                ("2027-01-04", "daily-0001", false, false),
                ("2027-01-05", "daily-0001", false, false),
            ]
        );
        assert_eq!(rows[0].remind_at, vec!["2027-01-02T21:00:00"]);
    }
}
