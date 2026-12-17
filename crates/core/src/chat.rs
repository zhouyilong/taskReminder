//! 在线聊天（v3.1.1）的协议 DTO 与校验规则，客户端与服务端共用。
//!
//! 聊天数据只存云端 MySQL，不进入客户端 SQLite 同步表，因此与 `SCHEMA_VERSION` 无关。

use serde::{Deserialize, Serialize};

/// 内置全员频道的固定 ID 与名称。
pub const PUBLIC_LOBBY_ID: &str = "public-lobby";
pub const PUBLIC_LOBBY_NAME: &str = "公共大厅";
/// 文件传输助手的会话名称（v3.2.21）。
pub const TRANSFER_NAME: &str = "文件传输助手";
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
/// 删除消息时可以同时从会话其他成员的聊天记录中删除（`forEveryone`）。旧服务端会忽略这个参数、
/// 只对自己隐藏，因此客户端必须先确认服务端声明了这项能力。
pub const CHAT_FEATURE_DELETE_FOR_EVERYONE: &str = "chat.delete_for_everyone";
/// v3.2.4：历史消息搜索与按消息定位上下文（`aroundId`）。
pub const CHAT_FEATURE_SEARCH: &str = "chat.search";
/// 服务端经健康接口 `chatFeatures` 声明的聊天能力；旧服务端不返回，客户端据此隐藏对应入口。
/// v3.2.6：图片与文件消息（上传、秒传、下载）。
pub const CHAT_FEATURE_FILES: &str = "chat.files";
/// v3.2.6：“正在输入”状态。
pub const CHAT_FEATURE_TYPING: &str = "chat.typing";
pub const CHAT_FEATURES: &[&str] = &[
    CHAT_FEATURE_HIDE,
    CHAT_FEATURE_DELETE_FOR_EVERYONE,
    CHAT_FEATURE_SEARCH,
    CHAT_FEATURE_FILES,
    CHAT_FEATURE_TYPING,
    CHAT_FEATURE_AVATARS,
    CHAT_FEATURE_PINS,
    CHAT_FEATURE_CONVERSATION_PIN,
    CHAT_FEATURE_FAVORITES,
];
/// v3.2.17：会话内置顶消息（会话成员都能看到）。
pub const CHAT_FEATURE_PINS: &str = "chat.pins";
/// v3.2.17：会话列表置顶（只对自己）。
pub const CHAT_FEATURE_CONVERSATION_PIN: &str = "chat.conversation_pin";
/// v3.2.17：消息收藏（只对自己）。
pub const CHAT_FEATURE_FAVORITES: &str = "chat.favorites";
/// v3.2.17：一对一语音通话。不在 [`CHAT_FEATURES`] 中：服务端配置了中继（或显式开启）才声明。
pub const CHAT_FEATURE_CALLS: &str = "chat.calls";
/// 每个会话最多置顶的消息条数。
pub const MAX_CHAT_PINS: i64 = 20;
/// 收藏列表每页默认条数与上限。
pub const DEFAULT_FAVORITE_PAGE: i64 = 30;
pub const MAX_FAVORITE_PAGE: i64 = 100;
/// 每个账号最多收藏的消息条数。
pub const MAX_FAVORITES: i64 = 5000;
/// 呼叫多久没人接听算未接（秒）。
pub const CALL_RING_SECONDS: i64 = 45;
/// 通话双方上报心跳的间隔，以及多久没有心跳视为掉线（秒）。
pub const CALL_PING_SECONDS: i64 = 15;
pub const CALL_PING_TIMEOUT_SECONDS: i64 = 60;
/// 一条通话信令（SDP 或一批 ICE 候选）的最大字节数。
pub const MAX_CALL_SIGNAL_BYTES: usize = 64 * 1024;
/// v3.2.16：个人头像与群头像。
pub const CHAT_FEATURE_AVATARS: &str = "chat.avatars";
/// 头像大小上限（字节）。客户端裁成 256 × 256 后上传，通常只有十几 KB。
pub const AVATAR_MAX_BYTES: usize = 256 * 1024;
/// 文件名（消息显示名）的最大字符数。
pub const MAX_FILE_NAME_CHARS: usize = 255;
/// 图片 / 文件的默认大小上限（MB），服务端可用环境变量调整。
pub const DEFAULT_CHAT_IMAGE_MAX_MB: u64 = 10;
pub const DEFAULT_CHAT_FILE_MAX_MB: u64 = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatConversationKind {
    Direct,
    Group,
    Channel,
    /// v3.2.21：文件传输助手，只有本人一个成员，在自己的设备之间传文字和文件。
    /// 旧客户端按未知类型处理，仍能正常收发。
    Transfer,
    #[serde(other)]
    Unknown,
}

