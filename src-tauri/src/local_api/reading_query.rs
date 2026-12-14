//! 阅读成长工具（v3.2.15）用到的纯函数：日期、连续天数、计划默认周期与进度、年度统计、书名匹配。
//!
//! 规则与前端 `src/workbench/apps/reading/logic.ts` 一致，两边都跑
//! `src/workbench/apps/reading/testdata/progress-cases.json` 的用例，改规则时两边一起改。

use std::collections::{HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use task_reminder_core::reading::{ReadingBook, ReadingLog, ReadingPlan};

pub const CATEGORY_LABELS: &[(&str, &str)] = &[
    ("picture", "绘本"),
    ("children", "童书"),
    ("literature", "文学"),
    ("science", "科普"),
    ("history", "历史"),
    ("social", "社科"),
    ("growth", "成长"),
    ("language", "外语"),
    ("study", "教辅"),
    ("other", "其他"),
];

pub const STATUS_LABELS: &[(&str, &str)] = &[
    ("want", "想读"),
    ("reading", "在读"),
    ("finished", "读完"),
    ("abandoned", "放弃"),
];

pub const PERIOD_LABELS: &[(&str, &str)] =
    &[("week", "每周"), ("month", "每月"), ("custom", "自定义")];

fn label_of(table: &[(&str, &'static str)], key: &str) -> &'static str {
    table
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| *label)
        .unwrap_or("其他")
}

pub fn category_label(key: &str) -> &'static str {
    label_of(CATEGORY_LABELS, key)
}

pub fn status_label(key: &str) -> &'static str {
    label_of(STATUS_LABELS, key)
}

pub fn period_label(key: &str) -> &'static str {
    label_of(PERIOD_LABELS, key)
}

