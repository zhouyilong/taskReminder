//! 应用设置、开机自启与全局快捷键。

use tauri::{Emitter, State};

use crate::commands::{into_api, ApiResult};
use crate::models::AppSettings;
use crate::state::AppState;
use crate::{autostart, scheduler, shortcuts};

const STICKY_NOTE_MIN_OPACITY: f64 = 0.3;
const STICKY_NOTE_MAX_OPACITY: f64 = 1.0;
const STICKY_NOTE_DEFAULT_OPACITY: f64 = 1.0;
const WINDOW_MIN_OPACITY: f64 = 0.3;
const WINDOW_MAX_OPACITY: f64 = 1.0;
const WINDOW_DEFAULT_OPACITY: f64 = 1.0;

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> ApiResult<AppSettings> {
    let mut settings = into_api(state.db.load_settings())?;
    if let Ok(enabled) = autostart::is_autostart_enabled() {
        if settings.auto_start_enabled != enabled {
            settings.auto_start_enabled = enabled;
            let _ = state.db.save_settings(&settings);
        }
    }
    Ok(settings)
}

#[tauri::command]
pub fn save_settings(
    app: tauri::AppHandle,
    state: State<AppState>,
    settings: AppSettings,
) -> ApiResult<()> {
    let was_enabled = into_api(state.db.load_settings())?.auto_update_enabled;
    into_api(state.db.save_settings(&settings))?;
    if settings.auto_update_enabled && !was_enabled {
        state.updater.automatic_enabled();
    }
    let mut sanitized_settings = settings.clone();
    sanitized_settings.sticky_note_opacity =
        normalize_sticky_note_opacity(sanitized_settings.sticky_note_opacity);
    sanitized_settings.window_opacity = normalize_window_opacity(sanitized_settings.window_opacity);
    let _ = app.emit("sticky-note-settings-updated", sanitized_settings.clone());
    let _ = app.emit("settings-updated", sanitized_settings);
    // 弹窗正在显示时立即按新的大小调整（v3.2.19）。
    scheduler::fit_popup(&app);
    // 关闭或调整勿扰时段后，立即弹出积压的提醒。同步命令在主线程执行，
    // 在这里直接建弹窗窗口会让 Windows 卡死，放到独立线程。
    let scheduler = state.scheduler.clone();
    std::thread::spawn(move || {
        if let Err(err) = scheduler.release_quiet_hold() {
            eprintln!("[settings] 弹出勿扰期间的提醒失败: {}", err);
        }
    });
    Ok(())
}

/// 按当前设置重新注册全局快捷键（快速添加、显示/隐藏便签），失败时返回原因供设置界面展示。
#[tauri::command]
pub fn apply_quick_add_shortcut(app: tauri::AppHandle, state: State<AppState>) -> ApiResult<()> {
    let settings = into_api(state.db.load_settings())?;
    into_api(shortcuts::apply_shortcuts(&app, &settings))
}

#[tauri::command]
pub fn set_autostart(state: State<AppState>, enabled: bool) -> ApiResult<()> {
    if enabled {
        into_api(autostart::enable_autostart())?;
    } else {
        into_api(autostart::disable_autostart())?;
    }
    let mut settings = into_api(state.db.load_settings())?;
    settings.auto_start_enabled = enabled;
    into_api(state.db.save_settings(&settings))?;
    Ok(())
}

fn normalize_sticky_note_opacity(value: f64) -> f64 {
    if !value.is_finite() {
        return STICKY_NOTE_DEFAULT_OPACITY;
    }
    value.clamp(STICKY_NOTE_MIN_OPACITY, STICKY_NOTE_MAX_OPACITY)
}

fn normalize_window_opacity(value: f64) -> f64 {
    if !value.is_finite() {
        return WINDOW_DEFAULT_OPACITY;
    }
    value.clamp(WINDOW_MIN_OPACITY, WINDOW_MAX_OPACITY)
}
