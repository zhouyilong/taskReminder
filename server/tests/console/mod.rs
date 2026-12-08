//! v3.1.0 Web 管理后台集成测试：角色与权限、旧客户端兼容、防越权、会话管理、
//! 业务数据维护（LWW / 序列号 / SSE / 墓碑）、审计日志与登录限流。

use serde_json::{json, Value};
use task_reminder_core::console::{
    AdminTaskPatch, AuditLogEntry, CreateRoleRequest, DataBatchAction, DataBatchRequest,
    DataBatchResponse, PagedResponse, RecordsCleanupRequest, RoleSummary, SessionInfo,
    UpdateRoleRequest, UserDataExport, UserDataSummary,
};
use task_reminder_core::permissions::{self, ALL_PERMISSIONS};
use task_reminder_core::protocol::SyncRecurringTaskRow;

use super::*;

const ADMIN_PASSWORD: &str = "AdminPass123!";

async fn login_as(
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
            device_name: format!("{} device", username),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json(&bytes)
}

async fn create_user(
    app: &axum::Router,
    token: &str,
    username: &str,
    role_key: &str,
) -> (StatusCode, Vec<u8>) {
    send_json(
        app,
        Method::POST,
        "/api/v1/admin/users",
        Some(token),
        Some(&AdminCreateUserRequest {
            username: username.to_string(),
            nickname: String::new(),
            role: UserRole::User,
            password: format!("{}Pass123!", username),
            must_change_password: false,
            role_key: Some(role_key.to_string()),
        }),
    )
    .await
}

async fn create_user_ok(
    app: &axum::Router,
    token: &str,
    username: &str,
    role_key: &str,
) -> AdminUserSummary {
    let (st, bytes) = create_user(app, token, username, role_key).await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    parse_json(&bytes)
}

async fn get<T: DeserializeOwned>(app: &axum::Router, token: &str, uri: &str) -> T {
    let (st, bytes) = send_json::<()>(app, Method::GET, uri, Some(token), None).await;
    assert_eq!(
        st,
        StatusCode::OK,
        "{} -> {}",
        uri,
        String::from_utf8_lossy(&bytes)
    );
    parse_json(&bytes)
}

async fn status_of<B: Serialize>(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<&B>,
) -> StatusCode {
    send_json(app, method, uri, Some(token), body).await.0
}

fn sample_recurring(id: &str, updated_at: &str) -> SyncRecurringTaskRow {
    serde_json::from_value(json!({
        "id": id,
        "description": "每日站会",
        "type": "RECURRING",
        "status": "PENDING",
        "createdAt": "2026-11-27T08:00:00",
        "intervalMinutes": 1440,
        "nextTrigger": "2026-12-03T09:30:00",
        "isPaused": false,
        "updatedAt": updated_at,
        "repeatMode": "DAILY",
        "scheduleTime": "09:30",
        "tags": "工作"
    }))
    .unwrap()
}

fn sample_record(id: &str, trigger_time: &str) -> SyncReminderRecordRow {
    SyncReminderRecordRow {
        id: id.to_string(),
        reminder_id: "t-1".to_string(),
        description: "提醒记录".to_string(),
        reminder_type: ReminderKind::Task,
        trigger_time: trigger_time.to_string(),
        close_time: None,
        action: ReminderAction::Dismissed,
        updated_at: Some(trigger_time.to_string()),
        deleted_at: None,
    }
}

