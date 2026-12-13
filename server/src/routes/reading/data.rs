//! 书架、计划与阅读记录的增删改。写操作都会把读者版本号加一并写动态，提交后通知全部管理人。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDate;
use sqlx::{MySqlConnection, Row};
use task_reminder_core::reading::{
    normalize_author, normalize_book_title, normalize_plan_title, normalize_text, parse_date,
    validate_book_category, validate_book_status, validate_cover, validate_daily_minutes,
    validate_id, validate_minutes, validate_new_log_date, validate_pages, validate_plan_period,
    validate_plan_range, validate_rating, validate_weekly_days, BookInput, BookPatch, LogInput,
    LogPatch, PlanInput, PlanPatch, ReadingCover, ReadingMutation, ReadingPlanBook, BOOK_FINISHED,
    BOOK_READING, BOOK_WANT, MAX_BOOKS_PER_READER, MAX_LOGS_PER_DAY, MAX_PLANS_PER_READER,
    MAX_PLAN_BOOKS, ROLE_OWNER,
};

use super::{
    bad, bump_version, notify_reader, now_utc, quoted, record_activity, require_manager, today,
    ReaderAccess, ReadingUser,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

fn opt_date(value: Option<&str>) -> ServerResult<Option<NaiveDate>> {
    value
        .filter(|text| !text.trim().is_empty())
        .map(parse_date)
        .transpose()
        .map_err(bad)
}

fn opt_pages(value: Option<i32>, label: &str) -> ServerResult<Option<i32>> {
    value
        .map(|pages| validate_pages(pages, label))
        .transpose()
        .map_err(bad)
}

fn opt_cover(value: Option<&ReadingCover>) -> ServerResult<Option<ReadingCover>> {
    value.map(validate_cover).transpose().map_err(bad)
}

/// 提交写操作并通知管理人，返回新的版本号。
async fn finish(
    state: &AppState,
    tx: sqlx::Transaction<'_, sqlx::MySql>,
    reader_id: &str,
    version: i64,
) -> ServerResult<Json<ReadingMutation>> {
    tx.commit().await?;
    notify_reader(state, reader_id, version, "data").await;
    Ok(Json(ReadingMutation { version }))
}

struct BookRow {
    title: String,
    status: String,
    total_pages: Option<i32>,
    started_on: Option<NaiveDate>,
    finished_on: Option<NaiveDate>,
}

async fn lock_book(
    conn: &mut MySqlConnection,
    reader_id: &str,
    book_id: &str,
) -> ServerResult<BookRow> {
    let row = sqlx::query(
        "SELECT title, status, total_pages, started_on, finished_on FROM reading_books
         WHERE id = ? AND reader_id = ? FOR UPDATE",
    )
    .bind(book_id)
    .bind(reader_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ServerError::NotFound("书不存在".to_string()))?;
    Ok(BookRow {
        title: row.try_get("title")?,
        status: row.try_get("status")?,
        total_pages: row.try_get("total_pages")?,
        started_on: row.try_get("started_on")?,
        finished_on: row.try_get("finished_on")?,
    })
}

// ---------- 书架 ----------

/// `POST /reading/readers/{id}/books`：加入书架。重复提交同一 ID 时不再新建。
pub async fn create_book(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Json(body): Json<BookInput>,
) -> ServerResult<(StatusCode, Json<ReadingMutation>)> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let id = validate_id(&body.id).map_err(bad)?;
    let title = normalize_book_title(&body.title).map_err(bad)?;
    let author = normalize_author(&body.author).map_err(bad)?;
    let total_pages = opt_pages(body.total_pages, "总页数")?;
    let category =
        validate_book_category(body.category.as_deref().unwrap_or("other")).map_err(bad)?;
    let status = validate_book_status(body.status.as_deref().unwrap_or(BOOK_WANT)).map_err(bad)?;
    let mut started_on = opt_date(body.started_on.as_deref())?;
    let mut finished_on = opt_date(body.finished_on.as_deref())?;
    let rating = body.rating.map(validate_rating).transpose().map_err(bad)?;
    let review = normalize_text(&body.review, "短评").map_err(bad)?;
    let cover = opt_cover(body.cover.as_ref())?;
    let today = today(&state);
    if status == BOOK_READING && started_on.is_none() {
        started_on = Some(today);
    }
    if status == BOOK_FINISHED && finished_on.is_none() {
        finished_on = Some(today);
    }

    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT reader_id FROM reading_books WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(owner) = existing {
        if owner != reader_id {
            return Err(ServerError::Conflict("书的 ID 已被占用".to_string()));
        }
        tx.rollback().await?;
        return Ok((
            StatusCode::OK,
            Json(ReadingMutation {
                version: version - 1,
            }),
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reading_books WHERE reader_id = ?")
        .bind(&reader_id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_BOOKS_PER_READER {
        return Err(bad(format!("每位读者最多 {MAX_BOOKS_PER_READER} 本书")));
    }
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reading_books
           (id, reader_id, title, author, total_pages, category, status, started_on, finished_on, rating, review,
            cover_sha256, cover_thumb, created_by, updated_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&reader_id)
    .bind(&title)
    .bind(&author)
    .bind(total_pages)
    .bind(&category)
    .bind(&status)
    .bind(started_on)
    .bind(finished_on)
    .bind(rating)
    .bind(&review)
    .bind(cover.as_ref().map(|c| c.sha256.clone()))
    .bind(cover.as_ref().map(|c| c.thumb.clone()))
    .bind(&auth.user_id)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let verb = if status == BOOK_FINISHED {
        "添加了读完的书"
    } else {
        "把书加入书架："
    };
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("{verb}{}", quoted(&title)),
    )
    .await?;
    let Json(mutation) = finish(&state, tx, &reader_id, version).await?;
    Ok((StatusCode::CREATED, Json(mutation)))
}

/// `PATCH /reading/readers/{id}/books/{book}`：只改提交的字段。
pub async fn update_book(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, book_id)): Path<(String, String)>,
    Json(body): Json<BookPatch>,
) -> ServerResult<Json<ReadingMutation>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let title = body
        .title
        .as_deref()
        .map(normalize_book_title)
        .transpose()
        .map_err(bad)?;
    let author = body
        .author
        .as_deref()
        .map(normalize_author)
        .transpose()
        .map_err(bad)?;
    let category = body
        .category
        .as_deref()
        .map(validate_book_category)
        .transpose()
        .map_err(bad)?;
    let status = body
        .status
        .as_deref()
        .map(validate_book_status)
        .transpose()
        .map_err(bad)?;
    let review = body
        .review
        .as_deref()
        .map(|text| normalize_text(text, "短评"))
        .transpose()
        .map_err(bad)?;

    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let current = lock_book(&mut tx, &reader_id, &book_id).await?;
    let total_pages = if body.total_pages.is_absent() {
        current.total_pages
    } else {
        opt_pages(body.total_pages.to_option(), "总页数")?
    };
    let mut started_on = if body.started_on.is_absent() {
        current.started_on
    } else {
        opt_date(body.started_on.as_option().map(String::as_str))?
    };
    let mut finished_on = if body.finished_on.is_absent() {
        current.finished_on
    } else {
        opt_date(body.finished_on.as_option().map(String::as_str))?
    };
    let new_status = status.clone().unwrap_or_else(|| current.status.clone());
    let today = today(&state);
    if new_status == BOOK_READING && started_on.is_none() {
        started_on = Some(today);
    }
    if new_status == BOOK_FINISHED && finished_on.is_none() {
        finished_on = Some(today);
    }
    let mut sets: Vec<&str> = vec![
        "total_pages = ?",
        "started_on = ?",
        "finished_on = ?",
        "status = ?",
        "updated_by = ?",
        "updated_at = ?",
    ];
    if title.is_some() {
        sets.push("title = ?");
    }
    if author.is_some() {
        sets.push("author = ?");
    }
    if category.is_some() {
        sets.push("category = ?");
    }
    if review.is_some() {
        sets.push("review = ?");
    }
    if !body.rating.is_absent() {
        sets.push("rating = ?");
    }
    if !body.cover.is_absent() {
        sets.push("cover_sha256 = ?");
        sets.push("cover_thumb = ?");
    }
    let sql = format!(
        "UPDATE reading_books SET {} WHERE id = ? AND reader_id = ?",
        sets.join(", ")
    );
    let mut query = sqlx::query(&sql)
        .bind(total_pages)
        .bind(started_on)
        .bind(finished_on)
        .bind(&new_status)
        .bind(&auth.user_id)
        .bind(now_utc());
    if let Some(title) = &title {
        query = query.bind(title);
    }
    if let Some(author) = &author {
        query = query.bind(author);
    }
    if let Some(category) = &category {
        query = query.bind(category);
    }
    if let Some(review) = &review {
        query = query.bind(review);
    }
    if !body.rating.is_absent() {
        let rating = body
            .rating
            .to_option()
            .map(validate_rating)
            .transpose()
            .map_err(bad)?;
        query = query.bind(rating);
    }
    if !body.cover.is_absent() {
        let cover = opt_cover(body.cover.as_option())?;
        query = query
            .bind(cover.as_ref().map(|c| c.sha256.clone()))
            .bind(cover.as_ref().map(|c| c.thumb.clone()));
    }
    query
        .bind(&book_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    let name = quoted(title.as_deref().unwrap_or(&current.title));
    let summary = match status.as_deref() {
        Some(BOOK_FINISHED) if current.status != BOOK_FINISHED => format!("把{name}标记为读完"),
        Some(BOOK_READING) if current.status != BOOK_READING => format!("开始读{name}"),
        Some("abandoned") if current.status != "abandoned" => format!("放弃了{name}"),
        _ => format!("修改了{name}"),
    };
    record_activity(&mut tx, &reader_id, &auth.user_id, summary).await?;
    finish(&state, tx, &reader_id, version).await
}

/// `DELETE /reading/readers/{id}/books/{book}`：从书架删除（阅读记录保留书名）。
pub async fn delete_book(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, book_id)): Path<(String, String)>,
) -> ServerResult<Json<ReadingMutation>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let current = lock_book(&mut tx, &reader_id, &book_id).await?;
    sqlx::query("DELETE FROM reading_books WHERE id = ? AND reader_id = ?")
        .bind(&book_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("从书架删除了{}", quoted(&current.title)),
    )
    .await?;
    finish(&state, tx, &reader_id, version).await
}

