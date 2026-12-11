//! 后台业务数据维护（v3.1.0）：查看、编辑、删除/恢复/永久删除、清理与导出。
//!
//! 写入规则与同步保持一致：
//! - 先锁定目标账号 `users.sync_seq`，每改一行分配新的 `server_seq`，提交后经 SSE 通知在线客户端；
//! - `updated_at` = max(业务时区当前时间, 该行现有有效比较时间 + 1 秒)，保证 LWW 中胜出；
//! - 删除只写墓碑，永久删除写 `EXPIRED_TOMBSTONE_TIME`，禁止物理删除。

use std::collections::HashSet;

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderValue},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Duration, NaiveDateTime, Timelike, Utc};
use chrono_tz::Tz;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sqlx::{MySql, QueryBuilder, Row, Transaction};
use task_reminder_core::console::{
    AdminRecurringPatch, AdminTaskPatch, DataBatchAction, DataBatchRequest, DataBatchResponse,
    ExportedUser, PagedResponse, RecordsCleanupRequest, UserDataExport, UserDataSummary,
};
use task_reminder_core::kinds::TaskStatus;
use task_reminder_core::lww::parse_business_datetime;
use task_reminder_core::models::{normalize_priority, normalize_project, tags_to_db};
use task_reminder_core::permissions;
use task_reminder_core::presence::Presence;
use task_reminder_core::protocol::{
    SyncChangeSet, SyncEventPayload, SyncRecurringTaskRow, SyncReminderRecordRow, SyncTaskRow,
    SCHEMA_VERSION,
};

use crate::audit::{self, AuditEvent};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::routes::admin::escape_like;
use crate::routes::clamp_page;
use crate::routes::sync::{
    fetch_existing_records, fetch_existing_recurring, fetch_existing_tasks, record_from_row,
    recurring_from_row, session_from_row, task_from_row, upsert_records_batch,
    upsert_recurring_batch, upsert_tasks_batch, SELECT_RECORD_COLS, SELECT_RECURRING_COLS,
    SELECT_SESSION_COLS, SELECT_TASK_COLS,
};
use crate::routes::DEFAULT_PAGE_SIZE;
use crate::state::AppState;

/// 与桌面端 `db::EXPIRED_TOMBSTONE_TIME` 一致：回收站“永久删除”的墓碑时间。
pub const EXPIRED_TOMBSTONE_TIME: &str = "1970-01-01T00:00:00";
/// SSE 事件中标识后台写入的设备 ID（客户端据此照常增量拉取）。
pub const WEB_ADMIN_DEVICE_ID: &str = "web-admin";
const BUSINESS_FORMAT: &str = "%Y-%m-%dT%H:%M:%S";
const VIEW_MERGE_MINUTES: i64 = 30;
const MAX_BATCH_IDS: usize = 500;
const MAX_DESCRIPTION_CHARS: usize = 10_000;
const MAX_STICKY_CONTENT_BYTES: usize = 4 * 1024 * 1024;

// ---------- 时间与通用工具 ----------

/// 业务时区当前时间（精确到秒）。
fn business_now(tz: Tz) -> NaiveDateTime {
    let now = Utc::now().with_timezone(&tz).naive_local();
    now.with_nanosecond(0).unwrap_or(now)
}

/// 后台写入的 `updated_at`：严格晚于现有有效比较时间，保证 LWW 胜出。
pub fn next_updated_at(tz: Tz, existing: Option<NaiveDateTime>) -> String {
    next_updated_at_from(business_now(tz), existing)
}

fn next_updated_at_from(now: NaiveDateTime, existing: Option<NaiveDateTime>) -> String {
    let floor = existing.map(|t| {
        let t = t.with_nanosecond(0).unwrap_or(t);
        t + Duration::seconds(1)
    });
    let value = match floor {
        Some(floor) if floor > now => floor,
        _ => now,
    };
    value.format(BUSINESS_FORMAT).to_string()
}

fn normalize_business_time(field: &str, value: &str) -> ServerResult<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    parse_business_datetime(value)
        .map(|dt| Some(dt.format(BUSINESS_FORMAT).to_string()))
        .ok_or_else(|| {
            ServerError::BadRequest(format!("{}格式无效，应为 YYYY-MM-DDTHH:MM[:SS]", field))
        })
}

fn is_trashed(deleted_at: Option<&str>) -> bool {
    deleted_at.is_some_and(|d| d != EXPIRED_TOMBSTONE_TIME)
}

fn check_expected(expected: Option<&str>, current: Option<&str>) -> ServerResult<()> {
    if let Some(expected) = expected {
        if expected.trim() != current.unwrap_or("").trim() {
            return Err(ServerError::Conflict(
                "该数据已被客户端修改，请刷新后重试".to_string(),
            ));
        }
    }
    Ok(())
}