#[tokio::test]
async fn roles_permissions_and_legacy_compatibility() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let admin = login_as(&app, "admin", ADMIN_PASSWORD, "dev-admin").await;
    assert_eq!(admin.user.role_key, "admin");
    assert_eq!(admin.user.permissions.len(), ALL_PERMISSIONS.len());
    let admin_token = admin.access_token.as_str();

    // 权限点与预置角色
    let perms: Vec<Value> = get(&app, admin_token, "/api/v1/admin/permissions").await;
    assert_eq!(perms.len(), ALL_PERMISSIONS.len());
    let roles: Vec<RoleSummary> = get(&app, admin_token, "/api/v1/admin/roles").await;
    let keys: Vec<&str> = roles.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(&keys[..2], &["admin", "user"]);
    assert!(keys.contains(&"operator") && keys.contains(&"auditor"));
    assert!(roles[0].is_system && roles[1].is_system && !roles[2].is_system && !roles[3].is_system);

    // 数据运维账号：旧字段 role 只输出 user，新字段给出真实角色与权限
    let ops = create_user_ok(&app, admin_token, "ops", "operator").await;
    assert_eq!(ops.role, UserRole::User);
    assert_eq!(ops.role_key, "operator");
    assert_eq!(ops.role_name, "数据运维");
    let ops_auth = login_as(&app, "ops", "opsPass123!", "dev-ops").await;
    assert_eq!(ops_auth.user.role, UserRole::User);
    assert!(ops_auth
        .user
        .permissions
        .contains(&permissions::DATA_EDIT.to_string()));
    let ops_token = ops_auth.access_token.as_str();

    // 旧客户端账号列表：不带分页参数仍返回数组，且能被旧结构解析
    let users: Vec<AdminUserSummary> = get(&app, admin_token, "/api/v1/admin/users").await;
    assert_eq!(users.len(), 2);
    let legacy: Vec<Value> = get(&app, admin_token, "/api/v1/admin/users").await;
    assert!(legacy
        .iter()
        .all(|u| matches!(u["role"].as_str(), Some("admin") | Some("user"))));
    // 分页查询
    let paged: PagedResponse<AdminUserSummary> = get(
        &app,
        admin_token,
        "/api/v1/admin/users?page=1&pageSize=1&q=op",
    )
    .await;
    assert_eq!(paged.total, 1);
    assert_eq!(paged.items[0].username, "ops");

    // 旧客户端原样提交 role=user 不会把自定义角色降级
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", ops.id),
        Some(admin_token),
        Some(&AdminUpdateUserRequest {
            nickname: Some("运维".to_string()),
            role: Some(UserRole::User),
            enabled: None,
            role_key: None,
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let updated: AdminUserSummary = parse_json(&bytes);
    assert_eq!(updated.role_key, "operator");
    assert_eq!(updated.nickname, "运维");

    // operator：可查看账号，不能新建账号、看审计、管更新包、管角色
    let _: Vec<AdminUserSummary> = get(&app, ops_token, "/api/v1/admin/users").await;
    assert_eq!(
        create_user(&app, ops_token, "x1", "user").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status_of::<()>(
            &app,
            Method::GET,
            "/api/v1/admin/audit-logs",
            ops_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status_of::<()>(&app, Method::GET, "/api/v1/admin/releases", ops_token, None).await,
        StatusCode::FORBIDDEN
    );
    let new_role = CreateRoleRequest {
        key: "helper".to_string(),
        name: "账号助理".to_string(),
        description: String::new(),
        permissions: vec![permissions::USERS_MANAGE.to_string()],
    };
    assert_eq!(
        status_of(
            &app,
            Method::POST,
            "/api/v1/admin/roles",
            ops_token,
            Some(&new_role)
        )
        .await,
        StatusCode::FORBIDDEN
    );

    // 普通用户：任何后台接口都 403
    create_user_ok(&app, admin_token, "plain", "user").await;
    let plain = login_as(&app, "plain", "plainPass123!", "dev-plain").await;
    assert!(plain.user.permissions.is_empty());
    assert_eq!(
        status_of::<()>(
            &app,
            Method::GET,
            "/api/v1/admin/overview",
            &plain.access_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );

    // 管理员创建自定义角色（依赖自动补齐），系统角色不可改、重复 key 冲突
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/roles",
        Some(admin_token),
        Some(&new_role),
    )
    .await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    let helper_role: RoleSummary = parse_json(&bytes);
    assert_eq!(
        helper_role.permissions,
        vec![
            permissions::CONSOLE_ACCESS,
            permissions::USERS_VIEW,
            permissions::USERS_MANAGE
        ]
    );
    assert_eq!(
        status_of(
            &app,
            Method::POST,
            "/api/v1/admin/roles",
            admin_token,
            Some(&new_role)
        )
        .await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        status_of(
            &app,
            Method::PATCH,
            "/api/v1/admin/roles/admin",
            admin_token,
            Some(&UpdateRoleRequest {
                name: Some("x".into()),
                ..Default::default()
            })
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 账号助理：只能授予不超过自己的角色、只能管理不超过自己的账号
    let helper = create_user_ok(&app, admin_token, "helper1", "helper").await;
    let helper_auth = login_as(&app, "helper1", "helper1Pass123!", "dev-helper").await;
    let helper_token = helper_auth.access_token.as_str();
    assert_eq!(
        create_user(&app, helper_token, "evil", "admin").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        create_user(&app, helper_token, "evil2", "operator").await.0,
        StatusCode::FORBIDDEN
    );
    let newbie = create_user_ok(&app, helper_token, "newbie", "user").await;
    assert_eq!(
        status_of(
            &app,
            Method::POST,
            &format!("/api/v1/admin/users/{}/reset-password", admin.user.id),
            helper_token,
            Some(&AdminResetPasswordRequest {
                new_password: "Hacked123!".into(),
                must_change_password: false
            })
        )
        .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        status_of(
            &app,
            Method::PATCH,
            &format!("/api/v1/admin/users/{}", ops.id),
            helper_token,
            Some(&AdminUpdateUserRequest {
                enabled: Some(false),
                ..Default::default()
            })
        )
        .await,
        StatusCode::FORBIDDEN
    );
    // 不能修改自己的角色
    assert_eq!(
        status_of(
            &app,
            Method::PATCH,
            &format!("/api/v1/admin/users/{}", helper.id),
            helper_token,
            Some(&AdminUpdateUserRequest {
                role_key: Some("user".into()),
                ..Default::default()
            })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    // 无 users.delete 权限
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            &format!("/api/v1/admin/users/{}", newbie.id),
            helper_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );

    // 有账号时不能删除角色；改派后可以
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            "/api/v1/admin/roles/helper",
            admin_token,
            None
        )
        .await,
        StatusCode::CONFLICT
    );
    // 角色权限实时生效：去掉 users.manage 后助理立即无法新建账号
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/roles/helper",
        Some(admin_token),
        Some(&UpdateRoleRequest {
            permissions: Some(vec![permissions::USERS_VIEW.into()]),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        create_user(&app, helper_token, "late", "user").await.0,
        StatusCode::FORBIDDEN
    );
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", helper.id),
        Some(admin_token),
        Some(&AdminUpdateUserRequest {
            role_key: Some("user".into()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            "/api/v1/admin/roles/helper",
            admin_token,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );

    // 审计日志记录了上述管理操作
    let logs: PagedResponse<AuditLogEntry> = get(
        &app,
        admin_token,
        "/api/v1/admin/audit-logs?action=role.&page=1&pageSize=50",
    )
    .await;
    let actions: Vec<&str> = logs.items.iter().map(|l| l.action.as_str()).collect();
    assert!(
        actions.contains(&"role.create")
            && actions.contains(&"role.update")
            && actions.contains(&"role.delete")
    );
    let user_logs: PagedResponse<AuditLogEntry> = get(
        &app,
        admin_token,
        &format!("/api/v1/admin/audit-logs?targetUserId={}", ops.id),
    )
    .await;
    assert!(user_logs
        .items
        .iter()
        .any(|l| l.action == "user.update" && l.actor_username == "admin"));

    // 概览
    let overview: Value = get(&app, ops_token, "/api/v1/admin/overview").await;
    assert_eq!(overview["userCount"], json!(5));
    assert_eq!(overview["dataAccessEnabled"], json!(true));
}

#[tokio::test]
async fn data_maintenance_follows_sync_rules() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { pool, config, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let state = AppState::new(pool.clone(), config.clone());
    let events = state.events.clone();
    let app = build_router(state);

    let admin = login_as(&app, "admin", ADMIN_PASSWORD, "dev-admin").await;
    let admin_token = admin.access_token.as_str();
    let alice = create_user_ok(&app, admin_token, "alice", "user").await;
    let alice_auth = login_as(&app, "alice", "alicePass123!", "dev-alice").await;
    let alice_token = alice_auth.access_token.as_str();

    // alice 在桌面端推送数据（含未来时间的 updated_at，模拟客户端时钟偏快）
    let push = SyncPushRequest {
        device_id: "dev-alice".to_string(),
        changes: SyncChangeSet {
            tasks: vec![
                sample_task("t-1", "写周报", "2026-11-28T08:00:00", None),
                sample_task("t-2", "买咖啡", "2099-01-01T00:00:00", None),
                sample_task("t-3", "旧任务", "2026-11-28T08:00:00", None),
            ],
            recurring_tasks: vec![sample_recurring("r-1", "2026-11-28T08:00:00")],
            reminder_records: vec![
                sample_record("rr-1", "2026-01-01T09:00:00"),
                sample_record("rr-2", "2026-06-01T09:00:00"),
                sample_record("rr-3", "2026-11-01T09:00:00"),
            ],
            ..Default::default()
        },
    };
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/push",
        Some(alice_token),
        Some(&push),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pushed: SyncPushResponse = parse_json(&bytes);
    let base = format!("/api/v1/admin/users/{}", alice.id);

    // 普通用户不能访问他人数据接口
    assert_eq!(
        status_of::<()>(
            &app,
            Method::GET,
            &format!("{}/tasks", base),
            alice_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );

    let summary: UserDataSummary = get(&app, admin_token, &format!("{}/data/summary", base)).await;
    assert_eq!(summary.task_count, 3);
    assert_eq!(summary.recurring_count, 1);
    assert_eq!(summary.record_count, 3);
    assert_eq!(summary.sync_seq, pushed.server_seq);

    let list: PagedResponse<SyncTaskRow> = get(
        &app,
        admin_token,
        &format!("{}/tasks?page=1&pageSize=2&sort=created", base),
    )
    .await;
    assert_eq!(list.total, 3);
    assert_eq!(list.items.len(), 2);
    let found: PagedResponse<SyncTaskRow> = get(
        &app,
        admin_token,
        &format!("{}/tasks?q=%E5%91%A8%E6%8A%A5", base),
    )
    .await;
    assert_eq!(found.total, 1);
    assert_eq!(found.items[0].id, "t-1");

    let mut rx = events.subscribe(&alice.id, false);

    // 乐观并发：expectedUpdatedAt 不一致返回 409
    let stale = AdminTaskPatch {
        expected_updated_at: Some("2026-01-01T00:00:00".into()),
        description: Some("改写".into()),
        ..Default::default()
    };
    assert_eq!(
        status_of(
            &app,
            Method::PATCH,
            &format!("{}/tasks/t-1", base),
            admin_token,
            Some(&stale)
        )
        .await,
        StatusCode::CONFLICT
    );

    // 正常编辑：序列号递增、updated_at 胜出、SSE 通知、客户端可拉取到
    let patch = AdminTaskPatch {
        expected_updated_at: Some("2026-11-28T08:00:00".into()),
        description: Some("写周报（已校对）".into()),
        tags: Some(vec!["#工作".into(), "复盘".into(), "工作".into()]),
        priority: Some(99),
        due_at: Some("2026-12-05T18:00".into()),
        ..Default::default()
    };
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("{}/tasks/t-1", base),
        Some(admin_token),
        Some(&patch),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let edited: SyncTaskRow = parse_json(&bytes);
    assert_eq!(edited.tags, "工作,复盘");
    assert_eq!(edited.priority, 3);
    assert_eq!(edited.due_at.as_deref(), Some("2026-12-05T18:00:00"));
    assert!(edited.updated_at.as_deref().unwrap() > "2026-11-28T08:00:00");
    let event = tokio::time::timeout(std::time::Duration::from_secs(2), rx.recv())
        .await
        .expect("应收到 SSE 事件")
        .unwrap();
    let task_reminder_server::events::ServerEvent::Sync(event) = event else {
        panic!("应收到同步事件");
    };
    assert_eq!(event.server_seq, pushed.server_seq + 1);
    assert_eq!(event.device_id, "web-admin");

    let (st, bytes) = send_json::<()>(
        &app,
        Method::GET,
        &format!("/api/v1/sync/pull?since={}", pushed.server_seq),
        Some(alice_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let pulled: SyncPullResponse = parse_json(&bytes);
    assert_eq!(pulled.changes.tasks.len(), 1);
    assert_eq!(pulled.changes.tasks[0].description, "写周报（已校对）");

    // 客户端离线时的旧修改不会覆盖后台修改（LWW）
    let late = SyncPushRequest {
        device_id: "dev-alice".to_string(),
        changes: SyncChangeSet {
            tasks: vec![sample_task("t-1", "离线改动", "2026-11-28T09:00:00", None)],
            ..Default::default()
        },
    };
    let (_, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/sync/push",
        Some(alice_token),
        Some(&late),
    )
    .await;
    let late_resp: SyncPushResponse = parse_json(&bytes);
    assert_eq!(late_resp.rejected, 1);

    // 未来时间的行：后台写入仍严格更新 1 秒
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&DataBatchRequest {
            ids: vec!["t-2".into()],
            action: DataBatchAction::Complete,
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let done: DataBatchResponse = parse_json(&bytes);
    assert_eq!(done.affected, 1);
    let t2: SyncTaskRow = get(&app, admin_token, &format!("{}/tasks/t-2", base)).await;
    assert_eq!(t2.status, TaskStatus::Completed);
    assert_eq!(t2.updated_at.as_deref(), Some("2099-01-01T00:00:01"));

    // 删除 → 回收站 → 恢复 → 删除 → 永久删除（不可再恢复）
    let batch = |ids: &[&str], action| DataBatchRequest {
        ids: ids.iter().map(|s| s.to_string()).collect(),
        action,
    };
    let affected = |bytes: &[u8]| parse_json::<DataBatchResponse>(bytes).affected;
    let (_, b) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&batch(&["t-3", "missing"], DataBatchAction::Delete)),
    )
    .await;
    assert_eq!(affected(&b), 1);
    let trash: PagedResponse<SyncTaskRow> =
        get(&app, admin_token, &format!("{}/tasks?deleted=trash", base)).await;
    assert_eq!(trash.total, 1);
    let (_, b) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&batch(&["t-3"], DataBatchAction::Restore)),
    )
    .await;
    assert_eq!(affected(&b), 1);
    let (_, b) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&batch(&["t-3"], DataBatchAction::Delete)),
    )
    .await;
    assert_eq!(affected(&b), 1);
    let (_, b) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&batch(&["t-3"], DataBatchAction::Purge)),
    )
    .await;
    assert_eq!(affected(&b), 1);
    let t3: SyncTaskRow = get(&app, admin_token, &format!("{}/tasks/t-3", base)).await;
    assert_eq!(t3.deleted_at.as_deref(), Some("1970-01-01T00:00:00"));
    let (_, b) = send_json(
        &app,
        Method::POST,
        &format!("{}/tasks/batch", base),
        Some(admin_token),
        Some(&batch(&["t-3"], DataBatchAction::Restore)),
    )
    .await;
    assert_eq!(affected(&b), 0);
    // 待办不支持暂停
    assert_eq!(
        status_of(
            &app,
            Method::POST,
            &format!("{}/tasks/batch", base),
            admin_token,
            Some(&batch(&["t-1"], DataBatchAction::Pause))
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 循环提醒：暂停与编辑标签
    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        &format!("{}/recurring/r-1", base),
        Some(admin_token),
        Some(&json!({ "isPaused": true, "tags": ["例会"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let r1: SyncRecurringTaskRow = parse_json(&bytes);
    assert!(r1.is_paused);
    assert_eq!(r1.tags, "例会");
    assert_eq!(r1.next_trigger, "2026-12-03T09:30:00");

    // 提醒记录：按时间清理
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        &format!("{}/records/cleanup", base),
        Some(admin_token),
        Some(&RecordsCleanupRequest {
            before: "2026-07-01T00:00".into(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(affected(&bytes), 2);
    let records: PagedResponse<SyncReminderRecordRow> =
        get(&app, admin_token, &format!("{}/records", base)).await;
    assert_eq!(records.total, 1);
    assert_eq!(records.items[0].id, "rr-3");

    // 序列号全程严格递增且客户端能完整拉取
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/sync/pull?since=0",
        Some(alice_token),
        None,
    )
    .await;
    let full: SyncPullResponse = parse_json(&bytes);
    let summary: UserDataSummary = get(&app, admin_token, &format!("{}/data/summary", base)).await;
    assert_eq!(full.server_seq, summary.sync_seq);
    assert_eq!(summary.trash_task_count, 0);
    assert_eq!(summary.completed_task_count, 1);

    // 导出包含墓碑
    let export: UserDataExport = get(&app, admin_token, &format!("{}/export", base)).await;
    assert_eq!(export.user.username, "alice");
    assert_eq!(export.changes.tasks.len(), 3);
    assert_eq!(export.changes.reminder_records.len(), 3);

    // 审计：查看合并为一条，编辑与导出均有记录
    let logs: PagedResponse<AuditLogEntry> = get(
        &app,
        admin_token,
        &format!(
            "/api/v1/admin/audit-logs?targetUserId={}&pageSize=100&page=1",
            alice.id
        ),
    )
    .await;
    let count = |action: &str| logs.items.iter().filter(|l| l.action == action).count();
    assert_eq!(count("data.view"), 1);
    assert_eq!(count("data.task.update"), 1);
    assert_eq!(count("data.export"), 1);
    assert_eq!(count("data.record.cleanup"), 1);
    let update_log = logs
        .items
        .iter()
        .find(|l| l.action == "data.task.update")
        .unwrap();
    assert_eq!(
        update_log.summary.as_ref().unwrap()["description"]["after"],
        json!("写周报（已校对）")
    );

    // 服务端关闭数据访问开关后，数据接口一律 403
    let mut closed = config.clone();
    closed.admin_data_access_enabled = false;
    let closed_app = build_router(AppState::new(pool.clone(), closed));
    assert_eq!(
        status_of::<()>(
            &closed_app,
            Method::GET,
            &format!("{}/tasks", base),
            admin_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    let _: Vec<AdminUserSummary> = get(&closed_app, admin_token, "/api/v1/admin/users").await;
}

#[tokio::test]
async fn session_management_and_login_throttling() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let admin = login_as(&app, "admin", ADMIN_PASSWORD, "dev-admin").await;
    let admin_token = admin.access_token.as_str();
    let alice = create_user_ok(&app, admin_token, "alice", "user").await;
    let pc = login_as(&app, "alice", "alicePass123!", "dev-pc").await;
    let laptop = login_as(&app, "alice", "alicePass123!", "dev-laptop").await;

    let sessions: Vec<SessionInfo> = get(
        &app,
        admin_token,
        &format!("/api/v1/admin/users/{}/sessions", alice.id),
    )
    .await;
    assert_eq!(sessions.len(), 2);
    let laptop_session = sessions
        .iter()
        .find(|s| s.device_id == "dev-laptop")
        .unwrap();

    // 管理员下线单台设备：该设备令牌立即失效，另一台不受影响
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            &format!(
                "/api/v1/admin/users/{}/sessions/{}",
                alice.id, laptop_session.id
            ),
            admin_token,
            None
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        status_of::<()>(
            &app,
            Method::GET,
            "/api/v1/auth/me",
            &laptop.access_token,
            None
        )
        .await,
        StatusCode::UNAUTHORIZED
    );
    let mine: Vec<SessionInfo> = get(&app, &pc.access_token, "/api/v1/auth/sessions").await;
    assert_eq!(mine.len(), 1);
    assert!(mine[0].is_current);
    // 不能用该接口下线当前会话
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            &format!("/api/v1/auth/sessions/{}", mine[0].id),
            &pc.access_token,
            None
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // operator 不能下线管理员的设备
    create_user_ok(&app, admin_token, "ops", "operator").await;
    let ops = login_as(&app, "ops", "opsPass123!", "dev-ops").await;
    assert_eq!(
        status_of::<()>(
            &app,
            Method::DELETE,
            &format!("/api/v1/admin/users/{}/sessions", admin.user.id),
            &ops.access_token,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    let (st, bytes) = send_json::<()>(
        &app,
        Method::DELETE,
        &format!("/api/v1/admin/users/{}/sessions", alice.id),
        Some(&ops.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(parse_json::<Value>(&bytes)["revoked"], json!(1));

    // 登录限流：连续失败 5 次后即使密码正确也返回 429
    for _ in 0..5 {
        let (st, _) = send_json(
            &app,
            Method::POST,
            "/api/v1/auth/login",
            None,
            Some(&LoginRequest {
                username: "alice".into(),
                password: "wrong-password".into(),
                device_id: "web-console-test".into(),
                device_name: String::new(),
            }),
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: "alice".into(),
            password: "alicePass123!".into(),
            device_id: "dev-pc".into(),
            device_name: String::new(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    // 其他账号不受影响
    login_as(&app, "ops", "opsPass123!", "dev-ops-2").await;

    let logs: PagedResponse<AuditLogEntry> = get(
        &app,
        admin_token,
        "/api/v1/admin/audit-logs?action=auth.login_failed&page=1&pageSize=50",
    )
    .await;
    assert_eq!(logs.total, 5);
}
