//! 消息分页、发送、撤回、已读水位与过期清理。

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    Json,
};
use chrono::{Duration, NaiveDateTime};
use serde::Deserialize;
use sqlx::{MySqlPool, QueryBuilder, Row};
use task_reminder_core::chat::{
    attachment_summary, like_pattern, normalize_file_name, normalize_hide_ids,
    normalize_message_content, normalize_search_terms, ChatAttachment, ChatCallRecord,
    ChatCallResult, ChatConversationKind, ChatEventPayload, ChatMessage, ChatMessagePage,
    ChatMessageType, ChatReplyPreview, ChatSearchPage, ClearChatResponse, HideChatMessagesRequest,
    HideChatMessagesResponse, MarkChatReadRequest, MarkChatReadResponse, SendChatMessageRequest,
    DEFAULT_MESSAGE_PAGE, DEFAULT_SEARCH_PAGE, MAX_CLIENT_MSG_ID_CHARS, MAX_MESSAGE_PAGE,
    MAX_SEARCH_PAGE, RECALL_WINDOW_SECONDS,
};

use super::{
    format_time, insert_message, lock_conversation, now_utc, publish_to_conversation, recipients,
    require_access, user_display_name, Access, ChatUser, NewMessage,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 引用摘要的最大字符数。
const REPLY_PREVIEW_CHARS: usize = 100;
/// 过期消息每批删除条数，避免长事务。
const PURGE_BATCH: i64 = 2000;

const MESSAGE_COLS: &str = "id, conversation_id, sender_id, sender_name_snap, msg_type, content,
    reply_to_id, client_msg_id, file_id, call_result, call_seconds, recalled_at, recalled_by, created_at";

fn message_from_row(row: &sqlx::mysql::MySqlRow) -> Result<ChatMessage, sqlx::Error> {
    let msg_type = ChatMessageType::parse(&row.try_get::<String, _>("msg_type")?);
    let content: String = row.try_get("content")?;
    // 附件的大小与哈希由 `attach_files` 补齐；文件已被清理时保持 `available = false`。
    let attachment = row
        .try_get::<Option<String>, _>("file_id")?
        .filter(|_| matches!(msg_type, ChatMessageType::Image | ChatMessageType::File))
        .map(|id| ChatAttachment {
            id,
            name: content.clone(),
            size: 0,
            mime: String::new(),
            sha256: String::new(),
            thumbnail_sha256: None,
            available: false,
        });
    Ok(ChatMessage {
        id: row.try_get("id")?,
        conversation_id: row.try_get("conversation_id")?,
        sender_id: row.try_get("sender_id")?,
        sender_name: row.try_get("sender_name_snap")?,
        msg_type,
        content,
        attachment,
        reply_to_id: row.try_get("reply_to_id")?,
        reply_to: None,
        client_msg_id: row.try_get("client_msg_id")?,
        created_at: format_time(row.try_get("created_at")?),
        recalled_at: row
            .try_get::<Option<NaiveDateTime>, _>("recalled_at")?
            .map(format_time),
        recalled_by: row.try_get("recalled_by")?,
        call: match row.try_get::<Option<String>, _>("call_result")? {
            Some(result) => Some(ChatCallRecord {
                result: ChatCallResult::parse(&result),
                duration_seconds: row
                    .try_get::<Option<i32>, _>("call_seconds")?
                    .unwrap_or(0)
                    .into(),
            }),
            None => None,
        },
    })
}

async fn fetch_by_ids(pool: &MySqlPool, ids: &[i64]) -> ServerResult<Vec<ChatMessage>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb = QueryBuilder::new(format!(
        "SELECT {} FROM chat_messages WHERE id IN (",
        MESSAGE_COLS
    ));
    let mut list = qb.separated(", ");
    for id in ids {
        list.push_bind(*id);
    }
    qb.push(") ORDER BY id");
    let rows = qb.build().fetch_all(pool).await?;
    Ok(rows
        .iter()
        .map(message_from_row)
        .collect::<Result<Vec<_>, _>>()?)
}

