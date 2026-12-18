//! 本地接口的纯函数：时间解析、搜索、筛选排序、输出格式、日程与标签汇总（便于单测）。

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{json, Map, Value};

use crate::backup::describe_rule;
use crate::kinds::TaskStatus;
use crate::models::{RecurringTask, RepeatOptions, Task};
use crate::{recurrence, time};

/// 解析接口传入的时间：本地时间 `YYYY-MM-DDTHH:mm[:ss]`、空格分隔的写法，或带时区偏移的
/// RFC 3339（换算成本地时间）。
pub fn parse_input_datetime(value: &str) -> Option<NaiveDateTime> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    if let Ok(with_offset) = DateTime::parse_from_rfc3339(value) {
        return Some(with_offset.with_timezone(&Local).naive_local());
    }
    let normalized = value.replacen(' ', "T", 1);
    time::parse_datetime_any(&normalized)
}

/// 日期 `YYYY-MM-DD`。
pub fn parse_input_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()
}

/// 两个更新时间是否相同（精确到秒，容忍有无毫秒等格式差异）。
pub fn same_instant(a: Option<&str>, b: &str) -> bool {
    match (
        a.and_then(time::parse_datetime_any),
        time::parse_datetime_any(b),
    ) {
        (Some(x), Some(y)) => x.and_utc().timestamp() == y.and_utc().timestamp(),
        _ => a.is_some_and(|a| a.trim() == b.trim()),
    }
}

/// 待办的时间锚点：截止时间优先，其次提醒时间（与前端 `taskAnchorTime` 一致）。
pub fn anchor_time(task: &Task) -> Option<NaiveDateTime> {
    task.due_at
        .as_deref()
        .or(task.reminder_time.as_deref())
        .and_then(time::parse_datetime_any)
}

/// 搜索词：按空白拆分，全部命中才算匹配；`#` 开头只比标签（前缀），`@` 开头只比项目（前缀），
/// 其他词在标题、标签、项目、正文任一处出现即可。不区分大小写，与前端 `search.ts` 一致。
#[derive(Debug, Default, PartialEq)]
pub struct ParsedQuery {
    terms: Vec<String>,
    tags: Vec<String>,
    projects: Vec<String>,
}

impl ParsedQuery {
    pub fn parse(query: &str) -> Self {
        let mut parsed = Self::default();
        for part in query.to_lowercase().split_whitespace() {
            if let Some(tag) = strip_any(part, &['#', '＃']) {
                if !tag.is_empty() {
                    parsed.tags.push(tag.to_string());
                }
            } else if let Some(project) = strip_any(part, &['@', '＠']) {
                if !project.is_empty() {
                    parsed.projects.push(project.to_string());
                }
            } else {
                parsed.terms.push(part.to_string());
            }
        }
        parsed
    }

    pub fn matches(&self, texts: &[&str], tags: &[String], project: &str) -> bool {
        let tags: Vec<String> = tags.iter().map(|tag| tag.to_lowercase()).collect();
        let project = project.to_lowercase();
        if !self
            .tags
            .iter()
            .all(|want| tags.iter().any(|tag| tag.starts_with(want.as_str())))
        {
            return false;
        }
        if !self
            .projects
            .iter()
            .all(|want| project.starts_with(want.as_str()))
        {
            return false;
        }
        let mut haystack = texts.join("\n").to_lowercase();
        for tag in &tags {
            haystack.push_str("\n#");
            haystack.push_str(tag);
        }
        if !project.is_empty() {
            haystack.push_str("\n@");
            haystack.push_str(&project);
        }
        self.terms
            .iter()
            .all(|term| haystack.contains(term.as_str()))
    }
}

fn strip_any<'a>(part: &'a str, prefixes: &[char]) -> Option<&'a str> {
    part.starts_with(prefixes)
        .then(|| part.trim_start_matches(prefixes))
}

