//! 家庭日历与共同待办（v3.2.27）：家人、日程与待办、完成情况、动态的协议 DTO 与校验。
//!
//! 家庭本身（成员、邀请、转让、解散）沿用物品管理的家庭空间（`inventory_spaces`），这里只有日历数据。
//! 数据只存云端，不进入客户端 SQLite 业务库与同步协议，与 `SCHEMA_VERSION` 无关。每个家庭有自己的变更序号
//! `seq`（与物品管理的互不影响）：每次写入加一并写到改动的行上，经 SSE `event: family` 通知全体成员，
//! 客户端按 `changes?after=` 补拉（含墓碑）。
//!
//! 日期与时间都是**本地时间文本**，不换算时区；重复规则、提醒对象与时刻的计算在 [`crate::family_rules`]。
//! `createdBy` / `doneBy` 等记录的都是**家人 ID**（不是账号 ID），账号删除后仍能显示当时的名称。

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

use crate::family_rules;
use crate::presence::Presence;

/// 服务端支持家庭日历（健康接口 `familyFeatures`）。
pub const FAMILY_FEATURE_CORE: &str = "family.core";
pub const FAMILY_FEATURES: &[&str] = &[FAMILY_FEATURE_CORE];

pub const MAX_ENTRIES_PER_SPACE: i64 = 5_000;
/// 没有账号的家人每个家庭最多几位。
pub const MAX_GUESTS_PER_SPACE: i64 = 10;
pub const MAX_TITLE_CHARS: usize = 60;
pub const MAX_LOCATION_CHARS: usize = 60;
pub const MAX_NOTE_CHARS: usize = 10_000;
pub const MAX_PERSON_NAME_CHARS: usize = 20;
pub const MAX_REMINDERS: usize = 3;
/// 最多提前 30 天提醒。
pub const MAX_REMIND_MINUTES: i32 = 30 * 24 * 60;
/// 每条重复内容最多单独跳过多少次。
pub const MAX_SKIPPED_DATES: usize = 366;
/// 一条日程最长跨多少天；重复的日程最长 31 天。
pub const MAX_SPAN_DAYS: i64 = 366;
pub const MAX_REPEAT_SPAN_DAYS: i64 = 31;
pub const MAX_INTERVAL: u32 = 12;
/// 快照里带上最近多少天的完成情况（不重复的内容不受限制，否则早已完成的会重新变成没完成）。
pub const SNAPSHOT_COMPLETION_DAYS: i64 = 400;
pub const TRASH_DAYS: i64 = 30;
pub const ACTIVITY_RETENTION_DAYS: i64 = 365;
pub const ACTIVITY_PAGE_SIZE: i64 = 50;

pub const KIND_EVENT: &str = "event";
pub const KIND_TODO: &str = "todo";
/// 不重复的内容固定用这个作为“哪一次”。
pub const OCCURRENCE_ONCE: &str = "once";

pub const FREQ_DAILY: &str = "daily";
pub const FREQ_WEEKLY: &str = "weekly";
pub const FREQ_MONTHLY: &str = "monthly";
pub const FREQ_YEARLY: &str = "yearly";
pub const FREQ_LUNAR_YEARLY: &str = "lunarYearly";
pub const FREQS: &[&str] = &[
    FREQ_DAILY,
    FREQ_WEEKLY,
    FREQ_MONTHLY,
    FREQ_YEARLY,
    FREQ_LUNAR_YEARLY,
];

/// 家人颜色（取工作台色板），加入时按顺序取还没用过的。
pub const PERSON_COLORS: &[&str] = &[
    "blue", "rose", "green", "amber", "violet", "cyan", "orange", "slate",
];

// ---------- DTO ----------

/// 重复规则，从 `startDate` 起算。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyRule {
    /// `daily` / `weekly` / `monthly` / `yearly` / `lunarYearly`
    pub freq: String,
    /// 每隔几周 / 几个月（只用于 `weekly` 与 `monthly`，其余固定为 1）。
    #[serde(default = "one")]
    pub interval: u32,
    /// 每周的周几（1 = 周一 … 7 = 周日），只用于 `weekly`。
    #[serde(default)]
    pub weekdays: Vec<u32>,
    /// 最后一天（含）；为空表示一直重复。
    #[serde(default)]
    pub until: Option<String>,
}

