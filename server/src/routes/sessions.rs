//! 登录设备（会话）管理：管理员查看/下线任意账号设备，用户查看/下线自己的其他设备。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{NaiveDateTime, Utc};
use serde_json::json;
use sqlx::Row;
use task_reminder_core::console::{RevokeSessionsResponse, SessionInfo};
use task_reminder_core::permissions;

use crate::audit::{self, AuditEvent};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::routes::admin::lock_manageable_user;
use crate::routes::auth::format_utc_datetime;
use crate::state::AppState;

async fn active_sessions(
    state: &AppState,
    user_id: &str,
    current_session_id: &str,
) -> ServerResult<Vec<SessionInfo>> {
    let rows = sqlx::query(
        "SELECT id, device_id, device_name, created_at, last_used_at, expires_at
         FROM user_sessions
         WHERE user_id = ? AND revoked_at IS NULL AND expires_at > ?
         ORDER BY last_used_at DESC",
    )
    .bind(user_id)
    .bind(Utc::now().naive_utc())
    .fetch_all(&state.pool)
    .await?;
    rows.iter()
        .map(|row| {
            let id: String = row.try_get("id")?;
            let created_at: NaiveDateTime = row.try_get("created_at")?;
            let last_used_at: NaiveDateTime = row.try_get("last_used_at")?;
            let expires_at: NaiveDateTime = row.try_get("expires_at")?;
            Ok(SessionInfo {
                is_current: id == current_session_id,
                device_id: row.try_get("device_id")?,
                device_name: row.try_get("device_name")?,
                created_at: format_utc_datetime(created_at),
                last_used_at: format_utc_datetime(last_used_at),
                expires_at: format_utc_datetime(expires_at),
                id,
            })
        })
        .collect()
}

pub async fn admin_list_sessions(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(user_id): Path<String>,
) -> ServerResult<Json<Vec<SessionInfo>>> {
    auth.require(permissions::SESSIONS_MANAGE)?;
    let exists = sqlx::query("SELECT id FROM users WHERE id = ?")
        .bind(&user_id)
        .fetch_optional(&state.pool)
        .await?;
    if exists.is_none() {
        return Err(ServerError::NotFound("目标账号不存在".to_string()));
    }
    Ok(Json(
        active_sessions(&state, &user_id, &auth.session_id).await?,
    ))
}

async fn revoke(
    state: &AppState,
    auth: &AuthUser,
    client: &ClientMeta,
    user_id: &str,
    session_id: Option<&str>,
) -> ServerResult<u64> {
    let mut tx = state.pool.begin().await?;
    if user_id != auth.user_id {
        lock_manageable_user(&mut tx, auth, user_id).await?;
    }
    let now = Utc::now().naive_utc();
    let revoked = match session_id {
        Some(sid) => sqlx::query(
            "UPDATE user_sessions SET revoked_at = ?
                 WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(sid)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected(),
        None => sqlx::query(
            "UPDATE user_sessions SET revoked_at = ?
                 WHERE user_id = ? AND id <> ? AND revoked_at IS NULL",
        )
        .bind(now)
        .bind(user_id)
        .bind(&auth.session_id)
        .execute(&mut *tx)
        .await?
        .rows_affected(),
    };
    tx.commit().await?;
    if revoked > 0 {
        audit::record(
            &state.pool,
            AuditEvent::new(auth, client, "session.revoke")
                .target("session", session_id)
                .target_user(user_id)
                .summary(json!({ "revoked": revoked, "all": session_id.is_none() })),
        )
        .await;
    }
    Ok(revoked)
}

pub async fn admin_revoke_session(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path((user_id, session_id)): Path<(String, String)>,
) -> ServerResult<Json<RevokeSessionsResponse>> {
    auth.require(permissions::SESSIONS_MANAGE)?;
    if session_id == auth.session_id {
        return Err(ServerError::BadRequest(
            "不能下线当前会话，请使用退出登录".to_string(),
        ));
    }
    let revoked = revoke(&state, &auth, &client, &user_id, Some(&session_id)).await?;
    if revoked == 0 {
        return Err(ServerError::NotFound("会话不存在或已失效".to_string()));
    }
    Ok(Json(RevokeSessionsResponse { revoked }))
}

/// 下线目标账号全部设备（若目标是自己，保留当前会话）。
pub async fn admin_revoke_all_sessions(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(user_id): Path<String>,
) -> ServerResult<Json<RevokeSessionsResponse>> {
    auth.require(permissions::SESSIONS_MANAGE)?;
    let revoked = revoke(&state, &auth, &client, &user_id, None).await?;
    Ok(Json(RevokeSessionsResponse { revoked }))
}

pub async fn my_sessions(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<Vec<SessionInfo>>> {
    Ok(Json(
        active_sessions(&state, &auth.user_id, &auth.session_id).await?,
    ))
}

pub async fn revoke_my_session(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(session_id): Path<String>,
) -> ServerResult<StatusCode> {
    if session_id == auth.session_id {
        return Err(ServerError::BadRequest(
            "不能下线当前会话，请使用退出登录".to_string(),
        ));
    }
    let revoked = revoke(&state, &auth, &client, &auth.user_id, Some(&session_id)).await?;
    if revoked == 0 {
        return Err(ServerError::NotFound("会话不存在或已失效".to_string()));
    }
    Ok(StatusCode::NO_CONTENT)
}
