//! 在线聊天（v3.1.1）的客户端通信：REST 代理、SSE `chat` 事件分发与新消息提醒。
//!
//! 聊天数据不落本地库，界面状态由前端维护；这里只负责转发请求与事件，
//! 并在主窗口没盯着对应会话时按本机设置发系统通知。

use std::collections::HashMap;

use reqwest::Method;
use serde::{Deserialize, Serialize};
use task_reminder_core::chat::{
    AddChatFavoriteRequest, AddChatMembersRequest, ChatAttachment, ChatCall, ChatCallSession,
    ChatCallSignalRequest, ChatContact, ChatConversationChange, ChatConversationDetail,
    ChatConversationKind, ChatConversationSummary, ChatEventPayload, ChatFavorite,
    ChatFavoritePage, ChatMessage, ChatMessagePage, ChatMessageType, ChatPinnedMessage,
    ChatSearchPage, ClearChatResponse, CreateGroupChatRequest, HideChatMessagesRequest,
    HideChatMessagesResponse, MarkChatReadRequest, MarkChatReadResponse, OpenDirectChatRequest,
    SendChatMessageRequest, UpdateChatConversationRequest,
};
use task_reminder_core::kinds::AppMode;
use tauri::{AppHandle, Emitter, Manager, UserAttentionType};

use super::CloudSyncService;
use crate::chat_alert::{
    IncomingAlert, PlanInput, CHAT_LOCATE_EVENT, CHAT_OPEN_EVENT, HIDDEN_PREVIEW,
};
use crate::errors::AppError;
use crate::scheduler;
use crate::state::AppState;
use crate::windows::standalone::{focus_chat, open_standalone, CHAT_LABEL};

/// 转发给前端的聊天事件（载荷即 `ChatEventPayload`）。
pub const CHAT_EVENT: &str = "chat-event";
/// 实时连接（重新）建立或事件有丢失，前端需要补拉。
pub const CHAT_RESYNC_EVENT: &str = "chat-resync";
/// 全局快捷键“呼出聊天”时主窗口已在最前面（v3.2.14）：前端在聊天页时隐藏窗口，否则切到聊天页。
pub const CHAT_SHORTCUT_EVENT: &str = "chat-shortcut";
/// 请前端播放新消息提示音。
pub const CHAT_CHIME_EVENT: &str = "chat-chime";

const NOTIFICATION_BODY_CHARS: usize = 80;
/// 聊天请求遇到网络瞬断（连接被代理或 NAT 中途掐断、复用到失效的连接）时的重试次数（v3.2.5）。
/// 发送带 `clientMsgId`、服务端按它去重，重试不会产生重复消息。
const CHAT_MAX_RETRIES: usize = 2;

/// 本机的聊天提醒开关。`notification_enabled` 在 v3.2.4 起表示“新消息弹窗提醒”
/// （复用提醒弹窗）；系统通知改为跟随提醒设置中的“同时发送系统通知”。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPreferences {
    pub notification_enabled: bool,
    pub sound_enabled: bool,
    /// 弹出提醒与系统通知里是否显示消息内容（v3.2.19），默认只提示有新消息。
    #[serde(default)]
    pub show_content: bool,
    /// 从新消息提醒打开聊天时用主窗口（v3.2.21），默认打开独立聊天窗口。
    #[serde(default)]
    pub open_in_main: bool,
}

/// 服务端的聊天能力（v3.2.4）：是否开启聊天，以及支持的扩展（删除、搜索）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatServerInfo {
    pub enabled: bool,
    pub features: Vec<String>,
    /// v3.2.6：图片与文件的大小上限；旧服务端为空。
    pub file_limits: Option<task_reminder_core::chat::ChatFileLimits>,
}

impl Default for ChatPreferences {
    fn default() -> Self {
        Self {
            notification_enabled: true,
            sound_enabled: true,
            show_content: false,
            open_in_main: false,
        }
    }
}

#[derive(Default)]
pub(super) struct ChatRuntime {
    /// 前端当前打开的会话。
    active_conversation: Option<String>,
    standalone_conversation: Option<String>,
    /// 各会话的头像（私聊为对方、群聊为群头像），随会话列表更新，托盘闪动时用（v3.2.17）。
    avatars: HashMap<String, Option<String>>,
}

/// 判断是否提醒所需的本机状态。
struct AlertContext<'a> {
    current_user_id: &'a str,
    active_conversation: Option<&'a str>,
    window_focused: bool,
    quiet: bool,
}

#[derive(Debug, PartialEq, Eq)]
struct ChatAlert {
    conversation_id: String,
    kind: ChatConversationKind,
    /// 卡片与系统通知的标题：私聊为发送人，群聊为群名。
    name: String,
    /// 一行摘要：群聊带发送人。
    preview: String,
    message_id: i64,
    /// 图片消息的附件（v3.2.16），已被清理的不带。
    image: Option<ChatAttachment>,
    /// 未接来电的通话记录，不算消息内容，始终显示（v3.2.19）。
    is_call: bool,
}