fn one() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyPerson {
    pub id: String,
    /// 对应的账号；没有账号的家人为空，账号被删除后也为空（此时 `leftAt` 有值）。
    pub user_id: Option<String>,
    pub name: String,
    pub color: String,
    /// 退出家庭的时间；重新加入时清空。
    pub left_at: Option<String>,
    pub seq: i64,
    /// 没有账号的家人被移除的时间。行一直保留，用来显示以前内容里的名字。
    pub deleted_at: Option<String>,
}

impl FamilyPerson {
    /// 还在家里（没有退出或被移除）。
    pub fn is_active(&self) -> bool {
        self.left_at.is_none() && self.deleted_at.is_none()
    }

    /// 能收到提醒的账号。
    pub fn active_user(&self) -> Option<&str> {
        self.user_id.as_deref().filter(|_| self.is_active())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyEntry {
    pub id: String,
    /// `event` / `todo`
    pub kind: String,
    pub title: String,
    pub location: String,
    pub note: String,
    /// 备注每改一次加一，修改备注时须带上读取到的值。
    pub note_rev: i64,
    /// `YYYY-MM-DD`；没有日期的待办为空。
    pub start_date: Option<String>,
    /// `HH:mm`；为空表示全天（待办为“当天内”）。
    pub start_time: Option<String>,
    /// 最后一天（含），与开始同一天时为空。待办没有结束。
    pub end_date: Option<String>,
    pub end_time: Option<String>,
    pub rule: Option<FamilyRule>,
    /// 重复内容里被单独删掉或拿出来的那几次。
    pub skipped_dates: Vec<String>,
    /// 相关的人（家人 ID），第一位决定日历上的颜色。
    pub people: Vec<String>,
    pub people_changed_at: Option<String>,
    pub people_changed_by: Option<String>,
    /// 相对开始时刻提前多少分钟；全天的相对当天 0 点，允许负数（当天 9:00 = -540）。
    pub reminders: Vec<i32>,
    /// 时间、提醒或相关的人最近一次改动（UTC）。更早的提醒时刻不再补发。
    pub schedule_changed_at: String,
    pub seq: i64,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

impl FamilyEntry {
    pub fn is_todo(&self) -> bool {
        self.kind == KIND_TODO
    }

    pub fn is_repeating(&self) -> bool {
        self.rule.is_some()
    }

    pub fn is_all_day(&self) -> bool {
        self.start_time.is_none()
    }

    pub fn start(&self) -> Option<NaiveDate> {
        self.start_date.as_deref().and_then(parse_date)
    }

    /// 跨了几天（同一天为 0）。
    pub fn span_days(&self) -> i64 {
        match (self.start(), self.end_date.as_deref().and_then(parse_date)) {
            (Some(start), Some(end)) => (end - start).num_days().max(0),
            _ => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyCompletion {
    pub entry_id: String,
    /// 哪一次：重复内容为那一次的日期，不重复的为 `once`。
    pub occurrence: String,
    /// 谁完成的（家人 ID）。
    pub done_by: Option<String>,
    /// 完成时间（UTC）；取消完成后为空，行保留。
    pub done_at: Option<String>,
    pub seq: i64,
}

/// `GET /family/spaces/{id}/snapshot` 与 `changes?after=`。增量只带序号大于游标的行（含墓碑）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyBoardData {
    pub space_id: String,
    pub space_name: String,
    /// 当前账号对应的家人 ID。
    pub me: String,
    pub seq: i64,
    pub people: Vec<FamilyPerson>,
    pub entries: Vec<FamilyEntry>,
    pub completions: Vec<FamilyCompletion>,
}

/// 写操作的结果：新的序号与改动的行。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyMutation {
    pub seq: i64,
    #[serde(default)]
    pub people: Vec<FamilyPerson>,
    #[serde(default)]
    pub entries: Vec<FamilyEntry>,
    #[serde(default)]
    pub completions: Vec<FamilyCompletion>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyTrash {
    pub entries: Vec<FamilyEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyActivity {
    pub id: i64,
    pub actor_name: String,
    pub action: String,
    pub target_id: Option<String>,
    pub target_name: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyActivityPage {
    pub activities: Vec<FamilyActivity>,
    pub has_more: bool,
}

/// 展开后的一次（`GET /family/spaces/{id}/occurrences` 与桌面端日历共用）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyOccurrence {
    pub entry_id: String,
    pub occurrence: String,
    pub start_date: String,
    /// 最后一天（含）。
    pub end_date: String,
    pub done_by: Option<String>,
    pub done_at: Option<String>,
    /// 重复待办里没做、又已经有更新的一次到期：算错过，不再显示为逾期。
    pub missed: bool,
    /// 提醒时刻（本地时间 `YYYY-MM-DDTHH:mm:ss`）。
    pub remind_at: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyOccurrences {
    pub seq: i64,
    pub entries: Vec<FamilyEntry>,
    pub occurrences: Vec<FamilyOccurrence>,
}

/// SSE `event: family` 的数据。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyEventPayload {
    pub space_id: String,
    pub seq: i64,
}

// ---------- 请求 ----------

/// `POST /family/spaces/{id}/entries`。`reminders` 省略时用默认提醒。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilyEntryInput {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub location: String,
    pub note: String,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub end_date: Option<String>,
    pub end_time: Option<String>,
    pub rule: Option<FamilyRule>,
    pub people: Vec<String>,
    pub reminders: Option<Vec<i32>>,
}

/// `PATCH /family/spaces/{id}/entries/{eid}`：只改传了的字段。改 `note` 时须带 `noteRev`。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilyEntryPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_rev: Option<i64>,
    #[serde(skip_serializing_if = "Presence::is_absent")]
    pub start_date: Presence<String>,
    #[serde(skip_serializing_if = "Presence::is_absent")]
    pub start_time: Presence<String>,
    #[serde(skip_serializing_if = "Presence::is_absent")]
    pub end_date: Presence<String>,
    #[serde(skip_serializing_if = "Presence::is_absent")]
    pub end_time: Presence<String>,
    #[serde(skip_serializing_if = "Presence::is_absent")]
    pub rule: Presence<FamilyRule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reminders: Option<Vec<i32>>,
}

/// `POST …/entries/{eid}/split`：只改这一次，拿出来成为一条新的内容（ID 由客户端生成）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilySplitRequest {
    pub occurrence: String,
    pub id: String,
    pub patch: FamilyEntryPatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FamilyDeleteScope {
    /// 只删这一次。
    One,
    /// 这次及以后。
    After,
    All,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyDeleteRequest {
    pub scope: FamilyDeleteScope,
    #[serde(default)]
    pub occurrence: Option<String>,
}

/// `POST …/entries/{eid}/restore`：带 `occurrence` 时恢复“只删这一次”，否则恢复整条。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilyRestoreRequest {
    pub occurrence: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyCompleteRequest {
    pub occurrence: String,
    pub done: bool,
}

/// `POST …/people`：没有账号的家人（ID 由客户端生成）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilyPersonInput {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FamilyPersonPatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

// ---------- 校验 ----------

pub fn parse_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d").ok()
}

pub fn format_date(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn parse_time(value: &str) -> Option<NaiveTime> {
    let value = value.trim();
    NaiveTime::parse_from_str(value, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(value, "%H:%M:%S"))
        .ok()
}

pub fn format_datetime(value: NaiveDateTime) -> String {
    value.format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn required_text(value: &str, max: usize, label: &str) -> Result<String, String> {
    let text = optional_line(value, max, label)?;
    if text.is_empty() {
        return Err(format!("{label}不能为空"));
    }
    Ok(text)
}

fn optional_line(value: &str, max: usize, label: &str) -> Result<String, String> {
    let cleaned: String = value.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.chars().count() > max {
        return Err(format!("{label}不能超过 {max} 个字"));
    }
    Ok(cleaned.to_string())
}

/// 备注是 Markdown，保留缩进与换行，只去掉其他控制字符与末尾空白。
pub fn normalize_note(value: &str) -> Result<String, String> {
    let cleaned: String = value
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    let cleaned = cleaned.trim_end();
    if cleaned.chars().count() > MAX_NOTE_CHARS {
        return Err(format!("备注不能超过 {MAX_NOTE_CHARS} 个字"));
    }
    Ok(cleaned.to_string())
}

pub fn normalize_person_name(value: &str) -> Result<String, String> {
    required_text(value, MAX_PERSON_NAME_CHARS, "家人名称")
}

pub fn validate_color(value: &str) -> Result<String, String> {
    PERSON_COLORS
        .contains(&value)
        .then(|| value.to_string())
        .ok_or_else(|| "颜色无效".to_string())
}

/// 给新家人挑一个还没用过的颜色；都用过时取用得最少的。
pub fn pick_color<'a>(used: impl Iterator<Item = &'a str>) -> String {
    let mut counts = [0usize; 8];
    for color in used {
        if let Some(index) = PERSON_COLORS.iter().position(|c| *c == color) {
            counts[index] += 1;
        }
    }
    let least = counts.iter().min().copied().unwrap_or(0);
    let index = counts.iter().position(|c| *c == least).unwrap_or(0);
    PERSON_COLORS[index].to_string()
}

/// 没有指定提醒时的默认提醒。
pub fn default_reminders(entry: &FamilyEntry) -> Vec<i32> {
    match (&entry.start_date, &entry.start_time) {
        (None, _) => Vec::new(),
        (Some(_), None) => vec![-540],
        (Some(_), Some(_)) if entry.is_todo() => vec![0],
        (Some(_), Some(_)) => vec![30],
    }
}

fn normalize_reminders(entry: &FamilyEntry) -> Result<Vec<i32>, String> {
    if entry.start_date.is_none() {
        return if entry.reminders.is_empty() {
            Ok(Vec::new())
        } else {
            Err("没有日期的待办不能设置提醒".to_string())
        };
    }
    let mut reminders = entry.reminders.clone();
    reminders.sort_unstable_by(|a, b| b.cmp(a));
    reminders.dedup();
    if reminders.len() > MAX_REMINDERS {
        return Err(format!("最多设置 {MAX_REMINDERS} 个提醒"));
    }
    let min = if entry.is_all_day() {
        -(24 * 60 - 1)
    } else {
        0
    };
    if reminders
        .iter()
        .any(|minutes| !(min..=MAX_REMIND_MINUTES).contains(minutes))
    {
        return Err("提醒时间无效，最多提前 30 天".to_string());
    }
    Ok(reminders)
}

fn normalize_rule(rule: &FamilyRule, start: NaiveDate) -> Result<FamilyRule, String> {
    if !FREQS.contains(&rule.freq.as_str()) {
        return Err("重复方式无效".to_string());
    }
    let with_interval = rule.freq == FREQ_WEEKLY || rule.freq == FREQ_MONTHLY;
    let interval = if with_interval { rule.interval } else { 1 };
    if !(1..=MAX_INTERVAL).contains(&interval) {
        return Err(format!("重复间隔需在 1 到 {MAX_INTERVAL} 之间"));
    }
    let mut weekdays = Vec::new();
    if rule.freq == FREQ_WEEKLY {
        weekdays = rule.weekdays.clone();
        if weekdays.iter().any(|day| !(1..=7).contains(day)) {
            return Err("重复的周几无效".to_string());
        }
        if weekdays.is_empty() {
            weekdays.push(start.weekday().number_from_monday());
        }
        weekdays.sort_unstable();
        weekdays.dedup();
    }
    let until = match rule.until.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(text) => {
            let until = parse_date(text).ok_or("重复的结束日期无效")?;
            if until < start {
                return Err("重复的结束日期不能早于开始日期".to_string());
            }
            Some(format_date(until))
        }
    };
    Ok(FamilyRule {
        freq: rule.freq.clone(),
        interval,
        weekdays,
        until,
    })
}

fn date_field(value: &Option<String>, label: &str) -> Result<Option<NaiveDate>, String> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => match parse_date(text) {
            Some(date) if (1901..=2099).contains(&date.year()) => Ok(Some(date)),
            _ => Err(format!("{label}无效")),
        },
    }
}

fn time_field(value: &Option<String>, label: &str) -> Result<Option<NaiveTime>, String> {
    match value.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(text) => parse_time(text)
            .map(Some)
            .ok_or_else(|| format!("{label}无效")),
    }
}

/// 校验并规范化一条内容（新建、修改、拿出来一次共用），就地改写。
///
/// 每周重复而开始那天不在所选的周几里时，开始日期顺延到之后第一个符合的日子（结束日期一起移动）。
pub fn normalize_entry(entry: &mut FamilyEntry) -> Result<(), String> {
    if entry.kind != KIND_EVENT && entry.kind != KIND_TODO {
        return Err("类型无效".to_string());
    }
    entry.title = required_text(&entry.title, MAX_TITLE_CHARS, "标题")?;
    entry.location = if entry.is_todo() {
        String::new()
    } else {
        optional_line(&entry.location, MAX_LOCATION_CHARS, "地点")?
    };
    entry.note = normalize_note(&entry.note)?;

    let start = date_field(&entry.start_date, "日期")?;
    let start_time = time_field(&entry.start_time, "时间")?;
    let Some(mut start) = start else {
        if !entry.is_todo() {
            return Err("日程需要日期".to_string());
        }
        if entry.rule.is_some() {
            return Err("重复的待办需要日期".to_string());
        }
        entry.start_date = None;
        entry.start_time = None;
        entry.end_date = None;
        entry.end_time = None;
        entry.skipped_dates.clear();
        entry.reminders = normalize_reminders(entry)?;
        return Ok(());
    };

    let (mut end, mut end_time) = (None, None);
    if !entry.is_todo() {
        end = date_field(&entry.end_date, "结束日期")?.filter(|date| *date != start);
        end_time = time_field(&entry.end_time, "结束时间")?;
        if end.is_some_and(|date| date < start) {
            return Err("结束日期不能早于开始日期".to_string());
        }
        match (start_time, end_time) {
            // 全天没有起止时间。
            (None, _) => end_time = None,
            (Some(from), Some(to)) if end.is_none() && to <= from => {
                return Err("结束时间需晚于开始时间".to_string());
            }
            (Some(_), None) if end.is_some() => {
                return Err("请填写结束时间".to_string());
            }
            _ => {}
        }
    }
    let span = end.map_or(0, |date| (date - start).num_days());
    if span > MAX_SPAN_DAYS {
        return Err(format!("一条日程最长 {MAX_SPAN_DAYS} 天"));
    }

    if let Some(rule) = entry.rule.as_ref() {
        if span > MAX_REPEAT_SPAN_DAYS {
            return Err(format!("重复的日程每次最长 {MAX_REPEAT_SPAN_DAYS} 天"));
        }
        let rule = normalize_rule(rule, start)?;
        if rule.freq == FREQ_WEEKLY {
            let shift = (0..7)
                .find(|days| {
                    let weekday = (start + Duration::days(*days)).weekday();
                    rule.weekdays.contains(&weekday.number_from_monday())
                })
                .unwrap_or(0);
            start += Duration::days(shift);
            end = end.map(|date| date + Duration::days(shift));
        }
        if rule
            .until
            .as_deref()
            .and_then(parse_date)
            .is_some_and(|until| until < start)
        {
            return Err("结束日期之前没有符合的日子".to_string());
        }
        entry.rule = Some(rule);
    }

    entry.start_date = Some(format_date(start));
    entry.start_time = start_time.map(|t| t.format("%H:%M").to_string());
    entry.end_date = end.map(format_date);
    entry.end_time = end_time.map(|t| t.format("%H:%M").to_string());
    entry.reminders = normalize_reminders(entry)?;

    // 只留仍属于这条规则的跳过日期。结束日期之后的也留着：撤销“删除这次及以后”时，之前单独删掉的不会跟着回来。
    if entry.rule.is_none() {
        entry.skipped_dates.clear();
    } else {
        let until = entry.rule.as_mut().and_then(|rule| rule.until.take());
        let mut skipped = std::mem::take(&mut entry.skipped_dates);
        skipped.sort();
        skipped.dedup();
        skipped.retain(|text| {
            parse_date(text).is_some_and(|date| family_rules::matches_rule(entry, date))
        });
        entry.skipped_dates = skipped;
        if let Some(rule) = entry.rule.as_mut() {
            rule.until = until;
        }
        if entry.skipped_dates.len() > MAX_SKIPPED_DATES {
            return Err(format!(
                "单独改动过的次数太多（最多 {MAX_SKIPPED_DATES} 次），请新建一条"
            ));
        }
    }
    Ok(())
}

/// 把修改写到一条内容上（不含校验，随后须调 [`normalize_entry`]；`note` 的版本由调用方核对）。
///
/// 没有传提醒、而“全天 / 有时间”或有无日期发生变化时，提醒换成默认值，因为原来的分钟数含义已经不同。
pub fn apply_patch(entry: &mut FamilyEntry, patch: &FamilyEntryPatch) {
    let before = (entry.start_date.is_some(), entry.is_all_day());
    if let Some(kind) = &patch.kind {
        entry.kind = kind.clone();
    }
    if let Some(title) = &patch.title {
        entry.title = title.clone();
    }
    if let Some(location) = &patch.location {
        entry.location = location.clone();
    }
    if let Some(note) = &patch.note {
        entry.note = note.clone();
    }
    // 只改开始日期时，跨天的日程整体平移。
    let span = entry.span_days();
    let moved = !patch.start_date.is_absent();
    for (target, value) in [
        (&mut entry.start_date, &patch.start_date),
        (&mut entry.start_time, &patch.start_time),
        (&mut entry.end_date, &patch.end_date),
        (&mut entry.end_time, &patch.end_time),
    ] {
        if !value.is_absent() {
            *target = value.to_option().filter(|text| !text.trim().is_empty());
        }
    }
    if moved && patch.end_date.is_absent() && span > 0 {
        entry.end_date = entry
            .start()
            .map(|start| format_date(start + Duration::days(span)));
    }
    if !patch.rule.is_absent() {
        entry.rule = patch.rule.to_option();
    }
    if let Some(people) = &patch.people {
        entry.people = people.clone();
    }
    match &patch.reminders {
        Some(reminders) => entry.reminders = reminders.clone(),
        None if before != (entry.start_date.is_some(), entry.is_all_day()) => {
            entry.reminders = default_reminders(entry);
        }
        None => {}
    }
}

/// 时间、重复、提醒或相关的人是否有变化（决定 `scheduleChangedAt`）。
pub fn schedule_changed(before: &FamilyEntry, after: &FamilyEntry) -> bool {
    (
        &before.kind,
        &before.start_date,
        &before.start_time,
        &before.rule,
        &before.reminders,
        &before.people,
    ) != (
        &after.kind,
        &after.start_date,
        &after.start_time,
        &after.rule,
        &after.reminders,
        &after.people,
    )
}

#[cfg(test)]
pub(crate) fn sample(kind: &str, start: Option<&str>, time: Option<&str>) -> FamilyEntry {
    FamilyEntry {
        id: "entry-0001".into(),
        kind: kind.into(),
        title: "看牙".into(),
        location: String::new(),
        note: String::new(),
        note_rev: 0,
        start_date: start.map(Into::into),
        start_time: time.map(Into::into),
        end_date: None,
        end_time: None,
        rule: None,
        skipped_dates: Vec::new(),
        people: Vec::new(),
        people_changed_at: None,
        people_changed_by: None,
        reminders: Vec::new(),
        schedule_changed_at: "2026-12-01T00:00:00.000Z".into(),
        seq: 1,
        created_by: None,
        updated_by: None,
        created_at: "2026-12-01T00:00:00.000Z".into(),
        updated_at: "2026-12-01T00:00:00.000Z".into(),
        deleted_at: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(freq: &str, weekdays: &[u32], until: Option<&str>) -> FamilyRule {
        FamilyRule {
            freq: freq.into(),
            interval: 1,
            weekdays: weekdays.to_vec(),
            until: until.map(Into::into),
        }
    }

    #[test]
    fn event_needs_a_date_but_todo_does_not() {
        assert!(normalize_entry(&mut sample(KIND_EVENT, None, None)).is_err());
        let mut todo = sample(KIND_TODO, None, Some("10:00"));
        normalize_entry(&mut todo).unwrap();
        assert_eq!((todo.start_date, todo.start_time), (None, None));

        let mut repeating = sample(KIND_TODO, None, None);
        repeating.rule = Some(rule(FREQ_DAILY, &[], None));
        assert!(normalize_entry(&mut repeating).is_err());

        let mut reminded = sample(KIND_TODO, None, None);
        reminded.reminders = vec![10];
        assert!(normalize_entry(&mut reminded).is_err());
    }

    #[test]
    fn text_is_trimmed_and_limited() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.title = "  看牙\n ".into();
        entry.location = "口腔医院 ".into();
        entry.note = "- [ ] 病历\r\n  - 医保卡\n\n".into();
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.title, "看牙");
        assert_eq!(entry.location, "口腔医院");
        assert_eq!(entry.note, "- [ ] 病历\n  - 医保卡");
        entry.title = "字".repeat(MAX_TITLE_CHARS + 1);
        assert!(normalize_entry(&mut entry).is_err());
        entry.title = "  ".into();
        assert!(normalize_entry(&mut entry).is_err());
    }

