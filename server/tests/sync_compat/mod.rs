//! v3.2.0 同步新增列的跨版本兼容：旧客户端推送 / 合并时缺省的列保留现值，显式 null 才清空；
//! 后台编辑不丢参数；健康接口声明 `syncFeatures`；不合格的 JSON 被拒绝。

use serde_json::{json, Value};
use task_reminder_core::presence::Presence;
use task_reminder_core::protocol::{
    SyncRecurringTaskRow, SYNC_FEATURE_RECURRING_REPEAT_OPTIONS, SYNC_FEATURE_TASK_REMINDER_OFFSETS,
};

use super::*;

const OFFSETS: &str = "[1440,60,0]";
const OPTIONS: &str = r#"{"month":3,"advanceDays":3}"#;

/// v3.1.x 客户端发出的待办行：没有 `reminderOffsets`。
fn legacy_task(id: &str, description: &str, updated_at: &str) -> Value {
    json!({
        "id": id, "description": description, "type": "ONE_TIME", "status": "PENDING",
        "createdAt": "2026-12-01T08:00:00", "completedAt": null,
        "reminderTime": "2026-12-08T17:00:00", "updatedAt": updated_at, "deletedAt": null,
        "stickyContent": "", "stickyPosX": 48.0, "stickyPosY": 76.0, "stickyIsOpen": false,
        "stickyWidth": 420.0, "stickyHeight": 300.0, "tags": "", "priority": 0,
        "dueAt": "2026-12-08T18:00:00", "stickyColor": "", "sortOrder": null,
        "project": "", "urgent": false
    })
}

/// v3.1.x 客户端发出的循环提醒行：没有 `repeatOptions`，模式对它来说是不认识的 `YEARLY`。
fn legacy_recurring(id: &str, description: &str, updated_at: &str) -> Value {
    json!({
        "id": id, "description": description, "type": "RECURRING", "status": "PENDING",
        "createdAt": "2026-12-01T08:00:00", "completedAt": null, "intervalMinutes": 1,
        "lastTriggered": null, "nextTrigger": "2027-03-15T09:00:00", "isPaused": false,
        "startTime": null, "endTime": null, "updatedAt": updated_at, "deletedAt": null,
        "repeatMode": "YEARLY", "scheduleTime": "09:00", "scheduleWeekday": null,
        "scheduleDay": 15, "cronExpression": null, "scheduleWeekdays": null, "tags": "",
        "endsOn": null, "remainingCount": null, "tempTrigger": null, "tempReplaces": null
    })
}

fn with_field(mut row: Value, key: &str, value: Value) -> Value {
    row.as_object_mut().unwrap().insert(key.to_string(), value);
    row
}

async fn push_raw(
    app: &axum::Router,
    token: &str,
    tasks: Vec<Value>,
    recurring: Vec<Value>,
) -> (StatusCode, Vec<u8>) {
    send_json(
        app,
        Method::POST,
        "/api/v1/sync/push",
        Some(token),
        Some(&json!({
            "deviceId": "dev-compat",
            "changes": { "tasks": tasks, "recurringTasks": recurring, "reminderRecords": [] }
        })),
    )
    .await
}

async fn pull_all(app: &axum::Router, token: &str) -> SyncChangeSet {
    let (st, bytes) = send_json::<()>(
        app,
        Method::GET,
        "/api/v1/sync/pull?since=0",
        Some(token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json::<SyncPullResponse>(&bytes).changes
}

fn task_of<'a>(changes: &'a SyncChangeSet, id: &str) -> &'a SyncTaskRow {
    changes
        .tasks
        .iter()
        .find(|t| t.id == id)
        .expect("应拉取到待办")
}

fn recurring_of<'a>(changes: &'a SyncChangeSet, id: &str) -> &'a SyncRecurringTaskRow {
    changes
        .recurring_tasks
        .iter()
        .find(|r| r.id == id)
        .expect("应拉取到循环提醒")
}

