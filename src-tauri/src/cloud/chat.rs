//! 在线聊天（v3.1.1）的客户端通信：REST 代理、SSE `chat` 事件分发与新消息提醒。
//!
//! 聊天数据不落本地库，界面状态由前端维护；这里只负责转发请求与事件，
//! 并在主窗口没盯着对应会话时按本机设置发系统通知。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use reqwest::Method;
use serde::{Deserialize, Serialize};
use task_reminder_core::chat::{
    AddChatMembersRequest, ChatContact, ChatConversationDetail, ChatConversationKind,
    ChatConversationSummary, ChatEventPayload, ChatMessage, ChatMessagePage, ChatMessageType,
    CreateGroupChatRequest, MarkChatReadRequest, MarkChatReadResponse, OpenDirectChatRequest,
    SendChatMessageRequest, UpdateChatConversationRequest,
};
use task_reminder_core::kinds::AppMode;
use tauri::{Emitter, Manager};

use super::CloudSyncService;
use crate::errors::AppError;
use crate::scheduler;

/// 转发给前端的聊天事件（载荷即 `ChatEventPayload`）。
pub const CHAT_EVENT: &str = "chat-event";
/// 实时连接（重新）建立或事件有丢失，前端需要补拉。
pub const CHAT_RESYNC_EVENT: &str = "chat-resync";
/// 请前端播放新消息提示音。
pub const CHAT_CHIME_EVENT: &str = "chat-chime";

/// 同一会话在这段时间内只提醒一次。
const ALERT_THROTTLE: Duration = Duration::from_secs(3);
const NOTIFICATION_BODY_CHARS: usize = 80;

/// 本机的聊天提醒开关。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPreferences {
    pub notification_enabled: bool,
    pub sound_enabled: bool,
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
    last_alert: HashMap<String, Instant>,
}

/// 判断是否提醒所需的本机状态。
struct AlertContext<'a> {
    current_user_id: &'a str,
    active_conversation: Option<&'a str>,
    window_focused: bool,
    quiet: bool,
    prefs: ChatPreferences,
    since_last_alert: Option<Duration>,
}

#[derive(Debug, PartialEq, Eq)]
struct ChatAlert {
    conversation_id: String,
    title: String,
    body: String,
    notify: bool,
    sound: bool,
}

/// 只有他人发来的普通消息才提醒；免打扰、勿扰时段、正在看该会话、节流期内一律静默。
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
    if ctx
        .since_last_alert
        .is_some_and(|elapsed| elapsed < ALERT_THROTTLE)
    {
        return None;
    }
    if !ctx.prefs.notification_enabled && !ctx.prefs.sound_enabled {
        return None;
    }
    let summary = summarize(message);
    let (title, body) = if *conversation_kind == ChatConversationKind::Direct {
        (message.sender_name.clone(), summary)
    } else {
        (
            conversation_name.clone(),
            format!("{}：{}", message.sender_name, summary),
        )
    };
    Some(ChatAlert {
        conversation_id: conversation_id.clone(),
        title,
        body,
        notify: ctx.prefs.notification_enabled,
        sound: ctx.prefs.sound_enabled,
    })
}

