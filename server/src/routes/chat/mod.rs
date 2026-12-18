//! 在线聊天（v3.1.1）：通讯录、会话与群聊管理、消息收发撤回与已读水位。
//!
//! 所有接口要求启用账号登录并受 `CHAT_ENABLED` 总开关控制；每个会话接口都校验成员关系。
//! 聊天表的时间一律由服务端按 UTC 写入。

pub(crate) mod avatars;
mod calls;
mod conversations;
mod drive;
mod favorites;
pub(crate) mod files;
mod messages;
mod pins;
mod thumbnail;

use axum::{extract::FromRequestParts, http::request::Parts};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use sqlx::{MySqlConnection, MySqlPool, Row};
use task_reminder_core::chat::{ChatConversationKind, ChatEventPayload, ChatMemberRole};

use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

pub use avatars::{
    download_avatar, my_avatar, remove_group_avatar, remove_my_avatar, set_group_avatar,
    set_my_avatar,
};
pub use calls::{
    accept_call, hang_up_call, ping_call, ringing_call, signal_call, spawn_call_sweeper, start_call,
};
pub(crate) use conversations::delete_transfer;
pub use conversations::{
    add_members, create_group, dissolve_group, get_conversation, list_contacts, list_conversations,
    open_direct, remove_member, update_conversation,
};
pub use drive::{
    add_files as drive_add_files, create_folder as drive_create_folder,
    delete_nodes as drive_delete_nodes, download_node as drive_download_node,
    import_files as drive_import_files, list_chat_files as drive_chat_files,
    list_spaces as drive_spaces, list_trash as drive_trash, move_nodes as drive_move_nodes,
    purge_drive_trash, purge_nodes as drive_purge_nodes, rename_node as drive_rename_node,
    restore_nodes as drive_restore_nodes, snapshot as drive_snapshot, spawn_drive_cleanup_task,
};
pub use drive::{
    cancel_shares as drive_cancel_shares, create_share as drive_create_share,
    list_shares as drive_list_shares, open_shared as drive_open_shared,
    public_download as share_public_download, public_info as share_public_info,
    public_nodes as share_public_nodes, public_unlock as share_public_unlock, purge_expired_shares,
    save_shared as drive_save_shared, update_share as drive_update_share,
};
pub use favorites::{add_favorite, download_favorite_file, list_favorites, remove_favorite};
pub use files::{download_file, lookup_file, typing, upload_file};
pub use messages::{
    clear_conversation, hide_messages, list_messages, mark_read, purge_expired, recall_message,
    search_messages, send_message, spawn_retention_task,
};
pub use pins::{list_pins, pin_message, unpin_message};

/// 已登录且聊天功能开启时的请求上下文。
pub struct ChatUser(pub AuthUser);

impl FromRequestParts<AppState> for ChatUser {
    type Rejection = ServerError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ServerResult<Self> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if !state.config.chat_enabled {
            return Err(ServerError::ChatDisabled);
        }
        Ok(Self(user))
    }
}

fn now_utc() -> NaiveDateTime {
    Utc::now().naive_utc()
}

