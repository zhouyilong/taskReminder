//! 语音通话命令（v3.2.17），流程见 `call.rs`。除 `call_supported` 与 `call_start` 外只由通话窗口调用。

use task_reminder_core::chat::{ChatCallSession, ChatCallSignalRequest, ChatEventPayload};
use tauri::{State, WebviewWindow};

use super::{into_api, ApiResult};
use crate::call::{self, CallPeer, CALL_LABEL};
use crate::state::AppState;

fn ensure_call_window(window: &WebviewWindow) -> ApiResult<()> {
    if window.label() == CALL_LABEL {
        Ok(())
    } else {
        Err("只能从通话窗口调用".to_string())
    }
}

/// 当前系统是否支持语音通话（不支持时不显示入口）。
#[tauri::command]
pub fn call_supported() -> bool {
    call::supported()
}

/// 呼叫私聊会话的对方：打开通话窗口。
#[tauri::command]
pub async fn call_start(
    state: State<'_, AppState>,
    conversation_id: String,
    peer: CallPeer,
) -> ApiResult<()> {
    let service = state.call.clone();
    let started =
        tauri::async_runtime::spawn_blocking(move || service.start(conversation_id, peer))
            .await
            .map_err(|e| format!("打开通话窗口失败：{e}"))?;
    into_api(started)
}

/// 页面已开始监听事件，返回之前积压的事件。
#[tauri::command]
pub async fn call_ready(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> ApiResult<Vec<ChatEventPayload>> {
    ensure_call_window(&window)?;
    Ok(state.call.ready())
}

#[tauri::command]
pub async fn call_dial(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> ApiResult<ChatCallSession> {
    ensure_call_window(&window)?;
    into_api(state.call.dial().await)
}

#[tauri::command]
pub async fn call_accept(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> ApiResult<ChatCallSession> {
    ensure_call_window(&window)?;
    into_api(state.call.accept().await)
}

#[tauri::command]
pub async fn call_signal(
    window: WebviewWindow,
    state: State<'_, AppState>,
    payload: ChatCallSignalRequest,
) -> ApiResult<()> {
    ensure_call_window(&window)?;
    into_api(state.call.signal(&payload).await)
}

#[tauri::command]
pub async fn call_ping(window: WebviewWindow, state: State<'_, AppState>) -> ApiResult<bool> {
    ensure_call_window(&window)?;
    into_api(state.call.ping().await)
}

#[tauri::command]
pub async fn call_hang_up(window: WebviewWindow, state: State<'_, AppState>) -> ApiResult<()> {
    ensure_call_window(&window)?;
    into_api(state.call.hang_up().await)
}

#[tauri::command]
pub async fn call_close(window: WebviewWindow, state: State<'_, AppState>) -> ApiResult<()> {
    ensure_call_window(&window)?;
    state.call.close();
    Ok(())
}