/// 补齐附件的大小、类型与哈希（v3.2.6）。
pub(super) async fn attach_files(
    pool: &MySqlPool,
    attachments: impl Iterator<Item = &mut ChatAttachment>,
) -> ServerResult<()> {
    let attachments: Vec<&mut ChatAttachment> = attachments.collect();
    if attachments.is_empty() {
        return Ok(());
    }
    let mut qb = QueryBuilder::new(
        "SELECT id, size, mime, sha256, thumbnail_sha256 FROM chat_files WHERE id IN (",
    );
    let mut list = qb.separated(", ");
    for attachment in &attachments {
        list.push_bind(attachment.id.clone());
    }
    qb.push(")");
    let rows = qb.build().fetch_all(pool).await?;
    let mut files = HashMap::new();
    for row in &rows {
        files.insert(
            row.try_get::<String, _>("id")?,
            (
                row.try_get::<i64, _>("size")?,
                row.try_get::<String, _>("mime")?,
                row.try_get::<String, _>("sha256")?,
                row.try_get::<Option<String>, _>("thumbnail_sha256")?,
            ),
        );
    }
    for attachment in attachments {
        if let Some((size, mime, sha256, thumbnail)) = files.get(&attachment.id) {
            attachment.size = *size;
            attachment.mime = mime.clone();
            attachment.sha256 = sha256.clone();
            attachment.thumbnail_sha256 = thumbnail.clone();
            attachment.available = true;
        }
    }
    Ok(())
}

/// 补齐引用摘要与附件信息（只引用同一会话内的消息；原消息已清理时摘要为空）。
async fn attach_replies(pool: &MySqlPool, messages: &mut [ChatMessage]) -> ServerResult<()> {
    attach_files(
        pool,
        messages.iter_mut().filter_map(|m| m.attachment.as_mut()),
    )
    .await?;
    let ids: Vec<i64> = messages.iter().filter_map(|m| m.reply_to_id).collect();
    let originals: HashMap<i64, ChatMessage> = fetch_by_ids(pool, &ids)
        .await?
        .into_iter()
        .map(|m| (m.id, m))
        .collect();
    for message in messages {
        message.reply_to = message
            .reply_to_id
            .and_then(|id| originals.get(&id))
            .filter(|original| original.conversation_id == message.conversation_id)
            .map(|original| ChatReplyPreview {
                id: original.id,
                sender_id: original.sender_id.clone(),
                sender_name: original.sender_name.clone(),
                content: attachment_summary(original.msg_type, &original.content).unwrap_or_else(
                    || original.content.chars().take(REPLY_PREVIEW_CHARS).collect(),
                ),
                recalled: original.recalled_at.is_some(),
            });
    }
    Ok(())
}

pub(super) async fn load_messages_by_ids(
    pool: &MySqlPool,
    ids: &[i64],
) -> ServerResult<Vec<ChatMessage>> {
    let mut messages = fetch_by_ids(pool, ids).await?;
    attach_replies(pool, &mut messages).await?;
    Ok(messages)
}

async fn load_message(pool: &MySqlPool, id: i64) -> ServerResult<ChatMessage> {
    load_messages_by_ids(pool, &[id])
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("消息不存在".to_string()))
}

