//! 客户端云端同步引擎（方案 B：统一本地 SQLite + 账号镜像库 + 增量推拉 + SSE 实时通知）。

mod avatars;
mod chat;
mod chat_files;
pub mod downloads;
mod drive;
mod family;
mod inventory;
mod qr_login;
mod reading;
mod sse;
mod token;
mod workbench;

pub use chat::{
    locate_chat_message, open_chat_from_alert, toggle_chat, ChatPreferences, ChatServerInfo,
    FavoriteQuery, MessageCursor,
};
pub use chat_files::{sha256_hex, ChatFileSource};
pub use drive::DriveStatus;
pub use family::FamilySession;
pub use inventory::{inventory_todo_id, InventoryApiResponse, InventoryStatus};
pub use qr_login::{QrLoginProgress, QrLoginTicket};
pub use reading::ReadingStatus;
pub use workbench::WorkbenchCatalogResult;

use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::{Method, StatusCode};
use serde::{de::DeserializeOwned, Serialize};
use task_reminder_core::kinds::AppMode;
use task_reminder_core::protocol::{
    AdminCreateUserRequest, AdminResetPasswordRequest, AdminUpdateUserRequest, AdminUserSummary,
    ApiErrorBody, AuthTokenResponse, ChangePasswordRequest, HealthResponse, LoginRequest,
    LogoutRequest, ServerTimeResponse, SyncChangeSet, SyncMergeSummary, SyncPullResponse,
    SyncPushRequest, SyncPushResponse, SyncTimeSessionRow, UpdateProfileRequest, UserInfo,
    SYNC_FEATURE_TIME_SESSIONS,
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Notify;

use crate::backup;
use crate::db::{AppliedChanges, DbManager};
use crate::errors::AppError;
use crate::http;
use crate::models::{AppSettings, BusinessDataCounts, CloudMergeProgress, CloudStatus};
use crate::state::AppState;
use crate::time;
use crate::tray;
use crate::windows::sticky;

/// 默认官方云端服务地址（可在编译期经 `TASK_REMINDER_DEFAULT_SERVER_URL` 覆盖，亦可在设置中自定义）。
pub const DEFAULT_SERVER_URL: &str = match option_env!("TASK_REMINDER_DEFAULT_SERVER_URL") {
    Some(url) if !url.is_empty() => url,
    _ => "http://104.168.101.151:8080",
};

/// 写穿推送防抖时长（毫秒），合并高频连续编辑。
const PUSH_DEBOUNCE_MS: u64 = 350;
/// 普通接口单次请求超时时长。
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// 同步接口（分批 Push / Pull）单次请求超时时长。
const SYNC_REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
/// 单次 Pull 最大拉取条数。
const PULL_BATCH_LIMIT: i64 = 500;
/// 单次 Push / 合并上传最大行数与估算字节上限，避免大数据集单包超时或触发服务端请求体限制。
const SYNC_BATCH_MAX_ROWS: usize = 200;
const SYNC_BATCH_MAX_BYTES: usize = 1024 * 1024;
/// 幂等同步请求遇到瞬时网络错误时的最大重试次数。
const SYNC_MAX_RETRIES: usize = 2;
/// 服务端每 20 秒发一次 SSE 心跳；超过这么久没收到任何数据就判定连接已断（v3.2.4）。
const SSE_IDLE_TIMEOUT: Duration = Duration::from_secs(45);
/// SSE 断线重连的退避区间（秒）。
const SSE_BACKOFF_MIN_SECS: u64 = 2;
const SSE_BACKOFF_MAX_SECS: u64 = 15;
/// 休眠唤醒检测：每隔这么久比较一次墙上时间，跳变超过阈值视为刚从休眠中恢复（v3.2.4）。
const WAKE_CHECK_INTERVAL: Duration = Duration::from_secs(15);
const WAKE_JUMP_THRESHOLD: Duration = Duration::from_secs(45);

/// 同步失败后第 `attempt` 次（从 0 开始）自动重试前的等待时间：5、10、20、40 秒，之后每 60 秒（v3.2.4）。
fn sync_retry_delay(attempt: u32) -> Duration {
    Duration::from_secs((5u64 << attempt.min(4)).min(60))
}

/// SSE 重连的下一次退避：翻倍，封顶 [`SSE_BACKOFF_MAX_SECS`]。
fn next_sse_backoff(current: u64) -> u64 {
    (current * 2).clamp(SSE_BACKOFF_MIN_SECS, SSE_BACKOFF_MAX_SECS)
}

/// 当前时间的 Unix 毫秒（供界面显示“N 秒后自动重连”）。
fn unix_millis_after(delay: Duration) -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    (now + delay).as_millis() as i64
}

