//! v3.2.17：会话内置顶消息、会话列表置顶、消息收藏与一对一语音通话。

use task_reminder_core::chat::{
    ChatCall, ChatCallRecord, ChatCallResult, ChatCallSession, ChatCallState, ChatFavorite,
    ChatFavoritePage, ChatPinnedMessage, CHAT_FEATURE_CALLS, CHAT_FEATURE_CONVERSATION_PIN,
    CHAT_FEATURE_FAVORITES, CHAT_FEATURE_PINS, MAX_CHAT_PINS,
};
use task_reminder_core::console::ChatFileDeleteResponse;
use task_reminder_core::protocol::HealthResponse;

use super::files::{png, raw};
use super::*;

impl Chat {
    async fn group(&self, owner: &Account, members: &[&Account]) -> ChatConversationSummary {
        let ids: Vec<&str> = members.iter().map(|m| m.id.as_str()).collect();
        self.ok(
            Method::POST,
            "/conversations/group",
            owner,
            Some(json!({ "name": "项目组", "memberIds": ids })),
        )
        .await
    }

    async fn pins(&self, who: &Account, id: &str) -> Vec<ChatPinnedMessage> {
        self.ok(Method::GET, &format!("/conversations/{id}/pins"), who, None)
            .await
    }

    async fn pin(&self, method: Method, who: &Account, id: &str, message: i64) -> StatusCode {
        self.status(
            method,
            &format!("/conversations/{id}/messages/{message}/pin"),
            who,
            None,
        )
        .await
    }

    async fn favorite(&self, who: &Account, message: &ChatMessage) -> (StatusCode, Vec<u8>) {
        self.call(
            Method::POST,
            "/favorites",
            who,
            Some(json!({ "conversationId": message.conversation_id, "messageId": message.id })),
        )
        .await
    }

    async fn favorites(&self, who: &Account, query: &str) -> ChatFavoritePage {
        self.ok(Method::GET, &format!("/favorites{query}"), who, None)
            .await
    }

    async fn recall(&self, who: &Account, message: &ChatMessage) -> StatusCode {
        self.status(
            Method::POST,
            &format!(
                "/conversations/{}/messages/{}/recall",
                message.conversation_id, message.id
            ),
            who,
            None,
        )
        .await
    }

    async fn dial(&self, who: &Account, conversation: &str) -> ChatCallSession {
        self.ok(
            Method::POST,
            &format!("/conversations/{conversation}/calls"),
            who,
            None,
        )
        .await
    }

    async fn call_action(&self, who: &Account, call: &str, action: &str) -> StatusCode {
        self.status(Method::POST, &format!("/calls/{call}/{action}"), who, None)
            .await
    }
}

/// 等到满足条件的事件（中间的其他事件忽略）。
async fn wait_for<T>(
    subscription: &mut Subscription,
    mut pick: impl FnMut(ChatEventPayload) -> Option<T>,
) -> T {
    loop {
        if let Some(value) = pick(next_chat_event(subscription).await) {
            return value;
        }
    }
}

#[tokio::test]
async fn health_declares_the_new_features() {
    chat_test!(ctx);
    let (_, _, body) = raw(
        &ctx.app,
        Method::GET,
        "/api/v1/health",
        &ctx.alice.token,
        None,
        vec![],
    )
    .await;
    let health: HealthResponse = parse_json(&body);
    for feature in [
        CHAT_FEATURE_PINS,
        CHAT_FEATURE_CONVERSATION_PIN,
        CHAT_FEATURE_FAVORITES,
        CHAT_FEATURE_CALLS,
    ] {
        assert!(
            health.chat_features.iter().any(|f| f == feature),
            "{feature}"
        );
    }
}