/// 只有他人发来的普通消息才提醒；免打扰、勿扰时段、正在看该会话一律静默（合并与节流见 `chat_alert`）。
fn alert_for(payload: &ChatEventPayload, ctx: &AlertContext<'_>) -> Option<ChatAlert> {
    let ChatEventPayload::MessageCreated {
        conversation_id,
        conversation_kind,
        conversation_name,
        muted,
        message,
    } = payload
    else {
        return None;
    };
    // 通话记录（v3.2.17）：来电已有专门的窗口，只有没接到的才提醒。
    let answered_call = message.msg_type == ChatMessageType::Call
        && !message.call.is_some_and(|c| c.result.unanswered());
    if message.msg_type == ChatMessageType::System
        || answered_call
        || message.sender_id.as_deref() == Some(ctx.current_user_id)
        || *muted
        || ctx.quiet
    {
        return None;
    }
    if ctx.window_focused && ctx.active_conversation == Some(conversation_id.as_str()) {
        return None;
    }
    let summary = summarize(message);
    let (name, preview) = if *conversation_kind == ChatConversationKind::Direct {
        (message.sender_name.clone(), summary)
    } else {
        (
            conversation_name.clone(),
            format!("{}：{}", message.sender_name, summary),
        )
    };
    Some(ChatAlert {
        conversation_id: conversation_id.clone(),
        kind: *conversation_kind,
        name,
        preview,
        message_id: message.id,
        is_call: message.msg_type == ChatMessageType::Call,
        image: message
            .attachment
            .clone()
            .filter(|file| message.msg_type == ChatMessageType::Image && file.available),
    })
}

/// 要打开的会话（不指定时为最新的新消息），并收起卡片、停止闪动。
fn take_alert_target(state: &AppState, app: &AppHandle, id: Option<String>) -> Option<String> {
    let alerts = state.sync.chat_alerts();
    let target = id.or_else(|| alerts.latest_conversation());
    alerts.clear();
    alerts.publish(app);
    target
}

fn open_in_main(app: &AppHandle, target: Option<String>) {
    crate::tray::show_main(app);
    let _ = app.emit_to("main", CHAT_OPEN_EVENT, target);
}

/// 查看新消息（v3.2.4）：来自“新消息”卡片、闪动的托盘图标。
/// 默认打开独立聊天窗口，聊天设置里可以改为主窗口（v3.2.21）。
pub fn open_chat_from_alert(app: &AppHandle, conversation_id: Option<String>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let target = take_alert_target(&state, app, conversation_id);
    if state
        .sync
        .chat_preferences()
        .unwrap_or_default()
        .open_in_main
    {
        open_in_main(app, target);
        return;
    }
    // 调用方可能在主线程（托盘、同步命令），建窗口要放到别的线程。
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(err) = open_standalone(app.clone(), None, target.clone(), None).await {
            eprintln!("[chat] 打开独立聊天窗口失败，改用主窗口: {err}");
            open_in_main(&app, target);
        }
    });
}

/// 快捷键呼出聊天：有独立聊天窗口时用它，没有时用主窗口。
fn open_chat_from_shortcut(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let target = take_alert_target(&state, app, None);
    if !focus_chat(app, target.as_deref()) {
        open_in_main(app, target);
    }
}

/// 打开聊天并定位到一条消息（v3.2.18）。聊天页未必打开着该会话，所以由前端切换并滚动过去。
pub fn locate_chat_message(app: &AppHandle, conversation_id: &str, message_id: i64) {
    let label = if focus_chat(app, None) {
        CHAT_LABEL
    } else {
        crate::tray::show_main(app);
        "main"
    };
    let _ = app.emit_to(
        label,
        CHAT_LOCATE_EVENT,
        serde_json::json!({ "conversationId": conversation_id, "messageId": message_id }),
    );
}

/// 全局快捷键“呼出聊天”（v3.2.14）。聊天在最前面时隐藏，否则打开聊天（有未看的新消息时打开
/// 最新的会话）：优先独立聊天窗口；没有时用主窗口的聊天页。本地模式没有聊天，等同显示/隐藏主窗口。
pub fn toggle_chat(app: &AppHandle) {
    let cloud = app
        .try_state::<AppState>()
        .and_then(|state| state.db.load_settings().ok())
        .is_some_and(|settings| {
            settings.app_mode == AppMode::Cloud && !settings.cloud_user_id.trim().is_empty()
        });
    if !cloud {
        crate::tray::toggle_main(app);
        return;
    }
    let in_front = |label: &str| {
        app.get_webview_window(label).is_some_and(|window| {
            crate::tray::main_in_front(
                window.is_visible().unwrap_or(false),
                window.is_minimized().unwrap_or(false),
                window.is_focused().unwrap_or(false),
            )
        })
    };
    if app.get_webview_window(CHAT_LABEL).is_some() {
        if in_front(CHAT_LABEL) {
            if let Some(window) = app.get_webview_window(CHAT_LABEL) {
                crate::windows::hide(&window.as_ref().window());
            }
        } else {
            open_chat_from_shortcut(app);
        }
        return;
    }
    if in_front("main") {
        let _ = app.emit_to("main", CHAT_SHORTCUT_EVENT, ());
    } else {
        open_chat_from_shortcut(app);
    }
}

