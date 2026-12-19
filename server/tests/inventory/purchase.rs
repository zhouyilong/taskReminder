//! v3.2.24 采购：增改删、库存不足自动加入（只在变缺时加一次）、入库合并到已有物品与新建物品、
//! 位置默认与指定、重复入库幂等、增量与快照、家庭成员可见。

use serde_json::json;
use task_reminder_core::inventory::{
    InventoryChanges, InventoryMutation, InventorySnapshot, InventorySpaceList,
    INVENTORY_FEATURE_PURCHASE,
};
use task_reminder_core::protocol::HealthResponse;

use super::*;

#[tokio::test]
async fn inventory_purchases_flow() {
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
        .any(|f| f == INVENTORY_FEATURE_PURCHASE));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let alice = create_and_login(&app, &admin.token, "buyalice").await;
    let bob = create_and_login(&app, &admin.token, "buybob").await;

    let fid = uid(500);
    let _: serde_json::Value = ok(
        &app,
        Method::POST,
        "/spaces",
        &alice,
        Some(json!({ "id": fid, "name": "采购之家", "rooms": ["厨房"] })),
    )
    .await;
    let snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/snapshot"),
        &alice,
        None,
    )
    .await;
    assert!(snap.purchases.is_empty());
    let kitchen = snap.locations[0].id.clone();
    let food = snap
        .categories
        .iter()
        .find(|c| c.name == "食品饮料")
        .unwrap()
        .id
        .clone();
    let s = format!("/spaces/{fid}");

    // ---------- 库存不足：从不缺变为缺时自动加入一次 ----------
    let milk = uid(501);
    let made: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/items"),
        &alice,
        Some(
            json!({ "id": milk, "name": "牛奶", "quantity": 5, "unit": "盒", "minQuantity": 2,
                     "locationId": kitchen, "categoryId": food, "price": 6.5 }),
        ),
    )
    .await;
    assert!(made.purchases.is_empty());
    let used: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/items/{milk}"),
        &alice,
        Some(json!({ "quantity": 2 })),
    )
    .await;
    assert_eq!(used.purchases.len(), 1);
    let auto = used.purchases[0].clone();
    assert_eq!(auto.source, "lowstock");
    assert_eq!(auto.item_id.as_deref(), Some(milk.as_str()));
    assert_eq!(auto.quantity, 2.0);
    assert_eq!(auto.unit, "盒");
    assert_eq!(auto.est_price, Some(6.5));
    assert_eq!(auto.location_id.as_deref(), Some(kitchen.as_str()));
    // 继续减少：已有待购买的，不再加。
    let again: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/items/{milk}"),
        &alice,
        Some(json!({ "quantity": 1 })),
    )
    .await;
    assert!(again.purchases.is_empty());
    // 删掉自动加入的项后，改别的字段不会再加回来。
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases/delete"),
        &alice,
        Some(json!({ "ids": [auto.id] })),
    )
    .await;
    let note: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/items/{milk}"),
        &alice,
        Some(json!({ "note": "全脂" })),
    )
    .await;
    assert!(note.purchases.is_empty());
    // 标为“已用完”的批量修改也会触发（先补到不缺）。
    let _: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/items/{milk}"),
        &alice,
        Some(json!({ "quantity": 4 })),
    )
    .await;
    let batch: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/items/batch"),
        &alice,
        Some(json!({ "ids": [milk], "status": "used_up" })),
    )
    .await;
    assert_eq!(batch.purchases.len(), 1);
    let restock = batch.purchases[0].clone();

    // ---------- 手动新建、幂等、修改与校验 ----------
    let towel = uid(510);
    let created: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &alice,
        Some(
            json!({ "id": towel, "name": "毛巾", "quantity": 2, "unit": "条", "estPrice": 19.9,
                     "channel": "京东", "link": "https://item.jd.com/1.html", "categoryId": food,
                     "assigneeUserId": alice.id, "needBy": "2026-12-25" }),
        ),
    )
    .await;
    assert_eq!(created.purchases[0].status, "pending");
    assert_eq!(created.purchases[0].source, "manual");
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &alice,
        Some(json!({ "id": towel, "name": "毛巾" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &alice,
        Some(json!({ "id": uid(511), "name": "坏链接", "link": "javascript:alert(1)" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &alice,
        Some(json!({ "id": uid(512), "name": "陌生人买", "assigneeUserId": bob.id })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let patched: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/purchases/{towel}"),
        &alice,
        Some(json!({ "quantity": 3, "estPrice": null, "assigneeUserId": null })),
    )
    .await;
    let p = &patched.purchases[0];
    assert_eq!(p.quantity, 3.0);
    assert_eq!(p.est_price, None);
    assert_eq!(p.assignee_user_id, None);
    // 非成员看不到。
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &bob,
        Some(json!({ "id": uid(513), "name": "偷偷买" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // ---------- 入库：补货合并 + 新建物品（默认位置 / 未放置） ----------
    let cursor = patched.seq;
    let received: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases/receive"),
        &alice,
        Some(json!({
            "purchaseDate": "2026-12-18",
            "entries": [
                { "id": restock.id, "quantity": 6, "paidAmount": 33, "expireDate": "2027-01-10" },
                { "id": towel, "paidAmount": 45, "locationId": null }
            ]
        })),
    )
    .await;
    assert_eq!(received.purchases.len(), 2);
    assert!(received.purchases.iter().all(|p| p.status == "received"));
    let milk_row = received.items.iter().find(|i| i.id == milk).unwrap();
    assert_eq!(milk_row.quantity, 10.0);
    assert_eq!(milk_row.status, "stored");
    assert_eq!(milk_row.price, Some(5.5));
    assert_eq!(milk_row.purchase_date.as_deref(), Some("2026-12-18"));
    assert_eq!(milk_row.expire_date.as_deref(), Some("2027-01-10"));
    assert_eq!(milk_row.location_id.as_deref(), Some(kitchen.as_str()));
    let towel_row = received.items.iter().find(|i| i.name == "毛巾").unwrap();
    assert_eq!(towel_row.quantity, 3.0);
    assert_eq!(towel_row.unit, "条");
    assert_eq!(towel_row.price, Some(15.0));
    assert_eq!(towel_row.location_id, None);
    assert_eq!(towel_row.category_id.as_deref(), Some(food.as_str()));
    let towel_purchase = received.purchases.iter().find(|p| p.id == towel).unwrap();
    assert_eq!(
        towel_purchase.received_item_id.as_deref(),
        Some(towel_row.id.as_str())
    );
    assert_eq!(towel_purchase.paid_amount, Some(45.0));
    // 重复入库：不再加数量。
    let repeat: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases/receive"),
        &alice,
        Some(json!({ "entries": [{ "id": towel }] })),
    )
    .await;
    assert!(repeat.items.is_empty());
    // 已入库的只能改实付等记录字段。
    let (st, _) = call(
        &app,
        Method::PATCH,
        &format!("{s}/purchases/{towel}"),
        &alice,
        Some(json!({ "quantity": 9 })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let fixed: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("{s}/purchases/{towel}"),
        &alice,
        Some(json!({ "paidAmount": 42, "channel": "超市" })),
    )
    .await;
    assert_eq!(fixed.purchases[0].paid_amount, Some(42.0));

    // 计划位置：新物品默认放到计划位置。
    let rice = uid(520);
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases"),
        &alice,
        Some(json!({ "id": rice, "name": "大米", "quantity": 1, "unit": "袋", "locationId": kitchen })),
    )
    .await;
    let got: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("{s}/purchases/receive"),
        &alice,
        Some(json!({ "entries": [{ "id": rice }] })),
    )
    .await;
    assert_eq!(got.items[0].location_id.as_deref(), Some(kitchen.as_str()));
    assert!(got.items[0].purchase_date.is_some());

    // ---------- 增量、快照与动态 ----------
    let changes: InventoryChanges = ok(
        &app,
        Method::GET,
        &format!("{s}/changes?after={cursor}"),
        &alice,
        None,
    )
    .await;
    assert!(changes.purchases.iter().any(|p| p.id == towel));
    let snap: InventorySnapshot =
        ok(&app, Method::GET, &format!("{s}/snapshot"), &alice, None).await;
    // 删除的自动项不在快照里；入库记录在。
    assert!(!snap.purchases.iter().any(|p| p.id == auto.id));
    assert_eq!(
        snap.purchases
            .iter()
            .filter(|p| p.status == "received")
            .count(),
        3
    );
    let changes_all: InventoryChanges = ok(
        &app,
        Method::GET,
        &format!("{s}/changes?after=0"),
        &alice,
        None,
    )
    .await;
    assert!(changes_all
        .purchases
        .iter()
        .any(|p| p.id == auto.id && p.deleted_at.is_some()));
    let page: serde_json::Value =
        ok(&app, Method::GET, &format!("{s}/activities"), &alice, None).await;
    let actions: Vec<&str> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["action"].as_str())
        .collect();
    assert!(actions.contains(&"purchase.auto"));
    assert!(actions.contains(&"item.purchase"));
    assert!(actions.contains(&"purchase.create"));

    // 家庭成员能看到采购。
    let _: serde_json::Value = ok(
        &app,
        Method::POST,
        &format!("{s}/invites"),
        &alice,
        Some(json!({ "userIds": [bob.id] })),
    )
    .await;
    let list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &bob, None).await;
    let invite = list.invites[0].id.clone();
    let _: serde_json::Value = ok(
        &app,
        Method::POST,
        &format!("/invites/{invite}/accept"),
        &bob,
        None,
    )
    .await;
    let bob_snap: InventorySnapshot =
        ok(&app, Method::GET, &format!("{s}/snapshot"), &bob, None).await;
    assert_eq!(bob_snap.purchases.len(), snap.purchases.len());
}
