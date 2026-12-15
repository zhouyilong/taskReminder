//! 全局快捷键：快速添加、显示/隐藏全部便签、显示/隐藏主窗口（v3.2.6）、呼出聊天（v3.2.14）、截图（v3.2.16）。

use tauri::AppHandle;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::errors::AppError;
use crate::models::AppSettings;
use crate::quick_add;
use crate::tray;
use crate::windows::sticky;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    QuickAdd,
    StickyToggle,
    MainWindow,
    Chat,
    Screenshot,
}

impl Action {
    fn name(self) -> &'static str {
        match self {
            Self::QuickAdd => "快速添加",
            Self::StickyToggle => "显示/隐藏便签",
            Self::MainWindow => "显示/隐藏主窗口",
            Self::Chat => "呼出聊天",
            Self::Screenshot => "截图",
        }
    }

    fn run(self, app: &AppHandle) {
        match self {
            Self::QuickAdd => {
                if let Err(err) = quick_add::show_window(app) {
                    eprintln!("[quick-add] 打开快速添加窗口失败: {}", err);
                }
            }
            Self::StickyToggle => sticky::toggle_all_sticky_windows(app),
            Self::MainWindow => tray::toggle_main(app),
            Self::Chat => crate::cloud::toggle_chat(app),
            Self::Screenshot => crate::screenshot::start_from_shortcut(app),
        }
    }
}

/// 要注册的快捷键：跳过未启用的；与前面已登记的组合键相同时记为错误、不注册。
fn plan(settings: &AppSettings) -> (Vec<(Action, String)>, Vec<String>) {
    let mut wanted = Vec::new();
    let mut errors = Vec::new();
    if settings.quick_add_enabled {
        let accelerator = settings.quick_add_shortcut.trim();
        if accelerator.is_empty() {
            errors.push("快速添加快捷键不能为空".to_string());
        } else {
            wanted.push((Action::QuickAdd, accelerator.to_string()));
        }
    }
    for (action, accelerator) in [
        (Action::StickyToggle, settings.sticky_toggle_shortcut.trim()),
        (Action::MainWindow, settings.main_window_shortcut.trim()),
        (Action::Chat, settings.chat_shortcut.trim()),
        (Action::Screenshot, settings.screenshot_shortcut.trim()),
    ] {
        // 不支持截图的系统上不占用组合键。
        let unavailable = action == Action::Screenshot && !crate::screenshot::supported();
        if accelerator.is_empty() || unavailable {
            continue;
        }
        let duplicate = wanted
            .iter()
            .find(|(_, existing): &&(Action, String)| existing.eq_ignore_ascii_case(accelerator));
        match duplicate {
            Some((other, _)) => {
                errors.push(format!("{}的快捷键与{}相同", action.name(), other.name()))
            }
            None => wanted.push((action, accelerator.to_string())),
        }
    }
    (wanted, errors)
}

/// 按设置重新注册全部全局快捷键：先注销本应用注册过的快捷键，再逐个注册。
/// 某个快捷键失败不影响其他快捷键，失败原因合并后返回给设置界面展示。
pub fn apply_shortcuts(app: &AppHandle, settings: &AppSettings) -> Result<(), AppError> {
    let shortcuts = app.global_shortcut();
    shortcuts
        .unregister_all()
        .map_err(|e| AppError::System(format!("注销快捷键失败: {}", e)))?;

    let (wanted, mut errors) = plan(settings);
    for (action, accelerator) in wanted {
        if let Err(err) =
            shortcuts.on_shortcut(accelerator.as_str(), move |app, _shortcut, event| {
                if event.state == ShortcutState::Pressed {
                    action.run(app);
                }
            })
        {
            errors.push(register_error(action.name(), &accelerator, err));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::Invalid(errors.join("；")))
    }
}

