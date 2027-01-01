//! Mac 应用形态（v3.2.31）：关闭主窗口后只留菜单栏图标，程序照常运行。只在 Mac 上编译。
//!
//! - 主窗口、独立聊天与工作台窗口（下称“文档窗口”）都关掉后，程序坞图标与应用切换器里的条目一起
//!   消失；再打开任何一个时恢复。便签、提醒弹窗不算文档窗口，照常显示。
//! - 全屏的窗口要先退出全屏再隐藏，否则会留下一块黑屏。
//! - 没有可见窗口的应用会被系统“小睡”（App Nap），计时器可能推迟，这里声明不参与。

use std::collections::HashSet;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2_app_kit::{
    NSApplication, NSApplicationActivationOptions, NSRunningApplication,
    NSWindowDidExitFullScreenNotification,
};
use objc2_foundation::{
    MainThreadMarker, NSActivityOptions, NSNotification, NSNotificationCenter, NSProcessInfo,
    NSString,
};
use tauri::{ActivationPolicy, App, AppHandle, Manager, Window};

use crate::windows::{main_window::MAIN_LABEL, standalone, sticky};

/// 窗口隐藏后等多久再判断：从主窗口切到另一个窗口时不闪一下程序坞图标。
const SETTLE: Duration = Duration::from_millis(400);
/// 系统切换程序坞图标是异步的，显示后太快又隐藏会留下多余的图标。
const MIN_SHOWN: Duration = Duration::from_secs(1);
/// 换菜单时先让出激活状态，等这么久再激活回来。
const REACTIVATE_DELAY: Duration = Duration::from_millis(120);
/// 开机自启后等多久再让窗口可见。
const UNHIDE_DELAY: Duration = Duration::from_millis(500);

struct Dock {
    visible: bool,
    shown_at: Option<Instant>,
}

fn dock() -> MutexGuard<'static, Dock> {
    static DOCK: OnceLock<Mutex<Dock>> = OnceLock::new();
    DOCK.get_or_init(|| {
        Mutex::new(Dock {
            visible: true,
            shown_at: None,
        })
    })
    .lock()
    .unwrap_or_else(|e| e.into_inner())
}

/// 需要程序坞图标的窗口。
fn is_document(label: &str) -> bool {
    label == MAIN_LABEL || standalone::is_standalone(label)
}

/// 进入事件循环前调用：开机自启时不显示程序坞图标。
///
/// 事件循环启动时会把应用切到最前面；先设为不可激活，避免开机后抢走正在使用的应用的焦点，
/// 启动完成后由 [`init`] 改成菜单栏应用。
pub fn prepare(mut app: App) -> App {
    if crate::autostart::launched_from_autostart() {
        dock().visible = false;
        app.set_activation_policy(ActivationPolicy::Prohibited);
    }
    app
}

/// 启动完成后调用一次。
pub fn init(app: &AppHandle) {
    if !dock().visible {
        let _ = app.set_activation_policy(ActivationPolicy::Accessory);
        // 以不可激活方式启动的应用处于隐藏状态，不取消的话恢复的便签看不见；
        // 系统切换应用类型是异步的，立即取消不起作用。
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(UNHIDE_DELAY);
            let _ = app.run_on_main_thread(|| {
                if let Some(mtm) = MainThreadMarker::new() {
                    NSApplication::sharedApplication(mtm).unhideWithoutActivation();
                }
            });
        });
    }
    prevent_app_nap();
    watch_fullscreen_exit(app);
}

/// 声明需要按时执行，避免关掉窗口后被系统推迟计时器。不阻止电脑睡眠。
fn prevent_app_nap() {
    let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
        NSActivityOptions::UserInitiatedAllowingIdleSystemSleep,
        &NSString::from_str("按时弹出提醒"),
    );
    // 整个运行期间有效，不结束。
    std::mem::forget(activity);
}

/// 显示文档窗口之前调用：恢复程序坞图标。
pub fn show_in_dock(app: &AppHandle) {
    let mut dock = dock();
    if dock.visible {
        return;
    }
    dock.visible = true;
    dock.shown_at = Some(Instant::now());
    drop(dock);
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let active = MainThreadMarker::new()
            .is_some_and(|mtm| NSApplication::sharedApplication(mtm).isActive());
        let _ = handle.set_activation_policy(ActivationPolicy::Regular);
        if active {
            take_menu_bar(&handle);
        }
    });
}

/// 已经激活的菜单栏应用（如正在编辑便签）改回普通应用时，屏幕顶部仍是上一个应用的菜单。
/// 系统只在重新激活时换菜单，所以先激活程序坞进程，再激活回来。
fn take_menu_bar(app: &AppHandle) {
    let dock = NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.dock",
    ));
    for process in dock.iter() {
        process.activateWithOptions(NSApplicationActivationOptions::empty());
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(REACTIVATE_DELAY);
        let _ = app.run_on_main_thread(|| {
            if let Some(mtm) = MainThreadMarker::new() {
                #[allow(deprecated)]
                NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
            }
        });
    });
}

