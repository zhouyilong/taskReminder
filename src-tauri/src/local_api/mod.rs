//! 本地接口（v3.2.3）：让 Claude Code 等 AI 工具经 REST 或 MCP 查询、新建、修改、完成、删除待办与循环提醒。
//!
//! - 只监听 `127.0.0.1`，默认关闭；每个请求都要带 Bearer 令牌（见 `http::guard`）。
//! - 写入直接调用界面使用的 Tauri 命令（`backend.rs`），提醒调度、便签、云端同步与界面操作一致。
//! - 开关、端口与权限存本机设置；令牌 Windows 存系统凭据管理器。应用退出时服务随之停止。

mod backend;
mod family;
mod family_query;
mod http;
mod inventory;
mod inventory_photo;
mod inventory_query;
mod query;
mod reading;
mod reading_query;
mod tools;

use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

pub use http::CallRecord;

use crate::db::DbManager;
use crate::errors::AppError;
use crate::models::LocalApiConfig;

/// 设置页“最近调用”保留的条数。
const RECENT_CALLS: usize = 20;
/// 调用日志超过这个大小时轮转为 `local-api.log.1`。
const LOG_MAX_BYTES: u64 = 1024 * 1024;

/// 设置页显示的状态。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalApiStatus {
    #[serde(flatten)]
    pub config: LocalApiConfig,
    /// 正在监听。
    pub running: bool,
    /// 无法启动的原因（如端口被占用）。
    pub error: Option<String>,
    /// REST 前缀与 MCP 地址（按设置的端口，未运行时也给出，便于复制配置）。
    pub base_url: String,
    pub mcp_url: String,
    pub has_token: bool,
}

struct Runtime {
    running_port: Option<u16>,
    error: Option<String>,
    shutdown: Option<oneshot::Sender<()>>,
    server: Option<tauri::async_runtime::JoinHandle<()>>,
}

#[derive(Clone)]
pub struct LocalApiService {
    app: AppHandle,
    db: DbManager,
    log_path: PathBuf,
    config: Arc<RwLock<LocalApiConfig>>,
    token: Arc<RwLock<String>>,
    runtime: Arc<tokio::sync::Mutex<Runtime>>,
    calls: Arc<Mutex<VecDeque<CallRecord>>>,
    dispatcher: tools::Dispatcher,
}

impl LocalApiService {
    pub fn new(app: AppHandle, db: DbManager, data_dir: &std::path::Path) -> Self {
        let config = db.load_local_api_config().unwrap_or_default();
        let token = db.load_local_api_token().unwrap_or_else(|err| {
            eprintln!("[local-api] 读取访问令牌失败: {}", err);
            String::new()
        });
        let dispatcher = tools::Dispatcher::new(Arc::new(backend::TauriBackend::new(app.clone())));
        Self {
            app,
            db,
            log_path: data_dir.join("logs").join("local-api.log"),
            config: Arc::new(RwLock::new(config)),
            token: Arc::new(RwLock::new(token)),
            runtime: Arc::new(tokio::sync::Mutex::new(Runtime {
                running_port: None,
                error: None,
                shutdown: None,
                server: None,
            })),
            calls: Arc::default(),
            dispatcher,
        }
    }