/// 锁定目标账号的同步序列号（与 `sync::push` 相同的串行化点）。
async fn lock_user_seq(tx: &mut Transaction<'_, MySql>, user_id: &str) -> ServerResult<i64> {
    Ok(
        sqlx::query("SELECT sync_seq FROM users WHERE id = ? FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?
            .try_get("sync_seq")?,
    )
}

async fn ensure_user_exists(state: &AppState, user_id: &str) -> ServerResult<String> {
    Ok(sqlx::query("SELECT username FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?
        .try_get("username")?)
}

/// 更新序列号、提交事务并通知在线客户端。
async fn commit_and_notify(
    state: &AppState,
    mut tx: Transaction<'_, MySql>,
    user_id: &str,
    initial_seq: i64,
    seq: i64,
) -> ServerResult<()> {
    if seq != initial_seq {
        sqlx::query("UPDATE users SET sync_seq = ? WHERE id = ?")
            .bind(seq)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    if seq != initial_seq {
        state.events.publish(
            user_id,
            SyncEventPayload {
                server_seq: seq,
                device_id: WEB_ADMIN_DEVICE_ID.to_string(),
            },
        );
    }
    Ok(())
}

async fn record_view(state: &AppState, auth: &AuthUser, client: &ClientMeta, user_id: &str) {
    audit::record_view_merged(
        &state.pool,
        AuditEvent::new(auth, client, "data.view")
            .target("user", Some(user_id))
            .target_user(user_id),
        VIEW_MERGE_MINUTES,
    )
    .await;
}

fn dedup_ids(ids: &[String]) -> ServerResult<Vec<&str>> {
    let mut seen = HashSet::new();
    let ids: Vec<&str> = ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty() && seen.insert(*id))
        .collect();
    if ids.is_empty() {
        return Err(ServerError::BadRequest("请选择要操作的数据".to_string()));
    }
    if ids.len() > MAX_BATCH_IDS {
        return Err(ServerError::BadRequest(format!(
            "单次最多操作 {} 条数据",
            MAX_BATCH_IDS
        )));
    }
    Ok(ids)
}

fn audit_ids(ids: &[&str]) -> Value {
    json!(ids.iter().take(50).collect::<Vec<_>>())
}

fn unsupported(action: DataBatchAction, kind: &str) -> ServerError {
    ServerError::BadRequest(format!("{} 不支持操作 {:?}", kind, action))
}

/// 分页参数（每页默认 20、最多 100）。
fn page_of(page: Option<i64>, page_size: Option<i64>) -> (i64, i64) {
    clamp_page(page.or(Some(1)), page_size).unwrap_or((1, DEFAULT_PAGE_SIZE))
}

fn push_deleted_filter(qb: &mut QueryBuilder<'_, MySql>, deleted: Option<&str>) {
    match deleted {
        Some("trash") => {
            qb.push(" AND deleted_at IS NOT NULL AND deleted_at <> ")
                .push_bind(EXPIRED_TOMBSTONE_TIME);
        }
        Some("all") => {}
        _ => {
            qb.push(" AND deleted_at IS NULL");
        }
    }
}

fn like(value: &str) -> String {
    format!("%{}%", escape_like(value.trim()))
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

// ---------- 概况与导出 ----------

pub async fn summary(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
) -> ServerResult<Json<UserDataSummary>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    let row = sqlx::query(
        "SELECT u.sync_seq,
           (SELECT COUNT(*) FROM tasks t WHERE t.user_id = u.id AND t.deleted_at IS NULL) AS task_count,
           (SELECT COUNT(*) FROM tasks t WHERE t.user_id = u.id AND t.deleted_at IS NULL AND t.status = 'COMPLETED') AS completed_task_count,
           (SELECT COUNT(*) FROM recurring_tasks r WHERE r.user_id = u.id AND r.deleted_at IS NULL) AS recurring_count,
           (SELECT COUNT(*) FROM recurring_tasks r WHERE r.user_id = u.id AND r.deleted_at IS NULL AND r.is_paused = 1) AS paused_recurring_count,
           (SELECT COUNT(*) FROM reminder_records rr WHERE rr.user_id = u.id AND rr.deleted_at IS NULL) AS record_count,
           (SELECT COUNT(*) FROM tasks t WHERE t.user_id = u.id AND t.deleted_at IS NOT NULL AND t.deleted_at <> ?) AS trash_task_count,
           (SELECT COUNT(*) FROM recurring_tasks r WHERE r.user_id = u.id AND r.deleted_at IS NOT NULL AND r.deleted_at <> ?) AS trash_recurring_count,
           (SELECT COUNT(*) FROM reminder_records rr WHERE rr.user_id = u.id AND rr.deleted_at IS NOT NULL AND rr.deleted_at <> ?) AS trash_record_count,
           GREATEST(
             COALESCE((SELECT MAX(t.updated_at) FROM tasks t WHERE t.user_id = u.id), ''),
             COALESCE((SELECT MAX(r.updated_at) FROM recurring_tasks r WHERE r.user_id = u.id), ''),
             COALESCE((SELECT MAX(rr.updated_at) FROM reminder_records rr WHERE rr.user_id = u.id), '')
           ) AS last_updated_at
         FROM users u WHERE u.id = ?",
    )
    .bind(EXPIRED_TOMBSTONE_TIME)
    .bind(EXPIRED_TOMBSTONE_TIME)
    .bind(EXPIRED_TOMBSTONE_TIME)
    .bind(&user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?;
    record_view(&state, &auth, &client, &user_id).await;
    let last_updated_at: String = row.try_get("last_updated_at")?;
    Ok(Json(UserDataSummary {
        task_count: row.try_get("task_count")?,
        completed_task_count: row.try_get("completed_task_count")?,
        recurring_count: row.try_get("recurring_count")?,
        paused_recurring_count: row.try_get("paused_recurring_count")?,
        record_count: row.try_get("record_count")?,
        trash_task_count: row.try_get("trash_task_count")?,
        trash_recurring_count: row.try_get("trash_recurring_count")?,
        trash_record_count: row.try_get("trash_record_count")?,
        last_updated_at: Some(last_updated_at).filter(|v| !v.is_empty()),
        sync_seq: row.try_get("sync_seq")?,
        inventory_families: crate::routes::inventory::user_families(&state.pool, &user_id).await?,
    }))
}

pub async fn export(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
) -> ServerResult<Response> {
    auth.require_data(&state, permissions::DATA_EXPORT)?;
    let user = sqlx::query("SELECT id, username, nickname, sync_seq FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?;
    let username: String = user.try_get("username")?;

    let tasks = sqlx::query(&format!(
        "SELECT {} FROM tasks WHERE user_id = ? ORDER BY created_at",
        SELECT_TASK_COLS
    ))
    .bind(&user_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|r| task_from_row(r).map(|(row, _)| row))
    .collect::<Result<Vec<_>, _>>()?;
    let recurring_tasks = sqlx::query(&format!(
        "SELECT {} FROM recurring_tasks WHERE user_id = ? ORDER BY created_at",
        SELECT_RECURRING_COLS
    ))
    .bind(&user_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|r| recurring_from_row(r).map(|(row, _)| row))
    .collect::<Result<Vec<_>, _>>()?;
    let reminder_records = sqlx::query(&format!(
        "SELECT {} FROM reminder_records WHERE user_id = ? ORDER BY trigger_time",
        SELECT_RECORD_COLS
    ))
    .bind(&user_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|r| record_from_row(r).map(|(row, _)| row))
    .collect::<Result<Vec<_>, _>>()?;
    let time_sessions = sqlx::query(&format!(
        "SELECT {} FROM time_sessions WHERE user_id = ? ORDER BY started_at",
        SELECT_SESSION_COLS
    ))
    .bind(&user_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|r| session_from_row(r).map(|(row, _)| row))
    .collect::<Result<Vec<_>, _>>()?;

    let now = Utc::now();
    let counts = json!({
        "tasks": tasks.len(),
        "recurringTasks": recurring_tasks.len(),
        "reminderRecords": reminder_records.len(),
        "timeSessions": time_sessions.len(),
    });
    let export = UserDataExport {
        schema_version: SCHEMA_VERSION.to_string(),
        exported_at: now.to_rfc3339(),
        user: ExportedUser {
            id: user.try_get("id")?,
            username: username.clone(),
            nickname: user.try_get("nickname")?,
        },
        server_seq: user.try_get("sync_seq")?,
        changes: SyncChangeSet {
            tasks,
            recurring_tasks,
            reminder_records,
            time_sessions,
        },
    };
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "data.export")
            .target("user", Some(&user_id))
            .target_user(&user_id)
            .summary(counts),
    )
    .await;

    let file_name = format!(
        "taskreminder-{}-{}.json",
        username,
        now.with_timezone(&state.config.business_timezone)
            .format("%Y%m%d-%H%M%S")
    );
    let mut response = Json(export).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", file_name)) {
        response
            .headers_mut()
            .insert(header::CONTENT_DISPOSITION, value);
    }
    Ok(response)
}

// ---------- 待办与便签 ----------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskListQuery {
    pub q: Option<String>,
    /// `pending` | `completed`
    pub status: Option<String>,
    pub tag: Option<String>,
    pub project: Option<String>,
    pub priority: Option<i64>,
    pub urgent: Option<bool>,
    /// `active`（默认）| `trash` | `all`
    pub deleted: Option<String>,
    /// `updated`（默认）| `created` | `reminder` | `due`
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

pub async fn list_tasks(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Query(query): Query<TaskListQuery>,
) -> ServerResult<Json<PagedResponse<SyncTaskRow>>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    ensure_user_exists(&state, &user_id).await?;
    let (page, page_size) = page_of(query.page, query.page_size);

    let push_filters = |qb: &mut QueryBuilder<'_, MySql>| {
        qb.push(" WHERE user_id = ").push_bind(user_id.clone());
        push_deleted_filter(qb, query.deleted.as_deref());
        if let Some(q) = non_empty(&query.q) {
            qb.push(" AND (description LIKE ")
                .push_bind(like(q))
                .push(" OR sticky_content LIKE ")
                .push_bind(like(q))
                .push(")");
        }
        match query.status.as_deref() {
            Some("pending") => {
                qb.push(" AND status = 'PENDING'");
            }
            Some("completed") => {
                qb.push(" AND status = 'COMPLETED'");
            }
            _ => {}
        }
        if let Some(tag) = non_empty(&query.tag) {
            qb.push(" AND FIND_IN_SET(")
                .push_bind(tag.trim_start_matches('#').to_string())
                .push(", tags) > 0");
        }
        if let Some(project) = query.project.as_deref() {
            qb.push(" AND project = ")
                .push_bind(normalize_project(project));
        }
        if let Some(priority) = query.priority {
            qb.push(" AND priority = ").push_bind(priority);
        }
        if let Some(urgent) = query.urgent {
            qb.push(" AND urgent = ").push_bind(urgent);
        }
    };

    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) AS cnt FROM tasks");
    push_filters(&mut count_qb);
    let total: i64 = count_qb
        .build()
        .fetch_one(&state.pool)
        .await?
        .try_get("cnt")?;

    let mut qb = QueryBuilder::<MySql>::new(format!("SELECT {} FROM tasks", SELECT_TASK_COLS));
    push_filters(&mut qb);
    qb.push(match query.sort.as_deref() {
        Some("created") => " ORDER BY created_at DESC, id",
        Some("reminder") => " ORDER BY reminder_time IS NULL, reminder_time ASC, id",
        Some("due") => " ORDER BY due_at IS NULL, due_at ASC, id",
        _ => " ORDER BY COALESCE(updated_at, created_at) DESC, id",
    });
    qb.push(" LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let items = qb
        .build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|r| task_from_row(r).map(|(row, _)| row))
        .collect::<Result<Vec<_>, _>>()?;
    record_view(&state, &auth, &client, &user_id).await;
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    }))
}

