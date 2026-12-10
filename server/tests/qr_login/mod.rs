//! v3.2.7 扫码登录：发起方创建会话 → 手机扫码 → 确认 → 发起方轮询取令牌；后台权限、取消与一次性。

use axum::http::{Method, StatusCode};
use serde_json::Value;
use task_reminder_core::console::AuditLogEntry;
use task_reminder_core::console::PagedResponse;
use task_reminder_core::kinds::UserRole;
use task_reminder_core::protocol::{
    AdminCreateUserRequest, AuthTokenResponse, HealthResponse, LoginRequest, UserInfo,
};
use task_reminder_core::qr_login::{
    QrLoginCancelRequest, QrLoginClientKind, QrLoginCodeRequest, QrLoginCreateRequest,
    QrLoginCreateResponse, QrLoginPollRequest, QrLoginPollResponse, QrLoginScanInfo, QrLoginStatus,
    AUTH_FEATURE_QR_LOGIN,
};

use super::{parse_json, send_json, setup_test_app, TestApp, TEST_DATABASE};

async fn login(
    app: &axum::Router,
    username: &str,
    password: &str,
    device: &str,
) -> AuthTokenResponse {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_id: device.to_string(),
            device_name: "手机".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json(&bytes)
}

async fn create(app: &axum::Router, device_id: &str) -> QrLoginCreateResponse {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/qr/sessions",
        None,
        Some(&QrLoginCreateRequest {
            device_id: device_id.to_string(),
            device_name: "办公室电脑 (Windows)".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json(&bytes)
}

async fn poll(
    app: &axum::Router,
    created: &QrLoginCreateResponse,
    known: Option<QrLoginStatus>,
) -> (StatusCode, Vec<u8>) {
    send_json(
        app,
        Method::POST,
        "/api/v1/auth/qr/poll",
        None,
        Some(&QrLoginPollRequest {
            session_id: created.session_id.clone(),
            poll_token: created.poll_token.clone(),
            known_status: known,
            wait_seconds: Some(1),
        }),
    )
    .await
}

async fn poll_ok(
    app: &axum::Router,
    created: &QrLoginCreateResponse,
    known: Option<QrLoginStatus>,
) -> QrLoginPollResponse {
    let (st, bytes) = poll(app, created, known).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json(&bytes)
}

async fn mobile(
    app: &axum::Router,
    action: &str,
    token: &str,
    code: &str,
) -> (StatusCode, Vec<u8>) {
    send_json(
        app,
        Method::POST,
        &format!("/api/v1/auth/qr/{action}"),
        Some(token),
        Some(&QrLoginCodeRequest {
            code: code.to_string(),
        }),
    )
    .await
}

#[tokio::test]
async fn qr_login_desktop_and_console_flow() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };

    let (_, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .auth_features
        .iter()
        .any(|f| f == AUTH_FEATURE_QR_LOGIN));

    let admin = login(&app, "admin", "AdminPass123!", "phone-admin").await;
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/users",
        Some(&admin.access_token),
        Some(&AdminCreateUserRequest {
            username: "qruser".to_string(),
            nickname: "扫码用户".to_string(),
            role: UserRole::User,
            password: "QrUserPass123!".to_string(),
            must_change_password: false,
            role_key: None,
        }),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let phone = login(&app, "qruser", "QrUserPass123!", "phone-qruser").await;

    // ---------- 桌面端 ----------
    let created = create(&app, "desktop-qr-1").await;
    assert!(created
        .qr_content
        .starts_with("taskreminder://qr-login?v=1&code="));
    assert!(created.qr_content.ends_with(&created.code));
    assert_eq!(
        poll_ok(&app, &created, None).await.status,
        QrLoginStatus::Pending
    );
    // 长轮询超时仍是等待扫码
    assert_eq!(
        poll_ok(&app, &created, Some(QrLoginStatus::Pending))
            .await
            .status,
        QrLoginStatus::Pending
    );

    // 没扫码不能确认；二维码内容与单独的随机码都能识别
    let (st, _) = mobile(&app, "confirm", &phone.access_token, &created.code).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, bytes) = mobile(&app, "scan", &phone.access_token, &created.qr_content).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let info: QrLoginScanInfo = parse_json(&bytes);
    assert_eq!(info.client_kind, QrLoginClientKind::Desktop);
    assert_eq!(info.device_name, "办公室电脑 (Windows)");

    // 其他账号不能抢扫、抢确认
    let (st, _) = mobile(&app, "scan", &admin.access_token, &created.code).await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = mobile(&app, "confirm", &admin.access_token, &created.code).await;
    assert_eq!(st, StatusCode::CONFLICT);

    let view = poll_ok(&app, &created, Some(QrLoginStatus::Pending)).await;
    assert_eq!(view.status, QrLoginStatus::Scanned);
    assert_eq!(view.scanner_name.as_deref(), Some("扫码用户"));
    assert!(view.auth.is_none());

    let (st, _) = mobile(&app, "confirm", &phone.access_token, &created.code).await;
    assert_eq!(st, StatusCode::OK);
    let view = poll_ok(&app, &created, Some(QrLoginStatus::Scanned)).await;
    assert_eq!(view.status, QrLoginStatus::Confirmed);
    let auth = view.auth.expect("确认后应返回令牌");
    assert_eq!(auth.user.username, "qruser");
    // 令牌可用
    let (st, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/auth/me",
        Some(&auth.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json::<UserInfo>(&bytes).username, "qruser");
    // 只发一次
    assert_eq!(
        poll_ok(&app, &created, None).await.status,
        QrLoginStatus::Expired
    );
    let (st, _) = mobile(&app, "scan", &phone.access_token, &created.code).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 令牌不符看不到任何信息
    let other = create(&app, "desktop-qr-2").await;
    let forged = QrLoginCreateResponse {
        poll_token: other.code.clone(),
        ..other.clone()
    };
    assert_eq!(
        poll_ok(&app, &forged, None).await.status,
        QrLoginStatus::Expired
    );

    // ---------- 手机端取消 / 发起方放弃 ----------
    let (st, _) = mobile(&app, "scan", &phone.access_token, &other.code).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = mobile(&app, "reject", &phone.access_token, &other.code).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        poll_ok(&app, &other, Some(QrLoginStatus::Scanned))
            .await
            .status,
        QrLoginStatus::Cancelled
    );

    let third = create(&app, "desktop-qr-3").await;
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/qr/cancel",
        None,
        Some(&QrLoginCancelRequest {
            session_id: third.session_id.clone(),
            poll_token: third.poll_token.clone(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json::<Value>(&bytes)["cancelled"], true);
    let (st, _) = mobile(&app, "scan", &phone.access_token, &third.code).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 不是登录二维码
    let (st, _) = mobile(&app, "scan", &phone.access_token, "https://example.com").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    // 未登录的手机不能扫码
    let fourth = create(&app, "desktop-qr-4").await;
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/qr/scan",
        None,
        Some(&QrLoginCodeRequest {
            code: fourth.code.clone(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // ---------- 后台：要求后台访问权限 ----------
    let console = create(&app, "web-console-qr-1").await;
    let (st, bytes) = mobile(&app, "scan", &phone.access_token, &console.code).await;
    assert_eq!(
        st,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    // 被拒后仍可由有权限的账号扫码
    let (st, bytes) = mobile(&app, "scan", &admin.access_token, &console.code).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        parse_json::<QrLoginScanInfo>(&bytes).client_kind,
        QrLoginClientKind::Console
    );
    let (st, _) = mobile(&app, "confirm", &admin.access_token, &console.code).await;
    assert_eq!(st, StatusCode::OK);
    let view = poll_ok(&app, &console, Some(QrLoginStatus::Scanned)).await;
    assert_eq!(view.status, QrLoginStatus::Confirmed);
    assert_eq!(view.auth.unwrap().user.username, "admin");

    // 审计：后台扫码登录与桌面端扫码登录
    let (st, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/audit-logs?page=1&pageSize=50",
        Some(&admin.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let logs: PagedResponse<AuditLogEntry> = parse_json(&bytes);
    assert!(logs
        .items
        .iter()
        .any(|log| log.action == "auth.qr_login" && log.actor_username == "qruser"));
    assert!(logs.items.iter().any(|log| {
        log.action == "auth.console_login"
            && log.summary.as_ref().is_some_and(|s| s["method"] == "qr")
    }));
}
