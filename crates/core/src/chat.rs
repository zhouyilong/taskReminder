//! 在线聊天（v3.1.1）的协议 DTO 与校验规则，客户端与服务端共用。
//!
//! 聊天数据只存云端 MySQL，不进入客户端 SQLite 同步表，因此与 `SCHEMA_VERSION` 无关。

use serde::{Deserialize, Serialize};

/// 内置全员频道的固定 ID 与名称。
pub const PUBLIC_LOBBY_ID: &str = "public-lobby";
pub const PUBLIC_LOBBY_NAME: &str = "公共大厅";
/// 单条消息最大字符数。
pub const MAX_MESSAGE_CHARS: usize = 4000;
/// 群名称最大字符数。
pub const MAX_GROUP_NAME_CHARS: usize = 40;
/// 群聊人数上限（含群主）。
pub const MAX_GROUP_MEMBERS: usize = 100;
/// 发送者可撤回自己消息的时限（秒）。
pub const RECALL_WINDOW_SECONDS: i64 = 120;
/// 消息分页默认条数与上限。
pub const DEFAULT_MESSAGE_PAGE: i64 = 50;
pub const MAX_MESSAGE_PAGE: i64 = 100;
/// 客户端幂等键最大长度。
pub const MAX_CLIENT_MSG_ID_CHARS: usize = 64;
/// 服务端关闭聊天时返回的错误码。
pub const CHAT_DISABLED_CODE: &str = "chat_disabled";
/// v3.2.4：一次最多删除（只对自己隐藏）的消息条数。
pub const MAX_HIDE_BATCH: usize = 100;
/// v3.2.4：历史消息搜索每页默认条数与上限、关键字长度与词数上限。
pub const DEFAULT_SEARCH_PAGE: i64 = 20;
pub const MAX_SEARCH_PAGE: i64 = 50;
pub const MAX_SEARCH_CHARS: usize = 100;
pub const MAX_SEARCH_TERMS: usize = 5;

/// v3.2.4：删除消息（只对自己）与清空聊天记录。
pub const CHAT_FEATURE_HIDE: &str = "chat.hide";
/// v3.2.4：历史消息搜索与按消息定位上下文（`aroundId`）。
pub const CHAT_FEATURE_SEARCH: &str = "chat.search";
/// 服务端经健康接口 `chatFeatures` 声明的聊天能力；旧服务端不返回，客户端据此隐藏对应入口。
pub const CHAT_FEATURES: &[&str] = &[CHAT_FEATURE_HIDE, CHAT_FEATURE_SEARCH];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatConversationKind {
    Direct,
    Group,
    Channel,
    #[serde(other)]
    Unknown,
}

impl ChatConversationKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
            Self::Channel => "channel",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "direct" => Self::Direct,
            "group" => Self::Group,
            "channel" => Self::Channel,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMessageType {
    Text,
    System,
    /// 更新版本引入的消息类型（预留图片、文件、任务卡片）。
    #[serde(other)]
    Unknown,
}

impl ChatMessageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::System => "system",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "text" => Self::Text,
            "system" => Self::System,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMemberRole {
    Owner,
    #[serde(other)]
    Member,
}

impl ChatMemberRole {
    pub fn parse(value: &str) -> Self {
        match value {
            "owner" => Self::Owner,
            _ => Self::Member,
        }
    }
}

/// 通讯录条目：只暴露公开字段。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatContact {
    pub id: String,
    pub username: String,
    pub nickname: String,
    pub online: bool,
    pub last_active_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMember {
    pub user_id: String,
    pub username: String,
    pub nickname: String,
    pub role: ChatMemberRole,
    pub online: bool,
    pub enabled: bool,
}

/// 被引用消息的摘要。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatReplyPreview {
    pub id: i64,
    pub sender_id: Option<String>,
    pub sender_name: String,
    pub content: String,
    pub recalled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: i64,
    pub conversation_id: String,
    /// 账号被删除后为空。
    pub sender_id: Option<String>,
    /// 发送时的昵称快照。
    pub sender_name: String,
    pub msg_type: ChatMessageType,
    /// 撤回后清空。
    pub content: String,
    pub reply_to_id: Option<i64>,
    pub reply_to: Option<ChatReplyPreview>,
    pub client_msg_id: Option<String>,
    /// UTC 时间（RFC 3339）。
    pub created_at: String,
    pub recalled_at: Option<String>,
    pub recalled_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatConversationSummary {
    pub id: String,
    pub kind: ChatConversationKind,
    /// 展示名：群名、频道名，私聊为对方昵称。
    pub name: String,
    pub owner_id: Option<String>,
    /// 私聊对方；账号被删除后为空。
    pub peer: Option<ChatContact>,
    pub member_count: i64,
    pub last_message: Option<ChatMessage>,
    pub last_message_at: Option<String>,
    pub unread_count: i64,
    pub last_read_msg_id: i64,
    pub muted: bool,
    pub my_role: ChatMemberRole,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatConversationDetail {
    pub conversation: ChatConversationSummary,
    pub members: Vec<ChatMember>,
}

/// 一页消息，按 ID 升序。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessagePage {
    pub messages: Vec<ChatMessage>,
    /// 沿查询方向是否还有更多（`afterId` 向新，其余向旧）。
    pub has_more: bool,
    /// v3.2.4：按 `aroundId` 取上下文时，后面是否还有更新的消息；其他查询为 `false`。
    #[serde(default)]
    pub has_newer: bool,
}

