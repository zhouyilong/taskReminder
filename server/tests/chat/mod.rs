//! v3.1.1 在线聊天集成测试：通讯录与私聊去重、消息收发与分页、撤回、已读水位、
//! 群聊生命周期与越权、公共大厅、实时事件与 SSE、开关 / 限流 / 保留期；
//! v3.2.4 删除（只对自己）、清空聊天记录、历史搜索与上下文定位。

use std::time::Duration;

use serde_json::{json, Value};
use task_reminder_core::chat::{
    ChatContact, ChatConversationChange, ChatConversationDetail, ChatConversationKind,
    ChatConversationSummary, ChatEventPayload, ChatFavoritePage, ChatMemberRole, ChatMessage,
    ChatMessagePage, ChatMessageType, ChatSearchPage, ClearChatResponse, HideChatMessagesResponse,
    MarkChatReadResponse, CHAT_DISABLED_CODE, PUBLIC_LOBBY_ID,
};
use task_reminder_core::protocol::ApiErrorBody;
use task_reminder_server::events::{ServerEvent, Subscription};

use super::*;

const ADMIN_PASSWORD: &str = "AdminPass123!";

struct Account {
    id: String,
    token: String,
}

struct Chat {
    app: axum::Router,
    state: AppState,
    admin: Account,
    alice: Account,
    bob: Account,
    carol: Account,
    /// 聊天文件存放在测试临时目录里，随测试结束删除。
    _storage: tempfile::TempDir,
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
            device_id: format!("dev-{}", username),
            device_name: String::new(),
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
    let auth: AuthTokenResponse = parse_json(&bytes);
    Account {
        id: auth.user.id,
        token: auth.access_token,
    }
}