impl ChatConversationKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Group => "group",
            Self::Channel => "channel",
            Self::Transfer => "transfer",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "direct" => Self::Direct,
            "group" => Self::Group,
            "channel" => Self::Channel,
            "transfer" => Self::Transfer,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatMessageType {
    Text,
    System,
    /// v3.2.6：图片消息，`content` 为文件名。
    Image,
    /// v3.2.6：文件消息，`content` 为文件名。
    File,
    /// v3.2.17：通话记录，由服务端在通话结束时写入，结果见 `ChatMessage::call`，`content` 为一行说明。
    Call,
    /// 更新版本引入的消息类型（预留任务卡片）。
    #[serde(other)]
    Unknown,
}

impl ChatMessageType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::System => "system",
            Self::Image => "image",
            Self::File => "file",
            Self::Call => "call",
            Self::Unknown => "unknown",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "text" => Self::Text,
            "system" => Self::System,
            "image" => Self::Image,
            "file" => Self::File,
            "call" => Self::Call,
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
    /// v3.2.16：头像的 SHA-256，没有设置时为空。旧客户端忽略该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// 设置或移除头像后的结果（v3.2.16）；`avatar` 为空表示没有头像。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AvatarState {
    pub avatar: Option<String>,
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
    /// v3.2.6：图片 / 文件消息的附件；撤回后为空。旧客户端忽略该字段。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<ChatAttachment>,
    /// v3.2.17：通话记录的结果；其他消息为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub call: Option<ChatCallRecord>,
}

/// 消息引用的文件（v3.2.6）。同一内容（SHA-256）在服务端只存一份。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttachment {
    pub id: String,
    /// 发送时的文件名。
    pub name: String,
    pub size: i64,
    pub mime: String,
    pub sha256: String,
    /// 消息列表用的 JPEG 缩略图。旧服务端或无缩略图时直接使用原图。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail_sha256: Option<String>,
    /// 文件已被后台清理时为 `false`。
    pub available: bool,
}

/// 上传或秒传后的文件（v3.2.6）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatUploadedFile {
    pub id: String,
    pub name: String,
    pub size: i64,
    pub mime: String,
    /// 可以发成的消息类型：`image`（图片）或 `file`。
    pub kind: ChatMessageType,
    pub sha256: String,
    /// 服务端已有同一内容，没有重复存储。
    pub deduplicated: bool,
}

/// 秒传：按内容哈希查询服务端是否已有该文件（v3.2.6）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileLookupRequest {
    pub sha256: String,
    pub size: i64,
    pub name: String,
}

/// 图片与文件的大小上限（字节），由健康接口返回（v3.2.6）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileLimits {
    pub image_max_bytes: u64,
    pub file_max_bytes: u64,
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
    /// v3.2.16：群头像的 SHA-256；私聊用 `peer.avatar`。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
    /// v3.2.17：本人在会话列表里置顶的时间，没有置顶时为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<String>,
}

/// 会话内置顶的一条消息（v3.2.17）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatPinnedMessage {
    pub message: ChatMessage,
    /// 置顶人；账号被删除后为空。
    pub pinned_by: Option<String>,
    pub pinned_by_name: String,
    pub pinned_at: String,
    /// 当前账号能否取消（置顶人、群主；私聊双方都可以；公共大厅另含管理员）。
    pub can_unpin: bool,
}

/// 收藏的一条消息（v3.2.17）：内容是收藏时的快照，原消息被清理或本人删除后仍可查看；撤回时一并移除。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFavorite {
    pub id: i64,
    pub message_id: i64,
    pub conversation_id: String,
    pub conversation_kind: ChatConversationKind,
    pub conversation_name: String,
    pub sender_id: Option<String>,
    pub sender_name: String,
    pub msg_type: ChatMessageType,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<ChatAttachment>,
    /// 原消息的发送时间。
    pub message_at: String,
    pub favorited_at: String,
}

/// 一页收藏，最近收藏的在前；下一页用最后一条的 `id` 作 `beforeId`。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFavoritePage {
    pub items: Vec<ChatFavorite>,
    pub has_more: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddChatFavoriteRequest {
    pub conversation_id: String,
    pub message_id: i64,
}