/// 待办筛选条件（`list_tasks`）。
#[derive(Debug, Default)]
pub struct TaskFilter {
    pub status: StatusFilter,
    pub kind: KindFilter,
    pub query: Option<ParsedQuery>,
    pub tags: Vec<String>,
    pub project: Option<String>,
    pub min_priority: Option<i64>,
    pub urgent: Option<bool>,
    pub due_from: Option<NaiveDateTime>,
    pub due_to: Option<NaiveDateTime>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    #[default]
    Active,
    Completed,
    All,
}

impl StatusFilter {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "" | "active" => Some(Self::Active),
            "completed" => Some(Self::Completed),
            "all" => Some(Self::All),
            _ => None,
        }
    }
}

/// 待办还是记事便签（v3.2.5）：默认只看待办，与界面的待办、今天、四象限一致。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum KindFilter {
    #[default]
    Todo,
    Note,
    All,
}

impl KindFilter {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim() {
            "" | "todo" => Some(Self::Todo),
            "note" => Some(Self::Note),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    fn matches(self, task: &Task) -> bool {
        match self {
            Self::Todo => !task.is_note,
            Self::Note => task.is_note,
            Self::All => true,
        }
    }
}

impl TaskFilter {
    pub fn matches(&self, task: &Task) -> bool {
        if task.deleted_at.is_some() || !self.kind.matches(task) {
            return false;
        }
        let completed = task.status == TaskStatus::Completed;
        match self.status {
            StatusFilter::Active if completed => return false,
            StatusFilter::Completed if !completed => return false,
            _ => {}
        }
        let tags: Vec<String> = task.tags.iter().map(|tag| tag.to_lowercase()).collect();
        if !self
            .tags
            .iter()
            .all(|want| tags.contains(&want.trim_start_matches('#').to_lowercase()))
        {
            return false;
        }
        if let Some(project) = &self.project {
            if task.project.to_lowercase() != project.trim_start_matches('@').to_lowercase() {
                return false;
            }
        }
        if self.min_priority.is_some_and(|min| task.priority < min) {
            return false;
        }
        if self.urgent.is_some_and(|urgent| task.urgent != urgent) {
            return false;
        }
        if self.due_from.is_some() || self.due_to.is_some() {
            let Some(anchor) = anchor_time(task) else {
                return false;
            };
            if self.due_from.is_some_and(|from| anchor < from)
                || self.due_to.is_some_and(|to| anchor > to)
            {
                return false;
            }
        }
        if let Some(query) = &self.query {
            let note = task.sticky_content.as_deref().unwrap_or_default();
            if !query.matches(&[&task.description, note], &task.tags, &task.project) {
                return false;
            }
        }
        true
    }
}

/// 排序：未完成的按时间锚点先后（没有时间的排后面，再按优先级从高到低）；已完成的按完成时间倒序。
pub fn sort_tasks(tasks: &mut [Task]) {
    tasks.sort_by(|a, b| {
        let a_done = a.status == TaskStatus::Completed;
        let b_done = b.status == TaskStatus::Completed;
        a_done.cmp(&b_done).then_with(|| {
            if a_done {
                b.completed_at.cmp(&a.completed_at)
            } else {
                match (anchor_time(a), anchor_time(b)) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => b.priority.cmp(&a.priority),
                }
                .then_with(|| a.created_at.cmp(&b.created_at))
            }
        })
    });
}

const PRIORITY_LABELS: [&str; 4] = ["无", "低", "中", "高"];

fn priority_label(priority: i64) -> &'static str {
    PRIORITY_LABELS
        .get(priority.clamp(0, 3) as usize)
        .copied()
        .unwrap_or("无")
}

/// 待办的接口输出。`with_note` 为 true 时带上便签正文（Markdown）。
pub fn task_json(task: &Task, with_note: bool) -> Value {
    let mut value = json!({
        "id": task.id,
        "description": task.description,
        "status": if task.status == TaskStatus::Completed { "completed" } else { "active" },
        "isNote": task.is_note,
        "priority": task.priority,
        "priorityLabel": priority_label(task.priority),
        "urgent": task.urgent,
        "tags": task.tags,
        "project": task.project,
        "dueAt": task.due_at,
        "reminderTime": task.reminder_time,
        "reminderOffsets": task.reminder_offsets,
        "completedAt": task.completed_at,
        "createdAt": task.created_at,
        "updatedAt": task.updated_at,
    });
    if task.deleted_at.is_some() {
        value["deletedAt"] = json!(task.deleted_at);
    }
    if with_note {
        value["stickyContent"] = json!(task.sticky_content.clone().unwrap_or_default());
    }
    value
}

