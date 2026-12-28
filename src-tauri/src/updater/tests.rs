use std::{io::Write, path::Path};

use sha2::{Digest, Sha256};
use task_reminder_core::protocol::LatestReleaseResponse;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;

fn release(version: &str, bytes: &[u8]) -> ReleaseInfo {
    let id = Uuid::new_v4().to_string();
    ReleaseInfo {
        download_url: format!("/api/v1/updates/download/{id}"),
        id,
        version: version.to_owned(),
        platform: cache::current_platform().to_owned(),
        file_name: task_reminder_core::protocol::release_file_name(
            cache::current_platform(),
            version,
        )
        .expect("当前平台有更新包文件名"),
        file_size: bytes.len() as u64,
        sha256: format!("{:x}", Sha256::digest(bytes)),
        notes: String::new(),
        published_at: "2026-11-28T00:00:00Z".into(),
    }
}

fn stash(root: &Path, entry: &CachedRelease, bytes: &[u8]) {
    let mut part = tempfile::NamedTempFile::new_in(root).unwrap();
    part.write_all(bytes).unwrap();
    cache::promote(root, part.into_temp_path(), entry).unwrap();
}

#[test]
fn cache_restarts_replaces_and_cleans_after_upgrade() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let base = "https://example.test";
    let previous = CachedRelease {
        server_url: base.into(),
        release: release("3.0.3", b"previous"),
    };
    stash(root, &previous, b"previous");
    let revived = cache::restore(root, base, "3.0.2").unwrap();
    assert_eq!(revived.release, previous.release);

    let next = CachedRelease {
        server_url: base.into(),
        release: release("3.0.10", b"newer"),
    };
    stash(root, &next, b"newer");
    assert!(!cache::package_path(root, &previous.release).exists());
    assert_eq!(
        cache::restore(root, base, "3.0.2").unwrap().release,
        next.release
    );
    assert!(cache::restore(root, base, "3.0.10").is_none());
    assert_eq!(std::fs::read_dir(root).unwrap().count(), 0);
}

/// 3.2.28 客户端写死的校验条件。样例不引用常量，避免以后改常量时测试跟着变、却放走了旧客户端不认的包。
#[test]
fn windows_3_2_28_client_contract_stays_fixed() {
    let id = "550e8400-e29b-41d4-a716-446655440000";
    let release = ReleaseInfo {
        id: id.into(),
        version: "3.2.29".into(),
        platform: "windows-x86_64".into(),
        file_name: "TaskReminderApp_3.2.29_x64_zh-CN.msi".into(),
        file_size: 12,
        sha256: "a".repeat(64),
        notes: String::new(),
        published_at: "2026-12-27T00:00:00Z".into(),
        download_url: format!("/api/v1/updates/download/{id}"),
    };
    assert!(cache::validate_release_for(
        &release,
        "3.2.28",
        "windows-x86_64"
    ));

    let mut mac = release.clone();
    mac.platform = "darwin-aarch64".into();
    mac.file_name = "TaskReminderApp_3.2.29_aarch64.app.tar.gz".into();
    assert!(!cache::validate_release_for(
        &mac,
        "3.2.28",
        "windows-x86_64"
    ));
    assert!(cache::validate_release_for(
        &mac,
        "3.2.28",
        "darwin-aarch64"
    ));

    let mut renamed = release.clone();
    renamed.file_name = "任务提醒_3.2.29_x64_zh-CN.msi".into();
    assert!(!cache::validate_release_for(
        &renamed,
        "3.2.28",
        "windows-x86_64"
    ));
}

#[test]
fn rejects_tampered_cache_unsafe_metadata_and_downgrades() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let base = "https://example.test";
    let entry = CachedRelease {
        server_url: base.into(),
        release: release("3.0.9-rc.1", b"good"),
    };
    assert!(cache::validate_release(&entry.release, "3.0.8"));
    assert!(!cache::validate_release(&entry.release, "3.0.9"));
    let mut unsafe_release = entry.release.clone();
    unsafe_release.file_name = "../foreign.msi".into();
    assert!(!cache::validate_release(&unsafe_release, "3.0.8"));
    unsafe_release.file_name = entry.release.file_name.clone();
    unsafe_release.download_url = "https://elsewhere.test/package".into();
    assert!(!cache::validate_release(&unsafe_release, "3.0.8"));

    stash(root, &entry, b"evil");
    assert!(cache::restore(root, base, "3.0.8").is_none());
    stash(root, &entry, b"good");
    assert!(cache::restore(root, "https://elsewhere.test", "3.0.8").is_none());
}

