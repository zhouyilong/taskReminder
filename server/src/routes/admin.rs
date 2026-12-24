//! 账号管理接口（v3.1.0 起按权限点鉴权，兼容旧版两级角色字段）。
//!
//! 防越权规则：只能授予权限不超过自己的角色、只能管理权限不超过自己的账号；
//! 不能禁用、删除自己或修改自己的角色；至少保留一个启用状态的超级管理员。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{MySql, QueryBuilder, Row};
use task_reminder_core::console::PagedResponse;
use task_reminder_core::permissions::{self, is_subset, legacy_role, ADMIN_ROLE};
use task_reminder_core::protocol::{
    AdminCreateUserRequest, AdminResetPasswordRequest, AdminUpdateUserRequest, AdminUserSummary,
};
use uuid::Uuid;

use crate::audit::{self, AuditEvent};
use crate::auth::{hash_password, validate_password, validate_username, AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::routes::auth::format_utc_datetime;
use crate::routes::clamp_page;
use crate::routes::roles::{ensure_can_grant, load_role, require_role};
use crate::state::AppState;

const SUMMARY_SELECT: &str = "SELECT u.id, u.username, u.nickname, u.role, COALESCE(r.name, u.role) AS role_name,
        u.status, u.must_change_password, u.last_login_at, u.created_at,
        (SELECT COUNT(*) FROM tasks t WHERE t.user_id = u.id AND t.deleted_at IS NULL) AS task_count,
        (SELECT COUNT(*) FROM recurring_tasks rt WHERE rt.user_id = u.id AND rt.deleted_at IS NULL) AS recurring_count,
        (SELECT COUNT(*) FROM reminder_records rr WHERE rr.user_id = u.id AND rr.deleted_at IS NULL) AS record_count,
        (SELECT COUNT(*) FROM user_sessions s WHERE s.user_id = u.id AND s.revoked_at IS NULL AND s.expires_at > ";
const SUMMARY_FROM: &str = ") AS active_session_count
     FROM users u LEFT JOIN roles r ON r.role_key = u.role";

fn summary_query<'a>() -> QueryBuilder<'a, MySql> {
    let mut qb = QueryBuilder::<MySql>::new(SUMMARY_SELECT);
    qb.push_bind(Utc::now().naive_utc());
    qb.push(SUMMARY_FROM);
    qb
}

pub(crate) async fn fetch_admin_user_summary(
    state: &AppState,
    user_id: &str,
) -> ServerResult<AdminUserSummary> {
    let mut qb = summary_query();
    qb.push(" WHERE u.id = ").push_bind(user_id);
    let row = qb
        .build()
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?;
    row_to_summary(&row)
}

fn row_to_summary(row: &sqlx::mysql::MySqlRow) -> ServerResult<AdminUserSummary> {
    let role_key: String = row.try_get("role")?;
    let status: i8 = row.try_get("status")?;
    let must_change: i8 = row.try_get("must_change_password")?;
    let last_login_at: Option<NaiveDateTime> = row.try_get("last_login_at")?;
    let created_at: NaiveDateTime = row.try_get("created_at")?;
    Ok(AdminUserSummary {
        id: row.try_get("id")?,
        username: row.try_get("username")?,
        nickname: row.try_get("nickname")?,
        role: legacy_role(&role_key),
        enabled: status == 1,
        must_change_password: must_change != 0,
        last_login_at: last_login_at.map(format_utc_datetime),
        created_at: format_utc_datetime(created_at),
        task_count: row.try_get("task_count")?,
        recurring_count: row.try_get("recurring_count")?,
        record_count: row.try_get("record_count")?,
        role_name: row.try_get("role_name")?,
        active_session_count: row.try_get("active_session_count")?,
        role_key,
    })
}

async fn active_admin_count(tx: &mut sqlx::Transaction<'_, MySql>) -> ServerResult<i64> {
    let cnt: i64 =
        sqlx::query("SELECT COUNT(*) AS cnt FROM users WHERE role = 'admin' AND status = 1")
            .fetch_one(&mut **tx)
            .await?
            .try_get("cnt")?;
    Ok(cnt)
}

/// 目标账号当前角色的有效权限（角色不存在时为空）。
async fn role_permissions<'e, E>(executor: E, role_key: &str) -> ServerResult<Vec<String>>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    Ok(load_role(executor, role_key)
        .await?
        .map(|role| role.permissions)
        .unwrap_or_default())
}

