//! v3.2.8 工作台：目录只含已上架、启动登记不覆盖后台改动、常用的默认值与保存、后台权限、
//! 批量上下架写审计并递增目录版本、删除非空分类被拒绝。

use axum::http::{Method, StatusCode};
use task_reminder_core::console::{AuditLogEntry, PagedResponse};
use task_reminder_core::kinds::UserRole;
use task_reminder_core::protocol::{
    AdminCreateUserRequest, AuthTokenResponse, HealthResponse, LoginRequest,
};
use task_reminder_core::workbench::{
    AdminWorkbenchApp, AdminWorkbenchAppPatch, AdminWorkbenchCategory, AdminWorkbenchCategoryInput,
    AdminWorkbenchStatusRequest, AdminWorkbenchStatusResponse, WorkbenchCatalog, WorkbenchPrefs,
    WorkbenchPrefsUpdate, BUILTIN_APPS, WORKBENCH_FEATURE_CATALOG,
};
use task_reminder_server::bootstrap::ensure_workbench_catalog;

use super::{parse_json, send_json, setup_test_app, TestApp, TEST_DATABASE};

async fn login(app: &axum::Router, username: &str, password: &str) -> AuthTokenResponse {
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
    parse_json(&bytes)
}

async fn catalog(app: &axum::Router, token: &str) -> WorkbenchCatalog {
    let (st, bytes) = send_json::<()>(
        app,
        Method::GET,
        "/api/v1/workbench/catalog",
        Some(token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    parse_json(&bytes)
}

#[tokio::test]
async fn workbench_catalog_prefs_and_admin() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, pool, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };

    let (_, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .workbench_features
        .iter()
        .any(|f| f == WORKBENCH_FEATURE_CATALOG));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/users",
        Some(&admin.access_token),
        Some(&AdminCreateUserRequest {
            username: "wbuser".to_string(),
            nickname: "工作台用户".to_string(),
            role: UserRole::User,
            password: "WbUserPass123!".to_string(),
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
    let user = login(&app, "wbuser", "WbUserPass123!").await;

    // ---------- 目录：启动登记的内置应用全部上架 ----------
    let first = catalog(&app, &user.access_token).await;
    assert_eq!(first.apps.len(), BUILTIN_APPS.len());
    assert!(first.categories.iter().any(|c| c.key == "dev"));
    assert!(first.catalog_version >= 1);

    // 常用：从未保存时为推荐应用。
    let (st, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/workbench/prefs",
        Some(&user.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let prefs: WorkbenchPrefs = parse_json(&bytes);
    assert!(prefs.updated_at.is_none());
    // 服务端按排序值返回推荐应用。
    let mut featured_apps: Vec<_> = BUILTIN_APPS.iter().filter(|a| a.featured).collect();
    featured_apps.sort_by_key(|a| (a.sort_order, a.key));
    let featured: Vec<String> = featured_apps.iter().map(|a| a.key.to_string()).collect();
    assert_eq!(prefs.favorites, featured);

    // 保存：去重、丢弃非法 key。
    let (st, bytes) = send_json(
        &app,
        Method::PUT,
        "/api/v1/workbench/prefs",
        Some(&user.access_token),
        Some(&WorkbenchPrefsUpdate {
            favorites: vec![
                "json-format".into(),
                "BAD KEY".into(),
                "json-format".into(),
                "random-pick".into(),
            ],
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let saved: WorkbenchPrefs = parse_json(&bytes);
    assert_eq!(
        saved.favorites,
        vec!["json-format".to_string(), "random-pick".to_string()]
    );
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/workbench/prefs",
        Some(&user.access_token),
        None,
    )
    .await;
    let reread: WorkbenchPrefs = parse_json(&bytes);
    assert_eq!(reread.favorites, saved.favorites);
    assert!(reread.updated_at.is_some());

    // ---------- 后台权限 ----------
    let (st, _) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/workbench/apps",
        Some(&user.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // ---------- 批量下架：目录版本加一、审计 ----------
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workbench/apps/status",
        Some(&admin.access_token),
        Some(&AdminWorkbenchStatusRequest {
            keys: vec![
                "random-pick".into(),
                "password-gen".into(),
                "random-pick".into(),
            ],
            published: false,
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let status: AdminWorkbenchStatusResponse = parse_json(&bytes);
    assert_eq!(status.changed, 2);
    assert_eq!(status.catalog_version, first.catalog_version + 1);
    let after = catalog(&app, &user.access_token).await;
    assert_eq!(after.apps.len(), BUILTIN_APPS.len() - 2);
    assert!(!after.apps.iter().any(|a| a.key == "random-pick"));
    // 再下架一次：没有变化，不加版本。
    let (_, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workbench/apps/status",
        Some(&admin.access_token),
        Some(&AdminWorkbenchStatusRequest {
            keys: vec!["random-pick".into()],
            published: false,
        }),
    )
    .await;
    let again: AdminWorkbenchStatusResponse = parse_json(&bytes);
    assert_eq!(again.changed, 0);
    assert_eq!(again.catalog_version, status.catalog_version);
    // 下架的应用仍保留在常用里。
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/workbench/prefs",
        Some(&user.access_token),
        None,
    )
    .await;
    let kept: WorkbenchPrefs = parse_json(&bytes);
    assert!(kept.favorites.contains(&"random-pick".to_string()));

    // ---------- 编辑：校验、乐观并发 ----------
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/workbench/apps?status=unlisted",
        Some(&admin.access_token),
        None,
    )
    .await;
    let unlisted: Vec<AdminWorkbenchApp> = parse_json(&bytes);
    assert_eq!(unlisted.len(), 2);
    let json_app: Vec<AdminWorkbenchApp> = {
        let (_, bytes) = send_json::<()>(
            &app,
            Method::GET,
            "/api/v1/admin/workbench/apps?q=json",
            Some(&admin.access_token),
            None,
        )
        .await;
        parse_json(&bytes)
    };
    assert_eq!(json_app.len(), 1);
    let target = &json_app[0];
    assert!(target.builtin);

    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workbench/apps/json-format",
        Some(&admin.access_token),
        Some(&AdminWorkbenchAppPatch {
            icon: Some("rocket".into()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workbench/apps/json-format",
        Some(&admin.access_token),
        Some(&AdminWorkbenchAppPatch {
            category: Some("nope".into()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, bytes) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workbench/apps/json-format",
        Some(&admin.access_token),
        Some(&AdminWorkbenchAppPatch {
            name: Some(" JSON 工具 ".into()),
            color: Some("slate".into()),
            keywords: Some(vec!["json".into(), "JSON".into()]),
            min_client_version: Some(String::new()),
            expected_updated_at: Some(target.updated_at.clone()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let edited: AdminWorkbenchApp = parse_json(&bytes);
    assert_eq!(edited.info.name, "JSON 工具");
    assert_eq!(edited.info.color, "slate");
    assert_eq!(edited.info.keywords, vec!["json".to_string()]);
    assert_eq!(edited.info.min_client_version, None);
    assert_eq!(edited.updated_by.as_deref(), Some("admin"));
    // 过期的 expectedUpdatedAt。
    let (st, _) = send_json(
        &app,
        Method::PATCH,
        "/api/v1/admin/workbench/apps/json-format",
        Some(&admin.access_token),
        Some(&AdminWorkbenchAppPatch {
            name: Some("再改".into()),
            expected_updated_at: Some(target.updated_at.clone()),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // ---------- 重启登记：不覆盖后台改动、不恢复下架 ----------
    ensure_workbench_catalog(&pool).await.unwrap();
    let after_restart = catalog(&app, &user.access_token).await;
    let json_info = after_restart
        .apps
        .iter()
        .find(|a| a.key == "json-format")
        .unwrap();
    assert_eq!(json_info.name, "JSON 工具");
    assert!(!after_restart.apps.iter().any(|a| a.key == "random-pick"));

    // ---------- 内置应用改名（v3.2.24）：只改仍是旧默认值的，且只执行一次 ----------
    sqlx::query(
        "UPDATE workbench_apps SET name = '物品收纳', description = '记录东西放在哪，家人一起查找'
         WHERE app_key = 'inventory'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM workbench_seeds WHERE seed_key = 'rename:inventory:3.2.24'")
        .execute(&pool)
        .await
        .unwrap();
    ensure_workbench_catalog(&pool).await.unwrap();
    let renamed = catalog(&app, &user.access_token).await;
    let inventory = renamed.apps.iter().find(|a| a.key == "inventory").unwrap();
    assert_eq!(inventory.name, "物品管理");
    assert!(inventory.description.contains("采购"));
    assert!(renamed.catalog_version > after_restart.catalog_version);
    // 已执行过：后台改回旧名也不再改。
    sqlx::query("UPDATE workbench_apps SET name = '物品收纳' WHERE app_key = 'inventory'")
        .execute(&pool)
        .await
        .unwrap();
    ensure_workbench_catalog(&pool).await.unwrap();
    let kept = catalog(&app, &user.access_token).await;
    assert_eq!(
        kept.apps
            .iter()
            .find(|a| a.key == "inventory")
            .unwrap()
            .name,
        "物品收纳"
    );
    // 后台改过名称的不动（新部署时直接是新名称，改名不会命中）。
    sqlx::query("UPDATE workbench_apps SET name = '我家仓库' WHERE app_key = 'inventory'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM workbench_seeds WHERE seed_key = 'rename:inventory:3.2.24'")
        .execute(&pool)
        .await
        .unwrap();
    ensure_workbench_catalog(&pool).await.unwrap();
    let custom = catalog(&app, &user.access_token).await;
    assert_eq!(
        custom
            .apps
            .iter()
            .find(|a| a.key == "inventory")
            .unwrap()
            .name,
        "我家仓库"
    );

    // ---------- 分类 ----------
    let (st, bytes) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workbench/categories",
        Some(&admin.access_token),
        Some(&AdminWorkbenchCategoryInput {
            key: Some("office".into()),
            name: Some("办公".into()),
            sort_order: Some(50),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let created: AdminWorkbenchCategory = parse_json(&bytes);
    assert_eq!(created.app_count, 0);
    let (st, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/workbench/categories",
        Some(&admin.access_token),
        Some(&AdminWorkbenchCategoryInput {
            key: Some("office".into()),
            name: Some("重复".into()),
            sort_order: None,
        }),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = send_json::<()>(
        &app,
        Method::DELETE,
        "/api/v1/admin/workbench/categories/dev",
        Some(&admin.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let (st, _) = send_json::<()>(
        &app,
        Method::DELETE,
        "/api/v1/admin/workbench/categories/office",
        Some(&admin.access_token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);

    // 审计：批量下架与编辑都有记录。
    let (_, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/audit-logs?page=1&pageSize=50",
        Some(&admin.access_token),
        None,
    )
    .await;
    let logs: PagedResponse<AuditLogEntry> = parse_json(&bytes);
    let actions: Vec<&str> = logs.items.iter().map(|l| l.action.as_str()).collect();
    assert!(actions.contains(&"workbench.app_status"), "{actions:?}");
    assert!(actions.contains(&"workbench.app_update"));
    assert!(actions.contains(&"workbench.category_delete"));
}
