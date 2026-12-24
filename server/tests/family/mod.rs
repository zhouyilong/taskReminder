//! v3.2.27 家庭日历：家人随成员表维护、日程与待办增改删、只改这一次、完成与并发、
//! 备注冲突、增量与 410、权限、展开、动态、清理、删账号与功能开关。

use serde_json::{json, Value};
use task_reminder_core::family::{
    FamilyActivityPage, FamilyBoardData, FamilyMutation, FamilyOccurrences, FamilyTrash,
    FAMILY_FEATURE_CORE,
};
use task_reminder_core::inventory::{InventoryInvite, InventorySpace, InventorySpaceList};
use task_reminder_core::kinds::UserRole;
use task_reminder_core::protocol::{AdminCreateUserRequest, HealthResponse};
use task_reminder_server::events::ServerEvent;

use super::*;

struct Account {
    id: String,
    token: String,
}

struct Ctx {
    app: axum::Router,
    space: String,
}

impl Ctx {
    async fn raw(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        let path = format!("/api/v1{path}");
        send_json(&self.app, method, &path, Some(&who.token), body.as_ref()).await
    }

    async fn ok<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> T {
        let (st, bytes) = self.raw(method, path, who, body).await;
        assert!(
            st.is_success(),
            "{path}: {st} {}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    fn path(&self, rest: &str) -> String {
        format!("/family/spaces/{}{rest}", self.space)
    }

    async fn post(&self, rest: &str, who: &Account, body: Value) -> FamilyMutation {
        self.ok(Method::POST, &self.path(rest), who, Some(body))
            .await
    }

    async fn status(&self, method: Method, rest: &str, who: &Account, body: Value) -> StatusCode {
        self.raw(method, &self.path(rest), who, Some(body)).await.0
    }

    async fn snapshot(&self, who: &Account) -> FamilyBoardData {
        self.ok(Method::GET, &self.path("/snapshot"), who, None)
            .await
    }

    async fn changes(&self, who: &Account, after: i64) -> FamilyBoardData {
        let path = self.path(&format!("/changes?after={after}"));
        self.ok(Method::GET, &path, who, None).await
    }

    async fn occurrences(&self, who: &Account, from: &str, to: &str) -> FamilyOccurrences {
        let path = self.path(&format!("/occurrences?from={from}&to={to}"));
        self.ok(Method::GET, &path, who, None).await
    }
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
            password: "FamPass123!".to_string(),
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
    login(app, username, "FamPass123!").await
}

fn uid(n: u32) -> String {
    format!("00000000-0000-4000-8000-{n:012}")
}

/// 邀请并接受加入家庭。
async fn join(ctx: &Ctx, owner: &Account, member: &Account) {
    let invites: Vec<InventoryInvite> = ctx
        .ok(
            Method::POST,
            &format!("/inventory/spaces/{}/invites", ctx.space),
            owner,
            Some(json!({ "userIds": [member.id] })),
        )
        .await;
    let (st, bytes) = ctx
        .raw(
            Method::POST,
            &format!("/inventory/invites/{}/accept", invites[0].id),
            member,
            None,
        )
        .await;
    assert!(st.is_success(), "{st} {}", String::from_utf8_lossy(&bytes));
}

#[tokio::test]
async fn family_calendar_flow() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp {
        pool, mut config, ..
    }) = setup_test_app().await
    else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let state = AppState::new(pool.clone(), config.clone());
    let app = build_router(state.clone());
    let (_, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .family_features
        .iter()
        .any(|f| f == FAMILY_FEATURE_CORE));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let mom = create_and_login(&app, &admin.token, "fammom").await;
    let dad = create_and_login(&app, &admin.token, "famdad").await;
    let other = create_and_login(&app, &admin.token, "famother").await;

    let ctx = Ctx {
        app: app.clone(),
        space: uid(100),
    };
    let _: InventorySpace = ctx
        .ok(
            Method::POST,
            "/inventory/spaces",
            &mom,
            Some(json!({ "id": ctx.space, "name": "我家", "rooms": [], "importPersonal": false })),
        )
        .await;
    join(&ctx, &mom, &dad).await;

    // ---------- 家人与权限 ----------
    let board = ctx.snapshot(&mom).await;
    assert_eq!(board.space_name, "我家");
    assert_eq!(board.people.len(), 2);
    let mom_person = board.me.clone();
    let dad_person = ctx.snapshot(&dad).await.me;
    assert_ne!(mom_person, dad_person);
    assert_ne!(board.people[0].color, board.people[1].color);
    assert_eq!(
        ctx.raw(Method::GET, &ctx.path("/snapshot"), &other, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // 个人空间没有日历。
    let spaces: InventorySpaceList = ctx.ok(Method::GET, "/inventory/spaces", &mom, None).await;
    let personal = spaces.spaces.iter().find(|s| s.kind == "personal").unwrap();
    let (st, _) = ctx
        .raw(
            Method::GET,
            &format!("/family/spaces/{}/snapshot", personal.id),
            &mom,
            None,
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let kid = uid(1);
    let made = ctx
        .post("/people", &mom, json!({ "id": kid, "name": "小明" }))
        .await;
    assert_eq!(made.people[0].name, "小明");
    // 重复提交返回原来的行；重名拒绝；有账号的不能改名但能改颜色。
    let again = ctx
        .post("/people", &mom, json!({ "id": kid, "name": "小明" }))
        .await;
    assert_eq!(again.seq, made.seq);
    assert_eq!(
        ctx.status(
            Method::POST,
            "/people",
            &dad,
            json!({ "id": uid(2), "name": "小明" })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let mom_path = format!("/people/{mom_person}");
    assert_eq!(
        ctx.status(Method::PATCH, &mom_path, &mom, json!({ "name": "新名" }))
            .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.status(Method::PATCH, &mom_path, &mom, json!({ "color": "violet" }))
            .await,
        StatusCode::OK
    );
    assert_eq!(
        ctx.status(Method::DELETE, &mom_path, &dad, json!({})).await,
        StatusCode::BAD_REQUEST
    );

    // ---------- 日程：新建、推送、修改、动态 ----------
    let mut dad_events = state.events.subscribe(&dad.id, false);
    let dentist = uid(10);
    let created = ctx
        .post(
            "/entries",
            &mom,
            json!({
                "id": dentist, "kind": "event", "title": "看牙", "startDate": "2027-01-09",
                "startTime": "15:00", "endTime": "16:00", "people": [kid, dad_person]
            }),
        )
        .await;
    let entry = &created.entries[0];
    assert_eq!(entry.reminders, vec![30]);
    assert_eq!(entry.created_by.as_deref(), Some(mom_person.as_str()));
    assert_eq!(
        entry.people_changed_by.as_deref(),
        Some(mom_person.as_str())
    );
    let event = tokio::time::timeout(std::time::Duration::from_secs(3), dad_events.recv())
        .await
        .expect("应收到家庭日历事件")
        .unwrap();
    match event {
        ServerEvent::Family(payload) => {
            assert_eq!(payload.space_id, ctx.space);
            assert_eq!(payload.seq, created.seq);
        }
        _ => panic!("应为家庭日历事件"),
    }
    assert_eq!(
        ctx.status(
            Method::POST,
            "/entries",
            &mom,
            json!({
                "id": uid(11), "kind": "event", "title": "外人", "startDate": "2027-01-09",
                "people": [uid(999)]
            })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let dentist_path = format!("/entries/{dentist}");
    let moved: FamilyMutation = ctx
        .ok(
            Method::PATCH,
            &ctx.path(&dentist_path),
            &dad,
            Some(json!({ "startDate": "2027-01-10", "note": "带病历", "noteRev": 0 })),
        )
        .await;
    assert_eq!(moved.entries[0].start_date.as_deref(), Some("2027-01-10"));
    assert_eq!(moved.entries[0].start_time.as_deref(), Some("15:00"));
    assert_eq!(moved.entries[0].note_rev, 1);
    // 没有变化不增加序号。
    let same: FamilyMutation = ctx
        .ok(
            Method::PATCH,
            &ctx.path(&dentist_path),
            &mom,
            Some(json!({ "startDate": "2027-01-10" })),
        )
        .await;
    assert_eq!(same.seq, moved.seq);

    // 备注：拿着旧版本改会被拒绝，并带回当前内容；不影响标题等字段。
    let (st, bytes) = ctx
        .raw(
            Method::PATCH,
            &ctx.path(&dentist_path),
            &mom,
            Some(json!({ "note": "别的", "noteRev": 0 })),
        )
        .await;
    assert_eq!(st, StatusCode::CONFLICT);
    let conflict: Value = parse_json(&bytes);
    assert_eq!(conflict["code"], "NOTE_CONFLICT");
    assert_eq!(conflict["entry"]["note"], "带病历");
    assert_eq!(conflict["entry"]["noteRev"], 1);
    assert_eq!(
        ctx.status(
            Method::PATCH,
            &dentist_path,
            &mom,
            json!({ "title": "看牙医" })
        )
        .await,
        StatusCode::OK
    );

    // 连续保存备注只记一条动态。
    for rev in 1..4 {
        assert_eq!(
            ctx.status(
                Method::PATCH,
                &dentist_path,
                &mom,
                json!({ "note": format!("第 {rev} 版"), "noteRev": rev })
            )
            .await,
            StatusCode::OK
        );
    }
    let page: FamilyActivityPage = ctx
        .ok(Method::GET, &ctx.path("/activities"), &dad, None)
        .await;
    assert_eq!(
        page.activities
            .iter()
            .filter(|a| a.action == "entry.note")
            .count(),
        1
    );
    let update = page
        .activities
        .iter()
        .find(|a| a.summary.contains("时间改为"))
        .unwrap();
    assert!(update.summary.contains("1月10日"), "{}", update.summary);
    assert_eq!(update.actor_name, "famdad昵称");

    // ---------- 重复待办：完成、只改这一次、删除范围 ----------
    let trash_id = uid(20);
    ctx.post(
        "/entries",
        &mom,
        json!({
            "id": trash_id, "kind": "todo", "title": "倒垃圾", "startDate": "2027-02-01",
            "startTime": "20:00", "rule": { "freq": "weekly", "weekdays": [1, 4] }
        }),
    )
    .await;
    let entry_path = format!("/entries/{trash_id}");
    let complete = format!("{entry_path}/complete");
    let done = json!({ "occurrence": "2027-02-04", "done": true });
    let first = ctx.post(&complete, &dad, done.clone()).await;
    assert_eq!(
        first.completions[0].done_by.as_deref(),
        Some(dad_person.as_str())
    );
    // 别人已经做了：返回已有结果。
    let second = ctx.post(&complete, &mom, done.clone()).await;
    assert_eq!(second.seq, first.seq);
    assert_eq!(second.completions, first.completions);
    // 不是这条待办的日期、日程不能完成。
    assert_eq!(
        ctx.status(
            Method::POST,
            &complete,
            &mom,
            json!({ "occurrence": "2027-02-05", "done": true })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("{dentist_path}/complete"),
            &mom,
            json!({ "occurrence": "once", "done": true })
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 两个人同时完成同一次，只有一个人记为完成。
    let race = json!({ "occurrence": "2027-02-08", "done": true });
    let (a, b) = tokio::join!(
        ctx.post(&complete, &mom, race.clone()),
        ctx.post(&complete, &dad, race.clone())
    );
    assert_eq!(a.completions, b.completions);

    // 拿出已完成的那一次：新内容仍是完成的，原来的系列跳过那天。
    let single = uid(21);
    let split = ctx
        .post(
            &format!("{entry_path}/split"),
            &mom,
            json!({
                "occurrence": "2027-02-04", "id": single, "patch": { "startDate": "2027-02-05" }
            }),
        )
        .await;
    assert_eq!(split.entries.len(), 2);
    assert_eq!(split.entries[0].skipped_dates, vec!["2027-02-04"]);
    assert_eq!(split.entries[1].start_date.as_deref(), Some("2027-02-05"));
    assert!(split.entries[1].rule.is_none());
    assert_eq!(split.completions[0].occurrence, "once");
    assert_eq!(
        split.completions[0].done_by.as_deref(),
        Some(dad_person.as_str())
    );
    let list = ctx.occurrences(&dad, "2027-02-01", "2027-02-14").await;
    let dates: Vec<_> = list
        .occurrences
        .iter()
        .map(|o| {
            (
                o.entry_id.clone(),
                o.start_date.as_str(),
                o.done_at.is_some(),
            )
        })
        .collect();
    assert_eq!(
        dates,
        vec![
            (trash_id.clone(), "2027-02-01", false),
            (single.clone(), "2027-02-05", true),
            (trash_id.clone(), "2027-02-08", true),
            (trash_id.clone(), "2027-02-11", false),
        ]
    );
    assert_eq!(list.entries.len(), 2);
    assert_eq!(
        ctx.raw(
            Method::GET,
            &ctx.path("/occurrences?from=2027-01-01&to=2029-01-01"),
            &dad,
            None
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    let delete = format!("{entry_path}/delete");
    let restore = format!("{entry_path}/restore");
    ctx.post(
        &delete,
        &mom,
        json!({ "scope": "one", "occurrence": "2027-02-11" }),
    )
    .await;
    let back = ctx
        .post(&restore, &mom, json!({ "occurrence": "2027-02-11" }))
        .await;
    assert_eq!(back.entries[0].skipped_dates, vec!["2027-02-04"]);
    let cut = ctx
        .post(
            &delete,
            &mom,
            json!({ "scope": "after", "occurrence": "2027-02-15" }),
        )
        .await;
    assert_eq!(
        cut.entries[0].rule.as_ref().unwrap().until.as_deref(),
        Some("2027-02-14")
    );

    // ---------- 整条删除、最近删除、恢复 ----------
    let cursor = ctx.snapshot(&dad).await.seq;
    let gone = ctx.post(&delete, &mom, json!({ "scope": "all" })).await;
    assert!(gone.entries[0].deleted_at.is_some());
    let delta = ctx.changes(&dad, cursor).await;
    assert_eq!(delta.entries.len(), 1);
    assert!(delta.entries[0].deleted_at.is_some());
    assert!(delta.people.is_empty());
    assert_eq!(
        ctx.status(Method::POST, &complete, &mom, race).await,
        StatusCode::NOT_FOUND
    );
    let trash: FamilyTrash = ctx.ok(Method::GET, &ctx.path("/trash"), &dad, None).await;
    assert_eq!(trash.entries.len(), 1);
    let restored = ctx.post(&restore, &dad, json!({})).await;
    assert!(restored.entries[0].deleted_at.is_none());
    assert!(restored
        .completions
        .iter()
        .any(|c| c.occurrence == "2027-02-08" && c.done_at.is_some()));
    let delta = ctx.changes(&mom, gone.seq).await;
    assert!(delta
        .completions
        .iter()
        .any(|c| c.occurrence == "2027-02-08"));

    // ---------- 清理：过期墓碑删除后旧游标返回 410 ----------
    let old = ctx.post(&delete, &mom, json!({ "scope": "all" })).await;
    sqlx::query("UPDATE family_entries SET deleted_at = '2020-01-01' WHERE id = ?")
        .bind(&trash_id)
        .execute(&pool)
        .await
        .unwrap();
    task_reminder_server::routes::family::run_cleanup(&pool)
        .await
        .unwrap();
    let path = ctx.path(&format!("/changes?after={}", old.seq - 1));
    assert_eq!(
        ctx.raw(Method::GET, &path, &mom, None).await.0,
        StatusCode::GONE
    );
    assert!(ctx.changes(&mom, old.seq).await.entries.is_empty());
    let left: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM family_completions WHERE entry_id = ?")
            .bind(&trash_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(left, 0);

    // ---------- 移除孩子、退出、重新加入、删除账号 ----------
    let kid_path = format!("/people/{kid}");
    assert_eq!(
        ctx.status(Method::DELETE, &kid_path, &dad, json!({})).await,
        StatusCode::OK
    );
    // 已移除的人仍可留在以前的内容里，但不能新选。
    assert_eq!(
        ctx.status(
            Method::PATCH,
            &dentist_path,
            &mom,
            json!({ "people": [kid] })
        )
        .await,
        StatusCode::OK
    );
    assert_eq!(
        ctx.status(
            Method::POST,
            "/entries",
            &mom,
            json!({ "id": uid(30), "kind": "todo", "title": "买菜", "people": [kid] })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let (st, bytes) = ctx
        .raw(
            Method::DELETE,
            &format!("/inventory/spaces/{}/members/{}", ctx.space, dad.id),
            &mom,
            None,
        )
        .await;
    assert!(st.is_success(), "{st} {}", String::from_utf8_lossy(&bytes));
    assert_eq!(
        ctx.raw(Method::GET, &ctx.path("/snapshot"), &dad, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let person_of = |board: &FamilyBoardData, id: &str| {
        board.people.iter().find(|p| p.id == id).cloned().unwrap()
    };
    assert!(person_of(&ctx.snapshot(&mom).await, &dad_person)
        .left_at
        .is_some());
    join(&ctx, &mom, &dad).await;
    let board = ctx.snapshot(&dad).await;
    assert_eq!(board.me, dad_person, "重新加入仍是原来的家人");
    assert!(person_of(&board, &dad_person).left_at.is_none());

    let cursor = board.seq;
    let (st, bytes) = ctx
        .raw(
            Method::DELETE,
            &format!("/admin/users/{}", dad.id),
            &admin,
            None,
        )
        .await;
    assert!(st.is_success(), "{st} {}", String::from_utf8_lossy(&bytes));
    let person = person_of(&ctx.changes(&mom, cursor).await, &dad_person);
    assert_eq!(person.user_id, None);
    assert_eq!(person.name, "famdad昵称");
    assert!(person.left_at.is_some());

    // ---------- 关闭开关 ----------
    config.inventory_enabled = false;
    let closed = build_router(AppState::new(pool, config));
    let (st, _) = send_json::<()>(
        &closed,
        Method::GET,
        &format!("/api/v1{}", ctx.path("/snapshot")),
        Some(&mom.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let (_, bytes) = send_json::<()>(&closed, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health.family_features.is_empty());
}