/// 循环提醒的接口输出：带可读的规则说明、下一次提前提醒（v3.2.0，避开非工作日时是挪过之后的那天）
/// 与临时提醒（v2.2.4）。
pub fn recurring_json(task: &RecurringTask) -> Value {
    let options = task
        .repeat_options
        .as_ref()
        .map(|options| Value::Object(options.0.clone()))
        .unwrap_or(Value::Null);
    let mut value = json!({
        "id": task.id,
        "description": task.description,
        "repeatMode": task.repeat_mode.as_str(),
        "rule": describe_rule(task),
        "nextTrigger": task.next_trigger,
        "isPaused": task.is_paused,
        "workdayOnly": recurrence::is_workday_only(task),
        "todoOnTrigger": recurrence::is_todo_on_trigger(task),
        "tags": task.tags,
        "endsOn": task.ends_on,
        "remainingCount": task.remaining_count,
        "scheduleTime": task.schedule_time,
        "scheduleWeekdays": weekdays_of_mask(recurrence::weekday_mask(task)),
        "scheduleDay": task.schedule_day,
        "intervalMinutes": task.interval_minutes,
        "startTime": task.start_time,
        "endTime": task.end_time,
        "cronExpression": task.cron_expression,
        "repeatOptions": options,
        "nextAdvanceAlert": next_advance_alert(task, time::now()),
        "tempTrigger": task.temp_trigger,
        "tempReplaces": task.temp_replaces,
        "lastTriggered": task.last_triggered,
        "updatedAt": task.updated_at,
    });
    if task.deleted_at.is_some() {
        value["deletedAt"] = json!(task.deleted_at);
    }
    value
}

/// `at` 是否就是临时提醒替代的那一次（这一次不提醒，也没有提前提醒），同 `recurrence::next_is_replaced`。
fn is_replaced(task: &RecurringTask, at: NaiveDateTime) -> bool {
    task.temp_trigger.is_some()
        && task
            .temp_replaces
            .as_deref()
            .and_then(time::parse_datetime_any)
            .is_some_and(|replaced| replaced == at)
}

/// 第 `occurrence` 次触发对应的提前提醒时间（没有设置、本模式不支持或已暂停时为 None）。
fn advance_for(task: &RecurringTask, occurrence: &str) -> Option<NaiveDateTime> {
    let mut draft = task.clone();
    draft.next_trigger = occurrence.to_string();
    recurrence::advance_alert_time(&draft)
}

/// 从现在起的下一次提前提醒：`{ time, occurrence }`（occurrence 为它提前的那一次）；没有时为 null。
/// 接下来那次的提前时间已经过去（或那次被临时提醒替代）时取再下一次的，同 `preview_recurring_advance`。
pub fn next_advance_alert(task: &RecurringTask, now: NaiveDateTime) -> Value {
    recurrence::advance_alert_time(task)
        .and_then(|_| recurrence::upcoming_triggers(task, now + Duration::days(366 * 20), 3).ok())
        .into_iter()
        .flatten()
        .filter(|occurrence| {
            time::parse_datetime_any(occurrence).is_some_and(|at| !is_replaced(task, at))
        })
        .find_map(|occurrence| {
            advance_for(task, &occurrence)
                .filter(|at| *at > now)
                .map(|at| json!({ "time": time::format_datetime(&at), "occurrence": occurrence }))
        })
        .unwrap_or(Value::Null)
}

