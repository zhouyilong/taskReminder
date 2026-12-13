//! 读者、管理人与邀请；读者快照与按年份取阅读记录。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{Datelike, Duration, NaiveDate};
use serde::Deserialize;
use sqlx::{MySql, MySqlConnection, QueryBuilder, Row};
use task_reminder_core::chat::like_pattern;
use task_reminder_core::inventory::{MAX_USER_RESULTS, MIN_USER_QUERY_CHARS};
use task_reminder_core::reading::{
    normalize_reader_name, validate_birth_year, validate_id, validate_reader_color, PlanForRequest,
    ReaderInput, ReaderPatch, ReaderSnapshot, ReadingInvite, ReadingInviteRequest, ReadingLogPage,
    ReadingManager, ReadingReader, ReadingReaderList, ReadingUser as UserHit, INVITE_ACCEPTED,
    INVITE_CANCELLED, INVITE_DECLINED, INVITE_EXPIRE_DAYS, INVITE_MANAGE, INVITE_PENDING,
    INVITE_PLAN_FOR, MAX_MANAGERS_PER_READER, MAX_READERS_PER_USER, READER_MANAGED, READER_SELF,
    ROLE_MANAGER, ROLE_OWNER, SNAPSHOT_ACTIVITIES, SNAPSHOT_LOG_DAYS,
};
use uuid::Uuid;

