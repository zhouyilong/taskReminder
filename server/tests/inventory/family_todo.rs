//! v3.2.28 采购发到家庭待办：合成一条清单、不重复发送、勾完成 → 已买到、取消完成、没买到、
//! 入库 / 修改 / 删除同步到清单、自动完成与自动删除、删除与恢复待办、权限，以及两边并发写入不死锁。

use serde_json::{json, Value};
use task_reminder_core::family::{
    FamilyActivityPage, FamilyBoardData, FamilyEntry, FamilyMutation,
};
use task_reminder_core::inventory::{
    InventoryChanges, InventoryInvite, InventoryMutation, InventoryPurchase, InventorySnapshot,
    INVENTORY_FEATURE_PURCHASE_FAMILY,
};
use task_reminder_core::protocol::HealthResponse;

use super::*;

struct Ctx<'a> {
    app: &'a axum::Router,
    space: String,
}

impl Ctx<'_> {
    async fn family<T: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        rest: &str,
        who: &Account,
        body: Option<Value>,
    ) -> T {
        let path = format!("/api/v1/family/spaces/{}{rest}", self.space);
        let (st, bytes) = send_json(self.app, method, &path, Some(&who.token), body.as_ref()).await;
        assert!(
            st.is_success(),
            "{path}: {st} {}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    async fn post(&self, rest: &str, who: &Account, body: Value) -> InventoryMutation {
        let path = format!("/spaces/{}/purchases{rest}", self.space);
        ok(self.app, Method::POST, &path, who, Some(body)).await
    }

    async fn status(&self, rest: &str, who: &Account, body: Value) -> StatusCode {
        let path = format!("/spaces/{}/purchases{rest}", self.space);
        call(self.app, Method::POST, &path, who, Some(body)).await.0
    }

    async fn add(&self, who: &Account, n: u32, name: &str, extra: Value) -> String {
        let id = uid(n);
        let mut body = json!({ "id": id, "name": name, "quantity": 1 });
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap());
        self.post("", who, body).await;
        id
    }

    async fn board(&self, who: &Account) -> FamilyBoardData {
        self.family(Method::GET, "/snapshot", who, None).await
    }

    async fn entry(&self, who: &Account, id: &str) -> Option<FamilyEntry> {
        self.board(who)
            .await
            .entries
            .into_iter()
            .find(|e| e.id == id)
    }

    async fn is_done(&self, who: &Account, id: &str) -> bool {
        self.board(who)
            .await
            .completions
            .iter()
            .any(|c| c.entry_id == id && c.done_at.is_some())
    }

    async fn complete(&self, who: &Account, id: &str, done: bool) {
        let _: FamilyMutation = self
            .family(
                Method::POST,
                &format!("/entries/{id}/complete"),
                who,
                Some(json!({ "occurrence": "once", "done": done })),
            )
            .await;
    }

    async fn purchase(&self, who: &Account, id: &str) -> InventoryPurchase {
        let path = format!("/spaces/{}/snapshot", self.space);
        let snap: InventorySnapshot = ok(self.app, Method::GET, &path, who, None).await;
        snap.purchases.into_iter().find(|p| p.id == id).unwrap()
    }
}

