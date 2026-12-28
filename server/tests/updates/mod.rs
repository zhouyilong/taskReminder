use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    response::Response,
    Router,
};
use sha2::{Digest, Sha256};
use task_reminder_core::protocol::{
    AdminReleaseSummary, LatestReleaseResponse, UpdateAdminReleaseRequest, WINDOWS_X86_64,
};

use super::*;

pub(super) const RELEASE_TOKEN: &str = "test-release-token";
const RELEASES: &str = "/api/v1/admin/releases";
const BOUNDARY: &str = "task-reminder-test-boundary";

#[tokio::test]
async fn release_lifecycle_preserves_version_order_and_package_integrity() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp {
        app, pool, storage, ..
    }) = setup_test_app().await
    else {
        eprintln!("跳过 MySQL 更新包集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let admin = login(&app, "admin", "AdminPass123!").await;
    assert_eq!(latest(&app, "3.0.2").await.release, None);
    let original = installer("原始安装包", 0);

    let (a, b) = tokio::join!(
        upload(&app, &original, "3.0.9", &[], Some(&admin.access_token)),
        upload(&app, &original, "3.0.9", &[], Some(&admin.access_token)),
    );
    let (created, conflict) = if a.status() == StatusCode::CREATED {
        (a, b)
    } else {
        (b, a)
    };
    let fallback: AdminReleaseSummary = response_json(created, StatusCode::CREATED).await;
    assert_eq!(conflict.status(), StatusCode::CONFLICT);
    assert_eq!(
        uploaded_by(&pool, &fallback.release.id).await,
        Some(admin.user.id)
    );

    let prerelease: AdminReleaseSummary = response_json(
        upload(&app, &original, "3.0.10-rc.2", &[], None).await,
        StatusCode::CREATED,
    )
    .await;
    assert!(prerelease.is_latest_published);
    assert_eq!(uploaded_by(&pool, &prerelease.release.id).await, None);

    // 大于原有的 16 MiB 普通请求限制，请求和响应均使用流式 Body。
    let large = installer("大安装包", 17 * 1024 * 1024);
    let draft: AdminReleaseSummary = response_json(
        upload(&app, &large, "3.0.10", &[("is_published", "false")], None).await,
        StatusCode::CREATED,
    )
    .await;
    assert!(!draft.is_published);
    assert!(!draft.is_latest_published);
    assert_eq!(
        latest(&app, "3.0.2").await.release.unwrap().id,
        prerelease.release.id
    );
    assert_eq!(
        download(&app, Method::GET, &draft.release.download_url)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    let published = update(
        &app,
        &draft.release.id,
        Some(&admin.access_token),
        UpdateAdminReleaseRequest {
            notes: Some("## 更新说明\n修复便签保存".into()),
            is_published: Some(true),
        },
    )
    .await;
    assert!(published.is_published);
    assert!(published.is_latest_published);
    let available = latest(&app, "3.0.10-rc.2").await;
    assert!(available.has_update);
    let release = available.release.unwrap();
    assert_eq!(release, published.release);
    assert!(!latest(&app, "3.0.10+local").await.has_update);
    assert!(!latest(&app, "4.0.0").await.has_update);

    let sha256 = hex::encode(Sha256::digest(&large));
    let length = large.len().to_string();
    assert_eq!(release.sha256, sha256);
    assert_eq!(release.file_size, large.len() as u64);
    assert_eq!(release.file_name, "TaskReminderApp_3.0.10_x64_zh-CN.msi");

    let head = download(&app, Method::HEAD, &release.download_url).await;
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(head.headers()[header::CONTENT_LENGTH], length);
    assert!(head
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .is_empty());
    assert_eq!(list(&app).await[0].download_count, 0);

    let active = download(&app, Method::GET, &release.download_url).await;
    assert_eq!(active.status(), StatusCode::OK);
    let headers = active.headers();
    assert_eq!(headers[header::CONTENT_LENGTH], length);
    assert_eq!(headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(
        headers[header::CONTENT_DISPOSITION],
        format!("attachment; filename=\"{}\"", release.file_name)
    );
    assert_eq!(headers[header::ETAG], format!("\"{sha256}\""));
    assert_eq!(headers["x-content-sha256"], sha256);
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert!(!headers.contains_key(header::CONTENT_ENCODING));
    tokio::time::timeout(Duration::from_secs(3), async {
        while list(&app).await[0].download_count == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let admin_list = list(&app).await;
    assert_eq!(admin_list[0].download_count, 1);
    assert_eq!(
        admin_list
            .iter()
            .map(|entry| entry.release.version.as_str())
            .collect::<Vec<_>>(),
        ["3.0.10", "3.0.10-rc.2", "3.0.9"]
    );
    assert_eq!(
        admin_list
            .iter()
            .filter(|entry| entry.is_latest_published)
            .count(),
        1
    );

    let old_path = storage.path().join(stored_path(&pool, &release.id).await);
    let replacement: AdminReleaseSummary = response_json(
        upload(&app, &original, "3.0.10", &[("overwrite", "true")], None).await,
        StatusCode::OK,
    )
    .await;
    assert_ne!(replacement.release.id, release.id);
    assert_ne!(replacement.release.sha256, release.sha256);
    assert!(!old_path.exists());
    assert_eq!(
        download(&app, Method::GET, &release.download_url)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );
    // 已打开的文件流仍返回对应旧 SHA-256 的原始内容。
    let mut body = active.into_body();
    let mut hasher = Sha256::new();
    let mut streamed = 0;
    while let Some(frame) = body.frame().await {
        let data = frame.unwrap().into_data().unwrap();
        hasher.update(&data);
        streamed += data.len();
    }
    assert_eq!(hex::encode(hasher.finalize()), sha256);
    assert_eq!(streamed, large.len());

    let withdrawn = update(
        &app,
        &replacement.release.id,
        None,
        UpdateAdminReleaseRequest {
            is_published: Some(false),
            ..Default::default()
        },
    )
    .await;
    assert!(!withdrawn.is_latest_published);
    assert_eq!(
        latest(&app, "3.0.2").await.release.unwrap().id,
        prerelease.release.id
    );
    assert_eq!(
        download(&app, Method::GET, &replacement.release.download_url)
            .await
            .status(),
        StatusCode::NOT_FOUND
    );

    for release in [replacement.release, prerelease.release, fallback.release] {
        let path = storage.path().join(stored_path(&pool, &release.id).await);
        assert!(path.is_file());
        let response = app
            .clone()
            .oneshot(
                release_request(Method::DELETE, &format!("{RELEASES}/{}", release.id), None)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(!path.exists(), "{path:?}");
    }
    assert!(list(&app).await.is_empty());
    assert_eq!(latest(&app, "3.0.2").await.release, None);
}

#[tokio::test]
async fn release_management_rejects_invalid_credentials_and_packages() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp {
        app,
        pool,
        mut config,
        storage,
    }) = setup_test_app().await
    else {
        eprintln!("跳过 MySQL 更新包集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let admin = login(&app, "admin", "AdminPass123!").await;
    let (status, _) = send_json(
        &app,
        Method::POST,
        "/api/v1/admin/users",
        Some(&admin.access_token),
        Some(&AdminCreateUserRequest {
            username: "member".into(),
            nickname: "成员".into(),
            role: UserRole::User,
            password: "MemberPass123!".into(),
            must_change_password: false,
            role_key: None,
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let user = login(&app, "member", "MemberPass123!").await;
    let file = installer("测试安装包", 0);
    for (method, path) in [
        (Method::GET, RELEASES.to_string()),
        (Method::POST, RELEASES.to_string()),
        (Method::PATCH, format!("{RELEASES}/unknown")),
        (Method::DELETE, format!("{RELEASES}/unknown")),
    ] {
        let request = release_request(method, &path, Some(&user.access_token))
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            app.clone().oneshot(request).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    for token in [None, Some("wrong-token")] {
        let mut request = Request::builder().method(Method::GET).uri(RELEASES);
        if let Some(token) = token {
            request = request.header("x-release-token", token);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let response = app
        .clone()
        .oneshot(
            release_request(Method::GET, "/api/v1/admin/users", None)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    for (bytes, version, fields) in [
        (&file[..], "../../../3.0.3", &[][..]),
        (&file[..], "3.0.3+build", &[][..]),
        (&file[..], "3.0.3", &[("platform", "../windows")][..]),
        (&file[..], "3.0.3", &[("overwrite", "yes")][..]),
        (&file[..], "3.0.3", &[("version", "3.0.4")][..]),
        (&b"not an MSI"[..], "3.0.3", &[][..]),
        (&b""[..], "3.0.3", &[][..]),
    ] {
        let response = upload(&app, bytes, version, fields, None).await;
        assert_eq!(
            response.status(),
            StatusCode::BAD_REQUEST,
            "{version} {fields:?}"
        );
    }
    assert_eq!(std::fs::read_dir(storage.path()).unwrap().count(), 0);
    assert!(list(&app).await.is_empty());

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/v1/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(vec![b'x'; 17 * 1024 * 1024]))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);

    config.updates_max_upload_bytes = file.len() - 1;
    let limited = test_router(pool.clone(), config.clone());
    assert_eq!(
        upload(&limited, &file, "3.0.3", &[], None).await.status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(std::fs::read_dir(storage.path()).unwrap().count(), 0);

    // 持久卷写入失败时回滚元数据，恢复磁盘路径后同版本可以重新上传。
    config.updates_max_upload_bytes = file.len();
    config.release_upload_token = None;
    let jwt_only = test_router(pool, config);
    let response = jwt_only
        .clone()
        .oneshot(
            release_request(Method::GET, RELEASES, None)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let platform = storage.path().join(WINDOWS_X86_64);
    std::fs::create_dir(&platform).unwrap();
    let blocked = platform.join("3.0.3");
    std::fs::write(&blocked, "占用版本目录").unwrap();
    assert_eq!(
        upload(&jwt_only, &file, "3.0.3", &[], Some(&admin.access_token))
            .await
            .status(),
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(latest(&jwt_only, "3.0.2").await.release, None);
    assert_eq!(std::fs::read_dir(storage.path()).unwrap().count(), 1);
    std::fs::remove_file(blocked).unwrap();
    assert_eq!(
        upload(&jwt_only, &file, "3.0.3", &[], Some(&admin.access_token))
            .await
            .status(),
        StatusCode::CREATED
    );
    for version in ["3.0.3-rc", "3.0.3-RC"] {
        assert_eq!(
            upload(&jwt_only, &file, version, &[], Some(&admin.access_token))
                .await
                .status(),
            StatusCode::CREATED
        );
    }
}

fn release_request(method: Method, path: &str, jwt: Option<&str>) -> axum::http::request::Builder {
    let builder = Request::builder().method(method).uri(path);
    if let Some(jwt) = jwt {
        builder.header(header::AUTHORIZATION, format!("Bearer {jwt}"))
    } else {
        builder.header("x-release-token", RELEASE_TOKEN)
    }
}

async fn upload(
    app: &Router,
    file: &[u8],
    version: &str,
    fields: &[(&str, &str)],
    jwt: Option<&str>,
) -> Response {
    upload_named(app, file, version, fields, jwt, "../../package.msi").await
}

async fn upload_named(
    app: &Router,
    file: &[u8],
    version: &str,
    fields: &[(&str, &str)],
    jwt: Option<&str>,
    filename: &str,
) -> Response {
    let mut header_bytes = format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"version\"\r\n\r\n{version}\r\n"
    );
    for (name, value) in fields {
        header_bytes.push_str(&format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
        ));
    }
    header_bytes.push_str(&format!(
        "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\r\n"
    ));
    let mut chunks = vec![Ok::<_, std::io::Error>(Bytes::from(header_bytes))];
    chunks.extend(
        file.chunks(64 * 1024)
            .map(|chunk| Ok(Bytes::copy_from_slice(chunk))),
    );
    chunks.push(Ok(Bytes::from(format!("\r\n--{BOUNDARY}--\r\n"))));
    let request = release_request(Method::POST, RELEASES, jwt)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={BOUNDARY}"),
        )
        .body(Body::from_stream(tokio_stream::iter(chunks)))
        .unwrap();
    app.clone().oneshot(request).await.unwrap()
}

async fn latest(app: &Router, current: &str) -> LatestReleaseResponse {
    latest_on(app, WINDOWS_X86_64, current).await
}

async fn latest_on(app: &Router, platform: &str, current: &str) -> LatestReleaseResponse {
    let current = current.replace('+', "%2B");
    let uri = format!("/api/v1/updates/latest?platform={platform}&current_version={current}");
    let (status, body) = send_json::<()>(app, Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::OK);
    parse_json(&body)
}

async fn list(app: &Router) -> Vec<AdminReleaseSummary> {
    let response = app
        .clone()
        .oneshot(
            release_request(Method::GET, RELEASES, None)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    response_json(response, StatusCode::OK).await
}

async fn update(
    app: &Router,
    id: &str,
    jwt: Option<&str>,
    update: UpdateAdminReleaseRequest,
) -> AdminReleaseSummary {
    let response = app
        .clone()
        .oneshot(
            release_request(Method::PATCH, &format!("{RELEASES}/{id}"), jwt)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&update).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    response_json(response, StatusCode::OK).await
}

async fn download(app: &Router, method: Method, path: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header(header::ACCEPT_ENCODING, "gzip")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn response_json<T: DeserializeOwned>(response: Response, expected: StatusCode) -> T {
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(status, expected, "{}", String::from_utf8_lossy(&body));
    parse_json(&body)
}

async fn login(app: &Router, username: &str, password: &str) -> AuthTokenResponse {
    let (status, body) = send_json(
        app,
        Method::POST,
        "/api/v1/auth/login",
        None,
        Some(&LoginRequest {
            username: username.into(),
            password: password.into(),
            device_id: "release-tests".into(),
            device_name: String::new(),
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    parse_json(&body)
}

/// 同版本同时有 Windows 与 Mac 包时，按平台查询只能拿到自己的包。
/// Windows 的文件名与查询参数保持 3.2.28 客户端写死的样子。
#[tokio::test]
async fn windows_query_ignores_mac_package_of_the_same_version() {
    let _database = TEST_DATABASE.lock().await;
    let Some(TestApp { app, .. }) = setup_test_app().await else {
        eprintln!("跳过 MySQL 更新包集成测试：未设置 TEST_DATABASE_URL");
        return;
    };
    let windows = installer("windows", 0);
    let mac = mac_package("3.4.0");
    let windows_release: AdminReleaseSummary = response_json(
        upload(&app, &windows, "3.4.0", &[], None).await,
        StatusCode::CREATED,
    )
    .await;
    let mac_release: AdminReleaseSummary = response_json(
        upload_named(
            &app,
            &mac,
            "3.4.0",
            &[("platform", "darwin-aarch64")],
            None,
            "TaskReminderApp_3.4.0_aarch64.app.tar.gz",
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        windows_release.release.file_name,
        "TaskReminderApp_3.4.0_x64_zh-CN.msi"
    );
    assert_eq!(windows_release.release.platform, "windows-x86_64");
    assert_eq!(
        mac_release.release.file_name,
        "TaskReminderApp_3.4.0_aarch64.app.tar.gz"
    );

    let windows_latest = latest(&app, "3.2.28").await;
    assert!(windows_latest.has_update);
    let release = windows_latest.release.unwrap();
    assert_eq!(release.id, windows_release.release.id);
    assert_eq!(release.platform, "windows-x86_64");
    assert_eq!(release.file_name, "TaskReminderApp_3.4.0_x64_zh-CN.msi");
    assert_eq!(
        release.download_url,
        format!("/api/v1/updates/download/{}", release.id)
    );

    let mac_latest = latest_on(&app, "darwin-aarch64", "3.2.28").await;
    assert_eq!(mac_latest.release.unwrap().id, mac_release.release.id);

    // 不带 platform 的上传仍视为 Windows，旧脚本不用改。
    let again = installer("default-platform", 0);
    let defaulted: AdminReleaseSummary = response_json(
        upload(&app, &again, "3.4.1", &[], None).await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(defaulted.release.platform, "windows-x86_64");
    assert_eq!(
        latest(&app, "3.4.0").await.release.unwrap().id,
        defaulted.release.id
    );

    assert_eq!(
        upload_named(
            &app,
            &mac,
            "3.4.2",
            &[("platform", "windows-x86_64")],
            None,
            "package.tar.gz",
        )
        .await
        .status(),
        StatusCode::BAD_REQUEST
    );
}

fn mac_package(version: &str) -> Vec<u8> {
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>ylfty.top</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
    );
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    {
        let mut builder = tar::Builder::new(&mut encoder);
        let mut header = tar::Header::new_gnu();
        header.set_size(plist.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(
                &mut header,
                "任务提醒.app/Contents/Info.plist",
                plist.as_bytes(),
            )
            .unwrap();
        builder.finish().unwrap();
    }
    encoder.finish().unwrap()
}

fn installer(label: &str, payload: usize) -> Vec<u8> {
    let mut package =
        msi::Package::create(msi::PackageType::Installer, Cursor::new(Vec::new())).unwrap();
    package.summary_info_mut().set_title(label);
    if payload > 0 {
        package
            .write_stream("TestPayload")
            .unwrap()
            .write_all(&vec![42; payload])
            .unwrap();
    }
    package.into_inner().unwrap().into_inner()
}

async fn stored_path(pool: &sqlx::MySqlPool, id: &str) -> PathBuf {
    let path: String = sqlx::query_scalar("SELECT storage_relpath FROM app_releases WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap();
    PathBuf::from(path)
}

async fn uploaded_by(pool: &sqlx::MySqlPool, id: &str) -> Option<String> {
    sqlx::query_scalar("SELECT uploaded_by FROM app_releases WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}
