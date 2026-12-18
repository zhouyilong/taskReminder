//! v3.2.23：微盘分享（提取码、有效期、公开访问、应用内保存、失效与限流）。

use axum::http::header;
use task_reminder_core::drive::DriveSnapshot;
use task_reminder_core::drive_share::{
    DriveShare, ShareUnlockResponse, SharedContent, SharedInfo, CHAT_FEATURE_DRIVE_SHARE,
    STATUS_ACTIVE, STATUS_EXPIRED, STATUS_INVALID,
};
use task_reminder_core::protocol::HealthResponse;

use super::files::{png, raw};
use super::*;

impl Chat {
    async fn share_call(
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

    async fn share_ok<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        who: &Account,
        body: Option<Value>,
    ) -> T {
        let (status, bytes) = self.share_call(method, path, who, body).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{path} -> {}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    async fn new_folder(
        &self,
        who: &Account,
        key: &str,
        parent: Option<&str>,
        name: &str,
    ) -> String {
        self.share_ok::<Value>(
            Method::POST,
            &format!("/spaces/{key}/folders"),
            who,
            Some(json!({ "parentId": parent, "name": name })),
        )
        .await["ids"][0]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn new_file(
        &self,
        who: &Account,
        key: &str,
        parent: Option<&str>,
        name: &str,
        bytes: &[u8],
    ) -> String {
        let file = self.uploaded(who, name, bytes).await;
        self.share_ok::<Value>(
            Method::POST,
            &format!("/spaces/{key}/files"),
            who,
            Some(json!({ "parentId": parent, "files": [{ "fileId": file.id, "name": name }] })),
        )
        .await["ids"][0]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn create_share(&self, who: &Account, key: &str, body: Value) -> DriveShare {
        self.share_ok(
            Method::POST,
            &format!("/spaces/{key}/shares"),
            who,
            Some(body),
        )
        .await
    }

    async fn my_shares(&self, who: &Account) -> Vec<DriveShare> {
        self.share_ok(Method::GET, "/shares", who, None).await
    }

    /// 不带登录令牌的公开请求。
    async fn public(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Vec<u8>) {
        send_json(
            &self.app,
            method,
            &format!("/api/v1/shares/{path}"),
            None,
            body.as_ref(),
        )
        .await
    }

    async fn info(&self, code: &str) -> SharedInfo {
        let (status, bytes) = self.public(Method::GET, code, None).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json(&bytes)
    }

    async fn unlock(&self, code: &str, password: &str) -> (StatusCode, Vec<u8>) {
        self.public(
            Method::POST,
            &format!("{code}/unlock"),
            Some(json!({ "password": password })),
        )
        .await
    }

    async fn token(&self, code: &str, password: &str) -> String {
        let (status, bytes) = self.unlock(code, password).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&bytes)
        );
        parse_json::<ShareUnlockResponse>(&bytes).token
    }

    async fn set_expires(&self, share_id: &str, past: bool) {
        sqlx::query(if past {
            "UPDATE drive_shares SET expires_at = UTC_TIMESTAMP(3) - INTERVAL 1 MINUTE WHERE id = ?"
        } else {
            "UPDATE drive_shares SET expires_at = NULL WHERE id = ?"
        })
        .bind(share_id)
        .execute(&self.state.pool)
        .await
        .unwrap();
    }
}

fn find<'a>(shares: &'a [DriveShare], id: &str) -> &'a DriveShare {
    shares
        .iter()
        .find(|share| share.id == id)
        .expect("应在我的分享中")
}