fn register_error(name: &str, accelerator: &str, err: impl std::fmt::Display) -> String {
    format!(
        "{}快捷键 {} 注册失败（格式无效或已被其他程序占用）: {}",
        name, accelerator, err
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(quick: &str, sticky: &str, main: &str) -> AppSettings {
        settings_with_chat(quick, sticky, main, "")
    }

    fn settings_with_chat(quick: &str, sticky: &str, main: &str, chat: &str) -> AppSettings {
        let mut settings: AppSettings = serde_json::from_value(serde_json::json!({
            "autoStartEnabled": false,
            "soundEnabled": true,
            "snoozeMinutes": 5,
            "stickyNoteEnabled": false,
            "stickyNoteContent": "",
            "stickyNoteWidth": 360,
            "stickyNoteHeight": 520,
            "stickyNoteX": null,
            "stickyNoteY": null,
            "stickyNoteOpacity": 0.95,
            "windowOpacity": 1.0,
            "notificationTheme": "app"
        }))
        .expect("最小设置可以反序列化");
        settings.quick_add_shortcut = quick.to_string();
        settings.sticky_toggle_shortcut = sticky.to_string();
        settings.main_window_shortcut = main.to_string();
        settings.chat_shortcut = chat.to_string();
        settings.screenshot_shortcut = String::new();
        settings
    }

    #[test]
    fn main_window_shortcut_defaults_to_ctrl_alt_t() {
        let settings = settings("CommandOrControl+Alt+N", "", "");
        assert_eq!(
            crate::models::default_main_window_shortcut(),
            "CommandOrControl+Alt+T"
        );
        let (wanted, errors) = plan(&settings);
        assert!(errors.is_empty());
        assert_eq!(wanted.len(), 1, "清空的快捷键不注册");
    }

    #[test]
    fn screenshot_shortcut_is_registered_only_where_supported() {
        let mut settings = settings("CommandOrControl+Alt+N", "", "");
        settings.screenshot_shortcut = crate::models::default_screenshot_shortcut();
        let (wanted, errors) = plan(&settings);
        assert!(errors.is_empty());
        assert_eq!(
            wanted
                .iter()
                .any(|(action, _)| *action == Action::Screenshot),
            crate::screenshot::supported()
        );
    }

    #[test]
    fn duplicated_shortcuts_are_reported_and_skipped() {
        let settings = settings(
            "CommandOrControl+Alt+N",
            "commandorcontrol+alt+n",
            "CommandOrControl+Alt+N",
        );
        let (wanted, errors) = plan(&settings);
        assert_eq!(
            wanted,
            vec![(Action::QuickAdd, "CommandOrControl+Alt+N".to_string())]
        );
        assert_eq!(errors.len(), 2);
        assert!(errors[1].contains("显示/隐藏主窗口"));
    }

    #[test]
    fn all_three_register_when_distinct() {
        let settings = settings("CommandOrControl+Alt+N", "Alt+S", "CommandOrControl+Alt+T");
        let (wanted, errors) = plan(&settings);
        assert!(errors.is_empty());
        assert_eq!(
            wanted.iter().map(|(action, _)| *action).collect::<Vec<_>>(),
            vec![Action::QuickAdd, Action::StickyToggle, Action::MainWindow]
        );
    }

    #[test]
    fn chat_shortcut_defaults_to_ctrl_alt_c_and_rejects_duplicates() {
        assert_eq!(
            crate::models::default_chat_shortcut(),
            "CommandOrControl+Alt+C"
        );
        let settings = settings_with_chat(
            "CommandOrControl+Alt+N",
            "",
            "CommandOrControl+Alt+T",
            "CommandOrControl+Alt+C",
        );
        let (wanted, errors) = plan(&settings);
        assert!(errors.is_empty());
        assert_eq!(
            wanted.last(),
            Some(&(Action::Chat, "CommandOrControl+Alt+C".to_string()))
        );

        let settings = settings_with_chat("CommandOrControl+Alt+N", "", "Alt+T", "alt+t");
        let (wanted, errors) = plan(&settings);
        assert_eq!(wanted.len(), 2);
        assert_eq!(
            errors,
            vec!["呼出聊天的快捷键与显示/隐藏主窗口相同".to_string()]
        );
    }
}
