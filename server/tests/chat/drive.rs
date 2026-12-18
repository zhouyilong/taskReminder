//! v3.2.18：微盘（权限、存入、整理、回收站、容量与聊天文件）。

use task_reminder_core::chat::{ChatConversationKind, ChatSearchPage};
use task_reminder_core::console::AdminChatFileStats;
use task_reminder_core::drive::{
    DriveMutation, DriveNode, DriveSnapshot, DriveSpace, CHAT_FEATURE_DRIVE, MAX_DEPTH,
};
use task_reminder_core::protocol::HealthResponse;
use task_reminder_server::routes::chat::purge_drive_trash;

use super::files::{png, raw};
use super::*;

impl Chat {
    async fn drive(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        send_json(
            &self.app,
            method,
            &format!("/api/v1/drive{path}"),
            Some(&who.token),
            body.as_ref(),
        )
        .await
    }

    async fn drive_ok<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> T {
        let (status, bytes) = self.drive(method, path, who, body).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path} -> {}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    async fn post(&self, who: &Account, key: &str, path: &str, body: Value) -> StatusCode {
        self.drive(
            Method::POST,
            &format!("/spaces/{key}{path}"),
            who,
            Some(body),
        )
        .await
        .0
    }

    async fn post_ok(&self, who: &Account, key: &str, path: &str, body: Value) -> DriveMutation {
        self.drive_ok(
            Method::POST,
            &format!("/spaces/{key}{path}"),
            who,
            Some(body),
        )
        .await
    }

    async fn folder(&self, who: &Account, key: &str, parent: Option<&str>, name: &str) -> String {
        self.post_ok(
            who,
            key,
            "/folders",
            json!({ "parentId": parent, "name": name }),
        )
        .await
        .ids
        .remove(0)
    }

    async fn add(
        &self,
        who: &Account,
        key: &str,
        parent: Option<&str>,
        name: &str,
        bytes: &[u8],
    ) -> String {
        let file = self.uploaded(who, name, bytes).await;
        self.post_ok(
            who,
            key,
            "/files",
            json!({ "parentId": parent, "files": [{ "fileId": file.id, "name": name }] }),
        )
        .await
        .ids
        .remove(0)
    }

    async fn snapshot(&self, who: &Account, key: &str) -> DriveSnapshot {
        self.drive_ok(Method::GET, &format!("/spaces/{key}/snapshot"), who, None)
            .await
    }

    async fn trash(&self, who: &Account, key: &str) -> Vec<DriveNode> {
        self.drive_ok(Method::GET, &format!("/spaces/{key}/trash"), who, None)
            .await
    }

    pub(super) async fn drive_group(&self, owner: &Account, members: &[&Account]) -> String {
        let ids: Vec<&str> = members.iter().map(|m| m.id.as_str()).collect();
        self.ok::<ChatConversationSummary>(
            Method::POST,
            "/conversations/group",
            owner,
            Some(json!({ "name": "项目组", "memberIds": ids })),
        )
        .await
        .id
    }

    pub(super) async fn file_message(
        &self,
        who: &Account,
        conversation: &str,
        name: &str,
        bytes: &[u8],
        kind: &str,
    ) -> ChatMessage {
        let file = self.uploaded(who, name, bytes).await;
        let (status, body) = self.send_file(who, conversation, &file, kind).await;
        assert_eq!(status, StatusCode::OK);
        parse_json(&body)
    }
}

fn node<'a>(snapshot: &'a DriveSnapshot, id: &str) -> &'a DriveNode {
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("应在微盘中")
}

async fn next_drive_event(subscription: &mut Subscription) -> (String, i64) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(3), subscription.recv())
            .await
            .expect("应收到微盘事件")
            .unwrap();
        if let ServerEvent::Drive(payload) = event {
            return (payload.key, payload.version);
        }
    }
}