/// 通话结果（v3.2.17）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatCallResult {
    /// 接通过，带时长。
    Completed,
    /// 对方拒绝。
    Declined,
    /// 呼叫方在接听前取消。
    Cancelled,
    /// 响铃超时无人接听。
    #[serde(other)]
    Missed,
}

impl ChatCallResult {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Declined => "declined",
            Self::Cancelled => "cancelled",
            Self::Missed => "missed",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value {
            "completed" => Self::Completed,
            "declined" => Self::Declined,
            "cancelled" => Self::Cancelled,
            _ => Self::Missed,
        }
    }

    /// 被叫方没有接到（未接或对方先取消）：提醒与未读按普通消息处理。
    pub fn unanswered(&self) -> bool {
        matches!(self, Self::Missed | Self::Cancelled)
    }

    /// 不分主叫被叫的一行说明，作为通话记录消息的 `content`。
    pub fn describe(&self, duration_seconds: i64) -> String {
        match self {
            Self::Completed => format!("语音通话 {}", format_call_duration(duration_seconds)),
            Self::Declined => "语音通话 已拒绝".to_string(),
            Self::Cancelled => "语音通话 已取消".to_string(),
            Self::Missed => "语音通话 未接听".to_string(),
        }
    }
}

/// 通话时长：`02:05`，超过一小时为 `1:02:05`。
pub fn format_call_duration(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, rest) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes:02}:{rest:02}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCallRecord {
    pub result: ChatCallResult,
    pub duration_seconds: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatCallState {
    Ringing,
    Active,
    #[serde(other)]
    Ended,
}

/// 一通语音通话（v3.2.17，只在服务端内存里）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCall {
    pub id: String,
    pub conversation_id: String,
    pub caller_id: String,
    pub caller_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caller_avatar: Option<String>,
    pub callee_id: String,
    pub callee_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callee_avatar: Option<String>,
    pub state: ChatCallState,
    /// 响铃还剩多少秒（按服务端时间算好，避免两端时钟差）。
    pub ring_seconds: i64,
}

/// WebRTC 的 ICE 服务器（对应浏览器的 `RTCIceServer`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatIceServer {
    pub urls: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<String>,
}

/// 发起或接听后的通话与连接参数。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCallSession {
    pub call: ChatCall,
    pub ice_servers: Vec<ChatIceServer>,
}

/// 转发给对方的信令；`data` 由两端页面解释，服务端不解析。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatCallSignalRequest {
    /// `offer` / `answer` / `candidates`。
    pub kind: String,
    pub data: String,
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

/// v3.2.4：删除消息，默认只对自己隐藏，其他成员仍可见。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HideChatMessagesRequest {
    pub message_ids: Vec<i64>,
    /// 同时从会话其他成员的聊天记录中删除：限自己发的消息，群主可以删除群内任何人的消息。
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub for_everyone: bool,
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
    /// v3.2.17：本人是否把本会话置顶在列表最上面。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned: Option<bool>,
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
    /// v3.2.6：`image` / `file` 消息须带 `file_id`，`content` 为文件名；缺省为文本消息。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub msg_type: Option<ChatMessageType>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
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
    /// v3.2.16：群头像变化。旧客户端按未知变化刷新会话。
    AvatarChanged,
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
    /// `for_everyone` 为真时是有人对所有成员删除了消息，发给会话的全部成员；不认识该字段的客户端同样会移除这些消息。
    MessagesHidden {
        conversation_id: String,
        message_ids: Vec<i64>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        for_everyone: bool,
    },
    /// v3.2.4：本人清空了该会话的聊天记录（只发给本人）。
    ConversationCleared {
        conversation_id: String,
        cleared_before_id: i64,
    },
    /// v3.2.6：有人正在输入（不落库，只发给会话里的其他在线成员）。
    Typing {
        conversation_id: String,
        user_id: String,
        user_name: String,
    },
    /// v3.2.16：某个账号换了头像（发给全部在线账号，含本人的其他设备）。旧客户端解析失败会忽略。
    UserAvatarChanged {
        user_id: String,
        avatar: Option<String>,
    },
    /// v3.2.17：会话内置顶消息有变化，客户端重新拉取置顶列表。
    PinsChanged {
        conversation_id: String,
    },
    /// v3.2.17：本人的收藏有变化（只发给本人）。
    FavoritesChanged {
        message_id: i64,
        favorited: bool,
    },
    /// v3.2.17：有人呼叫本人（发给被叫的全部设备）。
    CallIncoming {
        call: Box<ChatCall>,
        /// 本人对该会话开启了免打扰：只显示来电窗口，不响铃。
        muted: bool,
    },
    /// v3.2.17：通话已被接听。发给双方全部设备：主叫开始建立连接，被叫的其他设备停止响铃。
    CallAccepted {
        call_id: String,
    },
    /// v3.2.17：对方发来的信令。
    CallSignal {
        call_id: String,
        kind: String,
        data: String,
    },
    /// v3.2.17：通话结束（发给双方全部设备）。
    CallEnded {
        call_id: String,
        result: ChatCallResult,
        duration_seconds: i64,
    },
}