// ---------- 计划 ----------

/// 书目去重、校验 ID 与目标日期，且书都在该读者的书架上。
async fn plan_books(
    conn: &mut MySqlConnection,
    reader_id: &str,
    books: &[ReadingPlanBook],
) -> ServerResult<Vec<ReadingPlanBook>> {
    if books.len() > MAX_PLAN_BOOKS {
        return Err(bad(format!("一个计划最多 {MAX_PLAN_BOOKS} 本书")));
    }
    let mut out: Vec<ReadingPlanBook> = Vec::with_capacity(books.len());
    for book in books {
        let id = validate_id(&book.book_id).map_err(bad)?;
        if out.iter().any(|item| item.book_id == id) {
            continue;
        }
        let due = opt_date(book.due.as_deref())?.map(|date| date.format("%Y-%m-%d").to_string());
        out.push(ReadingPlanBook { book_id: id, due });
    }
    if out.is_empty() {
        return Ok(out);
    }
    let mut qb = sqlx::QueryBuilder::<sqlx::MySql>::new(
        "SELECT COUNT(*) FROM reading_books WHERE reader_id = ",
    );
    qb.push_bind(reader_id.to_string()).push(" AND id IN (");
    let mut list = qb.separated(", ");
    for item in &out {
        list.push_bind(item.book_id.clone());
    }
    qb.push(")");
    let found: i64 = qb.build_query_scalar().fetch_one(&mut *conn).await?;
    if found as usize != out.len() {
        return Err(bad("计划里有不在书架上的书"));
    }
    Ok(out)
}

