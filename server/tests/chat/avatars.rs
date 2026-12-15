//! v3.2.16 个人头像与群头像。

use axum::body::Body;
use sha2::{Digest, Sha256};
use task_reminder_core::chat::{AvatarState, AVATAR_MAX_BYTES, CHAT_FEATURE_AVATARS};
use task_reminder_core::protocol::HealthResponse;

use super::*;

fn png(seed: u8) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend([seed; 64]);
    bytes
}

fn sha_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl Chat {
    async fn avatar_call(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Vec<u8>,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        let request = Request::builder()
            .method(method)
            .uri(format!("/api/v1/chat{path}"))
            .header(header::AUTHORIZATION, format!("Bearer {}", who.token))
            .body(Body::from(body))
            .unwrap();
        let resp = self.app.clone().oneshot(request).await.unwrap();
        let (status, headers) = (resp.status(), resp.headers().clone());
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, headers, bytes.to_vec())
    }

    async fn stored_avatars(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM chat_avatars")
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn user_avatars_are_visible_deduplicated_and_released() {
    chat_test!(ctx);
    let Chat {
        admin,
        alice,
        bob,
        carol,
        ..
    } = &ctx;
    let (_, bytes) = send_json::<()>(&ctx.app, Method::GET, "/api/v1/health", None, None).await;
    let health: HealthResponse = parse_json(&bytes);
    assert!(health
        .chat_features
        .iter()
        .any(|f| f == CHAT_FEATURE_AVATARS));

    let mut bob_events = ctx.listen(bob);
    let (image, hash) = (png(1), sha_hex(&png(1)));
    let (st, _, body) = ctx
        .avatar_call(Method::PUT, "/avatar", alice, image.clone())
        .await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let state: AvatarState = parse_json(&body);
    assert_eq!(state.avatar.as_deref(), Some(hash.as_str()));
    assert_eq!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::UserAvatarChanged {
            user_id: alice.id.clone(),
            avatar: Some(hash.clone()),
        }
    );
    // 同一张再传一次不算变化。
    ctx.avatar_call(Method::PUT, "/avatar", alice, image.clone())
        .await;
    assert_silent(&mut bob_events).await;

    let mine: AvatarState = ctx.ok(Method::GET, "/avatar", alice, None).await;
    assert_eq!(mine.avatar.as_deref(), Some(hash.as_str()));
    let contacts: Vec<ChatContact> = ctx.ok(Method::GET, "/contacts", bob, None).await;
    let contact = contacts.iter().find(|c| c.id == alice.id).unwrap();
    assert_eq!(contact.avatar.as_deref(), Some(hash.as_str()));
    let direct = ctx.direct(bob, alice).await;
    assert_eq!(
        direct.peer.unwrap().avatar.as_deref(),
        Some(hash.as_str()),
        "私聊对方的资料带头像"
    );
    let lobby: ChatConversationDetail = ctx
        .ok(
            Method::GET,
            &format!("/conversations/{PUBLIC_LOBBY_ID}"),
            bob,
            None,
        )
        .await;
    assert!(lobby
        .members
        .iter()
        .any(|m| m.user_id == alice.id && m.avatar.as_deref() == Some(hash.as_str())));

    let path = format!("/avatars/{hash}");
    let (st, headers, body) = ctx.avatar_call(Method::GET, &path, carol, vec![]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(body, image);
    assert_eq!(
        ctx.avatar_call(Method::GET, "/avatars/..%2Fx", carol, vec![])
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    // 同一内容只存一份：还有人用时不删除。
    ctx.avatar_call(Method::PUT, "/avatar", carol, image).await;
    assert_eq!(ctx.stored_avatars().await, 1);
    ctx.avatar_call(Method::PUT, "/avatar", alice, png(2)).await;
    assert_eq!(ctx.stored_avatars().await, 2);
    let (st, _, _) = ctx
        .avatar_call(Method::DELETE, "/avatar", alice, vec![])
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ctx.stored_avatars().await, 1);

    // 删除账号时释放它的头像。
    let (st, _) = send_json::<()>(
        &ctx.app,
        Method::DELETE,
        &format!("/api/v1/admin/users/{}", carol.id),
        Some(&admin.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(ctx.stored_avatars().await, 0);
}

#[tokio::test]
async fn avatars_reject_other_formats_and_large_files() {
    chat_test!(ctx);
    let alice = &ctx.alice;
    let mut large = png(1);
    large.resize(AVATAR_MAX_BYTES + 1, 0);
    for (body, expected) in [
        (vec![], StatusCode::BAD_REQUEST),
        (b"<svg xmlns=\"x\"/>".to_vec(), StatusCode::BAD_REQUEST),
        (b"GIF89a....".to_vec(), StatusCode::BAD_REQUEST),
        (large, StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let (st, _, _) = ctx.avatar_call(Method::PUT, "/avatar", alice, body).await;
        assert_eq!(st, expected);
    }
    assert_eq!(ctx.stored_avatars().await, 0);
}

#[tokio::test]
async fn only_the_owner_changes_a_group_avatar() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let group: ChatConversationSummary = ctx
        .ok(
            Method::POST,
            "/conversations/group",
            alice,
            Some(json!({ "name": "项目组", "memberIds": [bob.id] })),
        )
        .await;
    assert_eq!(group.avatar, None);
    let path = format!("/conversations/{}/avatar", group.id);
    for who in [bob, carol] {
        let (st, _, _) = ctx.avatar_call(Method::PUT, &path, who, png(3)).await;
        assert_eq!(st, StatusCode::FORBIDDEN);
    }

    let mut bob_events = ctx.listen(bob);
    let (st, _, body) = ctx.avatar_call(Method::PUT, &path, alice, png(3)).await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let summary: ChatConversationSummary = parse_json(&body);
    assert_eq!(summary.avatar, Some(sha_hex(&png(3))));
    assert_eq!(
        next_chat_event(&mut bob_events).await,
        ChatEventPayload::ConversationUpdated {
            conversation_id: group.id.clone(),
            change: ChatConversationChange::AvatarChanged,
        }
    );
    let seen = ctx.conversation(bob, &group.id).await;
    assert_eq!(seen.avatar, Some(sha_hex(&png(3))));
    assert_eq!(seen.last_message.unwrap().content, "ALICE 更换了群头像");

    let (st, _, _) = ctx.avatar_call(Method::DELETE, &path, alice, vec![]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ctx.conversation(bob, &group.id).await.avatar, None);
    assert_eq!(ctx.stored_avatars().await, 0);

    // 私聊没有群头像。
    let direct = ctx.direct(alice, bob).await;
    let (st, _, _) = ctx
        .avatar_call(
            Method::PUT,
            &format!("/conversations/{}/avatar", direct.id),
            alice,
            png(3),
        )
        .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
}