/// 私聊唯一键：两个账号 ID 排序后拼接。
pub fn direct_key(a: &str, b: &str) -> String {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    format!("{}:{}", low, high)
}

/// 文件传输助手的唯一键（v3.2.21），与私聊共用 `direct_key` 列，每个账号只有一个。
pub fn transfer_key(user_id: &str) -> String {
    format!("transfer:{}", user_id)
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

/// 规范化文件名（消息显示名）：去掉路径与控制字符，过长时保留扩展名截断。
pub fn normalize_file_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = base.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim().trim_matches('.').trim();
    if cleaned.is_empty() {
        return "未命名文件".to_string();
    }
    if cleaned.chars().count() <= MAX_FILE_NAME_CHARS {
        return cleaned.to_string();
    }
    let extension = cleaned
        .rsplit_once('.')
        .map(|(_, ext)| ext)
        .filter(|ext| !ext.is_empty() && ext.chars().count() <= 16);
    match extension {
        Some(ext) => {
            let keep = MAX_FILE_NAME_CHARS - ext.chars().count() - 1;
            format!("{}.{}", cleaned.chars().take(keep).collect::<String>(), ext)
        }
        None => cleaned.chars().take(MAX_FILE_NAME_CHARS).collect(),
    }
}

/// 按文件头识别可以直接显示的图片格式；其他内容（包括 SVG）一律按文件处理。
pub fn detect_image_mime(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if head.starts_with(b"GIF87a") || head.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if head.len() >= 12 && &head[..4] == b"RIFF" && &head[8..12] == b"WEBP" {
        Some("image/webp")
    } else if head.starts_with(b"BM") && head.len() >= 26 {
        Some("image/bmp")
    } else {
        None
    }
}