use super::{
    bad, book_from_row, bump_version, format_date, format_time, load_reader, log_from_row,
    manager_ids, notify_reader, notify_users, now_utc, plan_from_row, reader_from_row,
    record_activity, require_manager, today, user_display_name, ReadingUser, BOOK_COLUMNS,
    LOG_COLUMNS, PLAN_COLUMNS, READER_COLUMNS,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 每个账号每小时最多发出的邀请 / 请求数。
const MAX_INVITES_PER_HOUR: usize = 30;
const DEFAULT_COLOR: &str = "green";

async fn self_reader_id(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM reading_readers WHERE self_user_id = ?")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// 取得（必要时创建）账号的本人读者。
pub(crate) async fn ensure_self_reader(state: &AppState, user_id: &str) -> ServerResult<String> {
    let mut conn = state.pool.acquire().await?;
    if let Some(id) = self_reader_id(&mut conn, user_id).await? {
        return Ok(id);
    }
    let name = user_display_name(&mut conn, user_id).await?;
    drop(conn);
    let mut tx = state.pool.begin().await?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc();
    let inserted = sqlx::query(
        "INSERT IGNORE INTO reading_readers
           (id, kind, self_user_id, name, color, owner_id, version, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&id)
    .bind(READER_SELF)
    .bind(user_id)
    .bind(name.chars().take(20).collect::<String>())
    .bind(DEFAULT_COLOR)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        tx.rollback().await?;
        return self_reader_id(&mut *state.pool.acquire().await?, user_id)
            .await?
            .ok_or_else(|| ServerError::Internal("创建本人读者失败".to_string()));
    }
    sqlx::query(
        "INSERT INTO reading_managers (reader_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(user_id)
    .bind(ROLE_OWNER)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(id)
}

async fn reader_count(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<i64> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM reading_managers WHERE user_id = ?")
            .bind(user_id)
            .fetch_one(&mut *conn)
            .await?,
    )
}

const INVITE_SQL: &str =
    "SELECT i.id, i.kind, i.reader_id, r.name AS reader_name, i.from_user_id, i.to_user_id,
       i.status, i.created_at, i.expires_at,
       COALESCE(NULLIF(TRIM(f.nickname), ''), f.username) AS from_name,
       COALESCE(NULLIF(TRIM(t.nickname), ''), t.username) AS to_name, t.username AS to_username
     FROM reading_invites i
     INNER JOIN reading_readers r ON r.id = i.reader_id
     INNER JOIN users f ON f.id = i.from_user_id
     INNER JOIN users t ON t.id = i.to_user_id";

fn invite_from_row(row: &sqlx::mysql::MySqlRow) -> ServerResult<ReadingInvite> {
    Ok(ReadingInvite {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        reader_id: row.try_get("reader_id")?,
        reader_name: row.try_get("reader_name")?,
        from_user_id: row.try_get("from_user_id")?,
        from_name: row.try_get("from_name")?,
        to_user_id: row.try_get("to_user_id")?,
        to_name: row.try_get("to_name")?,
        to_username: row.try_get("to_username")?,
        status: row.try_get("status")?,
        created_at: format_time(row.try_get("created_at")?),
        expires_at: format_time(row.try_get("expires_at")?),
    })
}

async fn pending_invites(
    conn: &mut MySqlConnection,
    condition: &str,
    value: &str,
) -> ServerResult<Vec<ReadingInvite>> {
    let rows = sqlx::query(&format!(
        "{INVITE_SQL} WHERE {condition} AND i.status = 'pending' AND i.expires_at > ? ORDER BY i.created_at DESC"
    ))
    .bind(value)
    .bind(now_utc())
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(invite_from_row).collect()
}

/// `GET /reading/readers`：我能管理的读者（首次调用时创建本人读者）、收到的邀请与发出的请求。
pub async fn list_readers(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
) -> ServerResult<Json<ReadingReaderList>> {
    ensure_self_reader(&state, &auth.user_id).await?;
    let mut conn = state.pool.acquire().await?;
    let rows = sqlx::query(&format!(
        "SELECT {READER_COLUMNS} FROM reading_readers r
         INNER JOIN reading_managers m ON m.reader_id = r.id AND m.user_id = ?
         ORDER BY (r.self_user_id = m.user_id) DESC, (m.role = 'owner') DESC, r.created_at"
    ))
    .bind(&auth.user_id)
    .fetch_all(&mut *conn)
    .await?;
    let readers = rows
        .iter()
        .map(reader_from_row)
        .collect::<ServerResult<Vec<_>>>()?;
    let invites = pending_invites(&mut conn, "i.to_user_id = ?", &auth.user_id).await?;
    let sent = pending_invites(
        &mut conn,
        "i.kind = 'plan_for' AND i.from_user_id = ?",
        &auth.user_id,
    )
    .await?;
    Ok(Json(ReadingReaderList {
        readers,
        invites,
        sent,
    }))
}

fn color_of(value: Option<&str>) -> ServerResult<String> {
    match value {
        Some(color) => validate_reader_color(color).map_err(bad),
        None => Ok(DEFAULT_COLOR.to_string()),
    }
}

fn birth_year_of(state: &AppState, value: i32) -> ServerResult<i32> {
    validate_birth_year(value, super::today(state).year()).map_err(bad)
}

/// `POST /reading/readers`：添加代管读者（孩子等没有账号的人）。重复提交同一 ID 时返回已有读者。
pub async fn create_reader(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Json(body): Json<ReaderInput>,
) -> ServerResult<(StatusCode, Json<ReadingReader>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let name = normalize_reader_name(&body.name).map_err(bad)?;
    let color = color_of(body.color.as_deref())?;
    let birth_year = body
        .birth_year
        .map(|year| birth_year_of(&state, year))
        .transpose()?;
    ensure_self_reader(&state, &auth.user_id).await?;
    let mut tx = state.pool.begin().await?;
    // 锁住本人读者行，串行化同一账号的并发新建（数量上限）。
    sqlx::query("SELECT id FROM reading_readers WHERE self_user_id = ? FOR UPDATE")
        .bind(&auth.user_id)
        .fetch_optional(&mut *tx)
        .await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT owner_id FROM reading_readers WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(owner) = existing {
        if owner != auth.user_id {
            return Err(ServerError::Conflict("读者 ID 已被占用".to_string()));
        }
        let reader = load_reader(&mut tx, &id, &auth.user_id).await?;
        tx.commit().await?;
        return Ok((StatusCode::OK, Json(reader)));
    }
    if reader_count(&mut tx, &auth.user_id).await? >= MAX_READERS_PER_USER {
        return Err(bad(format!(
            "每人最多管理 {MAX_READERS_PER_USER} 位读者（含自己）"
        )));
    }
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reading_readers (id, kind, self_user_id, name, color, birth_year, owner_id, version, created_at, updated_at)
         VALUES (?, ?, NULL, ?, ?, ?, ?, 1, ?, ?)",
    )
    .bind(&id)
    .bind(READER_MANAGED)
    .bind(&name)
    .bind(&color)
    .bind(birth_year)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO reading_managers (reader_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth.user_id)
    .bind(ROLE_OWNER)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_activity(&mut tx, &id, &auth.user_id, format!("添加了读者「{name}」")).await?;
    let reader = load_reader(&mut tx, &id, &auth.user_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(reader)))
}