/// 规范化服务端地址：空值回退至内置官方地址，校验 `http://` / `https://` 前缀并去掉末尾 `/`。
pub fn resolve_server_url(configured: &str) -> Result<String, AppError> {
    let raw = configured.trim();
    let target = if raw.is_empty() {
        DEFAULT_SERVER_URL
    } else {
        raw
    };
    let trimmed = target.trim_end_matches('/');
    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
        return Err(AppError::Invalid(
            "服务端地址必须以 http:// 或 https:// 开头".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

#[derive(Clone, Debug)]
struct CloudRuntime {
    state: String,
    error: Option<String>,
    last_sync_time: Option<String>,
    merge: Option<CloudMergeProgress>,
    /// 下次自动重试同步或重连的时间（Unix 毫秒）；没有安排时为空（v3.2.4）。
    retry_at: Option<i64>,
}

impl Default for CloudRuntime {
    fn default() -> Self {
        Self {
            state: "local".to_string(),
            error: None,
            last_sync_time: None,
            merge: None,
            retry_at: None,
        }
    }
}

/// 同步失败后的自动重试（v3.2.4）：同一时间最多安排一次。
#[derive(Default)]
struct SyncRetry {
    attempt: u32,
    scheduled: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchToCloudPreview {
    pub logged_in: bool,
    pub user_id: String,
    pub username: String,
    pub nickname: String,
    pub local_counts: BusinessDataCounts,
    pub last_merged_account_id: String,
    pub last_merged_username: String,
    pub cross_account_warning: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchToCloudResult {
    pub status: CloudStatus,
    pub merge_summary: Option<SyncMergeSummary>,
}

/// 后台合并结束事件（`cloud-merge-finished`）负载。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudMergeFinished {
    pub success: bool,
    pub error: Option<String>,
    pub merge_summary: Option<SyncMergeSummary>,
    pub status: Option<CloudStatus>,
}

/// 后台合并完成后通知前端的事件名。
pub const CLOUD_MERGE_FINISHED_EVENT: &str = "cloud-merge-finished";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchToLocalPreview {
    pub is_online: bool,
    pub pending_count: usize,
    pub cloud_counts: BusinessDataCounts,
    pub local_counts: BusinessDataCounts,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchToLocalResult {
    pub status: CloudStatus,
    pub merged: bool,
}

#[derive(Clone)]
pub struct CloudSyncService {
    app: AppHandle,
    db: DbManager,
    /// REST 请求与 SSE 长连接的客户端；断线重连、改代理设置时重建（v3.2.5）。
    client: http::SharedClient,
    sse_client: http::SharedClient,
    tokens: token::TokenManager,
    runtime: Arc<Mutex<CloudRuntime>>,
    push_notify: Arc<Notify>,
    sse_generation: Arc<AtomicU64>,
    sync_lock: Arc<tokio::sync::Mutex<()>>,
    merge_running: Arc<AtomicBool>,
    chat: Arc<Mutex<chat::ChatRuntime>>,
    /// 聊天新消息提醒（v3.2.4）：合并卡片、节流与托盘闪动。
    chat_alerts: crate::chat_alert::ChatAlertCenter,
    /// 服务端经健康接口声明的同步能力（`syncFeatures`），按服务端地址缓存；SSE 重连时清空重取。
    server_features: Arc<Mutex<Option<ServerFeatures>>>,
    /// 唤醒正在退避等待的 SSE 重连与同步重试（“立即重连”、网络恢复、休眠唤醒，v3.2.4）。
    reconnect_notify: Arc<Notify>,
    sync_retry: Arc<Mutex<SyncRetry>>,
    /// SSE 事件触发的同步在后台合并执行（v3.2.5），读流不必等同步结束。
    event_sync: Arc<Coalescer>,
    /// 正在进行的扫码登录（v3.2.7）：轮询令牌只留在这里，不交给前端。
    qr_login: Arc<Mutex<Option<qr_login::PendingQrLogin>>>,
    /// 正在下载、可以取消的文件（v3.2.26）。
    downloads: downloads::DownloadRegistry,
}

/// 合并重复的后台任务：执行期间再次请求只记一次，结束后补跑一轮。
#[derive(Default)]
struct Coalescer {
    running: AtomicBool,
    again: AtomicBool,
}

impl Coalescer {
    /// 申请执行：已有一轮在跑时只记下“还要再来一次”并返回 false。
    fn begin(&self) -> bool {
        if self.running.swap(true, Ordering::SeqCst) {
            self.again.store(true, Ordering::SeqCst);
            // 正在跑的那一轮可能刚好结束：抢到执行权就由自己来跑。
            return !self.running.swap(true, Ordering::SeqCst);
        }
        self.again.store(false, Ordering::SeqCst);
        true
    }

    /// 一轮结束：期间有新的请求时返回 true（继续持有执行权再跑一轮）。
    fn finish(&self) -> bool {
        if self.again.swap(false, Ordering::SeqCst) {
            return true;
        }
        self.running.store(false, Ordering::SeqCst);
        // 释放之后才到的请求：抢回执行权补跑。
        self.again.swap(false, Ordering::SeqCst) && !self.running.swap(true, Ordering::SeqCst)
    }
}

/// 服务端地址与它声明的同步能力。
type ServerFeatures = (String, Vec<String>);

impl CloudSyncService {
    pub fn new(app: AppHandle, db: DbManager) -> Self {
        let client = http::SharedClient::new(|| {
            http::async_client_builder()
                .connect_timeout(Duration::from_secs(15))
                .timeout(DEFAULT_REQUEST_TIMEOUT)
                .pool_idle_timeout(Duration::from_secs(30))
                .tcp_keepalive(Duration::from_secs(30))
                .build()
                .expect("构建 HTTP 客户端失败")
        });
        let sse_client = http::SharedClient::new(|| {
            http::async_client_builder()
                .connect_timeout(Duration::from_secs(15))
                .tcp_keepalive(Duration::from_secs(30))
                .build()
                .expect("构建 SSE HTTP 客户端失败")
        });
        let tokens = token::TokenManager::new(db.clone(), client.clone());
        Self {
            app,
            db,
            client,
            sse_client,
            tokens,
            runtime: Arc::new(Mutex::new(CloudRuntime::default())),
            push_notify: Arc::new(Notify::new()),
            sse_generation: Arc::new(AtomicU64::new(0)),
            sync_lock: Arc::new(tokio::sync::Mutex::new(())),
            merge_running: Arc::new(AtomicBool::new(false)),
            chat: Arc::default(),
            chat_alerts: Default::default(),
            server_features: Arc::default(),
            reconnect_notify: Arc::new(Notify::new()),
            sync_retry: Arc::default(),
            event_sync: Arc::default(),
            qr_login: Arc::default(),
            downloads: Default::default(),
        }
    }

    /// 应用启动时按持久化运行模式初始化活动库并拉起后台推送与 SSE 监听。
    pub fn start(&self) -> Result<(), AppError> {
        let settings = self.db.load_settings()?;
        self.spawn_push_worker();
        self.spawn_wake_watcher();

        if settings.app_mode == AppMode::Cloud {
            if !settings.cloud_user_id.trim().is_empty() {
                self.db.switch_to_account(&settings.cloud_user_id)?;
                if let Ok(sync_state) = self.db.get_cloud_sync_state() {
                    let mut rt = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
                    rt.last_sync_time = sync_state.last_sync_time;
                }
                if self.has_refresh_token() {
                    self.set_runtime_state("syncing", None);
                    self.start_sse_loop();
                    let svc = self.clone();
                    tauri::async_runtime::spawn(async move {
                        svc.calibrate_clock().await;
                        if let Err(err) = svc.sync_now_async().await {
                            eprintln!("[cloud] 启动同步失败: {}", err);
                        }
                    });
                } else {
                    self.set_runtime_state("auth_required", Some("请登录云端账号".to_string()));
                }
            } else {
                self.set_runtime_state("auth_required", Some("请登录云端账号".to_string()));
            }
        } else {
            self.db.switch_to_local();
            self.set_runtime_state("local", None);
        }
        self.emit_status();
        Ok(())
    }

    /// 本地数据写入后通知云端引擎（本地模式为空操作；云端模式触发防抖增量 Push）。
    pub fn notify_local_change(&self) -> Result<(), AppError> {
        if !self.db.is_cloud_active() {
            return Ok(());
        }
        self.push_notify.notify_one();
        self.emit_status();
        Ok(())
    }

    /// 手动或托盘触发立即同步。
    pub fn request_sync(&self, _reason: &str) -> Result<(), AppError> {
        if !self.db.is_cloud_active() {
            return Ok(());
        }
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            let _ = svc.sync_now_async().await;
        });
        Ok(())
    }

    pub fn get_status(&self) -> Result<CloudStatus, AppError> {
        let settings = self.db.load_settings()?;
        let rt = self
            .runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let pending_count = self.db.pending_mutation_count().unwrap_or(0);
        let effective_url = resolve_server_url(&settings.cloud_server_url)
            .unwrap_or_else(|_| DEFAULT_SERVER_URL.to_string());
        let logged_in = !settings.cloud_user_id.trim().is_empty() && self.has_refresh_token();
        let state = if settings.app_mode == AppMode::Local {
            "local".to_string()
        } else if !logged_in {
            "auth_required".to_string()
        } else {
            rt.state
        };

        let retry_at = if state == "offline" {
            rt.retry_at
        } else {
            None
        };
        Ok(CloudStatus {
            retry_at,
            mode: settings.app_mode,
            state,
            logged_in,
            user_id: settings.cloud_user_id,
            username: settings.cloud_username,
            nickname: settings.cloud_nickname,
            role: settings.cloud_user_role,
            must_change_password: settings.cloud_must_change_password,
            server_url: effective_url,
            default_server_url: DEFAULT_SERVER_URL.to_string(),
            pending_count,
            last_sync_time: rt.last_sync_time,
            error: rt.error,
            merge: rt.merge,

            auth_lost_reason: if logged_in {
                String::new()
            } else {
                self.db.cloud_auth_lost_reason().unwrap_or_default()
            },
        })
    }

    /// 本机是否保存着刷新令牌。系统凭据库暂时读不到时按“有”处理（v3.2.3）：
    /// 状态显示为离线并由 SSE 循环重试，而不是误判为未登录。
    fn has_refresh_token(&self) -> bool {
        self.db
            .load_refresh_token()
            .map(|token| !token.trim().is_empty())
            .unwrap_or(true)
    }

    pub fn emit_status(&self) {
        if let Ok(status) = self.get_status() {
            let _ = self.app.emit("cloud-status", status);
        }
    }

    fn set_runtime_state(&self, state: &str, error: Option<String>) {
        let mut rt = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
        rt.state = state.to_string();
        rt.error = error;
        if state == "connected" {
            rt.last_sync_time = Some(time::now_string());
            rt.retry_at = None;
        }
    }

    fn set_retry_at(&self, delay: Option<Duration>) {
        self.runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retry_at = delay.map(unix_millis_after);
    }

    /// 重建 HTTP 客户端（v3.2.5）：重新读取代理设置并丢弃连接池。
    pub fn rebuild_clients(&self) {
        self.client.rebuild();
        self.sse_client.rebuild();
    }

    /// 设置页显示的网络状态：代理模式与访问云端服务时实际使用的代理。
    pub fn network_status(&self) -> Result<http::NetworkStatus, AppError> {
        let settings = self.db.load_settings()?;
        let url = resolve_server_url(&settings.cloud_server_url)
            .unwrap_or_else(|_| DEFAULT_SERVER_URL.to_string());
        Ok(http::network_status(&url))
    }

    /// 修改网络代理模式：立即生效（重建客户端并重连）。
    pub fn set_proxy_mode(&self, mode: http::ProxyMode) -> Result<http::NetworkStatus, AppError> {
        self.db.save_network_proxy_mode(mode)?;
        http::set_proxy_mode(mode);
        self.rebuild_clients();
        self.reconnect_now(true)?;
        self.network_status()
    }

    /// 立即重连（v3.2.4）：徽标或设置中的“立即重连”、网络恢复、窗口激活、休眠唤醒时调用。
    /// `force` 为真时无论当前状态都重建 SSE 连接（连接可能已假死）；否则只在离线时重连。
    pub fn reconnect_now(&self, force: bool) -> Result<(), AppError> {
        if !self.db.is_cloud_active() || self.is_merging() {
            return Ok(());
        }
        let settings = self.db.load_settings()?;
        if settings.cloud_user_id.trim().is_empty() || !self.has_refresh_token() {
            return Ok(());
        }
        let state = self
            .runtime
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            .clone();
        if !force && state != "offline" {
            return Ok(());
        }
        // 连接池里的连接可能已失效（休眠唤醒、换了网络），系统代理也可能变了：换新客户端。
        self.rebuild_clients();
        self.sync_retry
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .attempt = 0;
        self.set_retry_at(None);
        // 唤醒正在等待的退避与重试，再换一条新的 SSE 连接（它连上后会立即补同步）。
        self.reconnect_notify.notify_waiters();
        self.set_runtime_state("syncing", None);
        self.emit_status();
        self.start_sse_loop();
        Ok(())
    }

    /// 同步失败后安排一次自动重试；已经安排过的不重复安排（v3.2.4）。
    fn schedule_sync_retry(&self) {
        let delay = {
            let mut retry = self.sync_retry.lock().unwrap_or_else(|e| e.into_inner());
            if retry.scheduled {
                return;
            }
            retry.scheduled = true;
            let delay = sync_retry_delay(retry.attempt);
            retry.attempt = retry.attempt.saturating_add(1);
            delay
        };
        self.set_retry_at(Some(delay));
        self.emit_status();
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::select! {
                _ = tokio::time::sleep(delay) => {}
                _ = svc.reconnect_notify.notified() => {}
            }
            svc.sync_retry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .scheduled = false;
            if svc.db.is_cloud_active() && !svc.is_merging() {
                let _ = svc.sync_now_async().await;
            }
        });
    }

    /// 后台比较墙上时间，发现跳变（电脑刚从休眠中恢复）时立即重连：
    /// 休眠前的长连接多半已经断了，却不会马上报错。
    fn spawn_wake_watcher(&self) {
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let before = std::time::SystemTime::now();
                tokio::time::sleep(WAKE_CHECK_INTERVAL).await;
                let elapsed = std::time::SystemTime::now()
                    .duration_since(before)
                    .unwrap_or_default();
                if elapsed > WAKE_JUMP_THRESHOLD {
                    eprintln!(
                        "[cloud] 检测到休眠唤醒（墙上时间跳变 {} 秒），立即重连",
                        elapsed.as_secs()
                    );
                    if let Err(err) = svc.reconnect_now(true) {
                        eprintln!("[cloud] 唤醒后重连失败: {}", err);
                    }
                }
            }
        });
    }

    fn server_base_url(&self) -> Result<String, AppError> {
        let settings = self.db.load_settings()?;
        resolve_server_url(&settings.cloud_server_url)
    }

    fn device_name() -> String {
        let os = if cfg!(target_os = "windows") {
            "Windows"
        } else if cfg!(target_os = "macos") {
            "macOS"
        } else {
            "Linux"
        };
        let host = Self::computer_name();
        if host.trim().is_empty() {
            format!("TaskReminder Desktop ({})", os)
        } else {
            format!("{} ({})", host.trim(), os)
        }
    }

    fn computer_name() -> String {
        #[cfg(target_os = "macos")]
        {
            if let Ok(output) = std::process::Command::new("/usr/sbin/scutil")
                .args(["--get", "ComputerName"])
                .output()
            {
                let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if output.status.success() && !name.is_empty() {
                    return name;
                }
            }
        }
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_default()
    }

    /// 测试指定服务地址连通性。
    pub async fn test_connection(&self, url: &str) -> Result<HealthResponse, AppError> {
        let base = resolve_server_url(url)?;
        let resp = self
            .client
            .get()
            .get(format!("{}/api/v1/health", base))
            .send()
            .await
            .map_err(|e| format_network_error("无法连接到服务端", &e))?;
        parse_response(resp).await
    }

    /// 当前服务端是否声明了某项同步能力。取不到声明（离线、旧服务端）时按不支持处理，
    /// 依赖该能力的数据留在待推送队列，下次连上再判断。
    async fn server_supports(&self, feature: &str) -> bool {
        let Ok(base) = self.server_base_url() else {
            return false;
        };
        {
            let cache = self
                .server_features
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some((cached_base, features)) = cache.as_ref() {
                if *cached_base == base {
                    return features.iter().any(|f| f == feature);
                }
            }
        }
        match self.test_connection(&base).await {
            Ok(health) => {
                let supported = health.sync_features.iter().any(|f| f == feature);
                *self
                    .server_features
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) = Some((base, health.sync_features));
                supported
            }
            Err(_) => false,
        }
    }

    /// 清空服务端能力缓存（服务端可能已升级），下次推送前重新读取。
    fn invalidate_server_features(&self) {
        *self
            .server_features
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// 修改服务端地址；若目标环境变化则自动登出当前会话。
    pub async fn set_server_url(&self, new_url: &str) -> Result<CloudStatus, AppError> {
        self.ensure_not_merging()?;
        let settings = self.db.load_settings()?;
        let old_effective = resolve_server_url(&settings.cloud_server_url)
            .unwrap_or_else(|_| DEFAULT_SERVER_URL.to_string());
        let trimmed = new_url.trim();
        let next_effective = resolve_server_url(trimmed)?;

        if old_effective != next_effective && !settings.cloud_user_id.trim().is_empty() {
            let _ = self.logout().await;
        }
        self.db.set_cloud_server_url(trimmed)?;
        self.emit_status();
        self.get_status()
    }

    /// 登录前保存界面上填写的服务端地址（可选），返回实际使用的地址。
    fn use_login_server_url(&self, server_url: Option<String>) -> Result<String, AppError> {
        if let Some(url) = server_url {
            let trimmed = url.trim();
            let _ = resolve_server_url(trimmed)?;
            let current = self.db.load_settings()?;
            if current.cloud_server_url.trim() != trimmed {
                self.db.set_cloud_server_url(trimmed)?;
            }
        }
        resolve_server_url(&self.db.load_settings()?.cloud_server_url)
    }

    /// 账号登录（可选同时更新服务端地址）。
    pub async fn login(
        &self,
        server_url: Option<String>,
        username: &str,
        password: &str,
    ) -> Result<CloudStatus, AppError> {
        let base = self.use_login_server_url(server_url)?;
        let settings = self.db.load_settings()?;
        let req = LoginRequest {
            username: username.trim().to_string(),
            password: password.to_string(),
            device_id: settings.device_id.clone(),
            device_name: Self::device_name(),
        };
        let resp = self
            .client
            .get()
            .post(format!("{}/api/v1/auth/login", base))
            .json(&req)
            .send()
            .await
            .map_err(|e| format_network_error("连接服务端失败", &e))?;
        let auth: AuthTokenResponse = parse_response(resp).await?;
        self.finish_login(&auth).await
    }

    /// 拿到令牌之后的登录收尾（密码登录与扫码登录共用）：保存令牌、校准时钟，
    /// 已在云端模式时切到该账号镜像库并拉取、重连 SSE。
    async fn finish_login(&self, auth: &AuthTokenResponse) -> Result<CloudStatus, AppError> {
        self.apply_auth_response(auth)?;
        self.calibrate_clock().await;

        // 若已在云端模式，立即切换到该账号镜像库并拉取最新数据与重连 SSE。
        if self.db.load_settings()?.app_mode == AppMode::Cloud {
            let previous_db = self.db.db_path();
            self.db.switch_to_account(&auth.user.id)?;
            let switched = self.db.db_path() != previous_db;
            self.set_runtime_state("syncing", None);
            self.emit_status();
            self.start_sse_loop();
            let _ = self.sync_now_async().await;
            // 同账号重新登录（凭据过期后）时活动库没变，不清空正在展示的提醒。
            if switched {
                self.refresh_after_db_switch();
            }
        } else {
            self.emit_status();
        }

        self.get_status()
    }

    /// 退出登录：吊销服务端会话、清理本地 Token 与该账号缓存镜像库。
    pub async fn logout(&self) -> Result<CloudStatus, AppError> {
        self.ensure_not_merging()?;
        let settings = self.db.load_settings()?;
        let user_id = settings.cloud_user_id.clone();
        if let Ok(base) = resolve_server_url(&settings.cloud_server_url) {
            if let Ok(access) = self.ensure_access_token().await {
                // 取访问令牌时可能刚轮换过刷新令牌，之后再读。
                let refresh_token = self.db.load_refresh_token().unwrap_or_default();
                let _ = self
                    .client
                    .get()
                    .post(format!("{}/api/v1/auth/logout", base))
                    .bearer_auth(access)
                    .json(&LogoutRequest {
                        refresh_token: if refresh_token.is_empty() {
                            None
                        } else {
                            Some(refresh_token)
                        },
                    })
                    .send()
                    .await;
            }
        }

        self.sse_generation.fetch_add(1, Ordering::SeqCst);
        self.tokens.clear_access();
        self.db.save_refresh_token("")?;
        let _ = self.db.set_cloud_auth_lost_reason("");
        self.db.clear_cloud_account()?;
        if !user_id.trim().is_empty() {
            self.db.remove_account_cache(&user_id);
            crate::family::remove_cache(&self.app, &user_id);
        }

        let was_cloud = settings.app_mode == AppMode::Cloud;
        if was_cloud {
            self.db.switch_to_local();
            self.db.set_app_mode(AppMode::Local)?;
            self.set_runtime_state("local", None);
            self.refresh_after_db_switch();
        } else {
            self.set_runtime_state("local", None);
        }
        self.emit_status();
        self.get_status()
    }

    pub async fn update_profile(&self, nickname: &str) -> Result<UserInfo, AppError> {
        let user: UserInfo = self
            .authed_json(
                Method::PUT,
                "/api/v1/auth/profile",
                Some(&UpdateProfileRequest {
                    nickname: nickname.trim().to_string(),
                }),
            )
            .await?;
        self.db.save_cloud_account(
            &user.id,
            &user.username,
            &user.nickname,
            user.role.as_str(),
            user.must_change_password,
        )?;
        self.emit_status();
        Ok(user)
    }

    pub async fn change_password(
        &self,
        current_password: &str,
        new_password: &str,
    ) -> Result<UserInfo, AppError> {
        let user: UserInfo = self
            .authed_json(
                Method::PUT,
                "/api/v1/auth/password",
                Some(&ChangePasswordRequest {
                    current_password: current_password.to_string(),
                    new_password: new_password.to_string(),
                }),
            )
            .await?;
        self.db.save_cloud_account(
            &user.id,
            &user.username,
            &user.nickname,
            user.role.as_str(),
            user.must_change_password,
        )?;
        self.emit_status();
        Ok(user)
    }

    // ---- 管理员账号管理代理 ----

    pub async fn admin_list_users(&self) -> Result<Vec<AdminUserSummary>, AppError> {
        self.authed_json::<(), Vec<AdminUserSummary>>(Method::GET, "/api/v1/admin/users", None)
            .await
    }

    pub async fn admin_create_user(
        &self,
        req: &AdminCreateUserRequest,
    ) -> Result<AdminUserSummary, AppError> {
        self.authed_json(Method::POST, "/api/v1/admin/users", Some(req))
            .await
    }

    pub async fn admin_update_user(
        &self,
        user_id: &str,
        req: &AdminUpdateUserRequest,
    ) -> Result<AdminUserSummary, AppError> {
        self.authed_json(
            Method::PATCH,
            &format!("/api/v1/admin/users/{}", user_id),
            Some(req),
        )
        .await
    }

    pub async fn admin_reset_password(
        &self,
        user_id: &str,
        req: &AdminResetPasswordRequest,
    ) -> Result<AdminUserSummary, AppError> {
        self.authed_json(
            Method::POST,
            &format!("/api/v1/admin/users/{}/reset-password", user_id),
            Some(req),
        )
        .await
    }

    pub async fn admin_delete_user(&self, user_id: &str) -> Result<(), AppError> {
        self.authed_empty(Method::DELETE, &format!("/api/v1/admin/users/{}", user_id))
            .await
    }

    // ---- 模式切换与双向合并 ----

    pub async fn preview_switch_to_cloud(&self) -> Result<SwitchToCloudPreview, AppError> {
        let settings = self.db.load_settings()?;
        let local_counts = DbManager::count_business_data_in(&self.db.local_db_path())?;
        let logged_in = !settings.cloud_user_id.trim().is_empty() && self.has_refresh_token();
        let cross_account_warning = logged_in
            && !settings.last_merged_account_id.trim().is_empty()
            && settings.last_merged_account_id != settings.cloud_user_id;

        Ok(SwitchToCloudPreview {
            logged_in,
            user_id: settings.cloud_user_id,
            username: settings.cloud_username,
            nickname: settings.cloud_nickname,
            local_counts,
            last_merged_account_id: settings.last_merged_account_id,
            last_merged_username: settings.last_merged_username,
            cross_account_warning,
        })
    }

    /// 直接切换至云端模式（不合并本地数据）：切到账号镜像库并拉取增量。
    pub async fn switch_to_cloud(&self) -> Result<SwitchToCloudResult, AppError> {
        self.ensure_not_merging()?;
        let _guard = self.sync_lock.lock().await;
        let settings = self.db.load_settings()?;
        if settings.cloud_user_id.trim().is_empty() {
            return Err(AppError::Auth("请先登录云端账号".to_string()));
        }
        // 确保网络连通且登录态有效
        let _ = self.ensure_access_token().await?;

        // 切换前先对本地主库做一次自动快照备份
        let local_path = self.db.local_db_path();
        let _ = backup::create_backup(&local_path, &time::now(), backup::keep_count(&self.db));

        let was_local = settings.app_mode == AppMode::Local;
        self.db.switch_to_account(&settings.cloud_user_id)?;
        self.set_runtime_state("syncing", None);
        self.emit_status();

        if let Err(err) = self.pull_incremental_locked().await {
            self.rollback_failed_switch(was_local, &err);
            return Err(err);
        }
        self.finish_switch_to_cloud().await?;

        Ok(SwitchToCloudResult {
            status: self.get_status()?,
            merge_summary: None,
        })
    }

    /// 发起后台合并：立即返回当前状态，合并在后台任务中执行，结束时发出 `cloud-merge-finished`。
    ///
    /// 合并期间界面保持可用：第一阶段仍停留在本地模式，把本地库快照分批推送到云端；
    /// 第二阶段持同步锁补推这段时间内的本地改动，再切到账号镜像库并拉取增量。
    pub fn start_background_merge(&self) -> Result<CloudStatus, AppError> {
        let settings = self.db.load_settings()?;
        if settings.cloud_user_id.trim().is_empty() {
            return Err(AppError::Auth("请先登录云端账号".to_string()));
        }
        if self
            .merge_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err(AppError::Sync("本地数据正在后台合并中，请稍候".to_string()));
        }
        self.set_merge_progress(Some(CloudMergeProgress::default()));
        self.emit_status();

        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            let result = svc.run_background_merge().await;
            svc.set_merge_progress(None);
            svc.merge_running.store(false, Ordering::SeqCst);
            svc.emit_status();
            let payload = match result {
                Ok(summary) => CloudMergeFinished {
                    success: true,
                    error: None,
                    merge_summary: Some(summary),
                    status: svc.get_status().ok(),
                },
                Err(err) => {
                    eprintln!("[cloud] 后台合并本地数据失败: {}", err);
                    CloudMergeFinished {
                        success: false,
                        error: Some(err.to_string()),
                        merge_summary: None,
                        status: svc.get_status().ok(),
                    }
                }
            };
            let _ = svc.app.emit(CLOUD_MERGE_FINISHED_EVENT, payload);
        });
        self.get_status()
    }

    pub fn is_merging(&self) -> bool {
        self.merge_running.load(Ordering::SeqCst)
    }

    fn ensure_not_merging(&self) -> Result<(), AppError> {
        if self.is_merging() {
            return Err(AppError::Sync(
                "本地数据正在后台合并到云端，请等待合并完成后再操作".to_string(),
            ));
        }
        Ok(())
    }

    fn set_merge_progress(&self, progress: Option<CloudMergeProgress>) {
        let mut rt = self.runtime.lock().unwrap_or_else(|e| e.into_inner());
        rt.merge = progress;
    }

    async fn run_background_merge(&self) -> Result<SyncMergeSummary, AppError> {
        let settings = self.db.load_settings()?;
        let _ = self.ensure_access_token().await?;

        let local_path = self.db.local_db_path();
        let _ = backup::create_backup(&local_path, &time::now(), backup::keep_count(&self.db));

        // 服务端不支持计时记录时不推送它们，切到账号镜像库后登记为待推送（见 D6）。
        let sessions_supported = self.server_supports(SYNC_FEATURE_TIME_SESSIONS).await;

        // 第一阶段：不持同步锁、不切换活动库，把本地快照分批推送到云端，期间仍可正常使用本地数据。
        let mut snapshot = export_sync_rows_blocking(local_path.clone()).await?;
        if !sessions_supported {
            snapshot.time_sessions.clear();
        }
        let total = snapshot.total_rows();
        self.set_merge_progress(Some(CloudMergeProgress { done: 0, total }));
        self.emit_status();

        let mut summary = SyncMergeSummary::default();
        let mut server_wins = SyncChangeSet::default();
        let mut done = 0usize;
        for batch in snapshot.split_into_batches(SYNC_BATCH_MAX_ROWS, SYNC_BATCH_MAX_BYTES) {
            let rows = batch.total_rows();
            let resp = self.push_merge_batch(&settings, batch).await?;
            summary.uploaded += resp.accepted;
            summary.server_wins += resp.rejected;
            append_change_set(&mut server_wins, resp.server_wins);
            done += rows;
            self.set_merge_progress(Some(CloudMergeProgress { done, total }));
            self.emit_status();
        }

        // 第二阶段：持同步锁补推合并期间新增或修改的本地行，再切换到账号镜像库。
        let _guard = self.sync_lock.lock().await;
        let current = export_sync_rows_blocking(local_path).await?;
        let mut delta = changed_sync_rows(&snapshot, &current);
        if !sessions_supported {
            delta.time_sessions.clear();
        }
        for batch in delta.split_into_batches(SYNC_BATCH_MAX_ROWS, SYNC_BATCH_MAX_BYTES) {
            let resp = self.push_merge_batch(&settings, batch).await?;
            summary.uploaded += resp.accepted;
            summary.server_wins += resp.rejected;
            append_change_set(&mut server_wins, resp.server_wins);
        }
        drop(snapshot);

        let was_local = !self.db.is_cloud_active();
        self.db.switch_to_account(&settings.cloud_user_id)?;
        self.set_runtime_state("syncing", None);
        self.emit_status();

        let applied: Result<usize, AppError> = async {
            // 先按 LWW 写入本地数据与服务端胜出版本；不推进 last_server_seq，
            // 留待随后的分页 pull 补齐云端已有数据并推进游标。
            for batch in current.split_into_batches(SYNC_BATCH_MAX_ROWS, SYNC_BATCH_MAX_BYTES) {
                self.db.apply_remote_changes(&batch)?;
            }
            self.db.apply_remote_changes(&server_wins)?;
            if !sessions_supported {
                self.db
                    .mark_pending_keys(&session_keys(&current.time_sessions))?;
            }
            Ok(self.pull_incremental_locked().await?.total())
        }
        .await;
        match applied {
            Ok(pulled) => summary.server_only = pulled,
            Err(err) => {
                self.rollback_failed_switch(was_local, &err);
                return Err(err);
            }
        }

        self.db
            .record_last_merged_account(&settings.cloud_user_id, &settings.cloud_username)?;
        self.finish_switch_to_cloud().await?;
        Ok(summary)
    }

    async fn push_merge_batch(
        &self,
        settings: &AppSettings,
        batch: SyncChangeSet,
    ) -> Result<SyncPushResponse, AppError> {
        self.authed_sync_json(
            Method::POST,
            "/api/v1/sync/push",
            Some(&SyncPushRequest {
                device_id: settings.device_id.clone(),
                changes: batch,
            }),
        )
        .await
    }

    /// 切换失败时回滚活动库指针，避免留在未完成初始化的账号镜像库上。
    fn rollback_failed_switch(&self, was_local: bool, err: &AppError) {
        if was_local {
            self.db.switch_to_local();
            self.set_runtime_state("local", None);
        } else {
            self.set_runtime_state("offline", Some(err.to_string()));
        }
        self.emit_status();
    }

    async fn finish_switch_to_cloud(&self) -> Result<(), AppError> {
        self.db.set_app_mode(AppMode::Cloud)?;
        self.db.set_cloud_sync_status("connected", None)?;
        self.set_runtime_state("connected", None);
        self.calibrate_clock().await;
        self.start_sse_loop();
        self.refresh_after_db_switch();
        self.emit_status();
        Ok(())
    }

    pub async fn preview_switch_to_local(&self) -> Result<SwitchToLocalPreview, AppError> {
        let pending_count = self.db.pending_mutation_count().unwrap_or(0);
        let local_counts = DbManager::count_business_data_in(&self.db.local_db_path())?;
        let cloud_counts = if self.db.is_cloud_active() {
            DbManager::count_business_data_in(&self.db.db_path())?
        } else {
            BusinessDataCounts::default()
        };
        let is_online = match self.server_base_url() {
            Ok(base) => self.test_connection(&base).await.is_ok(),
            Err(_) => false,
        };
        Ok(SwitchToLocalPreview {
            is_online,
            pending_count,
            cloud_counts,
            local_counts,
        })
    }

    pub async fn switch_to_local(
        &self,
        merge_cloud: bool,
    ) -> Result<SwitchToLocalResult, AppError> {
        self.ensure_not_merging()?;
        let _guard = self.sync_lock.lock().await;
        let settings = self.db.load_settings()?;

        // 网络正常时先尽力把待推送变更推上云并拉取一次最新增量
        if self.db.is_cloud_active() {
            let _ = self.push_pending_locked().await;
            let _ = self.pull_incremental_locked().await;
        }

        // 停止 SSE 订阅
        self.sse_generation.fetch_add(1, Ordering::SeqCst);

        let local_path = self.db.local_db_path();
        let account_path = self.db.db_path();
        let mut merged = false;

        if merge_cloud && self.db.is_cloud_active() && account_path != local_path {
            let _ = backup::create_backup(&local_path, &time::now(), backup::keep_count(&self.db));
            crate::sync::merge_databases(&local_path, &account_path)?;
            if !settings.cloud_user_id.trim().is_empty() {
                self.db.record_last_merged_account(
                    &settings.cloud_user_id,
                    &settings.cloud_username,
                )?;
            }
            merged = true;
        }

        // 切回本地库，默认保留云端登录态以便后续一键切回
        self.db.switch_to_local();
        self.db.set_app_mode(AppMode::Local)?;
        self.set_runtime_state("local", None);
        self.refresh_after_db_switch();
        self.emit_status();

        Ok(SwitchToLocalResult {
            status: self.get_status()?,
            merged,
        })
    }

    // ---- 增量 Push / Pull / SSE 核心循环 ----

    fn spawn_push_worker(&self) {
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                svc.push_notify.notified().await;
                // 防抖 350ms，合并短时间内的连续编辑
                tokio::time::sleep(Duration::from_millis(PUSH_DEBOUNCE_MS)).await;
                if !svc.db.is_cloud_active() {
                    continue;
                }
                if let Err(err) = svc.sync_now_async().await {
                    eprintln!("[cloud] 写穿推送失败: {}", err);
                }
            }
        });
    }

    fn start_sse_loop(&self) {
        let generation = self.sse_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            let mut backoff_secs = SSE_BACKOFF_MIN_SECS;
            let is_current = |svc: &CloudSyncService| {
                svc.sse_generation.load(Ordering::SeqCst) == generation && svc.db.is_cloud_active()
            };
            loop {
                if !is_current(&svc) {
                    break;
                }
                let result = svc.run_sse_once(generation).await;
                // 已被新的连接取代（例如“立即重连”）：旧连接的结果不再影响状态。
                if !is_current(&svc) {
                    break;
                }
                match result {
                    Ok(()) => {
                        backoff_secs = SSE_BACKOFF_MIN_SECS;
                    }
                    Err(AppError::Auth(msg)) => {
                        svc.set_runtime_state("auth_required", Some(msg));
                        svc.emit_status();
                        break;
                    }
                    Err(err) => {
                        let delay = Duration::from_secs(backoff_secs);
                        // 下次重连用新客户端：跟上系统代理的变化，也不再复用可能已失效的连接。
                        svc.rebuild_clients();
                        svc.set_runtime_state("offline", Some(err.to_string()));
                        svc.set_retry_at(Some(delay));
                        svc.emit_status();
                        tokio::select! {
                            _ = tokio::time::sleep(delay) => {}
                            _ = svc.reconnect_notify.notified() => {}
                        }
                        backoff_secs = next_sse_backoff(backoff_secs);
                    }
                }
            }
        });
    }

    async fn run_sse_once(&self, generation: u64) -> Result<(), AppError> {
        self.invalidate_server_features();
        let token = self.ensure_access_token().await?;
        let base = self.server_base_url()?;
        let device_id = self.db.load_settings()?.device_id;

        let resp = self
            .sse_client
            .get()
            .get(format!("{}/api/v1/sync/events", base))
            .bearer_auth(&token)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .send()
            .await
            .map_err(|e| format_network_error("SSE 连接失败", &e))?;

        if resp.status() == StatusCode::UNAUTHORIZED || resp.status() == StatusCode::FORBIDDEN {
            // 尝试刷新一次令牌，若刷新也失败则判定认证失效
            let _ = self.refresh_token_after_rejected(&token).await?;
            return Ok(());
        }
        if !resp.status().is_success() {
            return Err(AppError::Sync(format!(
                "SSE 订阅失败 (HTTP {})",
                resp.status().as_u16()
            )));
        }

        // 重连成功后立即补推并拉取断网期间遗漏的增量（后台执行，不耽误读取聊天等实时事件）
        self.spawn_event_sync();

        let mut stream = resp.bytes_stream();
        let mut parser = sse::SseParser::default();

        loop {
            // 服务端每 20 秒发心跳；长时间收不到任何数据说明连接已假死（休眠唤醒、NAT 超时）。
            let chunk = match tokio::time::timeout(SSE_IDLE_TIMEOUT, stream.next()).await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(_) => return Err(AppError::Sync("长时间未收到云端心跳，正在重连".to_string())),
            };
            if self.sse_generation.load(Ordering::SeqCst) != generation
                || !self.db.is_cloud_active()
            {
                return Ok(());
            }
            let bytes = chunk.map_err(|e| AppError::Sync(format!("SSE 流中断: {}", e)))?;

            for sse::SseData { event, data } in parser.push(&bytes) {
                if event == "chat" {
                    self.dispatch_chat_event(&data);
                    continue;
                }
                if event == "workbench" {
                    self.dispatch_workbench_event(&data);
                    continue;
                }
                if event == "inventory" {
                    self.dispatch_inventory_event(&data);
                    self.dispatch_family_members(&data);
                    continue;
                }
                if event == "reading" {
                    self.dispatch_reading_event(&data);
                    continue;
                }
                if event == "family" {
                    self.dispatch_family_event(&data);
                    continue;
                }
                if event == "drive" {
                    self.dispatch_drive_event(&data);
                    continue;
                }
                if !matches!(event.as_str(), "sync" | "connected" | "resync" | "") {
                    continue;
                }
                if matches!(event.as_str(), "connected" | "resync") {
                    self.emit_chat_resync();
                    // 断线期间后台可能改过工作台目录（v3.2.8）。
                    self.dispatch_workbench_event("");
                    // 物品管理（v3.2.9）：断线期间可能有家人改动，补拉已加载的空间。
                    self.dispatch_inventory_event("");
                    // 阅读成长（v3.2.14）：同理重新拉取已加载的读者。
                    self.dispatch_reading_event("");
                    // 微盘（v3.2.18）：同理重新拉取已打开的微盘。
                    self.dispatch_drive_event("");
                    // 家庭日历（v3.2.27）：核对全部家庭。
                    self.dispatch_family_event("");
                }
                let should_pull = if event == "resync" {
                    true
                } else if let Ok(payload) =
                    serde_json::from_str::<task_reminder_core::protocol::SyncEventPayload>(&data)
                {
                    let local_seq = self
                        .db
                        .get_cloud_sync_state()
                        .map(|s| s.last_server_seq)
                        .unwrap_or(0);
                    payload.server_seq > local_seq && payload.device_id != device_id
                } else {
                    false
                };
                if should_pull {
                    self.spawn_event_sync();
                }
            }
        }
        Err(AppError::Sync("SSE 连接已关闭，正在重连".to_string()))
    }

    /// SSE 事件触发的同步：在后台执行并合并重复请求（v3.2.5）。此前读流循环会等同步结束，
    /// 同步慢时聊天事件积压，表现为“消息过一会儿才一起到”。
    fn spawn_event_sync(&self) {
        if !self.event_sync.begin() {
            return;
        }
        let svc = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                if let Err(err) = svc.sync_now_async().await {
                    eprintln!("[cloud] 事件触发的同步失败: {}", err);
                }
                if !svc.event_sync.finish() {
                    break;
                }
            }
        });
    }

    pub async fn sync_now_async(&self) -> Result<(), AppError> {
        if !self.db.is_cloud_active() {
            return Ok(());
        }
        let _guard = self.sync_lock.lock().await;
        self.set_runtime_state("syncing", None);
        self.emit_status();

        let result: Result<AppliedChanges, AppError> = async {
            let mut applied = self.push_pending_locked().await?;
            applied.merge(self.pull_incremental_locked().await?);
            Ok(applied)
        }
        .await;

        match result {
            Ok(applied) => {
                self.sync_retry
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .attempt = 0;
                let _ = self.db.set_cloud_sync_status("connected", None);
                self.set_runtime_state("connected", None);
                self.emit_status();
                if !applied.is_empty() {
                    self.refresh_after_sync(&applied);
                }
                Ok(())
            }
            Err(AppError::Auth(msg)) => {
                let _ = self.db.set_cloud_sync_status("auth_required", Some(&msg));
                self.set_runtime_state("auth_required", Some(msg.clone()));
                self.emit_status();
                Err(AppError::Auth(msg))
            }
            Err(err) => {
                let msg = err.to_string();
                let _ = self.db.set_cloud_sync_status("offline", Some(&msg));
                self.set_runtime_state("offline", Some(msg));
                self.emit_status();
                // 失败后自动退避重试（v3.2.4）：此前只要 SSE 连接还在就不会再同步，状态一直停在“离线”。
                self.schedule_sync_retry();
                Err(err)
            }
        }
    }

    /// 退出（含安装更新）前尽量推送待同步改动。只用缓存中仍有效的访问令牌，不在这里刷新令牌（v3.2.3）：
    /// 外层带超时，刷新请求被中途丢弃时服务端已轮换、本机却没保存新令牌，重启后就会掉登录。
    /// 没推送的改动留在待推送队列，下次启动会推送。
    pub async fn push_before_exit(&self) -> Result<(), AppError> {
        if self.tokens.cached().is_none() {
            return Ok(());
        }
        if self.db.is_cloud_active() {
            let _guard = self.sync_lock.lock().await;
            if self.db.is_cloud_active() {
                self.push_pending_locked().await?;
            }
        }
        Ok(())
    }

    async fn push_pending_locked(&self) -> Result<AppliedChanges, AppError> {
        let pending = self.db.list_pending_mutations()?;
        if pending.is_empty() {
            return Ok(AppliedChanges::default());
        }
        let mut changes = self.db.load_sync_rows_for_keys(&pending)?;
        // 服务端未声明支持计时记录（旧服务端会忽略它们）：留在待推送队列，服务端升级后再推。
        let held_keys: HashSet<(String, String)> = if changes.time_sessions.is_empty()
            || self.server_supports(SYNC_FEATURE_TIME_SESSIONS).await
        {
            HashSet::new()
        } else {
            session_keys(&std::mem::take(&mut changes.time_sessions))
                .into_iter()
                .collect()
        };
        if changes.is_empty() {
            let done: Vec<(String, String)> = pending
                .into_iter()
                .filter(|key| !held_keys.contains(key))
                .collect();
            self.db.clear_pending_mutations(&done)?;
            return Ok(AppliedChanges::default());
        }

        let mut loaded_keys: HashSet<(String, String)> =
            change_set_keys(&changes).into_iter().collect();
        loaded_keys.extend(held_keys);
        let orphaned: Vec<(String, String)> = pending
            .into_iter()
            .filter(|key| !loaded_keys.contains(key))
            .collect();
        if !orphaned.is_empty() {
            self.db.clear_pending_mutations(&orphaned)?;
        }

        let device_id = self.db.load_settings()?.device_id;
        push_change_batches(&self.db, &device_id, changes, |req| async move {
            self.authed_sync_json::<_, SyncPushResponse>(
                Method::POST,
                "/api/v1/sync/push",
                Some(&req),
            )
            .await
        })
        .await
    }

    async fn pull_incremental_locked(&self) -> Result<AppliedChanges, AppError> {
        let mut since = self.db.get_cloud_sync_state()?.last_server_seq;
        let mut total_applied = AppliedChanges::default();
        loop {
            let path = format!(
                "/api/v1/sync/pull?since={}&limit={}",
                since, PULL_BATCH_LIMIT
            );
            let resp: SyncPullResponse = self
                .authed_sync_json::<(), _>(Method::GET, &path, None)
                .await?;
            total_applied.merge(self.db.apply_remote_changes(&resp.changes)?);
            since = resp.server_seq.max(since);
            self.db.set_last_server_seq(since)?;
            if !resp.has_more {
                break;
            }
        }
        Ok(total_applied)
    }

    async fn calibrate_clock(&self) {
        let Ok(base) = self.server_base_url() else {
            return;
        };
        let t0 = time::unix_millis();
        let Ok(resp) = self
            .client
            .get()
            .get(format!("{}/api/v1/time", base))
            .send()
            .await
        else {
            return;
        };
        let t1 = time::unix_millis();
        if let Ok(parsed) = parse_response::<ServerTimeResponse>(resp).await {
            let local_mid = (t0 + t1) / 2;
            let offset = parsed.unix_millis - local_mid;
            let _ = self.db.set_clock_offset_ms(offset);
        }
    }

    // ---- 认证令牌刷新与重试封装 ----

    fn apply_auth_response(&self, auth: &AuthTokenResponse) -> Result<(), AppError> {
        self.tokens.apply(auth)
    }

    pub(crate) async fn ensure_access_token(&self) -> Result<String, AppError> {
        if let Some(token) = self.tokens.cached() {
            return Ok(token);
        }
        let base = self.server_base_url()?;
        self.tokens.ensure(&base).await
    }

    /// 服务端拒绝了 `rejected` 这个访问令牌：别的请求已换到新令牌时直接用，否则刷新（同一时间只刷新一次）。
    pub(crate) async fn refresh_token_after_rejected(
        &self,
        rejected: &str,
    ) -> Result<String, AppError> {
        let base = self.server_base_url()?;
        self.tokens.refresh_after_rejected(&base, rejected).await
    }

    pub(crate) async fn authed_json<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, AppError> {
        self.authed_json_with_options(method, path, body, DEFAULT_REQUEST_TIMEOUT, 0)
            .await
    }

    async fn authed_sync_json<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, AppError> {
        self.authed_json_with_options(method, path, body, SYNC_REQUEST_TIMEOUT, SYNC_MAX_RETRIES)
            .await
    }

    async fn authed_json_with_options<B: Serialize, R: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
        timeout: Duration,
        max_retries: usize,
    ) -> Result<R, AppError> {
        let base = self.server_base_url()?;
        let url = format!("{}{}", base, path);
        let token = self.ensure_access_token().await?;

        let resp = send_json_with_retry(
            &self.client.get(),
            method.clone(),
            &url,
            &token,
            body,
            timeout,
            max_retries,
        )
        .await?;

        if resp.status() == StatusCode::UNAUTHORIZED {
            // Access Token 失效：尝试用 Refresh Token 刷新一次并重发
            let fresh = self.refresh_token_after_rejected(&token).await?;
            let retry_resp = send_json_with_retry(
                &self.client.get(),
                method,
                &url,
                &fresh,
                body,
                timeout,
                max_retries,
            )
            .await?;
            return parse_response(retry_resp).await;
        }

        parse_response(resp).await
    }

    pub(crate) async fn authed_empty(&self, method: Method, path: &str) -> Result<(), AppError> {
        let base = self.server_base_url()?;
        let url = format!("{}{}", base, path);
        let token = self.ensure_access_token().await?;

        let resp = self
            .client
            .get()
            .request(method.clone(), &url)
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| format_network_error("网络请求失败", &e))?;

        let resp = if resp.status() == StatusCode::UNAUTHORIZED {
            let fresh = self.refresh_token_after_rejected(&token).await?;
            self.client
                .get()
                .request(method, &url)
                .bearer_auth(&fresh)
                .send()
                .await
                .map_err(|e| format_network_error("网络请求失败", &e))?
        } else {
            resp
        };

        if resp.status().is_success() {
            return Ok(());
        }
        Err(status_to_error(resp).await)
    }

    /// 活动库真正切换（登录进入云端、本地 ↔ 云端切换、退出登录）后：清空提醒队列并重建调度器、
    /// 重置便签、刷新托盘并通知全部窗口刷新。
    fn refresh_after_db_switch(&self) {
        self.reset_chat_runtime();
        if let Some(state) = self.app.try_state::<AppState>() {
            state.family.session_changed();
            crate::windows::family_sticky::reset(&self.app);
            let _ = state.scheduler.reset_and_reschedule();
        }
        sticky::reset_sticky_windows_for_active_db(&self.app, &self.db);
        tray::request_refresh(&self.app);
        let _ = self.app.emit("data-updated", ());
    }

    /// 同账号增量同步写入了远端变更后：重排计时器并对账提醒队列（不清空），
    /// 只有待办有变化时才重置便签窗口。
    fn refresh_after_sync(&self, applied: &AppliedChanges) {
        if let Some(state) = self.app.try_state::<AppState>() {
            if let Err(err) = state.scheduler.reschedule_after_sync() {
                eprintln!("[cloud] 同步后重新排程提醒失败: {}", err);
            }
        }
        if applied.tasks > 0 {
            sticky::reset_sticky_windows_for_active_db(&self.app, &self.db);
        }
        tray::request_refresh(&self.app);
        let _ = self.app.emit("data-updated", ());
    }
}