async fn new_user(app: &axum::Router, admin: &Account, username: &str) -> Account {
    let (st, bytes) = send_json(
        app,
        Method::POST,
        "/api/v1/admin/users",
        Some(&admin.token),
        Some(&AdminCreateUserRequest {
            username: username.to_string(),
            nickname: username.to_uppercase(),
            role: UserRole::User,
            password: format!("{}Pass123!", username),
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
    login(app, username, &format!("{}Pass123!", username)).await
}

async fn setup(adjust: impl FnOnce(&mut ServerConfig)) -> Option<Chat> {
    let mut test = setup_test_app().await?;
    adjust(&mut test.config);
    let state = AppState::new(test.pool.clone(), test.config.clone());
    let app = build_router(state.clone());
    let admin = login(&app, "admin", ADMIN_PASSWORD).await;
    let alice = new_user(&app, &admin, "alice").await;
    let bob = new_user(&app, &admin, "bob").await;
    let carol = new_user(&app, &admin, "carol").await;
    Some(Chat {
        app,
        state,
        admin,
        alice,
        bob,
        carol,
        _storage: test.storage,
    })
}

macro_rules! chat_test {
    ($ctx:ident) => {
        chat_test!($ctx, |_config| {})
    };
    ($ctx:ident, $adjust:expr) => {
        let _database = TEST_DATABASE.lock().await;
        let Some($ctx) = setup($adjust).await else {
            eprintln!("跳过 MySQL 集成测试：未设置 TEST_DATABASE_URL");
            return;
        };
    };
}

impl Chat {
    async fn call(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        send_json(
            &self.app,
            method,
            &format!("/api/v1/chat{}", path),
            Some(&who.token),
            body.as_ref(),
        )
        .await
    }

    async fn ok<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> T {
        let (st, bytes) = self.call(method, path, who, body).await;
        assert_eq!(
            st,
            StatusCode::OK,
            "{} -> {}",
            path,
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    async fn status(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> StatusCode {
        self.call(method, path, who, body).await.0
    }

    async fn conversations(&self, who: &Account) -> Vec<ChatConversationSummary> {
        self.ok(Method::GET, "/conversations", who, None).await
    }

    async fn conversation(&self, who: &Account, id: &str) -> ChatConversationSummary {
        self.conversations(who)
            .await
            .into_iter()
            .find(|c| c.id == id)
            .expect("会话应在列表中")
    }

    async fn direct(&self, who: &Account, peer: &Account) -> ChatConversationSummary {
        self.ok(
            Method::POST,
            "/conversations/direct",
            who,
            Some(json!({ "peerUserId": peer.id })),
        )
        .await
    }

    async fn send(&self, who: &Account, conversation: &str, content: &str) -> ChatMessage {
        self.ok(
            Method::POST,
            &format!("/conversations/{}/messages", conversation),
            who,
            Some(json!({ "content": content })),
        )
        .await
    }

    async fn messages(&self, who: &Account, conversation: &str, query: &str) -> ChatMessagePage {
        self.ok(
            Method::GET,
            &format!("/conversations/{}/messages{}", conversation, query),
            who,
            None,
        )
        .await
    }

    fn listen(&self, who: &Account) -> Subscription {
        self.state.events.subscribe(&who.id, false)
    }
}

async fn next_chat_event(subscription: &mut Subscription) -> ChatEventPayload {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(3), subscription.recv())
            .await
            .expect("应收到聊天事件")
            .unwrap();
        if let ServerEvent::Chat(payload) = event {
            return payload;
        }
    }
}

/// 短时间内没有任何事件。
async fn assert_silent(subscription: &mut Subscription) {
    let pending = tokio::time::timeout(Duration::from_millis(200), subscription.recv()).await;
    assert!(pending.is_err(), "不应收到事件");
}

#[tokio::test]
async fn contacts_direct_chats_and_messaging() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;

    let mut bob_events = ctx.listen(bob);
    let contacts: Vec<ChatContact> = ctx.ok(Method::GET, "/contacts", alice, None).await;
    assert_eq!(contacts.len(), 3);
    assert!(contacts.iter().all(|c| c.id != alice.id));
    assert!(contacts.iter().find(|c| c.id == bob.id).unwrap().online);
    assert!(!contacts.iter().find(|c| c.id == carol.id).unwrap().online);

    // 私聊按账号对唯一，双方看到的名称是对方昵称。
    let (from_alice, from_bob) = tokio::join!(ctx.direct(alice, bob), ctx.direct(bob, alice));
    assert_eq!(from_alice.id, from_bob.id);
    assert_eq!(from_alice.kind, ChatConversationKind::Direct);
    assert_eq!(from_alice.name, "BOB");
    assert_eq!(from_bob.name, "ALICE");
    assert_eq!(
        ctx.status(
            Method::POST,
            "/conversations/direct",
            alice,
            Some(json!({ "peerUserId": alice.id }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    let id = from_alice.id.clone();
    let base = format!("/conversations/{}/messages", id);

    // 非成员不能读写
    assert_eq!(
        ctx.status(Method::GET, &base, carol, None).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.status(Method::POST, &base, carol, Some(json!({ "content": "hi" })))
            .await,
        StatusCode::FORBIDDEN
    );

    // 内容校验
    assert_eq!(
        ctx.status(
            Method::POST,
            &base,
            alice,
            Some(json!({ "content": "  \n " }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.status(
            Method::POST,
            &base,
            alice,
            Some(json!({ "content": "字".repeat(4001) }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 幂等发送与实时事件
    let body = json!({ "content": "周五交周报 📝", "clientMsgId": "c-1" });
    let first: ChatMessage = ctx.ok(Method::POST, &base, alice, Some(body.clone())).await;
    let again: ChatMessage = ctx.ok(Method::POST, &base, alice, Some(body)).await;
    assert_eq!(first.id, again.id);
    assert_eq!(first.content, "周五交周报 📝");
    assert_eq!(first.sender_name, "ALICE");
    loop {
        if let ChatEventPayload::MessageCreated {
            message,
            muted,
            conversation_name,
            ..
        } = next_chat_event(&mut bob_events).await
        {
            assert_eq!(message.id, first.id);
            assert!(!muted);
            assert_eq!(conversation_name, "ALICE");
            break;
        }
    }

    // 引用回复
    let reply: ChatMessage = ctx
        .ok(
            Method::POST,
            &base,
            bob,
            Some(json!({ "content": "收到", "replyToId": first.id })),
        )
        .await;
    let preview = reply.reply_to.expect("应带引用摘要");
    assert_eq!(preview.sender_name, "ALICE");
    assert_eq!(preview.content, "周五交周报 📝");
    assert_eq!(
        ctx.status(
            Method::POST,
            &base,
            bob,
            Some(json!({ "content": "?", "replyToId": 999_999_999 }))
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 分页与增量补拉
    for i in 0..5 {
        ctx.send(alice, &id, &format!("消息 {}", i)).await;
    }
    let latest = ctx.messages(bob, &id, "?limit=3").await;
    assert!(latest.has_more);
    assert_eq!(
        latest
            .messages
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>(),
        vec!["消息 2", "消息 3", "消息 4"]
    );
    let older = ctx
        .messages(bob, &id, &format!("?beforeId={}", latest.messages[0].id))
        .await;
    assert_eq!(older.messages.len(), 4);
    assert!(!older.has_more);
    assert_eq!(older.messages[0].id, first.id);
    let newer = ctx
        .messages(bob, &id, &format!("?afterId={}&limit=2", reply.id))
        .await;
    assert!(newer.has_more);
    assert_eq!(newer.messages[0].content, "消息 0");

    // 未读与已读水位（只增不减、不超过最后一条）
    assert_eq!(ctx.conversation(bob, &id).await.unread_count, 6);
    assert_eq!(ctx.conversation(alice, &id).await.unread_count, 1);
    let read_path = format!("/conversations/{}/read", id);
    let last_id = latest.messages[2].id;
    let mut bob_second = ctx.listen(bob);
    let read: MarkChatReadResponse = ctx
        .ok(
            Method::POST,
            &read_path,
            bob,
            Some(json!({ "lastReadMsgId": last_id + 1000 })),
        )
        .await;
    assert_eq!(read.last_read_msg_id, last_id);
    assert_eq!(read.unread_count, 0);
    assert!(matches!(
        next_chat_event(&mut bob_second).await,
        ChatEventPayload::ConversationRead { last_read_msg_id, .. } if last_read_msg_id == last_id
    ));
    let rewind: MarkChatReadResponse = ctx
        .ok(
            Method::POST,
            &read_path,
            bob,
            Some(json!({ "lastReadMsgId": 1 })),
        )
        .await;
    assert_eq!(rewind.last_read_msg_id, last_id);

    // 免打扰随事件下发给本人
    let muted: ChatConversationSummary = ctx
        .ok(
            Method::PATCH,
            &format!("/conversations/{}", id),
            bob,
            Some(json!({ "muted": true })),
        )
        .await;
    assert!(muted.muted);
    let mut bob_third = ctx.listen(bob);
    ctx.send(alice, &id, "还在吗").await;
    assert!(matches!(
        next_chat_event(&mut bob_third).await,
        ChatEventPayload::MessageCreated { muted: true, .. }
    ));
}

#[tokio::test]
async fn recall_window_and_group_owner_recall() {
    chat_test!(ctx);
    let Chat {
        alice, bob, state, ..
    } = &ctx;
    let id = ctx.direct(alice, bob).await.id;
    let message = ctx.send(alice, &id, "发错了").await;
    let recall = |msg: i64| format!("/conversations/{}/messages/{}/recall", id, msg);

    assert_eq!(
        ctx.status(Method::POST, &recall(message.id), bob, None)
            .await,
        StatusCode::FORBIDDEN
    );
    let mut bob_events = ctx.listen(bob);
    let recalled: ChatMessage = ctx.ok(Method::POST, &recall(message.id), alice, None).await;
    assert!(recalled.recalled_at.is_some());
    assert!(recalled.content.is_empty());
    assert!(matches!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::MessageRecalled { message_id, .. } if message_id == message.id
    ));
    assert_eq!(ctx.conversation(bob, &id).await.unread_count, 0);

    // 超过两分钟不能撤回
    let old = ctx.send(alice, &id, "很久以前").await;
    sqlx::query("UPDATE chat_messages SET created_at = ? WHERE id = ?")
        .bind(chrono::Utc::now().naive_utc() - chrono::Duration::seconds(121))
        .bind(old.id)
        .execute(&state.pool)
        .await
        .unwrap();
    assert_eq!(
        ctx.status(Method::POST, &recall(old.id), alice, None).await,
        StatusCode::FORBIDDEN
    );

    // 群主可以撤回成员的消息，且不受时限限制
    let group: ChatConversationSummary = ctx
        .ok(
            Method::POST,
            "/conversations/group",
            alice,
            Some(json!({ "name": "项目组", "memberIds": [bob.id] })),
        )
        .await;
    let from_bob = ctx.send(bob, &group.id, "违规内容").await;
    let by_owner: ChatMessage = ctx
        .ok(
            Method::POST,
            &format!(
                "/conversations/{}/messages/{}/recall",
                group.id, from_bob.id
            ),
            alice,
            None,
        )
        .await;
    assert_eq!(by_owner.recalled_by.as_deref(), Some(alice.id.as_str()));
    let system = ctx.messages(alice, &group.id, "").await.messages[0].clone();
    assert_eq!(system.msg_type, ChatMessageType::System);
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{}/messages/{}/recall", group.id, system.id),
            alice,
            None
        )
        .await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn hide_clear_search_and_context() {
    chat_test!(ctx);
    let Chat { alice, bob, .. } = &ctx;
    let id = ctx.direct(alice, bob).await.id;
    let mut sent = Vec::new();
    for i in 1..=12 {
        let content = if i % 4 == 0 {
            format!("第 {} 条 发布清单 100%", i)
        } else {
            format!("第 {} 条 闲聊", i)
        };
        sent.push(ctx.send(alice, &id, &content).await);
    }

    // 历史搜索：多词同时包含、最新的在前、按 beforeId 翻页；% 按字面匹配。
    let search = |query: &str| format!("/conversations/{}/messages/search?{}", id, query);
    let page: ChatSearchPage = ctx
        .ok(
            Method::GET,
            &search("q=%E5%8F%91%E5%B8%83%20100%25&limit=2"),
            bob,
            None,
        )
        .await;
    let ids: Vec<i64> = page.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![sent[11].id, sent[7].id]);
    assert!(page.has_more);
    let next: ChatSearchPage = ctx
        .ok(
            Method::GET,
            &search(&format!("q=%E5%8F%91%E5%B8%83&beforeId={}", sent[7].id)),
            bob,
            None,
        )
        .await;
    assert_eq!(next.messages.len(), 1);
    assert!(!next.has_more);
    assert_eq!(
        ctx.status(Method::GET, &search("q=%20"), bob, None).await,
        StatusCode::BAD_REQUEST
    );

    // 上下文：目标消息前后各取一半。
    let around = ctx
        .messages(bob, &id, &format!("?aroundId={}&limit=4", sent[5].id))
        .await;
    let ids: Vec<i64> = around.messages.iter().map(|m| m.id).collect();
    assert_eq!(ids, vec![sent[4].id, sent[5].id, sent[6].id, sent[7].id]);
    assert!(around.has_more && around.has_newer);

    // 删除只对自己：bob 看不到，alice 仍能看到；会话预览回退到上一条；事件只发给本人。
    let mut bob_events = ctx.listen(bob);
    let mut alice_events = ctx.listen(alice);
    let hidden: HideChatMessagesResponse = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{}/messages/hide", id),
            bob,
            Some(json!({ "messageIds": [sent[11].id, sent[10].id, 999_999_999] })),
        )
        .await;
    assert_eq!(hidden.message_ids, vec![sent[10].id, sent[11].id]);
    assert!(matches!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::MessagesHidden { message_ids, .. } if message_ids.len() == 2
    ));
    assert_silent(&mut alice_events).await;
    let bob_latest = ctx.messages(bob, &id, "?limit=3").await;
    assert_eq!(bob_latest.messages.last().unwrap().id, sent[9].id);
    assert_eq!(
        ctx.messages(alice, &id, "?limit=1").await.messages[0].id,
        sent[11].id
    );
    assert_eq!(
        ctx.conversation(bob, &id).await.last_message.unwrap().id,
        sent[9].id
    );
    let after_hide: ChatSearchPage = ctx
        .ok(Method::GET, &search("q=%E5%8F%91%E5%B8%83"), bob, None)
        .await;
    assert_eq!(after_hide.messages[0].id, sent[7].id);
    // 其他会话的消息不能借道删除。
    let other = ctx.direct(alice, &ctx.carol).await.id;
    let foreign = ctx.send(alice, &other, "别处").await;
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{}/messages/hide", id),
            bob,
            Some(json!({ "messageIds": [foreign.id] }))
        )
        .await,
        StatusCode::NOT_FOUND
    );

    // 清空聊天记录：只对自己，已读同时推进；之后的新消息照常可见。
    let cleared: ClearChatResponse = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{}/clear", id),
            bob,
            None,
        )
        .await;
    assert_eq!(cleared.cleared_before_id, sent[11].id);
    assert!(ctx.messages(bob, &id, "").await.messages.is_empty());
    let summary = ctx.conversation(bob, &id).await;
    assert!(summary.last_message.is_none());
    assert_eq!(summary.unread_count, 0);
    assert_eq!(ctx.messages(alice, &id, "").await.messages.len(), 12);
    let fresh = ctx.send(alice, &id, "清空之后").await;
    let after_clear = ctx.messages(bob, &id, "").await;
    assert_eq!(after_clear.messages.len(), 1);
    assert_eq!(after_clear.messages[0].id, fresh.id);
}

#[tokio::test]
async fn delete_for_everyone_leaves_no_trace() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let id = ctx.direct(alice, bob).await.id;
    let first = ctx.send(alice, &id, "第一条").await;
    let from_bob = ctx.send(bob, &id, "对方发的").await;
    let secret = ctx.send(alice, &id, "发错了").await;
    let hide = format!("/conversations/{}/messages/hide", id);
    let body = |ids: &[i64]| Some(json!({ "messageIds": ids, "forEveryone": true }));

    // 引用、收藏与置顶都不能再带出原文。
    let reply: ChatMessage = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{}/messages", id),
            bob,
            Some(json!({ "content": "什么？", "replyToId": secret.id })),
        )
        .await;
    assert_eq!(reply.reply_to.unwrap().content, "发错了");
    assert_eq!(
        ctx.status(
            Method::POST,
            "/favorites",
            bob,
            Some(json!({ "conversationId": id, "messageId": secret.id }))
        )
        .await,
        StatusCode::OK
    );
    let pin = format!("/conversations/{}/messages/{}/pin", id, secret.id);
    assert!(ctx.status(Method::PUT, &pin, bob, None).await.is_success());

    // 对方的消息只能对自己删除；夹带一条没有权限的，整批都不删。
    assert_eq!(
        ctx.status(Method::POST, &hide, alice, body(&[secret.id, from_bob.id]))
            .await,
        StatusCode::FORBIDDEN
    );
    assert!(ctx
        .messages(bob, &id, "")
        .await
        .messages
        .iter()
        .any(|m| m.id == secret.id));
    assert_eq!(
        ctx.status(Method::POST, &hide, carol, body(&[secret.id]))
            .await,
        StatusCode::FORBIDDEN
    );

    // 没有两分钟时限。
    sqlx::query("UPDATE chat_messages SET created_at = created_at - INTERVAL 3 DAY WHERE id = ?")
        .bind(secret.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let mut bob_events = ctx.listen(bob);
    let deleted: HideChatMessagesResponse =
        ctx.ok(Method::POST, &hide, alice, body(&[secret.id])).await;
    assert_eq!(deleted.message_ids, vec![secret.id]);
    let mut seen = Vec::new();
    for _ in 0..3 {
        seen.push(next_chat_event(&mut bob_events).await);
    }
    assert!(seen.contains(&ChatEventPayload::MessagesHidden {
        conversation_id: id.clone(),
        message_ids: vec![secret.id],
        for_everyone: true,
    }));
    assert!(seen.contains(&ChatEventPayload::PinsChanged {
        conversation_id: id.clone()
    }));
    assert!(seen.contains(&ChatEventPayload::FavoritesChanged {
        message_id: secret.id,
        favorited: false
    }));
    for who in [alice, bob] {
        let messages = ctx.messages(who, &id, "").await.messages;
        assert!(messages.iter().all(|m| m.id != secret.id));
        let reply = messages.iter().find(|m| m.id == reply.id).unwrap();
        assert!(reply.reply_to.is_none());
    }
    let favorites: ChatFavoritePage = ctx.ok(Method::GET, "/favorites", bob, None).await;
    assert!(favorites.items.is_empty());
    // 重试（消息已经不在）按成功处理，也不再发事件。
    let again: HideChatMessagesResponse =
        ctx.ok(Method::POST, &hide, alice, body(&[secret.id])).await;
    assert_eq!(again.message_ids, vec![secret.id]);
    assert_silent(&mut bob_events).await;

    // 删除最后一条后，会话预览与未读数回到还存在的消息。
    let last = ctx.send(alice, &id, "最后一条").await;
    let before = ctx.conversation(bob, &id).await;
    let _: HideChatMessagesResponse = ctx.ok(Method::POST, &hide, alice, body(&[last.id])).await;
    let after = ctx.conversation(bob, &id).await;
    assert_eq!(after.unread_count, before.unread_count - 1);
    assert!(after.last_message.unwrap().id < last.id);
    assert!(ctx.send(alice, &id, "继续聊").await.id > last.id);

    // 其他会话的消息不受影响。
    let other = ctx.direct(alice, carol).await.id;
    let foreign = ctx.send(alice, &other, "别处").await;
    let _: HideChatMessagesResponse = ctx
        .ok(Method::POST, &hide, alice, body(&[foreign.id]))
        .await;
    assert_eq!(ctx.messages(carol, &other, "").await.messages.len(), 1);

    // 群主可以删除成员的消息，成员不能删除群主的；系统消息不行。
    let group: ChatConversationSummary = ctx
        .ok(
            Method::POST,
            "/conversations/group",
            alice,
            Some(json!({ "name": "项目组", "memberIds": [bob.id, carol.id] })),
        )
        .await;
    let hide = format!("/conversations/{}/messages/hide", group.id);
    let system = ctx.messages(alice, &group.id, "").await.messages[0].id;
    let by_owner = ctx.send(alice, &group.id, "群主").await;
    let by_member = ctx.send(bob, &group.id, "成员").await;
    for (who, target, expected) in [
        (bob, by_owner.id, StatusCode::FORBIDDEN),
        (alice, system, StatusCode::BAD_REQUEST),
        (alice, by_member.id, StatusCode::OK),
    ] {
        assert_eq!(
            ctx.status(Method::POST, &hide, who, body(&[target])).await,
            expected
        );
    }
    let left: Vec<i64> = ctx
        .messages(carol, &group.id, "")
        .await
        .messages
        .iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(left, vec![system, by_owner.id]);
    assert_eq!(
        ctx.messages(bob, &id, "").await.messages[0].id,
        first.id,
        "其余消息保留"
    );
}

#[tokio::test]
async fn group_lifecycle_and_permissions() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let mut bob_events = ctx.listen(bob);
    let group: ChatConversationSummary = ctx
        .ok(
            Method::POST,
            "/conversations/group",
            alice,
            Some(json!({ "name": " 周会 ", "memberIds": [bob.id, bob.id, alice.id] })),
        )
        .await;
    assert_eq!(group.name, "周会");
    assert_eq!(group.member_count, 2);
    assert_eq!(group.my_role, ChatMemberRole::Owner);
    assert!(matches!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::ConversationUpdated {
            change: ChatConversationChange::Created,
            ..
        }
    ));
    let seen = ctx.conversation(bob, &group.id).await;
    assert_eq!(seen.unread_count, 1);
    assert_eq!(seen.last_message.unwrap().content, "ALICE 创建了群聊");

    let base = format!("/conversations/{}", group.id);
    let members = format!("{}/members", base);
    assert_eq!(
        ctx.status(Method::GET, &base, carol, None).await,
        StatusCode::FORBIDDEN
    );
    for (method, path, body) in [
        (Method::PATCH, base.clone(), Some(json!({ "name": "改名" }))),
        (
            Method::POST,
            members.clone(),
            Some(json!({ "userIds": [carol.id] })),
        ),
        (Method::DELETE, base.clone(), None),
        (Method::DELETE, format!("{}/{}", members, alice.id), None),
    ] {
        assert_eq!(
            ctx.status(method, &path, bob, body).await,
            StatusCode::FORBIDDEN,
            "{}",
            path
        );
    }

    let renamed: ChatConversationSummary = ctx
        .ok(
            Method::PATCH,
            &base,
            alice,
            Some(json!({ "name": "项目周会" })),
        )
        .await;
    assert_eq!(renamed.name, "项目周会");
    let detail: ChatConversationDetail = ctx
        .ok(
            Method::POST,
            &members,
            alice,
            Some(json!({ "userIds": [carol.id] })),
        )
        .await;
    assert_eq!(detail.members.len(), 3);
    assert_eq!(detail.members[0].role, ChatMemberRole::Owner);
    // 新成员看得到历史，但只有“被邀请”之后的消息算未读。
    assert_eq!(ctx.conversation(carol, &group.id).await.unread_count, 1);
    assert_eq!(ctx.messages(carol, &group.id, "").await.messages.len(), 3);
    assert_eq!(
        ctx.status(
            Method::POST,
            &members,
            alice,
            Some(json!({ "userIds": [carol.id] }))
        )
        .await,
        StatusCode::CONFLICT
    );

    // 群主不能退群；成员退群与被移出后失去访问权。
    assert_eq!(
        ctx.status(
            Method::DELETE,
            &format!("{}/{}", members, alice.id),
            alice,
            None
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.status(
            Method::DELETE,
            &format!("{}/{}", members, bob.id),
            bob,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.status(Method::GET, &base, bob, None).await,
        StatusCode::FORBIDDEN
    );
    let mut carol_events = ctx.listen(carol);
    assert_eq!(
        ctx.status(
            Method::DELETE,
            &format!("{}/{}", members, carol.id),
            alice,
            None
        )
        .await,
        StatusCode::NO_CONTENT
    );
    assert!(matches!(
        next_chat_event(&mut carol_events).await,
        ChatEventPayload::ConversationUpdated {
            change: ChatConversationChange::Removed,
            ..
        }
    ));

    assert_eq!(
        ctx.status(Method::DELETE, &base, alice, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.status(Method::GET, &base, alice, None).await,
        StatusCode::NOT_FOUND
    );
    assert!(ctx
        .conversations(alice)
        .await
        .iter()
        .all(|c| c.id != group.id));
}

#[tokio::test]
async fn public_lobby_and_disabled_accounts() {
    chat_test!(ctx);
    let Chat {
        admin,
        alice,
        bob,
        carol,
        ..
    } = &ctx;
    let lobby = ctx.conversation(alice, PUBLIC_LOBBY_ID).await;
    assert_eq!(lobby.kind, ChatConversationKind::Channel);
    assert_eq!(lobby.name, "公共大厅");
    assert_eq!(lobby.member_count, 4);
    ctx.send(alice, PUBLIC_LOBBY_ID, "大家好").await;
    // 之后才第一次打开聊天的账号看得到历史，但不算未读。
    assert_eq!(ctx.conversation(bob, PUBLIC_LOBBY_ID).await.unread_count, 0);
    assert_eq!(
        ctx.messages(bob, PUBLIC_LOBBY_ID, "").await.messages.len(),
        1
    );

    let mut bob_events = ctx.listen(bob);
    let mut carol_events = ctx.listen(carol);
    ctx.send(alice, PUBLIC_LOBBY_ID, "下午开会").await;
    assert!(matches!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::MessageCreated { .. }
    ));
    assert!(matches!(
        next_chat_event(&mut carol_events).await,
        ChatEventPayload::MessageCreated { .. }
    ));

    // 停用账号即使连接未断，也不再收到消息，请求一律 401。
    let (st, _) = send_json(
        &ctx.app,
        Method::PATCH,
        &format!("/api/v1/admin/users/{}", carol.id),
        Some(&admin.token),
        Some(&AdminUpdateUserRequest {
            enabled: Some(false),
            ..Default::default()
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    ctx.send(alice, PUBLIC_LOBBY_ID, "停用之后").await;
    next_chat_event(&mut bob_events).await;
    assert_silent(&mut carol_events).await;
    assert_eq!(
        ctx.status(Method::GET, "/conversations", carol, None).await,
        StatusCode::UNAUTHORIZED
    );
    let contacts: Vec<ChatContact> = ctx.ok(Method::GET, "/contacts", alice, None).await;
    assert!(contacts.iter().all(|c| c.id != carol.id));
}

#[tokio::test]
async fn sse_stream_carries_sync_and_chat_events() {
    chat_test!(ctx);
    let Chat { alice, bob, .. } = &ctx;
    let request = Request::builder()
        .uri("/api/v1/sync/events")
        .header(header::AUTHORIZATION, format!("Bearer {}", bob.token))
        .body(Body::empty())
        .unwrap();
    let response = ctx.app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let mut received = String::new();

    let id = ctx.direct(alice, bob).await.id;
    ctx.send(alice, &id, "经 SSE 送达").await;
    let push = SyncPushRequest {
        device_id: "other".to_string(),
        changes: SyncChangeSet {
            tasks: vec![sample_task("sse-1", "t", "2026-12-01T08:00:00", None)],
            ..Default::default()
        },
    };
    let (st, _) = send_json(
        &ctx.app,
        Method::POST,
        "/api/v1/sync/push",
        Some(&bob.token),
        Some(&push),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    tokio::time::timeout(Duration::from_secs(5), async {
        while !(received.contains("event: connected")
            && received.contains("event: chat")
            && received.contains("event: sync"))
        {
            let frame = body.frame().await.expect("流不应结束").unwrap();
            if let Ok(data) = frame.into_data() {
                received.push_str(&String::from_utf8_lossy(&data));
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("未收到全部事件: {}", received));
    assert!(received.contains("经 SSE 送达"));
    assert!(ctx.state.events.is_online(&bob.id));
    drop(body);
    tokio::time::timeout(Duration::from_secs(3), async {
        while ctx.state.events.is_online(&bob.id) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("断开后应离线");
}

#[tokio::test]
async fn disabled_switch_rejects_every_chat_request() {
    chat_test!(ctx, |config| config.chat_enabled = false);
    let (st, bytes) = ctx
        .call(Method::GET, "/conversations", &ctx.alice, None)
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    let error: ApiErrorBody = parse_json(&bytes);
    assert_eq!(error.code, CHAT_DISABLED_CODE);
    let (_, bytes) = send_json::<()>(&ctx.app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(!health.chat_enabled);
}

#[tokio::test]
async fn send_rate_limit_and_retention() {
    chat_test!(ctx, |config| config.chat_rate_limit_per_10s = 3);
    let Chat {
        alice, bob, state, ..
    } = &ctx;
    let id = ctx.direct(alice, bob).await.id;
    let base = format!("/conversations/{}/messages", id);
    let keyed = json!({ "content": "1", "clientMsgId": "k" });
    let first: ChatMessage = ctx
        .ok(Method::POST, &base, alice, Some(keyed.clone()))
        .await;
    ctx.send(alice, &id, "2").await;
    ctx.send(alice, &id, "3").await;
    assert_eq!(
        ctx.status(Method::POST, &base, alice, Some(json!({ "content": "4" })))
            .await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // 重试已送达的消息不受限流影响。
    let retried: ChatMessage = ctx.ok(Method::POST, &base, alice, Some(keyed)).await;
    assert_eq!(retried.id, first.id);

    sqlx::query("UPDATE chat_messages SET created_at = ?")
        .bind(chrono::Utc::now().naive_utc() - chrono::Duration::days(10))
        .execute(&state.pool)
        .await
        .unwrap();
    ctx.send(bob, &id, "新消息").await;
    assert_eq!(
        task_reminder_server::routes::chat::purge_expired(&state.pool, 7)
            .await
            .unwrap(),
        3
    );
    let page = ctx.messages(alice, &id, "").await;
    assert_eq!(page.messages.len(), 1);
    assert_eq!(
        ctx.conversation(alice, &id)
            .await
            .last_message
            .unwrap()
            .content,
        "新消息"
    );
}

// 放在最后：宏按文本顺序可见，子模块要用到上面的 `chat_test!`。
mod avatars;
mod drive;
mod files;
mod share;
mod transfer;
mod v3217;