/// 管理上限：只能管理权限不超过自己的账号。
pub(crate) fn ensure_can_manage(
    actor: &AuthUser,
    target_permissions: &[String],
) -> ServerResult<()> {
    if is_subset(target_permissions, &actor.permissions) {
        Ok(())
    } else {
        Err(ServerError::Forbidden(
            "不能管理权限高于自己的账号".to_string(),
        ))
    }
}

/// 锁定目标账号并执行管理上限校验，返回其角色 key。
pub(crate) async fn lock_manageable_user(
    tx: &mut sqlx::Transaction<'_, MySql>,
    actor: &AuthUser,
    target_id: &str,
) -> ServerResult<String> {
    let role_key: String = sqlx::query("SELECT role FROM users WHERE id = ? FOR UPDATE")
        .bind(target_id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?
        .try_get("role")?;
    let perms = role_permissions(&mut **tx, &role_key).await?;
    ensure_can_manage(actor, &perms)?;
    Ok(role_key)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserListQuery {
    pub q: Option<String>,
    pub role: Option<String>,
    /// `enabled` | `disabled`
    pub status: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

/// 账号列表：不带 `page` 参数时返回数组（兼容 v3.0.x 客户端），带 `page` 时返回分页结构。
pub async fn list_users(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<UserListQuery>,
) -> ServerResult<Response> {
    auth.require(permissions::USERS_VIEW)?;

    let push_filters = |qb: &mut QueryBuilder<'_, MySql>| {
        qb.push(" WHERE 1 = 1");
        if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
            let pattern = format!("%{}%", escape_like(q));
            qb.push(" AND (u.username LIKE ")
                .push_bind(pattern.clone())
                .push(" OR u.nickname LIKE ")
                .push_bind(pattern)
                .push(")");
        }
        if let Some(role) = query
            .role
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            qb.push(" AND u.role = ").push_bind(role.to_string());
        }
        match query.status.as_deref() {
            Some("enabled") => {
                qb.push(" AND u.status = 1");
            }
            Some("disabled") => {
                qb.push(" AND u.status <> 1");
            }
            _ => {}
        }
    };

    let mut qb = summary_query();
    push_filters(&mut qb);
    qb.push(" ORDER BY u.created_at ASC, u.username ASC");

    let Some((page, page_size)) = clamp_page(query.page, query.page_size) else {
        let rows = qb.build().fetch_all(&state.pool).await?;
        let users = rows
            .iter()
            .map(row_to_summary)
            .collect::<ServerResult<Vec<_>>>()?;
        return Ok(Json(users).into_response());
    };

    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) AS cnt FROM users u");
    push_filters(&mut count_qb);
    let total: i64 = count_qb
        .build()
        .fetch_one(&state.pool)
        .await?
        .try_get("cnt")?;

    qb.push(" LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let rows = qb.build().fetch_all(&state.pool).await?;
    let items = rows
        .iter()
        .map(row_to_summary)
        .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    })
    .into_response())
}

pub async fn get_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(target_id): Path<String>,
) -> ServerResult<Json<AdminUserSummary>> {
    auth.require(permissions::USERS_VIEW)?;
    Ok(Json(fetch_admin_user_summary(&state, &target_id).await?))
}

