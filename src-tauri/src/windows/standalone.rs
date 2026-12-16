//! 独立聊天与工作台窗口。只加载内置入口，每个应用复用一个窗口。
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::chat_alert::CHAT_OPEN_EVENT;
use crate::commands::ApiResult;

pub const CHAT_LABEL: &str = "chat";

pub fn focus_chat(app: &AppHandle, target: Option<&str>) -> bool {
    let Some(window) = app.get_webview_window(CHAT_LABEL) else {
        return false;
    };
    if window.show().is_err() {
        return false;
    }
    let _ = window.unminimize();
    let _ = window.set_focus();
    if let Some(id) = target {
        let _ = app.emit_to(CHAT_LABEL, CHAT_OPEN_EVENT, id);
    }
    true
}

#[tauri::command]
pub async fn open_standalone(
    app: AppHandle,
    app_key: Option<String>,
    conversation_id: Option<String>,
) -> ApiResult<()> {
    let (label, title, width, height) = match app_key {
        Some(key) => {
            let item =
                task_reminder_core::workbench::find_builtin_app(&key).ok_or("未知工作台应用")?;
            let width = match key.as_str() {
                "inventory" => 1120.0,
                "reading" | "drive" => 1040.0,
                _ => 780.0,
            };
            (format!("workbench-{key}"), item.name, width, 680.0)
        }
        None => {
            if focus_chat(&app, conversation_id.as_deref()) {
                return Ok(());
            }
            (CHAT_LABEL.to_string(), "聊天", 860.0, 640.0)
        }
    };
    let window = if let Some(window) = app.get_webview_window(&label) {
        window
    } else {
        let initial = serde_json::to_string(&conversation_id).map_err(|e| e.to_string())?;
        WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("standalone.html".into()))
            .title(title)
            .visible(false)
            .inner_size(width, height)
            .min_inner_size(480.0, 420.0)
            .initialization_script(format!("window.__CHAT_TARGET__={initial};"))
            .build()
            .map_err(|e| e.to_string())?
    };
    super::set_taskbar_icon(&window);
    window.show().map_err(|e| e.to_string())?;
    let _ = window.unminimize();
    window.set_focus().map_err(|e| e.to_string())
}