fn format_time(value: NaiveDateTime) -> String {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn display_name(nickname: &str, username: &str) -> String {
    if nickname.trim().is_empty() {
        username.to_string()
    } else {
        nickname.trim().to_string()
    }
}

async fn user_display_name(pool: &MySqlPool, user_id: &str) -> ServerResult<String> {
    let row = sqlx::query("SELECT username, nickname FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_one(pool)
        .await?;
    Ok(display_name(
        &row.try_get::<String, _>("nickname")?,
        &row.try_get::<String, _>("username")?,
    ))
}

/// 一个会话及当前账号在其中的成员状态。
struct Access {
    id: String,
    kind: ChatConversationKind,
    name: String,
    owner_id: Option<String>,
    role: ChatMemberRole,
    /// 本人清空聊天记录的水位（v3.2.4）：ID 不大于它的消息对本人不可见。
    cleared_before_id: i64,
}

impl Access {
    fn require_group_owner(&self, user_id: &str) -> ServerResult<()> {
        if self.kind != ChatConversationKind::Group {
            return Err(ServerError::BadRequest("只有群聊支持该操作".to_string()));
        }
        if self.owner_id.as_deref() != Some(user_id) {
            return Err(ServerError::Forbidden("只有群主可以操作".to_string()));
        }
        Ok(())
    }
}

/// 公共大厅对所有启用账号开放：首次访问时补建本人的成员记录，已读水位从当前最新消息开始。
async fn ensure_lobby_member(pool: &MySqlPool, user_id: &str) -> ServerResult<()> {
    sqlx::query(
        "INSERT IGNORE INTO chat_members (conversation_id, user_id, role, last_read_msg_id, joined_at)
         SELECT c.id, ?, 'member', COALESCE(c.last_message_id, 0), ?
         FROM chat_conversations c WHERE c.kind = 'channel'",
    )
    .bind(user_id)
    .bind(now_utc())
    .execute(pool)
    .await?;
    Ok(())
}

/// 校验会话存在且当前账号可以访问。
async fn require_access(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
) -> ServerResult<Access> {
    let row = sqlx::query(
        "SELECT id, kind, name, owner_id, dissolved_at FROM chat_conversations WHERE id = ?",
    )
    .bind(conversation_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("会话不存在".to_string()))?;
    if row
        .try_get::<Option<NaiveDateTime>, _>("dissolved_at")?
        .is_some()
    {
        return Err(ServerError::NotFound("群聊已解散".to_string()));
    }
    let id: String = row.try_get("id")?;
    let kind = ChatConversationKind::parse(&row.try_get::<String, _>("kind")?);
    if kind == ChatConversationKind::Channel {
        ensure_lobby_member(&state.pool, user_id).await?;
    }
    let member = sqlx::query(
        "SELECT role, cleared_before_id FROM chat_members WHERE conversation_id = ? AND user_id = ?",
    )
    .bind(&id)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::Forbidden("你不是该会话的成员".to_string()))?;
    Ok(Access {
        kind,
        name: row.try_get("name")?,
        owner_id: row.try_get("owner_id")?,
        role: ChatMemberRole::parse(&member.try_get::<String, _>("role")?),
        cleared_before_id: member.try_get("cleared_before_id")?,
        id,
    })
}

/// 会话事件的接收人（只含启用账号）及其免打扰状态。公共大厅取当前在线账号。
async fn recipients(
    state: &AppState,
    conversation_id: &str,
    kind: ChatConversationKind,
) -> ServerResult<Vec<(String, bool)>> {
    let rows = if kind == ChatConversationKind::Channel {
        let online: Vec<String> = state.events.online_user_ids().into_iter().collect();
        if online.is_empty() {
            return Ok(Vec::new());
        }
        let mut qb = sqlx::QueryBuilder::new(
            "SELECT u.id AS user_id, COALESCE(m.muted, 0) AS muted
             FROM users u
             LEFT JOIN chat_members m ON m.user_id = u.id AND m.conversation_id = ",
        );
        qb.push_bind(conversation_id);
        qb.push(" WHERE u.status = 1 AND u.id IN (");
        let mut ids = qb.separated(", ");
        for id in &online {
            ids.push_bind(id);
        }
        qb.push(")");
        qb.build().fetch_all(&state.pool).await?
    } else {
        sqlx::query(
            "SELECT m.user_id AS user_id, m.muted AS muted
             FROM chat_members m
             INNER JOIN users u ON u.id = m.user_id AND u.status = 1
             WHERE m.conversation_id = ?",
        )
        .bind(conversation_id)
        .fetch_all(&state.pool)
        .await?
    };
    rows.iter()
        .map(|row| {
            // `COALESCE` 后的列类型随 MySQL 推断为整数，两种宽度都接受。
            let muted = row
                .try_get::<i64, _>("muted")
                .or_else(|_| row.try_get::<i8, _>("muted").map(i64::from))?;
            Ok((row.try_get("user_id")?, muted != 0))
        })
        .collect()
}

async fn recipient_ids(
    state: &AppState,
    conversation_id: &str,
    kind: ChatConversationKind,
) -> ServerResult<Vec<String>> {
    Ok(recipients(state, conversation_id, kind)
        .await?
        .into_iter()
        .map(|(id, _)| id)
        .collect())
}

async fn publish_to_conversation(
    state: &AppState,
    conversation_id: &str,
    kind: ChatConversationKind,
    payload: ChatEventPayload,
) -> ServerResult<()> {
    let ids = recipient_ids(state, conversation_id, kind).await?;
    state.events.publish_chat_to_users(&ids, payload);
    Ok(())
}

/// 锁住会话行，串行化同一会话的写入：消息自增 ID 按提交顺序可见，增量补拉不会漏消息。
async fn lock_conversation(conn: &mut MySqlConnection, conversation_id: &str) -> ServerResult<()> {
    let row = sqlx::query("SELECT dissolved_at FROM chat_conversations WHERE id = ? FOR UPDATE")
        .bind(conversation_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ServerError::NotFound("会话不存在".to_string()))?;
    if row
        .try_get::<Option<NaiveDateTime>, _>("dissolved_at")?
        .is_some()
    {
        return Err(ServerError::NotFound("群聊已解散".to_string()));
    }
    Ok(())
}

struct NewMessage<'a> {
    conversation_id: &'a str,
    sender_id: &'a str,
    sender_name: &'a str,
    msg_type: &'a str,
    content: &'a str,
    reply_to_id: Option<i64>,
    client_msg_id: Option<&'a str>,
    /// v3.2.6：图片 / 文件消息引用的文件。
    file_id: Option<&'a str>,
}

/// 写入一条消息并更新会话的最后消息；调用方须已在事务中锁住会话行。
async fn insert_message(conn: &mut MySqlConnection, message: NewMessage<'_>) -> ServerResult<i64> {
    let now = now_utc();
    let id = sqlx::query(
        "INSERT INTO chat_messages
           (conversation_id, sender_id, sender_name_snap, msg_type, content, reply_to_id, client_msg_id, file_id, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(message.conversation_id)
    .bind(message.sender_id)
    .bind(message.sender_name)
    .bind(message.msg_type)
    .bind(message.content)
    .bind(message.reply_to_id)
    .bind(message.client_msg_id)
    .bind(message.file_id)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .last_insert_id() as i64;
    sqlx::query(
        "UPDATE chat_conversations SET last_message_id = ?, last_message_at = ?, updated_at = ?
         WHERE id = ?",
    )
    .bind(id)
    .bind(now)
    .bind(now)
    .bind(message.conversation_id)
    .execute(&mut *conn)
    .await?;
    Ok(id)
}
