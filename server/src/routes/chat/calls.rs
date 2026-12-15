//! 一对一语音通话的信令接口（v3.2.17）。状态在 [`crate::calls::CallHub`]，音频不经过本服务。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use sqlx::Row;
use task_reminder_core::chat::{
    ChatCall, ChatCallSession, ChatCallSignalRequest, ChatConversationKind, ChatEventPayload,
    ChatMessageType, CALL_RING_SECONDS, MAX_CALL_SIGNAL_BYTES,
};
use uuid::Uuid;

use super::messages::publish_message_created;
use super::{
    display_name, insert_message, lock_conversation, require_access, ChatUser, NewMessage,
};
use crate::auth::AuthUser;
use crate::calls::{ice_servers, CallError, CallUser, FinishedCall};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 每个账号每 10 秒最多发起的呼叫数与转发的信令数。
const MAX_STARTS: usize = 5;
const MAX_SIGNALS: usize = 120;
/// 检查掉线通话的间隔。
const SWEEP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);

impl From<CallError> for ServerError {
    fn from(error: CallError) -> Self {
        let message = error.message().to_string();
        match error {
            CallError::NotFound => ServerError::NotFound(message),
            _ => ServerError::Conflict(message),
        }
    }
}

fn require_enabled(state: &AppState) -> ServerResult<()> {
    if state.config.chat_calls_enabled {
        Ok(())
    } else {
        Err(ServerError::Forbidden("服务端没有开启语音通话".to_string()))
    }
}

fn session_of(state: &AppState, auth: &AuthUser, call: ChatCall) -> ChatCallSession {
    ChatCallSession {
        call,
        ice_servers: ice_servers(
            &state.config.turn_urls,
            state.config.turn_secret.as_deref(),
            &auth.user_id,
            Utc::now(),
        ),
    }
}

/// 在私聊里呼叫对方。
pub async fn start_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<ChatCallSession>> {
    require_enabled(&state)?;
    let access = require_access(&state, &auth.user_id, &id).await?;
    if access.kind != ChatConversationKind::Direct {
        return Err(ServerError::BadRequest(
            "语音通话目前只支持私聊".to_string(),
        ));
    }
    let rows = sqlx::query(
        "SELECT u.id, u.username, u.nickname, u.avatar_sha256, u.status, m.muted
         FROM chat_members m INNER JOIN users u ON u.id = m.user_id WHERE m.conversation_id = ?",
    )
    .bind(&access.id)
    .fetch_all(&state.pool)
    .await?;
    let mut caller = None;
    let mut callee = None;
    for row in &rows {
        let user = CallUser {
            user_id: row.try_get("id")?,
            name: display_name(
                &row.try_get::<String, _>("nickname")?,
                &row.try_get::<String, _>("username")?,
            ),
            avatar: row.try_get("avatar_sha256")?,
        };
        if user.user_id == auth.user_id {
            caller = Some(user);
        } else if row.try_get::<i8, _>("status")? == 1 {
            callee = Some((user, row.try_get::<i8, _>("muted")? != 0));
        }
    }
    let caller = caller.ok_or_else(|| ServerError::Forbidden("你不是该会话的成员".to_string()))?;
    let (callee, muted) =
        callee.ok_or_else(|| ServerError::NotFound("对方账号不存在或已停用".to_string()))?;
    let callee_id = callee.user_id.clone();
    if !state.events.is_online(&callee_id) {
        return Err(ServerError::Conflict("对方不在线，无法接通".to_string()));
    }
    if !state
        .call_start_limiter
        .try_acquire(&auth.user_id, MAX_STARTS)
    {
        return Err(ServerError::TooManyRequests(
            "呼叫过于频繁，请稍后再试".to_string(),
        ));
    }
    let call = state.calls.start(
        Uuid::new_v4().to_string(),
        access.id.clone(),
        caller,
        &auth.session_id,
        callee,
        Utc::now(),
    )?;
    state.events.publish_chat(
        &callee_id,
        ChatEventPayload::CallIncoming {
            call: Box::new(call.clone()),
            muted,
        },
    );
    let (task_state, call_id) = (state.clone(), call.id.clone());
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(CALL_RING_SECONDS as u64)).await;
        if let Some(finished) = task_state.calls.ring_timeout(&call_id, Utc::now()) {
            finish(&task_state, finished).await;
        }
    });
    Ok(Json(session_of(&state, &auth, call)))
}

/// 正在呼叫本人的通话（没有时为 `null`）：客户端刚连上事件流时补取。
pub async fn ringing_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
) -> ServerResult<Json<Option<ChatCall>>> {
    Ok(Json(state.calls.ringing_for(&auth.user_id, Utc::now())))
}