/// v3.2.4：一页历史消息搜索结果，按 ID **降序**（最新的在前）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSearchPage {
    pub messages: Vec<ChatMessage>,
    /// 是否还有更早的匹配结果（下一页用最后一条的 ID 作 `beforeId`）。
    pub has_more: bool,
}

/// v3.2.4：删除消息（只对自己隐藏，其他成员仍可见）。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideChatMessagesRequest {
    pub message_ids: Vec<i64>,
}

/// v3.2.4：删除结果，只含确实属于该会话的消息。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideChatMessagesResponse {
    pub conversation_id: String,
    pub message_ids: Vec<i64>,
}

/// v3.2.4：清空聊天记录（只对自己）的结果：ID 不大于 `cleared_before_id` 的消息不再可见。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClearChatResponse {
    pub conversation_id: String,
    pub cleared_before_id: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenDirectChatRequest {
    pub peer_user_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateGroupChatRequest {
    pub name: String,
    #[serde(default)]
    pub member_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChatConversationRequest {
    /// 群名称（仅群主）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// 本人对本会话的免打扰。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub muted: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddChatMembersRequest {
    pub user_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendChatMessageRequest {
    pub content: String,
    #[serde(default)]
    pub reply_to_id: Option<i64>,
    /// 客户端生成的幂等键，弱网重试不会产生重复消息。
    #[serde(default)]
    pub client_msg_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkChatReadRequest {
    pub last_read_msg_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkChatReadResponse {
    pub conversation_id: String,
    pub last_read_msg_id: i64,
    pub unread_count: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatConversationChange {
    Created,
    Renamed,
    MembersChanged,
    /// 接收者本人已退出或被移出。
    Removed,
    Dissolved,
    /// 接收者本人的会话偏好变化（免打扰）。
    Preferences,
    #[serde(other)]
    Unknown,
}

/// SSE `event: chat` 的载荷。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ChatEventPayload {
    MessageCreated {
        conversation_id: String,
        conversation_kind: ChatConversationKind,
        /// 群名或频道名；私聊为发送者昵称。
        conversation_name: String,
        /// 接收者本人是否对该会话开启了免打扰。
        muted: bool,
        message: Box<ChatMessage>,
    },
    MessageRecalled {
        conversation_id: String,
        message_id: i64,
        recalled_by: String,
        recalled_at: String,
    },
    ConversationUpdated {
        conversation_id: String,
        change: ChatConversationChange,
    },
    ConversationRead {
        conversation_id: String,
        user_id: String,
        last_read_msg_id: i64,
    },
    PresenceChanged {
        user_id: String,
        online: bool,
    },
    /// v3.2.4：本人在另一台设备上删除了消息（只发给本人）。旧客户端解析失败会忽略。
    MessagesHidden {
        conversation_id: String,
        message_ids: Vec<i64>,
    },
    /// v3.2.4：本人清空了该会话的聊天记录（只发给本人）。
    ConversationCleared {
        conversation_id: String,
        cleared_before_id: i64,
    },
}

/// 私聊唯一键：两个账号 ID 排序后拼接。
pub fn direct_key(a: &str, b: &str) -> String {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    format!("{}:{}", low, high)
}

/// 校验并规范化消息正文：保留行首缩进，去掉首尾空行与行尾空白。
pub fn normalize_message_content(raw: &str) -> Result<String, String> {
    let content = raw.trim_end().trim_start_matches(['\r', '\n']);
    if content.trim().is_empty() {
        return Err("消息内容不能为空".to_string());
    }
    if content.chars().count() > MAX_MESSAGE_CHARS {
        return Err(format!("消息内容不能超过 {} 字", MAX_MESSAGE_CHARS));
    }
    Ok(content.to_string())
}

/// 历史消息搜索关键字：按空白拆成多个词（同时包含才算匹配），去重。
pub fn normalize_search_terms(raw: &str) -> Result<Vec<String>, String> {
    let query = raw.trim();
    if query.is_empty() {
        return Err("请输入要搜索的内容".to_string());
    }
    if query.chars().count() > MAX_SEARCH_CHARS {
        return Err(format!("搜索内容不能超过 {} 字", MAX_SEARCH_CHARS));
    }
    let mut terms: Vec<String> = Vec::new();
    for term in query.split_whitespace() {
        if !terms.iter().any(|t| t == term) {
            terms.push(term.to_string());
        }
    }
    if terms.len() > MAX_SEARCH_TERMS {
        return Err(format!("搜索关键字最多 {} 个", MAX_SEARCH_TERMS));
    }
    Ok(terms)
}

/// 把搜索词转成 `LIKE ... ESCAPE '!'` 的包含匹配模式。
pub fn like_pattern(term: &str) -> String {
    let mut pattern = String::with_capacity(term.len() + 2);
    pattern.push('%');
    for c in term.chars() {
        if matches!(c, '!' | '%' | '_') {
            pattern.push('!');
        }
        pattern.push(c);
    }
    pattern.push('%');
    pattern
}

/// 要删除的消息 ID：去重、去掉非正数，数量须在 1 到 [`MAX_HIDE_BATCH`] 之间。
pub fn normalize_hide_ids(ids: &[i64]) -> Result<Vec<i64>, String> {
    let mut out: Vec<i64> = ids.iter().copied().filter(|id| *id > 0).collect();
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        return Err("请选择要删除的消息".to_string());
    }
    if out.len() > MAX_HIDE_BATCH {
        return Err(format!("一次最多删除 {} 条消息", MAX_HIDE_BATCH));
    }
    Ok(out)
}

pub fn normalize_group_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("群名称不能为空".to_string());
    }
    if name.chars().count() > MAX_GROUP_NAME_CHARS {
        return Err(format!("群名称不能超过 {} 字", MAX_GROUP_NAME_CHARS));
    }
    Ok(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_key_is_order_independent() {
        assert_eq!(direct_key("b", "a"), "a:b");
        assert_eq!(direct_key("a", "b"), "a:b");
    }

    #[test]
    fn message_content_rules() {
        assert_eq!(
            normalize_message_content("\n  code \n\n").unwrap(),
            "  code"
        );
        assert!(normalize_message_content(" \n\t ").is_err());
        assert!(normalize_message_content(&"字".repeat(MAX_MESSAGE_CHARS)).is_ok());
        assert!(normalize_message_content(&"字".repeat(MAX_MESSAGE_CHARS + 1)).is_err());
    }

    #[test]
    fn group_name_rules() {
        assert_eq!(normalize_group_name(" 项目组 ").unwrap(), "项目组");
        assert!(normalize_group_name("  ").is_err());
        assert!(normalize_group_name(&"名".repeat(MAX_GROUP_NAME_CHARS + 1)).is_err());
    }

    #[test]
    fn events_use_snake_case_tags_and_camel_case_fields() {
        let event = ChatEventPayload::ConversationRead {
            conversation_id: "c".into(),
            user_id: "u".into(),
            last_read_msg_id: 7,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "conversation_read");
        assert_eq!(json["conversationId"], "c");
        assert_eq!(json["lastReadMsgId"], 7);
        assert_eq!(
            serde_json::from_value::<ChatEventPayload>(json).unwrap(),
            event
        );
    }

    #[test]
    fn search_terms_and_like_patterns() {
        assert_eq!(
            normalize_search_terms("  发布  清单 发布 ").unwrap(),
            vec!["发布".to_string(), "清单".to_string()]
        );
        assert!(normalize_search_terms("   ").is_err());
        assert!(normalize_search_terms(&"字".repeat(MAX_SEARCH_CHARS + 1)).is_err());
        assert!(normalize_search_terms("a b c d e f").is_err());
        assert_eq!(like_pattern("100%_ok!"), "%100!%!_ok!!%");
    }

    #[test]
    fn hide_ids_are_deduplicated_and_limited() {
        assert_eq!(normalize_hide_ids(&[3, 1, 3, 0, -2]).unwrap(), vec![1, 3]);
        assert!(normalize_hide_ids(&[]).is_err());
        let many: Vec<i64> = (1..=(MAX_HIDE_BATCH as i64 + 1)).collect();
        assert!(normalize_hide_ids(&many).is_err());
    }

    #[test]
    fn new_events_round_trip_and_pages_default_has_newer() {
        let event = ChatEventPayload::MessagesHidden {
            conversation_id: "c".into(),
            message_ids: vec![1, 2],
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "messages_hidden");
        assert_eq!(json["messageIds"], serde_json::json!([1, 2]));
        let cleared = ChatEventPayload::ConversationCleared {
            conversation_id: "c".into(),
            cleared_before_id: 9,
        };
        assert_eq!(
            serde_json::to_value(&cleared).unwrap()["clearedBeforeId"],
            9
        );
        let page: ChatMessagePage =
            serde_json::from_str(r#"{"messages":[],"hasMore":true}"#).unwrap();
        assert!(page.has_more && !page.has_newer);
    }

    #[test]
    fn unknown_kinds_from_newer_servers_still_parse() {
        let kind: ChatConversationKind = serde_json::from_str("\"broadcast\"").unwrap();
        assert_eq!(kind, ChatConversationKind::Unknown);
        let msg: ChatMessageType = serde_json::from_str("\"image\"").unwrap();
        assert_eq!(msg, ChatMessageType::Unknown);
    }
}