pub async fn get_task(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path((user_id, task_id)): Path<(String, String)>,
) -> ServerResult<Json<SyncTaskRow>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    let row = sqlx::query(&format!(
        "SELECT {} FROM tasks WHERE user_id = ? AND id = ?",
        SELECT_TASK_COLS
    ))
    .bind(&user_id)
    .bind(&task_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("待办不存在".to_string()))?;
    record_view(&state, &auth, &client, &user_id).await;
    Ok(Json(task_from_row(&row)?.0))
}

/// 对比两行，生成审计摘要（便签正文只记录是否变更）。
fn diff_task(before: &SyncTaskRow, after: &SyncTaskRow) -> Value {
    let mut changes = Map::new();
    macro_rules! field {
        ($name:literal, $field:ident) => {
            if before.$field != after.$field {
                changes.insert(
                    $name.to_string(),
                    json!({ "before": before.$field, "after": after.$field }),
                );
            }
        };
    }
    field!("description", description);
    field!("status", status);
    field!("reminderTime", reminder_time);
    field!("dueAt", due_at);
    field!("tags", tags);
    field!("project", project);
    field!("priority", priority);
    field!("urgent", urgent);
    field!("stickyColor", sticky_color);
    if before.sticky_content != after.sticky_content {
        changes.insert("stickyContent".to_string(), json!("changed"));
    }
    Value::Object(changes)
}