pub async fn accept_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<Json<ChatCallSession>> {
    let call = state
        .calls
        .accept(&id, &auth.user_id, &auth.session_id, Utc::now())?;
    state.events.publish_chat_to_users(
        &[call.caller_id.clone(), call.callee_id.clone()],
        ChatEventPayload::CallAccepted {
            call_id: call.id.clone(),
        },
    );
    Ok(Json(session_of(&state, &auth, call)))
}

pub async fn signal_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
    Json(payload): Json<ChatCallSignalRequest>,
) -> ServerResult<StatusCode> {
    if !matches!(payload.kind.as_str(), "offer" | "answer" | "candidates")
        || payload.data.len() > MAX_CALL_SIGNAL_BYTES
    {
        return Err(ServerError::BadRequest("无效的通话信令".to_string()));
    }
    if !state
        .call_signal_limiter
        .try_acquire(&auth.user_id, MAX_SIGNALS)
    {
        return Err(ServerError::TooManyRequests("请求过于频繁".to_string()));
    }
    let peer = state
        .calls
        .signal_target(&id, &auth.user_id, &auth.session_id)
        .ok_or(CallError::NotFound)?;
    state.events.publish_chat(
        &peer,
        ChatEventPayload::CallSignal {
            call_id: id,
            kind: payload.kind,
            data: payload.data,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

pub async fn ping_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<StatusCode> {
    if state
        .calls
        .ping(&id, &auth.user_id, &auth.session_id, Utc::now())
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(CallError::NotFound.into())
    }
}

/// 取消、拒绝或挂断。通话已经结束时直接成功。
pub async fn hang_up_call(
    State(state): State<AppState>,
    ChatUser(auth): ChatUser,
    Path(id): Path<String>,
) -> ServerResult<StatusCode> {
    match state
        .calls
        .hang_up(&id, &auth.user_id, &auth.session_id, Utc::now())
    {
        Ok(finished) => finish(&state, finished).await,
        Err(CallError::NotFound) => {}
        Err(error) => return Err(error.into()),
    }
    Ok(StatusCode::NO_CONTENT)
}

/// 通知双方通话已结束，并在会话里写一条通话记录。写记录失败只记日志，不影响挂断。
async fn finish(state: &AppState, call: FinishedCall) {
    state.events.publish_chat_to_users(
        &[call.caller_id.clone(), call.callee_id.clone()],
        ChatEventPayload::CallEnded {
            call_id: call.id.clone(),
            result: call.result,
            duration_seconds: call.duration_seconds,
        },
    );
    if let Err(error) = record(state, &call).await {
        tracing::error!(%error, call_id = %call.id, "写入通话记录失败");
    }
}

async fn record(state: &AppState, call: &FinishedCall) -> ServerResult<()> {
    let mut tx = state.pool.begin().await?;
    lock_conversation(&mut tx, &call.conversation_id).await?;
    let message_id = insert_message(
        &mut tx,
        NewMessage {
            conversation_id: &call.conversation_id,
            sender_id: &call.caller_id,
            sender_name: &call.caller_name,
            msg_type: ChatMessageType::Call.as_str(),
            content: &call.result.describe(call.duration_seconds),
            reply_to_id: None,
            client_msg_id: None,
            file_id: None,
        },
    )
    .await?;
    sqlx::query("UPDATE chat_messages SET call_result = ?, call_seconds = ? WHERE id = ?")
        .bind(call.result.as_str())
        .bind(call.duration_seconds as i32)
        .bind(message_id)
        .execute(&mut *tx)
        .await?;
    // 接过或拒绝过的通话对被叫不算未读：之前没有未读时，已读水位跟着前进。
    let mut read = false;
    if !call.result.unanswered() {
        read = sqlx::query(
            "UPDATE chat_members SET last_read_msg_id = ?
             WHERE conversation_id = ? AND user_id = ? AND last_read_msg_id < ?
               AND NOT EXISTS (
                 SELECT 1 FROM chat_messages x
                 WHERE x.conversation_id = chat_members.conversation_id
                   AND x.id > chat_members.last_read_msg_id AND x.id < ?
                   AND (x.sender_id IS NULL OR x.sender_id <> chat_members.user_id)
                   AND x.recalled_at IS NULL)",
        )
        .bind(message_id)
        .bind(&call.conversation_id)
        .bind(&call.callee_id)
        .bind(message_id)
        .bind(message_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            > 0;
    }
    tx.commit().await?;
    publish_message_created(state, message_id).await?;
    if read {
        state.events.publish_chat(
            &call.callee_id,
            ChatEventPayload::ConversationRead {
                conversation_id: call.conversation_id.clone(),
                user_id: call.callee_id.clone(),
                last_read_msg_id: message_id,
            },
        );
    }
    Ok(())
}

/// 定时结束掉线的通话。
pub fn spawn_call_sweeper(state: AppState) {
    if !state.config.chat_calls_enabled {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SWEEP_INTERVAL);
        loop {
            interval.tick().await;
            for finished in state.calls.sweep(Utc::now()) {
                finish(&state, finished).await;
            }
        }
    });
}
