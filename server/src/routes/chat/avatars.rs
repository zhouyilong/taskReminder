//! 个人头像与群头像（v3.2.16）。
//!
//! 客户端裁成正方形小图后以原始字节上传，内容直接存 `chat_avatars`（按 SHA-256 去重），账号与群聊各记一个引用；
//! 换头像或移除时，没有其他引用的旧头像在同一事务里删除。
//! 头像对全部登录账号可见（通讯录本来就列出全部账号），下载只按哈希取。

use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{header, StatusCode},
    response::Response,
    Json,
};
use sha2::{Digest, Sha256};
use sqlx::{MySqlConnection, Row};
use task_reminder_core::chat::{
    is_sha256_hex, AvatarState, ChatConversationChange, ChatConversationSummary, ChatEventPayload,
    AVATAR_MAX_BYTES,
};
use task_reminder_core::inventory::photo_mime;

use super::conversations::{announce_group_change, load_summary, system_message};
use super::{lock_conversation, now_utc, require_access, user_display_name, ChatUser};
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::state::AppState;

struct Avatar {
    sha256: String,
    mime: &'static str,
    bytes: Bytes,
}

/// 校验上传的头像：只收 WebP / JPEG / PNG（按文件头判定），不超过 [`AVATAR_MAX_BYTES`]。
fn parse_avatar(bytes: Bytes) -> ServerResult<Avatar> {
    if bytes.is_empty() {
        return Err(ServerError::BadRequest("请选择头像图片".to_string()));
    }
    if bytes.len() > AVATAR_MAX_BYTES {
        return Err(ServerError::PayloadTooLarge(format!(
            "头像不能超过 {} KB",
            AVATAR_MAX_BYTES / 1024
        )));
    }
    let mime = photo_mime(&bytes[..bytes.len().min(32)])
        .ok_or_else(|| ServerError::BadRequest("头像只支持 WebP、JPEG、PNG 格式".to_string()))?;
    Ok(Avatar {
        sha256: hex::encode(Sha256::digest(&bytes)),
        mime,
        bytes,
    })
}

fn limited(state: &AppState, user_id: &str) -> ServerResult<()> {
    if state
        .chat_upload_limiter
        .try_acquire(user_id, state.config.chat_rate_limit_per_10s)
    {
        Ok(())
    } else {
        Err(ServerError::TooManyRequests(
            "上传过于频繁，请稍后再试".to_string(),
        ))
    }
}