fn set_task_completed(row: &mut SyncTaskRow, completed: bool, now: &str) -> bool {
    match (&row.status, completed) {
        (TaskStatus::Pending, true) => {
            row.status = TaskStatus::Completed;
            row.completed_at = Some(now.to_string());
            true
        }
        (TaskStatus::Completed, false) => {
            row.status = TaskStatus::Pending;
            row.completed_at = None;
            true
        }
        // 已是目标状态，或为不认识的状态（原样保留）
        _ => false,
    }
}

pub async fn update_task(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path((user_id, task_id)): Path<(String, String)>,
    Json(patch): Json<AdminTaskPatch>,
) -> ServerResult<Json<SyncTaskRow>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq = lock_user_seq(&mut tx, &user_id).await?;
    let existing = fetch_existing_tasks(&mut tx, &user_id, &[task_id.as_str()])
        .await?
        .remove(&task_id)
        .ok_or_else(|| ServerError::NotFound("待办不存在".to_string()))?;
    check_expected(
        patch.expected_updated_at.as_deref(),
        existing.updated_at.as_deref(),
    )?;
    if existing.deleted_at.is_some() {
        return Err(ServerError::BadRequest(
            "已删除的待办请先从回收站恢复".to_string(),
        ));
    }

    let now = next_updated_at(state.config.business_timezone, existing.compare_time());
    let mut next = existing.clone();
    if let Some(description) = &patch.description {
        let description = description.trim();
        if description.is_empty() {
            return Err(ServerError::BadRequest("待办内容不能为空".to_string()));
        }
        next.description = description.chars().take(MAX_DESCRIPTION_CHARS).collect();
    }
    if let Some(value) = &patch.reminder_time {
        next.reminder_time = normalize_business_time("提醒时间", value)?;
    }
    if let Some(value) = &patch.due_at {
        next.due_at = normalize_business_time("截止时间", value)?;
    }
    // 后台改了提醒时间或截止时间：多次提醒（v3.2.0）的提醒点不再对应，改回单次提醒。
    if (next.reminder_time != existing.reminder_time || next.due_at != existing.due_at)
        && next.reminder_offsets.as_option().is_some()
    {
        next.reminder_offsets = Presence::Null;
    }
    if let Some(tags) = &patch.tags {
        next.tags = tags_to_db(tags);
    }
    if let Some(project) = &patch.project {
        next.project = normalize_project(project);
    }
    if let Some(priority) = patch.priority {
        next.priority = normalize_priority(priority);
    }
    if let Some(urgent) = patch.urgent {
        next.urgent = urgent;
    }
    if let Some(color) = &patch.sticky_color {
        let color = color.trim();
        if color.len() > 32
            || !color
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '#')
        {
            return Err(ServerError::BadRequest("便签颜色无效".to_string()));
        }
        next.sticky_color = color.to_string();
    }
    if let Some(content) = &patch.sticky_content {
        if content.len() > MAX_STICKY_CONTENT_BYTES {
            return Err(ServerError::PayloadTooLarge("便签内容过大".to_string()));
        }
        next.sticky_content = content.clone();
    }
    if let Some(completed) = patch.completed {
        set_task_completed(&mut next, completed, &now);
    }

    if next == existing {
        tx.rollback().await?;
        return Ok(Json(existing));
    }
    next.updated_at = Some(now);
    let seq = initial_seq + 1;
    upsert_tasks_batch(&mut tx, &user_id, &[(&next, seq)]).await?;
    commit_and_notify(&state, tx, &user_id, initial_seq, seq).await?;

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "data.task.update")
            .target("task", Some(&task_id))
            .target_user(&user_id)
            .summary(diff_task(&existing, &next)),
    )
    .await;
    Ok(Json(next))
}

