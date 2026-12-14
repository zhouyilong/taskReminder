//! v3.2.14 阅读成长：本人读者自动创建、代管读者、书 / 计划 / 记录增改删与版本号、非管理人 404、
//! 共同管理邀请、为有账号的人制定计划、记录的修改权限、封面上传与鉴权、退出与移除、删账号转移、清理与后台统计。

use axum::body::Body;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use task_reminder_core::console::AdminOverview;
use task_reminder_core::kinds::UserRole;
use task_reminder_core::protocol::{AdminCreateUserRequest, HealthResponse};
use task_reminder_core::reading::{
    ReaderSnapshot, ReadingInvite, ReadingLogPage, ReadingMutation, ReadingReader,
    ReadingReaderList, ReadingUploadedFile, ReadingUser, READING_FEATURE_CORE,
};

use super::*;

const BOUNDARY: &str = "reading-test-boundary";

struct Account {
    id: String,
    token: String,
}

async fn create_and_login(app: &axum::Router, admin: &str, username: &str) -> Account {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/users",
        Some(admin),
        Some(&AdminCreateUserRequest {
            username: username.to_string(),
            nickname: format!("{username}昵称"),
            role: UserRole::User,
            password: "ReadPass123!".to_string(),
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
    login(app, username, "ReadPass123!").await
}

async fn login(app: &axum::Router, username: &str, password: &str) -> Account {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: username.to_string(),
            password: password.to_string(),
            device_id: format!("dev-{username}"),
            device_name: "测试".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let token: AuthTokenResponse = parse_json(&bytes);
    Account {
        id: token.user.id.clone(),
        token: token.access_token,
    }
}

async fn call(
    app: &axum::Router,
    method: Method,
    path: &str,
    who: &Account,
    body: Option<Value>,
) -> (StatusCode, Vec<u8>) {
    send_json(
        app,
        method,
        &format!("/api/v1/reading{path}"),
        Some(&who.token),
        body.as_ref(),
    )
    .await
}

async fn ok<T: serde::de::DeserializeOwned>(
    app: &axum::Router,
    method: Method,
    path: &str,
    who: &Account,
    body: Option<Value>,
) -> T {
    let (st, bytes) = call(app, method, path, who, body).await;
    assert!(
        st.is_success(),
        "{path}: {st} {}",
        String::from_utf8_lossy(&bytes)
    );
    parse_json(&bytes)
}

async fn status(
    app: &axum::Router,
    method: Method,
    path: &str,
    who: &Account,
    body: Option<Value>,
) -> StatusCode {
    call(app, method, path, who, body).await.0
}

async fn snap(app: &axum::Router, reader: &str, who: &Account) -> ReaderSnapshot {
    ok(
        app,
        Method::GET,
        &format!("/readers/{reader}/snapshot"),
        who,
        None,
    )
    .await
}

fn webp(extra: usize) -> Vec<u8> {
    let mut bytes = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
    bytes.extend((0..extra).map(|i| (i % 251) as u8));
    bytes
}

fn sha_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn upload(
    app: &axum::Router,
    who: &Account,
    bytes: &[u8],
    sha: &str,
) -> (StatusCode, Vec<u8>) {
    let mut body = Vec::new();
    body.extend(
        format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"sha256\"\r\n\r\n{sha}\r\n")
            .bytes(),
    );
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"c.webp\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").bytes());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/reading/files")
        .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from(body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, bytes)
}

fn uid(n: u32) -> String {
    format!("00000000-0000-4000-9000-{n:012}")
}

