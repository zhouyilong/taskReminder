//! 窗口管理与窗口事件。

pub mod main_window;
pub mod placement;
pub mod standalone;
pub mod sticky;
pub mod todo_sticky;

use tauri::{Window, WindowEvent};

/// 主窗口关闭时隐藏到托盘；便签窗口的事件交给 `sticky`、待办清单便签交给 `todo_sticky` 处理。
pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    // 聊天窗口关闭时保留草稿与正在进行的上传。
    if matches!(window.label(), "main" | standalone::CHAT_LABEL) {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window.hide();
        }
    }
    if window.label().starts_with(sticky::STICKY_NOTE_ITEM_PREFIX) {
        sticky::handle_window_event(window, event);
    }
    if window.label() == todo_sticky::TODO_STICKY_LABEL {
        todo_sticky::handle_window_event(window, event);
    }
}