fn plan_numbers(
    daily: Option<i32>,
    weekly: Option<i32>,
) -> ServerResult<(Option<i32>, Option<i32>)> {
    Ok((
        daily.map(validate_daily_minutes).transpose().map_err(bad)?,
        weekly.map(validate_weekly_days).transpose().map_err(bad)?,
    ))
}

/// `POST /reading/readers/{id}/plans`：新建计划。重复提交同一 ID 时不再新建。
pub async fn create_plan(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Json(body): Json<PlanInput>,
) -> ServerResult<(StatusCode, Json<ReadingMutation>)> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let id = validate_id(&body.id).map_err(bad)?;
    let title = normalize_plan_title(&body.title).map_err(bad)?;
    let period = validate_plan_period(&body.period).map_err(bad)?;
    let (start, end) = validate_plan_range(&body.start_date, &body.end_date).map_err(bad)?;
    let (daily, weekly) = plan_numbers(body.daily_minutes, body.weekly_days)?;
    let note = normalize_text(&body.note, "备注").map_err(bad)?;

    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT reader_id FROM reading_plans WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(owner) = existing {
        if owner != reader_id {
            return Err(ServerError::Conflict("计划 ID 已被占用".to_string()));
        }
        tx.rollback().await?;
        return Ok((
            StatusCode::OK,
            Json(ReadingMutation {
                version: version - 1,
            }),
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reading_plans WHERE reader_id = ?")
        .bind(&reader_id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= MAX_PLANS_PER_READER {
        return Err(bad(format!(
            "每位读者最多 {MAX_PLANS_PER_READER} 个计划，请先删除旧计划"
        )));
    }
    let books = plan_books(&mut tx, &reader_id, &body.books).await?;
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reading_plans
           (id, reader_id, title, period, start_date, end_date, daily_minutes, weekly_days, books, note,
            created_by, updated_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&reader_id)
    .bind(&title)
    .bind(&period)
    .bind(start)
    .bind(end)
    .bind(daily)
    .bind(weekly)
    .bind(serde_json::to_string(&books).unwrap_or_else(|_| "[]".to_string()))
    .bind(&note)
    .bind(&auth.user_id)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("新建了计划「{title}」"),
    )
    .await?;
    let Json(mutation) = finish(&state, tx, &reader_id, version).await?;
    Ok((StatusCode::CREATED, Json(mutation)))
}

/// `PATCH /reading/readers/{id}/plans/{plan}`。
pub async fn update_plan(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, plan_id)): Path<(String, String)>,
    Json(body): Json<PlanPatch>,
) -> ServerResult<Json<ReadingMutation>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let row = sqlx::query(
        "SELECT title, period, start_date, end_date, daily_minutes, weekly_days, note FROM reading_plans
         WHERE id = ? AND reader_id = ? FOR UPDATE",
    )
    .bind(&plan_id)
    .bind(&reader_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ServerError::NotFound("计划不存在".to_string()))?;
    let title = match body.title.as_deref() {
        Some(text) => normalize_plan_title(text).map_err(bad)?,
        None => row.try_get("title")?,
    };
    let period = match body.period.as_deref() {
        Some(text) => validate_plan_period(text).map_err(bad)?,
        None => row.try_get("period")?,
    };
    let start = body.start_date.clone().unwrap_or_else(|| {
        row.get::<NaiveDate, _>("start_date")
            .format("%Y-%m-%d")
            .to_string()
    });
    let end = body.end_date.clone().unwrap_or_else(|| {
        row.get::<NaiveDate, _>("end_date")
            .format("%Y-%m-%d")
            .to_string()
    });
    let (start, end) = validate_plan_range(&start, &end).map_err(bad)?;
    let daily = if body.daily_minutes.is_absent() {
        row.try_get("daily_minutes")?
    } else {
        body.daily_minutes.to_option()
    };
    let weekly = if body.weekly_days.is_absent() {
        row.try_get("weekly_days")?
    } else {
        body.weekly_days.to_option()
    };
    let (daily, weekly) = plan_numbers(daily, weekly)?;
    let note = match body.note.as_deref() {
        Some(text) => normalize_text(text, "备注").map_err(bad)?,
        None => row.try_get("note")?,
    };
    let books = match body.books.as_deref() {
        Some(list) => Some(plan_books(&mut tx, &reader_id, list).await?),
        None => None,
    };
    let mut sql = String::from(
        "UPDATE reading_plans SET title = ?, period = ?, start_date = ?, end_date = ?, daily_minutes = ?,
           weekly_days = ?, note = ?, updated_by = ?, updated_at = ?",
    );
    if books.is_some() {
        sql.push_str(", books = ?");
    }
    sql.push_str(" WHERE id = ? AND reader_id = ?");
    let mut query = sqlx::query(&sql)
        .bind(&title)
        .bind(&period)
        .bind(start)
        .bind(end)
        .bind(daily)
        .bind(weekly)
        .bind(&note)
        .bind(&auth.user_id)
        .bind(now_utc());
    if let Some(books) = &books {
        query = query.bind(serde_json::to_string(books).unwrap_or_else(|_| "[]".to_string()));
    }
    query
        .bind(&plan_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("修改了计划「{title}」"),
    )
    .await?;
    finish(&state, tx, &reader_id, version).await
}