fn today() -> String {
    chrono::Utc::now()
        .with_timezone(&chrono_tz::Asia::Shanghai)
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

#[tokio::test]
async fn reading_readers_plans_logs_and_sharing_flow() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp {
        app, pool, config, ..
    }) = setup_test_app().await
    else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let (_, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .reading_features
        .iter()
        .any(|f| f == READING_FEATURE_CORE));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let alice = create_and_login(&app, &admin.token, "readalice").await;
    let bob = create_and_login(&app, &admin.token, "readbob").await;
    let carol = create_and_login(&app, &admin.token, "readcarol").await;

    // ---------- 本人读者：自动创建且唯一 ----------
    let list: ReadingReaderList = ok(&app, Method::GET, "/readers", &alice, None).await;
    assert_eq!(list.readers.len(), 1);
    let me = list.readers[0].clone();
    assert_eq!((me.kind.as_str(), me.my_role.as_str()), ("self", "owner"));
    assert_eq!(me.self_user_id.as_deref(), Some(alice.id.as_str()));
    assert_eq!(me.name, "readalice昵称");
    let again: ReadingReaderList = ok(&app, Method::GET, "/readers", &alice, None).await;
    assert_eq!(again.readers.len(), 1);
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/readers/{}", me.id),
            &alice,
            None
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // ---------- 代管读者 ----------
    let kid_id = uid(1);
    let kid: ReadingReader = ok(
        &app,
        Method::POST,
        "/readers",
        &alice,
        Some(json!({ "id": kid_id, "name": " 朵朵 ", "color": "rose", "birthYear": 2018 })),
    )
    .await;
    assert_eq!(
        (kid.kind.as_str(), kid.name.as_str(), kid.color.as_str()),
        ("managed", "朵朵", "rose")
    );
    // 幂等：同一 ID 再提交返回已有读者。
    let (st, _) = call(
        &app,
        Method::POST,
        "/readers",
        &alice,
        Some(json!({ "id": kid_id, "name": "朵朵" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        status(
            &app,
            Method::POST,
            "/readers",
            &alice,
            Some(json!({ "id": uid(2), "name": "x", "birthYear": 1800 }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    // 非管理人一律 404。
    assert_eq!(
        status(
            &app,
            Method::GET,
            &format!("/readers/{kid_id}/snapshot"),
            &bob,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/readers/{kid_id}/books"),
            &bob,
            Some(json!({ "id": uid(9), "title": "x" }))
        )
        .await,
        StatusCode::NOT_FOUND
    );

    // ---------- 书、计划、记录 ----------
    let book_id = uid(10);
    let m: ReadingMutation = ok(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/books"),
        &alice,
        Some(json!({ "id": book_id, "title": "小王子", "author": "圣埃克苏佩里", "totalPages": 120, "category": "children" })),
    )
    .await;
    let v1 = m.version;
    let (st, bytes) = call(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/books"),
        &alice,
        Some(json!({ "id": book_id, "title": "小王子" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "重复提交不再新建");
    assert_eq!(parse_json::<ReadingMutation>(&bytes).version, v1);
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/books"),
        &alice,
        Some(json!({ "id": uid(11), "title": "窗边的小豆豆", "status": "finished" })),
    )
    .await;
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/readers/{kid_id}/books"),
            &alice,
            Some(json!({ "id": uid(12), "title": "x", "category": "comic" }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    let plan_id = uid(20);
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/plans"),
        &alice,
        Some(json!({
            "id": plan_id, "title": "12 月阅读计划", "period": "month",
            "startDate": "2026-12-01", "endDate": "2026-12-31", "dailyMinutes": 20,
            "books": [{ "bookId": book_id, "due": "2026-12-15" }, { "bookId": book_id }]
        })),
    )
    .await;
    assert_eq!(
        status(&app, Method::POST, &format!("/readers/{kid_id}/plans"), &alice, Some(json!({
            "id": uid(21), "title": "x", "period": "week", "startDate": "2026-12-07", "endDate": "2026-12-13",
            "books": [{ "bookId": uid(99) }]
        }))).await,
        StatusCode::BAD_REQUEST,
        "书目必须在书架上"
    );
    assert_eq!(
        status(&app, Method::POST, &format!("/readers/{kid_id}/plans"), &alice, Some(json!({
            "id": uid(22), "title": "x", "period": "week", "startDate": "2026-12-07", "endDate": "2026-12-01"
        }))).await,
        StatusCode::BAD_REQUEST
    );

    let today = today();
    let log_id = uid(30);
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/logs"),
        &alice,
        Some(json!({ "id": log_id, "bookId": book_id, "readOn": today, "minutes": 25, "pageTo": 30, "together": true, "note": "喜欢狐狸" })),
    )
    .await;
    assert_eq!(
        status(&app, Method::POST, &format!("/readers/{kid_id}/logs"), &alice, Some(json!({ "id": uid(31), "bookId": book_id, "readOn": today, "minutes": 10, "pageTo": 121 }))).await,
        StatusCode::BAD_REQUEST,
        "页码不能超过总页数"
    );
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/readers/{kid_id}/logs"),
            &alice,
            Some(json!({ "id": uid(32), "readOn": "2020-01-01", "minutes": 10 }))
        )
        .await,
        StatusCode::BAD_REQUEST,
        "最多补记 30 天"
    );
    let s = snap(&app, &kid_id, &alice).await;
    assert_eq!(s.books.len(), 2);
    let little_prince = s.books.iter().find(|b| b.id == book_id).unwrap();
    assert_eq!(little_prince.status, "reading", "第一次记录后自动改为在读");
    assert_eq!(little_prince.started_on.as_deref(), Some(today.as_str()));
    assert!(s
        .books
        .iter()
        .any(|b| b.status == "finished" && b.finished_on.is_some()));
    assert_eq!(s.plans.len(), 1);
    assert_eq!(s.plans[0].books.len(), 1, "重复的书目去重");
    assert_eq!(s.plans[0].books[0].due.as_deref(), Some("2026-12-15"));
    assert_eq!(s.plans[0].created_by_name, "readalice昵称");
    assert_eq!(s.logs.len(), 1);
    assert_eq!(s.logs[0].book_title, "小王子");
    assert!(s.logs[0].together);
    assert_eq!(s.logs[0].recorded_by_name, "readalice昵称");
    assert!(s.reader.version > v1);
    assert_eq!(s.reader.last_read_on.as_deref(), Some(today.as_str()));
    assert!(s.activities.iter().any(|a| a
        .summary
        .contains("记录了阅读《小王子》25 分钟（亲子共读）")));

    // 读完：记录时勾选“读完了这本书”。
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/logs"),
        &alice,
        Some(json!({ "id": uid(33), "bookId": book_id, "readOn": today, "minutes": 30, "finishBook": true })),
    )
    .await;
    let s = snap(&app, &kid_id, &alice).await;
    let little_prince = s.books.iter().find(|b| b.id == book_id).unwrap();
    assert_eq!(little_prince.status, "finished");
    assert_eq!(little_prince.finished_on.as_deref(), Some(today.as_str()));
    assert!(s.activities[0].summary.ends_with("，读完了《小王子》"));

    // v3.2.15：经桌面端本地接口写入（X-Client-Source: local-api）时，动态里标注“经本地 AI”。
    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/v1/reading/readers/{kid_id}/logs"))
        .header(header::AUTHORIZATION, format!("Bearer {}", alice.token))
        .header(header::CONTENT_TYPE, "application/json")
        .header("X-Client-Source", "local-api")
        .body(Body::from(
            json!({ "id": uid(34), "readOn": today, "minutes": 5 }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let s = snap(&app, &kid_id, &alice).await;
    assert!(
        s.activities[0]
            .summary
            .ends_with("记录了自由阅读 5 分钟 · 经本地 AI"),
        "{}",
        s.activities[0].summary
    );
    assert!(!s.activities[1].summary.contains("经本地 AI"));
    ok::<ReadingMutation>(
        &app,
        Method::DELETE,
        &format!("/readers/{kid_id}/logs/{}", uid(34)),
        &alice,
        None,
    )
    .await;

    // 修改：只改提交的字段；null 清除评分。
    ok::<ReadingMutation>(
        &app,
        Method::PATCH,
        &format!("/readers/{kid_id}/books/{book_id}"),
        &alice,
        Some(json!({ "rating": 5, "review": "很好看" })),
    )
    .await;
    ok::<ReadingMutation>(
        &app,
        Method::PATCH,
        &format!("/readers/{kid_id}/plans/{plan_id}"),
        &alice,
        Some(json!({ "dailyMinutes": null, "weeklyDays": 5, "title": "十二月书单" })),
    )
    .await;
    ok::<ReadingMutation>(
        &app,
        Method::PATCH,
        &format!("/readers/{kid_id}/logs/{log_id}"),
        &alice,
        Some(json!({ "minutes": 40, "pageTo": null })),
    )
    .await;
    let s = snap(&app, &kid_id, &alice).await;
    let little_prince = s.books.iter().find(|b| b.id == book_id).unwrap();
    assert_eq!(
        (
            little_prince.rating,
            little_prince.review.as_str(),
            little_prince.total_pages
        ),
        (Some(5), "很好看", Some(120))
    );
    assert_eq!(
        (
            s.plans[0].title.as_str(),
            s.plans[0].daily_minutes,
            s.plans[0].weekly_days
        ),
        ("十二月书单", None, Some(5))
    );
    assert_eq!(s.plans[0].books.len(), 1, "没提交书目时保留原书目");
    let log = s.logs.iter().find(|l| l.id == log_id).unwrap();
    assert_eq!(
        (log.minutes, log.page_to, log.note.as_str()),
        (40, None, "喜欢狐狸")
    );

    // 按年份取记录。
    let year: i32 = today[..4].parse().unwrap();
    let page: ReadingLogPage = ok(
        &app,
        Method::GET,
        &format!("/readers/{kid_id}/logs?year={year}"),
        &alice,
        None,
    )
    .await;
    assert_eq!(page.logs.len(), 2);

    // ---------- 共同管理：alice 邀请 bob ----------
    let hits: Vec<ReadingUser> = ok(
        &app,
        Method::GET,
        &format!("/users?q=readbob&readerId={kid_id}"),
        &alice,
        None,
    )
    .await;
    assert_eq!(hits.len(), 1);
    assert!(!hits[0].manager && !hits[0].invited);
    let invites: Vec<ReadingInvite> = ok(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/invites"),
        &alice,
        Some(json!({ "userIds": [bob.id, alice.id] })),
    )
    .await;
    assert_eq!(invites.len(), 1);
    assert_eq!(
        (invites[0].kind.as_str(), invites[0].reader_name.as_str()),
        ("manage", "朵朵")
    );
    let bob_list: ReadingReaderList = ok(&app, Method::GET, "/readers", &bob, None).await;
    assert_eq!(bob_list.invites.len(), 1);
    assert_eq!(bob_list.invites[0].from_name, "readalice昵称");
    // 只有被邀请人能同意。
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/invites/{}/accept", invites[0].id),
            &carol,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );
    let joined: ReadingReader = ok(
        &app,
        Method::POST,
        &format!("/invites/{}/accept", invites[0].id),
        &bob,
        None,
    )
    .await;
    assert_eq!(
        (joined.id.as_str(), joined.my_role.as_str()),
        (kid_id.as_str(), "manager")
    );
    let s = snap(&app, &kid_id, &bob).await;
    assert_eq!(s.managers.len(), 2);
    assert_eq!(s.managers[0].role, "owner");
    // 共同管理人可以记录，但不能改名、邀请或删除读者。
    let bob_log = uid(34);
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{kid_id}/logs"),
        &bob,
        Some(json!({ "id": bob_log, "readOn": today, "minutes": 15 })),
    )
    .await;
    assert_eq!(
        status(
            &app,
            Method::PATCH,
            &format!("/readers/{kid_id}"),
            &bob,
            Some(json!({ "name": "x" }))
        )
        .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/readers/{kid_id}"),
            &bob,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    // 记录只有记录人或所有人能改删。
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/readers/{kid_id}/logs/{log_id}"),
            &bob,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    ok::<ReadingMutation>(
        &app,
        Method::DELETE,
        &format!("/readers/{kid_id}/logs/{bob_log}"),
        &alice,
        None,
    )
    .await;
    let s = snap(&app, &kid_id, &alice).await;
    assert!(s
        .activities
        .iter()
        .any(|a| a.actor_name == "readbob昵称" && a.summary == "记录了自由阅读 15 分钟"));

    // ---------- 为有账号的人制定计划：bob → carol ----------
    let request: ReadingInvite = ok(
        &app,
        Method::POST,
        "/plan-requests",
        &bob,
        Some(json!({ "userId": carol.id })),
    )
    .await;
    assert_eq!(
        (request.kind.as_str(), request.to_user_id.as_str()),
        ("plan_for", carol.id.as_str())
    );
    let (st, bytes) = call(
        &app,
        Method::POST,
        "/plan-requests",
        &bob,
        Some(json!({ "userId": carol.id })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "重复请求返回原请求");
    assert_eq!(parse_json::<ReadingInvite>(&bytes).id, request.id);
    let bob_list: ReadingReaderList = ok(&app, Method::GET, "/readers", &bob, None).await;
    assert_eq!(bob_list.sent.len(), 1);
    let hits: Vec<ReadingUser> = ok(&app, Method::GET, "/users?q=readcarol", &bob, None).await;
    assert!(hits[0].invited);
    let carol_list: ReadingReaderList = ok(&app, Method::GET, "/readers", &carol, None).await;
    assert_eq!(carol_list.invites.len(), 1);
    let carol_reader = carol_list.readers[0].id.clone();
    assert_eq!(carol_list.invites[0].reader_id, carol_reader);
    // 发起人不能自己同意。
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/invites/{}/accept", request.id),
            &bob,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );
    let accepted: ReadingReader = ok(
        &app,
        Method::POST,
        &format!("/invites/{}/accept", request.id),
        &carol,
        None,
    )
    .await;
    assert_eq!(accepted.my_role, "owner");
    let bob_list: ReadingReaderList = ok(&app, Method::GET, "/readers", &bob, None).await;
    assert_eq!(bob_list.readers.len(), 3, "我、朵朵、carol");
    assert!(bob_list.sent.is_empty());
    assert!(bob_list
        .readers
        .iter()
        .any(|r| r.id == carol_reader && r.my_role == "manager"));
    ok::<ReadingMutation>(
        &app,
        Method::POST,
        &format!("/readers/{carol_reader}/plans"),
        &bob,
        Some(json!({ "id": uid(40), "title": "给 carol 的周计划", "period": "week", "startDate": "2026-12-07", "endDate": "2026-12-13", "dailyMinutes": 30 })),
    )
    .await;
    let s = snap(&app, &carol_reader, &carol).await;
    assert_eq!(s.plans[0].created_by_name, "readbob昵称");
    assert!(s
        .activities
        .iter()
        .any(|a| a.summary == "同意了 readbob昵称 为自己制定读书计划"));
    assert_eq!(
        status(
            &app,
            Method::POST,
            "/plan-requests",
            &bob,
            Some(json!({ "userId": carol.id }))
        )
        .await,
        StatusCode::CONFLICT,
        "已在为对方制定计划"
    );
    // carol 移除 bob。
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/readers/{carol_reader}/managers/{}", bob.id),
            &carol,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        status(
            &app,
            Method::GET,
            &format!("/readers/{carol_reader}/snapshot"),
            &bob,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );

    // 拒绝与撤回。
    let request: ReadingInvite = ok(
        &app,
        Method::POST,
        "/plan-requests",
        &alice,
        Some(json!({ "userId": carol.id })),
    )
    .await;
    assert_eq!(
        status(
            &app,
            Method::POST,
            &format!("/invites/{}/decline", request.id),
            &carol,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let request: ReadingInvite = ok(
        &app,
        Method::POST,
        "/plan-requests",
        &alice,
        Some(json!({ "userId": carol.id })),
    )
    .await;
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/invites/{}", request.id),
            &carol,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/invites/{}", request.id),
            &alice,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let carol_list: ReadingReaderList = ok(&app, Method::GET, "/readers", &carol, None).await;
    assert!(carol_list.invites.is_empty());

    // ---------- 封面 ----------
    let big = webp(4000);
    let thumb = webp(300);
    for bytes in [&big, &thumb] {
        let (st, body) = upload(&app, &alice, bytes, &sha_hex(bytes)).await;
        assert_eq!(
            st,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&body)
        );
    }
    let (st, body) = upload(&app, &alice, &big, &sha_hex(&big)).await;
    assert_eq!(st, StatusCode::OK);
    assert!(parse_json::<ReadingUploadedFile>(&body).deduplicated);
    let (st, _) = upload(
        &app,
        &alice,
        b"not an image at all",
        &sha_hex(b"not an image at all"),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let found: ReadingUploadedFile = ok(
        &app,
        Method::POST,
        "/files/lookup",
        &alice,
        Some(json!({ "sha256": sha_hex(&big), "size": big.len() })),
    )
    .await;
    assert!(found.deduplicated);
    ok::<ReadingMutation>(
        &app,
        Method::PATCH,
        &format!("/readers/{kid_id}/books/{book_id}"),
        &alice,
        Some(json!({ "cover": { "sha256": sha_hex(&big), "thumb": sha_hex(&thumb) } })),
    )
    .await;
    let s = snap(&app, &kid_id, &bob).await;
    assert_eq!(
        s.books
            .iter()
            .find(|b| b.id == book_id)
            .unwrap()
            .cover
            .as_ref()
            .unwrap()
            .thumb,
        sha_hex(&thumb)
    );
    let (st, bytes) = call(
        &app,
        Method::GET,
        &format!("/readers/{kid_id}/files/{}", sha_hex(&thumb)),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bytes, thumb);
    assert_eq!(
        status(
            &app,
            Method::GET,
            &format!("/readers/{kid_id}/files/{}", sha_hex(&thumb)),
            &carol,
            None
        )
        .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        status(
            &app,
            Method::GET,
            &format!("/readers/{}/files/{}", me.id, sha_hex(&thumb)),
            &alice,
            None
        )
        .await,
        StatusCode::NOT_FOUND,
        "只能经引用它的读者下载"
    );
    // 未引用的封面过 24 小时清理；被引用的保留。
    let orphan = webp(77);
    upload(&app, &alice, &orphan, &sha_hex(&orphan)).await;
    sqlx::query(
        "UPDATE reading_files SET last_uploaded_at = DATE_SUB(last_uploaded_at, INTERVAL 2 DAY)",
    )
    .execute(&pool)
    .await
    .unwrap();
    task_reminder_server::routes::reading::run_cleanup(&pool, &config)
        .await
        .unwrap();
    let left: Vec<String> = sqlx::query_scalar("SELECT sha256 FROM reading_files ORDER BY sha256")
        .fetch_all(&pool)
        .await
        .unwrap();
    let mut expected = vec![sha_hex(&big), sha_hex(&thumb)];
    expected.sort();
    assert_eq!(left, expected);

    // ---------- 后台统计 ----------
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/overview",
        Some(&admin.token),
        None,
    )
    .await;
    let overview: AdminOverview = parse_json(&bytes);
    let stats = overview.reading.expect("开启阅读成长时返回统计");
    assert_eq!(stats.managed_readers, 1);
    assert_eq!(stats.plans, 2);
    assert_eq!(stats.cover_files, 2);

    // ---------- 删账号：代管读者转给共同管理人 ----------
    let (st, _) = send_json::<()>(
        &app,
        Method::DELETE,
        &format!("/api/v1/admin/users/{}", alice.id),
        Some(&admin.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let s = snap(&app, &kid_id, &bob).await;
    assert_eq!(s.reader.my_role, "owner");
    assert_eq!(s.managers.len(), 1);
    let gone: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM reading_readers WHERE self_user_id = ?")
            .bind(&alice.id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(gone, 0, "本人读者随账号删除");

    // bob 删除代管读者后，书与记录一并删除。
    assert_eq!(
        status(
            &app,
            Method::DELETE,
            &format!("/readers/{kid_id}"),
            &bob,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    let books: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reading_books WHERE reader_id = ?")
        .bind(&kid_id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(books, 0);
}