pub async fn batch_tasks(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Json(request): Json<DataBatchRequest>,
) -> ServerResult<Json<DataBatchResponse>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let action = request.action;
    if matches!(action, DataBatchAction::Pause | DataBatchAction::Resume) {
        return Err(unsupported(action, "待办"));
    }
    let ids = dedup_ids(&request.ids)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq = lock_user_seq(&mut tx, &user_id).await?;
    let existing = fetch_existing_tasks(&mut tx, &user_id, &ids).await?;
    let tz = state.config.business_timezone;

    let mut changed: Vec<SyncTaskRow> = Vec::new();
    for id in &ids {
        let Some(row) = existing.get(*id) else {
            continue;
        };
        let now = next_updated_at(tz, row.compare_time());
        let mut next = row.clone();
        let applies = match action {
            DataBatchAction::Complete | DataBatchAction::Uncomplete => {
                next.deleted_at.is_none()
                    && set_task_completed(&mut next, action == DataBatchAction::Complete, &now)
            }
            _ => apply_tombstone(action, &mut next.deleted_at, &now),
        };
        if applies {
            next.updated_at = Some(now);
            changed.push(next);
        }
    }

    let mut seq = initial_seq;
    let rows: Vec<(&SyncTaskRow, i64)> = changed
        .iter()
        .map(|row| {
            seq += 1;
            (row, seq)
        })
        .collect();
    upsert_tasks_batch(&mut tx, &user_id, &rows).await?;
    commit_and_notify(&state, tx, &user_id, initial_seq, seq).await?;
    record_batch(
        &state,
        &auth,
        &client,
        "data.task.batch",
        &user_id,
        action,
        &ids,
        changed.len(),
    )
    .await;
    Ok(Json(DataBatchResponse {
        affected: changed.len(),
        server_seq: seq,
    }))
}