    /// 应用启动后按保存的设置启动（AppState 已托管之后调用）。
    pub fn start(&self) {
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(err) = service.restart().await {
                eprintln!("[local-api] 启动失败: {}", err);
            }
        });
    }

    fn config(&self) -> LocalApiConfig {
        *self.config.read().unwrap_or_else(|e| e.into_inner())
    }

    fn token_value(&self) -> String {
        self.token.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub async fn status(&self) -> LocalApiStatus {
        let config = self.config();
        let runtime = self.runtime.lock().await;
        let base_url = format!("http://127.0.0.1:{}", config.port);
        LocalApiStatus {
            config,
            running: runtime.running_port.is_some(),
            error: runtime.error.clone(),
            mcp_url: format!("{}/mcp", base_url),
            base_url,
            has_token: !self.token_value().is_empty(),
        }
    }

    async fn emit_status(&self) {
        let status = self.status().await;
        let _ = self.app.emit("local-api-status", status);
    }

    /// 保存设置：权限立即生效；开关或端口变化时重启服务。
    pub async fn update_config(&self, next: LocalApiConfig) -> Result<LocalApiStatus, AppError> {
        if next.port < 1024 {
            return Err(AppError::Invalid("端口需在 1024 到 65535 之间".to_string()));
        }
        let previous = self.config();
        self.db.save_local_api_config(&next)?;
        *self.config.write().unwrap_or_else(|e| e.into_inner()) = next;
        if previous.enabled != next.enabled || previous.port != next.port {
            self.restart().await?;
        } else {
            self.emit_status().await;
        }
        Ok(self.status().await)
    }

    /// 当前令牌（设置页“显示 / 复制”）；还没有时生成一个。
    pub fn reveal_token(&self) -> Result<String, AppError> {
        let token = self.token_value();
        if !token.is_empty() {
            return Ok(token);
        }
        self.regenerate_token()
    }

    /// 重新生成令牌：旧令牌立即失效，正在运行的服务不必重启。
    pub fn regenerate_token(&self) -> Result<String, AppError> {
        let token = new_token();
        self.db.save_local_api_token(&token)?;
        *self.token.write().unwrap_or_else(|e| e.into_inner()) = token.clone();
        Ok(token)
    }

    pub fn recent_calls(&self) -> Vec<CallRecord> {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    async fn restart(&self) -> Result<(), AppError> {
        let mut runtime = self.runtime.lock().await;
        if let Some(shutdown) = runtime.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(server) = runtime.server.take() {
            // 等旧服务释放端口（最多 3 秒），再按新设置监听。
            let _ = tokio::time::timeout(Duration::from_secs(3), server).await;
        }
        runtime.running_port = None;
        runtime.error = None;
        let config = self.config();
        if config.enabled {
            if self.token_value().is_empty() {
                drop(runtime);
                self.regenerate_token()?;
                runtime = self.runtime.lock().await;
            }
            match tokio::net::TcpListener::bind(("127.0.0.1", config.port)).await {
                Ok(listener) => {
                    let (tx, rx) = oneshot::channel::<()>();
                    let router = http::router(self.http_context(config.port));
                    let port = config.port;
                    runtime.server = Some(tauri::async_runtime::spawn(async move {
                        let served = axum::serve(listener, router)
                            .with_graceful_shutdown(async {
                                let _ = rx.await;
                            })
                            .await;
                        if let Err(err) = served {
                            eprintln!("[local-api] 服务异常退出（端口 {}）: {}", port, err);
                        }
                    }));
                    runtime.shutdown = Some(tx);
                    runtime.running_port = Some(config.port);
                }
                Err(err) => {
                    runtime.error = Some(format!("端口 {} 被占用或无法监听：{}", config.port, err));
                }
            }
        }
        drop(runtime);
        self.emit_status().await;
        Ok(())
    }

    fn http_context(&self, port: u16) -> http::HttpContext {
        let service = self.clone();
        http::HttpContext::new(
            self.dispatcher.clone(),
            port,
            self.token.clone(),
            self.config.clone(),
            Arc::new(move |record| service.record_call(record)),
            env!("CARGO_PKG_VERSION").to_string(),
        )
    }

    fn record_call(&self, record: CallRecord) {
        {
            let mut calls = self.calls.lock().unwrap_or_else(|e| e.into_inner());
            calls.push_front(record.clone());
            calls.truncate(RECENT_CALLS);
        }
        self.append_log(&record);
        let _ = self.app.emit("local-api-call", record);
    }

    fn append_log(&self, record: &CallRecord) {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.log_path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            if std::fs::metadata(&self.log_path).is_ok_and(|meta| meta.len() > LOG_MAX_BYTES) {
                let _ = std::fs::rename(&self.log_path, self.log_path.with_extension("log.1"));
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.log_path)?;
            writeln!(
                file,
                "{} [{}] {} {} {}{}",
                record.time,
                record.client,
                record.tool,
                record.target,
                if record.ok { "成功" } else { "失败" },
                record
                    .error
                    .as_deref()
                    .map(|err| format!("：{}", err))
                    .unwrap_or_default()
            )
        };
        if let Err(err) = write() {
            eprintln!("[local-api] 写调用日志失败: {}", err);
        }
    }
}

/// 新的访问令牌：`trk_` 加 64 位十六进制随机数（两个 UUID v4 的随机部分）。
fn new_token() -> String {
    format!(
        "trk_{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_and_unique() {
        let a = new_token();
        let b = new_token();
        assert!(a.starts_with("trk_") && a.len() == 68);
        assert_ne!(a, b);
    }

    #[test]
    fn config_and_token_round_trip_through_settings() {
        let dir =
            std::env::temp_dir().join(format!("taskreminder-localapi-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DbManager::new(dir.join("taskreminder.db")).unwrap();
        assert_eq!(
            db.load_local_api_config().unwrap(),
            LocalApiConfig::default()
        );
        let config = LocalApiConfig {
            enabled: true,
            port: 20000,
            allow_write: true,
            allow_delete: false,
            inventory_scope: crate::models::InventoryScope::Personal,
            reading_scope: crate::models::ReadingScope::SelfOnly,
            family_scope: crate::models::FamilyScope::All,
        };
        db.save_local_api_config(&config).unwrap();
        assert_eq!(db.load_local_api_config().unwrap(), config);
        assert_eq!(db.load_local_api_token().unwrap(), "");
        db.save_local_api_token("trk_abc").unwrap();
        assert_eq!(db.load_local_api_token().unwrap(), "trk_abc");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