/// 向会话成员推送新消息事件（每个接收人带上自己的免打扰状态）。
pub(super) async fn publish_message_created(state: &AppState, message_id: i64) -> ServerResult<()> {
    let message = load_message(&state.pool, message_id).await?;
    let row = sqlx::query("SELECT kind, name FROM chat_conversations WHERE id = ?")
        .bind(&message.conversation_id)
        .fetch_one(&state.pool)
        .await?;
    let kind = ChatConversationKind::parse(&row.try_get::<String, _>("kind")?);
    let conversation_name = if kind == ChatConversationKind::Direct {
        message.sender_name.clone()
    } else {
        row.try_get("name")?
    };
    for (user_id, muted) in recipients(state, &message.conversation_id, kind).await? {
        state.events.publish_chat(
            &user_id,
            ChatEventPayload::MessageCreated {
                conversation_id: message.conversation_id.clone(),
                conversation_kind: kind,
                conversation_name: conversation_name.clone(),
                muted,
                message: Box::new(message.clone()),
            },
        );
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageQuery {
    /// 向上翻页：只取 ID 小于它的消息。
    #[serde(default)]
    before_id: Option<i64>,
    /// 增量补拉：只取 ID 大于它的消息。
    #[serde(default)]
    after_id: Option<i64>,
    /// v3.2.4：取某条消息前后的上下文（含它本身），用于搜索结果与引用定位。
    #[serde(default)]
    around_id: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

/// 本人可见的消息（v3.2.4）：排除本人已删除与清空水位以前的消息。
pub(super) fn visible_messages(
    access: &Access,
    user_id: &str,
) -> QueryBuilder<'static, sqlx::MySql> {
    let mut qb = QueryBuilder::new(format!(
        "SELECT {} FROM chat_messages WHERE conversation_id = ",
        MESSAGE_COLS
    ));
    qb.push_bind(access.id.clone());
    if access.cleared_before_id > 0 {
        qb.push(" AND id > ");
        qb.push_bind(access.cleared_before_id);
    }
    qb.push(" AND NOT EXISTS (SELECT 1 FROM chat_message_hidden h WHERE h.user_id = ");
    qb.push_bind(user_id.to_string());
    qb.push(" AND h.message_id = chat_messages.id)");
    qb
}

pub(super) async fn fetch_rows(
    pool: &MySqlPool,
    mut qb: QueryBuilder<'static, sqlx::MySql>,
) -> ServerResult<Vec<ChatMessage>> {
    let rows = qb.build().fetch_all(pool).await?;
    Ok(rows
        .iter()
        .map(message_from_row)
        .collect::<Result<Vec<_>, _>>()?)
}

pub async fn list_messages(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Query(query): Query<MessageQuery>,
) -> ServerResult<Json<ChatMessagePage>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let limit = query
        .limit
        .unwrap_or(DEFAULT_MESSAGE_PAGE)
        .clamp(1, MAX_MESSAGE_PAGE);

    if let Some(around) = query.around_id {
        // 目标消息及更早的占一半多一点，更新的占其余。
        let older_limit = limit - limit / 2;
        let newer_limit = limit / 2;
        let mut qb = visible_messages(&access, &auth.user_id);
        qb.push(" AND id <= ");
        qb.push_bind(around);
        qb.push(" ORDER BY id DESC LIMIT ");
        qb.push_bind(older_limit + 1);
        let mut older = fetch_rows(&state.pool, qb).await?;
        let has_more = older.len() as i64 > older_limit;
        older.truncate(older_limit as usize);
        older.reverse();

        let mut newer = Vec::new();
        let mut has_newer = false;
        if newer_limit > 0 {
            let mut qb = visible_messages(&access, &auth.user_id);
            qb.push(" AND id > ");
            qb.push_bind(around);
            qb.push(" ORDER BY id ASC LIMIT ");
            qb.push_bind(newer_limit + 1);
            newer = fetch_rows(&state.pool, qb).await?;
            has_newer = newer.len() as i64 > newer_limit;
            newer.truncate(newer_limit as usize);
        }
        let mut messages = older;
        messages.extend(newer);
        attach_replies(&state.pool, &mut messages).await?;
        return Ok(Json(ChatMessagePage {
            messages,
            has_more,
            has_newer,
        }));
    }

    let mut qb = visible_messages(&access, &auth.user_id);
    let forward = query.after_id.is_some();
    if let Some(after) = query.after_id {
        qb.push(" AND id > ");
        qb.push_bind(after);
        qb.push(" ORDER BY id ASC LIMIT ");
    } else {
        if let Some(before) = query.before_id {
            qb.push(" AND id < ");
            qb.push_bind(before);
        }
        qb.push(" ORDER BY id DESC LIMIT ");
    }
    qb.push_bind(limit + 1);
    let mut messages = fetch_rows(&state.pool, qb).await?;
    let has_more = messages.len() as i64 > limit;
    messages.truncate(limit as usize);
    if !forward {
        messages.reverse();
    }
    attach_replies(&state.pool, &mut messages).await?;
    Ok(Json(ChatMessagePage {
        messages,
        has_more,
        has_newer: false,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchQuery {
    #[serde(default)]
    q: String,
    /// 翻页：只取 ID 小于它的匹配结果。
    #[serde(default)]
    before_id: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

/// v3.2.4：在会话中搜索历史消息（多个词须同时包含），最新的在前；不含撤回、系统与本人已删除的消息。
pub async fn search_messages(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Query(query): Query<SearchQuery>,
) -> ServerResult<Json<ChatSearchPage>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let terms = normalize_search_terms(&query.q).map_err(ServerError::BadRequest)?;
    let limit = query
        .limit
        .unwrap_or(DEFAULT_SEARCH_PAGE)
        .clamp(1, MAX_SEARCH_PAGE);

    let mut qb = visible_messages(&access, &auth.user_id);
    // v3.2.6：文件消息按文件名参与搜索。
    qb.push(" AND recalled_at IS NULL AND msg_type IN (");
    qb.push_bind(ChatMessageType::Text.as_str());
    qb.push(", ");
    qb.push_bind(ChatMessageType::File.as_str());
    qb.push(")");
    for term in &terms {
        qb.push(" AND content LIKE ");
        qb.push_bind(like_pattern(term));
        qb.push(" ESCAPE '!'");
    }
    if let Some(before) = query.before_id {
        qb.push(" AND id < ");
        qb.push_bind(before);
    }
    qb.push(" ORDER BY id DESC LIMIT ");
    qb.push_bind(limit + 1);
    let mut messages = fetch_rows(&state.pool, qb).await?;
    let has_more = messages.len() as i64 > limit;
    messages.truncate(limit as usize);
    attach_replies(&state.pool, &mut messages).await?;
    Ok(Json(ChatSearchPage { messages, has_more }))
}

/// v3.2.4：删除消息，默认只对本人隐藏（其他成员仍可见），同步给本人的全部设备；
/// `forEveryone` 为真时从所有成员的聊天记录中删除。
pub async fn hide_messages(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<HideChatMessagesRequest>,
) -> ServerResult<Json<HideChatMessagesResponse>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let ids = normalize_hide_ids(&payload.message_ids).map_err(ServerError::BadRequest)?;
    // 文件传输助手里没有别人，删除就是真的删除，不留隐藏记录占空间（v3.2.21）。
    if payload.for_everyone || access.kind == ChatConversationKind::Transfer {
        delete_for_everyone(&state, &auth.user_id, &access, &ids).await?;
        return Ok(Json(HideChatMessagesResponse {
            conversation_id: access.id,
            message_ids: ids,
        }));
    }
    let mut qb = QueryBuilder::new("SELECT id FROM chat_messages WHERE conversation_id = ");
    qb.push_bind(&access.id);
    qb.push(" AND id IN (");
    let mut list = qb.separated(", ");
    for message_id in &ids {
        list.push_bind(*message_id);
    }
    qb.push(") ORDER BY id");
    let found: Vec<i64> = qb
        .build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|row| row.try_get("id"))
        .collect::<Result<_, _>>()?;
    if found.is_empty() {
        return Err(ServerError::NotFound("消息不存在".to_string()));
    }
    let now = now_utc();
    let mut qb = QueryBuilder::new(
        "INSERT IGNORE INTO chat_message_hidden (user_id, message_id, conversation_id, hidden_at) ",
    );
    qb.push_values(&found, |mut row, message_id| {
        row.push_bind(&auth.user_id)
            .push_bind(*message_id)
            .push_bind(&access.id)
            .push_bind(now);
    });
    qb.build().execute(&state.pool).await?;
    state.events.publish_chat(
        &auth.user_id,
        ChatEventPayload::MessagesHidden {
            conversation_id: access.id.clone(),
            message_ids: found.clone(),
            for_everyone: false,
        },
    );
    Ok(Json(HideChatMessagesResponse {
        conversation_id: access.id,
        message_ids: found,
    }))
}

/// 从所有成员的聊天记录中删除：直接删掉消息行（置顶与本人隐藏记录级联删除），不留“已撤回”的痕迹，也没有时限。
/// 已经不存在的消息按成功处理，网络中断后的重试不会报错。任何一条没有权限时整批都不删除。
async fn delete_for_everyone(
    state: &AppState,
    user_id: &str,
    access: &Access,
    ids: &[i64],
) -> ServerResult<()> {
    let matching = |sql: &str| {
        let mut qb = QueryBuilder::<sqlx::MySql>::new(sql);
        let mut list = qb.separated(", ");
        for id in ids {
            list.push_bind(*id);
        }
        qb.push(") AND conversation_id = ");
        qb.push_bind(access.id.clone());
        qb
    };
    let group_owner =
        access.kind == ChatConversationKind::Group && access.owner_id.as_deref() == Some(user_id);

    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    let rows = matching("SELECT id, sender_id, msg_type FROM chat_messages WHERE id IN (")
        .push(" ORDER BY id")
        .build()
        .fetch_all(&mut *tx)
        .await?;
    let mut found: Vec<i64> = Vec::with_capacity(rows.len());
    for row in &rows {
        if matches!(
            ChatMessageType::parse(&row.try_get::<String, _>("msg_type")?),
            ChatMessageType::System | ChatMessageType::Call
        ) {
            return Err(ServerError::BadRequest(
                "系统消息和通话记录只能从自己的聊天记录中删除".to_string(),
            ));
        }
        let own = row.try_get::<Option<String>, _>("sender_id")?.as_deref() == Some(user_id);
        if !own && !group_owner {
            return Err(ServerError::Forbidden(
                "别人发的消息只能从自己的聊天记录中删除".to_string(),
            ));
        }
        found.push(row.try_get("id")?);
    }
    if found.is_empty() {
        return Ok(());
    }
    let unpinned = !matching("SELECT message_id FROM chat_message_pins WHERE message_id IN (")
        .build()
        .fetch_all(&mut *tx)
        .await?
        .is_empty();
    // 先删消息再清收藏：与“收藏”并发时，后到的收藏已经读不到原消息。
    matching("DELETE FROM chat_messages WHERE id IN (")
        .build()
        .execute(&mut *tx)
        .await?;
    // 文件传输助手里删的是自己的消息，自己的收藏与其他会话一样保留快照。
    let unfavorited = if access.kind == ChatConversationKind::Transfer {
        Vec::new()
    } else {
        super::favorites::remove_deleted(&mut tx, &found).await?
    };
    sqlx::query(
        "UPDATE chat_conversations
         SET last_message_id = (SELECT MAX(m.id) FROM chat_messages m WHERE m.conversation_id = ?)
         WHERE id = ?",
    )
    .bind(&access.id)
    .bind(&access.id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    super::favorites::announce_deleted(state, &unfavorited);
    publish_to_conversation(
        state,
        &access.id,
        access.kind,
        ChatEventPayload::MessagesHidden {
            conversation_id: access.id.clone(),
            message_ids: found,
            for_everyone: true,
        },
    )
    .await?;
    if unpinned {
        super::pins::announce_pins(state, access).await?;
    }
    Ok(())
}

/// v3.2.4：清空聊天记录（只对本人），已读水位同时推进到最后一条消息。
pub async fn clear_conversation(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<ClearChatResponse>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    sqlx::query(
        "UPDATE chat_members m
         INNER JOIN chat_conversations c ON c.id = m.conversation_id
         SET m.cleared_before_id = GREATEST(m.cleared_before_id, COALESCE(c.last_message_id, 0)),
             m.last_read_msg_id = GREATEST(m.last_read_msg_id, COALESCE(c.last_message_id, 0))
         WHERE m.conversation_id = ? AND m.user_id = ?",
    )
    .bind(&access.id)
    .bind(&auth.user_id)
    .execute(&state.pool)
    .await?;
    let row = sqlx::query(
        "SELECT cleared_before_id, last_read_msg_id FROM chat_members
         WHERE conversation_id = ? AND user_id = ?",
    )
    .bind(&access.id)
    .bind(&auth.user_id)
    .fetch_one(&state.pool)
    .await?;
    let cleared_before_id: i64 = row.try_get("cleared_before_id")?;
    if access.kind == ChatConversationKind::Transfer {
        delete_cleared(&state, &access.id, cleared_before_id).await?;
    }
    // 清空水位以前的单条删除记录已经没有意义。
    sqlx::query(
        "DELETE FROM chat_message_hidden
         WHERE user_id = ? AND conversation_id = ? AND message_id <= ?",
    )
    .bind(&auth.user_id)
    .bind(&access.id)
    .bind(cleared_before_id)
    .execute(&state.pool)
    .await?;
    state.events.publish_chat(
        &auth.user_id,
        ChatEventPayload::ConversationCleared {
            conversation_id: access.id.clone(),
            cleared_before_id,
        },
    );
    state.events.publish_chat(
        &auth.user_id,
        ChatEventPayload::ConversationRead {
            conversation_id: access.id.clone(),
            user_id: auth.user_id.clone(),
            last_read_msg_id: row.try_get("last_read_msg_id")?,
        },
    );
    Ok(Json(ClearChatResponse {
        conversation_id: access.id,
        cleared_before_id,
    }))
}

/// 清空文件传输助手：没有别人还看得到这些消息，直接删除（v3.2.21）。
async fn delete_cleared(state: &AppState, conversation_id: &str, upto: i64) -> ServerResult<()> {
    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, conversation_id).await?;
    sqlx::query("DELETE FROM chat_messages WHERE conversation_id = ? AND id <= ?")
        .bind(conversation_id)
        .bind(upto)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE chat_conversations SET last_message_id = NULL WHERE id = ? AND last_message_id <= ?",
    )
    .bind(conversation_id)
    .bind(upto)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn find_by_client_id<'e, E>(
    executor: E,
    conversation_id: &str,
    sender_id: &str,
    client_msg_id: &str,
) -> ServerResult<Option<i64>>
where
    E: sqlx::Executor<'e, Database = sqlx::MySql>,
{
    let row = sqlx::query(
        "SELECT id FROM chat_messages
         WHERE conversation_id = ? AND sender_id = ? AND client_msg_id = ?",
    )
    .bind(conversation_id)
    .bind(sender_id)
    .bind(client_msg_id)
    .fetch_optional(executor)
    .await?;
    Ok(row.map(|row| row.try_get("id")).transpose()?)
}

pub async fn send_message(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<SendChatMessageRequest>,
) -> ServerResult<Json<ChatMessage>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let msg_type = payload.msg_type.unwrap_or(ChatMessageType::Text);
    let content = match msg_type {
        ChatMessageType::Text => {
            normalize_message_content(&payload.content).map_err(ServerError::BadRequest)?
        }
        ChatMessageType::Image | ChatMessageType::File => normalize_file_name(&payload.content),
        _ => return Err(ServerError::BadRequest("不支持的消息类型".to_string())),
    };
    let file_id = match msg_type {
        ChatMessageType::Image | ChatMessageType::File => {
            let file_id = payload
                .file_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| ServerError::BadRequest("缺少文件".to_string()))?;
            super::files::require_sendable(&state, file_id, msg_type).await?;
            Some(file_id.to_string())
        }
        _ => None,
    };
    let client_msg_id = payload
        .client_msg_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if client_msg_id.is_some_and(|value| value.chars().count() > MAX_CLIENT_MSG_ID_CHARS) {
        return Err(ServerError::BadRequest("clientMsgId 过长".to_string()));
    }
    // 弱网重试：同一幂等键直接返回已落库的消息，不计入限流。
    if let Some(client_id) = client_msg_id {
        if let Some(existing) =
            find_by_client_id(&state.pool, &access.id, &auth.user_id, client_id).await?
        {
            return Ok(Json(load_message(&state.pool, existing).await?));
        }
    }
    if access.kind == ChatConversationKind::Direct {
        let peer = sqlx::query(
            "SELECT 1 FROM chat_members WHERE conversation_id = ? AND user_id <> ? LIMIT 1",
        )
        .bind(&access.id)
        .bind(&auth.user_id)
        .fetch_optional(&state.pool)
        .await?;
        if peer.is_none() {
            return Err(ServerError::Forbidden(
                "对方账号已删除，无法发送消息".to_string(),
            ));
        }
    }
    if !state
        .chat_send_limiter
        .try_acquire(&auth.user_id, state.config.chat_rate_limit_per_10s)
    {
        return Err(ServerError::TooManyRequests(
            "发送过于频繁，请稍后再试".to_string(),
        ));
    }
    let sender_name = user_display_name(&state.pool, &auth.user_id).await?;

    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    if let Some(client_id) = client_msg_id {
        if let Some(existing) =
            find_by_client_id(&mut *tx, &access.id, &auth.user_id, client_id).await?
        {
            tx.rollback().await?;
            return Ok(Json(load_message(&state.pool, existing).await?));
        }
    }
    if let Some(reply_to) = payload.reply_to_id {
        let found = sqlx::query("SELECT 1 FROM chat_messages WHERE id = ? AND conversation_id = ?")
            .bind(reply_to)
            .bind(&access.id)
            .fetch_optional(&mut *tx)
            .await?;
        if found.is_none() {
            return Err(ServerError::BadRequest("引用的消息不存在".to_string()));
        }
    }
    let message_id = insert_message(
        &mut tx,
        NewMessage {
            conversation_id: &access.id,
            sender_id: &auth.user_id,
            sender_name: &sender_name,
            msg_type: msg_type.as_str(),
            content: &content,
            reply_to_id: payload.reply_to_id,
            client_msg_id,
            file_id: file_id.as_deref(),
        },
    )
    .await?;
    tx.commit().await?;

    publish_message_created(&state, message_id).await?;
    Ok(Json(load_message(&state.pool, message_id).await?))
}

