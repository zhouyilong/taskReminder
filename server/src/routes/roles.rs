//! 角色管理与权限点清单（v3.1.0）。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDateTime;
use serde_json::json;
use sqlx::{MySql, Row};
use task_reminder_core::console::{CreateRoleRequest, RoleSummary, UpdateRoleRequest};
use task_reminder_core::permissions::{
    self, is_subset, is_system_role, normalize_permissions, validate_role_key, PermissionInfo,
    ALL_PERMISSIONS,
};

use crate::audit::{self, AuditEvent};
use crate::auth::{resolve_role_permissions, AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::routes::auth::format_utc_datetime;
use crate::state::AppState;

/// 角色记录（有效权限已计算）。
#[derive(Clone, Debug)]
pub struct RoleRecord {
    pub key: String,
    pub name: String,
    pub is_system: bool,
    pub permissions: Vec<String>,
}

pub async fn load_role<'e, E>(executor: E, key: &str) -> ServerResult<Option<RoleRecord>>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let row = sqlx::query(
        "SELECT role_key, name, is_system, CAST(permissions AS CHAR) AS permissions
         FROM roles WHERE role_key = ?",
    )
    .bind(key)
    .fetch_optional(executor)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let key: String = row.try_get("role_key")?;
    let raw: Option<String> = row.try_get("permissions")?;
    Ok(Some(RoleRecord {
        permissions: resolve_role_permissions(&key, true, raw.as_deref()),
        name: row.try_get("name")?,
        is_system: row.try_get::<i8, _>("is_system")? != 0,
        key,
    }))
}

/// 加载角色，不存在时返回 400。
pub async fn require_role<'e, E>(executor: E, key: &str) -> ServerResult<RoleRecord>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    load_role(executor, key.trim())
        .await?
        .ok_or_else(|| ServerError::BadRequest(format!("角色「{}」不存在", key.trim())))
}

/// 授予上限：只能授予/编辑权限集合不超过自己的角色。
pub fn ensure_can_grant(actor: &AuthUser, role_permissions: &[String]) -> ServerResult<()> {
    if is_subset(role_permissions, &actor.permissions) {
        Ok(())
    } else {
        Err(ServerError::Forbidden(
            "不能授予超出自身权限范围的角色".to_string(),
        ))
    }
}

fn row_to_summary(row: &sqlx::mysql::MySqlRow) -> ServerResult<RoleSummary> {
    let key: String = row.try_get("role_key")?;
    let raw: Option<String> = row.try_get("permissions")?;
    let created_at: NaiveDateTime = row.try_get("created_at")?;
    let updated_at: NaiveDateTime = row.try_get("updated_at")?;
    Ok(RoleSummary {
        permissions: resolve_role_permissions(&key, true, raw.as_deref()),
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        is_system: row.try_get::<i8, _>("is_system")? != 0,
        user_count: row.try_get("user_count")?,
        created_at: format_utc_datetime(created_at),
        updated_at: format_utc_datetime(updated_at),
        key,
    })
}

const ROLE_SUMMARY_SQL: &str = "SELECT r.role_key, r.name, r.description, r.is_system,
        CAST(r.permissions AS CHAR) AS permissions, r.created_at, r.updated_at,
        (SELECT COUNT(*) FROM users u WHERE u.role = r.role_key) AS user_count
     FROM roles r";

async fn fetch_role_summary(state: &AppState, key: &str) -> ServerResult<RoleSummary> {
    let row = sqlx::query(&format!("{} WHERE r.role_key = ?", ROLE_SUMMARY_SQL))
        .bind(key)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::NotFound("角色不存在".to_string()))?;
    row_to_summary(&row)
}

fn clean_name(name: &str) -> ServerResult<String> {
    let name: String = name.trim().chars().take(64).collect();
    if name.is_empty() {
        return Err(ServerError::BadRequest("角色名称不能为空".to_string()));
    }
    Ok(name)
}

fn clean_description(description: &str) -> String {
    description.trim().chars().take(255).collect()
}

pub async fn list_permissions(auth: AuthUser) -> ServerResult<Json<Vec<PermissionInfo>>> {
    auth.require(permissions::CONSOLE_ACCESS)?;
    Ok(Json(
        ALL_PERMISSIONS.iter().map(PermissionInfo::from).collect(),
    ))
}

