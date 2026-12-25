//! 本地接口的正式后端：直接调用界面使用的 Tauri 命令，提醒调度、便签窗口、待推送队列等副作用
//! 与界面操作完全一致；写入后再通知主窗口、便签集合与托盘刷新。

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager};

use super::family::{FamilyRemote, FamilyTools, FamilyView};
use super::inventory::{InventoryTools, Remote, RemoteStatus, Reply};
use super::reading::{ReadingRemote, ReadingTools};
use super::tools::{Backend, ToolError, ToolResult};
use crate::commands::{recurring, tasks, trash};
use crate::models::{RecurringTask, Task};
use crate::state::AppState;
use crate::tray;
use crate::windows::sticky::sticky_note_item_label;
use task_reminder_core::inventory::{
    INVENTORY_FEATURE_PURCHASE, INVENTORY_FEATURE_PURCHASE_FAMILY,
};

pub struct TauriBackend {
    app: AppHandle,
    inventory: InventoryTools,
    reading: ReadingTools,
    family: FamilyTools,
}

impl TauriBackend {
    pub fn new(app: AppHandle) -> Self {
        Self {
            inventory: InventoryTools::new(Box::new(TauriRemote {
                app: app.clone(),
                health: Mutex::new(None),
            })),
            reading: ReadingTools::new(Box::new(TauriReadingRemote {
                app: app.clone(),
                health: Mutex::new(None),
            })),
            family: FamilyTools::new(Box::new(TauriFamilyRemote(app.clone()))),
            app,
        }
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state::<AppState>()
    }
}

fn internal(err: crate::errors::AppError) -> ToolError {
    ToolError::Internal(err.to_string())
}

fn payload<T: serde::de::DeserializeOwned>(value: Value) -> ToolResult<T> {
    serde_json::from_value(value).map_err(|err| ToolError::Invalid(format!("参数无效：{}", err)))
}

impl Backend for TauriBackend {
    fn tasks(&self) -> ToolResult<Vec<Task>> {
        let db = &self.state().db;
        let mut all = db.list_active_tasks().map_err(internal)?;
        all.extend(db.list_completed_tasks().map_err(internal)?);
        Ok(all)
    }

    fn task(&self, id: &str) -> ToolResult<Option<Task>> {
        self.state().db.get_task(id).map_err(internal)
    }

    fn recurring(&self) -> ToolResult<Vec<RecurringTask>> {
        self.state().db.list_recurring_tasks().map_err(internal)
    }

    fn recurring_task(&self, id: &str) -> ToolResult<Option<RecurringTask>> {
        self.state().db.get_recurring_task(id).map_err(internal)
    }

    fn create_task(&self, value: Value) -> ToolResult<Task> {
        Ok(tasks::create_task(self.state(), payload(value)?)?)
    }

    fn update_task(&self, value: Value) -> ToolResult<()> {
        Ok(tasks::update_task(
            self.app.clone(),
            self.state(),
            payload(value)?,
        )?)
    }

    fn set_urgent(&self, id: &str, urgent: bool) -> ToolResult<()> {
        tasks::set_task_urgent(self.app.clone(), self.state(), id.to_string(), urgent)?;
        Ok(())
    }

    fn set_note(&self, id: &str, is_note: bool) -> ToolResult<()> {
        tasks::set_task_note_via_app(&self.app, self.state().inner(), id, is_note)
            .map_err(internal)?;
        Ok(())
    }

    fn complete_task(&self, id: &str) -> ToolResult<()> {
        Ok(tasks::complete_task(
            self.app.clone(),
            self.state(),
            id.to_string(),
        )?)
    }

    fn reopen_task(&self, id: &str) -> ToolResult<()> {
        Ok(tasks::uncomplete_task(self.state(), id.to_string())?)
    }

    fn delete_task(&self, id: &str) -> ToolResult<()> {
        Ok(tasks::delete_task(
            self.app.clone(),
            self.state(),
            id.to_string(),
        )?)
    }

    fn restore_task(&self, id: &str) -> ToolResult<()> {
        Ok(trash::restore_task(self.state(), id.to_string())?)
    }

    fn create_recurring(&self, value: Value) -> ToolResult<RecurringTask> {
        Ok(recurring::create_recurring_task(
            self.app.clone(),
            self.state(),
            payload(value)?,
        )?)
    }

    fn update_recurring(&self, task: RecurringTask) -> ToolResult<()> {
        Ok(recurring::update_recurring_task(self.state(), task)?)
    }