/// 写入头像内容。`ON DUPLICATE KEY` 的空更新会锁住已有行，同一事务提交前不会被 [`release`] 删掉。
async fn store(conn: &mut MySqlConnection, avatar: &Avatar) -> ServerResult<()> {
    sqlx::query(
        "INSERT INTO chat_avatars (sha256, mime, size, data, created_at) VALUES (?, ?, ?, ?, ?)
         ON DUPLICATE KEY UPDATE size = VALUES(size)",
    )
    .bind(&avatar.sha256)
    .bind(avatar.mime)
    .bind(avatar.bytes.len() as i32)
    .bind(avatar.bytes.as_ref())
    .bind(now_utc())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// 旧头像没有账号或群聊引用时删除。须在清掉引用之后、同一事务里调用。
pub(crate) async fn release(
    conn: &mut MySqlConnection,
    sha256: Option<&str>,
) -> Result<(), sqlx::Error> {
    let Some(sha256) = sha256 else {
        return Ok(());
    };
    sqlx::query(
        "DELETE FROM chat_avatars WHERE sha256 = ?
           AND NOT EXISTS (SELECT 1 FROM users u WHERE u.avatar_sha256 = chat_avatars.sha256)
           AND NOT EXISTS (SELECT 1 FROM chat_conversations c WHERE c.avatar_sha256 = chat_avatars.sha256)",
    )
    .bind(sha256)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn save_my_avatar(
    state: &AppState,
    user_id: &str,
    avatar: Option<Avatar>,
) -> ServerResult<Json<AvatarState>> {
    let next = avatar.as_ref().map(|avatar| avatar.sha256.clone());
    let mut tx = state.pool.begin().await?;
    let previous: Option<String> =
        sqlx::query_scalar("SELECT avatar_sha256 FROM users WHERE id = ? FOR UPDATE")
            .bind(user_id)
            .fetch_one(&mut *tx)
            .await?;
    if previous != next {
        if let Some(avatar) = &avatar {
            store(&mut tx, avatar).await?;
        }
        sqlx::query("UPDATE users SET avatar_sha256 = ? WHERE id = ?")
            .bind(&next)
            .bind(user_id)
            .execute(&mut *tx)
            .await?;
        release(&mut tx, previous.as_deref()).await?;
    }
    tx.commit().await?;
    if previous != next {
        state
            .events
            .publish_all(ServerEvent::Chat(ChatEventPayload::UserAvatarChanged {
                user_id: user_id.to_string(),
                avatar: next.clone(),
            }));
    }
    Ok(Json(AvatarState { avatar: next }))
}

/// `GET /chat/avatar`：本人头像（通讯录不含自己）。
pub async fn my_avatar(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
) -> ServerResult<Json<AvatarState>> {
    let avatar = sqlx::query_scalar("SELECT avatar_sha256 FROM users WHERE id = ?")
        .bind(&auth.user_id)
        .fetch_one(&state.pool)
        .await?;
    Ok(Json(AvatarState { avatar }))
}

/// `PUT /chat/avatar`：设置本人头像。
pub async fn set_my_avatar(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    bytes: Bytes,
) -> ServerResult<Json<AvatarState>> {
    limited(&state, &auth.user_id)?;
    let avatar = parse_avatar(bytes)?;
    save_my_avatar(&state, &auth.user_id, Some(avatar)).await
}

/// `DELETE /chat/avatar`：恢复成昵称首字。
pub async fn remove_my_avatar(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
) -> ServerResult<Json<AvatarState>> {
    save_my_avatar(&state, &auth.user_id, None).await
}

async fn save_group_avatar(
    state: &AppState,
    user_id: &str,
    conversation_id: &str,
    avatar: Option<Avatar>,
) -> ServerResult<Json<ChatConversationSummary>> {
    let access = require_access(state, user_id, conversation_id).await?;
    access.require_group_owner(user_id)?;
    let next = avatar.as_ref().map(|avatar| avatar.sha256.clone());
    let actor = user_display_name(&state.pool, user_id).await?;
    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &access.id).await?;
    let previous: Option<String> =
        sqlx::query_scalar("SELECT avatar_sha256 FROM chat_conversations WHERE id = ?")
            .bind(&access.id)
            .fetch_one(&mut *tx)
            .await?;
    if previous == next {
        tx.rollback().await?;
        return Ok(Json(load_summary(state, user_id, &access.id).await?));
    }
    if let Some(avatar) = &avatar {
        store(&mut tx, avatar).await?;
    }
    sqlx::query("UPDATE chat_conversations SET avatar_sha256 = ?, updated_at = ? WHERE id = ?")
        .bind(&next)
        .bind(now_utc())
        .bind(&access.id)
        .execute(&mut *tx)
        .await?;
    release(&mut tx, previous.as_deref()).await?;
    let summary = if next.is_some() {
        format!("{} 更换了群头像", actor)
    } else {
        format!("{} 移除了群头像", actor)
    };
    let message_id = system_message(&mut tx, &access.id, user_id, &actor, &summary).await?;
    tx.commit().await?;
    announce_group_change(
        state,
        &access.id,
        ChatConversationChange::AvatarChanged,
        message_id,
    )
    .await?;
    Ok(Json(load_summary(state, user_id, &access.id).await?))
}

/// `PUT /chat/conversations/{id}/avatar`：设置群头像（仅群主）。
pub async fn set_group_avatar(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    bytes: Bytes,
) -> ServerResult<Json<ChatConversationSummary>> {
    limited(&state, &auth.user_id)?;
    let avatar = parse_avatar(bytes)?;
    save_group_avatar(&state, &auth.user_id, &id, Some(avatar)).await
}

/// `DELETE /chat/conversations/{id}/avatar`：移除群头像（仅群主）。
pub async fn remove_group_avatar(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<ChatConversationSummary>> {
    save_group_avatar(&state, &auth.user_id, &id, None).await
}

/// `GET /chat/avatars/{sha256}`：头像内容，可长期缓存（内容变了哈希也变）。
pub async fn download_avatar(
    State(state): State<AppState>,
    ChatUser(_auth): ChatUser,
    Path(sha256): Path<String>,
) -> ServerResult<Response> {
    let not_found = || ServerError::NotFound("头像不存在".to_string());
    if !is_sha256_hex(&sha256) {
        return Err(not_found());
    }
    let row = sqlx::query("SELECT mime, data FROM chat_avatars WHERE sha256 = ?")
        .bind(&sha256)
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(not_found)?;
    let data: Vec<u8> = row.try_get("data")?;
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, row.try_get::<String, _>("mime")?)
        .header(
            header::CACHE_CONTROL,
            "private, max-age=31536000, immutable",
        )
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
        .header(header::ETAG, format!("\"{sha256}\""))
        .body(Body::from(data))
        .map_err(|err| ServerError::Internal(format!("构造头像响应失败: {err}")))
}