/// `DELETE /reading/readers/{id}/plans/{plan}`。
pub async fn delete_plan(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, plan_id)): Path<(String, String)>,
) -> ServerResult<Json<ReadingMutation>> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let title: String =
        sqlx::query_scalar("SELECT title FROM reading_plans WHERE id = ? AND reader_id = ?")
            .bind(&plan_id)
            .bind(&reader_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ServerError::NotFound("计划不存在".to_string()))?;
    sqlx::query("DELETE FROM reading_plans WHERE id = ? AND reader_id = ?")
        .bind(&plan_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("删除了计划「{title}」"),
    )
    .await?;
    finish(&state, tx, &reader_id, version).await
}

// ---------- 阅读记录 ----------

fn minutes_text(minutes: i32) -> String {
    format!("{minutes} 分钟")
}

/// `POST /reading/readers/{id}/logs`：记录一次阅读。重复提交同一 ID 时不再新建。
pub async fn create_log(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path(reader_id): Path<String>,
    Json(body): Json<LogInput>,
) -> ServerResult<(StatusCode, Json<ReadingMutation>)> {
    require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let id = validate_id(&body.id).map_err(bad)?;
    let read_on = validate_new_log_date(&body.read_on, today(&state)).map_err(bad)?;
    let minutes = validate_minutes(body.minutes).map_err(bad)?;
    let page_to = opt_pages(body.page_to, "页码")?;
    let note = normalize_text(&body.note, "感想").map_err(bad)?;
    let book_id = body
        .book_id
        .as_deref()
        .filter(|id| !id.trim().is_empty())
        .map(validate_id)
        .transpose()
        .map_err(bad)?;
    if body.finish_book && book_id.is_none() {
        return Err(bad("请选择读完的书"));
    }

    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let existing: Option<String> =
        sqlx::query_scalar("SELECT reader_id FROM reading_logs WHERE id = ?")
            .bind(&id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some(owner) = existing {
        if owner != reader_id {
            return Err(ServerError::Conflict("记录 ID 已被占用".to_string()));
        }
        tx.rollback().await?;
        return Ok((
            StatusCode::OK,
            Json(ReadingMutation {
                version: version - 1,
            }),
        ));
    }
    let day_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM reading_logs WHERE reader_id = ? AND read_on = ?")
            .bind(&reader_id)
            .bind(read_on)
            .fetch_one(&mut *tx)
            .await?;
    if day_count >= MAX_LOGS_PER_DAY {
        return Err(bad(format!("同一天最多记录 {MAX_LOGS_PER_DAY} 次")));
    }
    let book = match &book_id {
        Some(id) => Some(lock_book(&mut tx, &reader_id, id).await?),
        None => None,
    };
    if let (Some(book), Some(page)) = (&book, page_to) {
        if book.total_pages.is_some_and(|total| page > total) {
            return Err(bad("页码超过了这本书的总页数"));
        }
    }
    let now = now_utc();
    sqlx::query(
        "INSERT INTO reading_logs
           (id, reader_id, book_id, book_title, read_on, minutes, page_to, note, together, recorded_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&reader_id)
    .bind(&book_id)
    .bind(book.as_ref().map(|b| b.title.clone()).unwrap_or_default())
    .bind(read_on)
    .bind(minutes)
    .bind(page_to)
    .bind(&note)
    .bind(body.together)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let mut summary = match &book {
        Some(book) => format!("记录了阅读{}{}", quoted(&book.title), minutes_text(minutes)),
        None => format!("记录了自由阅读 {}", minutes_text(minutes)),
    };
    if body.together {
        summary.push_str("（亲子共读）");
    }
    if let (Some(book), Some(book_id)) = (&book, &book_id) {
        // 第一次读这本书时自动改为“在读”；勾选读完时改为“读完”。
        let (status, started, finished) = if body.finish_book {
            (
                BOOK_FINISHED,
                book.started_on.or(Some(read_on)),
                Some(read_on),
            )
        } else if book.status == BOOK_WANT {
            (BOOK_READING, Some(read_on), book.finished_on)
        } else {
            (book.status.as_str(), book.started_on, book.finished_on)
        };
        sqlx::query(
            "UPDATE reading_books SET status = ?, started_on = ?, finished_on = ?, updated_by = ?, updated_at = ?
             WHERE id = ? AND reader_id = ?",
        )
        .bind(status)
        .bind(started)
        .bind(finished)
        .bind(&auth.user_id)
        .bind(now)
        .bind(book_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
        if body.finish_book && book.status != BOOK_FINISHED {
            summary.push_str(&format!("，读完了{}", quoted(&book.title)));
        }
    }
    record_activity(&mut tx, &reader_id, &auth.user_id, summary).await?;
    let Json(mutation) = finish(&state, tx, &reader_id, version).await?;
    Ok((StatusCode::CREATED, Json(mutation)))
}

/// 修改与删除记录：只有记录人或读者所有人可以。
async fn lock_log(
    conn: &mut MySqlConnection,
    access: &ReaderAccess,
    user_id: &str,
    log_id: &str,
) -> ServerResult<(String, i32)> {
    let row = sqlx::query(
        "SELECT recorded_by, book_title, minutes FROM reading_logs WHERE id = ? AND reader_id = ? FOR UPDATE",
    )
    .bind(log_id)
    .bind(&access.id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ServerError::NotFound("记录不存在".to_string()))?;
    let recorded_by: String = row.try_get("recorded_by")?;
    if recorded_by != user_id && access.role != ROLE_OWNER {
        return Err(ServerError::Forbidden(
            "只有记录人或读者的所有人可以修改这条记录".to_string(),
        ));
    }
    Ok((row.try_get("book_title")?, row.try_get("minutes")?))
}

/// `PATCH /reading/readers/{id}/logs/{log}`。
pub async fn update_log(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, log_id)): Path<(String, String)>,
    Json(body): Json<LogPatch>,
) -> ServerResult<Json<ReadingMutation>> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let read_on = match body.read_on.as_deref() {
        Some(text) => {
            let date = parse_date(text).map_err(bad)?;
            if date > today(&state) + chrono::Duration::days(1) {
                return Err(bad("不能记录未来的阅读"));
            }
            Some(date)
        }
        None => None,
    };
    let minutes = body
        .minutes
        .map(validate_minutes)
        .transpose()
        .map_err(bad)?;
    let note = body
        .note
        .as_deref()
        .map(|text| normalize_text(text, "感想"))
        .transpose()
        .map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let (old_title, _) = lock_log(&mut tx, &access, &auth.user_id, &log_id).await?;
    let mut sets: Vec<&str> = vec!["updated_at = ?"];
    let book = if body.book_id.is_absent() {
        None
    } else {
        sets.push("book_id = ?");
        sets.push("book_title = ?");
        match body.book_id.as_option().filter(|id| !id.trim().is_empty()) {
            Some(id) => {
                let id = validate_id(id).map_err(bad)?;
                let row = lock_book(&mut tx, &reader_id, &id).await?;
                Some((Some(id), row.title))
            }
            None => Some((None, String::new())),
        }
    };
    if read_on.is_some() {
        sets.push("read_on = ?");
    }
    if minutes.is_some() {
        sets.push("minutes = ?");
    }
    if !body.page_to.is_absent() {
        sets.push("page_to = ?");
    }
    if note.is_some() {
        sets.push("note = ?");
    }
    if body.together.is_some() {
        sets.push("together = ?");
    }
    let sql = format!(
        "UPDATE reading_logs SET {} WHERE id = ? AND reader_id = ?",
        sets.join(", ")
    );
    let mut query = sqlx::query(&sql).bind(now_utc());
    if let Some((id, title)) = &book {
        query = query.bind(id.clone()).bind(title.clone());
    }
    if let Some(date) = read_on {
        query = query.bind(date);
    }
    if let Some(minutes) = minutes {
        query = query.bind(minutes);
    }
    if !body.page_to.is_absent() {
        query = query.bind(opt_pages(body.page_to.to_option(), "页码")?);
    }
    if let Some(note) = &note {
        query = query.bind(note);
    }
    if let Some(together) = body.together {
        query = query.bind(together);
    }
    query
        .bind(&log_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    let title = book.map(|(_, title)| title).unwrap_or(old_title);
    let what = if title.is_empty() {
        "自由阅读".to_string()
    } else {
        quoted(&title)
    };
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("修改了阅读记录（{what}）"),
    )
    .await?;
    finish(&state, tx, &reader_id, version).await
}

/// `DELETE /reading/readers/{id}/logs/{log}`。
pub async fn delete_log(
    State(state): State<AppState>,
    ReadingUser(auth): ReadingUser,
    Path((reader_id, log_id)): Path<(String, String)>,
) -> ServerResult<Json<ReadingMutation>> {
    let access = require_manager(&state.pool, &auth.user_id, &reader_id).await?;
    let mut tx = state.pool.begin().await?;
    let version = bump_version(&mut tx, &reader_id).await?;
    let (title, minutes) = lock_log(&mut tx, &access, &auth.user_id, &log_id).await?;
    sqlx::query("DELETE FROM reading_logs WHERE id = ? AND reader_id = ?")
        .bind(&log_id)
        .bind(&reader_id)
        .execute(&mut *tx)
        .await?;
    let what = if title.is_empty() {
        "自由阅读".to_string()
    } else {
        quoted(&title)
    };
    record_activity(
        &mut tx,
        &reader_id,
        &auth.user_id,
        format!("删除了阅读记录（{what} {}）", minutes_text(minutes)),
    )
    .await?;
    finish(&state, tx, &reader_id, version).await
}