#[tokio::test]
async fn members_pin_messages_and_only_the_pinner_or_owner_unpins() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let group = ctx.group(alice, &[bob, carol]).await;
    let id = group.id.as_str();
    let first = ctx.send(alice, id, "周五发版").await;
    let second = ctx.send(bob, id, "地址在这里").await;

    let mut carol_events = ctx.listen(carol);
    assert_eq!(
        ctx.pin(Method::PUT, bob, id, first.id).await,
        StatusCode::NO_CONTENT
    );
    wait_for(&mut carol_events, |event| {
        matches!(&event, ChatEventPayload::PinsChanged { conversation_id } if conversation_id == id)
            .then_some(())
    })
    .await;
    // 重复置顶不再留系统消息。
    assert_eq!(
        ctx.pin(Method::PUT, carol, id, first.id).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.pin(Method::PUT, alice, id, second.id).await,
        StatusCode::NO_CONTENT
    );
    let notices: Vec<String> = ctx
        .messages(alice, id, "")
        .await
        .messages
        .into_iter()
        .filter(|m| m.content.contains("置顶"))
        .map(|m| m.content)
        .collect();
    assert_eq!(notices, ["BOB 置顶了一条消息", "ALICE 置顶了一条消息"]);

    let pins = ctx.pins(carol, id).await;
    assert_eq!(
        pins.iter().map(|p| p.message.id).collect::<Vec<_>>(),
        [second.id, first.id]
    );
    assert_eq!(pins[1].pinned_by_name, "BOB");
    assert!(pins.iter().all(|p| !p.can_unpin));
    assert_eq!(
        ctx.pin(Method::DELETE, carol, id, first.id).await,
        StatusCode::FORBIDDEN
    );
    assert!(ctx.pins(bob, id).await[1].can_unpin);
    assert!(!ctx.pins(bob, id).await[0].can_unpin);
    assert_eq!(
        ctx.pin(Method::DELETE, bob, id, first.id).await,
        StatusCode::NO_CONTENT
    );

    // 撤回时自动取消置顶；撤回后与系统消息都不能置顶。
    assert_eq!(ctx.recall(bob, &second).await, StatusCode::OK);
    assert!(ctx.pins(alice, id).await.is_empty());
    assert_eq!(
        ctx.pin(Method::PUT, bob, id, second.id).await,
        StatusCode::BAD_REQUEST
    );
    let system = ctx.messages(alice, id, "").await.messages[0].id;
    assert_eq!(
        ctx.pin(Method::PUT, bob, id, system).await,
        StatusCode::BAD_REQUEST
    );

    // 本人清空聊天记录后看不到以前的置顶，其他成员不受影响。
    assert_eq!(
        ctx.pin(Method::PUT, alice, id, first.id).await,
        StatusCode::NO_CONTENT
    );
    let _: ClearChatResponse = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{id}/clear"),
            carol,
            None,
        )
        .await;
    assert!(ctx.pins(carol, id).await.is_empty());
    assert_eq!(ctx.pins(bob, id).await.len(), 1);

    // 非成员不能看也不能置顶别的会话的消息。
    let direct = ctx.direct(alice, bob).await;
    assert_eq!(
        ctx.status(
            Method::GET,
            &format!("/conversations/{}/pins", direct.id),
            carol,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.pin(Method::PUT, alice, &direct.id, first.id).await,
        StatusCode::NOT_FOUND
    );

    for index in 1..MAX_CHAT_PINS {
        let message = ctx.send(alice, id, &format!("第 {index} 条")).await;
        assert_eq!(
            ctx.pin(Method::PUT, alice, id, message.id).await,
            StatusCode::NO_CONTENT
        );
    }
    let extra = ctx.send(alice, id, "超出上限").await;
    assert_eq!(
        ctx.pin(Method::PUT, alice, id, extra.id).await,
        StatusCode::CONFLICT
    );
}

