//! 阅读成长（v3.2.14）：读者（本人 / 代管）、管理人与邀请、书架、读书计划、阅读记录与封面的协议 DTO 与校验。
//!
//! 阅读数据只存云端（与物品管理相同），不进入客户端 SQLite 业务库与同步协议，与 `SCHEMA_VERSION` 无关。
//! 每个读者有一个版本号 `version`：每次写入在同一事务里加一，经 SSE `event: reading` 通知该读者的
//! 全部管理人，客户端按读者整体重新拉取快照（数据量小，不做增量游标）。

use serde::{Deserialize, Serialize};

use crate::presence::Presence;

/// 服务端支持阅读成长（健康接口 `readingFeatures`）。
pub const READING_FEATURE_CORE: &str = "reading.core";
pub const READING_FEATURES: &[&str] = &[READING_FEATURE_CORE];

/// 每个账号最多管理的读者数（含“我”）。
pub const MAX_READERS_PER_USER: i64 = 10;
/// 每个读者最多的管理人数（含所有人）。
pub const MAX_MANAGERS_PER_READER: i64 = 6;
pub const MAX_BOOKS_PER_READER: i64 = 2_000;
pub const MAX_PLANS_PER_READER: i64 = 200;
pub const MAX_LOGS_PER_DAY: i64 = 20;
pub const MAX_PLAN_BOOKS: usize = 100;
pub const MAX_READER_NAME_CHARS: usize = 20;
pub const MAX_BOOK_TITLE_CHARS: usize = 60;
pub const MAX_AUTHOR_CHARS: usize = 40;
pub const MAX_PLAN_TITLE_CHARS: usize = 40;
pub const MAX_TEXT_CHARS: usize = 500;
pub const MAX_MINUTES: i32 = 600;
pub const MAX_PAGES: i32 = 100_000;
/// 计划最长跨度（天）。
pub const MAX_PLAN_DAYS: i64 = 366;
/// 新建阅读记录最多补记多少天前的。
pub const MAX_BACKFILL_DAYS: i64 = 30;
/// 快照里带上最近多少天的阅读记录（更早的按年份另取）。
pub const SNAPSHOT_LOG_DAYS: i64 = 400;
pub const SNAPSHOT_ACTIVITIES: i64 = 30;
pub const INVITE_EXPIRE_DAYS: i64 = 7;
pub const ACTIVITY_RETENTION_DAYS: i64 = 365;
/// 封面单张上限（前端已压缩到约 150 KB）。
pub const COVER_MAX_BYTES: u64 = 2 * 1024 * 1024;

pub const READER_SELF: &str = "self";
pub const READER_MANAGED: &str = "managed";
pub const ROLE_OWNER: &str = "owner";
pub const ROLE_MANAGER: &str = "manager";
/// 邀请对方共同管理这个读者（由读者所有人发出）。
pub const INVITE_MANAGE: &str = "manage";
/// 请求为对方制定计划（对方同意后发起人成为对方本人读者的共同管理人）。
pub const INVITE_PLAN_FOR: &str = "plan_for";
pub const INVITE_PENDING: &str = "pending";
pub const INVITE_ACCEPTED: &str = "accepted";
pub const INVITE_DECLINED: &str = "declined";
pub const INVITE_CANCELLED: &str = "cancelled";

pub const BOOK_STATUSES: &[&str] = &["want", "reading", "finished", "abandoned"];
pub const BOOK_WANT: &str = "want";
pub const BOOK_READING: &str = "reading";
pub const BOOK_FINISHED: &str = "finished";
pub const BOOK_CATEGORIES: &[&str] = &[
    "picture",
    "children",
    "literature",
    "science",
    "history",
    "social",
    "growth",
    "language",
    "study",
    "other",
];
pub const PLAN_PERIODS: &[&str] = &["week", "month", "custom"];
/// 读者头像颜色（取工作台色板）。
pub const READER_COLORS: &[&str] = &[
    "green", "blue", "violet", "amber", "rose", "cyan", "orange", "slate",
];

