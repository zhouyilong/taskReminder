//! 扫码登录接口（v3.2.7）。发起方（桌面端 / Web 后台）匿名创建会话并长轮询；
//! 已登录的手机 App 扫码、确认或取消。手机端对接说明见 `docs/guide/qr-login-mobile.md`。

use std::time::Duration as StdDuration;

use axum::{extract::State, Json};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::Row;
use task_reminder_core::permissions;
use task_reminder_core::qr_login::{
    parse_qr_login_content, qr_login_content, QrLoginCancelRequest, QrLoginClientKind,
    QrLoginCodeRequest, QrLoginCreateRequest, QrLoginCreateResponse, QrLoginPollRequest,
    QrLoginPollResponse, QrLoginScanInfo, QrLoginStatus, QR_LOGIN_MAX_WAIT_SECONDS,
};

use super::auth::{issue_login, LoginGrant, CONSOLE_DEVICE_PREFIX};
use crate::audit::{self, AuditEvent};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::qr_login::{QrError, Requester, Scanner};
use crate::state::AppState;

/// 同一 IP 每 10 秒最多创建的会话数。
const CREATE_LIMIT_PER_WINDOW: usize = 10;
/// 同一账号每 10 秒最多的扫码 / 确认 / 取消次数。
const MOBILE_LIMIT_PER_WINDOW: usize = 20;

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339()
}

fn qr_error(error: QrError) -> ServerError {
    let message = error.message().to_string();
    match error {
        QrError::Full => ServerError::TooManyRequests(message),
        QrError::NotFound => ServerError::NotFound(message),
        QrError::OtherScanner | QrError::NotScanned | QrError::AlreadyConfirmed => {
            ServerError::Conflict(message)
        }
    }
}

fn expired() -> QrLoginPollResponse {
    QrLoginPollResponse {
        status: QrLoginStatus::Expired,
        expires_at: None,
        scanner_name: None,
        auth: None,
    }
}

/// 发起方创建扫码登录会话。
pub async fn create_session(
    State(state): State<AppState>,
    client: ClientMeta,
    Json(payload): Json<QrLoginCreateRequest>,
) -> ServerResult<Json<QrLoginCreateResponse>> {
    let device_id = payload.device_id.trim();
    if device_id.is_empty() || device_id.len() > 64 {
        return Err(ServerError::BadRequest("无效的设备标识".to_string()));
    }
    if !state
        .qr_create_limiter
        .try_acquire(&client.ip, CREATE_LIMIT_PER_WINDOW)
    {
        return Err(ServerError::TooManyRequests(
            "刷新二维码太频繁，请稍后再试".to_string(),
        ));
    }
    let kind = if device_id.starts_with(CONSOLE_DEVICE_PREFIX) {
        QrLoginClientKind::Console
    } else {
        QrLoginClientKind::Desktop
    };
    let now = Utc::now();
    let created = state
        .qr_logins
        .create(
            Requester {
                kind,
                device_id: device_id.to_string(),
                device_name: payload.device_name.trim().chars().take(128).collect(),
                ip: client.ip.clone(),
                user_agent: client.user_agent.clone(),
            },
            now,
        )
        .map_err(qr_error)?;
    Ok(Json(QrLoginCreateResponse {
        qr_content: qr_login_content(&created.code),
        expires_in_seconds: (created.expires_at - now).num_seconds(),
        expires_at: rfc3339(created.expires_at),
        session_id: created.session_id,
        poll_token: created.poll_token,
        code: created.code,
    }))
}

/// 发起方长轮询：状态与 `knownStatus` 不同、或等待超时时返回；已确认时签发令牌（只一次）。
pub async fn poll(
    State(state): State<AppState>,
    Json(payload): Json<QrLoginPollRequest>,
) -> ServerResult<Json<QrLoginPollResponse>> {
    let wait = StdDuration::from_secs(
        payload
            .wait_seconds
            .unwrap_or(0)
            .min(QR_LOGIN_MAX_WAIT_SECONDS),
    );
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        let now = Utc::now();
        let Some(mut view) = state
            .qr_logins
            .poll(&payload.session_id, &payload.poll_token, now)
        else {
            return Ok(Json(expired()));
        };
        if view.status == QrLoginStatus::Confirmed {
            return finish(&state, &payload).await;
        }
        let timed_out = tokio::time::Instant::now() >= deadline;
        if timed_out || Some(view.status) != payload.known_status || view.status.is_final() {
            return Ok(Json(QrLoginPollResponse {
                status: view.status,
                expires_at: (!view.status.is_final()).then(|| rfc3339(view.expires_at)),
                scanner_name: view.scanner_name,
                auth: None,
            }));
        }
        // 等状态变化、等到过期或等到超时，再重新读一次。
        let until_expiry = (view.expires_at - now)
            .to_std()
            .unwrap_or_default()
            .saturating_add(StdDuration::from_millis(50));
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        let _ = tokio::time::timeout(remaining.min(until_expiry), view.changes.changed()).await;
    }
}

