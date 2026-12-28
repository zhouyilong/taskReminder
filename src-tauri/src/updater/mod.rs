mod cache;
pub mod client;
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
mod installer;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
#[path = "installer_macos.rs"]
mod installer;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use serde::Serialize;
use task_reminder_core::protocol::ReleaseInfo;
use tauri::{AppHandle, Emitter, EventTarget, Manager};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{cloud, db::DbManager, errors::AppError, paths, state::AppState, time, tray};
use cache::CachedRelease;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub fn cleanup_macos_backup() {
    installer::cleanup_backup();
}

/// Mac 自启与更新共用：只有装在“应用程序”里的应用可以替换和写入开机自启。
pub fn macos_install_location_ok() -> bool {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        installer::bundle_path().is_some_and(|bundle| installer::install_blocker(&bundle).is_none())
    }
    #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
    {
        true
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Checking,
    Available,
    Downloading,
    Verifying,
    Ready,
    Installing,
    Error,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdaterSnapshot {
    pub revision: u64,
    pub phase: Phase,
    pub release: Option<ReleaseInfo>,
    pub current_version: &'static str,
    pub platform_supported: bool,
    pub server_url: String,
    pub secure_transport: bool,
    pub last_check_at: Option<String>,
    pub downloaded_bytes: u64,
    pub error: Option<String>,
}

struct QuitRequest {
    id: String,
    reply: mpsc::UnboundedSender<(String, bool)>,
}

#[derive(Clone)]
pub struct UpdaterService {
    app: AppHandle,
    db: DbManager,
    root: PathBuf,
    log_dir: PathBuf,
    snapshot: Arc<Mutex<UpdaterSnapshot>>,
    operation: Arc<tokio::sync::Mutex<()>>,
    cancellation: Arc<Mutex<Option<CancellationToken>>>,
    quit_request: Arc<Mutex<Option<QuitRequest>>>,
}

impl UpdaterService {
    pub fn new(app: AppHandle, db: DbManager, data_dir: &Path) -> Self {
        let server_url = db
            .load_settings()
            .and_then(|settings| cloud::resolve_server_url(&settings.cloud_server_url))
            .unwrap_or_default();
        Self {
            app,
            db,
            root: data_dir.join("updates"),
            log_dir: data_dir.join("logs"),
            snapshot: Arc::new(Mutex::new(UpdaterSnapshot {
                revision: 0,
                phase: Phase::Idle,
                release: None,
                current_version: CURRENT_VERSION,
                platform_supported: installer::SUPPORTED,
                secure_transport: client::is_secure_transport(&server_url),
                server_url,
                last_check_at: None,
                downloaded_bytes: 0,
                error: None,
            })),
            operation: Arc::default(),
            cancellation: Arc::default(),
            quit_request: Arc::default(),
        }
    }

    pub fn snapshot(&self) -> UpdaterSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn publish(&self, change: impl FnOnce(&mut UpdaterSnapshot)) {
        let (old_phase, snapshot) = {
            let mut snapshot = self.snapshot.lock().unwrap_or_else(|e| e.into_inner());
            let old_phase = snapshot.phase;
            change(&mut snapshot);
            snapshot.revision += 1;
            (old_phase, snapshot.clone())
        };
        let _ = self.app.emit("updater-status", &snapshot);
        if old_phase != snapshot.phase
            && (matches!(old_phase, Phase::Ready | Phase::Installing)
                || matches!(snapshot.phase, Phase::Ready | Phase::Installing))
        {
            tray::request_refresh(&self.app);
        }
    }

    fn phase(&self, phase: Phase) {
        self.publish(|status| {
            status.phase = phase;
            status.error = None;
        });
    }

    fn fail(&self, err: impl std::fmt::Display) {
        self.publish(|status| {
            status.phase = Phase::Error;
            status.error = Some(err.to_string());
        });
    }

    fn show_release(&self, server: &str, phase: Phase, release: Option<ReleaseInfo>) {
        self.publish(|status| {
            if status.server_url != server {
                return;
            }
            status.phase = phase;
            status.downloaded_bytes = if phase == Phase::Ready {
                release.as_ref().map_or(0, |release| release.file_size)
            } else {
                0
            };
            status.release = release;
            status.error = None;
        });
    }

    pub fn ready_version(&self) -> Option<String> {
        let status = self.snapshot();
        (status.phase == Phase::Ready)
            .then(|| status.release.map(|release| release.version))
            .flatten()
    }

    fn server_url(&self) -> Result<String, AppError> {
        cloud::resolve_server_url(&self.db.load_settings()?.cloud_server_url)
    }

    fn can_schedule() -> bool {
        !paths::is_dev_mode()
            || std::env::var("TASKREMINDER_UPDATER_DEV_AUTO").as_deref() == Ok("1")
    }

    pub fn start(&self) {
        let updater = self.clone();
        tauri::async_runtime::spawn(async move {
            {
                let _guard = updater.operation.lock().await;
                if updater.snapshot().revision == 0 {
                    updater.restore().await;
                }
            }
            if Self::can_schedule() {
                tokio::time::sleep(Duration::from_secs(15)).await;
                loop {
                    updater.background_check(false).await;
                    tokio::time::sleep(Duration::from_secs(6 * 60 * 60)).await;
                }
            }
        });
    }

    async fn restore(&self) {
        let Ok(server) = self.server_url() else {
            return;
        };
        let root = self.root.clone();
        let cached = tauri::async_runtime::spawn_blocking(move || {
            if installer::SUPPORTED && client::require_update_server(&server).is_ok() {
                cache::restore(&root, &server, CURRENT_VERSION)
            } else {
                cache::prune(&root, None);
                None
            }
        })
        .await
        .ok()
        .flatten();
        if let Some(cached) = cached {
            self.show_release(&cached.server_url, Phase::Ready, Some(cached.release));
        }
    }

    pub fn automatic_enabled(&self) {
        if Self::can_schedule() {
            let updater = self.clone();
            tauri::async_runtime::spawn(async move { updater.background_check(true).await });
        }
    }

    pub fn server_changed(&self) {
        let Ok(server) = self.server_url() else {
            return;
        };
        if self.snapshot().server_url == server || self.snapshot().phase == Phase::Installing {
            return;
        }
        self.cancel();
        self.publish(|status| {
            status.secure_transport = client::is_secure_transport(&server);
            status.server_url = server;
            status.release = None;
            status.last_check_at = None;
            status.error = None;
            status.phase = Phase::Idle;
        });
        self.automatic_enabled();
    }

    async fn background_check(&self, wait: bool) {
        let _guard = if wait {
            self.operation.lock().await
        } else if let Ok(guard) = self.operation.try_lock() {
            guard
        } else {
            return;
        };
        if self.snapshot().phase != Phase::Installing
            && self
                .db
                .load_settings()
                .is_ok_and(|settings| settings.auto_update_enabled)
        {
            if let Err(err) = self.check_impl(false).await {
                self.fail(err);
            }
        }
    }

    pub async fn check(&self, download_if_available: bool) -> UpdaterSnapshot {
        if let Ok(_guard) = self.operation.try_lock() {
            if self.snapshot().phase != Phase::Installing {
                if let Err(err) = self.check_impl(download_if_available).await {
                    self.fail(err);
                }
            }
        }
        self.snapshot()
    }

    async fn check_impl(&self, download_if_available: bool) -> Result<(), AppError> {
        let settings = self.db.load_settings()?;
        let server = cloud::resolve_server_url(&settings.cloud_server_url)?;
        self.publish(|status| {
            if status.server_url != server {
                status.release = None;
            }
            status.secure_transport = client::is_secure_transport(&server);
            status.server_url.clone_from(&server);
            status.phase = Phase::Checking;
            status.error = None;
            status.downloaded_bytes = 0;
            status.last_check_at = Some(time::now_string());
        });
        let client = client::client().map_err(|err| AppError::System(err.to_string()))?;
        let latest = client::latest(&client, &server, CURRENT_VERSION).await;
        if self.server_url()? != server {
            return Ok(());
        }
        let latest = latest?;
        if !latest.has_update {
            cache::prune(&self.root, None);
            self.show_release(&server, Phase::Idle, None);
            return Ok(());
        }
        let release = latest
            .release
            .filter(|release| cache::validate_release(release, CURRENT_VERSION))
            .ok_or_else(|| AppError::Invalid("服务端返回了无效的更新包信息".into()))?;
        if let Some(existing) = cache::read(&self.root) {
            if installer::SUPPORTED
                && cache::same_package(&existing, &server, &release)
                && client::require_update_server(&server).is_ok()
            {
                let ready = CachedRelease {
                    server_url: server.clone(),
                    release: release.clone(),
                };
                let verified = self.check_cached_package(&release).await;
                if self.server_url()? != server {
                    return Ok(());
                }
                if verified.is_ok() {
                    cache::refresh_metadata(&self.root, &ready)?;
                    self.show_release(&server, Phase::Ready, Some(release));
                    return Ok(());
                }
            }
            // 回落或同版本覆盖说明原包已经被下架或替换。新版下载完成前保留较旧且仍可能上架的包。
            if existing.server_url != server || version_is_revoked(&existing.release, &release) {
                cache::prune(&self.root, None);
            }
        }
        self.show_release(&server, Phase::Available, Some(release.clone()));
        if installer::SUPPORTED
            && client::require_update_server(&server).is_ok()
            && (download_if_available || self.db.load_settings()?.auto_update_enabled)
        {
            self.download_impl(&server, release).await?;
        }
        Ok(())
    }

    pub async fn download(&self) -> UpdaterSnapshot {
        if let Ok(_guard) = self.operation.try_lock() {
            let status = self.snapshot();
            if installer::SUPPORTED && matches!(status.phase, Phase::Available | Phase::Error) {
                if let Some(release) = status.release {
                    let result = match self.server_url() {
                        Ok(server) if server == status.server_url => {
                            self.download_impl(&server, release).await
                        }
                        Ok(_) => Err(AppError::Invalid("更新服务地址已变更，请重新检查".into())),
                        Err(err) => Err(err),
                    };
                    if let Err(err) = result {
                        self.fail(err);
                    }
                }
            }
        }
        self.snapshot()
    }

    async fn download_impl(&self, server: &str, release: ReleaseInfo) -> Result<(), AppError> {
        let client = client::client().map_err(|err| AppError::System(err.to_string()))?;
        let token = CancellationToken::new();
        *self.cancellation.lock().unwrap_or_else(|e| e.into_inner()) = Some(token.clone());
        self.show_release(server, Phase::Downloading, Some(release.clone()));
        let mut last_update = Instant::now();
        let part = client::download(&client, server, &self.root, &release, &token, |received| {
            if received == release.file_size || last_update.elapsed() >= Duration::from_millis(120)
            {
                last_update = Instant::now();
                self.publish(|status| status.downloaded_bytes = received);
            }
        })
        .await;
        self.cancellation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if self.server_url()? != server {
            return Ok(());
        }
        let Some(part) = part? else {
            self.show_release(server, Phase::Available, Some(release));
            return Ok(());
        };
        self.phase(Phase::Verifying);
        let root = self.root.clone();
        let entry = CachedRelease {
            server_url: server.to_string(),
            release: release.clone(),
        };
        let part = tauri::async_runtime::spawn_blocking(move || {
            cache::verify(&part, &entry.release)?;
            Ok::<_, AppError>((part, entry))
        })
        .await
        .map_err(join_error)??;
        if self.server_url()? == server {
            cache::promote(&root, part.0, &part.1)?;
            self.show_release(server, Phase::Ready, Some(release));
        }
        Ok(())
    }

    pub fn cancel(&self) -> UpdaterSnapshot {
        if let Some(token) = self
            .cancellation
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            token.cancel();
        }
        self.snapshot()
    }

    async fn check_cached_package(&self, release: &ReleaseInfo) -> Result<PathBuf, AppError> {
        let package = cache::package_path(&self.root, release);
        let release = release.clone();
        tauri::async_runtime::spawn_blocking(move || {
            cache::verify(&package, &release)?;
            Ok(package)
        })
        .await
        .map_err(join_error)?
    }

    pub async fn install(&self, release_id: Option<&str>) -> Result<(), AppError> {
        let _guard = self
            .operation
            .try_lock()
            .map_err(|_| AppError::Invalid("更新操作正在进行".into()))?;
        let status = self.snapshot();
        let release = status
            .release
            .filter(|_| status.phase == Phase::Ready && installer::SUPPORTED)
            .ok_or_else(|| AppError::Invalid("当前没有可安装的更新".into()))?;
        if release_id.is_some_and(|id| id != release.id) {
            return Err(AppError::Invalid("就绪版本已变化，请重新确认".into()));
        }
        self.phase(Phase::Installing);
        let result = self.install_impl(&status.server_url, &release).await;
        if let Err(err) = &result {
            self.fail(err);
        }
        result
    }

    async fn install_impl(&self, server: &str, release: &ReleaseInfo) -> Result<(), AppError> {
        client::require_update_server(server)?;
        if self.server_url()? != server {
            return Err(AppError::Invalid("更新服务地址已变更，请重新检查".into()));
        }
        if !cache::read(&self.root)
            .is_some_and(|cached| cache::same_package(&cached, server, release))
        {
            return Err(AppError::Invalid(
                "就绪安装包与当前服务不匹配，请重新检查".into(),
            ));
        }
        let package = match self.check_cached_package(release).await {
            Ok(package) => package,
            Err(err) => {
                cache::prune(&self.root, None);
                return Err(err);
            }
        };
        self.prepare_quit().await?;
        let state = self.app.state::<AppState>();
        let _ = tokio::time::timeout(Duration::from_secs(2), state.sync.push_before_exit()).await;
        if self.server_url()? != server {
            return Err(AppError::Invalid("更新服务地址已变更，请重新检查".into()));
        }
        // 辅助进程确认启动后再等待旧 PID 退出。启动失败时仍保留单实例锁。
        let log_dir = self.log_dir.clone();
        tauri::async_runtime::spawn_blocking(move || installer::launch(&package, &log_dir))
            .await
            .map_err(join_error)??;
        state
            .instance_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.app.exit(0);
        Ok(())
    }

    async fn prepare_quit(&self) -> Result<(), AppError> {
        let mut labels: HashSet<_> = self
            .app
            .webview_windows()
            .into_keys()
            .filter(|label| {
                label.starts_with(crate::windows::sticky::STICKY_NOTE_ITEM_PREFIX)
                    || label.starts_with(crate::windows::family_sticky::LABEL_PREFIX)
            })
            .collect();
        if labels.is_empty() {
            return Ok(());
        }
        let (reply, mut receiver) = mpsc::unbounded_channel();
        let id = Uuid::new_v4().to_string();
        *self.quit_request.lock().unwrap_or_else(|e| e.into_inner()) = Some(QuitRequest {
            id: id.clone(),
            reply,
        });
        let result = async {
            for label in &labels {
                self.app
                    .emit_to(
                        EventTarget::webview_window(label),
                        "updater-prepare-quit",
                        &id,
                    )
                    .map_err(|err| AppError::System(err.to_string()))?;
            }
            let saved = tokio::time::timeout(Duration::from_secs(4), async {
                while let Some((label, saved)) = receiver.recv().await {
                    if labels.remove(&label) && !saved {
                        return false;
                    }
                    if labels.is_empty() {
                        return true;
                    }
                }
                false
            })
            .await
            .unwrap_or(false);
            if !saved {
                return Err(AppError::System(
                    "部分便签未确认保存，请保存后重试更新".into(),
                ));
            }
            Ok(())
        }
        .await;
        self.quit_request
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        result
    }

    pub fn acknowledge_quit(&self, label: &str, id: &str, saved: bool) {
        if let Some(request) = self
            .quit_request
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if request.id == id {
                let _ = request.reply.send((label.to_string(), saved));
            }
        }
    }
}

fn version_is_revoked(previous: &ReleaseInfo, latest: &ReleaseInfo) -> bool {
    use task_reminder_core::version::{compare_versions, parse_version};
    match (
        parse_version(&previous.version),
        parse_version(&latest.version),
    ) {
        (Ok(previous_version), Ok(latest_version)) => {
            !compare_versions(&previous_version, &latest_version).is_lt()
        }
        _ => true,
    }
}

fn join_error(err: tauri::Error) -> AppError {
    AppError::System(format!("更新后台任务失败: {err}"))
}

#[cfg(test)]
mod tests;
