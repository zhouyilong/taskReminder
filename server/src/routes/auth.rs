//! 认证与本人资料接口。

use axum::{extract::State, http::StatusCode, Json};
use chrono::{Duration, NaiveDateTime, Utc};
use serde_json::json;
use sqlx::Row;
use task_reminder_core::permissions::{self, legacy_role};
use task_reminder_core::protocol::{
    AuthTokenResponse, ChangePasswordRequest, LoginRequest, LogoutRequest, RefreshRequest,
    UpdateProfileRequest, UserInfo,
};
use uuid::Uuid;

use crate::audit::{self, AuditEvent};
use crate::auth::{
    generate_refresh_token, hash_password, hash_refresh_token, issue_access_token,
    resolve_role_permissions, validate_password, verify_password, AuthUser, ClientMeta,
};
use crate::error::{ServerError, ServerResult};
use crate::limiter::limiter_key;
use crate::state::AppState;

pub(crate) fn format_utc_datetime(dt: NaiveDateTime) -> String {
    chrono::DateTime::<Utc>::from_naive_utc_and_offset(dt, Utc).to_rfc3339()
}

pub(crate) async fn fetch_user_info(state: &AppState, user_id: &str) -> ServerResult<UserInfo> {
    let row = sqlx::query(
        "SELECT u.id, u.username, u.nickname, u.role, u.status, u.must_change_password,
                u.last_login_at, u.created_at, r.role_key AS role_exists,
                COALESCE(r.name, u.role) AS role_name, CAST(r.permissions AS CHAR) AS role_permissions
         FROM users u LEFT JOIN roles r ON r.role_key = u.role
         WHERE u.id = ?",
    )
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("账号不存在".to_string()))?;

    let role_key: String = row.try_get("role")?;
    let role_exists: Option<String> = row.try_get("role_exists")?;
    let raw_permissions: Option<String> = row.try_get("role_permissions")?;
    let status: i8 = row.try_get("status")?;
    let must_change: i8 = row.try_get("must_change_password")?;
    let last_login_at: Option<NaiveDateTime> = row.try_get("last_login_at")?;
    let created_at: NaiveDateTime = row.try_get("created_at")?;

    Ok(UserInfo {
        id: row.try_get("id")?,
        username: row.try_get("username")?,
        nickname: row.try_get("nickname")?,
        role: legacy_role(&role_key),
        enabled: status == 1,
        must_change_password: must_change != 0,
        last_login_at: last_login_at.map(format_utc_datetime),
        created_at: format_utc_datetime(created_at),
        permissions: resolve_role_permissions(
            &role_key,
            role_exists.is_some(),
            raw_permissions.as_deref(),
        ),
        role_name: row.try_get("role_name")?,
        role_key,
    })
}

/// Web 管理后台登录使用的设备 ID 前缀（用于审计区分后台登录）。
pub const CONSOLE_DEVICE_PREFIX: &str = "web-console-";