/// `PATCH /reading/readers/{id}`：改名、颜色、出生年份（所有人）。
pub async fn update_reader(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Json(body): Json<ReaderPatch>,
) -> ServerResult<Json<ReadingReader>> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    access.require_owner()?;
    let name = body
        .name
        .as_deref()
        .map(normalize_reader_name)
        .transpose()
        .map_err(bad)?;
    let color = body
        .color
        .as_deref()
        .map(validate_reader_color)
        .transpose()
        .map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    if let Some(name) = &name {
        sqlx::query("UPDATE reading_readers SET name = ? WHERE id = ?")
            .bind(name)
            .bind(&reader_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(color) = &color {
        sqlx::query("UPDATE reading_readers SET color = ? WHERE id = ?")
            .bind(color)
            .bind(&reader_id)
            .execute(&mut *tx)
            .await?;
    }
    if !body.birth_year.is_absent() {
        let year = body
            .birth_year
            .to_option()
            .map(|year| birth_year_of(&state, year))
            .transpose()?;
        sqlx::query("UPDATE reading_readers SET birth_year = ? WHERE id = ?")
            .bind(year)
            .bind(&reader_id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(name) = name.filter(|name| *name != access.name) {
        record_activity(
            &mut tx,
            &reader_id,
            &auth.user_id,
            format!("把读者「{}」改名为「{name}」", access.name),
        )
        .await?;
    }
    let reader = load_reader(&mut tx, &reader_id, &auth.user_id).await?;
    tx.commit().await?;
    notify_reader(&state, &reader_id, version, "managers").await;
    Ok(Json(reader))
}

/// `DELETE /reading/readers/{id}`：删除代管读者及其全部数据（所有人；本人读者不能删除）。
pub async fn delete_reader(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
) -> ServerResult<StatusCode> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    access.require_owner()?;
    if access.kind != READER_MANAGED {
        return Err(bad("不能删除本人读者"));
    }
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let managers = manager_ids(&mut *tx, &reader_id).await?;
    sqlx::query("DELETE FROM reading_readers WHERE id = ?")
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    notify_users(&state, &managers, Some(&reader_id), version, "removed");
    Ok(StatusCode::NO_CONTENT)
}

async fn load_managers(
    conn: &mut MySqlConnection,
    reader_id: &str,
) -> ServerResult<Vec<ReadingManager>> {
    let rows = sqlx::query(
        "SELECT m.user_id, u.username, u.nickname, m.role, m.joined_at
         FROM reading_managers m INNER JOIN users u ON u.id = m.user_id
         WHERE m.reader_id = ?
         ORDER BY (m.role = 'owner') DESC, m.joined_at, u.username",
    )
    .bind(reader_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(ReadingManager {
                user_id: row.try_get("user_id")?,
                username: row.try_get("username")?,
                nickname: row.try_get("nickname")?,
                role: row.try_get("role")?,
                joined_at: format_time(row.try_get("joined_at")?),
            })
        })
        .collect()
}

async fn logs_between(
    conn: &mut MySqlConnection,
    reader_id: &str,
    from: NaiveDate,
    to: Option<NaiveDate>,
) -> ServerResult<Vec<task_reminder_core::reading::ReadingLog>> {
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {LOG_COLUMNS} FROM reading_logs l LEFT JOIN users u ON u.id = l.recorded_by WHERE l.reader_id = "
    ));
    qb.push_bind(reader_id.to_string())
        .push(" AND l.read_on >= ")
        .push_bind(from);
    if let Some(to) = to {
        qb.push(" AND l.read_on <= ").push_bind(to);
    }
    qb.push(" ORDER BY l.read_on DESC, l.created_at DESC");
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(log_from_row).collect()
}