pub async fn list_roles(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<Vec<RoleSummary>>> {
    auth.require(permissions::USERS_VIEW)?;
    let rows = sqlx::query(&format!(
        "{} ORDER BY r.is_system DESC, r.created_at ASC, r.role_key ASC",
        ROLE_SUMMARY_SQL
    ))
    .fetch_all(&state.pool)
    .await?;
    rows.iter()
        .map(row_to_summary)
        .collect::<ServerResult<Vec<_>>>()
        .map(Json)
}

pub async fn create_role(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Json(payload): Json<CreateRoleRequest>,
) -> ServerResult<(StatusCode, Json<RoleSummary>)> {
    auth.require(permissions::ROLES_MANAGE)?;
    let key =
        validate_role_key(&payload.key).map_err(|e| ServerError::BadRequest(e.to_string()))?;
    if is_system_role(&key) {
        return Err(ServerError::Conflict(format!(
            "角色标识「{}」为系统保留",
            key
        )));
    }
    let name = clean_name(&payload.name)?;
    let description = clean_description(&payload.description);
    let perms = normalize_permissions(&payload.permissions);
    ensure_can_grant(&auth, &perms)?;

    let result = sqlx::query(
        "INSERT INTO roles (role_key, name, description, permissions, is_system)
         VALUES (?, ?, ?, CAST(? AS JSON), 0)",
    )
    .bind(&key)
    .bind(&name)
    .bind(&description)
    .bind(serde_json::to_string(&perms).unwrap_or_else(|_| "[]".to_string()))
    .execute(&state.pool)
    .await;
    match result {
        Ok(_) => {}
        Err(sqlx::Error::Database(db_err)) if db_err.is_unique_violation() => {
            return Err(ServerError::Conflict(format!("角色标识「{}」已存在", key)))
        }
        Err(err) => return Err(err.into()),
    }

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "role.create")
            .target("role", Some(&key))
            .summary(json!({ "name": name, "permissions": perms })),
    )
    .await;
    Ok((
        StatusCode::CREATED,
        Json(fetch_role_summary(&state, &key).await?),
    ))
}

pub async fn update_role(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(key): Path<String>,
    Json(payload): Json<UpdateRoleRequest>,
) -> ServerResult<Json<RoleSummary>> {
    auth.require(permissions::ROLES_MANAGE)?;
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT name, description, is_system, CAST(permissions AS CHAR) AS permissions
         FROM roles WHERE role_key = ? FOR UPDATE",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ServerError::NotFound("角色不存在".to_string()))?;
    if row.try_get::<i8, _>("is_system")? != 0 {
        return Err(ServerError::BadRequest("系统角色不可修改".to_string()));
    }
    let current_raw: Option<String> = row.try_get("permissions")?;
    let current_perms = resolve_role_permissions(&key, true, current_raw.as_deref());
    // 管理上限：不能编辑权限超出自己的角色
    ensure_can_grant(&auth, &current_perms)?;

    let current_name: String = row.try_get("name")?;
    let current_description: String = row.try_get("description")?;
    let next_name = match payload.name.as_deref() {
        Some(name) => clean_name(name)?,
        None => current_name.clone(),
    };
    let next_description = payload
        .description
        .as_deref()
        .map(clean_description)
        .unwrap_or_else(|| current_description.clone());
    let next_perms = payload
        .permissions
        .as_ref()
        .map(normalize_permissions)
        .unwrap_or_else(|| current_perms.clone());
    ensure_can_grant(&auth, &next_perms)?;

    sqlx::query(
        "UPDATE roles SET name = ?, description = ?, permissions = CAST(? AS JSON) WHERE role_key = ?",
    )
    .bind(&next_name)
    .bind(&next_description)
    .bind(serde_json::to_string(&next_perms).unwrap_or_else(|_| "[]".to_string()))
    .bind(&key)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "role.update")
            .target("role", Some(&key))
            .summary(json!({
                "before": { "name": current_name, "description": current_description, "permissions": current_perms },
                "after": { "name": next_name, "description": next_description, "permissions": next_perms },
            })),
    )
    .await;
    Ok(Json(fetch_role_summary(&state, &key).await?))
}

pub async fn delete_role(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(key): Path<String>,
) -> ServerResult<StatusCode> {
    auth.require(permissions::ROLES_MANAGE)?;
    let mut tx = state.pool.begin().await?;
    let role = load_role(&mut *tx, &key)
        .await?
        .ok_or_else(|| ServerError::NotFound("角色不存在".to_string()))?;
    if role.is_system {
        return Err(ServerError::BadRequest("系统角色不可删除".to_string()));
    }
    ensure_can_grant(&auth, &role.permissions)?;
    // 锁住引用该角色的账号行，防止并发分配
    let user_count = sqlx::query("SELECT id FROM users WHERE role = ? FOR UPDATE")
        .bind(&key)
        .fetch_all(&mut *tx)
        .await?
        .len();
    if user_count > 0 {
        return Err(ServerError::Conflict(format!(
            "仍有 {} 个账号使用该角色，请先改派到其他角色",
            user_count
        )));
    }
    sqlx::query("DELETE FROM roles WHERE role_key = ?")
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;

    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "role.delete")
            .target("role", Some(&key))
            .summary(json!({ "name": role.name, "permissions": role.permissions })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