/// 一条循环提醒在 `from`–`until` 之间的预计提醒，规则同 `ReminderScheduler`：
/// - `regular` 常规触发；被临时提醒替代的那一次不算。
/// - `advance` 提前提醒（v3.2.0；勾选避开非工作日时是挪过之后的那天，v3.2.22），只列现在以后的；
///   `occurrence` 为它提前的那一次（可能在范围之后）。
/// - `temp` 临时提醒（暂停时也会提醒），`replaces` 为它替代的那一次。
pub fn recurring_occurrences(
    task: &RecurringTask,
    from: NaiveDateTime,
    until: NaiveDateTime,
    now: NaiveDateTime,
) -> Vec<Value> {
    if task.deleted_at.is_some() || !task.repeat_mode.is_known() {
        return Vec::new();
    }
    let item = |kind: &str, at: &str| {
        json!({
            "time": at,
            "kind": kind,
            "recurringId": task.id,
            "description": task.description,
            "rule": describe_rule(task),
        })
    };
    let mut result = Vec::new();
    // 提前提醒最多提前 30 天（每年类、每隔几个月），要看到范围之后的触发。
    let has_advance = recurrence::advance_alert_time(task).is_some();
    let horizon = if has_advance {
        until + Duration::days(31)
    } else {
        until
    };
    let occurrences = recurrence::upcoming_triggers(task, horizon, 60).unwrap_or_default();
    for occurrence in &occurrences {
        let Some(at) = time::parse_datetime_any(occurrence) else {
            continue;
        };
        if is_replaced(task, at) {
            continue;
        }
        if at >= from && at <= until {
            result.push(item("regular", occurrence));
        }
        if !has_advance {
            continue;
        }
        if let Some(advance) = advance_for(task, occurrence)
            .filter(|advance| *advance >= from && *advance <= until && *advance >= now)
        {
            let mut value = item("advance", &time::format_datetime(&advance));
            value["occurrence"] = json!(occurrence);
            result.push(value);
        }
    }
    if let Some(temp) = task
        .temp_trigger
        .as_deref()
        .and_then(time::parse_datetime_any)
        .filter(|at| *at >= from && *at <= until)
    {
        let mut value = item("temp", &time::format_datetime(&temp));
        value["replaces"] = json!(task.temp_replaces);
        result.push(value);
    }
    result
}

/// 周几位掩码转成 `[1, 3, 5]`（1 = 周一 … 7 = 周日）。
pub fn weekdays_of_mask(mask: Option<i64>) -> Value {
    match mask {
        Some(mask) if mask > 0 => json!((1..=7)
            .filter(|day| mask & recurrence::weekday_bit(*day) != 0)
            .collect::<Vec<i64>>()),
        _ => Value::Null,
    }
}

/// `[1, 3, 5]` 转成周几位掩码；有超出 1–7 的值时返回 None。
pub fn mask_of_weekdays(days: &[i64]) -> Option<i64> {
    let mut mask = 0;
    for day in days {
        if !(1..=7).contains(day) {
            return None;
        }
        mask |= recurrence::weekday_bit(*day);
    }
    (mask != 0).then_some(mask)
}

/// 日程（`get_agenda`）：范围内的待办与循环提醒预估（含提前提醒与临时提醒），以及截至现在仍未完成的
/// 逾期待办。记事便签（v3.2.5）不是待办，不列入。
pub fn agenda(
    tasks: &[Task],
    recurring: &[RecurringTask],
    start: NaiveDate,
    days: i64,
    now: NaiveDateTime,
) -> Value {
    let from = NaiveDateTime::new(start, NaiveTime::MIN);
    let until = from + Duration::days(days) - Duration::seconds(1);
    let mut active: Vec<Task> = tasks
        .iter()
        .filter(|task| {
            task.deleted_at.is_none() && task.status != TaskStatus::Completed && !task.is_note
        })
        .cloned()
        .collect();
    sort_tasks(&mut active);
    let overdue: Vec<Value> = active
        .iter()
        .filter(|task| anchor_time(task).is_some_and(|at| at < now && at < from))
        .map(|task| task_json(task, false))
        .collect();
    let scheduled: Vec<Value> = active
        .iter()
        .filter(|task| anchor_time(task).is_some_and(|at| at >= from && at <= until))
        .map(|task| task_json(task, false))
        .collect();
    let mut occurrences: Vec<Value> = recurring
        .iter()
        .flat_map(|task| recurring_occurrences(task, from, until, now))
        .collect();
    occurrences.sort_by(|a, b| a["time"].as_str().cmp(&b["time"].as_str()));
    json!({
        "from": time::format_datetime(&from),
        "until": time::format_datetime(&until),
        "now": time::format_datetime(&now),
        "overdueTasks": overdue,
        "tasks": scheduled,
        "recurringOccurrences": occurrences,
    })
}

