//! 通讯录、会话列表、私聊与群聊管理。

use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDateTime;
use sqlx::{MySqlConnection, QueryBuilder, Row};
use task_reminder_core::chat::{
    direct_key, normalize_group_name, transfer_key, AddChatMembersRequest, ChatContact,
    ChatConversationChange, ChatConversationDetail, ChatConversationKind, ChatConversationSummary,
    ChatEventPayload, ChatMember, ChatMemberRole, ChatMessageType, CreateGroupChatRequest,
    OpenDirectChatRequest, UpdateChatConversationRequest, MAX_GROUP_MEMBERS, TRANSFER_NAME,
};
use uuid::Uuid;

use super::messages::{load_messages_by_ids, publish_message_created};
use super::{
    display_name, ensure_lobby_member, format_time, insert_message, lock_conversation, now_utc,
    publish_to_conversation, recipient_ids, require_access, user_display_name, Access, ChatUser,
    NewMessage,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 单个会话的未读数上限（界面超过 99 即显示 `99+`）。
const UNREAD_CAP: i64 = 999;

const CONTACT_COLS: &str = "u.id, u.username, u.nickname, u.avatar_sha256,
    (SELECT MAX(s.last_used_at) FROM user_sessions s WHERE s.user_id = u.id) AS last_active_at";

fn contact_from_row(
    state: &AppState,
    row: &sqlx::mysql::MySqlRow,
) -> Result<ChatContact, sqlx::Error> {
    let id: String = row.try_get("id")?;
    Ok(ChatContact {
        online: state.events.is_online(&id),
        username: row.try_get("username")?,
        nickname: row.try_get("nickname")?,
        last_active_at: row
            .try_get::<Option<NaiveDateTime>, _>("last_active_at")?
            .map(format_time),
        avatar: row.try_get("avatar_sha256")?,
        id,
    })
}

pub async fn list_contacts(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
) -> ServerResult<Json<Vec<ChatContact>>> {
    let rows = sqlx::query(&format!(
        "SELECT {} FROM users u WHERE u.status = 1 AND u.id <> ? ORDER BY u.username",
        CONTACT_COLS
    ))
    .bind(&auth.user_id)
    .fetch_all(&state.pool)
    .await?;
    let contacts = rows
        .iter()
        .map(|row| contact_from_row(&state, row))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(contacts))
}

/// 私聊会话中对方的资料（账号被删除后没有成员记录）。
async fn load_peers(
    state: &AppState,
    user_id: &str,
    conversation_ids: &[String],
) -> ServerResult<HashMap<String, ChatContact>> {
    if conversation_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut qb = QueryBuilder::new(format!(
        "SELECT m.conversation_id, {} FROM chat_members m
         INNER JOIN users u ON u.id = m.user_id
         WHERE m.user_id <> ",
        CONTACT_COLS
    ));
    qb.push_bind(user_id);
    qb.push(" AND m.conversation_id IN (");
    let mut ids = qb.separated(", ");
    for id in conversation_ids {
        ids.push_bind(id);
    }
    qb.push(")");
    let mut peers = HashMap::new();
    for row in qb.build().fetch_all(&state.pool).await? {
        peers.insert(
            row.try_get::<String, _>("conversation_id")?,
            contact_from_row(state, &row)?,
        );
    }
    Ok(peers)
}

