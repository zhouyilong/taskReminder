//! v3.2.9 物品管理：个人空间自动创建、创建家庭并移入个人数据、邀请与加入、成员隔离、
//! 位置 / 物品增改删与动态、增量与 410、照片上传与鉴权、跨空间移动、退出带走、解散、清理与删账号。

use axum::body::Body;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use task_reminder_core::console::AdminOverview;
use task_reminder_core::inventory::{
    InventoryActivityPage, InventoryChanges, InventoryInvite, InventoryMutation, InventorySnapshot,
    InventorySpace, InventorySpaceList, InventoryTrash, InventoryUploadedFile, InventoryUser,
    INVENTORY_FEATURE_CORE,
};
use task_reminder_core::kinds::UserRole;
use task_reminder_core::protocol::{AdminCreateUserRequest, HealthResponse};

use super::*;

mod family_todo;
mod purchase;

const BOUNDARY: &str = "inventory-test-boundary";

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
            password: "InvPass123!".to_string(),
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
    login(app, username, "InvPass123!").await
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
        &format!("/api/v1/inventory{path}"),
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
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"p.webp\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n"
        )
        .bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").bytes());
    let req = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/inventory/files")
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
    format!("00000000-0000-4000-8000-{n:012}")
}

#[tokio::test]
async fn inventory_spaces_items_and_family_flow() {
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
        .inventory_features
        .iter()
        .any(|f| f == INVENTORY_FEATURE_CORE));
    assert_eq!(health.inventory_photo_max_bytes, Some(256 * 1024));

    let admin = login(&app, "admin", "AdminPass123!").await;
    let alice = create_and_login(&app, &admin.token, "invalice").await;
    let bob = create_and_login(&app, &admin.token, "invbob").await;
    let carol = create_and_login(&app, &admin.token, "invcarol").await;

    // ---------- 个人空间：自动创建且唯一 ----------
    let list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &alice, None).await;
    assert_eq!(list.spaces.len(), 1);
    let personal = list.spaces[0].clone();
    assert_eq!(personal.kind, "personal");
    let again: InventorySpaceList = ok(&app, Method::GET, "/spaces", &alice, None).await;
    assert_eq!(again.spaces[0].id, personal.id);
    let snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{}/snapshot", personal.id),
        &alice,
        None,
    )
    .await;
    assert_eq!(snap.categories.len(), 12);

    // 个人空间里建一个位置与物品，之后整体移入家庭。
    let p = &personal.id;
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{p}/locations"),
        &alice,
        Some(json!({ "id": uid(1), "name": "书桌", "kind": "furniture" })),
    )
    .await;
    let made: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{p}/items"),
        &alice,
        Some(json!({ "id": uid(2), "name": "护照", "locationId": uid(1), "expireDate": "2027-01-08" })),
    )
    .await;
    let personal_cursor = made.seq;
    // 重复提交幂等。
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("/spaces/{p}/items"),
        &alice,
        Some(json!({ "id": uid(2), "name": "护照" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    // 其他人看不到个人空间。
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{p}/snapshot"),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // ---------- 创建家庭并移入个人数据 ----------
    let fid = uid(100);
    let family: InventorySpace = ok(
        &app,
        Method::POST,
        "/spaces",
        &alice,
        Some(json!({ "id": fid, "name": "我家", "rooms": ["客厅", "主卧", "书桌"], "importPersonal": true })),
    )
    .await;
    assert_eq!(family.kind, "family");
    assert_eq!(family.my_role, "owner");
    assert_eq!(family.item_count, 1);
    let snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/snapshot"),
        &alice,
        None,
    )
    .await;
    // 书桌已存在，不重复创建；客厅、主卧新建。
    assert_eq!(snap.locations.len(), 3);
    assert_eq!(
        snap.items[0].owner_user_id.as_deref(),
        Some(alice.id.as_str())
    );
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{p}/changes?after={personal_cursor}"),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::GONE, "个人空间旧游标须重新加载");
    let master = snap
        .locations
        .iter()
        .find(|l| l.name == "主卧")
        .unwrap()
        .id
        .clone();

    // ---------- 邀请 ----------
    let hits: Vec<InventoryUser> = ok(
        &app,
        Method::GET,
        &format!("/users?q=invb&spaceId={fid}"),
        &alice,
        None,
    )
    .await;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, bob.id);
    let invites: Vec<InventoryInvite> = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/invites"),
        &alice,
        Some(json!({ "userIds": [bob.id, carol.id] })),
    )
    .await;
    assert_eq!(invites.len(), 2);
    // 重复邀请跳过。
    let again: Vec<InventoryInvite> = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/invites"),
        &alice,
        Some(json!({ "userIds": [bob.id] })),
    )
    .await;
    assert!(again.is_empty());
    let bob_list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &bob, None).await;
    assert_eq!(bob_list.invites.len(), 1);
    let bob_invite = bob_list.invites[0].id.clone();
    // 未加入前看不到家庭。
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/snapshot"),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let carol_list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &carol, None).await;
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("/invites/{}/decline", carol_list.invites[0].id),
        &carol,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    // 别人的邀请不能代为接受。
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("/invites/{bob_invite}/accept"),
        &carol,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let joined: InventorySpace = ok(
        &app,
        Method::POST,
        &format!("/invites/{bob_invite}/accept"),
        &bob,
        None,
    )
    .await;
    assert_eq!(joined.my_role, "member");
    assert_eq!(joined.member_count, 2);
    // 成员不能邀请。
    let (st, _) = call(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/invites"),
        &bob,
        Some(json!({ "userIds": [carol.id] })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // ---------- 成员增改物品，增量与动态 ----------
    let cursor = joined.seq;
    let wardrobe = uid(200);
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/locations"),
        &bob,
        Some(json!({ "id": wardrobe, "parentId": master, "name": "衣柜", "kind": "furniture" })),
    )
    .await;
    let quilt = uid(201);
    let made: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items"),
        &bob,
        Some(json!({ "id": quilt, "name": "冬季被芯", "locationId": wardrobe, "quantity": 1, "unit": "条" })),
    )
    .await;
    assert_eq!(made.items[0].owner_user_id, None);
    let changes: InventoryChanges = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/changes?after={cursor}"),
        &alice,
        None,
    )
    .await;
    assert_eq!(changes.locations.len(), 1);
    assert_eq!(changes.items.len(), 1);
    assert_eq!(changes.members.len(), 2);

    let patched: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &alice,
        Some(json!({ "quantity": 2, "ownerUserId": bob.id })),
    )
    .await;
    assert_eq!(patched.items[0].quantity, 2.0);
    let moved: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &alice,
        Some(json!({ "locationId": master })),
    )
    .await;
    assert_eq!(moved.items[0].location_id.as_deref(), Some(master.as_str()));
    // 借出必须写对象；归属必须是成员。
    let (st, _) = call(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &alice,
        Some(json!({ "status": "lent" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &alice,
        Some(json!({ "ownerUserId": carol.id })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let history: InventoryActivityPage = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/activities?targetId={quilt}"),
        &bob,
        None,
    )
    .await;
    let actions: Vec<&str> = history.items.iter().map(|a| a.action.as_str()).collect();
    assert_eq!(actions, vec!["item.move", "item.update", "item.create"]);
    assert!(history.items[0].summary.contains("主卧 › 衣柜 → 主卧"));
    assert!(history.items[1].summary.contains("数量 1条 → 2条"));

    // 经桌面端本地接口写入（X-Client-Source: local-api）时，动态里标注“经本地 AI”。
    let req = Request::builder()
        .method(Method::PATCH)
        .uri(format!("/api/v1/inventory/spaces/{fid}/items/{quilt}"))
        .header(header::AUTHORIZATION, format!("Bearer {}", alice.token))
        .header(header::CONTENT_TYPE, "application/json")
        .header("X-Client-Source", "local-api")
        .body(Body::from(json!({ "note": "AI 记录" }).to_string()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let history: InventoryActivityPage = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/activities?targetId={quilt}"),
        &bob,
        None,
    )
    .await;
    assert!(
        history.items[0].summary.ends_with(" · 经本地 AI"),
        "{}",
        history.items[0].summary
    );
    assert!(!history.items[1].summary.contains("经本地 AI"));

    // 位置不能移到自己里面。
    let (st, _) = call(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/locations/{master}"),
        &alice,
        Some(json!({ "parentId": wardrobe })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 批量移到衣柜，再删除衣柜（里面的东西移到上一级）。
    let batch: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items/batch"),
        &alice,
        Some(json!({ "ids": [quilt, uid(2)], "locationId": wardrobe, "addTags": ["换季"] })),
    )
    .await;
    assert_eq!(batch.items.len(), 2);
    let removed: InventoryMutation = ok(
        &app,
        Method::DELETE,
        &format!("/spaces/{fid}/locations/{wardrobe}?mode=lift"),
        &alice,
        None,
    )
    .await;
    assert!(removed
        .items
        .iter()
        .all(|i| i.location_id.as_deref() == Some(master.as_str())));

    // ---------- 回收站 ----------
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items/delete"),
        &bob,
        Some(json!({ "ids": [quilt] })),
    )
    .await;
    let trash: InventoryTrash = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/trash"),
        &alice,
        None,
    )
    .await;
    assert_eq!(trash.items.len(), 1);
    assert_eq!(trash.locations.len(), 1);
    let restored: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items/restore"),
        &alice,
        Some(json!({ "ids": [quilt] })),
    )
    .await;
    assert!(restored.items[0].deleted_at.is_none());

    // ---------- 照片 ----------
    let big = webp(4000);
    let thumb = webp(300);
    let (st, body) = upload(&app, &bob, &big, &sha_hex(&big)).await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let file: InventoryUploadedFile = parse_json(&body);
    assert_eq!(file.mime, "image/webp");
    let (st, _) = upload(&app, &bob, &big, &sha_hex(&big)).await;
    assert_eq!(st, StatusCode::OK);
    let (st, _) = upload(&app, &bob, &thumb, &sha_hex(&big)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "哈希不符");
    let gif = b"GIF89a-not-allowed".to_vec();
    let (st, _) = upload(&app, &bob, &gif, &sha_hex(&gif)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let too_big = webp(300 * 1024);
    let (st, _) = upload(&app, &bob, &too_big, &sha_hex(&too_big)).await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    let hash = sha_hex(&thumb);
    let (one, two) = tokio::join!(
        upload(&app, &bob, &thumb, &hash),
        upload(&app, &alice, &thumb, &hash)
    );
    for (status, body) in [&one, &two] {
        assert_eq!(
            parse_json::<InventoryUploadedFile>(body).deduplicated,
            *status == StatusCode::OK
        );
    }
    let mut statuses = [one.0, two.0];
    statuses.sort();
    assert_eq!(statuses, [StatusCode::OK, StatusCode::CREATED]);
    let path = config
        .inventory_files_storage_dir
        .join(&hash[..2])
        .join(&hash);
    assert_eq!(std::fs::read(&path).unwrap(), thumb);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_files")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2, "大图与缩略图各存一份");
    let found: InventoryUploadedFile = ok(
        &app,
        Method::POST,
        "/files/lookup",
        &alice,
        Some(json!({ "sha256": sha_hex(&thumb), "size": thumb.len() })),
    )
    .await;
    assert!(found.deduplicated);
    // 引用未上传的照片被拒绝。
    let (st, _) = call(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &bob,
        Some(json!({ "photos": [{ "sha256": "c".repeat(64), "thumb": sha_hex(&thumb) }] })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let _: InventoryMutation = ok(
        &app,
        Method::PATCH,
        &format!("/spaces/{fid}/items/{quilt}"),
        &bob,
        Some(json!({ "photos": [{ "sha256": sha_hex(&big), "thumb": sha_hex(&thumb), "width": 1280, "height": 960 }] })),
    )
    .await;
    let (st, bytes) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/files/{}", sha_hex(&big)),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bytes, big);
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/files/{}", sha_hex(&big)),
        &carol,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    // 自己个人空间没有引用这张照片。
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{p}/files/{}", sha_hex(&big)),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // ---------- 跨空间移动：家庭 → bob 的个人空间 ----------
    let bob_spaces: InventorySpaceList = ok(&app, Method::GET, "/spaces", &bob, None).await;
    let bob_personal = bob_spaces
        .spaces
        .iter()
        .find(|s| s.kind == "personal")
        .unwrap()
        .id
        .clone();
    let moved: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items/transfer"),
        &bob,
        Some(json!({ "ids": [quilt], "targetSpaceId": bob_personal })),
    )
    .await;
    assert!(moved.items[0].deleted_at.is_some(), "源空间留下墓碑");
    let bob_snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{bob_personal}/snapshot"),
        &bob,
        None,
    )
    .await;
    assert_eq!(bob_snap.items.len(), 1);
    assert_eq!(bob_snap.items[0].photos.len(), 1);
    assert_eq!(bob_snap.items[0].owner_user_id, None);
    let trash: InventoryTrash = ok(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/trash"),
        &alice,
        None,
    )
    .await;
    assert!(
        trash.items.iter().all(|i| i.id != quilt),
        "移走的物品不进回收站"
    );
    // 照片随行：bob 能在个人空间下载。
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{bob_personal}/files/{}", sha_hex(&thumb)),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // ---------- 退出带走归属于自己的物品 ----------
    let _: InventoryMutation = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fid}/items"),
        &bob,
        Some(json!({ "id": uid(300), "name": "吉他", "ownerUserId": bob.id })),
    )
    .await;
    let (st, _) = call(
        &app,
        Method::DELETE,
        &format!("/spaces/{fid}/members/{}?takeItems=true", alice.id),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST, "管理员不能直接退出");
    let (st, _) = call(
        &app,
        Method::DELETE,
        &format!("/spaces/{fid}/members/{}?takeItems=true", bob.id),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let bob_snap: InventorySnapshot = ok(
        &app,
        Method::GET,
        &format!("/spaces/{bob_personal}/snapshot"),
        &bob,
        None,
    )
    .await;
    assert_eq!(bob_snap.items.len(), 2);
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/snapshot"),
        &bob,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // ---------- 后台统计与账号所在家庭 ----------
    let (st, bytes) = send_json::<()>(
        &app,
        Method::GET,
        "/api/v1/admin/overview",
        Some(&admin.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let overview: AdminOverview = parse_json(&bytes);
    let stats = overview.inventory.unwrap();
    assert_eq!(stats.family_spaces, 1);
    assert_eq!(stats.photo_files, 2);

    // ---------- 清理：过期墓碑推进 min_seq ----------
    let spaces_now: InventorySpaceList = ok(&app, Method::GET, "/spaces", &alice, None).await;
    let family_now = spaces_now.spaces.into_iter().find(|s| s.id == fid).unwrap();
    sqlx::query("UPDATE inventory_items SET deleted_at = '2000-01-01' WHERE space_id = ? AND deleted_at IS NOT NULL")
        .bind(&fid)
        .execute(&pool)
        .await
        .unwrap();
    // 已跨空间复用的照片即使很久没上传也不能删，只有无引用且超时的文件应当清理。
    let unused = webp(167);
    let unused_hash = sha_hex(&unused);
    assert_eq!(
        upload(&app, &alice, &unused, &unused_hash).await.0,
        StatusCode::CREATED
    );
    sqlx::query("UPDATE inventory_files SET last_uploaded_at = '2000-01-01'")
        .execute(&pool)
        .await
        .unwrap();
    task_reminder_server::routes::inventory::run_cleanup(&pool, &config)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), thumb);
    assert!(!config
        .inventory_files_storage_dir
        .join(&unused_hash[..2])
        .join(&unused_hash)
        .exists());
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM inventory_files")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/changes?after={}", cursor),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::GONE);
    let (st, _) = call(
        &app,
        Method::GET,
        &format!("/spaces/{fid}/changes?after={}", family_now.seq),
        &alice,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // ---------- 解散 ----------
    let (st, _) = call(
        &app,
        Method::DELETE,
        &format!("/spaces/{fid}"),
        &alice,
        Some(json!({ "confirmName": "别家" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = call(
        &app,
        Method::DELETE,
        &format!("/spaces/{fid}"),
        &alice,
        Some(json!({ "confirmName": "我家" })),
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &alice, None).await;
    assert_eq!(list.spaces.len(), 1);

    // ---------- 删除账号：管理的家庭转给最早加入的成员 ----------
    let fam2 = uid(400);
    let _: InventorySpace = ok(
        &app,
        Method::POST,
        "/spaces",
        &carol,
        Some(json!({ "id": fam2, "name": "爸妈家" })),
    )
    .await;
    let invites: Vec<InventoryInvite> = ok(
        &app,
        Method::POST,
        &format!("/spaces/{fam2}/invites"),
        &carol,
        Some(json!({ "userIds": [alice.id] })),
    )
    .await;
    let _: InventorySpace = ok(
        &app,
        Method::POST,
        &format!("/invites/{}/accept", invites[0].id),
        &alice,
        None,
    )
    .await;
    let (st, _) = send_json::<()>(
        &app,
        Method::DELETE,
        &format!("/api/v1/admin/users/{}", carol.id),
        Some(&admin.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let list: InventorySpaceList = ok(&app, Method::GET, "/spaces", &alice, None).await;
    let inherited = list.spaces.iter().find(|s| s.id == fam2).unwrap();
    assert_eq!(inherited.my_role, "owner");
    assert_eq!(inherited.member_count, 1);
}