/// 发送者两分钟内可撤回自己的消息；群主可以撤回群内成员的消息。
pub async fn recall_message(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path((id, message_id)): Path<(String, i64)>,
) -> ServerResult<Json<ChatMessage>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let row = sqlx::query(
        "SELECT sender_id, msg_type, created_at, recalled_at FROM chat_messages
         WHERE id = ? AND conversation_id = ?",
    )
    .bind(message_id)
    .bind(&access.id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| ServerError::NotFound("消息不存在".to_string()))?;
    match ChatMessageType::parse(&row.try_get::<String, _>("msg_type")?) {
        ChatMessageType::System => {
            return Err(ServerError::BadRequest("系统消息不能撤回".to_string()))
        }
        ChatMessageType::Call => {
            return Err(ServerError::BadRequest("通话记录不能撤回".to_string()))
        }
        _ => {}
    }
    let own = row.try_get::<Option<String>, _>("sender_id")?.as_deref() == Some(&auth.user_id);
    let group_owner = access.kind == ChatConversationKind::Group
        && access.owner_id.as_deref() == Some(&auth.user_id);
    if !own && !group_owner {
        return Err(ServerError::Forbidden("只能撤回自己的消息".to_string()));
    }
    // 重复撤回按成功处理。
    if row
        .try_get::<Option<NaiveDateTime>, _>("recalled_at")?
        .is_some()
    {
        return Ok(Json(load_message(&state.pool, message_id).await?));
    }
    let now = now_utc();
    let created_at: NaiveDateTime = row.try_get("created_at")?;
    if !group_owner && now - created_at > Duration::seconds(RECALL_WINDOW_SECONDS) {
        return Err(ServerError::Forbidden(
            "消息发出超过 2 分钟，无法撤回".to_string(),
        ));
    }
    sqlx::query(
        "UPDATE chat_messages SET content = '', file_id = NULL, recalled_at = ?, recalled_by = ?
         WHERE id = ? AND recalled_at IS NULL",
    )
    .bind(now)
    .bind(&auth.user_id)
    .bind(message_id)
    .execute(&state.pool)
    .await?;
    let unpinned = sqlx::query("DELETE FROM chat_message_pins WHERE message_id = ?")
        .bind(message_id)
        .execute(&state.pool)
        .await?
        .rows_affected()
        > 0;
    super::favorites::remove_recalled(&state, message_id).await?;
    publish_to_conversation(
        &state,
        &access.id,
        access.kind,
        ChatEventPayload::MessageRecalled {
            conversation_id: access.id.clone(),
            message_id,
            recalled_by: auth.user_id.clone(),
            recalled_at: format_time(now),
        },
    )
    .await?;
    if unpinned {
        super::pins::announce_pins(&state, &access).await?;
    }
    Ok(Json(load_message(&state.pool, message_id).await?))
}