/// 文档窗口显示、隐藏或关闭后调用：稍后按仍在显示的窗口决定是否保留程序坞图标。
pub fn refresh(app: &AppHandle) {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(SETTLE);
        let wait = dock()
            .shown_at
            .map_or(Duration::ZERO, |at| MIN_SHOWN.saturating_sub(at.elapsed()));
        std::thread::sleep(wait);
        // 期间又有变化，由新的那次判断。
        if SEQ.load(Ordering::SeqCst) != seq {
            return;
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || apply(&handle));
    });
}

fn apply(app: &AppHandle) {
    // `⌘H` 隐藏的应用仍留在程序坞。
    if MainThreadMarker::new().is_none_or(|mtm| NSApplication::sharedApplication(mtm).isHidden()) {
        return;
    }
    let wanted = app.webview_windows().iter().any(|(label, window)| {
        is_document(label)
            && (window.is_visible().unwrap_or(false) || window.is_minimized().unwrap_or(false))
    });
    if wanted {
        show_in_dock(app);
        return;
    }
    let mut dock = dock();
    if dock.visible {
        dock.visible = false;
        drop(dock);
        let _ = app.set_activation_policy(ActivationPolicy::Accessory);
    }
}

/// 等退出全屏动画结束后要隐藏的窗口。
fn hide_after_fullscreen() -> MutexGuard<'static, HashSet<String>> {
    static PENDING: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    PENDING
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// 隐藏窗口；全屏时先退出全屏，等动画结束（[`watch_fullscreen_exit`]）再隐藏。
pub fn hide(window: &Window) {
    if window.is_fullscreen().unwrap_or(false) {
        hide_after_fullscreen().insert(window.label().to_string());
        if window.set_fullscreen(false).is_ok() {
            return;
        }
        hide_after_fullscreen().remove(window.label());
    }
    let _ = window.hide();
    refresh(window.app_handle());
}

/// 窗口退出全屏的动画结束后，隐藏之前要求关闭的窗口。
/// 动画没结束就隐藏不起作用，窗口会随动画重新出现。
fn watch_fullscreen_exit(app: &AppHandle) {
    let app = app.clone();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let labels: Vec<String> = hide_after_fullscreen().drain().collect();
        for label in labels {
            let handle = app.clone();
            // 等窗口自己的处理先完成。
            tauri::async_runtime::spawn(async move {
                if let Some(window) = handle.get_webview_window(&label) {
                    let _ = window.hide();
                }
                refresh(&handle);
            });
        }
    });
    let observer = unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(NSWindowDidExitFullScreenNotification),
            None,
            None,
            &block,
        )
    };
    // 整个运行期间有效，不移除。
    std::mem::forget(observer);
}

#[derive(Debug, PartialEq, Eq)]
enum CloseAction {
    /// 走窗口自己的关闭流程（隐藏、记为已关闭等）。
    Close,
    Hide,
    Ignore,
}

fn close_action(label: &str) -> CloseAction {
    if is_document(label)
        || sticky::is_sticky_window_label(label)
        || label == crate::call::CALL_LABEL
    {
        CloseAction::Close
    } else if label == crate::quick_add::QUICK_ADD_LABEL {
        CloseAction::Hide
    } else {
        // 提醒弹窗要处理或忽略，不能用快捷键关掉。
        CloseAction::Ignore
    }
}

/// `⌘W`：关闭正在使用的那个窗口，而不是总关主窗口。
pub fn close_focused_window(app: &AppHandle) {
    let focused = app
        .webview_windows()
        .into_iter()
        .find(|(_, window)| window.is_focused().unwrap_or(false));
    let Some((label, window)) = focused else {
        return;
    };
    match close_action(&label) {
        CloseAction::Close => {
            let _ = window.close();
        }
        CloseAction::Hide => {
            let _ = window.hide();
        }
        CloseAction::Ignore => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_document_windows_need_the_dock_icon() {
        for label in ["main", "chat", "workbench-drive"] {
            assert!(is_document(label), "{label}");
        }
        for label in [
            "notification",
            "quick-add",
            "sticky-todo-list",
            "sticky-note-item-1",
            "sticky-family-1",
        ] {
            assert!(!is_document(label), "{label}");
        }
    }

    #[test]
    fn command_w_closes_the_window_in_use() {
        for label in [
            "main",
            "chat",
            "workbench-drive",
            "sticky-note-item-1",
            "sticky-todo-list",
            "sticky-family-1",
        ] {
            assert_eq!(close_action(label), CloseAction::Close, "{label}");
        }
        assert_eq!(close_action("quick-add"), CloseAction::Hide);
        assert_eq!(close_action("notification"), CloseAction::Ignore);
    }
}