/// 通知正文：压成一行并截断。
fn summarize(message: &ChatMessage) -> String {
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
fn path_id(id: &str) -> Result<&str, AppError> {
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

fn messages_path(
    id: &str,
    before_id: Option<i64>,
    after_id: Option<i64>,
    limit: Option<i64>,
) -> Result<String, AppError> {
    let query: Vec<String> = [
        ("beforeId", before_id),
        ("afterId", after_id),
        ("limit", limit),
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

impl CloudSyncService {
    fn ensure_chat_session(&self) -> Result<(), AppError> {
        let settings = self.db.load_settings()?;
        if settings.app_mode != AppMode::Cloud || settings.cloud_user_id.trim().is_empty() {
            return Err(AppError::Invalid(
                "聊天仅在云端模式并登录后可用".to_string(),
            ));
        }
        Ok(())
    }

    async fn chat_json<B: Serialize, R: serde::de::DeserializeOwned>(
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

    /// 服务端是否提供聊天：旧版本或关闭了 `CHAT_ENABLED` 的服务返回 `false`。
    pub async fn chat_available(&self) -> Result<bool, AppError> {
        self.ensure_chat_session()?;
        let base = self.server_base_url()?;
        Ok(self.test_connection(&base).await?.chat_enabled)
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
        self.chat_json(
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
        before_id: Option<i64>,
        after_id: Option<i64>,
        limit: Option<i64>,
    ) -> Result<ChatMessagePage, AppError> {
        self.chat_get(&messages_path(id, before_id, after_id, limit)?)
            .await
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
        self.chat_json(
            Method::POST,
            &conversation_path(id, "/read")?,
            Some(request),
        )
        .await
    }

    pub fn chat_preferences(&self) -> Result<ChatPreferences, AppError> {
        self.db.chat_preferences()
    }

    pub fn set_chat_preferences(&self, prefs: ChatPreferences) -> Result<(), AppError> {
        self.db.save_chat_preferences(prefs)
    }

    pub fn set_active_chat_conversation(&self, id: Option<String>) {
        self.chat
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_conversation = id;
    }

    /// 账号或运行模式变化时丢弃聊天的内存状态。
    pub(super) fn reset_chat_runtime(&self) {
        *self.chat.lock().unwrap_or_else(|e| e.into_inner()) = ChatRuntime::default();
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
        if let Err(err) = self.alert_new_message(&payload) {
            eprintln!("[chat] 新消息提醒失败: {}", err);
        }
    }

    fn alert_new_message(&self, payload: &ChatEventPayload) -> Result<(), AppError> {
        let ChatEventPayload::MessageCreated {
            conversation_id, ..
        } = payload
        else {
            return Ok(());
        };
        let settings = self.db.load_settings()?;
        let prefs = self.db.chat_preferences()?;
        let window_focused = self.app.get_webview_window("main").is_some_and(|window| {
            window.is_visible().unwrap_or(false) && window.is_focused().unwrap_or(false)
        });
        let alert = {
            let mut runtime = self.chat.lock().unwrap_or_else(|e| e.into_inner());
            let alert = alert_for(
                payload,
                &AlertContext {
                    current_user_id: &settings.cloud_user_id,
                    active_conversation: runtime.active_conversation.as_deref(),
                    window_focused,
                    quiet: crate::quiet_hours::is_quiet_now(&settings),
                    prefs,
                    since_last_alert: runtime
                        .last_alert
                        .get(conversation_id)
                        .map(Instant::elapsed),
                },
            );
            if alert.is_some() {
                runtime
                    .last_alert
                    .insert(conversation_id.clone(), Instant::now());
            }
            alert
        };
        let Some(alert) = alert else {
            return Ok(());
        };
        if alert.notify {
            scheduler::send_native_notification(&self.app, &alert.title, &alert.body);
        }
        if alert.sound {
            let _ = self.app.emit(CHAT_CHIME_EVENT, &alert.conversation_id);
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
            prefs: ChatPreferences::default(),
            since_last_alert: None,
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
        assert_eq!(alert.title, "张三");
        assert_eq!(alert.body, "在吗 看下这个");
        assert!(alert.notify && alert.sound);

        let group = created(
            ChatConversationKind::Group,
            false,
            message_from("u2", &"长".repeat(200)),
        );
        let alert = alert_for(&group, &context()).unwrap();
        assert_eq!(alert.title, "项目组");
        assert_eq!(alert.body, format!("张三：{}…", "长".repeat(80)));
    }

    #[test]
    fn own_system_muted_quiet_and_throttled_messages_stay_silent() {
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

        let throttled = AlertContext {
            since_last_alert: Some(Duration::from_secs(1)),
            ..context()
        };
        assert!(alert_for(&incoming, &throttled).is_none());
        let later = AlertContext {
            since_last_alert: Some(ALERT_THROTTLE),
            ..context()
        };
        assert!(alert_for(&incoming, &later).is_some());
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
    fn notification_and_sound_switch_independently() {
        let incoming = created(ChatConversationKind::Group, false, message_from("u2", "hi"));
        let sound_only = AlertContext {
            prefs: ChatPreferences {
                notification_enabled: false,
                sound_enabled: true,
            },
            ..context()
        };
        let alert = alert_for(&incoming, &sound_only).unwrap();
        assert!(!alert.notify && alert.sound);
        let off = AlertContext {
            prefs: ChatPreferences {
                notification_enabled: false,
                sound_enabled: false,
            },
            ..context()
        };
        assert!(alert_for(&incoming, &off).is_none());
    }

    #[test]
    fn request_paths_are_built_from_checked_ids() {
        assert_eq!(
            messages_path("public-lobby", None, Some(7), Some(100)).unwrap(),
            "/api/v1/chat/conversations/public-lobby/messages?afterId=7&limit=100"
        );
        assert_eq!(
            messages_path("c1", None, None, None).unwrap(),
            "/api/v1/chat/conversations/c1/messages"
        );
        assert!(conversation_path("../../admin/users", "").is_err());
        assert!(conversation_path("a?b", "").is_err());
        assert!(path_id("").is_err());
    }
}