pub async fn login(
    State(state): State<AppState>,
    client: ClientMeta,
    Json(payload): Json<LoginRequest>,
) -> ServerResult<Json<AuthTokenResponse>> {
    let username = payload.username.trim();
    if username.is_empty() || payload.password.is_empty() {
        return Err(ServerError::BadRequest("请输入用户名和密码".to_string()));
    }
    let device_id = payload.device_id.trim();
    if device_id.is_empty() || device_id.len() > 64 {
        return Err(ServerError::BadRequest("无效的设备标识".to_string()));
    }
    let device_name: String = payload.device_name.trim().chars().take(128).collect();
    let is_console = device_id.starts_with(CONSOLE_DEVICE_PREFIX);

    let limiter_key = limiter_key(username, &client.ip);
    if let Some(remaining) = state.login_limiter.locked_for(&limiter_key) {
        let minutes = remaining.as_secs().div_ceil(60).max(1);
        return Err(ServerError::TooManyRequests(format!(
            "登录失败次数过多，请 {} 分钟后再试",
            minutes
        )));
    }

    let row = sqlx::query(
        "SELECT id, username, password_hash, role, status FROM users WHERE username = ?",
    )
    .bind(username)
    .fetch_optional(&state.pool)
    .await?;

    let verified = row
        .as_ref()
        .map(|row| -> ServerResult<bool> {
            let hash: String = row.try_get("password_hash")?;
            Ok(verify_password(&payload.password, &hash))
        })
        .transpose()?
        .unwrap_or(false);
    let Some(row) = row.filter(|_| verified) else {
        let locked = state.login_limiter.record_failure(&limiter_key);
        if is_console || locked {
            audit::record(
                &state.pool,
                AuditEvent::anonymous(username, &client, "auth.login_failed")
                    .target("session", None)
                    .summary(json!({ "console": is_console, "locked": locked })),
            )
            .await;
        }
        return Err(ServerError::Unauthorized("用户名或密码错误".to_string()));
    };
    state.login_limiter.record_success(&limiter_key);

    let user_id: String = row.try_get("id")?;
    let db_username: String = row.try_get("username")?;
    let role_str: String = row.try_get("role")?;
    let status: i8 = row.try_get("status")?;

    if status != 1 {
        return Err(ServerError::Forbidden("该账号已被管理员禁用".to_string()));
    }

    let auth = issue_login(
        &state,
        LoginGrant {
            user_id: &user_id,
            username: &db_username,
            role_key: &role_str,
            device_id,
            device_name: &device_name,
            client: &client,
            method: "password",
        },
    )
    .await?;
    Ok(Json(auth))
}

/// 签发登录会话所需的信息（密码登录与扫码登录共用，v3.2.7）。
pub(crate) struct LoginGrant<'a> {
    pub user_id: &'a str,
    pub username: &'a str,
    pub role_key: &'a str,
    pub device_id: &'a str,
    pub device_name: &'a str,
    /// 发起登录的一方（扫码登录时是显示二维码的设备，不是手机）。
    pub client: &'a ClientMeta,
    /// `password` / `qr`，写入后台登录审计。
    pub method: &'a str,
}