/// 取走确认结果并签发登录会话。
async fn finish(
    state: &AppState,
    payload: &QrLoginPollRequest,
) -> ServerResult<Json<QrLoginPollResponse>> {
    let Some(grant) =
        state
            .qr_logins
            .take_confirmed(&payload.session_id, &payload.poll_token, Utc::now())
    else {
        // 并发的另一次轮询已经取走
        return Ok(Json(expired()));
    };
    let row = sqlx::query("SELECT username, role, status FROM users WHERE id = ?")
        .bind(&grant.scanner.user_id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(|| ServerError::Forbidden("账号不存在".to_string()))?;
    let status: i8 = row.try_get("status")?;
    if status != 1 {
        return Err(ServerError::Forbidden("该账号已被管理员禁用".to_string()));
    }
    let username: String = row.try_get("username")?;
    let role_key: String = row.try_get("role")?;
    let client = ClientMeta {
        ip: grant.requester.ip.clone(),
        user_agent: grant.requester.user_agent.clone(),
    };
    let auth = issue_login(
        state,
        LoginGrant {
            user_id: &grant.scanner.user_id,
            username: &username,
            role_key: &role_key,
            device_id: &grant.requester.device_id,
            device_name: &grant.requester.device_name,
            client: &client,
            method: "qr",
        },
    )
    .await?;
    if grant.requester.kind == QrLoginClientKind::Desktop {
        audit::record(
            &state.pool,
            AuditEvent::anonymous(&username, &client, "auth.qr_login")
                .target("session", None)
                .target_user(&grant.scanner.user_id)
                .summary(json!({
                    "deviceName": grant.requester.device_name,
                    "scannerSessionId": grant.scanner.session_id,
                })),
        )
        .await;
    }
    Ok(Json(QrLoginPollResponse {
        status: QrLoginStatus::Confirmed,
        expires_at: None,
        scanner_name: Some(grant.scanner.display_name),
        auth: Some(auth),
    }))
}

/// 发起方放弃会话。
pub async fn cancel(
    State(state): State<AppState>,
    Json(payload): Json<QrLoginCancelRequest>,
) -> ServerResult<Json<serde_json::Value>> {
    let cancelled = state
        .qr_logins
        .cancel(&payload.session_id, &payload.poll_token);
    Ok(Json(json!({ "cancelled": cancelled })))
}

fn mobile_code(
    state: &AppState,
    auth: &AuthUser,
    payload: &QrLoginCodeRequest,
) -> ServerResult<String> {
    if !state
        .qr_mobile_limiter
        .try_acquire(&auth.user_id, MOBILE_LIMIT_PER_WINDOW)
    {
        return Err(ServerError::TooManyRequests(
            "操作太频繁，请稍后再试".to_string(),
        ));
    }
    parse_qr_login_content(&payload.code)
        .ok_or_else(|| ServerError::BadRequest("不是任务提醒的登录二维码".to_string()))
}

/// 后台登录要求扫码账号有后台访问权限。
fn ensure_kind_allowed(auth: &AuthUser, kind: QrLoginClientKind) -> ServerResult<()> {
    if kind == QrLoginClientKind::Console && !auth.has(permissions::CONSOLE_ACCESS) {
        return Err(ServerError::Forbidden(
            "该账号没有后台访问权限，不能登录管理后台".to_string(),
        ));
    }
    Ok(())
}

/// 手机端扫码：返回发起方信息供确认页展示。
pub async fn scan(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<QrLoginCodeRequest>,
) -> ServerResult<Json<QrLoginScanInfo>> {
    let code = mobile_code(&state, &auth, &payload)?;
    let now = Utc::now();
    let kind = state.qr_logins.peek_kind(&code, now).map_err(qr_error)?;
    ensure_kind_allowed(&auth, kind)?;
    let user = super::auth::fetch_user_info(&state, &auth.user_id).await?;
    let display_name = if user.nickname.trim().is_empty() {
        user.username.clone()
    } else {
        user.nickname.clone()
    };
    let view = state
        .qr_logins
        .scan(
            &code,
            Scanner {
                user_id: auth.user_id.clone(),
                display_name,
                session_id: auth.session_id.clone(),
            },
            now,
        )
        .map_err(qr_error)?;
    Ok(Json(QrLoginScanInfo {
        status: view.status,
        client_kind: view.requester.kind,
        device_name: view.requester.device_name,
        ip: view.requester.ip,
        user_agent: view.requester.user_agent,
        created_at: rfc3339(view.created_at),
        expires_at: rfc3339(view.expires_at),
    }))
}

/// 手机端确认登录。
pub async fn confirm(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<QrLoginCodeRequest>,
) -> ServerResult<Json<serde_json::Value>> {
    let code = mobile_code(&state, &auth, &payload)?;
    let now = Utc::now();
    // 扫码后权限可能被收回，确认时再查一次。
    if let Ok(kind) = state.qr_logins.peek_kind(&code, now) {
        ensure_kind_allowed(&auth, kind)?;
    }
    state
        .qr_logins
        .confirm(&code, &auth.user_id, now)
        .map_err(qr_error)?;
    Ok(Json(json!({ "status": QrLoginStatus::Confirmed })))
}

/// 手机端取消登录。
pub async fn reject(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(payload): Json<QrLoginCodeRequest>,
) -> ServerResult<Json<serde_json::Value>> {
    let code = mobile_code(&state, &auth, &payload)?;
    state
        .qr_logins
        .reject(&code, &auth.user_id, Utc::now())
        .map_err(qr_error)?;
    Ok(Json(json!({ "status": QrLoginStatus::Cancelled })))
}