/// 是否为 64 位小写十六进制的 SHA-256。
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 消息在会话列表、引用与通知中的一行摘要（附件消息显示类型与文件名）。
pub fn attachment_summary(msg_type: ChatMessageType, name: &str) -> Option<String> {
    match msg_type {
        ChatMessageType::Image => Some("[图片]".to_string()),
        ChatMessageType::File => Some(format!("[文件] {}", name)),
        // 通话记录的正文就是一行说明（如“语音通话 02:05”）。
        ChatMessageType::Call => Some(format!("[{}]", name)),
        _ => None,
    }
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
    fn transfer_kind_round_trips_and_its_key_fits_the_column() {
        let kind = ChatConversationKind::Transfer;
        assert_eq!(ChatConversationKind::parse(kind.as_str()), kind);
        assert_eq!(serde_json::to_string(&kind).unwrap(), "\"transfer\"");
        // chat_conversations.direct_key 为 VARCHAR(80)，账号 ID 最长 36。
        assert!(transfer_key(&"a".repeat(36)).len() <= 80);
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
            for_everyone: false,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "messages_hidden");
        assert_eq!(json["messageIds"], serde_json::json!([1, 2]));
        assert!(json.get("forEveryone").is_none());
        assert_eq!(
            serde_json::from_value::<ChatEventPayload>(json).unwrap(),
            event,
            "旧服务端的事件没有 forEveryone"
        );
        let request: HideChatMessagesRequest =
            serde_json::from_str(r#"{"messageIds":[1]}"#).unwrap();
        assert!(!request.for_everyone, "旧客户端的请求只对自己删除");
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
        let msg: ChatMessageType = serde_json::from_str("\"card\"").unwrap();
        assert_eq!(msg, ChatMessageType::Unknown);
    }

    #[test]
    fn file_names_drop_paths_and_keep_extensions() {
        assert_eq!(normalize_file_name("C:\\Users\\a\\报告.docx"), "报告.docx");
        assert_eq!(normalize_file_name("../../etc/passwd"), "passwd");
        assert_eq!(normalize_file_name(" \u{0007} "), "未命名文件");
        let long = format!("{}.pdf", "长".repeat(300));
        let normalized = normalize_file_name(&long);
        assert_eq!(normalized.chars().count(), MAX_FILE_NAME_CHARS);
        assert!(normalized.ends_with(".pdf"));
    }

    #[test]
    fn images_are_detected_by_header_only() {
        assert_eq!(
            detect_image_mime(b"\x89PNG\r\n\x1a\n...."),
            Some("image/png")
        );
        assert_eq!(
            detect_image_mime(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("image/jpeg")
        );
        assert_eq!(detect_image_mime(b"GIF89a..."), Some("image/gif"));
        assert_eq!(
            detect_image_mime(b"RIFF\0\0\0\0WEBPVP8 "),
            Some("image/webp")
        );
        assert_eq!(detect_image_mime(b"<svg xmlns=..."), None);
        assert_eq!(detect_image_mime(b"BM"), None, "过短的 BMP 头不算图片");
    }

    #[test]
    fn sha256_must_be_lowercase_hex() {
        assert!(is_sha256_hex(&"a".repeat(64)));
        assert!(!is_sha256_hex(&"A".repeat(64)));
        assert!(!is_sha256_hex("abc"));
    }

    #[test]
    fn new_message_types_round_trip_and_old_ones_stay_unknown() {
        assert_eq!(ChatMessageType::parse("image"), ChatMessageType::Image);
        assert_eq!(ChatMessageType::File.as_str(), "file");
        let parsed: ChatMessageType = serde_json::from_str("\"task\"").unwrap();
        assert_eq!(parsed, ChatMessageType::Unknown);
        assert_eq!(
            attachment_summary(ChatMessageType::File, "a.zip").as_deref(),
            Some("[文件] a.zip")
        );
        assert_eq!(attachment_summary(ChatMessageType::Text, "x"), None);
    }

    #[test]
    fn call_records_describe_result_and_duration() {
        assert_eq!(format_call_duration(5), "00:05");
        assert_eq!(format_call_duration(3725), "1:02:05");
        assert_eq!(ChatCallResult::Completed.describe(125), "语音通话 02:05");
        assert!(ChatCallResult::Missed.unanswered() && ChatCallResult::Cancelled.unanswered());
        assert!(!ChatCallResult::Declined.unanswered());
        assert_eq!(ChatCallResult::parse("declined"), ChatCallResult::Declined);
        assert_eq!(
            attachment_summary(ChatMessageType::Call, "语音通话 02:05").as_deref(),
            Some("[语音通话 02:05]")
        );
    }

    #[test]
    fn messages_from_older_servers_parse_without_new_fields() {
        let message: ChatMessage = serde_json::from_value(serde_json::json!({
            "id": 1, "conversationId": "c", "senderId": null, "senderName": "", "msgType": "call",
            "content": "语音通话 未接听", "replyToId": null, "replyTo": null, "clientMsgId": null,
            "createdAt": "", "recalledAt": null, "recalledBy": null
        }))
        .unwrap();
        assert_eq!(message.msg_type, ChatMessageType::Call);
        assert!(message.call.is_none());
        let event = ChatEventPayload::CallSignal {
            call_id: "x".into(),
            kind: "offer".into(),
            data: "{}".into(),
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(
            (&json["type"], &json["callId"]),
            (&"call_signal".into(), &"x".into())
        );
    }

    #[test]
    fn typing_events_use_snake_case_type_and_camel_case_fields() {
        let event = ChatEventPayload::Typing {
            conversation_id: "c".into(),
            user_id: "u".into(),
            user_name: "张三".into(),
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "typing");
        assert_eq!(json["conversationId"], "c");
        assert_eq!(json["userName"], "张三");
    }

    #[test]
    fn avatar_fields_are_optional_for_older_peers() {
        let contact: ChatContact = serde_json::from_str(
            r#"{"id":"u","username":"a","nickname":"","online":true,"lastActiveAt":null}"#,
        )
        .unwrap();
        assert_eq!(contact.avatar, None);
        assert!(serde_json::to_value(&contact)
            .unwrap()
            .get("avatar")
            .is_none());
        let event = ChatEventPayload::UserAvatarChanged {
            user_id: "u".into(),
            avatar: None,
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(json["type"], "user_avatar_changed");
        assert_eq!(json["userId"], "u");
        assert_eq!(
            serde_json::to_value(ChatConversationChange::AvatarChanged).unwrap(),
            "avatar_changed"
        );
    }

    #[test]
    fn text_send_requests_omit_the_new_fields() {
        let json = serde_json::to_value(SendChatMessageRequest {
            content: "hi".into(),
            ..Default::default()
        })
        .unwrap();
        assert!(json.get("msgType").is_none());
        assert!(json.get("fileId").is_none());
    }
}