#[tokio::test]
async fn shares_need_the_password_and_expire() {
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
    assert!(health
        .chat_features
        .iter()
        .any(|f| f == CHAT_FEATURE_DRIVE_SHARE));

    let folder = ctx.new_folder(alice, "personal", None, "资料").await;
    let doc = ctx
        .new_file(alice, "personal", Some(&folder), "a.txt", b"hello")
        .await;
    let pictures = ctx
        .new_folder(alice, "personal", Some(&folder), "图片")
        .await;
    ctx.new_file(alice, "personal", Some(&pictures), "p.png", &png(32))
        .await;
    let outside = ctx
        .new_file(alice, "personal", None, "b.txt", b"outside")
        .await;

    assert_eq!(
        ctx.share_call(
            Method::POST,
            "/spaces/personal/shares",
            alice,
            Some(json!({ "ids": [folder], "password": "abc" }))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST,
        "提取码太短"
    );
    assert_eq!(
        ctx.share_call(
            Method::POST,
            "/spaces/personal/shares",
            bob,
            Some(json!({ "ids": [folder] }))
        )
        .await
        .0,
        StatusCode::NOT_FOUND,
        "别人的微盘里没有这一项"
    );
    let share = ctx
        .create_share(
            alice,
            "personal",
            json!({ "ids": [folder, doc], "expiresInDays": 7, "password": "AB12" }),
        )
        .await;
    assert_eq!(share.password.as_deref(), Some("ab12"));
    assert_eq!(share.title, "资料", "文件夹里的文件由文件夹带出，只记上层");
    assert_eq!((share.item_count, share.live_count), (1, 1));
    assert!(share.folder);
    assert_eq!(share.status, STATUS_ACTIVE);
    assert!(share.expires_at.is_some());
    assert_eq!(share.url, None);
    assert_eq!(share.code.len(), 10);

    let info = ctx.info(&share.code).await;
    assert!(info.needs_password);
    assert_eq!(info.sharer_name, "ALICE");
    assert_eq!(info.status, STATUS_ACTIVE);
    assert_eq!(
        ctx.public(Method::GET, &format!("{}/nodes", share.code), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.unlock(&share.code, "zzzz").await.0,
        StatusCode::FORBIDDEN
    );
    let token = ctx.token(&share.code, " AB12 ").await;

    let (status, bytes) = ctx
        .public(
            Method::GET,
            &format!("{}/nodes?t={token}", share.code),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let content: SharedContent = parse_json(&bytes);
    assert_eq!(content.nodes.len(), 4);
    assert_eq!(content.nodes[0].id, folder);
    assert_eq!(content.nodes[0].parent_id, None, "分享的项为根");
    assert!(content.nodes.iter().all(|node| node.id != outside));
    let picture = content.nodes.iter().find(|n| n.name == "p.png").unwrap();
    assert_eq!(picture.parent_id.as_deref(), Some(pictures.as_str()));
    assert_eq!(picture.mime, "image/png");

    let (status, headers, bytes) = raw(
        &ctx.app,
        Method::GET,
        &format!("/api/v1/shares/{}/nodes/{doc}/file?t={token}", share.code),
        "",
        None,
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bytes, b"hello");
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(
        raw(
            &ctx.app,
            Method::GET,
            &format!(
                "/api/v1/shares/{}/nodes/{outside}/file?t={token}",
                share.code
            ),
            "",
            None,
            vec![],
        )
        .await
        .0,
        StatusCode::NOT_FOUND,
        "分享以外的文件"
    );
    let mine = ctx.my_shares(alice).await;
    let listed = find(&mine, &share.id);
    assert_eq!((listed.view_count, listed.download_count), (1, 1));

    // 改提取码后旧令牌失效；改成永久。
    let updated: DriveShare = ctx
        .share_ok(
            Method::PATCH,
            &format!("/shares/{}", share.id),
            alice,
            Some(json!({ "password": "wxyz", "expiresInDays": null })),
        )
        .await;
    assert_eq!(updated.password.as_deref(), Some("wxyz"));
    assert_eq!(updated.expires_at, None);
    assert_eq!(
        ctx.public(
            Method::GET,
            &format!("{}/nodes?t={token}", share.code),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.share_call(
            Method::PATCH,
            &format!("/shares/{}", share.id),
            bob,
            Some(json!({ "password": null }))
        )
        .await
        .0,
        StatusCode::NOT_FOUND,
        "只能改自己的分享"
    );

    ctx.set_expires(&share.id, true).await;
    assert_eq!(ctx.info(&share.code).await.status, STATUS_EXPIRED);
    assert_eq!(ctx.unlock(&share.code, "wxyz").await.0, StatusCode::GONE);
    assert_eq!(
        find(&ctx.my_shares(alice).await, &share.id).status,
        STATUS_EXPIRED
    );

    // 删除分享的文件夹后失效；恢复后又能打开。
    ctx.set_expires(&share.id, false).await;
    ctx.share_ok::<Value>(
        Method::POST,
        "/spaces/personal/nodes/delete",
        alice,
        Some(json!({ "ids": [folder] })),
    )
    .await;
    assert_eq!(ctx.info(&share.code).await.status, STATUS_INVALID);
    ctx.share_ok::<Value>(
        Method::POST,
        "/spaces/personal/trash/restore",
        alice,
        Some(json!({ "ids": [folder] })),
    )
    .await;
    assert_eq!(ctx.info(&share.code).await.status, STATUS_ACTIVE);

    let cancelled: Value = ctx
        .share_ok(
            Method::POST,
            "/shares/cancel",
            alice,
            Some(json!({ "ids": [share.id] })),
        )
        .await;
    assert_eq!(cancelled["ids"][0], share.id.as_str());
    assert_eq!(
        ctx.public(Method::GET, &share.code, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(ctx.my_shares(alice).await.is_empty());
}

#[tokio::test]
async fn wrong_passwords_are_limited() {
    chat_test!(ctx);
    let alice = &ctx.alice;
    let file = ctx.new_file(alice, "personal", None, "a.txt", b"x").await;
    let share = ctx
        .create_share(
            alice,
            "personal",
            json!({ "ids": [file], "password": "abcd" }),
        )
        .await;
    for _ in 0..10 {
        assert_eq!(
            ctx.unlock(&share.code, "zzzz").await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        ctx.unlock(&share.code, "abcd").await.0,
        StatusCode::TOO_MANY_REQUESTS,
        "输错太多次后提取码对了也要等"
    );
    // 格式不对、不存在的分享码直接按不存在处理。
    assert_eq!(
        ctx.public(Method::GET, "short", None).await.0,
        StatusCode::NOT_FOUND
    );

    // 没有提取码的分享不需要令牌。
    let open = ctx
        .create_share(
            alice,
            "personal",
            json!({ "ids": [file], "password": null, "expiresInDays": 1 }),
        )
        .await;
    assert!(!ctx.info(&open.code).await.needs_password);
    let (status, bytes) = ctx
        .public(Method::GET, &format!("{}/nodes", open.code), None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
}

#[tokio::test]
async fn members_share_and_others_save_to_their_drive() {
    chat_test!(ctx);
    let Chat {
        alice, bob, carol, ..
    } = &ctx;
    let group = ctx.drive_group(alice, &[bob]).await;
    let folder = ctx.new_folder(alice, &group, None, "方案").await;
    let inner = ctx.new_folder(alice, &group, Some(&folder), "附件").await;
    ctx.new_file(alice, &group, Some(&folder), "a.txt", b"aaa")
        .await;
    ctx.new_file(alice, &group, Some(&inner), "b.png", &png(20))
        .await;

    // bob 不是添加人，也可以分享。
    let share = ctx
        .create_share(bob, &group, json!({ "ids": [folder], "password": "k7m2" }))
        .await;
    assert_eq!(share.space_key, group);
    assert_eq!(share.space_name, "项目组");

    // carol 不在群里：应用内打开并保存到自己的微盘。
    assert_eq!(
        ctx.share_call(
            Method::POST,
            &format!("/shared/{}/open", share.code),
            carol,
            Some(json!({ "password": "0000" }))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let opened: SharedContent = ctx
        .share_ok(
            Method::POST,
            &format!("/shared/{}/open", share.code),
            carol,
            Some(json!({ "password": "K7M2" })),
        )
        .await;
    assert!(!opened.own);
    assert_eq!(opened.nodes.len(), 4);
    let own: SharedContent = ctx
        .share_ok(
            Method::POST,
            &format!("/shared/{}/open", share.code),
            bob,
            Some(json!({})),
        )
        .await;
    assert!(own.own, "自己的分享不用提取码、不计浏览");

    let save = json!({ "code": share.code, "password": "k7m2", "ids": [], "parentId": null });
    ctx.share_ok::<Value>(
        Method::POST,
        "/spaces/personal/save-share",
        carol,
        Some(save.clone()),
    )
    .await;
    ctx.share_ok::<Value>(
        Method::POST,
        "/spaces/personal/save-share",
        carol,
        Some(save),
    )
    .await;
    let snapshot: DriveSnapshot = ctx
        .share_ok(Method::GET, "/spaces/personal/snapshot", carol, None)
        .await;
    let mut names: Vec<&str> = snapshot.nodes.iter().map(|n| n.name.as_str()).collect();
    names.sort();
    assert_eq!(
        names,
        [
            "a.txt",
            "a.txt",
            "b.png",
            "b.png",
            "方案",
            "方案 (1)",
            "附件",
            "附件"
        ],
        "连同下级一起保存，根重名时加序号"
    );
    let saved_png = snapshot.nodes.iter().find(|n| n.name == "b.png").unwrap();
    let parent = snapshot
        .nodes
        .iter()
        .find(|n| Some(&n.id) == saved_png.parent_id.as_ref())
        .unwrap();
    assert_eq!(parent.name, "附件");
    assert!(snapshot
        .nodes
        .iter()
        .all(|n| n.created_by.as_deref() == Some(carol.id.as_str())));
    assert!(saved_png.file.as_ref().is_some_and(|f| f.available));

    // 只保存其中一个文件。
    let a = opened.nodes.iter().find(|n| n.name == "a.txt").unwrap();
    let only: Value = ctx
        .share_ok(
            Method::POST,
            "/spaces/personal/save-share",
            carol,
            Some(json!({ "code": share.code, "password": "k7m2", "ids": [a.id] })),
        )
        .await;
    assert_eq!(only["ids"].as_array().unwrap().len(), 1);

    let listed = find(&ctx.my_shares(bob).await, &share.id).clone();
    assert_eq!((listed.view_count, listed.save_count), (1, 3));

    // bob 退群后，他的分享失效。
    let (status, _) = ctx
        .call(
            Method::DELETE,
            &format!("/conversations/{group}/members/{}", bob.id),
            alice,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(ctx.info(&share.code).await.status, STATUS_INVALID);
    assert_eq!(
        find(&ctx.my_shares(bob).await, &share.id).status,
        STATUS_INVALID
    );
    assert_eq!(
        ctx.share_call(
            Method::POST,
            &format!("/shared/{}/open", share.code),
            carol,
            Some(json!({ "password": "k7m2" }))
        )
        .await
        .0,
        StatusCode::GONE
    );
}

#[tokio::test]
async fn share_page_is_served_with_strict_headers() {
    chat_test!(ctx);
    let (status, headers, body) =
        raw(&ctx.app, Method::GET, "/s/Ab12Cd34Ef", "", None, vec![]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("assets/share.js"));
    assert!(headers[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap()
        .contains("script-src 'self'"));
    assert_eq!(headers[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
    let (status, _, _) = raw(
        &ctx.app,
        Method::GET,
        "/s/assets/share.js",
        "",
        None,
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _, _) = raw(
        &ctx.app,
        Method::GET,
        "/s/assets/other.js",
        "",
        None,
        vec![],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn switch_turns_sharing_off() {
    chat_test!(ctx, |config: &mut ServerConfig| config
        .drive_share_enabled =
        false);
    let alice = &ctx.alice;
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
    assert!(!health
        .chat_features
        .iter()
        .any(|f| f == CHAT_FEATURE_DRIVE_SHARE));
    let file = ctx.new_file(alice, "personal", None, "a.txt", b"x").await;
    assert_eq!(
        ctx.share_call(
            Method::POST,
            "/spaces/personal/shares",
            alice,
            Some(json!({ "ids": [file] }))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        ctx.public(Method::GET, "Ab12Cd34Ef", None).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _, _) = raw(&ctx.app, Method::GET, "/s/Ab12Cd34Ef", "", None, vec![]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
