//! 云端访问令牌缓存与刷新（v3.2.3 从 `cloud/mod.rs` 拆出）。
//!
//! 服务端每次刷新都会轮换 Refresh Token，因此：
//! - 同一时间只发一个刷新请求（`refresh_lock`），排队的请求拿到锁后先看缓存，别人刚刷新过就直接用；
//! - 刷新放在独立任务里执行，调用方被取消（如退出前的超时）也会把新令牌存下来；
//! - 刷新被拒时只在本地令牌仍是发出去的那一枚时才清空，避免把别处刚换到的新令牌清掉。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::StatusCode;
use task_reminder_core::protocol::{AuthTokenResponse, RefreshRequest};

use super::{extract_error_message, format_network_error, parse_response};
use crate::db::DbManager;
use crate::errors::AppError;

#[derive(Clone, Debug, Default)]
struct AccessTokenCache {
    token: String,
    expires_at: Option<Instant>,
}

impl AccessTokenCache {
    fn valid_token(&self) -> Option<String> {
        if self.token.is_empty() {
            return None;
        }
        let exp = self.expires_at?;
        // 提前 30 秒判定过期，主动刷新。
        if exp > Instant::now() + Duration::from_secs(30) {
            Some(self.token.clone())
        } else {
            None
        }
    }

    fn set(&mut self, token: String, expires_in_seconds: i64) {
        self.token = token;
        let ttl = expires_in_seconds.max(60) as u64;
        self.expires_at = Some(Instant::now() + Duration::from_secs(ttl));
    }

    fn clear(&mut self) {
        self.token.clear();
        self.expires_at = None;
    }
}

#[derive(Clone)]
pub(crate) struct TokenManager {
    db: DbManager,
    client: crate::http::SharedClient,
    cache: Arc<Mutex<AccessTokenCache>>,
    refresh_lock: Arc<tokio::sync::Mutex<()>>,
}

impl TokenManager {
    pub fn new(db: DbManager, client: crate::http::SharedClient) -> Self {
        Self {
            db,
            client,
            cache: Arc::default(),
            refresh_lock: Arc::default(),
        }
    }