/// 在阻塞线程池中导出本地库全部同步行，避免大库读取占用异步工作线程。
async fn export_sync_rows_blocking(path: std::path::PathBuf) -> Result<SyncChangeSet, AppError> {
    tauri::async_runtime::spawn_blocking(move || DbManager::export_all_sync_rows_from(&path))
        .await
        .map_err(|e| AppError::Sync(format!("读取本地数据失败: {}", e)))?
}

fn append_change_set(target: &mut SyncChangeSet, mut extra: SyncChangeSet) {
    target.tasks.append(&mut extra.tasks);
    target.recurring_tasks.append(&mut extra.recurring_tasks);
    target.reminder_records.append(&mut extra.reminder_records);
    target.time_sessions.append(&mut extra.time_sessions);
}

/// 返回 `current` 中相对 `snapshot` 新增或内容有变化的行（用于补推后台合并期间的本地改动）。
fn changed_sync_rows(snapshot: &SyncChangeSet, current: &SyncChangeSet) -> SyncChangeSet {
    fn diff<T: Clone + PartialEq>(before: &[T], after: &[T], id: impl Fn(&T) -> &str) -> Vec<T> {
        let index: HashMap<&str, &T> = before.iter().map(|row| (id(row), row)).collect();
        after
            .iter()
            .filter(|row| index.get(id(row)).is_none_or(|old| *old != *row))
            .cloned()
            .collect()
    }
    SyncChangeSet {
        tasks: diff(&snapshot.tasks, &current.tasks, |r| r.id.as_str()),
        recurring_tasks: diff(&snapshot.recurring_tasks, &current.recurring_tasks, |r| {
            r.id.as_str()
        }),
        reminder_records: diff(&snapshot.reminder_records, &current.reminder_records, |r| {
            r.id.as_str()
        }),
        time_sessions: diff(&snapshot.time_sessions, &current.time_sessions, |r| {
            r.id.as_str()
        }),
    }
}

