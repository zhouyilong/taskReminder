//! v3.2.6 聊天图片与文件、正在输入、后台聊天文件管理。

use axum::body::Body;
use sha2::{Digest, Sha256};
use task_reminder_core::chat::{ChatUploadedFile, CHAT_FEATURE_FILES, CHAT_FEATURE_TYPING};
use task_reminder_core::console::{
    AdminChatFile, AdminChatFileStats, ChatFileDeleteResponse, PagedResponse,
};
use task_reminder_core::protocol::HealthResponse;

use super::*;

const BOUNDARY: &str = "chat-file-test-boundary";

pub(super) fn png(extra: usize) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
    bytes.extend((0..extra).map(|i| (i % 251) as u8));
    bytes
}

fn sha_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub(super) async fn raw(
    app: &axum::Router,
    method: Method,
    uri: &str,
    token: &str,
    content_type: Option<String>,
    body: Vec<u8>,
) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    let resp = app
        .clone()
        .oneshot(builder.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

impl Chat {
    async fn upload(
        &self,
        who: &Account,
        name: &str,
        bytes: &[u8],
        sha256: Option<&str>,
    ) -> (StatusCode, Vec<u8>) {
        let mut body = Vec::new();
        if let Some(sha) = sha256 {
            body.extend(
                format!(
                    "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"sha256\"\r\n\r\n{sha}\r\n"
                )
                .bytes(),
            );
        }
        body.extend(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n"
            )
            .bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend(format!("\r\n--{BOUNDARY}--\r\n").bytes());
        let (status, _, bytes) = raw(
            &self.app,
            Method::POST,
            "/api/v1/chat/files",
            &who.token,
            Some(format!("multipart/form-data; boundary={BOUNDARY}")),
            body,
        )
        .await;
        (status, bytes)
    }

    pub(super) async fn uploaded(
        &self,
        who: &Account,
        name: &str,
        bytes: &[u8],
    ) -> ChatUploadedFile {
        let (status, body) = self.upload(who, name, bytes, Some(&sha_hex(bytes))).await;
        assert!(
            status == StatusCode::CREATED || status == StatusCode::OK,
            "{status} {}",
            String::from_utf8_lossy(&body)
        );
        parse_json(&body)
    }

    pub(super) async fn send_file(
        &self,
        who: &Account,
        conversation: &str,
        file: &ChatUploadedFile,
        msg_type: &str,
    ) -> (StatusCode, Vec<u8>) {
        self.call(
            Method::POST,
            &format!("/conversations/{conversation}/messages"),
            who,
            Some(json!({
                "content": file.name,
                "msgType": msg_type,
                "fileId": file.id,
                "clientMsgId": format!("file-{}-{}", msg_type, file.id),
            })),
        )
        .await
    }

    async fn download(
        &self,
        who: &Account,
        conversation: &str,
        message_id: i64,
    ) -> (StatusCode, axum::http::HeaderMap, Vec<u8>) {
        raw(
            &self.app,
            Method::GET,
            &format!("/api/v1/chat/conversations/{conversation}/messages/{message_id}/file"),
            &who.token,
            None,
            Vec::new(),
        )
        .await
    }

    async fn file_count(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM chat_files")
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn upload_deduplicates_and_downloads_by_message() {
    chat_test!(ctx);
    let (st, body) = send_json::<()>(&ctx.app, Method::GET, "/api/v1/health", None, None).await;
    assert_eq!(st, StatusCode::OK);
    let health: HealthResponse = parse_json(&body);
    assert!(health.chat_features.iter().any(|f| f == CHAT_FEATURE_FILES));
    assert!(health
        .chat_features
        .iter()
        .any(|f| f == CHAT_FEATURE_TYPING));
    let limits = health.chat_file_limits.expect("返回文件上限");
    assert_eq!(limits.image_max_bytes, 1024 * 1024);

    let image = png(4096);
    let sha = sha_hex(&image);
    let (st, body) = ctx
        .upload(&ctx.alice, "C:\\截图\\屏幕截图.png", &image, Some(&sha))
        .await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let first: ChatUploadedFile = parse_json(&body);
    assert_eq!(first.kind, ChatMessageType::Image);
    assert_eq!(first.mime, "image/png");
    assert_eq!(first.name, "屏幕截图.png");
    assert_eq!(first.sha256, sha);
    assert!(!first.deduplicated);

    // 同一内容再次上传：复用同一条记录与同一个磁盘文件。
    let (st, body) = ctx.upload(&ctx.bob, "另一个名字.png", &image, None).await;
    assert_eq!(st, StatusCode::OK);
    let second: ChatUploadedFile = parse_json(&body);
    assert_eq!(second.id, first.id);
    assert!(second.deduplicated);
    assert_eq!(second.name, "另一个名字.png");
    assert_eq!(ctx.file_count().await, 1);
    let stored = ctx
        .state
        .config
        .chat_files_storage_dir
        .join(&sha[..2])
        .join(&sha);
    assert_eq!(std::fs::read(&stored).unwrap(), image);

    // 哈希与内容不一致时拒绝。
    let (st, _) = ctx.upload(&ctx.alice, "x.png", &png(10), Some(&sha)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // 秒传：哈希与大小都一致才命中。
    let lookup =
        |sha: String, size: usize| json!({ "sha256": sha, "size": size, "name": "秒传.png" });
    let hit: ChatUploadedFile = ctx
        .ok(
            Method::POST,
            "/files/lookup",
            &ctx.carol,
            Some(lookup(sha.clone(), image.len())),
        )
        .await;
    assert_eq!(hit.id, first.id);
    assert!(hit.deduplicated);
    assert_eq!(
        ctx.status(
            Method::POST,
            "/files/lookup",
            &ctx.carol,
            Some(lookup(sha.clone(), image.len() + 1)),
        )
        .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.status(
            Method::POST,
            "/files/lookup",
            &ctx.carol,
            Some(lookup("0".repeat(64), 10)),
        )
        .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ctx.status(
            Method::POST,
            "/files/lookup",
            &ctx.carol,
            Some(lookup("xyz".to_string(), 10)),
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 超过文件上限：413；超过图片上限的图片按文件处理。
    let (st, _) = ctx
        .upload(&ctx.alice, "big.bin", &vec![7u8; 2 * 1024 * 1024 + 1], None)
        .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    let big_image = ctx
        .uploaded(&ctx.alice, "big.png", &png(1024 * 1024 + 10))
        .await;
    assert_eq!(big_image.kind, ChatMessageType::File);
    let svg = ctx
        .uploaded(
            &ctx.alice,
            "a.svg",
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .await;
    assert_eq!(svg.kind, ChatMessageType::File);
    assert_eq!(svg.mime, "application/octet-stream");

    // 发送图片消息，成员可以下载，非成员不行。
    let direct = ctx.direct(&ctx.alice, &ctx.bob).await;
    let (st, body) = ctx.send_file(&ctx.alice, &direct.id, &first, "image").await;
    assert_eq!(st, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let message: ChatMessage = parse_json(&body);
    assert_eq!(message.msg_type, ChatMessageType::Image);
    assert_eq!(message.content, "屏幕截图.png");
    let attachment = message.attachment.clone().expect("图片消息带附件");
    assert!(attachment.available);
    assert!(attachment.thumbnail_sha256.is_none());
    assert_eq!(attachment.sha256, sha);
    assert_eq!(attachment.size, image.len() as i64);

    let (st, headers, bytes) = ctx.download(&ctx.bob, &direct.id, message.id).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bytes, image);
    assert_eq!(headers["x-content-sha256"], sha.as_str());
    assert_eq!(headers[header::CONTENT_TYPE], "image/png");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    let (st, _, _) = ctx.download(&ctx.carol, &direct.id, message.id).await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // 不是图片的文件不能发成图片；文件消息下载时一律按二进制返回。
    let (st, _) = ctx.send_file(&ctx.alice, &direct.id, &svg, "image").await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, body) = ctx.send_file(&ctx.alice, &direct.id, &svg, "file").await;
    assert_eq!(st, StatusCode::OK);
    let svg_message: ChatMessage = parse_json(&body);
    let (_, headers, _) = ctx.download(&ctx.bob, &direct.id, svg_message.id).await;
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disposition.starts_with("attachment;"));

    // 列表与引用摘要带上附件信息；文件名参与搜索。
    let page = ctx.messages(&ctx.bob, &direct.id, "").await;
    let listed = page.messages.iter().find(|m| m.id == message.id).unwrap();
    assert_eq!(listed.attachment.as_ref().unwrap().sha256, sha);
    let reply: ChatMessage = ctx
        .ok(
            Method::POST,
            &format!("/conversations/{}/messages", direct.id),
            &ctx.bob,
            Some(json!({ "content": "收到", "replyToId": svg_message.id })),
        )
        .await;
    assert_eq!(reply.reply_to.unwrap().content, "[文件] a.svg");
    let found: ChatSearchPage = ctx
        .ok(
            Method::GET,
            &format!("/conversations/{}/messages/search?q=svg", direct.id),
            &ctx.bob,
            None,
        )
        .await;
    assert_eq!(found.messages.len(), 1);

    // 缺少文件或文件不存在时拒绝。
    assert_eq!(
        ctx.status(
            Method::POST,
            &format!("/conversations/{}/messages", direct.id),
            &ctx.alice,
            Some(json!({ "content": "x.png", "msgType": "file", "fileId": "missing" })),
        )
        .await,
        StatusCode::BAD_REQUEST
    );

    // 撤回解除引用，之后下载 404。
    let recalled: ChatMessage = ctx
        .ok(
            Method::POST,
            &format!(
                "/conversations/{}/messages/{}/recall",
                direct.id, message.id
            ),
            &ctx.alice,
            None,
        )
        .await;
    assert!(recalled.attachment.is_none());
    let (st, _, _) = ctx.download(&ctx.bob, &direct.id, message.id).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn typing_reaches_other_members_with_throttle() {
    chat_test!(ctx);
    let direct = ctx.direct(&ctx.alice, &ctx.bob).await;
    let mut bob = ctx.listen(&ctx.bob);
    let mut alice = ctx.listen(&ctx.alice);
    let path = format!("/conversations/{}/typing", direct.id);
    assert_eq!(
        ctx.status(Method::POST, &path, &ctx.alice, None).await,
        StatusCode::NO_CONTENT
    );
    match next_chat_event(&mut bob).await {
        ChatEventPayload::Typing {
            conversation_id,
            user_id,
            user_name,
        } => {
            assert_eq!(conversation_id, direct.id);
            assert_eq!(user_id, ctx.alice.id);
            assert_eq!(user_name, "ALICE");
        }
        other => panic!("意外的事件 {other:?}"),
    }
    assert_silent(&mut alice).await;
    // 2 秒内重复上报只转发一次。
    assert_eq!(
        ctx.status(Method::POST, &path, &ctx.alice, None).await,
        StatusCode::NO_CONTENT
    );
    assert_silent(&mut bob).await;
    // 非成员不能上报。
    assert_eq!(
        ctx.status(Method::POST, &path, &ctx.carol, None).await,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn console_lists_cleans_and_deletes_chat_files() {
    chat_test!(ctx);
    let direct = ctx.direct(&ctx.alice, &ctx.bob).await;
    let kept = ctx.uploaded(&ctx.alice, "kept.png", &png(100)).await;
    let (st, body) = ctx.send_file(&ctx.alice, &direct.id, &kept, "image").await;
    assert_eq!(st, StatusCode::OK);
    let message: ChatMessage = parse_json(&body);
    let fresh_orphan = ctx.uploaded(&ctx.alice, "fresh.txt", b"fresh").await;
    let old_orphan = ctx.uploaded(&ctx.alice, "old.txt", b"old orphan").await;
    sqlx::query(
        "UPDATE chat_files SET last_uploaded_at = UTC_TIMESTAMP(3) - INTERVAL 2 DAY,
                created_at = UTC_TIMESTAMP(3) - INTERVAL 9 DAY WHERE id = ?",
    )
    .bind(&old_orphan.id)
    .execute(&ctx.state.pool)
    .await
    .unwrap();

    let admin = |method: Method, path: &str, body: Option<Value>| {
        let app = ctx.app.clone();
        let token = ctx.admin.token.clone();
        let path = format!("/api/v1/admin{path}");
        async move { send_json(&app, method, &path, Some(&token), body.as_ref()).await }
    };

    // 普通账号没有权限。
    let (st, _) = send_json::<()>(
        &ctx.app,
        Method::GET,
        "/api/v1/admin/chat-files",
        Some(&ctx.alice.token),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, body) = admin(Method::GET, "/chat-files/stats", None).await;
    assert_eq!(st, StatusCode::OK);
    let stats: AdminChatFileStats = parse_json(&body);
    assert_eq!(stats.total_count, 3);
    assert_eq!(stats.image_count, 1);
    assert_eq!(stats.orphan_count, 2);
    assert_eq!(stats.cleanable_count, 1);
    // v3.2.7：图片占用、近 7 天上传（旧文件不算）与最近上传时间。
    assert_eq!(stats.image_bytes, png(100).len() as i64);
    assert_eq!(stats.recent_count, 2);
    assert_eq!(
        stats.recent_bytes,
        png(100).len() as i64 + b"fresh".len() as i64
    );
    assert!(stats.last_uploaded_at.is_some());

    let (st, body) = admin(Method::GET, "/chat-files?orphan=true&pageSize=10", None).await;
    assert_eq!(st, StatusCode::OK);
    let orphans: PagedResponse<AdminChatFile> = parse_json(&body);
    assert_eq!(orphans.total, 2);
    let (_, body) = admin(Method::GET, "/chat-files?keyword=kept", None).await;
    let found: PagedResponse<AdminChatFile> = parse_json(&body);
    assert_eq!(found.items.len(), 1);
    assert_eq!(found.items[0].ref_count, 1);
    assert_eq!(found.items[0].uploader_name.as_deref(), Some("ALICE"));

    // 一键清理只删上传超过 24 小时且没有引用的。
    let (st, body) = admin(Method::POST, "/chat-files/cleanup", None).await;
    assert_eq!(st, StatusCode::OK);
    let cleaned: ChatFileDeleteResponse = parse_json(&body);
    assert_eq!(cleaned.deleted_count, 1);
    assert_eq!(cleaned.freed_bytes, b"old orphan".len() as i64);
    let old_path = ctx
        .state
        .config
        .chat_files_storage_dir
        .join(&old_orphan.sha256[..2])
        .join(&old_orphan.sha256);
    assert!(!old_path.exists());

    // 后台下载。
    let (st, _, bytes) = raw(
        &ctx.app,
        Method::GET,
        &format!("/api/v1/admin/chat-files/{}/download", fresh_orphan.id),
        &ctx.admin.token,
        None,
        Vec::new(),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(bytes, b"fresh");

    // 删除被引用的文件：消息保留，附件标记为不可用，下载 404。
    let (st, body) = admin(
        Method::POST,
        "/chat-files/batch-delete",
        Some(json!({ "ids": [kept.id, fresh_orphan.id, "missing"] })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let deleted: ChatFileDeleteResponse = parse_json(&body);
    assert_eq!(deleted.deleted_count, 2);
    assert_eq!(ctx.file_count().await, 0);
    let page = ctx.messages(&ctx.bob, &direct.id, "").await;
    let listed = page.messages.iter().find(|m| m.id == message.id).unwrap();
    assert!(!listed.attachment.as_ref().unwrap().available);
    let (st, _, _) = ctx.download(&ctx.bob, &direct.id, message.id).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = admin(Method::DELETE, &format!("/chat-files/{}", kept.id), None).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE action LIKE 'chat_file.%' ORDER BY id",
    )
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(actions, vec!["chat_file.cleanup", "chat_file.delete"]);
}

#[tokio::test]
async fn thumbnail_is_smaller_authorized_and_deleted_with_the_original() {
    chat_test!(ctx);
    let direct = ctx.direct(&ctx.alice, &ctx.bob).await;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(800, 400)
        .write_to(&mut bytes, image::ImageFormat::Bmp)
        .unwrap();
    let file = ctx.uploaded(&ctx.alice, "photo.bmp", bytes.get_ref()).await;
    let (status, body) = ctx.send_file(&ctx.alice, &direct.id, &file, "image").await;
    assert_eq!(status, StatusCode::OK);
    let msg: ChatMessage = parse_json(&body);
    let hash = msg.attachment.unwrap().thumbnail_sha256.unwrap();
    let url = format!(
        "/api/v1/chat/conversations/{}/messages/{}/file?thumbnail=true",
        direct.id, msg.id
    );
    let (st, headers, jpeg) = raw(&ctx.app, Method::GET, &url, &ctx.bob.token, None, vec![]).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(sha_hex(&jpeg), hash);
    assert!(jpeg.len() < bytes.get_ref().len());
    let (status, body) = send_json::<()>(
        &ctx.app,
        Method::GET,
        "/api/v1/admin/chat-files/stats",
        Some(&ctx.admin.token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stats: AdminChatFileStats = parse_json(&body);
    assert_eq!(
        stats.total_bytes,
        (bytes.get_ref().len() + jpeg.len()) as i64
    );
    assert_eq!(stats.total_count, 1);
    let decoded = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (640, 320));
    assert_eq!(
        ctx.download(&ctx.bob, &direct.id, msg.id).await.2,
        bytes.into_inner()
    );
    assert_eq!(
        raw(&ctx.app, Method::GET, &url, &ctx.carol.token, None, vec![])
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    let stored = ctx
        .state
        .config
        .chat_files_storage_dir
        .join(&file.sha256[..2])
        .join(&file.sha256);
    assert!(stored.with_extension("preview.jpg").exists());
    let (status, _) = send_json::<()>(
        &ctx.app,
        Method::DELETE,
        &format!("/api/v1/admin/chat-files/{}", file.id),
        Some(&ctx.admin.token),
        None,
    )
    .await;
    assert!(status.is_success());
    assert!(!stored.exists());
    assert!(!stored.with_extension("preview.jpg").exists());
}
