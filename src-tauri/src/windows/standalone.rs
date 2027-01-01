//! 独立聊天与工作台窗口。只加载内置入口，每个应用复用一个窗口。
//!
//! 每个窗口的锚定（置顶，仍可拖动）、位置与大小存在本机设置 `standalone_windows`（v3.2.21），
//! 再次打开时恢复。位置用物理像素：各屏幕缩放不同时，逻辑坐标换算不回原来的位置。
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::chat_alert::CHAT_OPEN_EVENT;
use crate::commands::{into_api, ApiResult};
use crate::state::AppState;
use crate::windows::placement::{self, Rect};

pub const CHAT_LABEL: &str = "chat";
const WORKBENCH_PREFIX: &str = "workbench-";
/// 让已打开的工作台应用窗口到达某个位置（v3.2.26）。
const OPEN_TARGET_EVENT: &str = "workbench-open-target";
const MIN_WIDTH: f64 = 480.0;
const MIN_HEIGHT: f64 = 420.0;

pub fn is_standalone(label: &str) -> bool {
    label == CHAT_LABEL || label.starts_with(WORKBENCH_PREFIX)
}

/// 一个独立窗口的本机状态。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StandaloneState {
    pub pinned: bool,
    pub bounds: Option<Bounds>,
}

/// 左上角（物理像素）与内容区大小（逻辑像素）。
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: i32,
    pub y: i32,
    pub width: f64,
    pub height: f64,
}

/// 一块屏幕的工作区（物理像素）与缩放比例。
struct Screen {
    area: Rect,
    scale: f64,
}

/// 恢复到哪里：屏幕已不存在或标题栏够不到时移回屏幕内。没有屏幕信息时保持原样。
fn restored_position(bounds: &Bounds, screens: &[Screen]) -> (i32, i32) {
    let (x, y) = (f64::from(bounds.x), f64::from(bounds.y));
    let scale = screens
        .iter()
        .find(|screen| {
            let area = &screen.area;
            x >= area.x && x < area.x + area.width && y >= area.y && y < area.y + area.height
        })
        .or(screens.first())
        .map_or(1.0, |screen| screen.scale);
    let rect = Rect::new(x, y, bounds.width * scale, bounds.height * scale);
    let areas: Vec<Rect> = screens.iter().map(|screen| screen.area).collect();
    let (x, y) = placement::clamp_to_work_areas(rect, &areas).unwrap_or((x, y));
    (x.round() as i32, y.round() as i32)
}

/// 新建的窗口（还没显示）按上次的位置、大小与锚定摆好。
fn restore(window: &WebviewWindow, state: &StandaloneState) {
    if let Some(bounds) = &state.bounds {
        let screens: Vec<Screen> = window
            .available_monitors()
            .unwrap_or_default()
            .iter()
            .map(|monitor| {
                let area = monitor.work_area();
                Screen {
                    area: Rect::new(
                        f64::from(area.position.x),
                        f64::from(area.position.y),
                        f64::from(area.size.width),
                        f64::from(area.size.height),
                    ),
                    scale: monitor.scale_factor(),
                }
            })
            .collect();
        // 先移动再改大小：逻辑大小按目标屏幕的缩放换算。
        let (x, y) = restored_position(bounds, &screens);
        let _ = window.set_position(PhysicalPosition::new(x, y));
        let _ = window.set_size(LogicalSize::new(
            bounds.width.max(MIN_WIDTH),
            bounds.height.max(MIN_HEIGHT),
        ));
    }
    if state.pinned {
        let _ = window.set_always_on_top(true);
    }
}

/// 失去焦点或关闭时记下位置与大小；拖动过程中不反复写库。
pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    if !matches!(
        event,
        WindowEvent::Focused(false) | WindowEvent::CloseRequested { .. }
    ) {
        return;
    }
    // 最小化的窗口在屏幕外，最大化的不是用户摆放的大小。
    if window.is_minimized().unwrap_or(true) || window.is_maximized().unwrap_or(true) {
        return;
    }
    let (Ok(position), Ok(size), Ok(scale)) = (
        window.outer_position(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        return;
    };
    let size = size.to_logical::<f64>(scale);
    if size.width < 1.0 || size.height < 1.0 {
        return;
    }
    let Some(state) = window.app_handle().try_state::<AppState>() else {
        return;
    };
    let saved = state.db.update_standalone_window(window.label(), |state| {
        state.bounds = Some(Bounds {
            x: position.x,
            y: position.y,
            width: size.width,
            height: size.height,
        });
    });
    if let Err(err) = saved {
        eprintln!("[window] 保存独立窗口位置失败: {err}");
    }
}

/// 当前独立窗口是否锚定。
#[tauri::command]
pub fn standalone_pinned(window: WebviewWindow, state: State<AppState>) -> ApiResult<bool> {
    let all = into_api(state.db.standalone_windows())?;
    Ok(all.get(window.label()).is_some_and(|state| state.pinned))
}