/// `GET /reading/readers/{id}/snapshot`：读者的全部书、计划、近期记录、管理人、邀请与动态。
pub async fn snapshot(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
) -> ServerResult<Json<ReaderSnapshot>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    // 可重复读的只读事务：各部分出自同一时刻。
    let mut tx = state.pool.begin().await?;
    let reader = load_reader(&mut tx, &reader_id, &auth.user_id).await?;
    let managers = load_managers(&mut tx, &reader_id).await?;
    let invites = pending_invites(&mut tx, "i.reader_id = ?", &reader_id).await?;
    let books = sqlx::query(&format!(
        "SELECT {BOOK_COLUMNS} FROM reading_books WHERE reader_id = ? ORDER BY created_at DESC"
    ))
    .bind(&reader_id)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(book_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let plans = sqlx::query(&format!(
        "SELECT {PLAN_COLUMNS} FROM reading_plans p LEFT JOIN users u ON u.id = p.created_by
         WHERE p.reader_id = ? ORDER BY p.end_date DESC, p.created_at DESC"
    ))
    .bind(&reader_id)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(plan_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let since = today(&state) - Duration::days(SNAPSHOT_LOG_DAYS);
    let logs = logs_between(&mut tx, &reader_id, since, None).await?;
    let activities = sqlx::query(
        "SELECT id, actor_id, actor_name, summary, created_at FROM reading_activities
         WHERE reader_id = ? ORDER BY id DESC LIMIT ?",
    )
    .bind(&reader_id)
    .bind(SNAPSHOT_ACTIVITIES)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(|row| {
        Ok(task_reminder_core::reading::ReadingActivity {
            id: row.try_get("id")?,
            actor_id: row.try_get("actor_id")?,
            actor_name: row.try_get("actor_name")?,
            summary: row.try_get("summary")?,
            created_at: format_time(row.try_get("created_at")?),
        })
    })
    .collect::<ServerResult<Vec<_>>>()?;
    tx.commit().await?;
    Ok(Json(ReaderSnapshot {
        reader,
        managers,
        invites,
        books,
        plans,
        logs,
        logs_since: format_date(since),
        activities,
    }))
}

#[derive(Debug, Deserialize)]
pub struct YearQuery {
    year: i32,
}

/// `GET /reading/readers/{id}/logs?year=2025`：某一年的全部阅读记录（年度统计用）。
pub async fn year_logs(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Query(query): Query<YearQuery>,
) -> ServerResult<Json<ReadingLogPage>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let from = NaiveDate::from_ymd_opt(query.year, 1, 1).ok_or_else(|| bad("年份无效"))?;
    let to = NaiveDate::from_ymd_opt(query.year, 12, 31).ok_or_else(|| bad("年份无效"))?;
    let mut conn = state.pool.acquire().await?;
    let logs = logs_between(&mut conn, &reader_id, from, Some(to)).await?;
    Ok(Json(ReadingLogPage {
        year: query.year,
        logs,
    }))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuery {
    #[serde(default)]
    q: String,
    /// 邀请共同管理时：标出已是该读者管理人、已邀请的人。
    #[serde(default)]
    reader_id: Option<String>,
}

/// `GET /reading/users?q=&readerId=`：按账号或昵称搜索用户（启用中、非本人）。
/// 不带 `readerId` 时标出“已在为对方制定计划”与“已发出请求”的人。
pub async fn search_users(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Query(query): Query<UserQuery>,
) -> ServerResult<Json<Vec<UserHit>>> {
    let keyword = query.q.trim();
    if keyword.chars().count() < MIN_USER_QUERY_CHARS {
        return Ok(Json(Vec::new()));
    }
    let keyword: String = keyword.chars().take(32).collect();
    let pattern = like_pattern(&keyword);
    let rows = sqlx::query(
        "SELECT id, username, nickname FROM users
         WHERE status = 1 AND id <> ? AND (username LIKE ? ESCAPE '!' OR nickname LIKE ? ESCAPE '!')
         ORDER BY (username = ?) DESC, username
         LIMIT ?",
    )
    .bind(&auth.user_id)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&keyword)
    .bind(MAX_USER_RESULTS as i64)
    .fetch_all(&state.pool)
    .await?;
    let now = now_utc();
    let (managers, invited): (Vec<String>, Vec<String>) = match query.reader_id.as_deref() {
        Some(reader_id) => {
            require_manager(&state.pool, &auth.user_id, reader_id).await?;
            let managers = manager_ids(&state.pool, reader_id).await?;
            let invited = sqlx::query_scalar(
                "SELECT to_user_id FROM reading_invites
                 WHERE reader_id = ? AND kind = 'manage' AND status = 'pending' AND expires_at > ?",
            )
            .bind(reader_id)
            .bind(now)
            .fetch_all(&state.pool)
            .await?;
            (managers, invited)
        }
        None => {
            // 我已在管理其本人读者的账号。
            let managers = sqlx::query_scalar(
                "SELECT r.self_user_id FROM reading_readers r
                 INNER JOIN reading_managers m ON m.reader_id = r.id AND m.user_id = ?
                 WHERE r.self_user_id IS NOT NULL",
            )
            .bind(&auth.user_id)
            .fetch_all(&state.pool)
            .await?;
            let invited = sqlx::query_scalar(
                "SELECT to_user_id FROM reading_invites
                 WHERE from_user_id = ? AND kind = 'plan_for' AND status = 'pending' AND expires_at > ?",
            )
            .bind(&auth.user_id)
            .bind(now)
            .fetch_all(&state.pool)
            .await?;
            (managers, invited)
        }
    };
    let users = rows
        .iter()
        .map(|row| {
            let id: String = row.try_get("id")?;
            Ok(UserHit {
                manager: managers.contains(&id),
                invited: invited.contains(&id),
                username: row.try_get("username")?,
                nickname: row.try_get("nickname")?,
                id,
            })
        })
        .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(users))
}