/// 通知正文：压成一行并截断。
fn summarize(message: &ChatMessage) -> String {
    if let Some(summary) =
        task_reminder_core::chat::attachment_summary(message.msg_type, &message.content)
    {
        return summary;
    }
    let line = message
        .content
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if line.is_empty() {
        return "发来一条新消息".to_string();
    }
    match line.char_indices().nth(NOTIFICATION_BODY_CHARS) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

/// 会话与账号 ID 会拼进请求路径，只接受服务端实际使用的字符。
pub(super) fn path_id(id: &str) -> Result<&str, AppError> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        Ok(id)
    } else {
        Err(AppError::Invalid("会话或账号标识无效".to_string()))
    }
}

fn conversation_path(id: &str, suffix: &str) -> Result<String, AppError> {
    Ok(format!(
        "/api/v1/chat/conversations/{}{}",
        path_id(id)?,
        suffix
    ))
}

/// 拉取消息的游标（v3.2.4 起含 `aroundId`）。
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageCursor {
    pub before_id: Option<i64>,
    pub after_id: Option<i64>,
    pub around_id: Option<i64>,
    pub limit: Option<i64>,
}

fn messages_path(id: &str, cursor: MessageCursor) -> Result<String, AppError> {
    let query: Vec<String> = [
        ("beforeId", cursor.before_id),
        ("afterId", cursor.after_id),
        ("aroundId", cursor.around_id),
        ("limit", cursor.limit),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| format!("{}={}", key, v)))
    .collect();
    let mut path = conversation_path(id, "/messages")?;
    if !query.is_empty() {
        path.push('?');
        path.push_str(&query.join("&"));
    }
    Ok(path)
}

/// 历史消息搜索路径：关键字按 URL 查询参数编码。
fn search_path(
    id: &str,
    keyword: &str,
    before_id: Option<i64>,
    limit: Option<i64>,
) -> Result<String, AppError> {
    let mut url =
        reqwest::Url::parse("http://localhost/").map_err(|e| AppError::System(e.to_string()))?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("q", keyword);
        if let Some(before) = before_id {
            pairs.append_pair("beforeId", &before.to_string());
        }
        if let Some(limit) = limit {
            pairs.append_pair("limit", &limit.to_string());
        }
    }
    Ok(format!(
        "{}?{}",
        conversation_path(id, "/messages/search")?,
        url.query().unwrap_or_default()
    ))
}

/// 收藏列表的筛选条件（v3.2.17）。
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteQuery {
    pub keyword: Option<String>,
    /// 消息类型：`text` / `image` / `file`。
    pub kind: Option<String>,
    pub before_id: Option<i64>,
    pub limit: Option<i64>,
}

fn favorites_path(query: &FavoriteQuery) -> Result<String, AppError> {
    let mut url =
        reqwest::Url::parse("http://localhost/").map_err(|e| AppError::System(e.to_string()))?;
    for (key, value) in [
        ("q", query.keyword.clone().filter(|q| !q.trim().is_empty())),
        ("kind", query.kind.clone().filter(|k| !k.is_empty())),
        ("beforeId", query.before_id.map(|id| id.to_string())),
        ("limit", query.limit.map(|limit| limit.to_string())),
    ] {
        if let Some(value) = value {
            url.query_pairs_mut().append_pair(key, &value);
        }
    }
    Ok(match url.query() {
        Some(query) => format!("/api/v1/chat/favorites?{query}"),
        None => "/api/v1/chat/favorites".to_string(),
    })
}

fn call_path(call_id: &str, action: &str) -> Result<String, AppError> {
    Ok(format!(
        "/api/v1/chat/calls/{}/{}",
        path_id(call_id)?,
        action
    ))
}

/// 会话显示的头像：私聊为对方，群聊为群头像。
fn conversation_avatar(item: &ChatConversationSummary) -> Option<String> {
    match &item.peer {
        Some(peer) => peer.avatar.clone(),
        None => item.avatar.clone(),
    }
}

impl CloudSyncService {
    pub(super) fn ensure_chat_session(&self) -> Result<(), AppError> {
        let settings = self.db.load_settings()?;
        if settings.app_mode != AppMode::Cloud || settings.cloud_user_id.trim().is_empty() {
            return Err(AppError::Invalid(
                "聊天仅在云端模式并登录后可用".to_string(),
            ));
        }
        Ok(())
    }

    /// 可安全重发的聊天请求（读取、带 `clientMsgId` 的发送、已读、撤回、删除等）。
    async fn chat_json<B: Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, AppError> {
        self.ensure_chat_session()?;
        self.authed_json_with_options(
            method,
            path,
            body,
            super::DEFAULT_REQUEST_TIMEOUT,
            CHAT_MAX_RETRIES,
        )
        .await
    }

