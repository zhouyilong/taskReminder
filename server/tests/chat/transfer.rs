//! 文件传输助手（v3.2.21）。

use super::*;
use task_reminder_core::drive::DriveSpace;

impl Chat {
    async fn transfer(&self, who: &Account) -> ChatConversationSummary {
        let mut found = self.conversations(who).await;
        found.retain(|item| item.kind == ChatConversationKind::Transfer);
        assert_eq!(found.len(), 1, "每个账号恰好一个文件传输助手");
        found.remove(0)
    }

    async fn stored_messages(&self, conversation: &str) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM chat_messages WHERE conversation_id = ?")
            .bind(conversation)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn transfer_assistant_is_private_and_reaches_own_devices() {
    chat_test!(ctx);
    let Chat { alice, bob, .. } = &ctx;
    // 两台设备同时首次打开，也只建一个。
    let (first, second) = tokio::join!(ctx.transfer(alice), ctx.transfer(alice));
    assert_eq!(first.id, second.id);
    assert_eq!(first.name, "文件传输助手");
    assert_eq!(
        (first.member_count, first.peer.is_none(), first.unread_count),
        (1, true, 0)
    );
    let id = first.id;
    assert_ne!(ctx.transfer(bob).await.id, id);
    assert_eq!(
        ctx.status(
            Method::GET,
            &format!("/conversations/{id}/messages"),
            bob,
            None
        )
        .await,
        StatusCode::FORBIDDEN
    );

    // 发出的内容推送到自己的其他设备，不算未读，别人收不到。
    let mut own = ctx.listen(alice);
    let mut other = ctx.listen(bob);
    let text = ctx.send(alice, &id, "家里的 Wi-Fi 密码").await;
    assert!(matches!(
        next_chat_event(&mut own).await,
        ChatEventPayload::MessageCreated { conversation_kind: ChatConversationKind::Transfer, conversation_name, message, .. }
            if message.id == text.id && conversation_name == "文件传输助手"
    ));
    assert_silent(&mut other).await;
    let file = ctx
        .file_message(alice, &id, "合同.pdf", b"%PDF-1.7 demo", "file")
        .await;
    let summary = ctx.transfer(alice).await;
    assert_eq!(summary.unread_count, 0);
    assert_eq!(summary.last_message.unwrap().id, file.id);

    // 只有自己，不能加人、打电话。
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{id}/members"),
            alice,
            Some(json!({ "userIds": [bob.id] })),
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // v3.2.22：有自己的微盘，排在“我的微盘”之后、其他会话之前；聊天文件照常按会话列出。
    let spaces: Vec<DriveSpace> = {
        let (status, body) = send_json(
            &ctx.app,
            Method::GET,
            "/api/v1/drive/spaces",
            Some(&alice.token),
            None::<&Value>,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        parse_json(&body)
    };
    assert_eq!(spaces[0].key, "personal");
    assert_eq!(spaces[1].key, id);
    let (status, body) = send_json(
        &ctx.app,
        Method::GET,
        &format!("/api/v1/drive/spaces/{id}/chat-files"),
        Some(&alice.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let files: ChatSearchPage = parse_json(&body);
    assert_eq!(files.messages.len(), 1);
    let (status, _) = send_json(
        &ctx.app,
        Method::GET,
        &format!("/api/v1/drive/spaces/{id}/snapshot"),
        Some(&alice.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // 别人看不到。
    let (status, _) = send_json(
        &ctx.app,
        Method::GET,
        &format!("/api/v1/drive/spaces/{id}/snapshot"),
        Some(&bob.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn deleting_in_the_transfer_assistant_really_deletes() {
    chat_test!(ctx);
    let Chat { admin, alice, .. } = &ctx;
    let id = ctx.transfer(alice).await.id;
    let mut sent = Vec::new();
    for content in ["一", "二", "三"] {
        sent.push(ctx.send(alice, &id, content).await);
    }
    ctx.ok::<Value>(
        Method::POST,
        "/favorites",
        alice,
        Some(json!({ "conversationId": id, "messageId": sent[2].id })),
    )
    .await;

    // 不带 forEveryone 也直接删除，收藏的快照保留。
    ctx.ok::<Value>(
        Method::POST,
        &format!("/conversations/{id}/messages/hide"),
        alice,
        Some(json!({ "messageIds": [sent[2].id] })),
    )
    .await;
    assert_eq!(ctx.stored_messages(&id).await, 2);
    assert_eq!(
        ctx.transfer(alice).await.last_message.unwrap().id,
        sent[1].id
    );
    let favorites: ChatFavoritePage = ctx.ok(Method::GET, "/favorites", alice, None).await;
    assert_eq!(favorites.items.len(), 1);

    ctx.ok::<Value>(
        Method::POST,
        &format!("/conversations/{id}/clear"),
        alice,
        None,
    )
    .await;
    assert_eq!(ctx.stored_messages(&id).await, 0);
    assert!(ctx.transfer(alice).await.last_message.is_none());
    ctx.send(alice, &id, "清空后照常使用").await;
    assert_eq!(ctx.messages(alice, &id, "").await.messages.len(), 1);

    // 删除账号时不留下没有主人的会话与消息。
    let (status, _) = send_json(
        &ctx.app,
        Method::DELETE,
        &format!("/api/v1/admin/users/{}", alice.id),
        Some(&admin.token),
        None::<&Value>,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(ctx.stored_messages(&id).await, 0);
    let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chat_conversations WHERE id = ?")
        .bind(&id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(left, 0);
}
