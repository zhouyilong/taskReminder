//! 本地接口的正式后端：直接调用界面使用的 Tauri 命令，提醒调度、便签窗口、待推送队列等副作用
//! 与界面操作完全一致；写入后再通知主窗口、便签集合与托盘刷新。

use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager};

use super::tools::{Backend, ToolError, ToolResult};
use crate::commands::{recurring, tasks, trash};
use crate::models::{RecurringTask, Task};
use crate::state::AppState;
use crate::tray;
use crate::windows::sticky::sticky_note_item_label;

pub struct TauriBackend {
    app: AppHandle,
}

impl TauriBackend {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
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
}