fn acquire_invite_quota(state: &AppState, user_id: &str) -> ServerResult<()> {
    if state
        .reading_invite_limiter
        .try_acquire(user_id, MAX_INVITES_PER_HOUR)
    {
        Ok(())
    } else {
        Err(ServerError::TooManyRequests(
            "邀请过于频繁，请稍后再试".to_string(),
        ))
    }
}

async fn active_user(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<bool> {
    let found: Option<String> =
        sqlx::query_scalar("SELECT id FROM users WHERE id = ? AND status = 1")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(found.is_some())
}

async fn insert_invite(
    conn: &mut MySqlConnection,
    kind: &str,
    reader_id: &str,
    from: &str,
    to: &str,
) -> ServerResult<String> {
    let id = Uuid::new_v4().to_string();
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reading_invites (id, kind, reader_id, from_user_id, to_user_id, status, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(kind)
    .bind(reader_id)
    .bind(from)
    .bind(to)
    .bind(INVITE_PENDING)
    .bind(now)
    .bind(now + Duration::days(INVITE_EXPIRE_DAYS))
    .execute(&mut *conn)
    .await?;
    Ok(id)
}

async fn fetch_invite(conn: &mut MySqlConnection, invite_id: &str) -> ServerResult<ReadingInvite> {
    let row = sqlx::query(&format!("{INVITE_SQL} WHERE i.id = ?"))
        .bind(invite_id)
        .fetch_one(&mut *conn)
        .await?;
    invite_from_row(&row)
}

/// `POST /reading/readers/{id}/invites`：邀请其他账号共同管理该读者（所有人）。
pub async fn create_invites(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Json(body): Json<ReadingInviteRequest>,
) -> ServerResult<(StatusCode, Json<Vec<ReadingInvite>>)> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    access.require_owner()?;
    let mut targets: Vec<String> = Vec::new();
    for id in &body.user_ids {
        let id = id.trim().to_string();
        if !id.is_empty() && id != auth.user_id && !targets.contains(&id) {
            targets.push(id);
        }
    }
    if targets.is_empty() {
        return Err(bad("请选择要邀请的人"));
    }
    if targets.len() as i64 > MAX_MANAGERS_PER_READER {
        return Err(bad("一次邀请的人太多"));
    }
    for _ in &targets {
        acquire_invite_quota(&state, &auth.user_id)?;
    }
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let managers = manager_ids(&mut *tx, &reader_id).await?;
    let pending: Vec<String> = sqlx::query_scalar(
        "SELECT to_user_id FROM reading_invites
         WHERE reader_id = ? AND status = 'pending' AND expires_at > ?",
    )
    .bind(&reader_id)
    .bind(now_utc())
    .fetch_all(&mut *tx)
    .await?;
    let mut new_targets = Vec::new();
    for target in targets {
        if !managers.contains(&target)
            && !pending.contains(&target)
            && active_user(&mut tx, &target).await?
        {
            new_targets.push(target);
        }
    }
    if (managers.len() + pending.len() + new_targets.len()) as i64 > MAX_MANAGERS_PER_READER {
        return Err(bad(format!(
            "每位读者最多 {} 名共同管理人（含待接受的邀请）",
            MAX_MANAGERS_PER_READER - 1
        )));
    }
    let mut invites = Vec::with_capacity(new_targets.len());
    for target in &new_targets {
        let id = insert_invite(&mut tx, INVITE_MANAGE, &reader_id, &auth.user_id, target).await?;
        invites.push(fetch_invite(&mut tx, &id).await?);
    }
    tx.commit().await?;
    notify_users(&state, &new_targets, None, 0, "invite");
    notify_reader(&state, &reader_id, version, "managers").await;
    Ok((StatusCode::CREATED, Json(invites)))
}

/// `POST /reading/plan-requests`：请求为有账号的人制定计划，对方同意后成为其本人读者的共同管理人。
pub async fn request_plan_for(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Json(body): Json<PlanForRequest>,
) -> ServerResult<(StatusCode, Json<ReadingInvite>)> {
    let target = body.user_id.trim().to_string();
    if target.is_empty() || target == auth.user_id {
        return Err(bad("请选择要为其制定计划的人"));
    }
    {
        let mut conn = state.pool.acquire().await?;
        if !active_user(&mut conn, &target).await? {
            return Err(ServerError::NotFound("用户不存在或已停用".to_string()));
        }
    }
    acquire_invite_quota(&state, &auth.user_id)?;
    let reader_id = ensure_self_reader(&state, &target).await?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let managers = manager_ids(&mut *tx, &reader_id).await?;
    if managers.contains(&auth.user_id) {
        return Err(ServerError::Conflict("你已在为对方制定计划".to_string()));
    }
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT id FROM reading_invites
         WHERE reader_id = ? AND kind = 'plan_for' AND from_user_id = ? AND status = 'pending' AND expires_at > ?",
    )
    .bind(&reader_id)
    .bind(&auth.user_id)
    .bind(now_utc())
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = existing {
        let invite = fetch_invite(&mut tx, &id).await?;
        tx.commit().await?;
        return Ok((StatusCode::OK, Json(invite)));
    }
    if managers.len() as i64 >= MAX_MANAGERS_PER_READER {
        return Err(bad("对方的共同管理人已满"));
    }
    let id = insert_invite(&mut tx, INVITE_PLAN_FOR, &reader_id, &auth.user_id, &target).await?;
    let invite = fetch_invite(&mut tx, &id).await?;
    tx.commit().await?;
    notify_users(&state, &[target], None, 0, "invite");
    notify_reader(&state, &reader_id, version, "managers").await;
    Ok((StatusCode::CREATED, Json(invite)))
}

