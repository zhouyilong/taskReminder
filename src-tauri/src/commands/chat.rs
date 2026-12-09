//! 在线聊天命令：仅云端登录态可用，请求与事件处理见 `cloud/chat.rs`。

use task_reminder_core::chat::{
    AddChatMembersRequest, ChatContact, ChatConversationDetail, ChatConversationSummary,
    ChatMessage, ChatMessagePage, ChatSearchPage, ClearChatResponse, CreateGroupChatRequest,
    HideChatMessagesRequest, HideChatMessagesResponse, MarkChatReadRequest, MarkChatReadResponse,
    OpenDirectChatRequest, SendChatMessageRequest, UpdateChatConversationRequest,
};
use tauri::{AppHandle, State};

use crate::chat_alert::ChatDigestView;
use crate::cloud::{ChatPreferences, ChatServerInfo, MessageCursor};
use crate::commands::{into_api, ApiResult};
use crate::state::AppState;

#[tauri::command]
pub async fn chat_check_availability(state: State<'_, AppState>) -> ApiResult<ChatServerInfo> {
    into_api(state.sync.chat_available().await)
}

#[tauri::command]
pub async fn chat_list_contacts(state: State<'_, AppState>) -> ApiResult<Vec<ChatContact>> {
    into_api(state.sync.chat_contacts().await)
}

#[tauri::command]
pub async fn chat_list_conversations(
    state: State<'_, AppState>,
) -> ApiResult<Vec<ChatConversationSummary>> {
    into_api(state.sync.chat_conversations().await)
}

#[tauri::command]
pub async fn chat_get_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<ChatConversationDetail> {
    into_api(state.sync.chat_conversation(&conversation_id).await)
}

#[tauri::command]
pub async fn chat_open_direct(
    state: State<'_, AppState>,
    payload: OpenDirectChatRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(state.sync.chat_open_direct(&payload).await)
}

#[tauri::command]
pub async fn chat_create_group(
    state: State<'_, AppState>,
    payload: CreateGroupChatRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(state.sync.chat_create_group(&payload).await)
}

#[tauri::command]
pub async fn chat_update_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: UpdateChatConversationRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(
        state
            .sync
            .chat_update_conversation(&conversation_id, &payload)
            .await,
    )
}

#[tauri::command]
pub async fn chat_add_members(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: AddChatMembersRequest,
) -> ApiResult<ChatConversationDetail> {
    into_api(
        state
            .sync
            .chat_add_members(&conversation_id, &payload)
            .await,
    )
}

#[tauri::command]
pub async fn chat_remove_member(
    state: State<'_, AppState>,
    conversation_id: String,
    user_id: String,
) -> ApiResult<()> {
    into_api(
        state
            .sync
            .chat_remove_member(&conversation_id, &user_id)
            .await,
    )
}

#[tauri::command]
pub async fn chat_dissolve_group(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<()> {
    into_api(state.sync.chat_dissolve_group(&conversation_id).await)
}

#[tauri::command]
pub async fn chat_list_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    before_id: Option<i64>,
    after_id: Option<i64>,
    around_id: Option<i64>,
    limit: Option<i64>,
) -> ApiResult<ChatMessagePage> {
    let cursor = MessageCursor {
        before_id,
        after_id,
        around_id,
        limit,
    };
    into_api(state.sync.chat_messages(&conversation_id, cursor).await)
}

/// 历史消息搜索（v3.2.4），最新的在前。
#[tauri::command]
pub async fn chat_search_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    keyword: String,
    before_id: Option<i64>,
    limit: Option<i64>,
) -> ApiResult<ChatSearchPage> {
    into_api(
        state
            .sync
            .chat_search(&conversation_id, &keyword, before_id, limit)
            .await,
    )
}

/// 删除消息，只对自己（v3.2.4）。
#[tauri::command]
pub async fn chat_hide_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: HideChatMessagesRequest,
) -> ApiResult<HideChatMessagesResponse> {
    into_api(state.sync.chat_hide(&conversation_id, &payload).await)
}

/// 清空聊天记录，只对自己（v3.2.4）。
#[tauri::command]
pub async fn chat_clear_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<ClearChatResponse> {
    into_api(state.sync.chat_clear(&conversation_id).await)
}

/// 新消息卡片的当前内容（v3.2.4，提醒弹窗加载时读取）。
#[tauri::command]
pub fn chat_alert_snapshot(state: State<AppState>) -> ApiResult<ChatDigestView> {
    Ok(state.sync.chat_alerts().view())
}

/// 从新消息卡片打开会话（不传则打开最新的会话）。
#[tauri::command]
pub fn chat_alert_open(app: AppHandle, conversation_id: Option<String>) -> ApiResult<()> {
    crate::cloud::open_chat_from_alert(&app, conversation_id);
    Ok(())
}

/// 新消息卡片上的“忽略”。
#[tauri::command]
pub fn chat_alert_dismiss(state: State<AppState>) -> ApiResult<()> {
    state.sync.chat_alert_dismiss();
    Ok(())
}

/// 主窗口打开了某个会话：它的新消息不再提醒。
#[tauri::command]
pub fn chat_alert_mark_seen(state: State<AppState>, conversation_id: String) -> ApiResult<()> {
    state.sync.chat_alert_mark_seen(&conversation_id);
    Ok(())
}

#[tauri::command]
pub async fn chat_send_message(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: SendChatMessageRequest,
) -> ApiResult<ChatMessage> {
    into_api(state.sync.chat_send(&conversation_id, &payload).await)
}

#[tauri::command]
pub async fn chat_recall_message(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: i64,
) -> ApiResult<ChatMessage> {
    into_api(state.sync.chat_recall(&conversation_id, message_id).await)
}

#[tauri::command]
pub async fn chat_mark_read(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: MarkChatReadRequest,
) -> ApiResult<MarkChatReadResponse> {
    into_api(state.sync.chat_mark_read(&conversation_id, &payload).await)
}

#[tauri::command]
pub fn chat_get_preferences(state: State<AppState>) -> ApiResult<ChatPreferences> {
    into_api(state.sync.chat_preferences())
}

#[tauri::command]
pub fn chat_set_preferences(state: State<AppState>, preferences: ChatPreferences) -> ApiResult<()> {
    into_api(state.sync.set_chat_preferences(preferences))
}

/// 前端告知当前打开的会话（离开聊天页传空），用于决定新消息是否需要提醒。
#[tauri::command]
pub fn chat_set_active_conversation(
    state: State<AppState>,
    conversation_id: Option<String>,
) -> ApiResult<()> {
    state.sync.set_active_chat_conversation(conversation_id);
    Ok(())
}

/// 用系统默认浏览器打开聊天消息里的链接，只放行 `http(s)`。
#[tauri::command]
pub fn chat_open_link(url: String) -> ApiResult<()> {
    let url = web_url(&url)?;
    let mut command = if cfg!(target_os = "windows") {
        // 不经过命令行解释器，链接里的 `&` 等字符按原样传给协议处理程序。
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    command
        .arg(url.as_str())
        .spawn()
        .map_err(|e| format!("打开链接失败：{}", e))?;
    Ok(())
}

fn web_url(raw: &str) -> Result<reqwest::Url, String> {
    reqwest::Url::parse(raw.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| "只支持打开 http 或 https 链接".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_are_opened() {
        assert!(web_url("https://example.com/a?b=1&c=2").is_ok());
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "calc.exe", ""] {
            assert!(web_url(bad).is_err(), "{bad}");
        }
    }
}