fn session_keys(rows: &[SyncTimeSessionRow]) -> Vec<(String, String)> {
    rows.iter()
        .map(|row| ("time_sessions".to_string(), row.id.clone()))
        .collect()
}

fn change_set_keys(changes: &SyncChangeSet) -> Vec<(String, String)> {
    let mut keys = Vec::with_capacity(changes.total_rows());
    for row in &changes.tasks {
        keys.push(("tasks".to_string(), row.id.clone()));
    }
    for row in &changes.recurring_tasks {
        keys.push(("recurring_tasks".to_string(), row.id.clone()));
    }
    for row in &changes.reminder_records {
        keys.push(("reminder_records".to_string(), row.id.clone()));
    }
    keys.extend(session_keys(&changes.time_sessions));
    keys
}

/// 按批推送本机变更，写回服务端胜出版本并清理已推送的待推送记录，返回实际写回的变更。
///
/// 推送响应里的 `server_seq` 是该账号的全局序号，可能已包含其他设备推送、本机尚未拉取的变更，
/// 所以这里不推进 `last_server_seq`，游标只由增量 Pull 推进，避免跳过这些变更。
async fn push_change_batches<F, Fut>(
    db: &DbManager,
    device_id: &str,
    changes: SyncChangeSet,
    mut send: F,
) -> Result<AppliedChanges, AppError>
where
    F: FnMut(SyncPushRequest) -> Fut,
    Fut: std::future::Future<Output = Result<SyncPushResponse, AppError>>,
{
    let mut total_applied_wins = AppliedChanges::default();
    for batch in changes.split_into_batches(SYNC_BATCH_MAX_ROWS, SYNC_BATCH_MAX_BYTES) {
        let batch_keys = change_set_keys(&batch);
        let resp = send(SyncPushRequest {
            device_id: device_id.to_string(),
            changes: batch,
        })
        .await?;
        total_applied_wins.merge(db.apply_remote_changes(&resp.server_wins)?);
        db.clear_pending_mutations(&batch_keys)?;
    }
    Ok(total_applied_wins)
}