#[tokio::test]
async fn purchases_to_family_todo_flow() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let (_, bytes) = send_json::<()>(&app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .inventory_features
        .iter()
        .any(|f| f == INVENTORY_FEATURE_PURCHASE_FAMILY));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let alice = create_and_login(&app, &admin.token, "todoalice").await;
    let bob = create_and_login(&app, &admin.token, "todobob").await;
    let carol = create_and_login(&app, &admin.token, "todocarol").await;
    let ctx = Ctx {
        app: &app,
        space: uid(700),
    };
    let _: Value = ok(
        &app,
        Method::POST,
        "/spaces",
        &alice,
        Some(json!({ "id": ctx.space, "name": "采购之家", "rooms": ["厨房"] })),
    )
    .await;
    let invites: Vec<InventoryInvite> = ok(
        &app,
        Method::POST,
        &format!("/spaces/{}/invites", ctx.space),
        &alice,
        Some(json!({ "userIds": [bob.id] })),
    )
    .await;
    let _: Value = ok(
        &app,
        Method::POST,
        &format!("/invites/{}/accept", invites[0].id),
        &bob,
        None,
    )
    .await;
    let snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{}/snapshot", ctx.space),
        &alice,
        None,
    )
    .await;
    let food = &snap
        .categories
        .iter()
        .find(|c| c.name == "食品饮料")
        .unwrap()
        .id;

    // ---------- 发送 ----------
    let milk = ctx
        .add(
            &alice,
            701,
            "牛奶",
            json!({ "quantity": 2, "unit": "盒", "channel": "盒马", "categoryId": food }),
        )
        .await;
    let egg = ctx
        .add(&alice, 702, "鸡蛋", json!({ "categoryId": food }))
        .await;
    let soap = ctx.add(&alice, 703, "肥皂", json!({})).await;
    let todo = uid(710);
    let body = json!({ "id": todo, "ids": [milk, egg, soap], "startDate": "2026-12-30", "userIds": [bob.id] });
    assert_eq!(
        ctx.status("/family-todo", &carol, body.clone()).await,
        StatusCode::NOT_FOUND
    );
    let stranger = json!({ "id": todo, "ids": [milk], "userIds": [carol.id] });
    assert_eq!(
        ctx.status("/family-todo", &alice, stranger).await,
        StatusCode::BAD_REQUEST
    );
    let sent = ctx.post("/family-todo", &alice, body.clone()).await;
    assert_eq!(sent.purchases.len(), 3);
    assert!(sent
        .purchases
        .iter()
        .all(|p| p.family_entry_id.as_deref() == Some(todo.as_str())));
    // 重复提交不会再建一条；换一个 ID 发送同样的东西会被拒绝。
    let again = ctx.post("/family-todo", &alice, body).await;
    assert_eq!((again.seq, again.purchases.len()), (sent.seq, 3));
    assert_eq!(
        ctx.status(
            "/family-todo",
            &bob,
            json!({ "id": uid(711), "ids": [milk] })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let board = ctx.board(&bob).await;
    assert_eq!(board.entries.len(), 1);
    let entry = &board.entries[0];
    assert_eq!(entry.title, "采购：牛奶、鸡蛋、肥皂");
    assert_eq!(entry.people, vec![board.me.clone()]);
    assert_eq!(entry.start_date.as_deref(), Some("2026-12-30"));
    assert_eq!(entry.reminders, vec![-540]);
    assert!(entry
        .note
        .contains("**食品饮料**\n\n- [ ] 牛奶 ×2盒（盒马）\n- [ ] 鸡蛋 ×1"));
    assert!(entry.note.contains("**未分类**\n\n- [ ] 肥皂 ×1"));

    // ---------- 采购页的改动同步到清单 ----------
    let cursor = board.seq;
    let _: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{}/purchases/{egg}", ctx.space),
        &alice,
        Some(json!({ "quantity": 12, "unit": "个" })),
    )
    .await;
    ctx.post("/delete", &alice, json!({ "ids": [soap] })).await;
    let changes: FamilyBoardData = ctx
        .family(Method::GET, &format!("/changes?after={cursor}"), &bob, None)
        .await;
    let entry = &changes.entries[0];
    assert_eq!(entry.title, "采购：牛奶、鸡蛋");
    assert!(entry.note.contains("- [ ] 鸡蛋 ×12个"));
    assert!(!entry.note.contains("肥皂"));
    assert_eq!(entry.note_rev, 2);
    // 只改了与清单无关的字段：待办不变。
    let _: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{}/purchases/{egg}", ctx.space),
        &alice,
        Some(json!({ "needBy": "2026-12-31" })),
    )
    .await;
    assert_eq!(ctx.board(&bob).await.seq, changes.seq);

    // ---------- 勾完成 / 取消完成 ----------
    let before: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{}/snapshot", ctx.space),
        &alice,
        None,
    )
    .await;
    ctx.complete(&bob, &todo, true).await;
    let delta: InventoryChanges = ok(
        &app,
        Method::GET,
        &format!("/spaces/{}/changes?after={}", ctx.space, before.seq),
        &alice,
        None,
    )
    .await;
    assert_eq!(delta.purchases.len(), 2);
    for p in &delta.purchases {
        assert_eq!(p.status, "pending");
        assert!(p.bought_at.is_some());
        assert_eq!(p.bought_by.as_deref(), Some(bob.id.as_str()));
    }
    ctx.complete(&bob, &todo, false).await;
    assert!(ctx.purchase(&alice, &milk).await.bought_at.is_none());

    // ---------- 没买到：离开原来的待办，可以重新发送 ----------
    ctx.complete(&bob, &todo, true).await;
    let back = ctx
        .post("/not-bought", &alice, json!({ "ids": [egg] }))
        .await;
    assert_eq!(back.purchases[0].family_entry_id, None);
    assert_eq!(back.purchases[0].bought_at, None);
    assert!(ctx.purchase(&alice, &milk).await.bought_at.is_some());
    // 已经完成的待办不再改动。
    assert!(ctx.entry(&bob, &todo).await.unwrap().note.contains("鸡蛋"));
    ctx.post("/receive", &alice, json!({ "entries": [{ "id": milk }] }))
        .await;
    assert!(ctx
        .entry(&bob, &todo)
        .await
        .unwrap()
        .note
        .contains("- [ ] 牛奶"));

    // ---------- 全部入库后自动完成 ----------
    let rice = ctx.add(&bob, 704, "大米", json!({ "unit": "袋" })).await;
    let second = uid(712);
    ctx.post(
        "/family-todo",
        &bob,
        json!({ "id": second, "ids": [egg, rice] }),
    )
    .await;
    assert!(ctx.entry(&bob, &second).await.unwrap().reminders.is_empty());
    ctx.post("/receive", &alice, json!({ "entries": [{ "id": egg }] }))
        .await;
    let entry = ctx.entry(&bob, &second).await.unwrap();
    assert!(entry.note.contains("- [x] 鸡蛋 ×12个"));
    assert!(entry.note.contains("- [ ] 大米 ×1袋"));
    assert!(!ctx.is_done(&bob, &second).await);
    ctx.post("/receive", &alice, json!({ "entries": [{ "id": rice }] }))
        .await;
    assert!(ctx.is_done(&bob, &second).await);
    // 重新打开后更正入库记录，不会又被勾掉。
    ctx.complete(&bob, &second, false).await;
    let _: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{}/purchases/{rice}", ctx.space),
        &alice,
        Some(json!({ "paidAmount": 30, "channel": "超市" })),
    )
    .await;
    assert!(!ctx.is_done(&bob, &second).await);

    // ---------- 删除与恢复待办；删光采购项时待办一并删除 ----------
    let tea = ctx.add(&alice, 705, "茶叶", json!({})).await;
    let third = uid(713);
    ctx.post("/family-todo", &alice, json!({ "id": third, "ids": [tea] }))
        .await;
    let _: FamilyMutation = ctx
        .family(
            Method::POST,
            &format!("/entries/{third}/delete"),
            &bob,
            Some(json!({ "scope": "all" })),
        )
        .await;
    assert_eq!(ctx.purchase(&alice, &tea).await.family_entry_id, None);
    let _: FamilyMutation = ctx
        .family(
            Method::POST,
            &format!("/entries/{third}/restore"),
            &bob,
            Some(json!({})),
        )
        .await;
    assert_eq!(
        ctx.purchase(&alice, &tea).await.family_entry_id,
        Some(third.clone())
    );
    ctx.post("/delete", &alice, json!({ "ids": [tea] })).await;
    assert!(ctx.entry(&bob, &third).await.is_none());

    // 个人空间没有家庭待办。
    let spaces: Value = ok(&app, Method::GET, "/spaces", &alice, None).await;
    let personal = spaces["spaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "personal")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("/spaces/{personal}/purchases/family-todo"),
        &alice,
        Some(json!({ "id": uid(714), "ids": [uid(715)] })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 动态：两边都有记录。
    let page: FamilyActivityPage = ctx.family(Method::GET, "/activities", &bob, None).await;
    assert!(page
        .activities
        .iter()
        .any(|a| a.summary.starts_with("从采购清单添加了待办（3 项）")));
    let page: Value = ok(
        &app,
        Method::GET,
        &format!("/spaces/{}/activities", ctx.space),
        &alice,
        None,
    )
    .await;
    let actions: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["action"].as_str())
        .collect();
    for action in ["purchase.family", "purchase.bought", "purchase.reopen"] {
        assert!(actions.contains(&action), "{action}");
    }

    // ---------- 两边同时写：不死锁，也不丢改动 ----------
    let mut ids = Vec::new();
    for n in 0..12 {
        ids.push(
            ctx.add(&alice, 730 + n, &format!("并发{n}"), json!({}))
                .await,
        );
    }
    let last = uid(716);
    ctx.post("/family-todo", &alice, json!({ "id": last, "ids": ids }))
        .await;
    let receive = async {
        for id in &ids {
            ctx.post("/receive", &alice, json!({ "entries": [{ "id": id }] }))
                .await;
        }
    };
    let create = async {
        for n in 0..12 {
            let body = json!({ "id": uid(760 + n), "kind": "todo", "title": format!("家务{n}") });
            let _: FamilyMutation = ctx.family(Method::POST, "/entries", &bob, Some(body)).await;
        }
    };
    let toggle = async {
        for n in 0..12 {
            ctx.complete(&bob, &last, n % 2 == 0).await;
        }
    };
    let add = async {
        for n in 0..12 {
            ctx.add(&bob, 780 + n, &format!("再买{n}"), json!({})).await;
        }
    };
    tokio::join!(receive, create, toggle, add);
    for id in &ids {
        assert_eq!(ctx.purchase(&alice, id).await.status, "received");
    }
}