/// 删除 / 恢复 / 永久删除的墓碑写法；返回是否发生变化。
fn apply_tombstone(action: DataBatchAction, deleted_at: &mut Option<String>, now: &str) -> bool {
    match action {
        DataBatchAction::Delete if deleted_at.is_none() => {
            *deleted_at = Some(now.to_string());
            true
        }
        DataBatchAction::Restore if is_trashed(deleted_at.as_deref()) => {
            *deleted_at = None;
            true
        }
        DataBatchAction::Purge if is_trashed(deleted_at.as_deref()) => {
            *deleted_at = Some(EXPIRED_TOMBSTONE_TIME.to_string());
            true
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
async fn record_batch(
    state: &AppState,
    auth: &AuthUser,
    client: &ClientMeta,
    action_name: &str,
    user_id: &str,
    action: DataBatchAction,
    ids: &[&str],
    affected: usize,
) {
    if affected == 0 {
        return;
    }
    audit::record(
        &state.pool,
        AuditEvent::new(auth, client, action_name)
            .target("user", Some(user_id))
            .target_user(user_id)
            .summary(json!({
                "action": action,
                "requested": ids.len(),
                "affected": affected,
                "ids": audit_ids(ids),
            })),
    )
    .await;
}

// ---------- 循环提醒 ----------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringListQuery {
    pub q: Option<String>,
    pub paused: Option<bool>,
    pub repeat_mode: Option<String>,
    pub tag: Option<String>,
    pub deleted: Option<String>,
    /// `updated`（默认）| `created` | `next`
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

pub async fn list_recurring(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Query(query): Query<RecurringListQuery>,
) -> ServerResult<Json<PagedResponse<SyncRecurringTaskRow>>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    ensure_user_exists(&state, &user_id).await?;
    let (page, page_size) = page_of(query.page, query.page_size);

    let push_filters = |qb: &mut QueryBuilder<'_, MySql>| {
        qb.push(" WHERE user_id = ").push_bind(user_id.clone());
        push_deleted_filter(qb, query.deleted.as_deref());
        if let Some(q) = non_empty(&query.q) {
            qb.push(" AND description LIKE ").push_bind(like(q));
        }
        if let Some(paused) = query.paused {
            qb.push(" AND is_paused = ").push_bind(paused);
        }
        if let Some(mode) = non_empty(&query.repeat_mode) {
            qb.push(" AND repeat_mode = ").push_bind(mode.to_string());
        }
        if let Some(tag) = non_empty(&query.tag) {
            qb.push(" AND FIND_IN_SET(")
                .push_bind(tag.trim_start_matches('#').to_string())
                .push(", tags) > 0");
        }
    };

    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) AS cnt FROM recurring_tasks");
    push_filters(&mut count_qb);
    let total: i64 = count_qb
        .build()
        .fetch_one(&state.pool)
        .await?
        .try_get("cnt")?;

    let mut qb = QueryBuilder::<MySql>::new(format!(
        "SELECT {} FROM recurring_tasks",
        SELECT_RECURRING_COLS
    ));
    push_filters(&mut qb);
    qb.push(match query.sort.as_deref() {
        Some("created") => " ORDER BY created_at DESC, id",
        Some("next") => " ORDER BY next_trigger ASC, id",
        _ => " ORDER BY COALESCE(updated_at, created_at) DESC, id",
    });
    qb.push(" LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let items = qb
        .build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|r| recurring_from_row(r).map(|(row, _)| row))
        .collect::<Result<Vec<_>, _>>()?;
    record_view(&state, &auth, &client, &user_id).await;
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    }))
}

pub async fn get_recurring(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path((user_id, recurring_id)): Path<(String, String)>,
) -> ServerResult<Json<SyncRecurringTaskRow>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    let row = sqlx::query(&format!(
        "SELECT {} FROM recurring_tasks WHERE user_id = ? AND id = ?",
        SELECT_RECURRING_COLS
    ))
    .bind(&user_id)
    .bind(&recurring_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("循环提醒不存在".to_string()))?;
    record_view(&state, &auth, &client, &user_id).await;
    Ok(Json(recurring_from_row(&row)?.0))
}

pub async fn update_recurring(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path((user_id, recurring_id)): Path<(String, String)>,
    Json(patch): Json<AdminRecurringPatch>,
) -> ServerResult<Json<SyncRecurringTaskRow>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq = lock_user_seq(&mut tx, &user_id).await?;
    let existing = fetch_existing_recurring(&mut tx, &user_id, &[recurring_id.as_str()])
        .await?
        .remove(&recurring_id)
        .ok_or_else(|| ServerError::NotFound("循环提醒不存在".to_string()))?;
    check_expected(
        patch.expected_updated_at.as_deref(),
        existing.updated_at.as_deref(),
    )?;
    if existing.deleted_at.is_some() {
        return Err(ServerError::BadRequest(
            "已删除的循环提醒请先从回收站恢复".to_string(),
        ));
    }

    let mut next = existing.clone();
    if let Some(description) = &patch.description {
        let description = description.trim();
        if description.is_empty() {
            return Err(ServerError::BadRequest("提醒内容不能为空".to_string()));
        }
        next.description = description.chars().take(MAX_DESCRIPTION_CHARS).collect();
    }
    if let Some(tags) = &patch.tags {
        next.tags = tags_to_db(tags);
    }
    if let Some(paused) = patch.is_paused {
        next.is_paused = paused;
    }
    if next == existing {
        tx.rollback().await?;
        return Ok(Json(existing));
    }
    next.updated_at = Some(next_updated_at(
        state.config.business_timezone,
        existing.compare_time(),
    ));
    let seq = initial_seq + 1;
    upsert_recurring_batch(&mut tx, &user_id, &[(&next, seq)]).await?;
    commit_and_notify(&state, tx, &user_id, initial_seq, seq).await?;

    let mut changes = Map::new();
    if existing.description != next.description {
        changes.insert(
            "description".into(),
            json!({ "before": existing.description, "after": next.description }),
        );
    }
    if existing.tags != next.tags {
        changes.insert(
            "tags".into(),
            json!({ "before": existing.tags, "after": next.tags }),
        );
    }
    if existing.is_paused != next.is_paused {
        changes.insert(
            "isPaused".into(),
            json!({ "before": existing.is_paused, "after": next.is_paused }),
        );
    }
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "data.recurring.update")
            .target("recurring", Some(&recurring_id))
            .target_user(&user_id)
            .summary(Value::Object(changes)),
    )
    .await;
    Ok(Json(next))
}

