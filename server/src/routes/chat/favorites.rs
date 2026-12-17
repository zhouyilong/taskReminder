//! 消息收藏（v3.2.17）：只对本人，保存收藏时的内容快照；原消息被清理、本人删除或退出会话后仍可查看，撤回或对所有人删除时移除。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::Response,
    Json,
};
use serde::Deserialize;
use sqlx::{MySqlConnection, MySqlPool, QueryBuilder, Row};
use task_reminder_core::chat::{
    like_pattern, normalize_search_terms, AddChatFavoriteRequest, ChatAttachment,
    ChatConversationKind, ChatEventPayload, ChatFavorite, ChatFavoritePage, ChatMessageType,
    DEFAULT_FAVORITE_PAGE, MAX_FAVORITES, MAX_FAVORITE_PAGE,
};

use super::conversations::load_summary;
use super::files::{serve_attachment, DownloadQuery};
use super::messages::{attach_files, fetch_rows, visible_messages};
use super::{format_time, now_utc, require_access, ChatUser};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

const FAVORITE_COLS: &str = "id, message_id, conversation_id, conversation_kind, conversation_name,
    sender_id, sender_name, msg_type, content, file_id, message_at, created_at";

fn favorite_from_row(row: &sqlx::mysql::MySqlRow) -> Result<ChatFavorite, sqlx::Error> {
    let content: String = row.try_get("content")?;
    Ok(ChatFavorite {
        id: row.try_get("id")?,
        message_id: row.try_get("message_id")?,
        conversation_id: row.try_get("conversation_id")?,
        conversation_kind: ChatConversationKind::parse(
            &row.try_get::<String, _>("conversation_kind")?,
        ),
        conversation_name: row.try_get("conversation_name")?,
        sender_id: row.try_get("sender_id")?,
        sender_name: row.try_get("sender_name")?,
        msg_type: ChatMessageType::parse(&row.try_get::<String, _>("msg_type")?),
        attachment: row
            .try_get::<Option<String>, _>("file_id")?
            .map(|id| ChatAttachment {
                id,
                name: content.clone(),
                size: 0,
                mime: String::new(),
                sha256: String::new(),
                thumbnail_sha256: None,
                available: false,
            }),
        content,
        message_at: format_time(row.try_get("message_at")?),
        favorited_at: format_time(row.try_get("created_at")?),
    })
}

async fn load(
    pool: &MySqlPool,
    mut qb: QueryBuilder<'static, sqlx::MySql>,
) -> ServerResult<Vec<ChatFavorite>> {
    let mut items = qb
        .build()
        .fetch_all(pool)
        .await?
        .iter()
        .map(favorite_from_row)
        .collect::<Result<Vec<_>, _>>()?;
    attach_files(
        pool,
        items.iter_mut().filter_map(|item| item.attachment.as_mut()),
    )
    .await?;
    Ok(items)
}

fn select_mine(user_id: &str) -> QueryBuilder<'static, sqlx::MySql> {
    let mut qb = QueryBuilder::new(format!(
        "SELECT {FAVORITE_COLS} FROM chat_favorites WHERE user_id = "
    ));
    qb.push_bind(user_id.to_string());
    qb
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteQuery {
    /// 关键字：匹配内容（含文件名）、发送人与会话名，多个词须同时匹配。
    #[serde(default)]
    q: Option<String>,
    /// `text` / `image` / `file`。
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    before_id: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

pub async fn list_favorites(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Query(query): Query<FavoriteQuery>,
) -> ServerResult<Json<ChatFavoritePage>> {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_FAVORITE_PAGE)
        .clamp(1, MAX_FAVORITE_PAGE);
    let mut qb = select_mine(&auth.user_id);
    if let Some(keyword) = query.q.as_deref().filter(|q| !q.trim().is_empty()) {
        for term in normalize_search_terms(keyword).map_err(ServerError::BadRequest)? {
            let pattern = like_pattern(&term);
            qb.push(" AND (content LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '!' OR sender_name LIKE ")
                .push_bind(pattern.clone())
                .push(" ESCAPE '!' OR conversation_name LIKE ")
                .push_bind(pattern)
                .push(" ESCAPE '!')");
        }
    }
    if let Some(kind) = query
        .kind
        .as_deref()
        .filter(|kind| matches!(*kind, "text" | "image" | "file"))
    {
        qb.push(" AND msg_type = ").push_bind(kind.to_string());
    }
    if let Some(before) = query.before_id {
        qb.push(" AND id < ").push_bind(before);
    }
    qb.push(" ORDER BY id DESC LIMIT ").push_bind(limit + 1);
    let mut items = load(&state.pool, qb).await?;
    let has_more = items.len() as i64 > limit;
    items.truncate(limit as usize);
    Ok(Json(ChatFavoritePage { items, has_more }))
}