fn should_retry_transport(err: &reqwest::Error) -> bool {
    err.is_timeout() || err.is_connect() || err.is_request() || err.is_body()
}

async fn send_json_with_retry<B: Serialize>(
    client: &reqwest::Client,
    method: Method,
    url: &str,
    bearer_token: &str,
    body: Option<&B>,
    timeout: Duration,
    max_retries: usize,
) -> Result<reqwest::Response, AppError> {
    let mut attempt = 0usize;
    loop {
        let mut req = client
            .request(method.clone(), url)
            .bearer_auth(bearer_token)
            .timeout(timeout);
        if let Some(b) = body {
            req = req.json(b);
        }
        match req.send().await {
            Ok(resp) => return Ok(resp),
            Err(err) if attempt < max_retries && should_retry_transport(&err) => {
                attempt += 1;
                tokio::time::sleep(Duration::from_millis((attempt as u64) * 600)).await;
            }
            Err(err) => return Err(format_network_error("网络请求失败", &err)),
        }
    }
}

fn format_error_chain(err: &dyn std::error::Error) -> String {
    let mut parts = Vec::new();
    let mut current: Option<&dyn std::error::Error> = Some(err);
    while let Some(e) = current {
        let text = e.to_string();
        if !text.trim().is_empty() && parts.last().map(String::as_str) != Some(text.as_str()) {
            parts.push(text);
        }
        current = e.source();
    }
    parts.join(": ")
}