pub async fn batch_recurring(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Json(request): Json<DataBatchRequest>,
) -> ServerResult<Json<DataBatchResponse>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let action = request.action;
    if matches!(
        action,
        DataBatchAction::Complete | DataBatchAction::Uncomplete
    ) {
        return Err(unsupported(action, "循环提醒"));
    }
    let ids = dedup_ids(&request.ids)?;
    let mut tx = state.pool.begin().await?;
    let initial_seq = lock_user_seq(&mut tx, &user_id).await?;
    let existing = fetch_existing_recurring(&mut tx, &user_id, &ids).await?;
    let tz = state.config.business_timezone;

    let mut changed: Vec<SyncRecurringTaskRow> = Vec::new();
    for id in &ids {
        let Some(row) = existing.get(*id) else {
            continue;
        };
        let now = next_updated_at(tz, row.compare_time());
        let mut next = row.clone();
        let applies = match action {
            DataBatchAction::Pause | DataBatchAction::Resume => {
                let paused = action == DataBatchAction::Pause;
                if next.deleted_at.is_none() && next.is_paused != paused {
                    next.is_paused = paused;
                    true
                } else {
                    false
                }
            }
            _ => apply_tombstone(action, &mut next.deleted_at, &now),
        };
        if applies {
            next.updated_at = Some(now);
            changed.push(next);
        }
    }

    let mut seq = initial_seq;
    let rows: Vec<(&SyncRecurringTaskRow, i64)> = changed
        .iter()
        .map(|row| {
            seq += 1;
            (row, seq)
        })
        .collect();
    upsert_recurring_batch(&mut tx, &user_id, &rows).await?;
    commit_and_notify(&state, tx, &user_id, initial_seq, seq).await?;
    record_batch(
        &state,
        &auth,
        &client,
        "data.recurring.batch",
        &user_id,
        action,
        &ids,
        changed.len(),
    )
    .await;
    Ok(Json(DataBatchResponse {
        affected: changed.len(),
        server_seq: seq,
    }))
}

// ---------- 提醒记录 ----------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordListQuery {
    pub q: Option<String>,
    pub action: Option<String>,
    #[serde(rename = "type")]
    pub record_type: Option<String>,
    /// 触发时间下限（含），`YYYY-MM-DDTHH:MM[:SS]`
    pub from: Option<String>,
    /// 触发时间上限（不含）
    pub to: Option<String>,
    pub deleted: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

pub async fn list_records(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Query(query): Query<RecordListQuery>,
) -> ServerResult<Json<PagedResponse<SyncReminderRecordRow>>> {
    auth.require_data(&state, permissions::DATA_VIEW)?;
    ensure_user_exists(&state, &user_id).await?;
    let (page, page_size) = page_of(query.page, query.page_size);
    let from = query
        .from
        .as_deref()
        .map(|v| normalize_business_time("开始时间", v))
        .transpose()?
        .flatten();
    let to = query
        .to
        .as_deref()
        .map(|v| normalize_business_time("结束时间", v))
        .transpose()?
        .flatten();

    let push_filters = |qb: &mut QueryBuilder<'_, MySql>| {
        qb.push(" WHERE user_id = ").push_bind(user_id.clone());
        push_deleted_filter(qb, query.deleted.as_deref());
        if let Some(q) = non_empty(&query.q) {
            qb.push(" AND description LIKE ").push_bind(like(q));
        }
        if let Some(action) = non_empty(&query.action) {
            qb.push(" AND action = ").push_bind(action.to_string());
        }
        if let Some(record_type) = non_empty(&query.record_type) {
            qb.push(" AND type = ").push_bind(record_type.to_string());
        }
        if let Some(from) = &from {
            qb.push(" AND trigger_time >= ").push_bind(from.clone());
        }
        if let Some(to) = &to {
            qb.push(" AND trigger_time < ").push_bind(to.clone());
        }
    };

    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) AS cnt FROM reminder_records");
    push_filters(&mut count_qb);
    let total: i64 = count_qb
        .build()
        .fetch_one(&state.pool)
        .await?
        .try_get("cnt")?;

    let mut qb = QueryBuilder::<MySql>::new(format!(
        "SELECT {} FROM reminder_records",
        SELECT_RECORD_COLS
    ));
    push_filters(&mut qb);
    qb.push(" ORDER BY trigger_time DESC, id LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let items = qb
        .build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|r| record_from_row(r).map(|(row, _)| row))
        .collect::<Result<Vec<_>, _>>()?;
    record_view(&state, &auth, &client, &user_id).await;
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    }))
}