struct InviteRow {
    kind: String,
    reader_id: String,
    from_user_id: String,
    to_user_id: String,
}

async fn lock_pending_invite(
    conn: &mut MySqlConnection,
    invite_id: &str,
) -> ServerResult<InviteRow> {
    let row = sqlx::query(
        "SELECT kind, reader_id, from_user_id, to_user_id FROM reading_invites
         WHERE id = ? AND status = 'pending' AND expires_at > ? FOR UPDATE",
    )
    .bind(invite_id)
    .bind(now_utc())
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ServerError::NotFound("邀请不存在或已失效".to_string()))?;
    Ok(InviteRow {
        kind: row.try_get("kind")?,
        reader_id: row.try_get("reader_id")?,
        from_user_id: row.try_get("from_user_id")?,
        to_user_id: row.try_get("to_user_id")?,
    })
}

async fn set_invite_status(
    conn: &mut MySqlConnection,
    invite_id: &str,
    status: &str,
) -> ServerResult<()> {
    sqlx::query("UPDATE reading_invites SET status = ?, handled_at = ? WHERE id = ?")
        .bind(status)
        .bind(now_utc())
        .bind(invite_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// `POST /reading/invites/{id}/accept`：被邀请 / 被请求的一方同意。
pub async fn accept_invite(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(invite_id): Path<String>,
) -> ServerResult<Json<ReadingReader>> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    if invite.to_user_id != auth.user_id {
        return Err(ServerError::NotFound("邀请不存在或已失效".to_string()));
    }
    let version = bump_version(&mut tx, &invite.reader_id).await?;
    // 成为管理人的一方：邀请共同管理时是被邀请人，请求制定计划时是发起人。
    let grantee = if invite.kind == INVITE_PLAN_FOR {
        invite.from_user_id.clone()
    } else {
        invite.to_user_id.clone()
    };
    if reader_count(&mut tx, &grantee).await? >= MAX_READERS_PER_USER {
        return Err(bad(if grantee == auth.user_id {
            format!("你管理的读者已达 {MAX_READERS_PER_USER} 位，请先移除一位")
        } else {
            "对方管理的读者已满，暂时无法接受".to_string()
        }));
    }
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM reading_managers WHERE reader_id = ?")
            .bind(&invite.reader_id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MAX_MANAGERS_PER_READER {
        return Err(bad("这位读者的共同管理人已满"));
    }
    sqlx::query(
        "INSERT IGNORE INTO reading_managers (reader_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&invite.reader_id)
    .bind(&grantee)
    .bind(ROLE_MANAGER)
    .bind(now_utc())
    .execute(&mut *tx)
    .await?;
    set_invite_status(&mut tx, &invite_id, INVITE_ACCEPTED).await?;
    let from_name = user_display_name(&mut tx, &invite.from_user_id).await?;
    let summary = if invite.kind == INVITE_PLAN_FOR {
        format!("同意了 {from_name} 为自己制定读书计划")
    } else {
        format!("接受了 {from_name} 的邀请，成为共同管理人")
    };
    record_activity(&mut tx, &invite.reader_id, &auth.user_id, summary).await?;
    tx.commit().await?;
    notify_reader(&state, &invite.reader_id, version, "managers").await;
    // 两种邀请里当前账号都是该读者的管理人（同意别人为自己制定计划时读者本来就是自己的）。
    let mut conn = state.pool.acquire().await?;
    Ok(Json(
        load_reader(&mut conn, &invite.reader_id, &auth.user_id).await?,
    ))
}

/// `POST /reading/invites/{id}/decline`：拒绝。
pub async fn decline_invite(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(invite_id): Path<String>,
) -> ServerResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    if invite.to_user_id != auth.user_id {
        return Err(ServerError::NotFound("邀请不存在或已失效".to_string()));
    }
    set_invite_status(&mut tx, &invite_id, INVITE_DECLINED).await?;
    tx.commit().await?;
    notify_users(&state, &[invite.from_user_id], None, 0, "invite");
    notify_reader(&state, &invite.reader_id, 0, "managers").await;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /reading/invites/{id}`：发起人撤回（共同管理邀请也可由读者所有人撤回）。
pub async fn cancel_invite(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(invite_id): Path<String>,
) -> ServerResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    let allowed = invite.from_user_id == auth.user_id
        || (invite.kind == INVITE_MANAGE
            && require_manager(&mut *tx, &auth.user_id, &invite.reader_id)
                .await
                .is_ok_and(|access| access.role == ROLE_OWNER));
    if !allowed {
        return Err(ServerError::NotFound("邀请不存在或已失效".to_string()));
    }
    set_invite_status(&mut tx, &invite_id, INVITE_CANCELLED).await?;
    tx.commit().await?;
    notify_users(&state, &[invite.to_user_id], None, 0, "invite");
    notify_reader(&state, &invite.reader_id, 0, "managers").await;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /reading/readers/{id}/managers/{uid}`：所有人移除共同管理人，或共同管理人自己退出。
pub async fn remove_manager(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, target)): Path<(String, String)>,
) -> ServerResult<StatusCode> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let leaving = target == auth.user_id;
    if leaving {
        if access.role == ROLE_OWNER {
            return Err(bad("所有人不能退出，代管读者可以直接删除"));
        }
    } else {
        access.require_owner()?;
    }
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM reading_managers WHERE reader_id = ? AND user_id = ? FOR UPDATE",
    )
    .bind(&reader_id)
    .bind(&target)
    .fetch_optional(&mut *tx)
    .await?;
    match role.as_deref() {
        None => return Err(ServerError::NotFound("该账号不是管理人".to_string())),
        Some(ROLE_OWNER) => return Err(bad("不能移除所有人")),
        Some(_) => {}
    }
    sqlx::query("DELETE FROM reading_managers WHERE reader_id = ? AND user_id = ?")
        .bind(&reader_id)
        .bind(&target)
        .execute(&mut *tx)
        .await?;
    let target_name = user_display_name(&mut tx, &target).await?;
    let summary = if leaving {
        "不再管理这位读者".to_string()
    } else {
        format!("移除了共同管理人 {target_name}")
    };
    record_activity(&mut tx, &reader_id, &auth.user_id, summary).await?;
    tx.commit().await?;
    notify_users(&state, &[target], Some(&reader_id), version, "removed");
    notify_reader(&state, &reader_id, version, "managers").await;
    Ok(StatusCode::NO_CONTENT)
}