/// 锚定（置顶，仍可拖动）或取消当前独立窗口，下次打开时保持。
#[tauri::command]
pub fn set_standalone_pinned(
    window: WebviewWindow,
    state: State<AppState>,
    pinned: bool,
) -> ApiResult<bool> {
    if !is_standalone(window.label()) {
        return Err("当前窗口不支持锚定".to_string());
    }
    window
        .set_always_on_top(pinned)
        .map_err(|e| e.to_string())?;
    let saved = into_api(
        state
            .db
            .update_standalone_window(window.label(), |state| state.pinned = pinned),
    )?;
    Ok(saved.pinned)
}

pub fn focus_chat(app: &AppHandle, target: Option<&str>) -> bool {
    let Some(window) = app.get_webview_window(CHAT_LABEL) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    crate::macos_app::show_in_dock(app);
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
    target: Option<serde_json::Value>,
) -> ApiResult<()> {
    let (label, title, width, height) = match app_key {
        Some(key) => {
            let item =
                task_reminder_core::workbench::find_builtin_app(&key).ok_or("未知工作台应用")?;
            let width = match key.as_str() {
                "inventory" | "family" => 1120.0,
                "reading" | "drive" => 1040.0,
                _ => 780.0,
            };
            (format!("{WORKBENCH_PREFIX}{key}"), item.name, width, 680.0)
        }
        None => {
            if focus_chat(&app, conversation_id.as_deref()) {
                return Ok(());
            }
            (CHAT_LABEL.to_string(), "聊天", 860.0, 640.0)
        }
    };
    let window = if let Some(window) = app.get_webview_window(&label) {
        if let Some(target) = &target {
            let _ = app.emit_to(label.as_str(), OPEN_TARGET_EVENT, target);
        }
        window
    } else {
        let conversation = serde_json::to_string(&conversation_id).map_err(|e| e.to_string())?;
        let target = serde_json::to_string(&target).map_err(|e| e.to_string())?;
        let window =
            WebviewWindowBuilder::new(&app, &label, WebviewUrl::App("standalone.html".into()))
                .title(title)
                .visible(false)
                .inner_size(width, height)
                .min_inner_size(MIN_WIDTH, MIN_HEIGHT)
                .initialization_script(format!(
                    "window.__CHAT_TARGET__={conversation};window.__WORKBENCH_TARGET__={target};"
                ))
                .build()
                .map_err(|e| e.to_string())?;
        let saved = app
            .try_state::<AppState>()
            .and_then(|state| state.db.standalone_windows().ok())
            .and_then(|all| all.get(&label).copied());
        if let Some(saved) = saved {
            restore(&window, &saved);
        }
        window
    };
    super::set_taskbar_icon(&window);
    #[cfg(target_os = "macos")]
    crate::macos_app::show_in_dock(&app);
    window.show().map_err(|e| e.to_string())?;
    let _ = window.unminimize();
    window.set_focus().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screens() -> Vec<Screen> {
        vec![
            Screen {
                area: Rect::new(0.0, 0.0, 1920.0, 1040.0),
                scale: 1.0,
            },
            Screen {
                area: Rect::new(1920.0, 0.0, 3840.0, 2080.0),
                scale: 2.0,
            },
        ]
    }

    fn bounds(x: i32, y: i32) -> Bounds {
        Bounds {
            x,
            y,
            width: 860.0,
            height: 640.0,
        }
    }

    #[test]
    fn reopens_where_it_was_left_on_any_screen() {
        assert_eq!(restored_position(&bounds(100, 80), &screens()), (100, 80));
        assert_eq!(
            restored_position(&bounds(2400, 300), &screens()),
            (2400, 300)
        );
        // 取不到屏幕信息时保持原样。
        assert_eq!(restored_position(&bounds(5000, 80), &[]), (5000, 80));
    }

    #[test]
    fn moves_back_when_the_screen_is_gone() {
        let only = &screens()[..1];
        let (x, y) = restored_position(&bounds(4000, 300), only);
        assert_eq!((x, y), (1920 - 860, 300));
    }

    #[test]
    fn only_chat_and_workbench_windows_are_standalone() {
        assert!(is_standalone("chat") && is_standalone("workbench-drive"));
        assert!(!is_standalone("main") && !is_standalone("call"));
    }

    #[test]
    fn state_is_saved_per_window() {
        let dir = tempfile::tempdir().unwrap();
        let db = crate::db::DbManager::new(dir.path().join("test.db")).unwrap();
        assert!(db.standalone_windows().unwrap().is_empty());
        db.update_standalone_window("chat", |state| state.pinned = true)
            .unwrap();
        db.update_standalone_window("chat", |state| state.bounds = Some(bounds(10, 20)))
            .unwrap();
        db.update_standalone_window("workbench-drive", |state| state.bounds = Some(bounds(1, 2)))
            .unwrap();
        let all = db.standalone_windows().unwrap();
        assert_eq!(
            all["chat"],
            StandaloneState {
                pinned: true,
                bounds: Some(bounds(10, 20))
            }
        );
        assert!(!all["workbench-drive"].pinned);
    }
}