/// 上报已读水位：只增不减，且不超过会话当前最后一条消息；同步给本人的全部设备。
pub async fn mark_read(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<MarkChatReadRequest>,
) -> ServerResult<Json<MarkChatReadResponse>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    sqlx::query(
        "UPDATE chat_members m
         INNER JOIN chat_conversations c ON c.id = m.conversation_id
         SET m.last_read_msg_id = GREATEST(m.last_read_msg_id, LEAST(?, COALESCE(c.last_message_id, 0)))
         WHERE m.conversation_id = ? AND m.user_id = ?",
    )
    .bind(payload.last_read_msg_id)
    .bind(&access.id)
    .bind(&auth.user_id)
    .execute(&state.pool)
    .await?;
    let row = sqlx::query(
        "SELECT m.last_read_msg_id,
                (SELECT COUNT(*) FROM chat_messages x
                  WHERE x.conversation_id = m.conversation_id AND x.id > m.last_read_msg_id
                    AND (x.sender_id IS NULL OR x.sender_id <> m.user_id)
                    AND x.recalled_at IS NULL) AS unread_count
         FROM chat_members m WHERE m.conversation_id = ? AND m.user_id = ?",
    )
    .bind(&access.id)
    .bind(&auth.user_id)
    .fetch_one(&state.pool)
    .await?;
    let last_read_msg_id: i64 = row.try_get("last_read_msg_id")?;
    state.events.publish_chat(
        &auth.user_id,
        ChatEventPayload::ConversationRead {
            conversation_id: access.id.clone(),
            user_id: auth.user_id.clone(),
            last_read_msg_id,
        },
    );
    Ok(Json(MarkChatReadResponse {
        conversation_id: access.id,
        last_read_msg_id,
        unread_count: row.try_get("unread_count")?,
    }))
}