#[tokio::test]
async fn personal_drive_is_private_and_organizes_files() {
    chat_test!(ctx);
    let Chat { alice, bob, .. } = &ctx;
    let (_, _, body) = raw(
        &ctx.app,
        Method::GET,
        "/api/v1/health",
        &alice.token,
        None,
        vec![],
    )
    .await;
    let health: HealthResponse = parse_json(&body);
    assert!(health.chat_features.iter().any(|f| f == CHAT_FEATURE_DRIVE));

    let mut events = ctx.listen(alice);
    let mut others = ctx.listen(bob);
    let contracts = ctx.folder(alice, "personal", None, "合同").await;
    assert_eq!(
        next_drive_event(&mut events).await,
        ("personal".to_string(), 1)
    );
    assert_silent(&mut others).await;
    assert_eq!(
        ctx.post(alice, "personal", "/folders", json!({ "name": "合同" }))
            .await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        ctx.post(alice, "personal", "/folders", json!({ "name": "a/b" }))
            .await,
        StatusCode::BAD_REQUEST
    );

    let first = ctx.add(alice, "personal", None, "a.txt", b"one").await;
    let second = ctx.add(alice, "personal", None, "a.txt", b"two").await;
    let snapshot = ctx.snapshot(alice, "personal").await;
    assert_eq!(node(&snapshot, &first).name, "a.txt");
    assert_eq!(node(&snapshot, &second).name, "a (1).txt", "重名自动加序号");
    assert_eq!(
        (snapshot.space.file_count, snapshot.space.used_bytes),
        (2, 6)
    );

    // 重命名撞名报错，移动撞名改名。
    let (status, _) = ctx
        .drive(
            Method::PATCH,
            &format!("/spaces/personal/nodes/{second}"),
            alice,
            Some(json!({ "name": "A.TXT" })),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    ctx.post_ok(
        alice,
        "personal",
        "/nodes/move",
        json!({ "ids": [first, second], "parentId": contracts }),
    )
    .await;
    let snapshot = ctx.snapshot(alice, "personal").await;
    assert!([&first, &second]
        .iter()
        .all(|id| node(&snapshot, id).parent_id.as_deref() == Some(contracts.as_str())));

    // 不能移进自己的下级，也不能超过层级上限。
    let inner = ctx
        .folder(alice, "personal", Some(&contracts), "2026")
        .await;
    assert_eq!(
        ctx.post(
            alice,
            "personal",
            "/nodes/move",
            json!({ "ids": [contracts], "parentId": inner })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let mut deepest = ctx.folder(alice, "personal", None, "层1").await;
    for level in 2..=MAX_DEPTH {
        deepest = ctx
            .folder(alice, "personal", Some(&deepest), &format!("层{level}"))
            .await;
    }
    assert_eq!(
        ctx.post(
            alice,
            "personal",
            "/folders",
            json!({ "parentId": deepest, "name": "太深" })
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.post(
            alice,
            "personal",
            "/nodes/move",
            json!({ "ids": [contracts], "parentId": deepest })
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 别人的“我的微盘”与这里无关，也下载不到。
    assert!(ctx.snapshot(bob, "personal").await.nodes.is_empty());
    let path = format!("/spaces/personal/nodes/{first}/file");
    assert_eq!(
        ctx.drive(Method::GET, &path, bob, None).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, bytes) = ctx.drive(Method::GET, &path, alice, None).await;
    assert_eq!((status, bytes.as_slice()), (StatusCode::OK, &b"one"[..]));
}

#[tokio::test]
async fn conversation_drive_follows_membership_and_roles() {
    chat_test!(ctx);
    let Chat {
        admin,
        alice,
        bob,
        carol,
        ..
    } = &ctx;
    let group = ctx.drive_group(alice, &[bob]).await;
    assert_eq!(
        ctx.drive(
            Method::GET,
            &format!("/spaces/{group}/snapshot"),
            carol,
            None
        )
        .await
        .0,
        ctx.status(
            Method::GET,
            &format!("/conversations/{group}/messages"),
            carol,
            None
        )
        .await,
        "与聊天接口的非成员处理一致"
    );

    let mut events = ctx.listen(bob);
    let of_alice = ctx.add(alice, &group, None, "方案.docx", b"plan").await;
    assert_eq!(next_drive_event(&mut events).await.0, group);
    let of_bob = ctx.add(bob, &group, None, "记录.txt", b"notes").await;

    let seen = ctx.snapshot(bob, &group).await;
    assert_eq!(
        seen.space.conversation_kind,
        Some(ChatConversationKind::Group)
    );
    assert!(!node(&seen, &of_alice).can_manage);
    assert!(node(&seen, &of_bob).can_manage);

    // 成员不能动别人的文件，哪怕放在自己的文件夹里一起删。
    assert_eq!(
        ctx.post(bob, &group, "/nodes/delete", json!({ "ids": [of_alice] }))
            .await,
        StatusCode::FORBIDDEN
    );
    let folder = ctx.folder(bob, &group, None, "资料").await;
    ctx.post_ok(
        alice,
        &group,
        "/nodes/move",
        json!({ "ids": [of_alice], "parentId": folder }),
    )
    .await;
    assert_eq!(
        ctx.post(bob, &group, "/nodes/delete", json!({ "ids": [folder] }))
            .await,
        StatusCode::FORBIDDEN
    );
    // 群主可以管理全部。
    ctx.post_ok(alice, &group, "/nodes/delete", json!({ "ids": [of_bob] }))
        .await;

    // 公共大厅：普通成员只管自己的，管理员管理全部。
    let lobby = "public-lobby";
    let shared = ctx.add(bob, lobby, None, "通知.txt", b"hi").await;
    assert_eq!(
        ctx.post(alice, lobby, "/nodes/delete", json!({ "ids": [shared] }))
            .await,
        StatusCode::FORBIDDEN
    );
    ctx.post_ok(admin, lobby, "/nodes/delete", json!({ "ids": [shared] }))
        .await;

    // 私聊双方都能管理。
    let direct = ctx.direct(alice, bob).await.id;
    let file = ctx.add(alice, &direct, None, "x.txt", b"x").await;
    ctx.post_ok(bob, &direct, "/nodes/delete", json!({ "ids": [file] }))
        .await;

    let spaces: Vec<DriveSpace> = ctx.drive_ok(Method::GET, "/spaces", bob, None).await;
    assert_eq!(spaces[0].key, "personal");
    let space = spaces.iter().find(|space| space.key == group).unwrap();
    assert_eq!((space.name.as_str(), space.file_count), ("项目组", 1));

    // 解散群后微盘一并删除。
    let (status, _) = ctx
        .call(
            Method::DELETE,
            &format!("/conversations/{group}"),
            alice,
            None,
        )
        .await;
    assert!(status.is_success(), "{status}");
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM drive_spaces WHERE conversation_id=?")
        .bind(&group)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

#[tokio::test]
async fn saves_from_chat_outlive_the_message() {
    chat_test!(ctx);
    let Chat {
        admin,
        alice,
        bob,
        carol,
        ..
    } = &ctx;
    let group = ctx.drive_group(alice, &[bob]).await;
    let photo = ctx
        .file_message(alice, &group, "现场.png", &png(64), "image")
        .await;
    let report = ctx
        .file_message(bob, &group, "周报.pdf", b"%PDF-1", "file")
        .await;
    ctx.send(alice, &group, "普通消息").await;

    let source = |message: &ChatMessage| json!({ "type": "message", "conversationId": message.conversation_id, "messageId": message.id });
    let import = |messages: &[&ChatMessage]| json!({ "sources": messages.iter().map(|m| source(m)).collect::<Vec<_>>() });
    // 看不到会话的人不能借存入微盘拿到文件。
    assert!(!ctx
        .post(carol, "personal", "/import", import(&[&photo]))
        .await
        .is_success());

    let saved = ctx
        .post_ok(bob, "personal", "/import", import(&[&photo, &report]))
        .await;
    let snapshot = ctx.snapshot(bob, "personal").await;
    let kept = node(&snapshot, &saved.ids[0]);
    assert_eq!(kept.name, "现场.png");
    assert_eq!(
        kept.source
            .as_ref()
            .map(|s| (s.conversation_id.as_str(), s.message_id)),
        Some((group.as_str(), photo.id))
    );
    assert!(kept.file.as_ref().unwrap().available);

    // 存到另一个会话的微盘时不带来源，避免泄露别的会话。
    let direct = ctx.direct(bob, carol).await.id;
    let shared = ctx
        .post_ok(bob, &direct, "/import", import(&[&photo]))
        .await;
    assert!(node(&ctx.snapshot(carol, &direct).await, &shared.ids[0])
        .source
        .is_none());
    // 微盘之间互存。
    let copied = ctx
        .post_ok(
            carol,
            "personal",
            "/import",
            json!({ "sources": [{ "type": "node", "spaceKey": direct, "nodeId": shared.ids[0] }] }),
        )
        .await;
    assert_eq!(copied.ids.len(), 1);

    // 聊天文件：只列图片与文件，支持类型与关键字。
    let list = |query: &str| format!("/spaces/{group}/chat-files{query}");
    let page: ChatSearchPage = ctx.drive_ok(Method::GET, &list(""), bob, None).await;
    assert_eq!(
        page.messages.iter().map(|m| m.id).collect::<Vec<_>>(),
        [report.id, photo.id]
    );
    assert!(page
        .messages
        .iter()
        .all(|m| m.attachment.as_ref().unwrap().available));
    let page: ChatSearchPage = ctx
        .drive_ok(Method::GET, &list("?kind=image&limit=1"), bob, None)
        .await;
    assert_eq!((page.messages[0].id, page.has_more), (photo.id, false));
    let page: ChatSearchPage = ctx.drive_ok(Method::GET, &list("?q=pdf"), bob, None).await;
    assert_eq!(page.messages.len(), 1);

    // 撤回后聊天文件不再列出，微盘里的仍能下载，也不会被当作未引用文件清理。
    ctx.ok::<Value>(
        Method::POST,
        &format!("/conversations/{group}/messages/{}/recall", photo.id),
        alice,
        None,
    )
    .await;
    let page: ChatSearchPage = ctx.drive_ok(Method::GET, &list(""), bob, None).await;
    assert_eq!(page.messages.len(), 1);
    let (status, bytes) = ctx
        .drive(
            Method::GET,
            &format!("/spaces/personal/nodes/{}/file", saved.ids[0]),
            bob,
            None,
        )
        .await;
    assert_eq!((status, bytes), (StatusCode::OK, png(64)));
    let (status, body) = send_json(
        &ctx.app,
        Method::GET,
        "/api/v1/admin/chat-files/stats",
        Some(&admin.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stats: AdminChatFileStats = parse_json(&body);
    assert_eq!(stats.orphan_count, 0);
}

#[tokio::test]
async fn trash_restores_whole_folders_and_expires() {
    chat_test!(ctx);
    let alice = &ctx.alice;
    let key = "personal";
    let outer = ctx.folder(alice, key, None, "外层").await;
    let inner = ctx.folder(alice, key, Some(&outer), "内层").await;
    let kept = ctx.add(alice, key, Some(&inner), "a.txt", b"aaaa").await;
    let early = ctx.add(alice, key, Some(&inner), "b.txt", b"bb").await;

    // 先单独删一个，再删整个文件夹（同时选中里面的项也只算一次）。
    ctx.post_ok(alice, key, "/nodes/delete", json!({ "ids": [early] }))
        .await;
    let deleted = ctx
        .post_ok(
            alice,
            key,
            "/nodes/delete",
            json!({ "ids": [inner, outer] }),
        )
        .await;
    assert_eq!(deleted.ids, std::slice::from_ref(&outer));
    let snapshot = ctx.snapshot(alice, key).await;
    assert!(snapshot.nodes.is_empty());
    assert_eq!(snapshot.space.used_bytes, 6, "回收站仍占用空间");
    let trash = ctx.trash(alice, key).await;
    assert_eq!(trash.len(), 2);
    assert_eq!(
        trash.iter().find(|n| n.id == outer).unwrap().size,
        4,
        "文件夹显示内容总大小"
    );

    // 原文件夹不在了：恢复到根目录；重名时改名。
    ctx.post_ok(alice, key, "/trash/restore", json!({ "ids": [early] }))
        .await;
    assert_eq!(
        node(&ctx.snapshot(alice, key).await, &early).parent_id,
        None
    );
    ctx.folder(alice, key, None, "外层").await;
    ctx.post_ok(alice, key, "/trash/restore", json!({ "ids": [outer] }))
        .await;
    let snapshot = ctx.snapshot(alice, key).await;
    assert_eq!(node(&snapshot, &outer).name, "外层 (1)");
    assert_eq!(
        node(&snapshot, &kept).parent_id.as_deref(),
        Some(inner.as_str())
    );
    assert!(ctx.trash(alice, key).await.is_empty());

    // 彻底删除与到期清理。
    ctx.post_ok(
        alice,
        key,
        "/nodes/delete",
        json!({ "ids": [outer, early] }),
    )
    .await;
    ctx.post_ok(alice, key, "/trash/purge", json!({ "ids": [outer] }))
        .await;
    assert_eq!(ctx.trash(alice, key).await.len(), 1);
    assert_eq!(purge_drive_trash(&ctx.state.pool, 30).await.unwrap(), 0);
    sqlx::query("UPDATE drive_nodes SET deleted_at = deleted_at - INTERVAL 31 DAY WHERE id = ?")
        .bind(&early)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(purge_drive_trash(&ctx.state.pool, 30).await.unwrap(), 1);
}

#[tokio::test]
async fn quota_and_switch_are_enforced() {
    chat_test!(ctx, |config: &mut ServerConfig| config.drive_quota_bytes =
        10);
    let alice = &ctx.alice;
    ctx.add(alice, "personal", None, "a.txt", b"12345678").await;
    let file = ctx.uploaded(alice, "b.txt", b"123").await;
    assert_eq!(
        ctx.post(
            alice,
            "personal",
            "/files",
            json!({ "files": [{ "fileId": file.id, "name": "b.txt" }] })
        )
        .await,
        StatusCode::CONFLICT
    );
    assert_eq!(
        ctx.post(
            alice,
            "personal",
            "/files",
            json!({ "files": [{ "fileId": "missing", "name": "b.txt" }] })
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    let mut config = (*ctx.state.config).clone();
    config.drive_enabled = false;
    let app = build_router(AppState::new(ctx.state.pool.clone(), config));
    let (status, _) = send_json(
        &app,
        Method::GET,
        "/api/v1/drive/spaces",
        Some(&alice.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