/// 标签与项目，以及各自的未完成待办数量（标签另计循环提醒；记事便签单独计数，v3.2.5）。
pub fn labels(tasks: &[Task], recurring: &[RecurringTask]) -> Value {
    // 标签：(待办, 循环提醒, 记事)；项目：(待办, 记事)。
    let mut tags: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut projects: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for task in tasks
        .iter()
        .filter(|task| task.deleted_at.is_none() && task.status != TaskStatus::Completed)
    {
        for tag in &task.tags {
            let entry = tags.entry(tag.clone()).or_default();
            if task.is_note {
                entry.2 += 1;
            } else {
                entry.0 += 1;
            }
        }
        if !task.project.is_empty() {
            let entry = projects.entry(task.project.clone()).or_default();
            if task.is_note {
                entry.1 += 1;
            } else {
                entry.0 += 1;
            }
        }
    }
    for task in recurring.iter().filter(|task| task.deleted_at.is_none()) {
        for tag in &task.tags {
            tags.entry(tag.clone()).or_default().1 += 1;
        }
    }
    json!({
        "tags": tags
            .into_iter()
            .map(|(name, (tasks, recurring, notes))| json!({ "name": name, "activeTasks": tasks, "recurring": recurring, "notes": notes }))
            .collect::<Vec<_>>(),
        "projects": projects
            .into_iter()
            .map(|(name, (tasks, notes))| json!({ "name": name, "activeTasks": tasks, "notes": notes }))
            .collect::<Vec<_>>(),
    })
}