/// 新建登录会话：写 `user_sessions`、更新最后登录时间、签发令牌；后台登录（设备 ID 以
/// `web-console-` 开头）写审计。调用方须先确认账号存在且已启用。
pub(crate) async fn issue_login(
    state: &AppState,
    grant: LoginGrant<'_>,
) -> ServerResult<AuthTokenResponse> {
    let role = legacy_role(grant.role_key);
    let session_id = Uuid::new_v4().to_string();
    let refresh_token = generate_refresh_token();
    let refresh_hash = hash_refresh_token(&refresh_token);
    let now = Utc::now().naive_utc();
    let expires_at = now + Duration::days(state.config.refresh_token_ttl_days);

    sqlx::query(
        "INSERT INTO user_sessions (id, user_id, device_id, device_name, refresh_token_hash, expires_at, last_used_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&session_id)
    .bind(grant.user_id)
    .bind(grant.device_id)
    .bind(grant.device_name)
    .bind(&refresh_hash)
    .bind(expires_at)
    .bind(now)
    .execute(&state.pool)
    .await?;

    sqlx::query("UPDATE users SET last_login_at = ? WHERE id = ?")
        .bind(now)
        .bind(grant.user_id)
        .execute(&state.pool)
        .await?;

    let (access_token, expires_in_seconds) = issue_access_token(
        &state.config.jwt_secret,
        grant.user_id,
        grant.username,
        role,
        &session_id,
        state.config.access_token_ttl_minutes,
    )?;

    let user = fetch_user_info(state, grant.user_id).await?;
    if grant.device_id.starts_with(CONSOLE_DEVICE_PREFIX) {
        audit::record(
            &state.pool,
            AuditEvent::anonymous(grant.username, grant.client, "auth.console_login")
                .target("session", Some(&session_id))
                .summary(json!({
                    "deviceName": grant.device_name,
                    "method": grant.method,
                    "hasConsoleAccess": user.permissions.iter().any(|p| p == permissions::CONSOLE_ACCESS),
                })),
        )
        .await;
    }
    Ok(AuthTokenResponse {
        access_token,
        refresh_token,
        expires_in_seconds,
        user,
    })
}

pub async fn refresh(
    State(state): State<AppState>,
    Json(payload): Json<RefreshRequest>,
) -> ServerResult<Json<AuthTokenResponse>> {
    let raw_token = payload.refresh_token.trim();
    if raw_token.is_empty() {
        return Err(ServerError::Unauthorized("缺少刷新令牌".to_string()));
    }
    let token_hash = hash_refresh_token(raw_token);

    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT s.id AS session_id, s.user_id, s.expires_at, s.revoked_at,
                CAST(s.refresh_token_hash = ? AS SIGNED) AS is_current, s.rotated_at,
                u.username, u.role, u.status
         FROM user_sessions s
         INNER JOIN users u ON u.id = s.user_id
         WHERE s.refresh_token_hash = ? OR s.previous_refresh_token_hash = ?
         ORDER BY is_current DESC
         LIMIT 1
         FOR UPDATE",
    )
    .bind(&token_hash)
    .bind(&token_hash)
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ServerError::Unauthorized("刷新令牌无效，请重新登录".to_string()))?;

    let session_id: String = row.try_get("session_id")?;
    let user_id: String = row.try_get("user_id")?;
    let expires_at: NaiveDateTime = row.try_get("expires_at")?;
    let revoked_at: Option<NaiveDateTime> = row.try_get("revoked_at")?;
    let username: String = row.try_get("username")?;
    let role_str: String = row.try_get("role")?;
    let status: i8 = row.try_get("status")?;

    let is_current: bool = row.try_get::<i64, _>("is_current")? != 0;
    let rotated_at: Option<NaiveDateTime> = row.try_get("rotated_at")?;

    let now = Utc::now().naive_utc();
    if status != 1 {
        return Err(ServerError::Unauthorized("该账号已被禁用".to_string()));
    }
    if revoked_at.is_some() || expires_at < now {
        return Err(ServerError::Unauthorized(
            "登录会话已失效，请重新登录".to_string(),
        ));
    }
    if !is_current
        && !previous_token_in_grace(
            rotated_at,
            now,
            state.config.refresh_token_reuse_grace_hours,
        )
    {
        return Err(ServerError::Unauthorized(
            "刷新令牌无效，请重新登录".to_string(),
        ));
    }

    // 轮换 Refresh Token，延长过期时间。用当前令牌刷新时，它成为“上一枚”；用上一枚刷新（v3.2.3，
    // 客户端没收到上次轮换的响应）时只替换当前令牌，上一枚与轮换时间保持不变。
    let next_refresh_token = generate_refresh_token();
    let next_refresh_hash = hash_refresh_token(&next_refresh_token);
    let next_expires_at = now + Duration::days(state.config.refresh_token_ttl_days);

    if is_current {
        sqlx::query(
            "UPDATE user_sessions
             SET previous_refresh_token_hash = refresh_token_hash, rotated_at = ?,
                 refresh_token_hash = ?, expires_at = ?, last_used_at = ?
             WHERE id = ?",
        )
        .bind(now)
        .bind(&next_refresh_hash)
        .bind(next_expires_at)
        .bind(now)
        .bind(&session_id)
        .execute(&mut *tx)
        .await?;
    } else {
        tracing::info!(session_id = %session_id, "上一枚刷新令牌在宽限期内重新换取");
        sqlx::query(
            "UPDATE user_sessions
             SET refresh_token_hash = ?, expires_at = ?, last_used_at = ?
             WHERE id = ?",
        )
        .bind(&next_refresh_hash)
        .bind(next_expires_at)
        .bind(now)
        .bind(&session_id)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    let role = legacy_role(&role_str);
    let (access_token, expires_in_seconds) = issue_access_token(
        &state.config.jwt_secret,
        &user_id,
        &username,
        role,
        &session_id,
        state.config.access_token_ttl_minutes,
    )?;

    let user = fetch_user_info(&state, &user_id).await?;
    Ok(Json(AuthTokenResponse {
        access_token,
        refresh_token: next_refresh_token,
        expires_in_seconds,
        user,
    }))
}