fn format_network_error(prefix: &str, err: &reqwest::Error) -> AppError {
    let kind = if err.is_timeout() {
        "请求超时"
    } else if err.is_connect() {
        "无法连接到服务端"
    } else {
        prefix
    };
    AppError::Sync(format!("{}: {}", kind, format_error_chain(err)))
}

pub(crate) async fn parse_response<T: DeserializeOwned>(
    resp: reqwest::Response,
) -> Result<T, AppError> {
    if resp.status().is_success() {
        resp.json::<T>()
            .await
            .map_err(|e| AppError::Sync(format!("解析服务端响应失败: {}", format_error_chain(&e))))
    } else {
        Err(status_to_error(resp).await)
    }
}

async fn extract_error_message(resp: reqwest::Response) -> Option<String> {
    let bytes = resp.bytes().await.ok()?;
    if let Ok(body) = serde_json::from_slice::<ApiErrorBody>(&bytes) {
        if !body.message.trim().is_empty() {
            return Some(body.message);
        }
    }
    None
}

async fn status_to_error(resp: reqwest::Response) -> AppError {
    let status = resp.status();
    let msg = extract_error_message(resp).await.unwrap_or_else(|| {
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            "请求数据过大，超出服务端限制 (HTTP 413)".to_string()
        } else {
            format!("服务端返回错误 (HTTP {})", status.as_u16())
        }
    });
    if status == StatusCode::UNAUTHORIZED {
        AppError::Auth(msg)
    } else {
        AppError::Sync(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use task_reminder_core::kinds::{
        ReminderAction, ReminderKind, RepeatMode, TaskStatus, TaskType,
    };
    use task_reminder_core::protocol::{SyncRecurringTaskRow, SyncReminderRecordRow, SyncTaskRow};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn coalescer_runs_once_more_for_requests_during_a_run() {
        let c = Coalescer::default();
        assert!(c.begin(), "空闲时直接执行");
        assert!(!c.begin(), "执行中再次请求只记下");
        assert!(!c.begin());
        assert!(c.finish(), "期间有请求：再跑一轮");
        assert!(!c.finish(), "没有新请求：结束");
        assert!(c.begin(), "结束后可再次执行");
        assert!(!c.finish());
    }

    #[derive(Debug)]
    struct InnerErr(&'static str);
    impl std::fmt::Display for InnerErr {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl std::error::Error for InnerErr {}

    #[derive(Debug)]
    struct OuterErr(&'static str, InnerErr);
    impl std::fmt::Display for OuterErr {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(self.0)
        }
    }
    impl std::error::Error for OuterErr {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.1)
        }
    }

    #[test]
    fn retry_and_reconnect_backoff_are_capped() {
        let delays: Vec<u64> = (0..7).map(|n| sync_retry_delay(n).as_secs()).collect();
        assert_eq!(delays, vec![5, 10, 20, 40, 60, 60, 60]);
        assert_eq!(sync_retry_delay(u32::MAX).as_secs(), 60);
        let mut backoff = SSE_BACKOFF_MIN_SECS;
        let mut seen = Vec::new();
        for _ in 0..5 {
            seen.push(backoff);
            backoff = next_sse_backoff(backoff);
        }
        assert_eq!(seen, vec![2, 4, 8, 15, 15]);
        assert!(
            SSE_IDLE_TIMEOUT > Duration::from_secs(40),
            "须大于两次心跳间隔"
        );
    }

    #[test]
    fn format_error_chain_includes_nested_sources() {
        let err = OuterErr("error sending request", InnerErr("operation timed out"));
        assert_eq!(
            format_error_chain(&err),
            "error sending request: operation timed out"
        );
    }

    #[test]
    fn change_set_keys_covers_all_tables() {
        let set = SyncChangeSet {
            tasks: vec![SyncTaskRow {
                id: "t1".into(),
                description: "d".into(),
                task_type: TaskType::OneTime,
                status: TaskStatus::Pending,
                created_at: "2026-11-30T09:00:00".into(),
                completed_at: None,
                reminder_time: None,
                updated_at: None,
                deleted_at: None,
                sticky_content: String::new(),
                sticky_pos_x: 48.0,
                sticky_pos_y: 76.0,
                sticky_is_open: false,
                sticky_width: 420.0,
                sticky_height: 300.0,
                tags: String::new(),
                priority: 0,
                due_at: None,
                sticky_color: String::new(),
                sort_order: None,
                project: String::new(),
                urgent: false,
                reminder_offsets: Default::default(),
                is_note: Default::default(),
            }],
            recurring_tasks: vec![SyncRecurringTaskRow {
                id: "r1".into(),
                description: "r".into(),
                task_type: TaskType::Recurring,
                status: TaskStatus::Pending,
                created_at: "2026-11-30T09:00:00".into(),
                completed_at: None,
                interval_minutes: 60,
                last_triggered: None,
                next_trigger: "2026-11-30T10:00:00".into(),
                is_paused: false,
                start_time: None,
                end_time: None,
                updated_at: None,
                deleted_at: None,
                repeat_mode: RepeatMode::IntervalRange,
                schedule_time: None,
                schedule_weekday: None,
                schedule_day: None,
                cron_expression: None,
                schedule_weekdays: None,
                tags: String::new(),
                ends_on: None,
                remaining_count: None,
                temp_trigger: None,
                temp_replaces: None,
                repeat_options: Default::default(),
            }],
            reminder_records: vec![SyncReminderRecordRow {
                id: "rec1".into(),
                reminder_id: "r1".into(),
                description: "rec".into(),
                reminder_type: ReminderKind::Recurring,
                trigger_time: "2026-11-30T09:00:00".into(),
                close_time: None,
                action: ReminderAction::Dismissed,
                updated_at: None,
                deleted_at: None,
            }],
            time_sessions: vec![SyncTimeSessionRow {
                id: "s1".into(),
                task_id: None,
                description: String::new(),
                kind: task_reminder_core::kinds::TimeSessionKind::Stopwatch,
                started_at: "2026-11-30T09:00:00".into(),
                ended_at: "2026-11-30T09:30:00".into(),
                duration_seconds: 1800,
                planned_seconds: None,
                completed: true,
                updated_at: None,
                deleted_at: None,
            }],
        };

        assert_eq!(
            change_set_keys(&set),
            vec![
                ("tasks".into(), "t1".into()),
                ("recurring_tasks".into(), "r1".into()),
                ("reminder_records".into(), "rec1".into()),
                ("time_sessions".into(), "s1".into()),
            ]
        );
    }

    #[test]
    fn changed_sync_rows_returns_only_new_or_modified_rows() {
        let dir = std::env::temp_dir().join(format!("taskreminder-merge-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("taskreminder.db");
        let db = DbManager::new(path.clone()).unwrap();
        let untouched = db.create_task("untouched", None).unwrap();
        let edited = db.create_task("edited", None).unwrap();
        let snapshot = DbManager::export_all_sync_rows_from(&path).unwrap();

        // 后台合并第一阶段期间：修改一条、新增一条。
        db.complete_task(&edited.id).unwrap();
        let added = db.create_task("added", None).unwrap();
        let current = DbManager::export_all_sync_rows_from(&path).unwrap();

        let delta = changed_sync_rows(&snapshot, &current);
        let mut ids: Vec<&str> = delta.tasks.iter().map(|row| row.id.as_str()).collect();
        ids.sort();
        let mut expected = vec![edited.id.as_str(), added.id.as_str()];
        expected.sort();
        assert_eq!(ids, expected);
        assert!(!ids.contains(&untouched.id.as_str()));
        assert!(changed_sync_rows(&current, &current).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn push_does_not_advance_pull_cursor_past_other_devices_changes() {
        let dir = std::env::temp_dir().join(format!("taskreminder-cloud-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DbManager::new(dir.join("taskreminder.db")).unwrap();
        db.switch_to_account("user-1").unwrap();
        // 本机已拉取到序号 10；其他设备随后推送了 11..=41，本机尚未拉取。
        db.set_last_server_seq(10).unwrap();
        let task = db.create_task("offline edit", None).unwrap();
        let pending = db.list_pending_mutations().unwrap();
        assert_eq!(pending, vec![("tasks".to_string(), task.id.clone())]);
        let changes = db.load_sync_rows_for_keys(&pending).unwrap();

        let calls = AtomicUsize::new(0);
        let wins = push_change_batches(&db, "dev-a", changes, |req| {
            calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(req.device_id, "dev-a");
            assert_eq!(req.changes.tasks.len(), 1);
            async {
                Ok::<_, AppError>(SyncPushResponse {
                    server_seq: 42,
                    accepted: 1,
                    rejected: 0,
                    server_wins: SyncChangeSet::default(),
                })
            }
        })
        .await
        .unwrap();

        assert!(wins.is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(db.list_pending_mutations().unwrap().is_empty());
        // 游标保持不变，随后的 Pull 才能从 10 之后补齐其他设备的变更。
        assert_eq!(db.get_cloud_sync_state().unwrap().last_server_seq, 10);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn send_json_with_retry_recovers_from_transient_connection_drop() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let server_hits = hits.clone();

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let n = server_hits.fetch_add(1, Ordering::SeqCst);
                let mut buf = [0u8; 1024];
                let _ = socket.read(&mut buf).await;
                if n == 0 {
                    // 第一次模拟瞬时断连
                    drop(socket);
                    continue;
                }
                let body = r#"{"serverSeq":1,"accepted":1,"rejected":0,"serverWins":{"tasks":[],"recurringTasks":[],"reminderRecords":[]}}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                break;
            }
        });

        let client = http::async_client_builder()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        let payload = SyncPushRequest {
            device_id: "dev-1".into(),
            changes: SyncChangeSet::default(),
        };
        let resp = send_json_with_retry(
            &client,
            Method::POST,
            &format!("http://{}/api/v1/sync/push", addr),
            "test-token",
            Some(&payload),
            Duration::from_secs(5),
            2,
        )
        .await
        .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let parsed: SyncPushResponse = parse_response(resp).await.unwrap();
        assert_eq!(parsed.accepted, 1);
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        server.await.unwrap();
    }
}
