//! v3.2.3：刷新令牌轮换后，上一枚令牌在新令牌被使用前的宽限期内仍可换取一次。

use axum::http::{Method, StatusCode};
use task_reminder_core::protocol::{
    AuthTokenResponse, LoginRequest, LogoutRequest, RefreshRequest,
};

use super::{parse_json, send_json, setup_test_app, test_router, TestApp, TEST_DATABASE};

async fn login(app: &axum::Router, device_id: &str) -> AuthTokenResponse {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: "admin".to_string(),
            password: "AdminPass123!".to_string(),
            device_id: device_id.to_string(),
            device_name: "Grace PC".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    parse_json(&bytes)
}

async fn refresh(app: &axum::Router, token: &str) -> (StatusCode, Option<AuthTokenResponse>) {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/refresh",
        None,
        Some(&RefreshRequest {
            refresh_token: token.to_string(),
        }),
    )
    .await;
    let body = (st == StatusCode::OK).then(|| parse_json(&bytes));
    (st, body)
}

#[tokio::test]
async fn previous_refresh_token_is_accepted_until_new_one_is_used() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let auth = login(&app, "dev-grace-1").await;
    let original = auth.refresh_token.clone();

    // 第一次轮换：响应“丢失”，客户端仍拿着旧令牌。
    let (st, first) = refresh(&app, &original).await;
    assert_eq!(st, StatusCode::OK);
    let lost = first.unwrap().refresh_token;

    // 旧令牌在宽限期内仍可换取，拿到的新令牌可以继续用。
    let (st, second) = refresh(&app, &original).await;
    assert_eq!(st, StatusCode::OK);
    let current = second.unwrap().refresh_token;
    assert_ne!(current, lost);
    assert_ne!(current, original);
    // 被替换掉、从未送达的那一枚不再可用。
    assert_eq!(refresh(&app, &lost).await.0, StatusCode::UNAUTHORIZED);

    // 用过新令牌后，最初那一枚失效。
    let (st, third) = refresh(&app, &current).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(refresh(&app, &original).await.0, StatusCode::UNAUTHORIZED);

    // 会话注销后，宽限期内的上一枚与当前令牌一律拒绝。
    let latest = third.unwrap();
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/logout",
        Some(&latest.access_token),
        Some(&LogoutRequest {
            refresh_token: Some(latest.refresh_token.clone()),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(refresh(&app, &current).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        refresh(&app, &latest.refresh_token).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn previous_refresh_token_rejected_after_grace_or_when_disabled() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp {
        app, pool, config, ..
    }) = setup_test_app().await
    else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };

    // 超过宽限期：把轮换时间改到 25 小时前。
    let auth = login(&app, "dev-grace-2").await;
    let (st, _) = refresh(&app, &auth.refresh_token).await;
    assert_eq!(st, StatusCode::OK);
    sqlx::query(
        "UPDATE user_sessions SET rotated_at = DATE_SUB(UTC_TIMESTAMP(3), INTERVAL 25 HOUR)
         WHERE device_id = 'dev-grace-2'",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        refresh(&app, &auth.refresh_token).await.0,
        StatusCode::UNAUTHORIZED
    );

    // 宽限期为 0：与旧版一致，轮换后旧令牌立即失效。
    let mut strict = config.clone();
    strict.refresh_token_reuse_grace_hours = 0;
    let strict_app = test_router(pool.clone(), strict);
    let auth = login(&strict_app, "dev-grace-3").await;
    let (st, _) = refresh(&strict_app, &auth.refresh_token).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        refresh(&strict_app, &auth.refresh_token).await.0,
        StatusCode::UNAUTHORIZED
    );
}
