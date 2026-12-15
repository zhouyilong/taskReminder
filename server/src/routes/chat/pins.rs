//! 会话内置顶消息（v3.2.17）：会话成员都能看到和置顶；取消限置顶人与群主（私聊双方都可以，公共大厅另含管理员）。

use std::collections::HashMap;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::NaiveDateTime;
use sqlx::Row;
use task_reminder_core::chat::{
    ChatConversationKind, ChatEventPayload, ChatMessageType, ChatPinnedMessage, MAX_CHAT_PINS,
};
use task_reminder_core::kinds::UserRole;

use super::conversations::system_message;
use super::messages::{attach_files, fetch_rows, publish_message_created, visible_messages};
use super::{
    format_time, lock_conversation, now_utc, publish_to_conversation, require_access,
    user_display_name, Access, ChatUser,
};
use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

fn can_unpin(access: &Access, auth: &AuthUser, pinned_by: Option<&str>) -> bool {
    pinned_by == Some(auth.user_id.as_str())
        || access.kind == ChatConversationKind::Direct
        || access.owner_id.as_deref() == Some(auth.user_id.as_str())
        || (access.kind == ChatConversationKind::Channel && auth.role == UserRole::Admin)
}

/// 通知会话成员重新拉取置顶列表。
pub(super) async fn announce_pins(state: &AppState, access: &Access) -> ServerResult<()> {
    publish_to_conversation(
        state,
        &access.id,
        access.kind,
        ChatEventPayload::PinsChanged {
            conversation_id: access.id.clone(),
        },
    )
    .await
}

/// 置顶的消息，最近置顶的在前；本人已删除或清空的不返回。
pub async fn list_pins(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<Vec<ChatPinnedMessage>>> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let rows = sqlx::query(
        "SELECT message_id, pinned_by, pinned_by_name, pinned_at FROM chat_message_pins
         WHERE conversation_id = ? ORDER BY pinned_at DESC, message_id DESC",
    )
    .bind(&access.id)
    .fetch_all(&state.pool)
    .await?;
    if rows.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let mut qb = visible_messages(&access, &auth.user_id);
    qb.push(" AND recalled_at IS NULL AND id IN (");
    let mut list = qb.separated(", ");
    for row in &rows {
        list.push_bind(row.try_get::<i64, _>("message_id")?);
    }
    qb.push(")");
    let mut messages = fetch_rows(&state.pool, qb).await?;
    attach_files(
        &state.pool,
        messages.iter_mut().filter_map(|m| m.attachment.as_mut()),
    )
    .await?;
    let mut messages: HashMap<i64, _> = messages.into_iter().map(|m| (m.id, m)).collect();

    let mut pins = Vec::with_capacity(messages.len());
    for row in &rows {
        let Some(message) = messages.remove(&row.try_get("message_id")?) else {
            continue;
        };
        let pinned_by: Option<String> = row.try_get("pinned_by")?;
        pins.push(ChatPinnedMessage {
            message,
            can_unpin: can_unpin(&access, &auth, pinned_by.as_deref()),
            pinned_by,
            pinned_by_name: row.try_get("pinned_by_name")?,
            pinned_at: format_time(row.try_get("pinned_at")?),
        });
    }
    Ok(Json(pins))
}

/// 置顶一条消息，会话里留一条系统消息；已置顶时直接成功。
pub async fn pin_message(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path((id, message_id)): Path<(String, i64)>,
) -> ServerResult<StatusCode> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let actor = user_display_name(&state.pool, &auth.user_id).await?;

    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    let row = sqlx::query(
        "SELECT msg_type, recalled_at FROM chat_messages WHERE id = ? AND conversation_id = ? FOR UPDATE",
    )
    .bind(message_id)
    .bind(&access.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ServerError::NotFound("消息不存在".to_string()))?;
    let msg_type = ChatMessageType::parse(&row.try_get::<String, _>("msg_type")?);
    if row
        .try_get::<Option<NaiveDateTime>, _>("recalled_at")?
        .is_some()
        || matches!(msg_type, ChatMessageType::System | ChatMessageType::Call)
    {
        return Err(ServerError::BadRequest("这条消息不能置顶".to_string()));
    }
    let existing: Vec<i64> =
        sqlx::query_scalar("SELECT message_id FROM chat_message_pins WHERE conversation_id = ?")
            .bind(&access.id)
            .fetch_all(&mut *tx)
            .await?;
    if existing.contains(&message_id) {
        return Ok(StatusCode::NO_CONTENT);
    }
    if existing.len() as i64 >= MAX_CHAT_PINS {
        return Err(ServerError::Conflict(format!(
            "最多置顶 {MAX_CHAT_PINS} 条消息，请先取消一些"
        )));
    }
    sqlx::query(
        "INSERT INTO chat_message_pins (message_id, conversation_id, pinned_by, pinned_by_name, pinned_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(message_id)
    .bind(&access.id)
    .bind(&auth.user_id)
    .bind(&actor)
    .bind(now_utc())
    .execute(&mut *tx)
    .await?;
    let notice = system_message(
        &mut tx,
        &access.id,
        &auth.user_id,
        &actor,
        &format!("{actor} 置顶了一条消息"),
    )
    .await?;
    tx.commit().await?;

    announce_pins(&state, &access).await?;
    publish_message_created(&state, notice).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// 取消置顶；本来就没有置顶时直接成功。
pub async fn unpin_message(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path((id, message_id)): Path<(String, i64)>,
) -> ServerResult<StatusCode> {
    let access = require_access(&state, &auth.user_id, &id).await?;
    let pinned_by: Option<Option<String>> = sqlx::query_scalar(
        "SELECT pinned_by FROM chat_message_pins WHERE message_id = ? AND conversation_id = ?",
    )
    .bind(message_id)
    .bind(&access.id)
    .fetch_optional(&state.pool)
    .await?;
    let Some(pinned_by) = pinned_by else {
        return Ok(StatusCode::NO_CONTENT);
    };
    if !can_unpin(&access, &auth, pinned_by.as_deref()) {
        return Err(ServerError::Forbidden(
            "只有置顶的人和群主可以取消".to_string(),
        ));
    }
    sqlx::query("DELETE FROM chat_message_pins WHERE message_id = ?")
        .bind(message_id)
        .execute(&state.pool)
        .await?;
    announce_pins(&state, &access).await?;
    Ok(StatusCode::NO_CONTENT)
}