#[test]
fn fallback_and_same_version_replacement_revoke_cached_package() {
    let previous = release("3.0.10", b"old");
    assert!(!version_is_revoked(&previous, &release("3.0.11", b"newer")));
    assert!(version_is_revoked(
        &previous,
        &release("3.0.10", b"replacement")
    ));
    assert!(version_is_revoked(
        &previous,
        &release("3.0.9", b"fallback")
    ));
}

#[tokio::test]
async fn checks_public_endpoint_and_downloads_verified_bytes() {
    let root = tempfile::tempdir().unwrap();
    let bytes = b"test msi bytes";
    let release = release("3.0.3", bytes);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let published = release.clone();
    let responder = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let request = read_headers(&mut stream).await;
        assert!(request.starts_with(&format!(
            "GET /api/v1/updates/latest?platform={}&current_version=3.0.2 HTTP/1.1",
            cache::current_platform()
        )));
        let json = serde_json::to_vec(&LatestReleaseResponse {
            has_update: true,
            release: Some(published.clone()),
        })
        .unwrap();
        stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", json.len()).as_bytes()).await.unwrap();
        stream.write_all(&json).await.unwrap();
        stream.shutdown().await.unwrap();

        let (mut stream, _) = listener.accept().await.unwrap();
        let request = read_headers(&mut stream).await;
        assert!(request.starts_with(&format!("GET {} HTTP/1.1", published.download_url)));
        write_download_headers(&mut stream, &published).await;
        stream.write_all(bytes).await.unwrap();
    });
    let http = client::client().unwrap();
    let found = client::latest(&http, &server, "3.0.2")
        .await
        .unwrap()
        .release
        .unwrap();
    assert_eq!(found, release);
    let part = client::download(
        &http,
        &server,
        root.path(),
        &found,
        &CancellationToken::new(),
        |_| {},
    )
    .await
    .unwrap()
    .unwrap();
    cache::verify(&part, &found).unwrap();
    responder.await.unwrap();
}

#[tokio::test]
async fn cancelling_download_removes_partial_file() {
    let root = tempfile::tempdir().unwrap();
    let release = release("3.0.3", b"ten bytes!");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let published = release.clone();
    let responder = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        read_headers(&mut stream).await;
        write_download_headers(&mut stream, &published).await;
        stream.write_all(b"ten ").await.unwrap();
        std::future::pending::<()>().await;
    });
    let cancellation = CancellationToken::new();
    let http = client::client().unwrap();
    let part = tokio::time::timeout(
        Duration::from_secs(5),
        client::download(&http, &server, root.path(), &release, &cancellation, |_| {
            cancellation.cancel()
        }),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(part.is_none());
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    responder.abort();
}

#[test]
fn accepts_http_or_https_update_server() {
    for url in [
        "https://example.test",
        "http://example.test",
        "http://104.168.101.151:8080",
        "http://127.0.0.1:5200",
        "http://[::1]:5200",
    ] {
        assert!(client::require_update_server(url).is_ok(), "{url}");
    }
    for url in [
        "ftp://example.test",
        "https://user:secret@example.test",
        "http://example.test/path?token=1",
        "https://example.test#part",
    ] {
        assert!(client::require_update_server(url).is_err(), "{url}");
    }
}

#[test]
fn marks_only_https_or_loopback_as_secure_transport() {
    for url in [
        "https://example.test",
        "http://localhost:5200",
        "http://127.0.0.1:5200",
        "http://[::1]:5200",
    ] {
        assert!(client::is_secure_transport(url), "{url}");
    }
    for url in ["http://example.test", "http://192.168.1.2"] {
        assert!(!client::is_secure_transport(url), "{url}");
    }
}

async fn read_headers(stream: &mut tokio::net::TcpStream) -> String {
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        header.push(stream.read_u8().await.unwrap());
    }
    String::from_utf8(header).unwrap()
}

async fn write_download_headers(stream: &mut tokio::net::TcpStream, release: &ReleaseInfo) {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nX-Content-SHA256: {}\r\nConnection: close\r\n\r\n",
        release.file_size, release.sha256
    );
    stream.write_all(header.as_bytes()).await.unwrap();
}
