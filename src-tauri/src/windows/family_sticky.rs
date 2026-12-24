//! 家庭便签（v3.2.27）：桌面上显示一条家庭待办的便签窗口。
//!
//! 内容取自家庭日历的本机镜像，不写入 `tasks`。位置、大小、颜色、锚定与是否打开只存本机
//! （`settings.family_stickies`，按账号区分）。层级、贴边吸附、隐藏与显示全部同普通便签。

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::errors::AppError;
use crate::family::FamilyService;
use crate::models::{
    normalize_sticky_color, STICKY_NOTE_HEIGHT, STICKY_NOTE_MIN_HEIGHT, STICKY_NOTE_MIN_WIDTH,
    STICKY_NOTE_WIDTH,
};
use crate::state::AppState;
use crate::windows::placement::{self, Rect};
use crate::windows::sticky;

pub const LABEL_PREFIX: &str = "sticky-family-";
/// 再次打开已有的窗口时让页面重新读取（页面据此换成当前要做的那一次）。
const SHOWN_EVENT: &str = "family-sticky-shown";
/// 没有保存过位置、旁边也没有便签时放在工作区的左上方。
const DEFAULT_MARGIN: f64 = 72.0;

/// 一个账号的全部家庭便签，键为内容 ID。
pub type FamilyStickies = BTreeMap<String, FamilySticky>;

/// 一张家庭便签的本机状态。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FamilySticky {
    pub open: bool,
    /// 窗口位置（逻辑像素）；空为还没有放过。
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: f64,
    pub height: f64,
    pub pinned: bool,
    /// 取值同便签颜色，空为默认颜色。
    pub color: String,
}

impl Default for FamilySticky {
    fn default() -> Self {
        Self {
            open: false,
            x: None,
            y: None,
            width: STICKY_NOTE_WIDTH,
            height: STICKY_NOTE_HEIGHT,
            pinned: false,
            color: String::new(),
        }
    }
}

pub fn window_label(entry_id: &str) -> String {
    format!("{LABEL_PREFIX}{entry_id}")
}

pub fn entry_id_of(label: &str) -> Option<&str> {
    label.strip_prefix(LABEL_PREFIX).filter(|id| !id.is_empty())
}