// ---------- DTO ----------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingReader {
    pub id: String,
    /// `self` / `managed`
    pub kind: String,
    pub name: String,
    pub color: String,
    pub birth_year: Option<i32>,
    /// 本人读者对应的账号。
    pub self_user_id: Option<String>,
    pub owner_id: String,
    /// 当前账号的角色：`owner` / `manager`。
    pub my_role: String,
    pub version: i64,
    /// 最近一次阅读的日期（列表上显示“今天读过”）。
    pub last_read_on: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingManager {
    pub user_id: String,
    pub username: String,
    pub nickname: String,
    pub role: String,
    pub joined_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingInvite {
    pub id: String,
    /// `manage` / `plan_for`
    pub kind: String,
    pub reader_id: String,
    pub reader_name: String,
    pub from_user_id: String,
    pub from_name: String,
    pub to_user_id: String,
    pub to_name: String,
    pub to_username: String,
    pub status: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingReaderList {
    pub readers: Vec<ReadingReader>,
    /// 收到的待处理邀请 / 请求。
    pub invites: Vec<ReadingInvite>,
    /// 自己发出、还在等待对方同意的“为对方制定计划”请求。
    pub sent: Vec<ReadingInvite>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingUser {
    pub id: String,
    pub username: String,
    pub nickname: String,
    /// 已是该读者的管理人（或已在为对方制定计划）。
    #[serde(default)]
    pub manager: bool,
    /// 已有待处理的邀请。
    #[serde(default)]
    pub invited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingCover {
    /// 大图（长边 ≤ 800 px）的 SHA-256。
    pub sha256: String,
    /// 缩略图（长边 240 px）的 SHA-256。
    pub thumb: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingBook {
    pub id: String,
    pub title: String,
    pub author: String,
    pub total_pages: Option<i32>,
    pub category: String,
    pub status: String,
    pub started_on: Option<String>,
    pub finished_on: Option<String>,
    pub rating: Option<i32>,
    pub review: String,
    pub cover: Option<ReadingCover>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingPlanBook {
    pub book_id: String,
    /// 这本书的目标完成日期。
    #[serde(default)]
    pub due: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingPlan {
    pub id: String,
    pub title: String,
    /// `week` / `month` / `custom`
    pub period: String,
    pub start_date: String,
    pub end_date: String,
    pub daily_minutes: Option<i32>,
    pub weekly_days: Option<i32>,
    pub books: Vec<ReadingPlanBook>,
    pub note: String,
    pub created_by: String,
    pub created_by_name: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingLog {
    pub id: String,
    pub book_id: Option<String>,
    /// 记录时的书名（书删除后仍能显示）；空为自由阅读。
    pub book_title: String,
    pub read_on: String,
    pub minutes: i32,
    /// 读到第几页。
    pub page_to: Option<i32>,
    pub note: String,
    /// 亲子共读。
    pub together: bool,
    pub recorded_by: String,
    pub recorded_by_name: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingActivity {
    pub id: i64,
    pub actor_id: String,
    pub actor_name: String,
    pub summary: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderSnapshot {
    pub reader: ReadingReader,
    pub managers: Vec<ReadingManager>,
    /// 与该读者有关、仍在等待的邀请（管理人可见）。
    pub invites: Vec<ReadingInvite>,
    pub books: Vec<ReadingBook>,
    pub plans: Vec<ReadingPlan>,
    /// 最近 [`SNAPSHOT_LOG_DAYS`] 天的阅读记录（按日期倒序）。
    pub logs: Vec<ReadingLog>,
    /// 快照里的记录从哪天开始（更早的经 `logs?year=` 另取）。
    pub logs_since: String,
    pub activities: Vec<ReadingActivity>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingLogPage {
    pub year: i32,
    pub logs: Vec<ReadingLog>,
}

/// 写操作的结果：新的版本号（客户端据此判断是否需要重新拉取）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingMutation {
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingUploadedFile {
    pub sha256: String,
    pub size: i64,
    pub mime: String,
    pub deduplicated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingFileLookup {
    pub sha256: String,
    pub size: i64,
}

/// SSE `event: reading`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingEventPayload {
    /// 空为与具体读者无关（如收到邀请）。
    pub reader_id: Option<String>,
    pub version: i64,
    /// `data`（书 / 计划 / 记录）、`managers`（管理人或读者信息）、`invite`（邀请）、`removed`（不再能管理）。
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingStats {
    pub readers: i64,
    pub managed_readers: i64,
    pub plans: i64,
    pub logs: i64,
    pub cover_files: i64,
    pub cover_bytes: i64,
}

// ---------- 请求 ----------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub birth_year: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub birth_year: Presence<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingInviteRequest {
    pub user_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanForRequest {
    pub user_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookInput {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub total_pages: Option<i32>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub started_on: Option<String>,
    #[serde(default)]
    pub finished_on: Option<String>,
    #[serde(default)]
    pub rating: Option<i32>,
    #[serde(default)]
    pub review: String,
    #[serde(default)]
    pub cover: Option<ReadingCover>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BookPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub total_pages: Presence<i32>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub started_on: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub finished_on: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub rating: Presence<i32>,
    #[serde(default)]
    pub review: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub cover: Presence<ReadingCover>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanInput {
    pub id: String,
    pub title: String,
    pub period: String,
    pub start_date: String,
    pub end_date: String,
    #[serde(default)]
    pub daily_minutes: Option<i32>,
    #[serde(default)]
    pub weekly_days: Option<i32>,
    #[serde(default)]
    pub books: Vec<ReadingPlanBook>,
    #[serde(default)]
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub period: Option<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub end_date: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub daily_minutes: Presence<i32>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub weekly_days: Presence<i32>,
    #[serde(default)]
    pub books: Option<Vec<ReadingPlanBook>>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogInput {
    pub id: String,
    #[serde(default)]
    pub book_id: Option<String>,
    pub read_on: String,
    pub minutes: i32,
    #[serde(default)]
    pub page_to: Option<i32>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub together: bool,
    /// 同时把这本书标记为读完（读完日期 = 记录日期）。
    #[serde(default)]
    pub finish_book: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogPatch {
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub book_id: Presence<String>,
    #[serde(default)]
    pub read_on: Option<String>,
    #[serde(default)]
    pub minutes: Option<i32>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub page_to: Presence<i32>,
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub together: Option<bool>,
}

// ---------- 校验 ----------

fn bounded(value: &str, max: usize, label: &str) -> Result<String, String> {
    let cleaned: String = value.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Err(format!("{label}不能为空"));
    }
    if cleaned.chars().count() > max {
        return Err(format!("{label}不能超过 {max} 个字"));
    }
    Ok(cleaned.to_string())
}

fn optional_text(value: &str, max: usize, label: &str) -> Result<String, String> {
    let cleaned: String = value
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.chars().count() > max {
        return Err(format!("{label}不能超过 {max} 个字"));
    }
    Ok(cleaned.to_string())
}

fn one_of(value: &str, allowed: &[&str], label: &str) -> Result<String, String> {
    let value = value.trim();
    allowed
        .contains(&value)
        .then(|| value.to_string())
        .ok_or_else(|| format!("{label}无效"))
}

pub fn normalize_reader_name(value: &str) -> Result<String, String> {
    bounded(value, MAX_READER_NAME_CHARS, "读者名称")
}

pub fn normalize_book_title(value: &str) -> Result<String, String> {
    bounded(value, MAX_BOOK_TITLE_CHARS, "书名")
}

pub fn normalize_author(value: &str) -> Result<String, String> {
    optional_text(value, MAX_AUTHOR_CHARS, "作者")
}

pub fn normalize_plan_title(value: &str) -> Result<String, String> {
    bounded(value, MAX_PLAN_TITLE_CHARS, "计划名称")
}

/// 感想、短评、计划备注。
pub fn normalize_text(value: &str, label: &str) -> Result<String, String> {
    optional_text(value, MAX_TEXT_CHARS, label)
}

pub fn validate_reader_color(value: &str) -> Result<String, String> {
    one_of(value, READER_COLORS, "颜色")
}

pub fn validate_book_status(value: &str) -> Result<String, String> {
    one_of(value, BOOK_STATUSES, "书的状态")
}

pub fn validate_book_category(value: &str) -> Result<String, String> {
    one_of(value, BOOK_CATEGORIES, "书的分类")
}

pub fn validate_plan_period(value: &str) -> Result<String, String> {
    one_of(value, PLAN_PERIODS, "计划周期")
}

/// 出生年份：1900 到今年。
pub fn validate_birth_year(year: i32, current_year: i32) -> Result<i32, String> {
    if (1900..=current_year).contains(&year) {
        Ok(year)
    } else {
        Err("出生年份无效".to_string())
    }
}

pub fn validate_minutes(minutes: i32) -> Result<i32, String> {
    if (1..=MAX_MINUTES).contains(&minutes) {
        Ok(minutes)
    } else {
        Err(format!("阅读时长须在 1–{MAX_MINUTES} 分钟之间"))
    }
}

pub fn validate_pages(pages: i32, label: &str) -> Result<i32, String> {
    if (1..=MAX_PAGES).contains(&pages) {
        Ok(pages)
    } else {
        Err(format!("{label}须在 1–{MAX_PAGES} 之间"))
    }
}

pub fn validate_rating(rating: i32) -> Result<i32, String> {
    if (1..=5).contains(&rating) {
        Ok(rating)
    } else {
        Err("评分须在 1–5 星之间".to_string())
    }
}

/// 计划的每日分钟（1–600）与每周天数（1–7）。
pub fn validate_daily_minutes(value: i32) -> Result<i32, String> {
    validate_minutes(value).map_err(|_| format!("每日时长须在 1–{MAX_MINUTES} 分钟之间"))
}

pub fn validate_weekly_days(value: i32) -> Result<i32, String> {
    if (1..=7).contains(&value) {
        Ok(value)
    } else {
        Err("每周阅读天数须在 1–7 之间".to_string())
    }
}

/// 客户端生成的 ID：8–36 位字母、数字或 `-`。
pub fn validate_id(id: &str) -> Result<String, String> {
    crate::inventory::validate_id(id)
}

/// `YYYY-MM-DD`。
pub fn parse_date(value: &str) -> Result<chrono::NaiveDate, String> {
    chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|_| "日期格式无效".to_string())
}

/// 计划起止：结束不早于开始，跨度不超过 [`MAX_PLAN_DAYS`]。
pub fn validate_plan_range(
    start: &str,
    end: &str,
) -> Result<(chrono::NaiveDate, chrono::NaiveDate), String> {
    let start = parse_date(start)?;
    let end = parse_date(end)?;
    if end < start {
        return Err("结束日期不能早于开始日期".to_string());
    }
    if (end - start).num_days() + 1 > MAX_PLAN_DAYS {
        return Err(format!("计划最长 {MAX_PLAN_DAYS} 天"));
    }
    Ok((start, end))
}

/// 新建阅读记录的日期：不晚于明天（时区差），不早于 [`MAX_BACKFILL_DAYS`] 天前。
pub fn validate_new_log_date(
    value: &str,
    today: chrono::NaiveDate,
) -> Result<chrono::NaiveDate, String> {
    let date = parse_date(value)?;
    if date > today + chrono::Duration::days(1) {
        return Err("不能记录未来的阅读".to_string());
    }
    if date < today - chrono::Duration::days(MAX_BACKFILL_DAYS) {
        return Err(format!("最多补记 {MAX_BACKFILL_DAYS} 天内的阅读"));
    }
    Ok(date)
}

/// 封面图片：只收 WebP / JPEG / PNG。
pub fn cover_mime(head: &[u8]) -> Option<&'static str> {
    crate::inventory::photo_mime(head)
}

pub fn validate_cover(cover: &ReadingCover) -> Result<ReadingCover, String> {
    let sha256 = cover.sha256.trim().to_ascii_lowercase();
    let thumb = cover.thumb.trim().to_ascii_lowercase();
    if crate::chat::is_sha256_hex(&sha256) && crate::chat::is_sha256_hex(&thumb) {
        Ok(ReadingCover { sha256, thumb })
    } else {
        Err("封面标识无效".to_string())
    }
}

/// 书的分类显示名。
pub fn category_label(key: &str) -> &'static str {
    match key {
        "picture" => "绘本",
        "children" => "童书",
        "literature" => "文学",
        "science" => "科普",
        "history" => "历史",
        "social" => "社科",
        "growth" => "成长",
        "language" => "外语",
        "study" => "教辅",
        _ => "其他",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn names_and_texts_are_trimmed_and_bounded() {
        assert_eq!(normalize_reader_name("  朵朵 ").unwrap(), "朵朵");
        assert!(normalize_reader_name("   ").is_err());
        assert!(normalize_book_title(&"书".repeat(61)).is_err());
        assert_eq!(normalize_author(" ").unwrap(), "");
        assert_eq!(
            normalize_text("第一行\n第二行", "感想").unwrap(),
            "第一行\n第二行"
        );
        assert!(normalize_text(&"字".repeat(501), "感想").is_err());
    }

    #[test]
    fn enums_reject_unknown_values() {
        assert!(validate_book_status("finished").is_ok());
        assert!(validate_book_status("done").is_err());
        assert!(validate_book_category("picture").is_ok());
        assert!(validate_plan_period("year").is_err());
        assert!(validate_reader_color("green").is_ok());
        assert!(validate_reader_color("#fff").is_err());
    }

    #[test]
    fn numbers_have_ranges() {
        assert!(validate_minutes(0).is_err());
        assert!(validate_minutes(600).is_ok());
        assert!(validate_minutes(601).is_err());
        assert!(validate_rating(6).is_err());
        assert!(validate_weekly_days(7).is_ok());
        assert!(validate_birth_year(2018, 2026).is_ok());
        assert!(validate_birth_year(2027, 2026).is_err());
    }

    #[test]
    fn plan_range_is_checked() {
        assert!(validate_plan_range("2026-12-01", "2026-12-31").is_ok());
        assert!(validate_plan_range("2026-12-31", "2026-12-01").is_err());
        assert!(validate_plan_range("2026-01-01", "2026-12-31").is_ok());
        assert!(validate_plan_range("2026-01-01", "2027-01-02").is_err());
        assert!(validate_plan_range("2026-13-01", "2026-12-31").is_err());
    }

    #[test]
    fn new_logs_can_backfill_thirty_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 12).unwrap();
        assert!(validate_new_log_date("2026-12-12", today).is_ok());
        assert!(validate_new_log_date("2026-12-13", today).is_ok());
        assert!(validate_new_log_date("2026-12-14", today).is_err());
        assert!(validate_new_log_date("2026-11-12", today).is_ok());
        assert!(validate_new_log_date("2026-11-11", today).is_err());
    }

    #[test]
    fn covers_need_two_hashes() {
        let hash = "a".repeat(64);
        let cover = ReadingCover {
            sha256: hash.to_uppercase(),
            thumb: hash.clone(),
        };
        assert_eq!(validate_cover(&cover).unwrap().sha256, hash);
        assert!(validate_cover(&ReadingCover {
            sha256: "x".into(),
            thumb: hash
        })
        .is_err());
    }

    #[test]
    fn patches_distinguish_absent_and_null() {
        let patch: BookPatch = serde_json::from_str(r#"{"rating":null,"title":"新书"}"#).unwrap();
        assert_eq!(patch.rating, Presence::Null);
        assert!(patch.total_pages.is_absent());
        assert_eq!(patch.title.as_deref(), Some("新书"));
    }
}
