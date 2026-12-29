//! Mac 提醒弹窗：转成不激活的面板，显示在全屏应用上，且不抢走键盘焦点。
//! Windows 不编译本模块。

#[cfg(target_os = "macos")]
mod imp {
    use std::sync::mpsc;
    use std::time::Duration;

    use objc2::runtime::AnyObject;
    use objc2::{define_class, msg_send, ClassType, MainThreadOnly};
    use objc2_app_kit::{
        NSPanel, NSStatusWindowLevel, NSWindowCollectionBehavior, NSWindowStyleMask,
    };
    use objc2_foundation::MainThreadMarker;
    use tauri::WebviewWindow;

    define_class!(
        #[unsafe(super(NSPanel))]
        #[thread_kind = MainThreadOnly]
        #[name = "TaskReminderNotificationPanel"]
        struct NotificationPanel;

        impl NotificationPanel {
            #[unsafe(method(canBecomeMainWindow))]
            fn can_become_main_window(&self) -> bool {
                false
            }
        }
    );

    /// 创建窗口后调用一次。失败时保留普通窗口，提醒仍会显示在普通桌面上。
    pub fn install(window: &WebviewWindow) {
        on_main(window, |window| {
            if let Err(err) = convert(window) {
                eprintln!("[notification] 无法把提醒窗口设为面板: {err}");
            }
        });
    }

    /// 显示之后调用：提到前面，但不激活应用、不抢焦点。
    pub fn present(window: &WebviewWindow) {
        on_main(window, |window| {
            let Ok(ptr) = window.ns_window() else {
                return;
            };
            if ptr.is_null() {
                return;
            }
            unsafe {
                let panel = &*(ptr as *const NSPanel);
                panel.setHidesOnDeactivate(false);
                panel.setLevel(NSStatusWindowLevel);
                panel.orderFrontRegardless();
            }
        });
    }

    fn convert(window: &WebviewWindow) -> Result<(), String> {
        let ptr = window.ns_window().map_err(|err| err.to_string())?;
        if ptr.is_null() {
            return Err("窗口句柄为空".into());
        }
        let _mtm = MainThreadMarker::new().ok_or("不在主线程")?;
        unsafe {
            let object = ptr as *mut AnyObject;
            objc2::ffi::object_setClass(object, NotificationPanel::class());
            let panel = &*(ptr as *const NSPanel);
            let mask = panel.styleMask() | NSWindowStyleMask::NonactivatingPanel;
            panel.setStyleMask(mask);
            // 类转换不会走 NSPanel 初始化，需要单独告诉系统不要因为这块面板激活应用。
            let prevents: bool =
                msg_send![panel, respondsToSelector: objc2::sel!(_setPreventsActivation:)];
            if prevents {
                let _: () = msg_send![panel, _setPreventsActivation: true];
            }
            panel.setFloatingPanel(true);
            panel.setBecomesKeyOnlyIfNeeded(true);
            panel.setHidesOnDeactivate(false);
            panel.setLevel(NSStatusWindowLevel);
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
        }
        Ok(())
    }

    fn on_main(window: &WebviewWindow, f: impl FnOnce(&WebviewWindow) + Send + 'static) {
        if MainThreadMarker::new().is_some() {
            f(window);
            return;
        }
        let owned = window.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        if window
            .run_on_main_thread(move || {
                f(&owned);
                let _ = tx.send(());
            })
            .is_err()
        {
            return;
        }
        let _ = rx.recv_timeout(Duration::from_secs(2));
    }
}

#[cfg(target_os = "macos")]
pub use imp::{install, present};

#[cfg(not(target_os = "macos"))]
pub fn install(_window: &tauri::WebviewWindow) {}

#[cfg(not(target_os = "macos"))]
pub fn present(_window: &tauri::WebviewWindow) {}