#[tokio::test]
async fn legacy_clients_never_erase_new_columns() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };

    // 健康接口声明新增的同步字段
    let (st, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .sync_features
        .contains(&SYNC_FEATURE_TASK_REMINDER_OFFSETS.to_string()));
    assert!(health
        .sync_features
        .contains(&SYNC_FEATURE_RECURRING_REPEAT_OPTIONS.to_string()));

    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: "admin".to_string(),
            password: "AdminPass123!".to_string(),
            device_id: "dev-compat".to_string(),
            device_name: "Compat".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let auth: AuthTokenResponse = parse_json(&bytes);
    let token = auth.access_token.as_str();

    // 1. 新客户端写入带新列的行
    let (st, bytes) = push_raw(
        &app,
        token,
        vec![
            with_field(
                legacy_task("t-1", "开会", "2026-12-05T09:00:00"),
                "reminderOffsets",
                json!(OFFSETS),
            ),
            with_field(
                legacy_task("t-2", "交报告", "2026-12-05T09:00:00"),
                "reminderOffsets",
                json!(OFFSETS),
            ),
        ],
        vec![with_field(
            legacy_recurring("r-1", "妈妈生日", "2026-12-05T09:00:00"),
            "repeatOptions",
            json!(OPTIONS),
        )],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let first: SyncPushResponse = parse_json(&bytes);
    assert_eq!(first.accepted, 3);

    // 2. 旧客户端推送同一时间戳、只缺新列的回声：判为内容相同，不算冲突
    let (st, bytes) = push_raw(
        &app,
        token,
        vec![legacy_task("t-1", "开会", "2026-12-05T09:00:00")],
        vec![legacy_recurring("r-1", "妈妈生日", "2026-12-05T09:00:00")],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let echo: SyncPushResponse = parse_json(&bytes);
    assert_eq!((echo.accepted, echo.rejected), (2, 0));
    assert_eq!(echo.server_seq, first.server_seq, "回声不应分配新序列号");

    // 3. 旧客户端修改描述（更新的时间戳）：描述生效，新列保留
    let (st, _) = push_raw(
        &app,
        token,
        vec![legacy_task(
            "t-1",
            "开会（改到 3 楼）",
            "2026-12-05T10:00:00",
        )],
        vec![legacy_recurring(
            "r-1",
            "妈妈生日（农历）",
            "2026-12-05T10:00:00",
        )],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pulled = pull_all(&app, token).await;
    let t1 = task_of(&pulled, "t-1");
    assert_eq!(t1.description, "开会（改到 3 楼）");
    assert_eq!(t1.reminder_offsets, Presence::Value(OFFSETS.to_string()));
    let r1 = recurring_of(&pulled, "r-1");
    assert_eq!(r1.description, "妈妈生日（农历）");
    assert_eq!(r1.repeat_options, Presence::Value(OPTIONS.to_string()));

    // 4. 显式 null 才清空
    let (st, _) = push_raw(
        &app,
        token,
        vec![with_field(
            legacy_task("t-2", "交报告", "2026-12-05T10:00:00"),
            "reminderOffsets",
            Value::Null,
        )],
        vec![],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pulled = pull_all(&app, token).await;
    assert_eq!(task_of(&pulled, "t-2").reminder_offsets, Presence::Null);

    // 5. 旧客户端模式切换合并（较新的行）同样保留新列
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/merge",
        Some(token),
        Some(&json!({
            "deviceId": "dev-compat-old",
            "changes": {
                "tasks": [legacy_task("t-1", "开会（合并）", "2026-12-05T11:00:00")],
                "recurringTasks": [legacy_recurring("r-1", "妈妈生日（合并）", "2026-12-05T11:00:00")],
                "reminderRecords": []
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let merged: SyncMergeResponse = parse_json(&bytes);
    assert_eq!(merged.summary.updated_on_server, 2);
    let pulled = pull_all(&app, token).await;
    assert_eq!(task_of(&pulled, "t-1").description, "开会（合并）");
    assert_eq!(
        task_of(&pulled, "t-1").reminder_offsets,
        Presence::Value(OFFSETS.to_string())
    );
    assert_eq!(
        recurring_of(&pulled, "r-1").repeat_options,
        Presence::Value(OPTIONS.to_string())
    );

    // 6. 后台编辑循环提醒（暂停）不丢附加参数
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}/recurring/r-1", auth.user.id),
        Some(token),
        Some(&json!({ "isPaused": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let edited: SyncRecurringTaskRow = parse_json(&bytes);
    assert!(edited.is_paused);
    assert_eq!(edited.repeat_options, Presence::Value(OPTIONS.to_string()));

    // 6.1 后台改截止时间：多次提醒的提醒点不再对应，改回单次提醒；只改描述则保留。
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}/tasks/t-1", auth.user.id),
        Some(token),
        Some(&json!({ "description": "开会（后台改名）" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let renamed: SyncTaskRow = parse_json(&bytes);
    assert_eq!(
        renamed.reminder_offsets,
        Presence::Value(OFFSETS.to_string())
    );
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}/tasks/t-1", auth.user.id),
        Some(token),
        Some(&json!({ "dueAt": "2026-12-20T18:00" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let moved: SyncTaskRow = parse_json(&bytes);
    assert_eq!(moved.reminder_offsets, Presence::Null);

    // 7. 不合格的 JSON 拒绝整个请求，库中数据不变
    for (tasks, recurring) in [
        (
            vec![with_field(
                legacy_task("t-3", "坏数据", "2026-12-05T12:00:00"),
                "reminderOffsets",
                json!("{\"a\":1}"),
            )],
            vec![],
        ),
        (
            vec![],
            vec![with_field(
                legacy_recurring("r-2", "坏数据", "2026-12-05T12:00:00"),
                "repeatOptions",
                json!("x".repeat(2000)),
            )],
        ),
    ] {
        let (st, _) = push_raw(&app, token, tasks, recurring).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
    let pulled = pull_all(&app, token).await;
    assert!(pulled.tasks.iter().all(|t| t.id != "t-3"));
    assert!(pulled.recurring_tasks.iter().all(|r| r.id != "r-2"));
}

/// v3.2.2 计时记录：推送、LWW、拉取与合并；旧格式变更集（没有 `timeSessions`）照常可用。
#[tokio::test]
async fn time_sessions_round_trip_through_push_pull_and_merge() {
    use task_reminder_core::kinds::TimeSessionKind;
    use task_reminder_core::protocol::{
        SyncMergeRequest, SyncMergeResponse, SyncTimeSessionRow, SYNC_FEATURE_TIME_SESSIONS,
    };

    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };

    let (st, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .sync_features
        .contains(&SYNC_FEATURE_TIME_SESSIONS.to_string()));

    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: "admin".to_string(),
            password: "AdminPass123!".to_string(),
            device_id: "dev-focus".to_string(),
            device_name: "Focus".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let auth: AuthTokenResponse = parse_json(&bytes);
    let token = auth.access_token.as_str();

    let session = |id: &str, duration: i64, updated_at: &str| SyncTimeSessionRow {
        id: id.to_string(),
        task_id: Some("t-1".to_string()),
        description: "写周报".to_string(),
        kind: TimeSessionKind::Pomodoro,
        started_at: "2026-12-07T09:00:00".to_string(),
        ended_at: "2026-12-07T09:25:00".to_string(),
        duration_seconds: duration,
        planned_seconds: Some(1500),
        completed: true,
        updated_at: Some(updated_at.to_string()),
        deleted_at: None,
    };

    // 1. 推送两条计时记录
    let push = SyncPushRequest {
        device_id: "dev-focus".to_string(),
        changes: SyncChangeSet {
            time_sessions: vec![
                session("s-1", 1500, "2026-12-07T09:25:00"),
                session("s-2", 600, "2026-12-07T09:25:00"),
            ],
            ..Default::default()
        },
    };
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/push",
        Some(token),
        Some(&push),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let pushed: SyncPushResponse = parse_json(&bytes);
    assert_eq!(pushed.accepted, 2);

    // 2. 较旧的版本被拒绝并返回服务端版本；较新的墓碑被接受
    let mut stale = session("s-1", 1, "2026-12-07T09:00:00");
    stale.updated_at = Some("2026-12-07T09:00:00".to_string());
    let mut deleted = session("s-2", 600, "2026-12-07T10:00:00");
    deleted.deleted_at = Some("2026-12-07T10:00:00".to_string());
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/push",
        Some(token),
        Some(&SyncPushRequest {
            device_id: "dev-focus".to_string(),
            changes: SyncChangeSet {
                time_sessions: vec![stale, deleted],
                ..Default::default()
            },
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let resp: SyncPushResponse = parse_json(&bytes);
    assert_eq!((resp.accepted, resp.rejected), (1, 1));
    assert_eq!(resp.server_wins.time_sessions[0].duration_seconds, 1500);

    // 3. 拉取得到最新版本
    let changes = pull_all(&app, token).await;
    let pulled: Vec<&SyncTimeSessionRow> = changes.time_sessions.iter().collect();
    assert_eq!(pulled.len(), 2);
    let s1 = pulled.iter().find(|s| s.id == "s-1").unwrap();
    assert_eq!(s1.kind, TimeSessionKind::Pomodoro);
    assert_eq!(s1.planned_seconds, Some(1500));
    assert!(pulled
        .iter()
        .any(|s| s.id == "s-2" && s.deleted_at.is_some()));

    // 4. 旧格式的推送（没有 timeSessions）不影响已有计时记录
    let (st, _) = push_raw(&app, token, vec![], vec![]).await;
    assert_eq!(st, StatusCode::OK);

    // 5. 合并接口返回仅服务端存在的计时记录，并接受新的
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/merge",
        Some(token),
        Some(&SyncMergeRequest {
            device_id: "dev-focus".to_string(),
            changes: SyncChangeSet {
                time_sessions: vec![session("s-3", 300, "2026-12-07T11:00:00")],
                ..Default::default()
            },
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let merged: SyncMergeResponse = parse_json(&bytes);
    assert_eq!(merged.summary.uploaded, 1);
    assert_eq!(merged.remote_changes.time_sessions.len(), 2);
    assert_eq!(pull_all(&app, token).await.time_sessions.len(), 3);
}

/// v3.2.5：记事标记（`isNote`）缺省时保留，显式 false / null 才改回待办；健康接口声明 `task.note`。
#[tokio::test]
async fn legacy_clients_keep_the_note_flag() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let (st, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .sync_features
        .contains(&task_reminder_core::protocol::SYNC_FEATURE_TASK_NOTE.to_string()));

    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: "admin".to_string(),
            password: "AdminPass123!".to_string(),
            device_id: "dev-note".to_string(),
            device_name: "Note".to_string(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let auth: AuthTokenResponse = parse_json(&bytes);
    let token = auth.access_token.as_str();

    let (st, bytes) = push_raw(
        &app,
        token,
        vec![with_field(
            legacy_task("n-1", "会议纪要", "2026-12-05T09:00:00"),
            "isNote",
            json!(true),
        )],
        vec![],
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let pulled = pull_all(&app, token).await;
    assert!(task_of(&pulled, "n-1").note_flag());

    // 旧客户端改了标题：记事标记保留
    let (st, _) = push_raw(
        &app,
        token,
        vec![legacy_task(
            "n-1",
            "会议纪要（补充）",
            "2026-12-05T10:00:00",
        )],
        vec![],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pulled = pull_all(&app, token).await;
    let note = task_of(&pulled, "n-1");
    assert_eq!(note.description, "会议纪要（补充）");
    assert!(note.note_flag());

    // 显式改回待办：库里写 NULL，拉取时为 null
    let (st, _) = push_raw(
        &app,
        token,
        vec![with_field(
            legacy_task("n-1", "会议纪要（补充）", "2026-12-05T11:00:00"),
            "isNote",
            json!(false),
        )],
        vec![],
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pulled = pull_all(&app, token).await;
    assert_eq!(task_of(&pulled, "n-1").is_note, Presence::Null);
}
