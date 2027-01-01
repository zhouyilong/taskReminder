//! 主窗口的显示（v3.2.12）。
//!
//! 曾出现“进程在、任务栏有图标，但主窗口不显示”的情况（重启后恢复）。托盘、快捷键、二次启动等
//! 所有打开主窗口的入口都走 [`show`]：
//! - 显示后恢复最小化（Windows 上再用系统接口确认一次），把落在屏幕外的窗口移回最近的工作区；
//! - 显示后给页面发一次心跳，几秒内没有回应（渲染进程卡死或崩溃）就重新加载页面；
//! - 每次处理写一行到 `<数据目录>/logs/window.log`，便于下次排查。

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter, LogicalPosition, Manager, WebviewWindowBuilder};

use super::placement::{self, Rect};
use super::sticky::{logical_rect, monitor_work_areas};
use crate::paths;

pub const MAIN_LABEL: &str = "main";
/// 发给主窗口页面的心跳事件，页面收到后调用 [`main_window_pong`]。
pub const PING_EVENT: &str = "main-window-ping";
/// 等页面回应心跳的时间。
const PONG_TIMEOUT: Duration = Duration::from_secs(5);

static PING_SEQ: AtomicU64 = AtomicU64::new(0);
static PONG_SEQ: AtomicU64 = AtomicU64::new(0);

fn title() -> &'static str {
    if paths::is_dev_mode() {
        "任务提醒 [开发]"
    } else {
        "任务提醒"
    }
}

/// 显示主窗口并置前；窗口不存在时重新创建。
pub fn show(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    crate::macos_app::show_in_dock(app);
    let Some(window) = app.get_webview_window(MAIN_LABEL) else {
        log(app, "主窗口不存在，重新创建");
        if let Ok(window) = create(app) {
            super::set_taskbar_icon(&window);
            let _ = window.show();
            let _ = window.set_focus();
        }
        return;
    };
    let before = describe(&window);
    if let Err(err) = window.show() {
        log(app, &format!("显示失败：{err}；{before}"));
    }
    restore_minimized(&window);
    let moved = bring_on_screen(&window);
    let _ = window.set_focus();
    if moved {
        log(app, &format!("窗口在屏幕外，已移回；之前 {before}"));
    }
    probe(app.clone());
}

/// Mac 沿用配置里的系统标题栏等设置。
#[cfg(target_os = "macos")]
fn create(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|config| config.label == MAIN_LABEL)
        .ok_or(tauri::Error::WindowNotFound)?;
    WebviewWindowBuilder::from_config(app, config)?
        .title(title())
        .build()
}

#[cfg(not(target_os = "macos"))]
fn create(app: &AppHandle) -> tauri::Result<tauri::WebviewWindow> {
    WebviewWindowBuilder::new(app, MAIN_LABEL, tauri::WebviewUrl::App("index.html".into()))
        .title(title())
        .inner_size(1000.0, 650.0)
        .min_inner_size(800.0, 600.0)
        .decorations(false)
        .transparent(false)
        .resizable(true)
        .visible(false)
        .build()
}

/// 最小化的窗口恢复原状。Windows 上 Tauri 记录的最小化状态可能与系统不一致，再按系统状态恢复一次。
fn restore_minimized(window: &tauri::WebviewWindow) {
    if window.is_minimized().unwrap_or(false) {
        let _ = window.unminimize();
    }
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindowAsync, SW_RESTORE};
        if let Ok(hwnd) = window.hwnd() {
            // Tauri 与本项目引用的 `windows` 版本不同，按原始句柄转换。
            let hwnd = HWND(hwnd.0 as isize);
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                }
            }
        }
    }
}

/// 窗口的标题栏不在任何工作区内（如拔掉了外接屏幕）时移回最近的屏幕。返回是否移动过。
fn bring_on_screen(window: &tauri::WebviewWindow) -> bool {
    // 最小化中的窗口坐标是系统占位值（-32000），不处理。
    if window.is_minimized().unwrap_or(false) {
        return false;
    }
    let scale = window.scale_factor().unwrap_or(1.0);
    let Some(rect) = logical_rect(window, scale) else {
        return false;
    };
    let areas = monitor_work_areas(window);
    let Some((x, y)) = placement::clamp_to_work_areas(rect, &areas) else {
        return false;
    };
    // 最大化的窗口要先还原才能移动，移好后再最大化到那块屏幕上。
    let maximized = window.is_maximized().unwrap_or(false);
    if maximized {
        let _ = window.unmaximize();
    }
    let _ = window.set_position(LogicalPosition::new(x, y));
    if let Some(area) = placement::area_of(&Rect::new(x, y, rect.width, rect.height), &areas) {
        if rect.width > area.width || rect.height > area.height {
            let _ = window.set_size(tauri::LogicalSize::new(
                rect.width.min(area.width),
                rect.height.min(area.height),
            ));
        }
    }
    if maximized {
        let _ = window.maximize();
    }
    true
}

/// 发一次心跳，超时没有回应时重新加载页面。
fn probe(app: AppHandle) {
    let seq = PING_SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    if app.emit_to(MAIN_LABEL, PING_EVENT, seq).is_err() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(PONG_TIMEOUT);
        // 期间又发了新的心跳，由新的那次判断。
        if PING_SEQ.load(Ordering::SeqCst) != seq || PONG_SEQ.load(Ordering::SeqCst) >= seq {
            return;
        }
        let Some(window) = app.get_webview_window(MAIN_LABEL) else {
            return;
        };
        log(
            &app,
            &format!(
                "页面 {} 秒内没有响应，重新加载；{}",
                PONG_TIMEOUT.as_secs(),
                describe(&window)
            ),
        );
        if let Err(err) = window.reload() {
            log(&app, &format!("重新加载失败：{err}"));
        }
    });
}

/// 页面在后台处理完一次“到主窗口查看”后显示主窗口（v3.2.27）。
#[tauri::command]
pub async fn show_main_window(app: AppHandle) {
    show(&app);
}

/// 页面请求隐藏自己所在的窗口（如聊天页按 Esc）；Mac 上用它代替前端的 `hide()`（v3.2.31）。
#[tauri::command]
pub async fn hide_window(window: tauri::Window) {
    super::hide(&window);
}

/// 主窗口页面回应心跳。
#[tauri::command]
pub fn main_window_pong(seq: u64) {
    PONG_SEQ.fetch_max(seq, Ordering::SeqCst);
}

/// 窗口当前状态的简述（写诊断日志用）。
fn describe(window: &tauri::WebviewWindow) -> String {
    let position = window
        .outer_position()
        .map(|p| format!("{},{}", p.x, p.y))
        .unwrap_or_else(|_| "?".into());
    let size = window
        .outer_size()
        .map(|s| format!("{}x{}", s.width, s.height))
        .unwrap_or_else(|_| "?".into());
    let monitors = window
        .available_monitors()
        .map(|list| {
            list.iter()
                .map(|m| {
                    let p = m.position();
                    let s = m.size();
                    format!("{},{} {}x{}", p.x, p.y, s.width, s.height)
                })
                .collect::<Vec<_>>()
                .join(" | ")
        })
        .unwrap_or_default();
    format!(
        "visible={} minimized={} maximized={} pos={position} size={size} monitors=[{monitors}]",
        window.is_visible().unwrap_or(false),
        window.is_minimized().unwrap_or(false),
        window.is_maximized().unwrap_or(false),
    )
}

fn log(app: &AppHandle, message: &str) {
    crate::diagnostics::append(app, "window.log", message);
}