/// 当前账号可见的会话摘要，按最后消息时间倒序；`only` 限定单个会话。
pub(super) async fn load_summaries(
    state: &AppState,
    user_id: &str,
    only: Option<&str>,
) -> ServerResult<Vec<ChatConversationSummary>> {
    ensure_lobby_member(&state.pool, user_id).await?;
    let mut qb = QueryBuilder::new(
        "SELECT c.id, c.kind, c.name, c.owner_id, c.last_message_id, c.last_message_at, c.created_at, c.avatar_sha256,
                m.last_read_msg_id, m.muted, m.pinned_at, m.role, m.cleared_before_id,
                (SELECT COUNT(*) FROM chat_messages x
                  WHERE x.conversation_id = c.id AND x.id > m.last_read_msg_id
                    AND (x.sender_id IS NULL OR x.sender_id <> m.user_id)
                    AND x.recalled_at IS NULL) AS unread_count,
                IF(c.kind = 'channel',
                   (SELECT COUNT(*) FROM users u WHERE u.status = 1),
                   (SELECT COUNT(*) FROM chat_members cm WHERE cm.conversation_id = c.id)) AS member_count
         FROM chat_members m
         INNER JOIN chat_conversations c ON c.id = m.conversation_id
         WHERE c.dissolved_at IS NULL AND m.user_id = ",
    );
    qb.push_bind(user_id);
    if let Some(id) = only {
        qb.push(" AND c.id = ");
        qb.push_bind(id);
    }
    qb.push(" ORDER BY COALESCE(c.last_message_at, c.created_at) DESC, c.id");
    let rows = qb.build().fetch_all(&state.pool).await?;

    let mut direct_ids = Vec::new();
    // 会话 ID → 本人可见的最后一条消息 ID（v3.2.4：跳过已清空与本人删除的消息）。
    let mut visible_last: HashMap<String, i64> = HashMap::new();
    let mut candidates = Vec::new();
    for row in &rows {
        let id: String = row.try_get("id")?;
        if row.try_get::<String, _>("kind")? == "direct" {
            direct_ids.push(id.clone());
        }
        let cleared: i64 = row.try_get("cleared_before_id")?;
        if let Some(last) = row.try_get::<Option<i64>, _>("last_message_id")? {
            if last > cleared {
                candidates.push((id, last, cleared));
            }
        }
    }
    let hidden = hidden_among(
        state,
        user_id,
        &candidates.iter().map(|c| c.1).collect::<Vec<_>>(),
    )
    .await?;
    for (conversation_id, last, cleared) in candidates {
        let visible = if hidden.contains(&last) {
            previous_visible(state, user_id, &conversation_id, last, cleared).await?
        } else {
            Some(last)
        };
        if let Some(message_id) = visible {
            visible_last.insert(conversation_id, message_id);
        }
    }
    let last_ids: Vec<i64> = visible_last.values().copied().collect();
    let mut peers = load_peers(state, user_id, &direct_ids).await?;
    let mut last_messages: HashMap<i64, _> = load_messages_by_ids(&state.pool, &last_ids)
        .await?
        .into_iter()
        .map(|message| (message.id, message))
        .collect();

    rows.iter()
        .map(|row| {
            let id: String = row.try_get("id")?;
            let kind = ChatConversationKind::parse(&row.try_get::<String, _>("kind")?);
            let peer = peers.remove(&id);
            let name = match (&kind, &peer) {
                (ChatConversationKind::Direct, Some(peer)) => {
                    display_name(&peer.nickname, &peer.username)
                }
                (ChatConversationKind::Direct, None) => "已删除账号".to_string(),
                _ => row.try_get("name")?,
            };
            let last_message = visible_last
                .get(&id)
                .and_then(|message_id| last_messages.remove(message_id));
            Ok(ChatConversationSummary {
                kind,
                name,
                owner_id: row.try_get("owner_id")?,
                peer,
                member_count: row.try_get("member_count")?,
                last_message,
                last_message_at: row
                    .try_get::<Option<NaiveDateTime>, _>("last_message_at")?
                    .map(format_time),
                unread_count: row.try_get::<i64, _>("unread_count")?.min(UNREAD_CAP),
                last_read_msg_id: row.try_get("last_read_msg_id")?,
                muted: row.try_get::<i8, _>("muted")? != 0,
                my_role: ChatMemberRole::parse(&row.try_get::<String, _>("role")?),
                created_at: format_time(row.try_get("created_at")?),
                avatar: row.try_get("avatar_sha256")?,
                pinned_at: row
                    .try_get::<Option<NaiveDateTime>, _>("pinned_at")?
                    .map(format_time),
                id,
            })
        })
        .collect()
}

/// 给定消息中本人删除过的（v3.2.4）。
async fn hidden_among(
    state: &AppState,
    user_id: &str,
    message_ids: &[i64],
) -> ServerResult<HashSet<i64>> {
    if message_ids.is_empty() {
        return Ok(HashSet::new());
    }
    let mut qb = QueryBuilder::new("SELECT message_id FROM chat_message_hidden WHERE user_id = ");
    qb.push_bind(user_id);
    qb.push(" AND message_id IN (");
    let mut list = qb.separated(", ");
    for id in message_ids {
        list.push_bind(*id);
    }
    qb.push(")");
    qb.build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|row| Ok(row.try_get::<i64, _>("message_id")?))
        .collect()
}