/// 内容 ID 要用在窗口标签里，只接受服务端生成规则内的字符。
fn is_valid_id(entry_id: &str) -> bool {
    !entry_id.is_empty()
        && entry_id.len() <= 64
        && entry_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn windows(app: &AppHandle) -> impl Iterator<Item = (String, WebviewWindow)> {
    app.webview_windows()
        .into_iter()
        .filter(|(label, _)| label.starts_with(LABEL_PREFIX))
}

pub fn is_visible(app: &AppHandle, entry_id: &str) -> bool {
    app.get_webview_window(&window_label(entry_id))
        .is_some_and(|window| window.is_visible().unwrap_or(false))
}

/// 当前账号的家庭便签；本地模式为空。
pub fn stickies(state: &AppState) -> Result<FamilyStickies, AppError> {
    match state.family.user_id().as_str() {
        "" => Ok(FamilyStickies::new()),
        user_id => state.db.family_stickies(user_id),
    }
}

pub fn is_pinned(state: &AppState, entry_id: &str) -> bool {
    stickies(state).is_ok_and(|all| all.get(entry_id).is_some_and(|sticky| sticky.pinned))
}

/// 修改一张已有的便签；没有保存过的（内容已消失）不会重新建立。
fn update(
    state: &AppState,
    entry_id: &str,
    change: impl FnOnce(&mut FamilySticky),
) -> Result<Option<FamilySticky>, AppError> {
    let user_id = state.family.user_id();
    if user_id.is_empty() {
        return Ok(None);
    }
    let all = state.db.update_family_stickies(&user_id, |all| {
        if let Some(sticky) = all.get_mut(entry_id) {
            change(sticky);
        }
    })?;
    Ok(all.get(entry_id).cloned())
}

/// “便签”页据此刷新（与普通便签共用一个事件，载荷为空表示不针对某张普通便签）。
fn notify(app: &AppHandle) {
    let _ = app.emit("sticky-note-changed", "");
}

fn display_position(areas: &[Rect], sticky: &FamilySticky) -> (f64, f64) {
    let (Some(x), Some(y)) = (sticky.x, sticky.y) else {
        return areas.first().map_or((DEFAULT_MARGIN, DEFAULT_MARGIN), |a| {
            (a.x + DEFAULT_MARGIN, a.y + DEFAULT_MARGIN)
        });
    };
    let saved = Rect::new(x, y, sticky.width, sticky.height);
    placement::clamp_to_work_areas(saved, areas).unwrap_or((x, y))
}

/// 创建（或显示已有的）窗口并按保存的状态摆放。必须在主线程调用。
fn show(app: &AppHandle, entry_id: &str, sticky: &FamilySticky) -> Result<(), AppError> {
    let label = window_label(entry_id);
    let window = match app.get_webview_window(&label) {
        Some(existing) => existing,
        None => {
            let window = WebviewWindowBuilder::new(
                app,
                &label,
                WebviewUrl::App("sticky-family.html".into()),
            )
            .title("家庭便签")
            .inner_size(STICKY_NOTE_WIDTH, STICKY_NOTE_HEIGHT)
            .min_inner_size(STICKY_NOTE_MIN_WIDTH, STICKY_NOTE_MIN_HEIGHT)
            .resizable(true)
            .maximizable(false)
            .focused(false)
            .decorations(false)
            // Linux 透明窗口不重绘，与普通便签相同只在 Linux 关闭透明。
            .transparent(!cfg!(target_os = "linux"))
            .shadow(false)
            .always_on_bottom(true)
            .skip_taskbar(true)
            .visible(false)
            .build()
            .map_err(|e| AppError::System(e.to_string()))?;
            #[cfg(target_os = "windows")]
            sticky::install_snap(&window);
            window
        }
    };
    let _ = window.set_size(LogicalSize::new(
        sticky.width.max(STICKY_NOTE_MIN_WIDTH),
        sticky.height.max(STICKY_NOTE_MIN_HEIGHT),
    ));
    let (x, y) = display_position(&sticky::monitor_work_areas(&window), sticky);
    let _ = window.set_position(LogicalPosition::new(x, y));
    let _ = window.set_shadow(false);
    sticky::apply_sticky_item_layer(&window, sticky.pinned);
    let _ = window.emit(SHOWN_EVENT, ());
    window.show().map_err(|e| AppError::System(e.to_string()))?;
    sticky::promote_sticky_item_over_peers(app, &label);
    Ok(())
}

/// 打开（或置前）一张家庭便签。`beside` 为参照窗口：放在它旁边，它锚定时一起锚定。
pub fn open(
    app: &AppHandle,
    state: &AppState,
    entry_id: &str,
    beside: Option<&str>,
) -> Result<(), AppError> {
    if !is_valid_id(entry_id) || state.family.todo_card(entry_id, None).is_none() {
        return Err(AppError::Invalid("这条待办已被删除".to_string()));
    }
    let user_id = state.family.user_id();
    let before = stickies(state)?.get(entry_id).cloned().unwrap_or_default();
    let label = window_label(entry_id);
    let position = beside.and_then(|anchor| {
        sticky::beside_position(app, anchor, Some(&label), before.width, before.height)
    });
    let pin = match beside {
        Some(anchor) => crate::commands::sticky::is_sticky_anchor_pinned(state, anchor)?,
        None => false,
    };
    let saved = state.db.update_family_stickies(&user_id, |all| {
        let sticky = all.entry(entry_id.to_string()).or_default();
        sticky.open = true;
        sticky.pinned |= pin;
        if let Some((x, y)) = position {
            sticky.x = Some(x);
            sticky.y = Some(y);
        }
    })?;
    show_later(
        app,
        vec![(entry_id.to_string(), saved[entry_id].clone())],
        true,
    );
    Ok(())
}

/// 不能在同步命令所在的线程直接建窗口（Windows 上会卡死）：先换到后台线程，再调度到主线程。
fn show_later(app: &AppHandle, items: Vec<(String, FamilySticky)>, focus: bool) {
    let app = app.clone();
    std::thread::spawn(move || {
        let handle = app.clone();
        let result = app.run_on_main_thread(move || {
            for (entry_id, sticky) in &items {
                if let Err(err) = show(&handle, entry_id, sticky) {
                    eprintln!("[family-sticky] 显示家庭便签失败: {}", err);
                }
            }
            if focus {
                if let Some(window) = items
                    .first()
                    .and_then(|(id, _)| handle.get_webview_window(&window_label(id)))
                {
                    let _ = window.set_focus();
                }
            }
            notify(&handle);
        });
        if let Err(err) = result {
            eprintln!("[family-sticky] 主线程调度失败: {}", err);
        }
    });
}

/// 关闭：隐藏窗口并记为关闭。内容已消失的直接销毁窗口。
pub fn close(app: &AppHandle, state: &AppState, entry_id: &str) -> Result<(), AppError> {
    let saved = update(state, entry_id, |sticky| sticky.open = false)?;
    if let Some(window) = app.get_webview_window(&window_label(entry_id)) {
        let _ = window.hide();
        if saved.is_none() {
            let _ = window.destroy();
        }
    }
    notify(app);
    Ok(())
}

pub fn set_pinned(
    app: &AppHandle,
    state: &AppState,
    entry_id: &str,
    pinned: bool,
) -> Result<(), AppError> {
    update(state, entry_id, |sticky| sticky.pinned = pinned)?;
    let label = window_label(entry_id);
    if let Some(window) = app.get_webview_window(&label) {
        sticky::apply_sticky_item_layer(&window, pinned);
    }
    sticky::promote_sticky_item_over_peers(app, &label);
    Ok(())
}

pub fn set_color(
    app: &AppHandle,
    state: &AppState,
    entry_id: &str,
    color: &str,
) -> Result<(), AppError> {
    let color = normalize_sticky_color(color)
        .ok_or_else(|| AppError::Invalid("不支持的便签颜色".to_string()))?;
    update(state, entry_id, |sticky| sticky.color = color)?;
    notify(app);
    Ok(())
}

pub fn hide_all(app: &AppHandle) {
    for (_, window) in windows(app) {
        let _ = window.hide();
    }
}

/// 打开着、且还有要做的那一次的便签。
fn restorable(state: &AppState) -> Vec<(String, FamilySticky)> {
    let Ok(all) = stickies(state) else {
        return Vec::new();
    };
    all.into_iter()
        .filter(|(id, sticky)| sticky.open && is_valid_id(id))
        .filter(|(id, _)| {
            state
                .family
                .todo_card(id, None)
                .is_some_and(|(card, _)| card.occurrence.is_some())
        })
        .collect()
}

/// 启动、“显示全部便签”时显示打开着的家庭便签。
pub fn restore(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    // 启动时账号可能还没认出来，先核对一次。
    state.family.status();
    let items = restorable(&state);
    if !items.is_empty() {
        show_later(app, items, false);
    }
}

/// 切换账号或模式后：关掉原账号的窗口，再按现在的账号恢复。
pub fn reset(app: &AppHandle) {
    for (_, window) in windows(app) {
        let _ = window.destroy();
    }
    restore(app);
}

/// 镜像有变化时：清掉已不存在的内容的状态，补开启动时还没有数据的便签。
///
/// 已有的窗口由页面自己处理（没保存的文字要先保留），这里不碰。
pub fn reconcile(app: &AppHandle, family: &FamilyService) {
    // 还在启动（状态未登记）时由 `restore` 处理；没核对过时镜像可能是空的，不能当作已删除。
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let status = family.status();
    if !status.checked || status.supported != Some(true) {
        return;
    }
    let result = stickies(&state).and_then(|all| {
        let gone: BTreeSet<&String> = all
            .keys()
            .filter(|id| family.todo_card(id, None).is_none())
            .collect();
        if !gone.is_empty() {
            state.db.update_family_stickies(&status.user_id, |all| {
                all.retain(|id, _| !gone.contains(id))
            })?;
            notify(app);
        }
        Ok(())
    });
    if let Err(err) = result {
        eprintln!("[family-sticky] 整理家庭便签失败: {}", err);
    }
    let missing: Vec<_> = restorable(&state)
        .into_iter()
        .filter(|(id, _)| app.get_webview_window(&window_label(id)).is_none())
        .collect();
    if !missing.is_empty() {
        show_later(app, missing, false);
    }
}

/// 窗口事件：关闭时隐藏并记为关闭，移动与缩放时保存位置和尺寸。
pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    let app = window.app_handle();
    let (Some(state), Some(entry_id)) = (app.try_state::<AppState>(), entry_id_of(window.label()))
    else {
        return;
    };
    // 隐藏、最小化时系统会把窗口挪到屏幕外，不保存这些位置。
    let shown = || window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
    let scale = window.scale_factor().unwrap_or(1.0);
    let saved = match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            close(app, &state, entry_id).map(|()| None)
        }
        WindowEvent::Moved(position) if shown() => {
            let position = position.to_logical::<f64>(scale);
            update(&state, entry_id, |sticky| {
                sticky.x = Some(position.x);
                sticky.y = Some(position.y);
            })
        }
        WindowEvent::Resized(size) if shown() => {
            let size = size.to_logical::<f64>(scale);
            if size.width < 1.0 || size.height < 1.0 {
                return;
            }
            update(&state, entry_id, |sticky| {
                sticky.width = size.width;
                sticky.height = size.height;
            })
        }
        _ => return,
    };
    if let Err(err) = saved {
        eprintln!("[family-sticky] 保存窗口状态失败: {}", err);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_carry_the_entry_id() {
        let label = window_label("8f1c-01");
        assert_eq!(entry_id_of(&label), Some("8f1c-01"));
        assert!(sticky::is_sticky_window_label(&label));
        // 与普通便签、便签集合的前缀互不包含。
        assert!(sticky::note_id_from_item_label(&label).is_none());
        assert_eq!(entry_id_of("sticky-todo-list"), None);
        assert_eq!(entry_id_of(LABEL_PREFIX), None);
        assert!(is_valid_id("8f1c-01"));
        assert!(!is_valid_id("../x"));
        assert!(!is_valid_id(""));
    }

    #[test]
    fn saved_position_is_kept_inside_the_screen() {
        let areas = [Rect::new(0.0, 0.0, 1920.0, 1040.0)];
        let mut sticky = FamilySticky::default();
        assert_eq!(display_position(&areas, &sticky), (72.0, 72.0));
        (sticky.x, sticky.y) = (Some(100.0), Some(200.0));
        assert_eq!(display_position(&areas, &sticky), (100.0, 200.0));
        sticky.x = Some(5000.0);
        assert!(display_position(&areas, &sticky).0 + sticky.width <= 1920.0);
    }
}