#[tokio::test]
async fn pinned_conversations_are_personal() {
    chat_test!(ctx);
    let Chat { alice, bob, .. } = &ctx;
    let direct = ctx.direct(alice, bob).await;
    assert_eq!(direct.pinned_at, None);
    let mut alice_events = ctx.listen(alice);
    let path = format!("/conversations/{}", direct.id);
    let pinned: ChatConversationSummary = ctx
        .ok(Method::PATCH, &path, alice, Some(json!({ "pinned": true })))
        .await;
    assert!(pinned.pinned_at.is_some());
    assert_eq!(
        next_chat_event(&mut alice_events).await,
        ChatEventPayload::ConversationUpdated {
            conversation_id: direct.id.clone(),
            change: ChatConversationChange::Preferences,
        }
    );
    assert_eq!(ctx.conversation(bob, &direct.id).await.pinned_at, None);
    // 只改免打扰时保留置顶。
    let muted: ChatConversationSummary = ctx
        .ok(Method::PATCH, &path, alice, Some(json!({ "muted": true })))
        .await;
    assert_eq!(muted.pinned_at, pinned.pinned_at);
    let cleared: ChatConversationSummary = ctx
        .ok(
            Method::PATCH,
            &path,
            alice,
            Some(json!({ "pinned": false })),
        )
        .await;
    assert_eq!(cleared.pinned_at, None);
}

