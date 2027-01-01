//! 窗口管理与窗口事件。

pub mod family_sticky;
pub mod main_window;
pub mod placement;
pub mod standalone;
pub mod sticky;
pub mod todo_sticky;

use tauri::{Window, WindowEvent};

/// 隐藏主窗口或独立窗口。Mac 上全屏的窗口先退出全屏，并按剩下的窗口收起程序坞图标（v3.2.31）。
pub fn hide(window: &Window) {
    #[cfg(target_os = "macos")]
    crate::macos_app::hide(window);
    #[cfg(not(target_os = "macos"))]
    let _ = window.hide();
}

/// 主窗口关闭时隐藏到托盘；便签窗口的事件交给 `sticky`、待办清单便签交给 `todo_sticky` 处理。
pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    // 聊天窗口关闭时保留草稿与正在进行的上传。
    if matches!(window.label(), "main" | standalone::CHAT_LABEL) {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            hide(window);
        }
    }
    #[cfg(target_os = "macos")]
    if matches!(event, WindowEvent::Focused(_) | WindowEvent::Destroyed) {
        crate::macos_app::refresh(tauri::Manager::app_handle(window));
    }
    if standalone::is_standalone(window.label()) {
        standalone::handle_window_event(window, event);
    }
    if window.label().starts_with(crate::screenshot::LABEL_PREFIX)
        && matches!(event, WindowEvent::CloseRequested { .. })
    {
        crate::screenshot::handle_close_requested(tauri::Manager::app_handle(window));
    }
    if window.label() == crate::call::CALL_LABEL
        && matches!(event, WindowEvent::CloseRequested { .. })
    {
        crate::call::handle_close_requested(tauri::Manager::app_handle(window));
    }
    if window.label().starts_with(sticky::STICKY_NOTE_ITEM_PREFIX) {
        sticky::handle_window_event(window, event);
    }
    if window.label().starts_with(family_sticky::LABEL_PREFIX) {
        family_sticky::handle_window_event(window, event);
    }
    if window.label() == todo_sticky::TODO_STICKY_LABEL {
        todo_sticky::handle_window_event(window, event);
    }
}

/// Tao 的窗口图标只设置 ICON_SMALL。任务栏和 Alt+Tab 还会单独查询 ICON_BIG。
#[cfg(windows)]
pub fn set_taskbar_icon(window: &tauri::WebviewWindow) {
    use tauri::utils::platform::WINDOWS_APP_ICON_RESOURCE_ID;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        LoadImageW, SendMessageW, ICON_BIG, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, WM_SETICON,
    };

    let Ok(hwnd) = window.hwnd() else { return };
    // MAKEINTRESOURCEW：从当前 exe 取 Tauri 打包的多尺寸 ICO。LR_SHARED 由系统管理句柄。
    unsafe {
        let icon = GetModuleHandleW(None).and_then(|module| {
            LoadImageW(
                HINSTANCE(module.0),
                PCWSTR(WINDOWS_APP_ICON_RESOURCE_ID as *const u16),
                IMAGE_ICON,
                0,
                0,
                LR_DEFAULTSIZE | LR_SHARED,
            )
        });
        match icon {
            Ok(handle) => {
                SendMessageW(
                    HWND(hwnd.0 as isize),
                    WM_SETICON,
                    WPARAM(ICON_BIG as usize),
                    LPARAM(handle.0),
                );
            }
            Err(err) => eprintln!("[window] 加载任务栏图标失败：{err}"),
        }
    }
}

#[cfg(not(windows))]
pub fn set_taskbar_icon(_window: &tauri::WebviewWindow) {}
