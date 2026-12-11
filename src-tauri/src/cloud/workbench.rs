//! 工作台（v3.2.8）：拉取子应用目录、读写常用应用，并转发 SSE `workbench` 事件。
//!
//! 本地模式与不支持工作台的旧服务端返回内置清单（`WorkbenchCatalog::builtin`），常用只存本机。
//! 缓存与离线时的待推送都在前端（按账号区分），这里只负责请求。

use reqwest::Method;
use serde::Serialize;
use task_reminder_core::workbench::{
    WorkbenchCatalog, WorkbenchEventPayload, WorkbenchPrefs, WorkbenchPrefsUpdate,
    WORKBENCH_FEATURE_CATALOG, WORKBENCH_FEATURE_PREFS,
};
use tauri::Emitter;

use super::CloudSyncService;
use crate::errors::AppError;
use crate::kinds::AppMode;

/// 前端收到后重新拉取目录（载荷为 [`WorkbenchEventPayload`]）。
pub const WORKBENCH_CHANGED_EVENT: &str = "workbench-changed";

/// 目录来源：`server` 为服务端下发，`builtin` 为内置清单（本地模式或旧服务端）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchCatalogResult {
    pub source: &'static str,
    /// 账号是否可以把常用保存到服务端。
    pub prefs_supported: bool,
    pub catalog: WorkbenchCatalog,
}

impl CloudSyncService {
    fn workbench_cloud_session(&self) -> Result<bool, AppError> {
        let settings = self.db.load_settings()?;
        Ok(settings.app_mode == AppMode::Cloud && !settings.cloud_user_id.trim().is_empty())
    }

    /// 工作台目录：云端模式且服务端声明 `workbench.catalog` 时从服务端取，否则为内置清单。
    /// 云端模式下连不上服务端时返回错误，由前端改用缓存。
    pub async fn workbench_catalog(&self) -> Result<WorkbenchCatalogResult, AppError> {
        if !self.workbench_cloud_session()? {
            return Ok(builtin(false));
        }
        let base = self.server_base_url()?;
        let health = self.test_connection(&base).await?;
        let has = |feature: &str| health.workbench_features.iter().any(|f| f == feature);
        let prefs_supported = has(WORKBENCH_FEATURE_PREFS);
        if !has(WORKBENCH_FEATURE_CATALOG) {
            return Ok(builtin(prefs_supported));
        }
        let catalog: WorkbenchCatalog = self
            .authed_json(Method::GET, "/api/v1/workbench/catalog", None::<&()>)
            .await?;
        Ok(WorkbenchCatalogResult {
            source: "server",
            prefs_supported,
            catalog,
        })
    }

    pub async fn workbench_get_prefs(&self) -> Result<WorkbenchPrefs, AppError> {
        self.ensure_workbench_prefs()?;
        self.authed_json(Method::GET, "/api/v1/workbench/prefs", None::<&()>)
            .await
    }

    pub async fn workbench_save_prefs(
        &self,
        favorites: Vec<String>,
    ) -> Result<WorkbenchPrefs, AppError> {
        self.ensure_workbench_prefs()?;
        self.authed_json(
            Method::PUT,
            "/api/v1/workbench/prefs",
            Some(&WorkbenchPrefsUpdate { favorites }),
        )
        .await
    }

    fn ensure_workbench_prefs(&self) -> Result<(), AppError> {
        if self.workbench_cloud_session()? {
            Ok(())
        } else {
            Err(AppError::Invalid(
                "常用应用仅在云端模式并登录后保存到服务端".to_string(),
            ))
        }
    }

    /// SSE `event: workbench`（后台改了目录）或重新连上时通知前端刷新；`data` 为空时只表示需要刷新。
    pub(super) fn dispatch_workbench_event(&self, data: &str) {
        let payload = serde_json::from_str::<WorkbenchEventPayload>(data).ok();
        let _ = self.app.emit(WORKBENCH_CHANGED_EVENT, payload);
    }
}

fn builtin(prefs_supported: bool) -> WorkbenchCatalogResult {
    WorkbenchCatalogResult {
        source: "builtin",
        prefs_supported,
        catalog: WorkbenchCatalog::builtin(),
    }
}