    /// 缓存中仍有效的访问令牌。
    pub fn cached(&self) -> Option<String> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .valid_token()
    }

    pub fn clear_access(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// 登录或刷新成功：缓存访问令牌、保存新的 Refresh Token 与账号信息，并清掉上次的失效原因。
    pub fn apply(&self, auth: &AuthTokenResponse) -> Result<(), AppError> {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set(auth.access_token.clone(), auth.expires_in_seconds);
        self.db.save_refresh_token(&auth.refresh_token)?;
        self.db.save_cloud_account(
            &auth.user.id,
            &auth.user.username,
            &auth.user.nickname,
            auth.user.role.as_str(),
            auth.user.must_change_password,
        )?;
        let _ = self.db.set_cloud_auth_lost_reason("");
        Ok(())
    }

    /// 取得可用的访问令牌：缓存有效时直接返回，否则刷新。
    pub async fn ensure(&self, base: &str) -> Result<String, AppError> {
        if let Some(token) = self.cached() {
            return Ok(token);
        }
        self.refresh(base, None).await
    }

    /// 服务端拒绝了 `rejected` 这个访问令牌（401）：若其他请求已经换到新令牌就直接用，否则刷新。
    pub async fn refresh_after_rejected(
        &self,
        base: &str,
        rejected: &str,
    ) -> Result<String, AppError> {
        self.refresh(base, Some(rejected.to_string())).await
    }

    async fn refresh(&self, base: &str, rejected: Option<String>) -> Result<String, AppError> {
        let this = self.clone();
        let base = base.to_string();
        // 在独立任务中持锁并完成“请求 + 保存”：调用方被取消时仍会保存服务端已轮换的新令牌。
        tokio::spawn(async move {
            let _guard = this.refresh_lock.clone().lock_owned().await;
            if let Some(token) = this.cached() {
                if rejected.as_deref() != Some(token.as_str()) {
                    return Ok(token);
                }
            }
            this.refresh_locked(&base).await
        })
        .await
        .map_err(|err| AppError::System(format!("刷新登录状态失败: {}", err)))?
    }

    async fn refresh_locked(&self, base: &str) -> Result<String, AppError> {
        let sent = self.db.load_refresh_token()?;
        if sent.trim().is_empty() {
            return Err(AppError::Auth(
                "未登录或登录凭据已过期，请重新登录".to_string(),
            ));
        }
        let resp = self
            .client
            .get()
            .post(format!("{}/api/v1/auth/refresh", base))
            .json(&RefreshRequest {
                refresh_token: sent.clone(),
            })
            .send()
            .await
            .map_err(|e| format_network_error("无法连接云端服务", &e))?;

        if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
            self.clear_access();
            let msg = extract_error_message(resp)
                .await
                .unwrap_or_else(|| "登录会话已失效，请重新登录".to_string());
            // 期间重新登录过（本地已是另一枚令牌）：本次失败作废，不清空也不算掉登录。
            if self.db.load_refresh_token().ok().as_deref() != Some(sent.as_str()) {
                return Err(AppError::Sync("登录状态已变化，请重试".to_string()));
            }
            eprintln!("[cloud] 刷新令牌被拒绝，需要重新登录: {}", msg);
            let _ = self.db.save_refresh_token("");
            let _ = self.db.set_cloud_auth_lost_reason(&format!(
                "{}（{}）",
                msg,
                crate::time::format_datetime(&crate::time::now())
            ));
            return Err(AppError::Auth(msg));
        }

        let auth: AuthTokenResponse = parse_response(resp).await?;
        self.apply(&auth)?;
        Ok(auth.access_token)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;
    use crate::http;

    fn temp_db(name: &str) -> (DbManager, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "taskreminder-token-{}-{}",
            name,
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DbManager::new(dir.join("taskreminder.db")).unwrap();
        (db, dir)
    }

    fn auth_body(access: &str, refresh: &str) -> String {
        format!(
            r#"{{"accessToken":"{access}","refreshToken":"{refresh}","expiresInSeconds":1800,"user":{{"id":"u1","username":"alice","nickname":"","role":"user","enabled":true,"mustChangePassword":false,"lastLoginAt":null,"createdAt":"2026-12-01T00:00:00"}}}}"#
        )
    }

    /// 本地假服务：每个连接读一次请求，按 `respond(序号)` 返回状态码与正文，可延迟应答。
    async fn fake_server<F>(respond: F, delay: Duration) -> (String, Arc<AtomicUsize>)
    where
        F: Fn(usize) -> (u16, String) + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        let respond = Arc::new(respond);
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let n = counter.fetch_add(1, Ordering::SeqCst);
                let respond = respond.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let _ = socket.read(&mut buf).await;
                    tokio::time::sleep(delay).await;
                    let (status, body) = respond(n);
                    let resp = format!(
                        "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        status,
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                });
            }
        });
        (format!("http://{}", addr), hits)
    }

    fn manager(db: &DbManager) -> TokenManager {
        let client = http::SharedClient::new(|| {
            http::async_client_builder()
                .timeout(Duration::from_secs(5))
                .build()
                .unwrap()
        });
        TokenManager::new(db.clone(), client)
    }

    #[tokio::test]
    async fn concurrent_callers_share_one_refresh() {
        let (db, dir) = temp_db("single-flight");
        db.save_refresh_token("rt-old").unwrap();
        // 服务端只认第一枚令牌：第二个刷新请求会被拒绝（旧版服务端的行为）。
        let (base, hits) = fake_server(
            |n| {
                if n == 0 {
                    (200, auth_body("at-1", "rt-new"))
                } else {
                    (
                        401,
                        r#"{"code":"unauthorized","message":"刷新令牌无效"}"#.to_string(),
                    )
                }
            },
            Duration::from_millis(150),
        )
        .await;
        let tokens = manager(&db);
        let calls = (0..5).map(|_| {
            let tokens = tokens.clone();
            let base = base.clone();
            async move { tokens.ensure(&base).await }
        });
        let results = futures_util::future::join_all(calls).await;
        for result in results {
            assert_eq!(result.unwrap(), "at-1");
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        assert_eq!(db.load_refresh_token().unwrap(), "rt-new");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rejected_access_token_reuses_fresher_one() {
        let (db, dir) = temp_db("rejected");
        db.save_refresh_token("rt-old").unwrap();
        let (base, hits) = fake_server(
            |n| (200, auth_body(&format!("at-{}", n + 1), "rt-next")),
            Duration::ZERO,
        )
        .await;
        let tokens = manager(&db);
        assert_eq!(tokens.ensure(&base).await.unwrap(), "at-1");
        // 拿着更早的令牌被拒：缓存里已是新的，直接用，不再刷新。
        assert_eq!(
            tokens.refresh_after_rejected(&base, "at-0").await.unwrap(),
            "at-1"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
        // 缓存里的就是被拒的那个：真正刷新。
        assert_eq!(
            tokens.refresh_after_rejected(&base, "at-1").await.unwrap(),
            "at-2"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rejection_clears_token_and_records_reason() {
        let (db, dir) = temp_db("rejection");
        db.save_refresh_token("rt-old").unwrap();
        let (base, _) = fake_server(
            |_| {
                (
                    401,
                    r#"{"code":"unauthorized","message":"登录会话已失效，请重新登录"}"#.to_string(),
                )
            },
            Duration::ZERO,
        )
        .await;
        let err = manager(&db).ensure(&base).await.unwrap_err();
        assert!(matches!(err, AppError::Auth(_)));
        assert_eq!(db.load_refresh_token().unwrap(), "");
        assert!(db
            .cloud_auth_lost_reason()
            .unwrap()
            .starts_with("登录会话已失效"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn rejection_keeps_token_saved_meanwhile() {
        let (db, dir) = temp_db("relogin");
        db.save_refresh_token("rt-old").unwrap();
        let writer = db.clone();
        // 请求在途时重新登录换了令牌：刷新失败不能把新令牌清掉。
        let (base, _) = fake_server(
            move |_| {
                writer.save_refresh_token("rt-relogin").unwrap();
                (
                    401,
                    r#"{"code":"unauthorized","message":"刷新令牌无效"}"#.to_string(),
                )
            },
            Duration::ZERO,
        )
        .await;
        let err = manager(&db).ensure(&base).await.unwrap_err();
        assert!(!matches!(err, AppError::Auth(_)));
        assert_eq!(db.load_refresh_token().unwrap(), "rt-relogin");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn cancelled_caller_still_saves_rotated_token() {
        let (db, dir) = temp_db("cancelled");
        db.save_refresh_token("rt-old").unwrap();
        let (base, _) = fake_server(
            |_| (200, auth_body("at-1", "rt-rotated")),
            Duration::from_millis(300),
        )
        .await;
        let tokens = manager(&db);
        // 模拟退出前的超时：调用方在响应回来之前就被丢弃。
        let timed_out = tokio::time::timeout(Duration::from_millis(50), tokens.ensure(&base)).await;
        assert!(timed_out.is_err());
        tokio::time::sleep(Duration::from_millis(600)).await;
        assert_eq!(db.load_refresh_token().unwrap(), "rt-rotated");
        let _ = std::fs::remove_dir_all(dir);
    }
}