/// 按 key 或中文名取值（如 `finished` / `读完`），不认识时为 None。
pub fn key_of(table: &[(&'static str, &str)], value: &str) -> Option<&'static str> {
    let value = value.trim();
    table
        .iter()
        .find(|(key, label)| key.eq_ignore_ascii_case(value) || *label == value)
        .map(|(key, _)| *key)
}

// ---------- 日期 ----------

pub fn parse_ymd(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()
}

pub fn ymd(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn add_days(value: &str, days: i64) -> String {
    parse_ymd(value)
        .map(|date| ymd(date + Duration::days(days)))
        .unwrap_or_else(|| value.to_string())
}

/// `b - a` 的天数。
pub fn diff_days(a: &str, b: &str) -> i64 {
    match (parse_ymd(a), parse_ymd(b)) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 0,
    }
}

/// 周期的默认起止：每周为本周一到周日，每月为本月 1 日到月底，自定义为今天起 30 天。
pub fn default_range(period: &str, today: &str) -> (String, String) {
    let Some(date) = parse_ymd(today) else {
        return (today.to_string(), today.to_string());
    };
    match period {
        "week" => {
            let start = date - Duration::days(i64::from(date.weekday().num_days_from_monday()));
            (ymd(start), ymd(start + Duration::days(6)))
        }
        "month" => {
            let start = date.with_day(1).unwrap_or(date);
            let next = if date.month() == 12 {
                NaiveDate::from_ymd_opt(date.year() + 1, 1, 1)
            } else {
                NaiveDate::from_ymd_opt(date.year(), date.month() + 1, 1)
            }
            .unwrap_or(date);
            (ymd(start), ymd(next - Duration::days(1)))
        }
        _ => (today.to_string(), add_days(today, 29)),
    }
}

/// 默认计划名：“12 月阅读计划”“12/8–12/14 周计划”“阅读计划”。
pub fn default_plan_title(period: &str, start: &str, end: &str) -> String {
    let (Some(s), Some(e)) = (parse_ymd(start), parse_ymd(end)) else {
        return "阅读计划".to_string();
    };
    match period {
        "month" => format!("{} 月阅读计划", s.month()),
        "week" => format!("{}/{}–{}/{} 周计划", s.month(), s.day(), e.month(), e.day()),
        _ => "阅读计划".to_string(),
    }
}

// ---------- 统计 ----------

fn in_range(date: &str, from: &str, to: &str) -> bool {
    date >= from && date <= to
}

pub fn minutes_between(logs: &[ReadingLog], from: &str, to: &str) -> i64 {
    logs.iter()
        .filter(|log| in_range(&log.read_on, from, to))
        .map(|log| i64::from(log.minutes))
        .sum()
}

pub fn days_between(logs: &[ReadingLog], from: &str, to: &str) -> i64 {
    logs.iter()
        .filter(|log| in_range(&log.read_on, from, to))
        .map(|log| log.read_on.as_str())
        .collect::<HashSet<_>>()
        .len() as i64
}

/// 连续阅读天数：今天读过从今天算起，否则算到昨天为止（今天还有机会）。返回 (天数, 今天是否读过)。
pub fn streak_of(days: &HashSet<&str>, today: &str) -> (i64, bool) {
    let read_today = days.contains(today);
    let mut cursor = if read_today {
        today.to_string()
    } else {
        add_days(today, -1)
    };
    let mut count = 0;
    while days.contains(cursor.as_str()) {
        count += 1;
        cursor = add_days(&cursor, -1);
    }
    (count, read_today)
}

pub fn streak(logs: &[ReadingLog], today: &str) -> (i64, bool) {
    let days: HashSet<&str> = logs.iter().map(|log| log.read_on.as_str()).collect();
    streak_of(&days, today)
}

/// 某年每月的分钟与天数（下标 0 为 1 月）、全年合计分钟与天数。
pub fn year_months(logs: &[ReadingLog], year: i32) -> (Vec<(i64, i64)>, i64, i64) {
    let prefix = format!("{year}-");
    let mut months = vec![(0i64, 0i64); 12];
    let mut seen = HashSet::new();
    for log in logs.iter().filter(|log| log.read_on.starts_with(&prefix)) {
        let month: usize = log
            .read_on
            .get(5..7)
            .and_then(|m| m.parse().ok())
            .unwrap_or(0);
        if !(1..=12).contains(&month) {
            continue;
        }
        months[month - 1].0 += i64::from(log.minutes);
        if seen.insert(log.read_on.as_str()) {
            months[month - 1].1 += 1;
        }
    }
    let minutes = months.iter().map(|(m, _)| m).sum();
    (months, minutes, seen.len() as i64)
}

/// 书最近读到的页码（取最新一条带页码的记录）。
pub fn last_page(book_id: &str, logs: &[ReadingLog]) -> Option<i32> {
    logs.iter()
        .filter(|log| log.book_id.as_deref() == Some(book_id) && log.page_to.is_some())
        .max_by(|a, b| {
            a.read_on
                .cmp(&b.read_on)
                .then_with(|| a.created_at.cmp(&b.created_at))
        })
        .and_then(|log| log.page_to)
}

// ---------- 计划进度 ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanProgress {
    /// `upcoming` / `active` / `ended`
    pub phase: &'static str,
    pub total_days: i64,
    /// 已经过去的天数（不含今天；结束后等于总天数）。
    pub past_days: i64,
    /// 剩余天数（含今天）。
    pub remaining_days: i64,
    pub starts_in: i64,
    pub minutes: i64,
    pub target_minutes: Option<i64>,
    pub read_days: i64,
    pub target_days: Option<i64>,
    pub books_done: i64,
    pub books_total: i64,
    pub behind_days: i64,
    pub behind_books: i64,
    pub ahead_days: i64,
    pub achieved: bool,
}

fn div_ceil(a: i64, b: i64) -> i64 {
    (a + b - 1).div_euclid(b)
}

pub fn plan_progress(
    plan: &ReadingPlan,
    logs: &[ReadingLog],
    books: &[ReadingBook],
    today: &str,
) -> PlanProgress {
    let start = plan.start_date.as_str();
    let end = plan.end_date.as_str();
    let total_days = diff_days(start, end) + 1;
    let phase = if today < start {
        "upcoming"
    } else if today > end {
        "ended"
    } else {
        "active"
    };
    let past_days = match phase {
        "upcoming" => 0,
        "ended" => total_days,
        _ => diff_days(start, today),
    };
    let remaining_days = match phase {
        "ended" => 0,
        "upcoming" => total_days,
        _ => total_days - past_days,
    };
    let minutes = minutes_between(logs, start, end);
    let read_days = days_between(logs, start, end);
    let daily = plan.daily_minutes.filter(|m| *m > 0).map(i64::from);
    let weekly = plan.weekly_days.filter(|d| *d > 0).map(i64::from);
    let target_minutes = daily.map(|d| d * total_days);
    let target_days = match (weekly, daily) {
        (Some(w), _) => Some(div_ceil(total_days * w, 7)),
        (None, Some(_)) => Some(total_days),
        _ => None,
    };

    let by_id: HashMap<&str, &ReadingBook> = books.iter().map(|b| (b.id.as_str(), b)).collect();
    let plan_books: Vec<_> = plan
        .books
        .iter()
        .filter(|item| by_id.contains_key(item.book_id.as_str()))
        .collect();
    let books_total = plan_books.len() as i64;
    let finished = |id: &str| by_id.get(id).is_some_and(|b| b.status == "finished");
    let books_done = plan_books.iter().filter(|i| finished(&i.book_id)).count() as i64;

    // 只按已经过去的天数比较（今天还没读不算落后）。今天读的已计入，可以抵消。
    let mut behind_days = 0;
    let mut ahead_days = 0;
    if let Some(daily) = daily {
        let deficit = daily * past_days - minutes;
        if deficit > 0 {
            behind_days = div_ceil(deficit, daily);
        } else {
            ahead_days = (-deficit).div_euclid(daily);
        }
    }
    if target_days.is_some() {
        let expected = match weekly {
            Some(w) => (past_days * w).div_euclid(7),
            None => past_days,
        };
        behind_days = behind_days.max(expected - read_days);
    }
    let mut behind_books = 0;
    if books_total > 0 {
        let expected = (books_total * past_days).div_euclid(total_days.max(1));
        let overdue = plan_books
            .iter()
            .filter(|i| i.due.as_deref().is_some_and(|due| due < today) && !finished(&i.book_id))
            .count() as i64;
        behind_books = 0.max(expected - books_done).max(overdue);
    }
    if behind_days > 0 || behind_books > 0 {
        ahead_days = 0;
    }
    let achieved = phase == "ended"
        && target_minutes.is_none_or(|t| minutes >= t)
        && target_days.is_none_or(|t| read_days >= t)
        && books_done >= books_total
        && (target_minutes.is_some() || target_days.is_some() || books_total > 0);
    PlanProgress {
        phase,
        total_days,
        past_days,
        remaining_days,
        starts_in: if phase == "upcoming" {
            diff_days(today, start)
        } else {
            0
        },
        minutes,
        target_minutes,
        read_days,
        target_days,
        books_done,
        books_total,
        behind_days: behind_days.max(0),
        behind_books,
        ahead_days,
        achieved,
    }
}

/// 进度一句话：“落后 2 天 · 落后 1 本”“超前 1 天”“按计划进行”。
pub fn pace_text(progress: &PlanProgress) -> String {
    match progress.phase {
        "upcoming" => return format!("{} 天后开始", progress.starts_in),
        "ended" => {
            return if progress.achieved {
                "已达成"
            } else {
                "已结束"
            }
            .to_string()
        }
        _ => {}
    }
    let mut parts = Vec::new();
    if progress.behind_days > 0 {
        parts.push(format!("落后 {} 天", progress.behind_days));
    }
    if progress.behind_books > 0 {
        parts.push(format!("落后 {} 本", progress.behind_books));
    }
    if !parts.is_empty() {
        return parts.join(" · ");
    }
    if progress.ahead_days > 0 {
        format!("超前 {} 天", progress.ahead_days)
    } else {
        "按计划进行".to_string()
    }
}

// ---------- 书名匹配 ----------

/// 去掉书名号与空白、统一大小写后比较。
fn normalize_title(value: &str) -> String {
    value
        .chars()
        .filter(|c| !c.is_whitespace() && !"《》<>「」“”\"'".contains(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub enum BookMatch<'a> {
    Found(&'a ReadingBook),
    /// 有多本都匹配（列出候选书名）。
    Ambiguous(Vec<&'a ReadingBook>),
    /// 没有匹配；附上相近的书（书名有共同的字）。
    Missing(Vec<&'a ReadingBook>),
}

/// 按书名找书：完全相同（忽略书名号与空白）优先，其次唯一包含。
pub fn match_book<'a>(books: &'a [ReadingBook], title: &str) -> BookMatch<'a> {
    let wanted = normalize_title(title);
    if wanted.is_empty() {
        return BookMatch::Missing(Vec::new());
    }
    let exact: Vec<_> = books
        .iter()
        .filter(|b| normalize_title(&b.title) == wanted)
        .collect();
    match exact.len() {
        1 => return BookMatch::Found(exact[0]),
        n if n > 1 => return BookMatch::Ambiguous(exact),
        _ => {}
    }
    let partial: Vec<_> = books
        .iter()
        .filter(|b| {
            let name = normalize_title(&b.title);
            name.contains(&wanted) || wanted.contains(&name)
        })
        .collect();
    match partial.len() {
        1 => BookMatch::Found(partial[0]),
        0 => {
            let chars: HashSet<char> = wanted.chars().collect();
            let mut near: Vec<(usize, &ReadingBook)> = books
                .iter()
                .map(|b| {
                    let shared = normalize_title(&b.title)
                        .chars()
                        .collect::<HashSet<_>>()
                        .intersection(&chars)
                        .count();
                    (shared, b)
                })
                .filter(|(shared, _)| *shared > 0)
                .collect();
            near.sort_by_key(|item| std::cmp::Reverse(item.0));
            BookMatch::Missing(near.into_iter().take(5).map(|(_, b)| b).collect())
        }
        _ => BookMatch::Ambiguous(partial),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use task_reminder_core::reading::ReadingPlanBook;

    const CASES: &str =
        include_str!("../../../src/workbench/apps/reading/testdata/progress-cases.json");

    fn log(read_on: &str, minutes: i32, index: usize) -> ReadingLog {
        ReadingLog {
            id: format!("l{index}"),
            book_id: None,
            book_title: String::new(),
            read_on: read_on.to_string(),
            minutes,
            page_to: None,
            note: String::new(),
            together: false,
            recorded_by: "u".into(),
            recorded_by_name: String::new(),
            created_at: String::new(),
        }
    }

    pub(crate) fn book(id: &str, title: &str, status: &str) -> ReadingBook {
        ReadingBook {
            id: id.to_string(),
            title: title.to_string(),
            author: String::new(),
            total_pages: None,
            category: "other".into(),
            status: status.to_string(),
            started_on: None,
            finished_on: None,
            rating: None,
            review: String::new(),
            cover: None,
            created_by: String::new(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    fn opt(value: &Value) -> Option<i64> {
        value.as_i64()
    }

    #[test]
    fn shared_cases_pass() {
        let cases: Value = serde_json::from_str(CASES).unwrap();

        for (key, label) in cases["labels"]["categories"].as_object().unwrap() {
            assert_eq!(category_label(key), label.as_str().unwrap(), "分类 {key}");
        }
        for (key, label) in cases["labels"]["statuses"].as_object().unwrap() {
            assert_eq!(status_label(key), label.as_str().unwrap(), "状态 {key}");
        }

        for case in cases["streak"].as_array().unwrap() {
            let logs: Vec<_> = case["days"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, d)| log(d.as_str().unwrap(), 10, i))
                .collect();
            let (days, read_today) = streak(&logs, case["today"].as_str().unwrap());
            assert_eq!(
                days,
                case["expect"]["days"].as_i64().unwrap(),
                "{}",
                case["name"]
            );
            assert_eq!(read_today, case["expect"]["readToday"].as_bool().unwrap());
        }

        for case in cases["ranges"].as_array().unwrap() {
            let period = case["period"].as_str().unwrap();
            let (start, end) = default_range(period, case["today"].as_str().unwrap());
            assert_eq!(start, case["expect"]["start"].as_str().unwrap(), "{case}");
            assert_eq!(end, case["expect"]["end"].as_str().unwrap(), "{case}");
            assert_eq!(
                default_plan_title(period, &start, &end),
                case["expect"]["title"].as_str().unwrap()
            );
        }

        for case in cases["plans"].as_array().unwrap() {
            let p = &case["plan"];
            let plan = ReadingPlan {
                id: "p".into(),
                title: String::new(),
                period: p["period"].as_str().unwrap().into(),
                start_date: p["startDate"].as_str().unwrap().into(),
                end_date: p["endDate"].as_str().unwrap().into(),
                daily_minutes: p["dailyMinutes"].as_i64().map(|v| v as i32),
                weekly_days: p["weeklyDays"].as_i64().map(|v| v as i32),
                books: serde_json::from_value::<Vec<ReadingPlanBook>>(p["books"].clone()).unwrap(),
                note: String::new(),
                created_by: String::new(),
                created_by_name: String::new(),
                created_at: String::new(),
                updated_at: String::new(),
            };
            let books: Vec<_> = case["books"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| book(b[0].as_str().unwrap(), "书", b[1].as_str().unwrap()))
                .collect();
            let logs: Vec<_> = case["logs"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(i, l)| log(l[0].as_str().unwrap(), l[1].as_i64().unwrap() as i32, i))
                .collect();
            let got = plan_progress(&plan, &logs, &books, case["today"].as_str().unwrap());
            let e = &case["expect"];
            let name = case["name"].as_str().unwrap();
            assert_eq!(got.phase, e["phase"].as_str().unwrap(), "{name}");
            assert_eq!(got.total_days, e["totalDays"].as_i64().unwrap(), "{name}");
            assert_eq!(got.past_days, e["pastDays"].as_i64().unwrap(), "{name}");
            assert_eq!(
                got.remaining_days,
                e["remainingDays"].as_i64().unwrap(),
                "{name}"
            );
            assert_eq!(got.starts_in, e["startsIn"].as_i64().unwrap(), "{name}");
            assert_eq!(got.minutes, e["minutes"].as_i64().unwrap(), "{name}");
            assert_eq!(got.target_minutes, opt(&e["targetMinutes"]), "{name}");
            assert_eq!(got.read_days, e["readDays"].as_i64().unwrap(), "{name}");
            assert_eq!(got.target_days, opt(&e["targetDays"]), "{name}");
            assert_eq!(got.books_done, e["booksDone"].as_i64().unwrap(), "{name}");
            assert_eq!(got.books_total, e["booksTotal"].as_i64().unwrap(), "{name}");
            assert_eq!(got.behind_days, e["behindDays"].as_i64().unwrap(), "{name}");
            assert_eq!(
                got.behind_books,
                e["behindBooks"].as_i64().unwrap(),
                "{name}"
            );
            assert_eq!(got.ahead_days, e["aheadDays"].as_i64().unwrap(), "{name}");
            assert_eq!(got.achieved, e["achieved"].as_bool().unwrap(), "{name}");
            assert_eq!(pace_text(&got), e["pace"].as_str().unwrap(), "{name}");
        }
    }

    #[test]
    fn books_match_by_title() {
        let books = vec![
            book("1", "小王子", "reading"),
            book("2", "哈利·波特与魔法石", "want"),
            book("3", "哈利·波特与密室", "want"),
            book("4", "The Little Prince", "want"),
        ];
        assert!(matches!(match_book(&books, "《小王子》"), BookMatch::Found(b) if b.id == "1"));
        assert!(
            matches!(match_book(&books, "the little prince"), BookMatch::Found(b) if b.id == "4")
        );
        assert!(matches!(match_book(&books, "魔法石"), BookMatch::Found(b) if b.id == "2"));
        assert!(
            matches!(match_book(&books, "哈利·波特"), BookMatch::Ambiguous(list) if list.len() == 2)
        );
        match match_book(&books, "小王子2") {
            BookMatch::Found(b) => assert_eq!(b.id, "1"),
            other => panic!("{other:?}"),
        }
        match match_book(&books, "王子与贫儿") {
            BookMatch::Missing(near) => assert_eq!(near[0].id, "1"),
            other => panic!("{other:?}"),
        }
        assert_eq!(match_book(&books, " "), BookMatch::Missing(Vec::new()));
    }

    #[test]
    fn year_and_labels() {
        let logs = vec![
            log("2026-01-03", 20, 0),
            log("2026-01-03", 10, 1),
            log("2026-02-01", 15, 2),
            log("2025-12-31", 99, 3),
        ];
        let (months, minutes, days) = year_months(&logs, 2026);
        assert_eq!(months[0], (30, 1));
        assert_eq!(months[1], (15, 1));
        assert_eq!((minutes, days), (45, 2));
        assert_eq!(key_of(STATUS_LABELS, "读完"), Some("finished"));
        assert_eq!(key_of(CATEGORY_LABELS, "Science"), Some("science"));
        assert_eq!(key_of(PERIOD_LABELS, "每月"), Some("month"));
        assert_eq!(key_of(STATUS_LABELS, "随便"), None);
        assert_eq!(period_label("week"), "每周");
    }
}
