//! 截图命令（v3.2.16），流程见 `screenshot/mod.rs`。

use tauri::{State, WebviewWindow};

use super::{into_api, ApiResult};
use crate::screenshot::{self, LocalRect, LABEL_PREFIX};
use crate::state::AppState;
use crate::time;

/// 当前系统是否支持截图（不支持时不显示入口）。
#[tauri::command]
pub fn screenshot_supported() -> bool {
    screenshot::supported()
}

/// 从聊天窗口发起截图，完成后放进它的输入框草稿。
#[tauri::command]
pub async fn screenshot_start(
    window: WebviewWindow,
    state: State<'_, AppState>,
    hide_window: bool,
) -> ApiResult<()> {
    let service = state.screenshot.clone();
    let label = window.label().to_string();
    let started =
        tauri::async_runtime::spawn_blocking(move || service.start(Some(label), hide_window))
            .await
            .map_err(|e| format!("截图失败：{e}"))?;
    into_api(started)
}

#[tauri::command]
pub async fn screenshot_frame(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> ApiResult<tauri::ipc::Response> {
    into_api(state.screenshot.frame(window.label())).map(tauri::ipc::Response::new)
}

#[tauri::command]
pub async fn screenshot_ready(window: WebviewWindow, state: State<'_, AppState>) -> ApiResult<()> {
    state.screenshot.window_ready(window.label());
    Ok(())
}

/// 截图页面的诊断信息，写进 `logs/screenshot.log`。
#[tauri::command]
pub async fn screenshot_log(
    window: WebviewWindow,
    state: State<'_, AppState>,
    message: String,
) -> ApiResult<()> {
    if window.label().starts_with(LABEL_PREFIX) {
        state.screenshot.log_page(window.label(), &message);
    }
    Ok(())
}

/// 截图页面出错：只放弃这块屏幕，全部失败才结束截图。
#[tauri::command]
pub async fn screenshot_failed(
    window: WebviewWindow,
    state: State<'_, AppState>,
    message: String,
) -> ApiResult<()> {
    let message: String = message.chars().take(300).collect();
    state.screenshot.fail(window.label(), &message);
    Ok(())
}

#[tauri::command]
pub async fn screenshot_cancel(state: State<'_, AppState>) -> ApiResult<()> {
    state.screenshot.close("用户取消");
    Ok(())
}

/// 截图窗口传来的 PNG 原始字节。
fn png_body(window: &WebviewWindow, request: &tauri::ipc::Request<'_>) -> ApiResult<Vec<u8>> {
    if !window.label().starts_with(LABEL_PREFIX) {
        return Err("只能从截图窗口调用".to_string());
    }
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) if !bytes.is_empty() => Ok(bytes.clone()),
        _ => Err("截图内容无效".to_string()),
    }
}

/// 完成截图：复制到剪贴板，从聊天发起的同时通知聊天窗口来取。
#[tauri::command]
pub async fn screenshot_finish(
    window: WebviewWindow,
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<()> {
    let png = png_body(&window, &request)?;
    let service = state.screenshot.clone();
    let finished = tauri::async_runtime::spawn_blocking(move || service.finish(png))
        .await
        .map_err(|e| format!("截图失败：{e}"))?;
    into_api(finished)
}

/// 把截图另存为文件并结束截图；取消保存时返回 `None`，留在截图界面。
#[tauri::command]
pub async fn screenshot_save(
    window: WebviewWindow,
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<Option<String>> {
    let png = png_body(&window, &request)?;
    let name = format!("截图-{}.png", time::now().format("%Y%m%d-%H%M%S"));
    let Some(target) = super::chat::window_dialog(&window)
        .set_title("保存截图")
        .set_file_name(&name)
        .add_filter("PNG 图片", &["png"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let target = target.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(&target, png)
        .await
        .map_err(|e| format!("保存截图失败：{e}"))?;
    state.screenshot.close("已另存为文件");
    Ok(Some(target.to_string_lossy().to_string()))
}

/// 取走刚完成的截图；没有时返回空内容。
#[tauri::command]
pub async fn screenshot_take(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> ApiResult<tauri::ipc::Response> {
    let png = state
        .screenshot
        .take_result(window.label())
        .unwrap_or_default();
    Ok(tauri::ipc::Response::new(png))
}

/// 从当前选区开始滚动截图（v3.2.17）。
#[tauri::command]
pub async fn screenshot_scroll_start(
    window: WebviewWindow,
    state: State<'_, AppState>,
    rect: LocalRect,
) -> ApiResult<()> {
    let service = state.screenshot.clone();
    let label = window.label().to_string();
    let started = tauri::async_runtime::spawn_blocking(move || service.start_scroll(&label, rect))
        .await
        .map_err(|e| format!("滚动截图失败：{e}"))?;
    into_api(started)
}

/// 打开或关闭自动滚动。
#[tauri::command]
pub async fn screenshot_scroll_auto(state: State<'_, AppState>, auto: bool) -> ApiResult<()> {
    into_api(
        state
            .screenshot
            .scroll()
            .map(|scroll| scroll.set_auto(auto)),
    )
}

/// 已拼好部分末尾的缩略图：前 8 字节为小端的宽与高，其后是 RGBA。
#[tauri::command]
pub async fn screenshot_scroll_preview(
    state: State<'_, AppState>,
    width: u32,
    max_height: u32,
) -> ApiResult<tauri::ipc::Response> {
    let scroll = into_api(state.screenshot.scroll())?;
    let preview = tauri::async_runtime::spawn_blocking(move || scroll.preview(width, max_height))
        .await
        .map_err(|e| format!("生成预览失败：{e}"))?;
    Ok(tauri::ipc::Response::new(preview))
}

/// 完成滚动截图：复制到剪贴板，从聊天发起的同时放进输入框草稿。
#[tauri::command]
pub async fn screenshot_scroll_finish(state: State<'_, AppState>) -> ApiResult<()> {
    let service = state.screenshot.clone();
    let finished = tauri::async_runtime::spawn_blocking(move || service.finish_scroll())
        .await
        .map_err(|e| format!("滚动截图失败：{e}"))?;
    into_api(finished)
}