pub async fn create_user(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Json(payload): Json<AdminCreateUserRequest>,
) -> ServerResult<(StatusCode, Json<AdminUserSummary>)> {
    auth.require(permissions::USERS_MANAGE)?;
    let username = validate_username(&payload.username)?;
    validate_password(&payload.password)?;
    let nickname: String = payload.nickname.trim().chars().take(64).collect();
    let role_key = payload
        .role_key
        .clone()
        .filter(|k| !k.trim().is_empty())
        .unwrap_or_else(|| payload.role.as_str().to_string());
    let role = require_role(&state.pool, &role_key).await?;
    ensure_can_grant(&auth, &role.permissions)?;
    let password_hash = hash_password(&payload.password)?;
    let id = Uuid::new_v4().to_string();

    let result = sqlx::query(
        "INSERT INTO users (id, username, nickname, password_hash, role, status, must_change_password)
         VALUES (?, ?, ?, ?, ?, 1, ?)",
    )
    .bind(&id)
    .bind(&username)
    .bind(&nickname)
    .bind(&password_hash)
    .bind(&role.key)
    .bind(if payload.must_change_password { 1 } else { 0 })
    .execute(&state.pool)
    .await;

    match result {
        Ok(_) => {
            audit::record(
                &state.pool,
                AuditEvent::new(&auth, &client, "user.create")
                    .target("user", Some(&id))
                    .target_user(&id)
                    .summary(json!({
                        "username": username,
                        "nickname": nickname,
                        "role": role.key,
                        "mustChangePassword": payload.must_change_password,
                    })),
            )
            .await;
            let summary = fetch_admin_user_summary(&state, &id).await?;
            Ok((StatusCode::CREATED, Json(summary)))
        }
        Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => Err(
            ServerError::Conflict(format!("用户名「{}」已存在", username)),
        ),
        Err(err) => Err(ServerError::Database(err)),
    }
}

pub async fn update_user(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(target_id): Path<String>,
    Json(payload): Json<AdminUpdateUserRequest>,
) -> ServerResult<Json<AdminUserSummary>> {
    auth.require(permissions::USERS_MANAGE)?;
    let mut tx = state.pool.begin().await?;

    let row = sqlx::query("SELECT id, nickname, role, status FROM users WHERE id = ? FOR UPDATE")
        .bind(&target_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound("目标账号不存在".to_string()))?;

    let current_nickname: String = row.try_get("nickname")?;
    let current_role: String = row.try_get("role")?;
    let current_enabled = row.try_get::<i8, _>("status")? == 1;
    let current_perms = role_permissions(&mut *tx, &current_role).await?;
    let is_self = target_id == auth.user_id;
    if !is_self {
        ensure_can_manage(&auth, &current_perms)?;
    }

    let next_nickname: String = payload
        .nickname
        .as_deref()
        .map(|n| n.trim().chars().take(64).collect())
        .unwrap_or_else(|| current_nickname.clone());
    // 新字段 roleKey 优先；旧字段 role 仅在与目标账号旧字段映射值不同时才生效，
    // 避免旧客户端把自定义角色账号（显示为 user）原样提交时被误降级。
    let requested_role = match (&payload.role_key, payload.role) {
        (Some(key), _) if !key.trim().is_empty() => Some(key.trim().to_string()),
        (_, Some(legacy)) if legacy != legacy_role(&current_role) => {
            Some(legacy.as_str().to_string())
        }
        _ => None,
    }
    .filter(|key| *key != current_role);
    let next_enabled = payload.enabled.unwrap_or(current_enabled);

    if is_self && !next_enabled {
        return Err(ServerError::BadRequest(
            "不能禁用当前登录的账号".to_string(),
        ));
    }
    if is_self && requested_role.is_some() {
        return Err(ServerError::BadRequest("不能修改自己的角色".to_string()));
    }

    let next_role = match &requested_role {
        Some(key) => {
            let role = require_role(&mut *tx, key).await?;
            ensure_can_grant(&auth, &role.permissions)?;
            role.key
        }
        None => current_role.clone(),
    };

    let was_active_admin = current_role == ADMIN_ROLE && current_enabled;
    let losing_active_admin = was_active_admin && (next_role != ADMIN_ROLE || !next_enabled);
    if losing_active_admin && active_admin_count(&mut tx).await? <= 1 {
        return Err(ServerError::BadRequest(
            "至少保留一个启用状态的管理员账号".to_string(),
        ));
    }

    sqlx::query("UPDATE users SET nickname = ?, role = ?, status = ? WHERE id = ?")
        .bind(&next_nickname)
        .bind(&next_role)
        .bind(if next_enabled { 1 } else { 0 })
        .bind(&target_id)
        .execute(&mut *tx)
        .await?;

    // 禁用账号时立即吊销其全部会话。
    if !next_enabled {
        let now = Utc::now().naive_utc();
        sqlx::query(
            "UPDATE user_sessions SET revoked_at = ? WHERE user_id = ? AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(&target_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    let changed = next_nickname != current_nickname
        || next_role != current_role
        || next_enabled != current_enabled;
    if changed {
        audit::record(
            &state.pool,
            AuditEvent::new(&auth, &client, "user.update")
                .target("user", Some(&target_id))
                .target_user(&target_id)
                .summary(json!({
                    "before": { "nickname": current_nickname, "role": current_role, "enabled": current_enabled },
                    "after": { "nickname": next_nickname, "role": next_role, "enabled": next_enabled },
                })),
        )
        .await;
    }

    let summary = fetch_admin_user_summary(&state, &target_id).await?;
    Ok(Json(summary))
}

pub async fn reset_password(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(target_id): Path<String>,
    Json(payload): Json<AdminResetPasswordRequest>,
) -> ServerResult<Json<AdminUserSummary>> {
    auth.require(permissions::USERS_MANAGE)?;
    validate_password(&payload.new_password)?;
    let password_hash = hash_password(&payload.new_password)?;
    let now = Utc::now().naive_utc();

    let mut tx = state.pool.begin().await?;
    lock_manageable_user(&mut tx, &auth, &target_id).await?;
    sqlx::query("UPDATE users SET password_hash = ?, must_change_password = ? WHERE id = ?")
        .bind(&password_hash)
        .bind(if payload.must_change_password { 1 } else { 0 })
        .bind(&target_id)
        .execute(&mut *tx)
        .await?;

    // 立即吊销目标用户全部在线会话。
    sqlx::query("UPDATE user_sessions SET revoked_at = ? WHERE user_id = ? AND revoked_at IS NULL")
        .bind(now)
        .bind(&target_id)
        .execute(&mut *tx)
        .await?;

    tx.commit().await?;

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "user.reset_password")
            .target("user", Some(&target_id))
            .target_user(&target_id)
            .summary(json!({ "mustChangePassword": payload.must_change_password })),
    )
    .await;

    let summary = fetch_admin_user_summary(&state, &target_id).await?;
    Ok(Json(summary))
}