/// 删除超过保留期的消息，返回删除条数。
pub async fn purge_expired(pool: &MySqlPool, retention_days: i64) -> Result<u64, sqlx::Error> {
    let cutoff = now_utc() - Duration::days(retention_days);
    let mut total = 0;
    loop {
        let deleted = sqlx::query("DELETE FROM chat_messages WHERE created_at < ? LIMIT ?")
            .bind(cutoff)
            .bind(PURGE_BATCH)
            .execute(pool)
            .await?
            .rows_affected();
        total += deleted;
        if (deleted as i64) < PURGE_BATCH {
            break;
        }
    }
    if total > 0 {
        sqlx::query(
            "UPDATE chat_conversations c
             LEFT JOIN chat_messages m ON m.id = c.last_message_id
             SET c.last_message_id = NULL
             WHERE c.last_message_id IS NOT NULL AND m.id IS NULL",
        )
        .execute(pool)
        .await?;
    }
    Ok(total)
}

/// 保留天数大于 0 时启动每日清理任务（启动时立即执行一次）。
pub fn spawn_retention_task(pool: MySqlPool, retention_days: i64) {
    if retention_days <= 0 {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(24 * 60 * 60));
        loop {
            interval.tick().await;
            match purge_expired(&pool, retention_days).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "已清理过期聊天消息"),
                Err(err) => tracing::error!(error = %err, "清理过期聊天消息失败"),
            }
        }
    });
}