    fn pause_recurring(&self, id: &str) -> ToolResult<()> {
        Ok(recurring::pause_recurring_task(
            self.state(),
            id.to_string(),
        )?)
    }

    fn resume_recurring(&self, id: &str) -> ToolResult<()> {
        Ok(recurring::resume_recurring_task(
            self.state(),
            id.to_string(),
        )?)
    }

    fn delete_recurring(&self, id: &str) -> ToolResult<()> {
        Ok(recurring::delete_recurring_task(
            self.state(),
            id.to_string(),
        )?)
    }

    fn busy(&self) -> bool {
        self.state().sync.is_merging()
    }

    fn sticky_open(&self, id: &str) -> bool {
        self.app
            .get_webview_window(&sticky_note_item_label(id))
            .and_then(|window| window.is_visible().ok())
            .unwrap_or(false)
    }

    fn changed(&self) {
        let _ = self.app.emit("data-updated", ());
        tray::request_refresh(&self.app);
    }

    fn inventory(&self) -> Option<&InventoryTools> {
        Some(&self.inventory)
    }

    fn reading(&self) -> Option<&ReadingTools> {
        Some(&self.reading)
    }

    fn family(&self) -> Option<&FamilyTools> {
        Some(&self.family)
    }
}

/// 在工具的阻塞线程（`spawn_blocking`）里等待异步请求完成。
fn wait<F: std::future::Future>(future: F) -> F::Output {
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => handle.block_on(future),
        Err(_) => tauri::async_runtime::block_on(future),
    }
}

/// 一次收纳请求最长等多久（工具在阻塞线程里等待）。
const INVENTORY_TIMEOUT: Duration = Duration::from_secs(20);
/// 一张照片（已压缩到约 200 KB）上传最长等多久。
const PHOTO_TIMEOUT: Duration = Duration::from_secs(90);
/// 服务端是否支持收纳的检查结果缓存多久。
const HEALTH_TTL: Duration = Duration::from_secs(5 * 60);

/// 服务端支持的物品管理能力。
#[derive(Clone, Copy)]
struct InventorySupport {
    core: bool,
    purchase: bool,
    purchase_family: bool,
}

/// 物品管理工具访问云端的方式：与界面同一条通道（`CloudSyncService::inventory_api`），
/// 带 `X-Client-Source: local-api`（v3.2.10）。
struct TauriRemote {
    app: AppHandle,
    /// (账号, 能力, 检查时间)
    health: Mutex<Option<(String, InventorySupport, Instant)>>,
}

