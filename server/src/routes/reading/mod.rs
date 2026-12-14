//! 阅读成长（v3.2.14）：读者（本人 / 代管）、管理人与邀请、书架、计划、阅读记录、封面与动态。
//!
//! - 每个读者接口都先校验当前账号是管理人（非管理人一律 404）；`READING_ENABLED=false` 时整体返回 403。
//! - 写操作在事务里锁住读者行并把 `version` 加一，同时写一条动态；提交后经 SSE `event: reading`
//!   通知该读者的全部管理人，客户端重新拉取该读者的快照。
//! - 数据量小，书 / 计划 / 记录直接删除，不留墓碑。

mod data;
mod files;
mod maintenance;
mod readers;

use axum::{extract::FromRequestParts, http::request::Parts};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, Row};
use task_reminder_core::reading::{
    ReadingBook, ReadingCover, ReadingEventPayload, ReadingLog, ReadingPlan, ReadingPlanBook,
    ReadingReader, ROLE_OWNER,
};

use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::state::AppState;

pub use data::{
    create_book, create_log, create_plan, delete_book, delete_log, delete_plan, update_book,
    update_log, update_plan,
};
pub use files::{download_file, lookup_file, upload_file};
pub use maintenance::{admin_stats, handle_user_deleted, run_cleanup, spawn_cleanup_task};
pub use readers::{
    accept_invite, cancel_invite, create_invites, create_reader, decline_invite, delete_reader,
    list_readers, remove_manager, request_plan_for, search_users, snapshot, update_reader,
    year_logs,
};

/// 已登录且阅读成长开启时的请求上下文。
pub struct ReadingUser(pub AuthUser);

impl FromRequestParts<AppState> for ReadingUser {
    type Rejection = ServerError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ServerResult<Self> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if !state.config.reading_enabled {
            return Err(ServerError::Forbidden(
                "服务端已关闭阅读成长功能".to_string(),
            ));
        }
        Ok(Self(user))
    }
}

pub(crate) fn now_utc() -> NaiveDateTime {
    Utc::now().naive_utc()
}

pub(crate) fn format_time(value: NaiveDateTime) -> String {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn format_date(value: NaiveDate) -> String {
    value.format("%Y-%m-%d").to_string()
}

fn format_opt_date(value: Option<NaiveDate>) -> Option<String> {
    value.map(format_date)
}

/// 业务时区的“今天”（新建记录的补记范围按它判断）。
fn today(state: &AppState) -> NaiveDate {
    Utc::now()
        .with_timezone(&state.config.business_timezone)
        .date_naive()
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::BadRequest(message.into())
}

fn not_found() -> ServerError {
    ServerError::NotFound("读者不存在或你已不是管理人".to_string())
}

async fn user_display_name(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<String> {
    let row = sqlx::query("SELECT username, nickname FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(match row {
        Some(row) => crate::routes::inventory::display_name(
            &row.try_get::<String, _>("nickname")?,
            &row.try_get::<String, _>("username")?,
        ),
        None => "已删除账号".to_string(),
    })
}

/// 当前账号对某个读者的身份。
#[derive(Clone, Debug)]
pub(crate) struct ReaderAccess {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub role: String,
}

impl ReaderAccess {
    fn require_owner(&self) -> ServerResult<()> {
        if self.role == ROLE_OWNER {
            Ok(())
        } else {
            Err(ServerError::Forbidden(
                "只有读者的所有人可以操作".to_string(),
            ))
        }
    }
}

/// 校验读者存在且当前账号是管理人（否则一律 404，不暴露读者是否存在）。
pub(crate) async fn require_manager<'e, E>(
    executor: E,
    user_id: &str,
    reader_id: &str,
) -> ServerResult<ReaderAccess>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let row = sqlx::query(
        "SELECT r.id, r.kind, r.name, m.role
         FROM reading_readers r
         INNER JOIN reading_managers m ON m.reader_id = r.id AND m.user_id = ?
         WHERE r.id = ?",
    )
    .bind(user_id)
    .bind(reader_id)
    .fetch_optional(executor)
    .await?
    .ok_or_else(not_found)?;
    Ok(ReaderAccess {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        role: row.try_get("role")?,
    })
}

/// 锁住读者行、把版本号加一并返回新版本号（须在写操作的事务里调用）。
pub(crate) async fn bump_version(conn: &mut MySqlConnection, reader_id: &str) -> ServerResult<i64> {
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM reading_readers WHERE id = ? FOR UPDATE")
            .bind(reader_id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(not_found)?;
    let version = version + 1;
    sqlx::query("UPDATE reading_readers SET version = ?, updated_at = ? WHERE id = ?")
        .bind(version)
        .bind(now_utc())
        .bind(reader_id)
        .execute(&mut *conn)
        .await?;
    Ok(version)
}

pub(crate) async fn manager_ids<'e, E>(executor: E, reader_id: &str) -> ServerResult<Vec<String>>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    Ok(
        sqlx::query_scalar("SELECT user_id FROM reading_managers WHERE reader_id = ?")
            .bind(reader_id)
            .fetch_all(executor)
            .await?,
    )
}

/// 通知读者的全部管理人（提交事务之后调用）。
pub(crate) async fn notify_reader(state: &AppState, reader_id: &str, version: i64, kind: &str) {
    match manager_ids(&state.pool, reader_id).await {
        Ok(ids) => notify_users(state, &ids, Some(reader_id), version, kind),
        Err(err) => tracing::warn!(error = %err, "读取读者管理人失败"),
    }
}

pub(crate) fn notify_users(
    state: &AppState,
    user_ids: &[String],
    reader_id: Option<&str>,
    version: i64,
    kind: &str,
) {
    state.events.publish_to_users(
        user_ids,
        ServerEvent::Reading(ReadingEventPayload {
            reader_id: reader_id.map(str::to_string),
            version,
            kind: kind.to_string(),
        }),
    );
}