/// 把接口参数中的重复规则附加项写进 `repeatOptions`（保留已有的其他键）。
pub fn merge_repeat_options(
    base: Option<&RepeatOptions>,
    args: &Map<String, Value>,
) -> Map<String, Value> {
    let mut options = base.map(|options| options.0.clone()).unwrap_or_default();
    for key in [
        RepeatOptions::MONTH,
        RepeatOptions::LEAP,
        RepeatOptions::INCLUDE_LEAP,
        RepeatOptions::INTERVAL,
        RepeatOptions::ANCHOR,
        RepeatOptions::ADVANCE_DAYS,
        RepeatOptions::ADVANCE_WORKDAY,
        RepeatOptions::SINCE_YEAR,
        RepeatOptions::WORKDAY_ONLY,
        RepeatOptions::TODO_ON_TRIGGER,
        RepeatOptions::REST_PERIODS,
    ] {
        match args.get(key) {
            Some(Value::Null) => {
                options.remove(key);
            }
            Some(value) => {
                options.insert(key.to_string(), value.clone());
            }
            None => {}
        }
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{RepeatMode, TaskType};

    fn task(id: &str, description: &str) -> Task {
        Task {
            id: id.to_string(),
            description: description.to_string(),
            sticky_content: None,
            task_type: TaskType::OneTime,
            status: TaskStatus::Pending,
            created_at: "2026-12-01T08:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: Some("2026-12-01T08:00:00".to_string()),
            deleted_at: None,
            tags: Vec::new(),
            priority: 0,
            due_at: None,
            sticky_color: String::new(),
            sort_order: None,
            project: String::new(),
            urgent: false,
            reminder_offsets: None,
            is_note: Default::default(),
        }
    }

    fn dt(value: &str) -> NaiveDateTime {
        time::parse_datetime_any(value).unwrap()
    }

    fn recurring(mode: RepeatMode, day: Option<i64>, options: Value, next: &str) -> RecurringTask {
        let mut task = RecurringTask {
            id: "r".to_string(),
            description: "交房租".to_string(),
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
            schedule_day: day,
            cron_expression: None,
            tags: Vec::new(),
            ends_on: None,
            remaining_count: None,
            temp_trigger: None,
            temp_replaces: None,
            repeat_options: serde_json::from_value(options).unwrap(),
        };
        recurrence::sanitize_recurring_task(&mut task).unwrap();
        task.next_trigger = next.to_string();
        task
    }

    /// 每月 8 号 09:00，提前 1 天并避开非工作日。
    fn rent(next: &str) -> RecurringTask {
        recurring(
            RepeatMode::Monthly,
            Some(8),
            json!({ "advanceDays": 1, "advanceWorkday": true }),
            next,
        )
    }

    fn kinds_and_times(items: &[Value]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|item| {
                (
                    item["kind"].as_str().unwrap().to_string(),
                    item["time"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    #[test]
    fn parses_local_and_offset_times() {
        assert_eq!(
            parse_input_datetime("2026-12-08T15:00"),
            Some(dt("2026-12-08T15:00:00"))
        );
        assert_eq!(
            parse_input_datetime("2026-12-08 15:00:30"),
            Some(dt("2026-12-08T15:00:30"))
        );
        assert!(parse_input_datetime("2026-12-08T07:00:00Z").is_some());
        assert_eq!(parse_input_datetime("明天"), None);
        assert!(same_instant(
            Some("2026-12-08T15:00:00.123"),
            "2026-12-08T15:00:00"
        ));
        assert!(!same_instant(
            Some("2026-12-08T15:00:01"),
            "2026-12-08T15:00:00"
        ));
        assert!(!same_instant(None, "2026-12-08T15:00:00"));
    }

    #[test]
    fn search_query_matches_like_the_frontend() {
        let mut t = task("1", "评审 v3.2.3 设计");
        t.tags = vec!["工作".into()];
        t.project = "任务提醒".into();
        t.sticky_content = Some("记得带上 MCP 方案".into());
        let filter = |query: &str| TaskFilter {
            query: Some(ParsedQuery::parse(query)),
            ..TaskFilter::default()
        };
        assert!(filter("评审 mcp").matches(&t));
        assert!(filter("#工 @任务").matches(&t));
        assert!(!filter("#生活").matches(&t));
        assert!(!filter("评审 周报").matches(&t));
    }

    #[test]
    fn filters_and_sorts_tasks() {
        let mut a = task("a", "A");
        a.due_at = Some("2026-12-10T09:00:00".into());
        a.priority = 3;
        let mut b = task("b", "B");
        b.reminder_time = Some("2026-12-09T09:00:00".into());
        let mut c = task("c", "C");
        c.priority = 2;
        c.urgent = true;
        let mut done = task("d", "D");
        done.status = TaskStatus::Completed;
        done.completed_at = Some("2026-12-05T10:00:00".into());
        let mut deleted = task("e", "E");
        deleted.deleted_at = Some("2026-12-05T10:00:00".into());

        let mut all = vec![a.clone(), b.clone(), c.clone(), done.clone(), deleted];
        sort_tasks(&mut all);
        let ids: Vec<&str> = all.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["b", "a", "c", "e", "d"]);

        let active = TaskFilter::default();
        assert!(active.matches(&a) && !active.matches(&done) && !active.matches(&all[3]));
        let urgent = TaskFilter {
            urgent: Some(true),
            min_priority: Some(2),
            ..TaskFilter::default()
        };
        assert!(urgent.matches(&c) && !urgent.matches(&a));
        let window = TaskFilter {
            due_from: Some(dt("2026-12-10T00:00")),
            due_to: Some(dt("2026-12-10T23:59")),
            ..TaskFilter::default()
        };
        assert!(window.matches(&a) && !window.matches(&b) && !window.matches(&c));
        let completed = TaskFilter {
            status: StatusFilter::Completed,
            ..TaskFilter::default()
        };
        assert!(completed.matches(&done) && !completed.matches(&a));
    }

    #[test]
    fn notes_are_listed_separately_from_todos() {
        let todo = task("t", "待办");
        let mut note = task("n", "记事");
        note.is_note = true;
        let todos = TaskFilter::default();
        assert!(todos.matches(&todo) && !todos.matches(&note));
        let notes = TaskFilter {
            kind: KindFilter::Note,
            ..TaskFilter::default()
        };
        assert!(notes.matches(&note) && !notes.matches(&todo));
        let all = TaskFilter {
            kind: KindFilter::All,
            ..TaskFilter::default()
        };
        assert!(all.matches(&note) && all.matches(&todo));
        assert_eq!(KindFilter::parse("note"), Some(KindFilter::Note));
        assert_eq!(KindFilter::parse("记事"), None);
        assert_eq!(task_json(&note, false)["isNote"], true);
    }

    #[test]
    fn weekday_masks_round_trip() {
        let mask = mask_of_weekdays(&[1, 3, 5]).unwrap();
        assert_eq!(weekdays_of_mask(Some(mask)), json!([1, 3, 5]));
        assert_eq!(mask_of_weekdays(&[0]), None);
        assert_eq!(mask_of_weekdays(&[]), None);
    }

    #[test]
    fn agenda_splits_overdue_and_scheduled() {
        let mut overdue = task("o", "逾期");
        overdue.due_at = Some("2026-12-06T09:00:00".into());
        let mut today = task("t", "今天");
        today.reminder_time = Some("2026-12-08T15:00:00".into());
        let mut later = task("l", "下周");
        later.due_at = Some("2026-12-15T09:00:00".into());
        let mut note = task("n", "记事");
        note.due_at = Some("2026-12-08T16:00:00".into());
        note.is_note = true;
        let value = agenda(
            &[overdue, today, later, note],
            &[],
            NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(),
            1,
            dt("2026-12-08T10:00"),
        );
        assert_eq!(value["overdueTasks"][0]["id"], "o");
        assert_eq!(value["tasks"].as_array().unwrap().len(), 1);
        assert_eq!(value["tasks"][0]["id"], "t");
        assert_eq!(value["until"], "2026-12-08T23:59:59");
    }

    #[test]
    fn labels_count_active_items() {
        let mut a = task("a", "A");
        a.tags = vec!["工作".into()];
        a.project = "发布".into();
        let mut done = task("d", "D");
        done.tags = vec!["工作".into()];
        done.status = TaskStatus::Completed;
        let mut note = task("n", "N");
        note.tags = vec!["工作".into()];
        note.project = "发布".into();
        note.is_note = true;
        let value = labels(&[a, done, note], &[]);
        assert_eq!(
            value["tags"][0],
            json!({ "name": "工作", "activeTasks": 1, "recurring": 0, "notes": 1 })
        );
        assert_eq!(
            value["projects"][0],
            json!({ "name": "发布", "activeTasks": 1, "notes": 1 })
        );
    }

    #[test]
    fn repeat_options_merge_keeps_unknown_keys() {
        let mut base = RepeatOptions::default();
        base.0.insert("future".into(), json!(1));
        base.0.insert("advanceDays".into(), json!(3));
        let args = json!({ "workdayOnly": true, "advanceDays": null })
            .as_object()
            .unwrap()
            .clone();
        let merged = merge_repeat_options(Some(&base), &args);
        assert_eq!(
            Value::Object(merged),
            json!({ "future": 1, "workdayOnly": true })
        );
    }

    #[test]
    fn repeat_options_merge_sets_and_clears_advance_workday() {
        let args = |value: Value| value.as_object().unwrap().clone();
        let set = merge_repeat_options(
            None,
            &args(json!({ "advanceDays": 2, "advanceWorkday": true })),
        );
        assert_eq!(
            Value::Object(set.clone()),
            json!({ "advanceDays": 2, "advanceWorkday": true })
        );
        let base = RepeatOptions(set);
        let kept = merge_repeat_options(Some(&base), &args(json!({ "advanceDays": 3 })));
        assert_eq!(kept.get("advanceWorkday"), Some(&json!(true)));
        let cleared = merge_repeat_options(Some(&base), &args(json!({ "advanceWorkday": null })));
        assert_eq!(Value::Object(cleared), json!({ "advanceDays": 2 }));
    }

    #[test]
    fn agenda_lists_advance_alerts_moved_to_a_workday() {
        // 10 月 8 日的提醒提前 1 天是国庆假期，挪到 9 月 30 日。
        let value = agenda(
            &[],
            &[rent("2026-10-08T09:00:00")],
            NaiveDate::from_ymd_opt(2026, 9, 30).unwrap(),
            1,
            dt("2026-09-29T10:00"),
        );
        let items = value["recurringOccurrences"].as_array().unwrap();
        assert_eq!(
            kinds_and_times(items),
            [("advance".to_string(), "2026-09-30T09:00:00".to_string())]
        );
        assert_eq!(items[0]["occurrence"], "2026-10-08T09:00:00");
        assert_eq!(
            items[0]["rule"],
            "每月 8 日 09:00（提前 1 天，避开非工作日）"
        );

        // 范围同时包含提前提醒与原定那天；已经过去的提前提醒不再列出。
        let task = rent("2026-10-08T09:00:00");
        let week = recurring_occurrences(
            &task,
            dt("2026-09-30T00:00"),
            dt("2026-10-08T23:59:59"),
            dt("2026-09-29T10:00"),
        );
        assert_eq!(
            kinds_and_times(&week),
            [
                ("regular".to_string(), "2026-10-08T09:00:00".to_string()),
                ("advance".to_string(), "2026-09-30T09:00:00".to_string()),
            ]
        );
        let later = recurring_occurrences(
            &task,
            dt("2026-09-30T00:00"),
            dt("2026-10-08T23:59:59"),
            dt("2026-09-30T10:00"),
        );
        assert_eq!(kinds_and_times(&later).len(), 1);
    }

    #[test]
    fn agenda_follows_temporary_reminders() {
        let mut task = recurring(RepeatMode::Daily, None, Value::Null, "2026-12-08T09:00:00");
        task.temp_trigger = Some("2026-12-08T11:00:00".into());
        task.temp_replaces = Some("2026-12-08T09:00:00".into());
        let range = (dt("2026-12-08T00:00"), dt("2026-12-09T23:59:59"));
        let now = dt("2026-12-08T08:00");
        let items = recurring_occurrences(&task, range.0, range.1, now);
        assert_eq!(
            kinds_and_times(&items),
            [
                ("regular".to_string(), "2026-12-09T09:00:00".to_string()),
                ("temp".to_string(), "2026-12-08T11:00:00".to_string()),
            ]
        );
        assert_eq!(items[1]["replaces"], "2026-12-08T09:00:00");
        // 暂停后只剩临时提醒。
        task.is_paused = true;
        assert_eq!(
            kinds_and_times(&recurring_occurrences(&task, range.0, range.1, now)),
            [("temp".to_string(), "2026-12-08T11:00:00".to_string())]
        );
    }

    #[test]
    fn next_advance_alert_skips_past_ones() {
        let task = rent("2026-10-08T09:00:00");
        assert_eq!(
            next_advance_alert(&task, dt("2026-09-29T10:00")),
            json!({ "time": "2026-09-30T09:00:00", "occurrence": "2026-10-08T09:00:00" })
        );
        // 10 月那次的提前提醒已过：取 11 月 8 日（周日）那次，提前 1 天是周六，挪到周五。
        assert_eq!(
            next_advance_alert(&task, dt("2026-10-01T10:00")),
            json!({ "time": "2026-11-06T09:00:00", "occurrence": "2026-11-08T09:00:00" })
        );
        let plain = recurring(
            RepeatMode::Monthly,
            Some(8),
            Value::Null,
            "2026-10-08T09:00:00",
        );
        assert_eq!(
            next_advance_alert(&plain, dt("2026-09-29T10:00")),
            Value::Null
        );
    }
}