/// 收藏一条本人可见的消息；重复收藏返回已有的那条。
pub async fn add_favorite(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Json(payload): Json<AddChatFavoriteRequest>,
) -> ServerResult<Json<ChatFavorite>> {
    let access = require_access(&state, &auth.user_id, &payload.conversation_id).await?;
    let mut qb = visible_messages(&access, &auth.user_id);
    qb.push(" AND recalled_at IS NULL AND id = ")
        .push_bind(payload.message_id);
    let message = fetch_rows(&state.pool, qb)
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("消息不存在或已撤回".to_string()))?;
    if !matches!(
        message.msg_type,
        ChatMessageType::Text | ChatMessageType::Image | ChatMessageType::File
    ) {
        return Err(ServerError::BadRequest("这条消息不能收藏".to_string()));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM chat_favorites WHERE user_id = ?")
        .bind(&auth.user_id)
        .fetch_one(&state.pool)
        .await?;
    if count >= MAX_FAVORITES {
        return Err(ServerError::Conflict(format!(
            "最多收藏 {MAX_FAVORITES} 条消息，请先删除一些"
        )));
    }
    let conversation = load_summary(&state, &auth.user_id, &access.id).await?;
    // 从消息表直接拷贝快照：与撤回并发时以数据库当前内容为准。
    let added = sqlx::query(
        "INSERT IGNORE INTO chat_favorites
           (user_id, message_id, conversation_id, conversation_kind, conversation_name,
            sender_id, sender_name, msg_type, content, file_id, message_at, created_at)
         SELECT ?, id, conversation_id, ?, ?, sender_id, sender_name_snap, msg_type, content, file_id, created_at, ?
         FROM chat_messages WHERE id = ? AND recalled_at IS NULL",
    )
    .bind(&auth.user_id)
    .bind(conversation.kind.as_str())
    .bind(&conversation.name)
    .bind(now_utc())
    .bind(message.id)
    .execute(&state.pool)
    .await?
    .rows_affected()
        > 0;
    let mut qb = select_mine(&auth.user_id);
    qb.push(" AND message_id = ").push_bind(message.id);
    let favorite = load(&state.pool, qb)
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("消息不存在或已撤回".to_string()))?;
    if added {
        announce(&state, &auth.user_id, message.id, true);
    }
    Ok(Json(favorite))
}

fn announce(state: &AppState, user_id: &str, message_id: i64, favorited: bool) {
    state.events.publish_chat(
        user_id,
        ChatEventPayload::FavoritesChanged {
            message_id,
            favorited,
        },
    );
}

/// 按收藏 ID 删除；已经不存在时直接成功。
pub async fn remove_favorite(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<i64>,
) -> ServerResult<StatusCode> {
    let message_id: Option<i64> =
        sqlx::query_scalar("SELECT message_id FROM chat_favorites WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(&auth.user_id)
            .fetch_optional(&state.pool)
            .await?;
    if let Some(message_id) = message_id {
        sqlx::query("DELETE FROM chat_favorites WHERE id = ?")
            .bind(id)
            .execute(&state.pool)
            .await?;
        announce(&state, &auth.user_id, message_id, false);
    }
    Ok(StatusCode::NO_CONTENT)
}

/// 下载收藏里的图片或文件：不要求原消息仍对本人可见。
pub async fn download_favorite_file(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<i64>,
    Query(query): Query<DownloadQuery>,
) -> ServerResult<Response> {
    let row =
        sqlx::query("SELECT file_id, content FROM chat_favorites WHERE id = ? AND user_id = ?")
            .bind(id)
            .bind(&auth.user_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| ServerError::NotFound("收藏不存在".to_string()))?;
    let file_id: Option<String> = row.try_get("file_id")?;
    let file_id = file_id.ok_or_else(|| ServerError::NotFound("这条收藏没有文件".to_string()))?;
    serve_attachment(
        &state,
        &file_id,
        &row.try_get::<String, _>("content")?,
        query.thumbnail,
    )
    .await
}

/// 消息被撤回：从所有人的收藏里移除并通知。
pub(super) async fn remove_recalled(state: &AppState, message_id: i64) -> ServerResult<()> {
    let users: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM chat_favorites WHERE message_id = ?")
            .bind(message_id)
            .fetch_all(&state.pool)
            .await?;
    if users.is_empty() {
        return Ok(());
    }
    sqlx::query("DELETE FROM chat_favorites WHERE message_id = ?")
        .bind(message_id)
        .execute(&state.pool)
        .await?;
    for user_id in users {
        announce(state, &user_id, message_id, false);
    }
    Ok(())
}

/// 消息对所有人删除：从所有人的收藏里移除，返回受影响的 `(账号, 消息)`，提交后交给 [`announce_deleted`]。
pub(super) async fn remove_deleted(
    conn: &mut MySqlConnection,
    message_ids: &[i64],
) -> ServerResult<Vec<(String, i64)>> {
    let matching = |sql: &str| {
        let mut qb = QueryBuilder::<sqlx::MySql>::new(sql);
        let mut list = qb.separated(", ");
        for id in message_ids {
            list.push_bind(*id);
        }
        qb.push(")");
        qb
    };
    let rows = matching("SELECT user_id, message_id FROM chat_favorites WHERE message_id IN (")
        .push(" FOR UPDATE")
        .build()
        .fetch_all(&mut *conn)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    matching("DELETE FROM chat_favorites WHERE message_id IN (")
        .build()
        .execute(&mut *conn)
        .await?;
    Ok(rows
        .iter()
        .map(|row| Ok((row.try_get("user_id")?, row.try_get("message_id")?)))
        .collect::<Result<_, sqlx::Error>>()?)
}

pub(super) fn announce_deleted(state: &AppState, removed: &[(String, i64)]) {
    for (user_id, message_id) in removed {
        announce(state, user_id, *message_id, false);
    }
}