/// 写一条动态（谁做了什么）。
pub(crate) async fn record_activity(
    conn: &mut MySqlConnection,
    reader_id: &str,
    actor_id: &str,
    summary: String,
) -> ServerResult<()> {
    let actor_name = user_display_name(conn, actor_id).await?;
    let mut summary: String = summary.chars().take(480).collect();
    // v3.2.15：经桌面端本地接口（AI）写入时标注来源。
    summary.push_str(super::inventory::source_suffix());
    sqlx::query(
        "INSERT INTO reading_activities (reader_id, actor_id, actor_name, summary, created_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(reader_id)
    .bind(actor_id)
    .bind(actor_name)
    .bind(summary)
    .bind(now_utc())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---------- 行读取 ----------

pub(crate) const READER_COLUMNS: &str = "r.id, r.kind, r.name, r.color, r.birth_year, r.self_user_id, r.owner_id, r.version, r.created_at, m.role,
     (SELECT MAX(l.read_on) FROM reading_logs l WHERE l.reader_id = r.id) AS last_read_on";

pub(crate) fn reader_from_row(row: &MySqlRow) -> ServerResult<ReadingReader> {
    Ok(ReadingReader {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        color: row.try_get("color")?,
        birth_year: row.try_get("birth_year")?,
        self_user_id: row.try_get("self_user_id")?,
        owner_id: row.try_get("owner_id")?,
        my_role: row.try_get("role")?,
        version: row.try_get("version")?,
        last_read_on: format_opt_date(row.try_get("last_read_on")?),
        created_at: format_time(row.try_get("created_at")?),
    })
}

pub(crate) async fn load_reader(
    conn: &mut MySqlConnection,
    reader_id: &str,
    user_id: &str,
) -> ServerResult<ReadingReader> {
    let row = sqlx::query(&format!(
        "SELECT {READER_COLUMNS} FROM reading_readers r
         INNER JOIN reading_managers m ON m.reader_id = r.id AND m.user_id = ?
         WHERE r.id = ?"
    ))
    .bind(user_id)
    .bind(reader_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(not_found)?;
    reader_from_row(&row)
}

pub(crate) const BOOK_COLUMNS: &str =
    "id, title, author, total_pages, category, status, started_on, finished_on, rating, review,
     cover_sha256, cover_thumb, created_by, created_at, updated_at";

pub(crate) fn book_from_row(row: &MySqlRow) -> ServerResult<ReadingBook> {
    let sha256: Option<String> = row.try_get("cover_sha256")?;
    let thumb: Option<String> = row.try_get("cover_thumb")?;
    Ok(ReadingBook {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        author: row.try_get("author")?,
        total_pages: row.try_get("total_pages")?,
        category: row.try_get("category")?,
        status: row.try_get("status")?,
        started_on: format_opt_date(row.try_get("started_on")?),
        finished_on: format_opt_date(row.try_get("finished_on")?),
        rating: row.try_get::<Option<i8>, _>("rating")?.map(i32::from),
        review: row.try_get("review")?,
        cover: match (sha256, thumb) {
            (Some(sha256), Some(thumb)) => Some(ReadingCover { sha256, thumb }),
            _ => None,
        },
        created_by: row.try_get("created_by")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
    })
}

pub(crate) const PLAN_COLUMNS: &str =
    "p.id, p.title, p.period, p.start_date, p.end_date, p.daily_minutes, p.weekly_days,
     CAST(p.books AS CHAR) AS books, p.note, p.created_by, p.created_at, p.updated_at,
     COALESCE(NULLIF(TRIM(u.nickname), ''), u.username, '已删除账号') AS created_by_name";

pub(crate) fn plan_from_row(row: &MySqlRow) -> ServerResult<ReadingPlan> {
    let books: Option<String> = row.try_get("books")?;
    Ok(ReadingPlan {
        id: row.try_get("id")?,
        title: row.try_get("title")?,
        period: row.try_get("period")?,
        start_date: format_date(row.try_get("start_date")?),
        end_date: format_date(row.try_get("end_date")?),
        daily_minutes: row.try_get("daily_minutes")?,
        weekly_days: row.try_get("weekly_days")?,
        books: books
            .and_then(|text| serde_json::from_str::<Vec<ReadingPlanBook>>(&text).ok())
            .unwrap_or_default(),
        note: row.try_get("note")?,
        created_by: row.try_get("created_by")?,
        created_by_name: row.try_get("created_by_name")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
    })
}

pub(crate) const LOG_COLUMNS: &str = "l.id, l.book_id, l.book_title, l.read_on, l.minutes, l.page_to, l.note, l.together, l.recorded_by, l.created_at,
     COALESCE(NULLIF(TRIM(u.nickname), ''), u.username, '已删除账号') AS recorded_by_name";

pub(crate) fn log_from_row(row: &MySqlRow) -> ServerResult<ReadingLog> {
    Ok(ReadingLog {
        id: row.try_get("id")?,
        book_id: row.try_get("book_id")?,
        book_title: row.try_get("book_title")?,
        read_on: format_date(row.try_get("read_on")?),
        minutes: row.try_get("minutes")?,
        page_to: row.try_get("page_to")?,
        note: row.try_get("note")?,
        together: row.try_get::<i8, _>("together")? != 0,
        recorded_by: row.try_get("recorded_by")?,
        recorded_by_name: row.try_get("recorded_by_name")?,
        created_at: format_time(row.try_get("created_at")?),
    })
}

/// 书名用于动态：`《书名》`。
fn quoted(title: &str) -> String {
    format!("《{title}》")
}