/// 上一枚刷新令牌是否仍在宽限期内（v3.2.3）。宽限期为 0 或没有轮换时间时不接受。
fn previous_token_in_grace(
    rotated_at: Option<NaiveDateTime>,
    now: NaiveDateTime,
    grace_hours: i64,
) -> bool {
    grace_hours > 0 && rotated_at.is_some_and(|at| now - at <= Duration::hours(grace_hours))
}

pub async fn logout(
    State(state): State<AppState>,
    auth: AuthUser,
    body: Option<Json<LogoutRequest>>,
) -> ServerResult<StatusCode> {
    let now = Utc::now().naive_utc();
    sqlx::query("UPDATE user_sessions SET revoked_at = ? WHERE id = ? AND user_id = ?")
        .bind(now)
        .bind(&auth.session_id)
        .bind(&auth.user_id)
        .execute(&state.pool)
        .await?;

    if let Some(Json(req)) = body {
        if let Some(rt) = req.refresh_token.filter(|v| !v.trim().is_empty()) {
            let hash = hash_refresh_token(rt.trim());
            sqlx::query(
                "UPDATE user_sessions SET revoked_at = ?
                 WHERE (refresh_token_hash = ? OR previous_refresh_token_hash = ?) AND user_id = ?",
            )
            .bind(now)
            .bind(&hash)
            .bind(&hash)
            .bind(&auth.user_id)
            .execute(&state.pool)
            .await?;
        }
    }

    Ok(StatusCode::NO_CONTENT)
}

pub async fn me(State(state): State<AppState>, auth: AuthUser) -> ServerResult<Json<UserInfo>> {
    let user = fetch_user_info(&state, &auth.user_id).await?;
    Ok(Json(user))
}

pub async fn update_profile(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<UpdateProfileRequest>,
) -> ServerResult<Json<UserInfo>> {
    let nickname: String = payload.nickname.trim().chars().take(64).collect();
    sqlx::query("UPDATE users SET nickname = ? WHERE id = ?")
        .bind(&nickname)
        .bind(&auth.user_id)
        .execute(&state.pool)
        .await?;
    let user = fetch_user_info(&state, &auth.user_id).await?;
    Ok(Json(user))
}

pub async fn change_password(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<ChangePasswordRequest>,
) -> ServerResult<Json<UserInfo>> {
    validate_password(&payload.new_password)?;

    let row = sqlx::query("SELECT password_hash FROM users WHERE id = ?")
        .bind(&auth.user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::NotFound("账号不存在".to_string()))?;

    let current_hash: String = row.try_get("password_hash")?;
    if !verify_password(&payload.current_password, &current_hash) {
        return Err(ServerError::BadRequest("当前密码不正确".to_string()));
    }

    let new_hash = hash_password(&payload.new_password)?;
    let now = Utc::now().naive_utc();

    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = ?, must_change_password = 0 WHERE id = ?")
        .bind(&new_hash)
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await?;

    // 修改密码后吊销其他设备会话，保留当前会话。
    sqlx::query(
        "UPDATE user_sessions SET revoked_at = ?
         WHERE user_id = ? AND id <> ? AND revoked_at IS NULL",
    )
    .bind(now)
    .bind(&auth.user_id)
    .bind(&auth.session_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let user = fetch_user_info(&state, &auth.user_id).await?;
    Ok(Json(user))
}