    #[test]
    fn end_must_follow_start() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), Some("15:00"));
        entry.end_time = Some("15:00".into());
        assert!(normalize_entry(&mut entry).is_err());
        entry.end_time = Some("16:30:00".into());
        entry.end_date = Some("2027-01-09".into());
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.end_date, None);
        assert_eq!(entry.end_time.as_deref(), Some("16:30"));

        entry.end_date = Some("2027-01-08".into());
        assert!(normalize_entry(&mut entry).is_err());
        entry.end_date = Some("2027-01-10".into());
        entry.end_time = Some("09:00".into());
        normalize_entry(&mut entry).unwrap();
        entry.end_time = None;
        assert!(normalize_entry(&mut entry).is_err());

        // 全天没有时间；待办没有结束与地点。
        let mut all_day = sample(KIND_EVENT, Some("2027-01-09"), None);
        all_day.end_time = Some("10:00".into());
        normalize_entry(&mut all_day).unwrap();
        assert_eq!(all_day.end_time, None);
        let mut todo = sample(KIND_TODO, Some("2027-01-09"), Some("9:00"));
        todo.end_date = Some("2027-01-12".into());
        todo.location = "家".into();
        normalize_entry(&mut todo).unwrap();
        assert_eq!(todo.start_time.as_deref(), Some("09:00"));
        assert_eq!((todo.end_date, todo.location.as_str()), (None, ""));
    }

    #[test]
    fn weekly_start_moves_to_first_selected_weekday() {
        // 2027-01-09 是周六；每周三、五 → 顺延到 2027-01-13（周三），跨天的结束日期一起移动。
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.end_date = Some("2027-01-10".into());
        entry.rule = Some(rule(FREQ_WEEKLY, &[5, 3, 3], None));
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.start_date.as_deref(), Some("2027-01-13"));
        assert_eq!(entry.end_date.as_deref(), Some("2027-01-14"));
        assert_eq!(entry.rule.as_ref().unwrap().weekdays, vec![3, 5]);

        // 没选周几时用开始那天。
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.rule = Some(rule(FREQ_WEEKLY, &[], None));
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.rule.as_ref().unwrap().weekdays, vec![6]);

        // 结束日期之前没有符合的日子。
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.rule = Some(rule(FREQ_WEEKLY, &[3], Some("2027-01-10")));
        assert!(normalize_entry(&mut entry).is_err());
    }

    #[test]
    fn rule_fields_are_checked() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.rule = Some(rule("hourly", &[], None));
        assert!(normalize_entry(&mut entry).is_err());
        entry.rule = Some(rule(FREQ_WEEKLY, &[8], None));
        assert!(normalize_entry(&mut entry).is_err());
        entry.rule = Some(rule(FREQ_DAILY, &[], Some("2027-01-08")));
        assert!(normalize_entry(&mut entry).is_err());
        let mut every = rule(FREQ_MONTHLY, &[1], None);
        every.interval = 13;
        entry.rule = Some(every.clone());
        assert!(normalize_entry(&mut entry).is_err());
        every.interval = 3;
        entry.rule = Some(every);
        normalize_entry(&mut entry).unwrap();
        assert!(entry.rule.as_ref().unwrap().weekdays.is_empty());
    }

    #[test]
    fn reminders_depend_on_all_day() {
        let mut timed = sample(KIND_EVENT, Some("2027-01-09"), Some("15:00"));
        timed.reminders = vec![10, 1440, 10];
        normalize_entry(&mut timed).unwrap();
        assert_eq!(timed.reminders, vec![1440, 10]);
        timed.reminders = vec![-540];
        assert!(normalize_entry(&mut timed).is_err());
        timed.reminders = vec![1, 2, 3, 4];
        assert!(normalize_entry(&mut timed).is_err());

        let mut all_day = sample(KIND_EVENT, Some("2027-01-09"), None);
        all_day.reminders = vec![-540, 240];
        normalize_entry(&mut all_day).unwrap();
        assert_eq!(all_day.reminders, vec![240, -540]);
        all_day.reminders = vec![-1440];
        assert!(normalize_entry(&mut all_day).is_err());
    }

    #[test]
    fn patch_keeps_span_and_resets_reminders_when_meaning_changes() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-09"), None);
        entry.end_date = Some("2027-01-11".into());
        entry.reminders = vec![-540];
        let patch: FamilyEntryPatch =
            serde_json::from_str(r#"{"startDate":"2027-02-01"}"#).unwrap();
        apply_patch(&mut entry, &patch);
        assert_eq!(entry.end_date.as_deref(), Some("2027-02-03"));
        assert_eq!(entry.reminders, vec![-540]);

        let patch: FamilyEntryPatch =
            serde_json::from_str(r#"{"startTime":"15:00","endDate":null}"#).unwrap();
        apply_patch(&mut entry, &patch);
        assert_eq!(entry.reminders, vec![30]);
        normalize_entry(&mut entry).unwrap();

        // 去掉日期：提醒一起清空。
        let mut todo = sample(KIND_TODO, Some("2027-01-09"), Some("18:00"));
        todo.reminders = vec![0];
        let patch: FamilyEntryPatch =
            serde_json::from_str(r#"{"startDate":null,"startTime":null}"#).unwrap();
        apply_patch(&mut todo, &patch);
        normalize_entry(&mut todo).unwrap();
        assert!(todo.reminders.is_empty());
    }

    #[test]
    fn skipped_dates_after_the_end_survive_so_undo_keeps_them_deleted() {
        let mut entry = sample(KIND_TODO, Some("2027-01-06"), None);
        entry.rule = Some(rule(FREQ_WEEKLY, &[3], None));
        entry.skipped_dates = vec!["2027-01-20".into()];
        // “删除 1 月 13 日及以后”：之前单独删掉的 1 月 20 日仍记着。
        entry.rule = Some(rule(FREQ_WEEKLY, &[3], Some("2027-01-12")));
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.skipped_dates, vec!["2027-01-20"]);
        // 撤销后它不会重新出现。
        entry.rule = Some(rule(FREQ_WEEKLY, &[3], None));
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.skipped_dates, vec!["2027-01-20"]);
    }

    #[test]
    fn skipped_dates_outside_the_rule_are_dropped() {
        let mut entry = sample(KIND_EVENT, Some("2027-01-06"), None);
        entry.rule = Some(rule(FREQ_WEEKLY, &[3], None));
        entry.skipped_dates = vec!["2027-01-13".into(), "2027-01-14".into(), "bad".into()];
        normalize_entry(&mut entry).unwrap();
        assert_eq!(entry.skipped_dates, vec!["2027-01-13"]);
        entry.rule = None;
        normalize_entry(&mut entry).unwrap();
        assert!(entry.skipped_dates.is_empty());
    }

    #[test]
    fn colors_are_spread_out() {
        assert_eq!(pick_color(std::iter::empty()), "blue");
        assert_eq!(pick_color(["blue", "rose"].into_iter()), "green");
        assert_eq!(pick_color(PERSON_COLORS.iter().copied()), "blue");
    }

    #[test]
    fn schedule_change_ignores_text() {
        let before = sample(KIND_EVENT, Some("2027-01-09"), Some("15:00"));
        let mut after = before.clone();
        after.title = "看牙医".into();
        after.note = "带病历".into();
        assert!(!schedule_changed(&before, &after));
        after.people = vec!["p1".into()];
        assert!(schedule_changed(&before, &after));
    }
}
