//! 在线聊天（v3.1.1）的客户端通信：REST 代理、SSE `chat` 事件分发与新消息提醒。
//!
//! 聊天数据不落本地库，界面状态由前端维护；这里只负责转发请求与事件，
//! 并在主窗口没盯着对应会话时按本机设置发系统通知。

use reqwest::Method;
use serde::{Deserialize, Serialize};
use task_reminder_core::chat::{
    AddChatMembersRequest, ChatAttachment, ChatContact, ChatConversationChange,
    ChatConversationDetail, ChatConversationKind, ChatConversationSummary, ChatEventPayload,
    ChatMessage, ChatMessagePage, ChatMessageType, ChatSearchPage, ClearChatResponse,
    CreateGroupChatRequest, HideChatMessagesRequest, HideChatMessagesResponse, MarkChatReadRequest,
    MarkChatReadResponse, OpenDirectChatRequest, SendChatMessageRequest,
    UpdateChatConversationRequest,
};
use task_reminder_core::kinds::AppMode;
use tauri::{AppHandle, Emitter, Manager, UserAttentionType};

use super::CloudSyncService;
use crate::chat_alert::{IncomingAlert, PlanInput, CHAT_OPEN_EVENT};
use crate::errors::AppError;
use crate::scheduler;
use crate::state::AppState;
use crate::windows::standalone::{focus_chat, CHAT_LABEL};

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
        }
    }
}

#[derive(Default)]
pub(super) struct ChatRuntime {
    /// 前端当前打开的会话。
    active_conversation: Option<String>,
    standalone_conversation: Option<String>,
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
    if message.msg_type == ChatMessageType::System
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
        image: message
            .attachment
            .clone()
            .filter(|file| message.msg_type == ChatMessageType::Image && file.available),
    })
}

/// 打开聊天中的某个会话（v3.2.4）：来自“新消息”卡片、闪动的托盘图标。
/// 收起卡片、停止闪动，优先复用独立聊天窗口。
pub fn open_chat_from_alert(app: &AppHandle, conversation_id: Option<String>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let alerts = state.sync.chat_alerts();
    let target = conversation_id.or_else(|| alerts.latest_conversation());
    alerts.clear();
    alerts.publish(app);
    if !focus_chat(app, target.as_deref()) {
        crate::tray::show_main(app);
        let _ = app.emit_to("main", CHAT_OPEN_EVENT, target);
    }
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
                let _ = window.hide();
            }
        } else {
            open_chat_from_alert(app, None);
        }
        return;
    }
    if in_front("main") {
        let _ = app.emit_to("main", CHAT_SHORTCUT_EVENT, ());
    } else {
        open_chat_from_alert(app, None);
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
        self.chat_get("/api/v1/chat/conversations").await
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

    /// 删除消息，只对自己（v3.2.4）。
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

    /// 账号或运行模式变化时丢弃聊天的内存状态。
    pub(super) fn reset_chat_runtime(&self) {
        *self.chat.lock().unwrap_or_else(|e| e.into_inner()) = ChatRuntime::default();
        self.chat_alerts.reset();
        self.chat_alerts.publish(&self.app);
    }

    pub(super) fn emit_chat_resync(&self) {
        let _ = self.app.emit(CHAT_RESYNC_EVENT, ());
    }

    /// 处理一条 SSE `event: chat`。解析不了的载荷（更新版本的事件类型）直接忽略。
    pub(super) fn dispatch_chat_event(&self, data: &str) {
        let Ok(payload) = serde_json::from_str::<ChatEventPayload>(data) else {
            return;
        };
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
                preview: &alert.preview,
                message_id: alert.message_id,
                image: alert.image.as_ref(),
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
        self.chat_alerts.publish(&self.app);
        if plan.show_popup {
            // 创建窗口要等主线程，放到独立线程里。
            let app = self.app.clone();
            std::thread::spawn(move || {
                if let Err(err) = scheduler::show_chat_popup(&app) {
                    eprintln!("[chat] 显示新消息卡片失败: {}", err);
                }
            });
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