pub async fn delete_user(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(target_id): Path<String>,
) -> ServerResult<StatusCode> {
    auth.require(permissions::USERS_DELETE)?;
    if target_id == auth.user_id {
        return Err(ServerError::BadRequest(
            "不能删除当前登录的账号".to_string(),
        ));
    }

    let mut tx = state.pool.begin().await?;
    let role_key = lock_manageable_user(&mut tx, &auth, &target_id).await?;
    let row = sqlx::query("SELECT username, status FROM users WHERE id = ?")
        .bind(&target_id)
        .fetch_one(&mut *tx)
        .await?;
    let username: String = row.try_get("username")?;
    let enabled = row.try_get::<i8, _>("status")? == 1;
    if role_key == ADMIN_ROLE && enabled && active_admin_count(&mut tx).await? <= 1 {
        return Err(ServerError::BadRequest(
            "不能删除最后一个有效管理员".to_string(),
        ));
    }

    // 物品管理（v3.2.9）：删除个人空间，他管理的家庭转给最早加入的成员（没有成员则解散）。
    // 家庭日历（v3.2.27）须先处理：留下名称并标为已退出，加锁顺序与日历的写操作一致。
    crate::routes::family::handle_user_deleted(&mut tx, &target_id).await?;
    crate::routes::inventory::handle_user_deleted(&mut tx, &target_id).await?;
    crate::routes::reading::handle_user_deleted(&mut tx, &target_id).await?;
    crate::routes::chat::delete_transfer(&mut tx, &target_id).await?;
    let avatar: Option<String> =
        sqlx::query_scalar("SELECT avatar_sha256 FROM users WHERE id = ? FOR UPDATE")
            .bind(&target_id)
            .fetch_one(&mut *tx)
            .await?;
    // 外键 ON DELETE CASCADE 会原子级联删除 user_sessions / tasks / recurring_tasks / reminder_records。
    sqlx::query("DELETE FROM users WHERE id = ?")
        .bind(&target_id)
        .execute(&mut *tx)
        .await?;
    crate::routes::chat::avatars::release(&mut tx, avatar.as_deref()).await?;

    tx.commit().await?;

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "user.delete")
            .target("user", Some(&target_id))
            .target_user(&target_id)
            .summary(json!({ "username": username, "role": role_key })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// 转义 LIKE 通配符。
pub(crate) fn escape_like(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped
}