impl Remote for TauriRemote {
    fn status(&self) -> RemoteStatus {
        let state = self.app.state::<AppState>();
        let Ok(settings) = state.db.load_settings() else {
            return RemoteStatus::default();
        };
        let cloud = settings.app_mode == crate::kinds::AppMode::Cloud
            && !settings.cloud_user_id.trim().is_empty();
        if !cloud {
            return RemoteStatus::default();
        }
        let user_id = settings.cloud_user_id.clone();
        let cached = self
            .health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .filter(|(user, _, at)| *user == user_id && at.elapsed() < HEALTH_TTL);
        let support = match cached {
            Some((_, support, _)) => support,
            None => {
                let sync = state.sync.clone();
                let result = wait(async move {
                    tokio::time::timeout(INVENTORY_TIMEOUT, sync.inventory_status()).await
                });
                match result {
                    Ok(Ok(status)) if status.online => {
                        let has = |feature: &str| status.features.iter().any(|f| f == feature);
                        let support = InventorySupport {
                            core: status.supported,
                            purchase: has(INVENTORY_FEATURE_PURCHASE),
                            purchase_family: has(INVENTORY_FEATURE_PURCHASE_FAMILY),
                        };
                        *self.health.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((user_id.clone(), support, Instant::now()));
                        support
                    }
                    // 连不上时先按支持处理，由后续请求报“离线”并用镜像回答。
                    _ => InventorySupport {
                        core: true,
                        purchase: true,
                        purchase_family: true,
                    },
                }
            }
        };
        RemoteStatus {
            cloud,
            supported: support.core,
            purchase: support.purchase,
            purchase_family: support.purchase_family,
            user_id,
        }
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Reply, String> {
        let sync = self.app.state::<AppState>().sync.clone();
        let (method, path) = (method.to_string(), path.to_string());
        let result = wait(async move {
            tokio::time::timeout(
                INVENTORY_TIMEOUT,
                sync.inventory_api_from(&method, &path, body, Some("local-api")),
            )
            .await
        });
        match result {
            Ok(Ok(response)) => Ok(Reply {
                status: response.status,
                body: response.body,
            }),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("请求超时".to_string()),
        }
    }

    fn upload_photo(&self, bytes: Vec<u8>) -> Result<String, String> {
        let sync = self.app.state::<AppState>().sync.clone();
        let result = wait(async move {
            tokio::time::timeout(PHOTO_TIMEOUT, sync.inventory_upload_photo(bytes)).await
        });
        match result {
            Ok(Ok(file)) => Ok(file.sha256),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("上传超时".to_string()),
        }
    }

    fn changed(&self, space_id: &str, seq: i64) {
        let _ = self.app.emit(
            "inventory-changed",
            json!({ "spaceId": space_id, "seq": seq, "kind": "data" }),
        );
    }
}

/// 当前云端账号（云端模式且已登录时）。
fn cloud_user(app: &AppHandle) -> Option<String> {
    let settings = app.state::<AppState>().db.load_settings().ok()?;
    (settings.app_mode == crate::kinds::AppMode::Cloud && !settings.cloud_user_id.trim().is_empty())
        .then_some(settings.cloud_user_id)
}

/// 阅读成长工具访问云端的方式（v3.2.15）：与界面同一条通道（`CloudSyncService::reading_api`），
/// 带 `X-Client-Source: local-api`。
struct TauriReadingRemote {
    app: AppHandle,
    /// (账号, 服务端是否支持, 检查时间)
    health: Mutex<Option<(String, bool, Instant)>>,
}

impl ReadingRemote for TauriReadingRemote {
    fn status(&self) -> RemoteStatus {
        let Some(user_id) = cloud_user(&self.app) else {
            return RemoteStatus::default();
        };
        let cached = self
            .health
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .filter(|(user, _, at)| *user == user_id && at.elapsed() < HEALTH_TTL);
        let supported = match cached {
            Some((_, supported, _)) => supported,
            None => {
                let sync = self.app.state::<AppState>().sync.clone();
                let result = wait(async move {
                    tokio::time::timeout(INVENTORY_TIMEOUT, sync.reading_status()).await
                });
                match result {
                    Ok(Ok(status)) if status.online => {
                        *self.health.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some((user_id.clone(), status.supported, Instant::now()));
                        status.supported
                    }
                    // 连不上时先按支持处理，由后续请求报“离线”并用镜像回答。
                    _ => true,
                }
            }
        };
        RemoteStatus {
            cloud: true,
            supported,
            // 阅读不用这一项。
            purchase: false,
            purchase_family: false,
            user_id,
        }
    }

    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Reply, String> {
        let sync = self.app.state::<AppState>().sync.clone();
        let (method, path) = (method.to_string(), path.to_string());
        let result = wait(async move {
            tokio::time::timeout(
                INVENTORY_TIMEOUT,
                sync.reading_api_from(&method, &path, body, Some("local-api")),
            )
            .await
        });
        match result {
            Ok(Ok(response)) => Ok(Reply {
                status: response.status,
                body: response.body,
            }),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("请求超时".to_string()),
        }
    }

    fn changed(&self, reader_id: &str, version: i64) {
        let _ = self.app.emit(
            "reading-changed",
            json!({ "readerId": reader_id, "version": version, "kind": "data" }),
        );
    }
}

/// 家庭日历工具的数据与请求（v3.2.27）：直接用桌面端镜像与界面的同一个写请求，
/// 写入后镜像、界面与提醒由 `FamilyService` 更新。
struct TauriFamilyRemote(AppHandle);

impl FamilyRemote for TauriFamilyRemote {
    fn view(&self) -> FamilyView {
        let family = &self.0.state::<AppState>().family;
        let status = family.status();
        FamilyView {
            cloud: status.cloud,
            supported: status.supported,
            online: status.online,
            user_id: status.user_id,
            boards: family.boards(),
        }
    }

    fn request(&self, method: &str, path: &str, body: Value) -> Result<Reply, String> {
        let family = self.0.state::<AppState>().family.clone();
        let (method, path) = (method.to_string(), path.to_string());
        let result = wait(async move {
            tokio::time::timeout(
                INVENTORY_TIMEOUT,
                family.api_from(&method, &path, Some(body), Some("local-api")),
            )
            .await
        });
        match result {
            Ok(Ok(response)) => Ok(Reply {
                status: response.status,
                body: response.body,
            }),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("请求超时".to_string()),
        }
    }
}