    /// 重发会产生副作用的聊天请求（建群）：不重试。
    async fn chat_json_once<B: Serialize, R: serde::de::DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<&B>,
    ) -> Result<R, AppError> {
        self.ensure_chat_session()?;
        self.authed_json(method, path, body).await
    }

    async fn chat_get<R: serde::de::DeserializeOwned>(&self, path: &str) -> Result<R, AppError> {
        self.chat_json(Method::GET, path, None::<&()>).await
    }

    async fn chat_delete(&self, path: &str) -> Result<(), AppError> {
        self.ensure_chat_session()?;
        self.authed_empty(Method::DELETE, path).await
    }

    /// 服务端是否提供聊天及支持的扩展：旧版本或关闭了 `CHAT_ENABLED` 的服务 `enabled` 为 `false`。
    pub async fn chat_available(&self) -> Result<ChatServerInfo, AppError> {
        self.ensure_chat_session()?;
        let base = self.server_base_url()?;
        let health = self.test_connection(&base).await?;
        Ok(ChatServerInfo {
            enabled: health.chat_enabled,
            features: health.chat_features,
            file_limits: health.chat_file_limits,
        })
    }

    pub async fn chat_contacts(&self) -> Result<Vec<ChatContact>, AppError> {
        self.chat_get("/api/v1/chat/contacts").await
    }

    pub async fn chat_conversations(&self) -> Result<Vec<ChatConversationSummary>, AppError> {
        let list: Vec<ChatConversationSummary> =
            self.chat_get("/api/v1/chat/conversations").await?;
        let avatars = list
            .iter()
            .map(|item| (item.id.clone(), conversation_avatar(item)))
            .collect();
        self.chat.lock().unwrap_or_else(|e| e.into_inner()).avatars = avatars;
        Ok(list)
    }

    pub async fn chat_conversation(&self, id: &str) -> Result<ChatConversationDetail, AppError> {
        self.chat_get(&conversation_path(id, "")?).await
    }

    pub async fn chat_open_direct(
        &self,
        request: &OpenDirectChatRequest,
    ) -> Result<ChatConversationSummary, AppError> {
        self.chat_json(
            Method::POST,
            "/api/v1/chat/conversations/direct",
            Some(request),
        )
        .await
    }

    pub async fn chat_create_group(
        &self,
        request: &CreateGroupChatRequest,
    ) -> Result<ChatConversationSummary, AppError> {
        self.chat_json_once(
            Method::POST,
            "/api/v1/chat/conversations/group",
            Some(request),
        )
        .await
    }

    pub async fn chat_update_conversation(
        &self,
        id: &str,
        request: &UpdateChatConversationRequest,
    ) -> Result<ChatConversationSummary, AppError> {
        self.chat_json(Method::PATCH, &conversation_path(id, "")?, Some(request))
            .await
    }

    pub async fn chat_add_members(
        &self,
        id: &str,
        request: &AddChatMembersRequest,
    ) -> Result<ChatConversationDetail, AppError> {
        self.chat_json(
            Method::POST,
            &conversation_path(id, "/members")?,
            Some(request),
        )
        .await
    }

    /// 退群（本人）或移出成员（群主）。
    pub async fn chat_remove_member(&self, id: &str, user_id: &str) -> Result<(), AppError> {
        let suffix = format!("/members/{}", path_id(user_id)?);
        self.chat_delete(&conversation_path(id, &suffix)?).await
    }

    pub async fn chat_dissolve_group(&self, id: &str) -> Result<(), AppError> {
        self.chat_delete(&conversation_path(id, "")?).await
    }

    pub async fn chat_messages(
        &self,
        id: &str,
        cursor: MessageCursor,
    ) -> Result<ChatMessagePage, AppError> {
        self.chat_get(&messages_path(id, cursor)?).await
    }

    /// 历史消息搜索（v3.2.4），最新的在前。
    pub async fn chat_search(
        &self,
        id: &str,
        keyword: &str,
        before_id: Option<i64>,
        limit: Option<i64>,
    ) -> Result<ChatSearchPage, AppError> {
        self.chat_get(&search_path(id, keyword, before_id, limit)?)
            .await
    }

    /// 删除消息，默认只对自己（v3.2.4），`for_everyone` 时从所有成员的聊天记录中删除。
    pub async fn chat_hide(
        &self,
        id: &str,
        request: &HideChatMessagesRequest,
    ) -> Result<HideChatMessagesResponse, AppError> {
        self.chat_json(
            Method::POST,
            &conversation_path(id, "/messages/hide")?,
            Some(request),
        )
        .await
    }

    /// 清空聊天记录，只对自己（v3.2.4）。
    pub async fn chat_clear(&self, id: &str) -> Result<ClearChatResponse, AppError> {
        let response: ClearChatResponse = self
            .chat_json(Method::POST, &conversation_path(id, "/clear")?, None::<&()>)
            .await?;
        self.chat_alert_mark_seen(id);
        Ok(response)
    }

    pub async fn chat_send(
        &self,
        id: &str,
        request: &SendChatMessageRequest,
    ) -> Result<ChatMessage, AppError> {
        self.chat_json(
            Method::POST,
            &conversation_path(id, "/messages")?,
            Some(request),
        )
        .await
    }

    pub async fn chat_recall(&self, id: &str, message_id: i64) -> Result<ChatMessage, AppError> {
        let suffix = format!("/messages/{}/recall", message_id);
        self.chat_json(Method::POST, &conversation_path(id, &suffix)?, None::<&()>)
            .await
    }

    /// 会话内置顶的消息，最近置顶的在前（v3.2.17）。
    pub async fn chat_pins(&self, id: &str) -> Result<Vec<ChatPinnedMessage>, AppError> {
        self.chat_get(&conversation_path(id, "/pins")?).await
    }

    /// 置顶或取消置顶一条消息（v3.2.17）。
    pub async fn chat_set_pin(
        &self,
        id: &str,
        message_id: i64,
        pinned: bool,
    ) -> Result<(), AppError> {
        self.ensure_chat_session()?;
        let path = conversation_path(id, &format!("/messages/{}/pin", message_id))?;
        let method = if pinned { Method::PUT } else { Method::DELETE };
        self.authed_empty(method, &path).await
    }

    /// 收藏列表（v3.2.17），最近收藏的在前。
    pub async fn chat_favorites(
        &self,
        query: &FavoriteQuery,
    ) -> Result<ChatFavoritePage, AppError> {
        self.chat_get(&favorites_path(query)?).await
    }

    pub async fn chat_add_favorite(
        &self,
        request: &AddChatFavoriteRequest,
    ) -> Result<ChatFavorite, AppError> {
        self.chat_json(Method::POST, "/api/v1/chat/favorites", Some(request))
            .await
    }

    pub async fn chat_remove_favorite(&self, favorite_id: i64) -> Result<(), AppError> {
        self.chat_delete(&format!("/api/v1/chat/favorites/{}", favorite_id))
            .await
    }

    /// 发起语音通话（v3.2.17）。重发会再呼叫一次，不重试。
    pub async fn chat_start_call(&self, id: &str) -> Result<ChatCallSession, AppError> {
        self.chat_json_once(Method::POST, &conversation_path(id, "/calls")?, None::<&()>)
            .await
    }

    /// 正在呼叫本人、还没接听的通话；没有时为空。
    pub async fn chat_ringing_call(&self) -> Result<Option<ChatCall>, AppError> {
        self.chat_get("/api/v1/chat/calls/ringing").await
    }

    pub async fn chat_accept_call(&self, call_id: &str) -> Result<ChatCallSession, AppError> {
        self.chat_json_once(Method::POST, &call_path(call_id, "accept")?, None::<&()>)
            .await
    }

    pub async fn chat_signal_call(
        &self,
        call_id: &str,
        request: &ChatCallSignalRequest,
    ) -> Result<(), AppError> {
        self.ensure_chat_session()?;
        let path = call_path(call_id, "signal")?;
        let resp = self
            .authed_send(|client, base, token| {
                client
                    .post(format!("{}{}", base, path))
                    .bearer_auth(token)
                    .json(request)
            })
            .await?;
        if resp.status().is_success() {
            Ok(())
        } else {
            Err(super::status_to_error(resp).await)
        }
    }

    /// 通话心跳；返回 `false` 表示服务端已经结束了这通电话。
    pub async fn chat_ping_call(&self, call_id: &str) -> Result<bool, AppError> {
        self.ensure_chat_session()?;
        let path = call_path(call_id, "ping")?;
        let resp = self
            .authed_send(|client, base, token| {
                client.post(format!("{}{}", base, path)).bearer_auth(token)
            })
            .await?;
        match resp.status() {
            status if status.is_success() => Ok(true),
            reqwest::StatusCode::NOT_FOUND => Ok(false),
            _ => Err(super::status_to_error(resp).await),
        }
    }

    /// 挂断、拒绝或取消呼叫，重复调用没有影响。
    pub async fn chat_hang_up(&self, call_id: &str) -> Result<(), AppError> {
        self.ensure_chat_session()?;
        self.authed_empty(Method::POST, &call_path(call_id, "hangup")?)
            .await
    }

    pub async fn chat_mark_read(
        &self,
        id: &str,
        request: &MarkChatReadRequest,
    ) -> Result<MarkChatReadResponse, AppError> {
        let response = self
            .chat_json(
                Method::POST,
                &conversation_path(id, "/read")?,
                Some(request),
            )
            .await?;
        self.chat_alert_mark_seen(id);
        Ok(response)
    }

    pub fn chat_alerts(&self) -> &crate::chat_alert::ChatAlertCenter {
        &self.chat_alerts
    }

    /// 某个会话的新消息已经看过：从“新消息”卡片中移除，没有剩余时停止闪动。
    pub fn chat_alert_mark_seen(&self, conversation_id: &str) {
        if self.chat_alerts.mark_seen(conversation_id) {
            self.chat_alerts.publish(&self.app);
        }
    }

    /// 用户点了卡片上的“忽略”：清空、收起并进入冷却。
    pub fn chat_alert_dismiss(&self) {
        self.chat_alerts.dismiss();
        self.chat_alerts.publish(&self.app);
    }

    pub fn chat_preferences(&self) -> Result<ChatPreferences, AppError> {
        self.db.chat_preferences()
    }

    pub fn set_chat_preferences(&self, prefs: ChatPreferences) -> Result<(), AppError> {
        self.db.save_chat_preferences(prefs)?;
        // 关掉显示内容时，已经弹出的卡片也立即收起内容（v3.2.19）。
        if !prefs.show_content && self.chat_alerts.hide_content() {
            self.chat_alerts.publish(&self.app);
        }
        let _ = self.app.emit("chat-preferences", prefs);
        Ok(())
    }

    pub fn set_active_chat_conversation(&self, label: &str, id: Option<String>) {
        let mut runtime = self.chat.lock().unwrap_or_else(|e| e.into_inner());
        match label {
            "main" => runtime.active_conversation = id,
            CHAT_LABEL => runtime.standalone_conversation = id,
            _ => {}
        }
    }

    /// 正在最前面、且打开了会话的聊天窗口（v3.2.16）：用全局快捷键截图时把图放进它的输入框。
    pub fn focused_chat_window(&self) -> Option<&'static str> {
        let focused = |label: &str| {
            self.app.get_webview_window(label).is_some_and(|window| {
                window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
            })
        };
        let (main, standalone) = {
            let runtime = self.chat.lock().unwrap_or_else(|e| e.into_inner());
            (
                runtime.active_conversation.is_some(),
                runtime.standalone_conversation.is_some(),
            )
        };
        if standalone && focused(CHAT_LABEL) {
            Some(CHAT_LABEL)
        } else if main && focused("main") {
            Some("main")
        } else {
            None
        }
    }

    /// 会话头像。新建的会话还不在缓存里时返回空，并在后台更新，供之后的提醒使用。
    fn conversation_avatar(&self, conversation_id: &str) -> Option<String> {
        let known = self
            .chat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .avatars
            .get(conversation_id)
            .cloned();
        known.unwrap_or_else(|| {
            let sync = self.clone();
            let id = conversation_id.to_string();
            tauri::async_runtime::spawn(async move {
                let Ok(list) = sync.chat_conversations().await else {
                    return;
                };
                let avatar = list
                    .iter()
                    .find(|item| item.id == id)
                    .and_then(conversation_avatar);
                if avatar.is_some() && sync.chat_alerts.set_avatar(&id, avatar) {
                    sync.chat_alerts.publish(&sync.app);
                }
            });
            None
        })
    }

    /// 账号或运行模式变化时丢弃聊天的内存状态。
    pub(super) fn reset_chat_runtime(&self) {
        *self.chat.lock().unwrap_or_else(|e| e.into_inner()) = ChatRuntime::default();
        if let Some(state) = self.app.try_state::<AppState>() {
            state.call.reset();
        }
        self.chat_alerts.reset();
        self.chat_alerts.publish(&self.app);
    }

    pub(super) fn emit_chat_resync(&self) {
        let _ = self.app.emit(CHAT_RESYNC_EVENT, ());
        // 断线期间可能错过来电（v3.2.17）。
        if let Some(state) = self.app.try_state::<AppState>() {
            state.call.check_ringing();
        }
    }

    /// 处理一条 SSE `event: chat`。解析不了的载荷（更新版本的事件类型）直接忽略。
    pub(super) fn dispatch_chat_event(&self, data: &str) {
        let Ok(payload) = serde_json::from_str::<ChatEventPayload>(data) else {
            return;
        };
        // 通话事件（v3.2.17）只交给通话窗口。
        if crate::call::is_call_event(&payload) {
            if let Some(state) = self.app.try_state::<AppState>() {
                state.call.handle_event(payload);
            }
            return;
        }
        let _ = self.app.emit(CHAT_EVENT, &payload);
        match &payload {
            // 在其他设备上读过或清空了：这些消息不再提醒。
            ChatEventPayload::ConversationRead {
                conversation_id,
                user_id,
                ..
            } => {
                let me = self.db.load_settings().map(|s| s.cloud_user_id);
                if me.is_ok_and(|me| &me == user_id) {
                    self.chat_alert_mark_seen(conversation_id);
                }
            }
            ChatEventPayload::MessageRecalled {
                conversation_id,
                message_id,
                ..
            } if self.chat_alerts.retract(conversation_id, *message_id) => {
                self.chat_alerts.publish(&self.app);
            }
            ChatEventPayload::MessagesHidden {
                conversation_id,
                message_ids,
                ..
            } if self.chat_alerts.forget(conversation_id, message_ids) => {
                self.chat_alerts.publish(&self.app);
            }
            ChatEventPayload::ConversationCleared {
                conversation_id, ..
            } => self.chat_alert_mark_seen(conversation_id),
            ChatEventPayload::ConversationUpdated {
                conversation_id,
                change: ChatConversationChange::Removed | ChatConversationChange::Dissolved,
            } => self.chat_alert_mark_seen(conversation_id),
            _ => {}
        }
        if let Err(err) = self.alert_new_message(&payload) {
            eprintln!("[chat] 新消息提醒失败: {}", err);
        }
    }

    fn alert_new_message(&self, payload: &ChatEventPayload) -> Result<(), AppError> {
        let ChatEventPayload::MessageCreated { .. } = payload else {
            return Ok(());
        };
        let settings = self.db.load_settings()?;
        let prefs = self.db.chat_preferences()?;
        let main = self.app.get_webview_window("main");
        let chat = self.app.get_webview_window(CHAT_LABEL);
        let chat_focused = chat.as_ref().is_some_and(|window| {
            window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
        });
        let window_focused = chat_focused
            || main.as_ref().is_some_and(|window| {
                window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
            });
        let alert = {
            let runtime = self.chat.lock().unwrap_or_else(|e| e.into_inner());
            alert_for(
                payload,
                &AlertContext {
                    current_user_id: &settings.cloud_user_id,
                    active_conversation: if chat_focused {
                        runtime.standalone_conversation.as_deref()
                    } else {
                        runtime.active_conversation.as_deref()
                    },
                    window_focused,
                    quiet: crate::quiet_hours::is_quiet_now(&settings),
                },
            )
        };
        let Some(alert) = alert else {
            return Ok(());
        };
        let (plan, native) = self.chat_alerts.record(
            &IncomingAlert {
                conversation_id: &alert.conversation_id,
                name: &alert.name,
                kind: alert.kind,
                preview: if prefs.show_content || alert.is_call {
                    &alert.preview
                } else {
                    HIDDEN_PREVIEW
                },
                message_id: alert.message_id,
                image: alert.image.as_ref().filter(|_| prefs.show_content),
                avatar: self.conversation_avatar(&alert.conversation_id).as_deref(),
            },
            PlanInput {
                window_focused,
                popup_enabled: prefs.notification_enabled,
                sound_enabled: prefs.sound_enabled,
                native_enabled: settings.native_notification_enabled,
                popup_visible: false,
                in_cooldown: false,
                since_sound: None,
                since_native: None,
            },
        );
        if plan.sound {
            let _ = self.app.emit(CHAT_CHIME_EVENT, &alert.conversation_id);
        }
        if !plan.record {
            return Ok(());
        }
        if plan.show_popup {
            // 创建与展示窗口要等主线程，放到独立线程里；先让弹窗就位再广播摘要，
            // 避免隐藏中的弹窗提前收到事件在前端抢先 show()，在 Mac 上绕过非激活面板置顶。
            let app = self.app.clone();
            std::thread::spawn(move || {
                if let Err(err) = scheduler::show_chat_popup(&app) {
                    eprintln!("[chat] 显示新消息卡片失败: {}", err);
                }
                if let Some(state) = app.try_state::<AppState>() {
                    state.sync.chat_alerts().publish(&app);
                }
            });
        } else {
            self.chat_alerts.publish(&self.app);
        }
        if let Some((title, body)) = native {
            scheduler::send_native_notification(&self.app, &title, &body);
        }
        // 主窗口不在前台时让任务栏按钮闪烁，直到用户切回来。
        if let Some(window) = chat.filter(|w| w.is_visible().unwrap_or(false)).or(main) {
            if !window_focused {
                let _ = window.request_user_attention(Some(UserAttentionType::Informational));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use task_reminder_core::chat::{ChatCallRecord, ChatCallResult};

    fn message_from(sender: &str, content: &str) -> ChatMessage {
        ChatMessage {
            id: 1,
            conversation_id: "c1".to_string(),
            sender_id: Some(sender.to_string()),
            sender_name: "张三".to_string(),
            msg_type: ChatMessageType::Text,
            content: content.to_string(),
            reply_to_id: None,
            reply_to: None,
            client_msg_id: None,
            attachment: None,
            created_at: "2026-12-03T01:00:00.000Z".to_string(),
            recalled_at: None,
            recalled_by: None,
            call: None,
        }
    }

    fn created(kind: ChatConversationKind, muted: bool, message: ChatMessage) -> ChatEventPayload {
        ChatEventPayload::MessageCreated {
            conversation_id: "c1".to_string(),
            conversation_kind: kind,
            conversation_name: "项目组".to_string(),
            muted,
            message: Box::new(message),
        }
    }

    fn context() -> AlertContext<'static> {
        AlertContext {
            current_user_id: "me",
            active_conversation: None,
            window_focused: false,
            quiet: false,
        }
    }

    #[test]
    fn titles_depend_on_the_conversation_kind() {
        let direct = created(
            ChatConversationKind::Direct,
            false,
            message_from("u2", "在吗\n  看下这个"),
        );
        let alert = alert_for(&direct, &context()).unwrap();
        assert_eq!(alert.name, "张三");
        assert_eq!(alert.preview, "在吗 看下这个");

        let group = created(
            ChatConversationKind::Group,
            false,
            message_from("u2", &"长".repeat(200)),
        );
        let alert = alert_for(&group, &context()).unwrap();
        assert_eq!(alert.name, "项目组");
        assert_eq!(alert.preview, format!("张三：{}…", "长".repeat(80)));
    }

    #[test]
    fn image_messages_carry_their_attachment_for_the_thumbnail() {
        let mut message = message_from("u2", "截图.png");
        message.msg_type = ChatMessageType::Image;
        message.attachment = Some(ChatAttachment {
            id: "f1".to_string(),
            name: "截图.png".to_string(),
            size: 10,
            mime: "image/png".to_string(),
            sha256: "a".repeat(64),
            thumbnail_sha256: None,
            available: true,
        });
        let event = created(ChatConversationKind::Group, false, message.clone());
        let alert = alert_for(&event, &context()).unwrap();
        assert_eq!(alert.preview, "张三：[图片]");
        assert_eq!(alert.image, message.attachment);

        message.attachment.as_mut().unwrap().available = false;
        let event = created(ChatConversationKind::Group, false, message);
        assert!(alert_for(&event, &context()).unwrap().image.is_none());
    }

    #[test]
    fn own_system_muted_and_quiet_messages_stay_silent() {
        let incoming = created(ChatConversationKind::Group, false, message_from("u2", "hi"));
        let own = created(ChatConversationKind::Group, false, message_from("me", "hi"));
        assert!(alert_for(&own, &context()).is_none());

        let mut system = message_from("u2", "张三 加入了群聊");
        system.msg_type = ChatMessageType::System;
        let system = created(ChatConversationKind::Group, false, system);
        assert!(alert_for(&system, &context()).is_none());

        let muted = created(ChatConversationKind::Group, true, message_from("u2", "hi"));
        assert!(alert_for(&muted, &context()).is_none());

        let quiet = AlertContext {
            quiet: true,
            ..context()
        };
        assert!(alert_for(&incoming, &quiet).is_none());
        assert!(alert_for(&incoming, &context()).is_some());
    }

    #[test]
    fn only_unanswered_calls_alert() {
        let call = |result| {
            let mut message = message_from("u2", "语音通话 未接听");
            message.msg_type = ChatMessageType::Call;
            message.call = Some(ChatCallRecord {
                result,
                duration_seconds: 0,
            });
            created(ChatConversationKind::Direct, false, message)
        };
        let missed = alert_for(&call(ChatCallResult::Missed), &context()).unwrap();
        assert_eq!(missed.preview, "[语音通话 未接听]");
        assert!(alert_for(&call(ChatCallResult::Cancelled), &context()).is_some());
        assert!(alert_for(&call(ChatCallResult::Completed), &context()).is_none());
        assert!(alert_for(&call(ChatCallResult::Declined), &context()).is_none());
    }

    #[test]
    fn favorite_and_call_paths_are_encoded() {
        let query = FavoriteQuery {
            keyword: Some("a&b".to_string()),
            kind: Some("image".to_string()),
            before_id: Some(3),
            limit: None,
        };
        assert_eq!(
            favorites_path(&query).unwrap(),
            "/api/v1/chat/favorites?q=a%26b&kind=image&beforeId=3"
        );
        assert_eq!(
            favorites_path(&FavoriteQuery::default()).unwrap(),
            "/api/v1/chat/favorites"
        );
        assert_eq!(
            call_path("a-1", "ping").unwrap(),
            "/api/v1/chat/calls/a-1/ping"
        );
        assert!(call_path("../x", "ping").is_err());
    }

    #[test]
    fn only_a_focused_window_on_that_conversation_suppresses() {
        let incoming = created(ChatConversationKind::Group, false, message_from("u2", "hi"));
        let watching = AlertContext {
            active_conversation: Some("c1"),
            window_focused: true,
            ..context()
        };
        assert!(alert_for(&incoming, &watching).is_none());
        let hidden = AlertContext {
            active_conversation: Some("c1"),
            ..context()
        };
        assert!(alert_for(&incoming, &hidden).is_some());
        let elsewhere = AlertContext {
            active_conversation: Some("c2"),
            window_focused: true,
            ..context()
        };
        assert!(alert_for(&incoming, &elsewhere).is_some());
    }

    #[test]
    fn request_paths_are_built_from_checked_ids() {
        assert_eq!(
            messages_path(
                "public-lobby",
                MessageCursor {
                    after_id: Some(7),
                    limit: Some(100),
                    ..MessageCursor::default()
                }
            )
            .unwrap(),
            "/api/v1/chat/conversations/public-lobby/messages?afterId=7&limit=100"
        );
        assert_eq!(
            messages_path(
                "c1",
                MessageCursor {
                    around_id: Some(42),
                    ..MessageCursor::default()
                }
            )
            .unwrap(),
            "/api/v1/chat/conversations/c1/messages?aroundId=42"
        );
        assert_eq!(
            messages_path("c1", MessageCursor::default()).unwrap(),
            "/api/v1/chat/conversations/c1/messages"
        );
        assert_eq!(
            search_path("c1", "发布 100%&x=1", Some(9), Some(20)).unwrap(),
            "/api/v1/chat/conversations/c1/messages/search?q=%E5%8F%91%E5%B8%83+100%25%26x%3D1&beforeId=9&limit=20"
        );
        assert!(conversation_path("../../admin/users", "").is_err());
        assert!(conversation_path("a?b", "").is_err());
        assert!(path_id("").is_err());
    }
}