async fn tombstone_records(
    state: &AppState,
    user_id: &str,
    action: DataBatchAction,
    ids: &[&str],
) -> ServerResult<(usize, i64)> {
    let mut tx = state.pool.begin().await?;
    let initial_seq = lock_user_seq(&mut tx, user_id).await?;
    let existing = fetch_existing_records(&mut tx, user_id, ids).await?;
    let tz = state.config.business_timezone;
    let mut changed: Vec<SyncReminderRecordRow> = Vec::new();
    for id in ids {
        let Some(row) = existing.get(*id) else {
            continue;
        };
        let now = next_updated_at(tz, row.compare_time());
        let mut next = row.clone();
        if apply_tombstone(action, &mut next.deleted_at, &now) {
            next.updated_at = Some(now);
            changed.push(next);
        }
    }
    let mut seq = initial_seq;
    let rows: Vec<(&SyncReminderRecordRow, i64)> = changed
        .iter()
        .map(|row| {
            seq += 1;
            (row, seq)
        })
        .collect();
    upsert_records_batch(&mut tx, user_id, &rows).await?;
    commit_and_notify(state, tx, user_id, initial_seq, seq).await?;
    Ok((changed.len(), seq))
}

pub async fn batch_records(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Json(request): Json<DataBatchRequest>,
) -> ServerResult<Json<DataBatchResponse>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let action = request.action;
    if !matches!(
        action,
        DataBatchAction::Delete | DataBatchAction::Restore | DataBatchAction::Purge
    ) {
        return Err(unsupported(action, "提醒记录"));
    }
    let ids = dedup_ids(&request.ids)?;
    let (affected, server_seq) = tombstone_records(&state, &user_id, action, &ids).await?;
    record_batch(
        &state,
        &auth,
        &client,
        "data.record.batch",
        &user_id,
        action,
        &ids,
        affected,
    )
    .await;
    Ok(Json(DataBatchResponse {
        affected,
        server_seq,
    }))
}

/// 删除触发时间早于指定时间的全部提醒记录（写墓碑，分批处理）。
pub async fn cleanup_records(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
    Json(request): Json<RecordsCleanupRequest>,
) -> ServerResult<Json<DataBatchResponse>> {
    auth.require_data(&state, permissions::DATA_EDIT)?;
    let before = normalize_business_time("截止时间", &request.before)?
        .ok_or_else(|| ServerError::BadRequest("请指定截止时间".to_string()))?;
    ensure_user_exists(&state, &user_id).await?;

    let mut affected = 0usize;
    let mut server_seq = 0i64;
    loop {
        let ids: Vec<String> = sqlx::query(
            "SELECT id FROM reminder_records
             WHERE user_id = ? AND deleted_at IS NULL AND trigger_time < ?
             LIMIT 500",
        )
        .bind(&user_id)
        .bind(&before)
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()?;
        if ids.is_empty() {
            break;
        }
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        let (n, seq) = tombstone_records(&state, &user_id, DataBatchAction::Delete, &refs).await?;
        affected += n;
        server_seq = seq;
        if n == 0 {
            break;
        }
    }
    if affected > 0 {
        audit::record(
            &state.pool,
            AuditEvent::new(&auth, &client, "data.record.cleanup")
                .target("user", Some(&user_id))
                .target_user(&user_id)
                .summary(json!({ "before": before, "affected": affected })),
        )
        .await;
    }
    Ok(Json(DataBatchResponse {
        affected,
        server_seq,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dt(value: &str) -> NaiveDateTime {
        parse_business_datetime(value).unwrap()
    }

    #[test]
    fn next_updated_at_wins_lww() {
        let now = dt("2026-12-02T10:00:00");
        assert_eq!(next_updated_at_from(now, None), "2026-12-02T10:00:00");
        assert_eq!(
            next_updated_at_from(now, Some(dt("2026-12-01T08:00:00"))),
            "2026-12-02T10:00:00"
        );
        // 现有时间晚于服务端当前时间（客户端时钟偏快）时，仍严格晚 1 秒
        assert_eq!(
            next_updated_at_from(now, Some(dt("2026-12-02T10:00:00.500"))),
            "2026-12-02T10:00:01"
        );
        assert_eq!(
            next_updated_at_from(now, Some(dt("2026-12-03T00:00:00"))),
            "2026-12-03T00:00:01"
        );
    }

    #[test]
    fn tombstone_transitions() {
        let mut deleted = None;
        assert!(apply_tombstone(
            DataBatchAction::Delete,
            &mut deleted,
            "2026-12-02T10:00:00"
        ));
        assert_eq!(deleted.as_deref(), Some("2026-12-02T10:00:00"));
        assert!(!apply_tombstone(DataBatchAction::Delete, &mut deleted, "x"));
        assert!(apply_tombstone(DataBatchAction::Purge, &mut deleted, "x"));
        assert_eq!(deleted.as_deref(), Some(EXPIRED_TOMBSTONE_TIME));
        // 已永久删除的条目不能恢复
        assert!(!apply_tombstone(
            DataBatchAction::Restore,
            &mut deleted,
            "x"
        ));
        let mut trashed = Some("2026-12-01T00:00:00".to_string());
        assert!(apply_tombstone(DataBatchAction::Restore, &mut trashed, "x"));
        assert!(trashed.is_none());
    }

    #[test]
    fn business_time_normalization() {
        assert_eq!(
            normalize_business_time("t", "2026-12-02T09:30").unwrap(),
            Some("2026-12-02T09:30:00".to_string())
        );
        assert_eq!(normalize_business_time("t", "  ").unwrap(), None);
        assert!(normalize_business_time("t", "tomorrow").is_err());
    }
}