#[tokio::test]
async fn favorites_keep_a_personal_snapshot_until_recalled() {
    chat_test!(ctx);
    let Chat {
        admin,
        alice,
        bob,
        carol,
        ..
    } = &ctx;
    let group = ctx.group(alice, &[bob]).await;
    let text = ctx.send(bob, &group.id, "服务器巡检清单").await;
    let file = ctx.uploaded(bob, "报告.png", &png(64)).await;
    let image: ChatMessage = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{}/messages", group.id),
            bob,
            Some(json!({ "content": "报告.png", "msgType": "file", "fileId": file.id })),
        )
        .await;

    let mut alice_events = ctx.listen(alice);
    let (st, bytes) = ctx.favorite(alice, &text).await;
    assert_eq!(st, StatusCode::OK);
    let saved: ChatFavorite = parse_json(&bytes);
    assert_eq!(
        (saved.sender_name.as_str(), saved.conversation_name.as_str()),
        ("BOB", "项目组")
    );
    assert_eq!(
        next_chat_event(&mut alice_events).await,
        ChatEventPayload::FavoritesChanged {
            message_id: text.id,
            favorited: true
        }
    );
    let (_, bytes) = ctx.favorite(alice, &text).await;
    assert_eq!(parse_json::<ChatFavorite>(&bytes).id, saved.id);
    assert_eq!(ctx.favorite(alice, &image).await.0, StatusCode::OK);
    assert_eq!(ctx.favorite(carol, &text).await.0, StatusCode::FORBIDDEN);

    let page = ctx.favorites(alice, "?limit=1").await;
    assert!(page.has_more);
    assert_eq!(page.items[0].message_id, image.id);
    let attachment = page.items[0].attachment.clone().unwrap();
    assert!(attachment.available);
    let next = ctx
        .favorites(alice, &format!("?limit=1&beforeId={}", page.items[0].id))
        .await;
    assert_eq!(next.items[0].id, saved.id);
    assert!(!next.has_more);
    for (query, expected) in [
        ("?q=%E5%B7%A1%E6%A3%80", 1),          // 巡检
        ("?q=BOB%20%E6%8A%A5%E5%91%8A", 1),    // BOB 报告
        ("?q=%E9%A1%B9%E7%9B%AE%E7%BB%84", 2), // 项目组
        ("?q=%25", 0),
        ("?kind=file", 1),
        ("?kind=text", 1),
    ] {
        assert_eq!(
            ctx.favorites(alice, query).await.items.len(),
            expected,
            "{query}"
        );
    }
    assert!(ctx.favorites(bob, "").await.items.is_empty());

    // 退出群聊、消息被清理后收藏仍在，文件也还能下载，且不会被当作未引用文件清理。
    sqlx::query("DELETE FROM chat_messages WHERE id = ?")
        .bind(image.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE chat_files SET last_uploaded_at = '2020-01-01'")
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let cleanup = |token: String| {
        let app = ctx.app.clone();
        async move {
            let (st, _, bytes) = raw(
                &app,
                Method::POST,
                "/api/v1/admin/chat-files/cleanup",
                &token,
                None,
                vec![],
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            parse_json::<ChatFileDeleteResponse>(&bytes).deleted_count
        }
    };
    assert_eq!(cleanup(admin.token.clone()).await, 0);
    let favorite = &page.items[0];
    let uri = format!("/api/v1/chat/favorites/{}/file", favorite.id);
    let (st, _, bytes) = raw(&ctx.app, Method::GET, &uri, &alice.token, None, vec![]).await;
    assert_eq!((st, bytes), (StatusCode::OK, png(64)));
    let (st, _, _) = raw(&ctx.app, Method::GET, &uri, &bob.token, None, vec![]).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let remove = format!("/favorites/{}", favorite.id);
    assert_eq!(
        ctx.status(Method::DELETE, &remove, bob, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(ctx.favorites(alice, "").await.items.len(), 2);
    assert_eq!(
        ctx.status(Method::DELETE, &remove, alice, None).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(cleanup(admin.token.clone()).await, 1);

    // 撤回后从收藏里移除并通知本人；撤回的消息不能再收藏。
    assert_eq!(ctx.recall(bob, &text).await, StatusCode::OK);
    wait_for(&mut alice_events, |event| {
        matches!(event, ChatEventPayload::FavoritesChanged { message_id, favorited: false } if message_id == text.id)
            .then_some(())
    })
    .await;
    assert!(ctx.favorites(alice, "").await.items.is_empty());
    assert_eq!(ctx.favorite(alice, &text).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn voice_calls_ring_connect_and_leave_a_record() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let direct = ctx.direct(alice, bob).await;
    let start = format!("/conversations/{}/calls", direct.id);
    assert_eq!(
        ctx.status(Method::POST, &start, alice, None).await,
        StatusCode::CONFLICT,
        "对方不在线"
    );
    let mut alice_events = ctx.listen(alice);
    let mut bob_events = ctx.listen(bob);
    let group = ctx.group(alice, &[bob]).await;
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{}/calls", group.id),
            alice,
            None
        )
        .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        ctx.status(Method::POST, &start, carol, None).await,
        StatusCode::FORBIDDEN
    );

    let dialed = ctx.dial(alice, &direct.id).await;
    let call = dialed.call.id.clone();
    assert_eq!(dialed.call.state, ChatCallState::Ringing);
    let relay = &dialed.ice_servers[0];
    assert_eq!(relay.urls, ["turn:relay.test:3478?transport=udp"]);
    assert!(relay.username.as_deref().unwrap().ends_with(&alice.id));
    let incoming = wait_for(&mut bob_events, |event| match event {
        ChatEventPayload::CallIncoming { call, muted } => Some((*call, muted)),
        _ => None,
    })
    .await;
    assert_eq!((incoming.0.id.as_str(), incoming.1), (call.as_str(), false));
    assert_eq!(
        (
            incoming.0.caller_name.as_str(),
            incoming.0.callee_name.as_str()
        ),
        ("ALICE", "BOB")
    );
    let ringing: Option<ChatCall> = ctx.ok(Method::GET, "/calls/ringing", bob, None).await;
    assert_eq!(ringing.unwrap().id, call);
    let none: Option<ChatCall> = ctx.ok(Method::GET, "/calls/ringing", alice, None).await;
    assert!(none.is_none());
    // 占线，以及对方正在呼叫自己。
    assert_eq!(
        ctx.status(Method::POST, &start, bob, None).await,
        StatusCode::CONFLICT
    );

    let signal = |kind: &str| Some(json!({ "kind": kind, "data": "{\"sdp\":\"v=0\"}" }));
    let signal_path = format!("/calls/{call}/signal");
    assert_eq!(
        ctx.status(Method::POST, &signal_path, alice, signal("offer"))
            .await,
        StatusCode::NOT_FOUND,
        "接听前不能发信令"
    );
    assert_eq!(
        ctx.call_action(carol, &call, "accept").await,
        StatusCode::NOT_FOUND
    );
    let answered: ChatCallSession = ctx
        .ok(Method::POST, &format!("/calls/{call}/accept"), bob, None)
        .await;
    assert_eq!(answered.call.state, ChatCallState::Active);
    assert_eq!(
        ctx.call_action(bob, &call, "accept").await,
        StatusCode::CONFLICT
    );
    for events in [&mut alice_events, &mut bob_events] {
        wait_for(events, |event| {
            matches!(&event, ChatEventPayload::CallAccepted { call_id } if *call_id == call)
                .then_some(())
        })
        .await;
    }
    assert_eq!(
        ctx.status(Method::POST, &signal_path, alice, signal("offer"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.status(Method::POST, &signal_path, alice, signal("other"))
            .await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::CallSignal {
            call_id: call.clone(),
            kind: "offer".into(),
            data: "{\"sdp\":\"v=0\"}".into(),
        }
    );
    assert_eq!(
        ctx.call_action(bob, &call, "ping").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.call_action(carol, &call, "ping").await,
        StatusCode::NOT_FOUND
    );
    // 其他人不能挂断（按已结束处理，不影响通话）。
    assert_eq!(
        ctx.call_action(carol, &call, "hangup").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.call_action(alice, &call, "ping").await,
        StatusCode::NO_CONTENT
    );

    assert_eq!(
        ctx.call_action(bob, &call, "hangup").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ctx.call_action(alice, &call, "hangup").await,
        StatusCode::NO_CONTENT
    );
    wait_for(&mut alice_events, |event| {
        matches!(
            event,
            ChatEventPayload::CallEnded {
                result: ChatCallResult::Completed,
                ..
            }
        )
        .then_some(())
    })
    .await;
    let history = ctx.messages(alice, &direct.id, "").await.messages;
    assert_eq!(history.len(), 1);
    let record = &history[0];
    assert_eq!(record.msg_type, ChatMessageType::Call);
    assert!(record.content.starts_with("语音通话 00:0"));
    assert!(matches!(
        record.call,
        Some(ChatCallRecord { result: ChatCallResult::Completed, duration_seconds }) if duration_seconds <= 3
    ));
    assert_eq!(record.sender_id.as_deref(), Some(alice.id.as_str()));
    // 接过的通话不算未读；记录不能撤回、置顶或收藏。
    assert_eq!(ctx.conversation(bob, &direct.id).await.unread_count, 0);
    assert_eq!(ctx.recall(alice, record).await, StatusCode::BAD_REQUEST);
    assert_eq!(
        ctx.pin(Method::PUT, bob, &direct.id, record.id).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(ctx.favorite(bob, record).await.0, StatusCode::BAD_REQUEST);

    // 对方没接就取消：记为未读。再次呼叫后对方拒绝：不增加未读。
    let cancelled = ctx.dial(alice, &direct.id).await.call.id;
    assert_eq!(
        ctx.call_action(alice, &cancelled, "hangup").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(ctx.conversation(bob, &direct.id).await.unread_count, 1);
    let declined = ctx.dial(bob, &direct.id).await.call.id;
    assert_eq!(
        ctx.call_action(alice, &declined, "hangup").await,
        StatusCode::NO_CONTENT
    );
    let results: Vec<ChatCallResult> = ctx
        .messages(bob, &direct.id, "")
        .await
        .messages
        .iter()
        .filter_map(|m| m.call.map(|call| call.result))
        .collect();
    assert_eq!(
        results,
        [
            ChatCallResult::Completed,
            ChatCallResult::Cancelled,
            ChatCallResult::Declined
        ]
    );
    assert_eq!(ctx.conversation(alice, &direct.id).await.unread_count, 0);
}

#[tokio::test]
async fn voice_calls_can_be_turned_off() {
    chat_test!(ctx, |config| config.chat_calls_enabled = false);
    let _events = ctx.listen(&ctx.bob);
    let direct = ctx.direct(&ctx.alice, &ctx.bob).await;
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{}/calls", direct.id),
            &ctx.alice,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );
}