/// 最后一条消息被本人删除时，向前找本人可见的上一条。
async fn previous_visible(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
    before: i64,
    cleared: i64,
) -> ServerResult<Option<i64>> {
    let row = sqlx::query(
        "SELECT x.id FROM chat_messages x
         WHERE x.conversation_id = ? AND x.id < ? AND x.id > ?
           AND NOT EXISTS (SELECT 1 FROM chat_message_hidden h
                           WHERE h.user_id = ? AND h.message_id = x.id)
         ORDER BY x.id DESC LIMIT 1",
    )
    .bind(conversation_id)
    .bind(before)
    .bind(cleared)
    .bind(user_id)
    .fetch_optional(&state.pool)
    .await?;
    Ok(row.map(|row| row.try_get("id")).transpose()?)
}

pub(super) async fn load_summary(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
) -> ServerResult<ChatConversationSummary> {
    load_summaries(state, user_id, Some(conversation_id))
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("会话不存在".to_string()))
}

async fn load_detail(
    state: &AppState,
    user_id: &str,
    access: &Access,
) -> ServerResult<ChatConversationDetail> {
    let conversation = load_summary(state, user_id, &access.id).await?;
    let rows = if access.kind == ChatConversationKind::Channel {
        sqlx::query(
            "SELECT u.id, u.username, u.nickname, u.status, u.avatar_sha256, 'member' AS role
             FROM users u WHERE u.status = 1 ORDER BY u.username",
        )
        .fetch_all(&state.pool)
        .await?
    } else {
        sqlx::query(
            "SELECT u.id, u.username, u.nickname, u.status, u.avatar_sha256, m.role AS role
             FROM chat_members m INNER JOIN users u ON u.id = m.user_id
             WHERE m.conversation_id = ?
             ORDER BY m.role = 'owner' DESC, m.joined_at, u.username",
        )
        .bind(&access.id)
        .fetch_all(&state.pool)
        .await?
    };
    let members = rows
        .iter()
        .map(|row| {
            let user_id: String = row.try_get("id")?;
            Ok(ChatMember {
                online: state.events.is_online(&user_id),
                username: row.try_get("username")?,
                nickname: row.try_get("nickname")?,
                role: ChatMemberRole::parse(&row.try_get::<String, _>("role")?),
                enabled: row.try_get::<i8, _>("status")? == 1,
                avatar: row.try_get("avatar_sha256")?,
                user_id,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()?;
    Ok(ChatConversationDetail {
        conversation,
        members,
    })
}

pub async fn list_conversations(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
) -> ServerResult<Json<Vec<ChatConversationSummary>>> {
    ensure_transfer(&state, &auth.user_id).await?;
    Ok(Json(load_summaries(&state, &auth.user_id, None).await?))
}

/// 文件传输助手（v3.2.21）：每个账号一个，第一次取会话列表时创建。
async fn ensure_transfer(state: &AppState, user_id: &str) -> ServerResult<()> {
    let key = transfer_key(user_id);
    let exists = sqlx::query(
        "SELECT 1 FROM chat_conversations c
         INNER JOIN chat_members m ON m.conversation_id = c.id AND m.user_id = ?
         WHERE c.direct_key = ?",
    )
    .bind(user_id)
    .bind(&key)
    .fetch_optional(&state.pool)
    .await?
    .is_some();
    if exists {
        return Ok(());
    }
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    // 几台设备同时首次打开时由唯一键保证只有一个。
    sqlx::query(
        "INSERT IGNORE INTO chat_conversations (id, kind, name, direct_key, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(ChatConversationKind::Transfer.as_str())
    .bind(TRANSFER_NAME)
    .bind(&key)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let id: String =
        sqlx::query_scalar("SELECT id FROM chat_conversations WHERE direct_key = ? FOR UPDATE")
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?;
    add_member_row(&mut tx, &id, user_id, "member", 0).await?;
    tx.commit().await?;
    Ok(())
}

/// 删除账号时一并删除他的文件传输助手；消息随会话级联删除，文件由“清理未引用文件”回收。
pub(crate) async fn delete_transfer(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<()> {
    sqlx::query("DELETE FROM chat_conversations WHERE direct_key = ?")
        .bind(transfer_key(user_id))
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn get_conversation(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<ChatConversationDetail>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    Ok(Json(load_detail(&state, &auth.user_id, &access).await?))
}

fn conversation_updated(conversation_id: &str, change: ChatConversationChange) -> ChatEventPayload {
    ChatEventPayload::ConversationUpdated {
        conversation_id: conversation_id.to_string(),
        change,
    }
}

/// 发起或获取私聊：同一对账号只会有一个会话。
pub async fn open_direct(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Json(payload): Json<OpenDirectChatRequest>,
) -> ServerResult<Json<ChatConversationSummary>> {
    let peer_id = payload.peer_user_id.trim();
    if peer_id == auth.user_id {
        return Err(ServerError::BadRequest("不能和自己发起私聊".to_string()));
    }
    let enabled = sqlx::query("SELECT 1 FROM users WHERE id = ? AND status = 1")
        .bind(peer_id)
        .fetch_optional(&state.pool)
        .await?
        .is_some();
    if !enabled {
        return Err(ServerError::NotFound("对方账号不存在或已停用".to_string()));
    }

    let key = direct_key(&auth.user_id, peer_id);
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    // 唯一键兜底并发：双方同时发起时后到的插入被忽略，随后读到同一条会话。
    let created = sqlx::query(
        "INSERT IGNORE INTO chat_conversations (id, kind, name, direct_key, created_at, updated_at)
         VALUES (?, 'direct', '', ?, ?, ?)",
    )
    .bind(Uuid::new_v4().to_string())
    .bind(&key)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        > 0;
    let id: String =
        sqlx::query("SELECT id FROM chat_conversations WHERE direct_key = ? FOR UPDATE")
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?
            .try_get("id")?;
    for user_id in [auth.user_id.as_str(), peer_id] {
        add_member_row(&mut tx, &id, user_id, "member", 0).await?;
    }
    tx.commit().await?;

    if created {
        state.events.publish_chat(
            &auth.user_id,
            conversation_updated(&id, ChatConversationChange::Created),
        );
    }
    Ok(Json(load_summary(&state, &auth.user_id, &id).await?))
}

async fn add_member_row(
    conn: &mut MySqlConnection,
    conversation_id: &str,
    user_id: &str,
    role: &str,
    last_read_msg_id: i64,
) -> ServerResult<()> {
    sqlx::query(
        "INSERT IGNORE INTO chat_members (conversation_id, user_id, role, last_read_msg_id, joined_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(conversation_id)
    .bind(user_id)
    .bind(role)
    .bind(last_read_msg_id)
    .bind(now_utc())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 校验要加入的账号都存在且启用，返回去重后的 `(id, 显示名)`。
async fn resolve_new_members(
    state: &AppState,
    ids: &[String],
    exclude: &str,
) -> ServerResult<Vec<(String, String)>> {
    let mut seen = HashSet::new();
    let ids: Vec<&str> = ids
        .iter()
        .map(|id| id.trim())
        .filter(|id| !id.is_empty() && *id != exclude && seen.insert(*id))
        .collect();
    if ids.is_empty() {
        return Err(ServerError::BadRequest("请选择群成员".to_string()));
    }
    if ids.len() > MAX_GROUP_MEMBERS {
        return Err(group_full());
    }
    let mut qb =
        QueryBuilder::new("SELECT id, username, nickname FROM users WHERE status = 1 AND id IN (");
    let mut list = qb.separated(", ");
    for id in &ids {
        list.push_bind(*id);
    }
    qb.push(")");
    let mut found = HashMap::new();
    for row in qb.build().fetch_all(&state.pool).await? {
        found.insert(
            row.try_get::<String, _>("id")?,
            display_name(
                &row.try_get::<String, _>("nickname")?,
                &row.try_get::<String, _>("username")?,
            ),
        );
    }
    ids.into_iter()
        .map(|id| {
            found
                .get(id)
                .map(|name| (id.to_string(), name.clone()))
                .ok_or_else(|| ServerError::BadRequest("所选账号不存在或已停用".to_string()))
        })
        .collect()
}

fn group_full() -> ServerError {
    ServerError::BadRequest(format!("群聊最多 {} 人", MAX_GROUP_MEMBERS))
}

/// 写一条群系统消息（以操作人为发送者，对其他成员计入未读）。
pub(super) async fn system_message(
    conn: &mut MySqlConnection,
    conversation_id: &str,
    actor_id: &str,
    actor_name: &str,
    content: &str,
) -> ServerResult<i64> {
    insert_message(
        conn,
        NewMessage {
            conversation_id,
            sender_id: actor_id,
            sender_name: actor_name,
            msg_type: ChatMessageType::System.as_str(),
            content,
            reply_to_id: None,
            client_msg_id: None,
            file_id: None,
        },
    )
    .await
}

/// 成员变动后通知现有成员刷新会话并推送系统消息。
pub(super) async fn announce_group_change(
    state: &AppState,
    conversation_id: &str,
    change: ChatConversationChange,
    message_id: i64,
) -> ServerResult<()> {
    publish_to_conversation(
        state,
        conversation_id,
        ChatConversationKind::Group,
        conversation_updated(conversation_id, change),
    )
    .await?;
    publish_message_created(state, message_id).await
}

pub async fn create_group(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Json(payload): Json<CreateGroupChatRequest>,
) -> ServerResult<Json<ChatConversationSummary>> {
    let name = normalize_group_name(&payload.name).map_err(ServerError::BadRequest)?;
    let members = resolve_new_members(&state, &payload.member_ids, &auth.user_id).await?;
    if members.len() + 1 > MAX_GROUP_MEMBERS {
        return Err(group_full());
    }
    let actor = user_display_name(&state.pool, &auth.user_id).await?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc();

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO chat_conversations (id, kind, name, owner_id, created_at, updated_at)
         VALUES (?, 'group', ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&name)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    add_member_row(&mut tx, &id, &auth.user_id, "owner", 0).await?;
    for (user_id, _) in &members {
        add_member_row(&mut tx, &id, user_id, "member", 0).await?;
    }
    let message_id = system_message(
        &mut tx,
        &id,
        &auth.user_id,
        &actor,
        &format!("{} 创建了群聊", actor),
    )
    .await?;
    tx.commit().await?;

    announce_group_change(&state, &id, ChatConversationChange::Created, message_id).await?;
    Ok(Json(load_summary(&state, &auth.user_id, &id).await?))
}

/// 群主改群名；任意成员切换本人对本会话的免打扰与列表置顶（v3.2.17）。
pub async fn update_conversation(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdateChatConversationRequest>,
) -> ServerResult<Json<ChatConversationSummary>> {
    let access = require_access(&state, &auth.user_id, &id).await?;

    let rename = match payload.name.as_deref() {
        Some(raw) => {
            access.require_group_owner(&auth.user_id)?;
            let name = normalize_group_name(raw).map_err(ServerError::BadRequest)?;
            (name != access.name).then_some(name)
        }
        None => None,
    };

    if let Some(muted) = payload.muted {
        sqlx::query("UPDATE chat_members SET muted = ? WHERE conversation_id = ? AND user_id = ?")
            .bind(muted)
            .bind(&access.id)
            .bind(&auth.user_id)
            .execute(&state.pool)
            .await?;
    }
    if let Some(pinned) = payload.pinned {
        sqlx::query(
            "UPDATE chat_members SET pinned_at = ? WHERE conversation_id = ? AND user_id = ?",
        )
        .bind(pinned.then(now_utc))
        .bind(&access.id)
        .bind(&auth.user_id)
        .execute(&state.pool)
        .await?;
    }
    if payload.muted.is_some() || payload.pinned.is_some() {
        state.events.publish_chat(
            &auth.user_id,
            conversation_updated(&access.id, ChatConversationChange::Preferences),
        );
    }

    if let Some(name) = rename {
        let actor = user_display_name(&state.pool, &auth.user_id).await?;
        let mut tx = state.pool.begin().await?;
        lock_conversation(&mut tx, &access.id).await?;
        sqlx::query("UPDATE chat_conversations SET name = ?, updated_at = ? WHERE id = ?")
            .bind(&name)
            .bind(now_utc())
            .bind(&access.id)
            .execute(&mut *tx)
            .await?;
        let message_id = system_message(
            &mut tx,
            &access.id,
            &auth.user_id,
            &actor,
            &format!("{} 将群名改为「{}」", actor, name),
        )
        .await?;
        tx.commit().await?;
        announce_group_change(
            &state,
            &access.id,
            ChatConversationChange::Renamed,
            message_id,
        )
        .await?;
    }

    Ok(Json(load_summary(&state, &auth.user_id, &access.id).await?))
}

pub async fn add_members(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<AddChatMembersRequest>,
) -> ServerResult<Json<ChatConversationDetail>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    access.require_group_owner(&auth.user_id)?;
    let requested = resolve_new_members(&state, &payload.user_ids, &auth.user_id).await?;
    let actor = user_display_name(&state.pool, &auth.user_id).await?;

    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    let rows = sqlx::query(
        "SELECT m.user_id, c.last_message_id FROM chat_members m
         INNER JOIN chat_conversations c ON c.id = m.conversation_id
         WHERE m.conversation_id = ?",
    )
    .bind(&access.id)
    .fetch_all(&mut *tx)
    .await?;
    let mut existing = HashSet::new();
    let mut last_message_id = 0;
    for row in &rows {
        existing.insert(row.try_get::<String, _>("user_id")?);
        last_message_id = row
            .try_get::<Option<i64>, _>("last_message_id")?
            .unwrap_or(0);
    }
    let added: Vec<_> = requested
        .into_iter()
        .filter(|(user_id, _)| !existing.contains(user_id))
        .collect();
    if added.is_empty() {
        return Err(ServerError::Conflict("所选账号已在群聊中".to_string()));
    }
    if existing.len() + added.len() > MAX_GROUP_MEMBERS {
        return Err(group_full());
    }
    for (user_id, _) in &added {
        // 新成员能看到之前的消息，但不计为未读。
        add_member_row(&mut tx, &access.id, user_id, "member", last_message_id).await?;
    }
    let names: Vec<&str> = added.iter().map(|(_, name)| name.as_str()).collect();
    let message_id = system_message(
        &mut tx,
        &access.id,
        &auth.user_id,
        &actor,
        &format!("{} 邀请 {} 加入了群聊", actor, names.join("、")),
    )
    .await?;
    tx.commit().await?;

    announce_group_change(
        &state,
        &access.id,
        ChatConversationChange::MembersChanged,
        message_id,
    )
    .await?;
    Ok(Json(load_detail(&state, &auth.user_id, &access).await?))
}

/// 退群（本人）或移出成员（群主）。
pub async fn remove_member(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path((id, target_id)): Path<(String, String)>,
) -> ServerResult<StatusCode> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    if access.kind != ChatConversationKind::Group {
        return Err(ServerError::BadRequest("只有群聊支持该操作".to_string()));
    }
    let leaving = target_id == auth.user_id;
    if leaving {
        if access.role == ChatMemberRole::Owner {
            return Err(ServerError::BadRequest(
                "群主不能退群，可以解散群聊".to_string(),
            ));
        }
    } else {
        access.require_group_owner(&auth.user_id)?;
    }
    let actor = user_display_name(&state.pool, &auth.user_id).await?;
    let content = if leaving {
        format!("{} 退出了群聊", actor)
    } else {
        let target = user_display_name(&state.pool, &target_id)
            .await
            .map_err(|_| ServerError::NotFound("该账号不在群聊中".to_string()))?;
        format!("{} 将 {} 移出了群聊", actor, target)
    };

    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    let removed = sqlx::query("DELETE FROM chat_members WHERE conversation_id = ? AND user_id = ?")
        .bind(&access.id)
        .bind(&target_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if removed == 0 {
        return Err(ServerError::NotFound("该账号不在群聊中".to_string()));
    }
    let message_id = system_message(&mut tx, &access.id, &auth.user_id, &actor, &content).await?;
    tx.commit().await?;

    state.events.publish_chat(
        &target_id,
        conversation_updated(&access.id, ChatConversationChange::Removed),
    );
    announce_group_change(
        &state,
        &access.id,
        ChatConversationChange::MembersChanged,
        message_id,
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn dissolve_group(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<StatusCode> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    access.require_group_owner(&auth.user_id)?;
    let members = recipient_ids(&state, &access.id, access.kind).await?;
    let now = now_utc();
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE chat_conversations SET dissolved_at = ?, updated_at = ? WHERE id = ?")
        .bind(now)
        .bind(now)
        .bind(&access.id)
        .execute(&mut *tx)
        .await?;
    super::drive::delete_conversation_space(&mut tx, &access.id).await?;
    tx.commit().await?;
    state.events.publish_chat_to_users(
        &members,
        conversation_updated(&access.id, ChatConversationChange::Dissolved),
    );
    Ok(StatusCode::NO_CONTENT)
}
