//! 一对一语音通话中心（v3.2.17）：只在内存里记录响铃与通话状态，音频由双方直连或经中继传输，不经过本服务。
//!
//! 每个账号同时最多一通电话。通话与登录会话（设备）绑定：接听后只有双方各一台设备能发信令、挂断。
//! 服务重启后进行中的通话记录丢失，客户端在下一次心跳时得知并结束通话。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use base64::{engine::general_purpose::STANDARD, Engine};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use task_reminder_core::chat::{
    ChatCall, ChatCallResult, ChatCallState, ChatIceServer, CALL_PING_TIMEOUT_SECONDS,
    CALL_RING_SECONDS,
};

/// 中继凭据有效期：中继在续期时也会校验，须长于可能的最长通话。
const TURN_CREDENTIAL_HOURS: i64 = 12;

/// 通话的一方：账号与参与通话的登录会话。
#[derive(Clone, Debug)]
struct Party {
    user_id: String,
    name: String,
    avatar: Option<String>,
    /// 被叫接听之前为空。
    session_id: Option<String>,
    last_ping: DateTime<Utc>,
}

#[derive(Clone, Debug)]
struct Call {
    id: String,
    conversation_id: String,
    caller: Party,
    callee: Party,
    created_at: DateTime<Utc>,
    answered_at: Option<DateTime<Utc>>,
}

impl Call {
    fn involves(&self, user_id: &str) -> bool {
        self.caller.user_id == user_id || self.callee.user_id == user_id
    }

    fn ring_deadline(&self) -> DateTime<Utc> {
        self.created_at + Duration::seconds(CALL_RING_SECONDS)
    }

    fn view(&self, now: DateTime<Utc>) -> ChatCall {
        ChatCall {
            id: self.id.clone(),
            conversation_id: self.conversation_id.clone(),
            caller_id: self.caller.user_id.clone(),
            caller_name: self.caller.name.clone(),
            caller_avatar: self.caller.avatar.clone(),
            callee_id: self.callee.user_id.clone(),
            callee_name: self.callee.name.clone(),
            callee_avatar: self.callee.avatar.clone(),
            state: if self.answered_at.is_some() {
                ChatCallState::Active
            } else {
                ChatCallState::Ringing
            },
            ring_seconds: (self.ring_deadline() - now).num_seconds().max(0),
        }
    }

    /// 本人参与这通电话的那台设备；其他设备不能操作。
    fn party_mut(&mut self, user_id: &str, session_id: &str) -> Option<&mut Party> {
        [&mut self.caller, &mut self.callee]
            .into_iter()
            .find(|p| p.user_id == user_id && p.session_id.as_deref() == Some(session_id))
    }

    fn finish(self, result: ChatCallResult, until: DateTime<Utc>) -> FinishedCall {
        FinishedCall {
            duration_seconds: self
                .answered_at
                .map(|at| (until - at).num_seconds().max(0))
                .unwrap_or(0),
            id: self.id,
            conversation_id: self.conversation_id,
            caller_id: self.caller.user_id,
            caller_name: self.caller.name,
            callee_id: self.callee.user_id,
            result,
        }
    }
}

/// 发起人或被叫的资料。
#[derive(Clone, Debug)]
pub struct CallUser {
    pub user_id: String,
    pub name: String,
    pub avatar: Option<String>,
}

impl CallUser {
    fn into_party(self, session_id: Option<String>, now: DateTime<Utc>) -> Party {
        Party {
            user_id: self.user_id,
            name: self.name,
            avatar: self.avatar,
            session_id,
            last_ping: now,
        }
    }
}

/// 已结束的通话：调用方据此写通话记录并通知双方。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishedCall {
    pub id: String,
    pub conversation_id: String,
    pub caller_id: String,
    pub caller_name: String,
    pub callee_id: String,
    pub result: ChatCallResult,
    pub duration_seconds: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    /// 自己正在另一通电话中。
    SelfBusy,
    /// 对方正在呼叫自己。
    PeerCalling,
    /// 对方正在通话中。
    PeerBusy,
    /// 通话不存在、已结束，或不属于这台设备。
    NotFound,
    /// 已在其他设备接听。
    AlreadyAnswered,
}

impl CallError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::SelfBusy => "你正在通话中",
            Self::PeerCalling => "对方正在呼叫你，请直接接听",
            Self::PeerBusy => "对方正在通话中",
            Self::NotFound => "通话已结束",
            Self::AlreadyAnswered => "已在其他设备接听",
        }
    }
}

#[derive(Clone, Default)]
pub struct CallHub {
    calls: Arc<Mutex<HashMap<String, Call>>>,
}

impl CallHub {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Call>> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn start(
        &self,
        id: String,
        conversation_id: String,
        caller: CallUser,
        caller_session: &str,
        callee: CallUser,
        now: DateTime<Utc>,
    ) -> Result<ChatCall, CallError> {
        let mut calls = self.lock();
        for call in calls.values() {
            if call.answered_at.is_none()
                && call.caller.user_id == callee.user_id
                && call.callee.user_id == caller.user_id
            {
                return Err(CallError::PeerCalling);
            }
            if call.involves(&caller.user_id) {
                return Err(CallError::SelfBusy);
            }
            if call.involves(&callee.user_id) {
                return Err(CallError::PeerBusy);
            }
        }
        let call = Call {
            id: id.clone(),
            conversation_id,
            caller: caller.into_party(Some(caller_session.to_string()), now),
            callee: callee.into_party(None, now),
            created_at: now,
            answered_at: None,
        };
        let view = call.view(now);
        calls.insert(id, call);
        Ok(view)
    }

    /// 被叫接听：从这一刻起通话绑定到这台设备。
    pub fn accept(
        &self,
        id: &str,
        user_id: &str,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> Result<ChatCall, CallError> {
        let mut calls = self.lock();
        let call = calls
            .get_mut(id)
            .filter(|call| call.callee.user_id == user_id)
            .ok_or(CallError::NotFound)?;
        if call.answered_at.is_some() {
            return Err(CallError::AlreadyAnswered);
        }
        call.callee.session_id = Some(session_id.to_string());
        call.callee.last_ping = now;
        call.caller.last_ping = now;
        call.answered_at = Some(now);
        Ok(call.view(now))
    }

    /// 结束通话：响铃中主叫为取消、被叫为拒绝（任一设备都可以拒绝），接通后为正常结束。
    pub fn hang_up(
        &self,
        id: &str,
        user_id: &str,
        session_id: &str,
        now: DateTime<Utc>,
    ) -> Result<FinishedCall, CallError> {
        let mut calls = self.lock();
        let call = calls.get_mut(id).ok_or(CallError::NotFound)?;
        let ringing = call.answered_at.is_none();
        let result = if ringing && call.callee.user_id == user_id {
            ChatCallResult::Declined
        } else if call.party_mut(user_id, session_id).is_none() {
            return Err(CallError::NotFound);
        } else if ringing {
            ChatCallResult::Cancelled
        } else {
            ChatCallResult::Completed
        };
        let call = calls.remove(id).ok_or(CallError::NotFound)?;
        Ok(call.finish(result, now))
    }

    /// 响铃超时；已接听或已结束时返回 `None`。
    pub fn ring_timeout(&self, id: &str, now: DateTime<Utc>) -> Option<FinishedCall> {
        let mut calls = self.lock();
        calls.get(id).filter(|call| call.answered_at.is_none())?;
        calls
            .remove(id)
            .map(|call| call.finish(ChatCallResult::Missed, now))
    }

    /// 参与通话的设备报告仍在通话。
    pub fn ping(&self, id: &str, user_id: &str, session_id: &str, now: DateTime<Utc>) -> bool {
        self.lock()
            .get_mut(id)
            .and_then(|call| call.party_mut(user_id, session_id))
            .map(|party| party.last_ping = now)
            .is_some()
    }

    /// 转发信令前校验，返回对方账号。
    pub fn signal_target(&self, id: &str, user_id: &str, session_id: &str) -> Option<String> {
        let mut calls = self.lock();
        let call = calls
            .get_mut(id)
            .filter(|call| call.answered_at.is_some())?;
        call.party_mut(user_id, session_id)?;
        Some(if call.caller.user_id == user_id {
            call.callee.user_id.clone()
        } else {
            call.caller.user_id.clone()
        })
    }

    /// 正在呼叫该账号、尚未接听的通话（客户端重连或刚启动时补取）。
    pub fn ringing_for(&self, user_id: &str, now: DateTime<Utc>) -> Option<ChatCall> {
        self.lock()
            .values()
            .find(|call| {
                call.answered_at.is_none()
                    && call.callee.user_id == user_id
                    && call.ring_deadline() > now
            })
            .map(|call| call.view(now))
    }

    /// 移除掉线的通话：一方超过 [`CALL_PING_TIMEOUT_SECONDS`] 没有心跳，时长算到它最后一次心跳。
    /// 响铃超时由各自的计时任务处理，这里只兜底。
    pub fn sweep(&self, now: DateTime<Utc>) -> Vec<FinishedCall> {
        let timeout = Duration::seconds(CALL_PING_TIMEOUT_SECONDS);
        let mut calls = self.lock();
        let stale: Vec<(String, ChatCallResult, DateTime<Utc>)> = calls
            .iter()
            .filter_map(|(id, call)| {
                if call.answered_at.is_none() {
                    let expired = now >= call.ring_deadline() + Duration::seconds(10);
                    return expired.then(|| (id.clone(), ChatCallResult::Missed, now));
                }
                let last = call.caller.last_ping.min(call.callee.last_ping);
                (now - last >= timeout).then(|| (id.clone(), ChatCallResult::Completed, last))
            })
            .collect();
        stale
            .into_iter()
            .filter_map(|(id, result, until)| Some(calls.remove(&id)?.finish(result, until)))
            .collect()
    }
}

/// 按 coturn `use-auth-secret` 约定生成限时凭据：用户名为“过期时间戳:账号”，密码为其 HMAC-SHA1。
pub fn turn_credentials(secret: &str, user_id: &str, now: DateTime<Utc>) -> (String, String) {
    let expires = (now + Duration::hours(TURN_CREDENTIAL_HOURS)).timestamp();
    let username = format!("{expires}:{user_id}");
    let mut mac = Hmac::<Sha1>::new_from_slice(secret.as_bytes()).expect("HMAC 接受任意长度的密钥");
    mac.update(username.as_bytes());
    let credential = STANDARD.encode(mac.finalize().into_bytes());
    (username, credential)
}

/// 下发给客户端的 ICE 服务器；没有配置中继时为空（只能在同一局域网内直连）。
pub fn ice_servers(
    urls: &[String],
    secret: Option<&str>,
    user_id: &str,
    now: DateTime<Utc>,
) -> Vec<ChatIceServer> {
    let Some(secret) = secret.filter(|_| !urls.is_empty()) else {
        return Vec::new();
    };
    let (username, credential) = turn_credentials(secret, user_id, now);
    vec![ChatIceServer {
        urls: urls.to_vec(),
        username: Some(username),
        credential: Some(credential),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(id: &str) -> CallUser {
        CallUser {
            user_id: id.to_string(),
            name: id.to_uppercase(),
            avatar: None,
        }
    }

    fn start(
        hub: &CallHub,
        id: &str,
        from: &str,
        to: &str,
        now: DateTime<Utc>,
    ) -> Result<ChatCall, CallError> {
        let session = format!("{from}-1");
        hub.start(id.into(), "c".into(), user(from), &session, user(to), now)
    }

    #[test]
    fn answered_calls_bind_to_one_device_and_report_duration() {
        let hub = CallHub::default();
        let t0 = Utc::now();
        let call = start(&hub, "x", "a", "b", t0).unwrap();
        assert_eq!(
            (call.state, call.ring_seconds),
            (ChatCallState::Ringing, 45)
        );
        assert_eq!(hub.ringing_for("b", t0).unwrap().id, "x");
        assert!(hub.ringing_for("a", t0).is_none());
        // 接听前不能发信令；主叫的其他设备不能取消。
        assert!(hub.signal_target("x", "a", "a-1").is_none());
        assert_eq!(hub.hang_up("x", "a", "a-2", t0), Err(CallError::NotFound));

        assert_eq!(
            hub.accept("x", "a", "a-1", t0).unwrap_err(),
            CallError::NotFound
        );
        let active = hub.accept("x", "b", "b-1", t0).unwrap();
        assert_eq!(active.state, ChatCallState::Active);
        assert_eq!(
            hub.accept("x", "b", "b-2", t0).unwrap_err(),
            CallError::AlreadyAnswered
        );
        assert_eq!(hub.signal_target("x", "b", "b-1").as_deref(), Some("a"));
        assert!(hub.signal_target("x", "b", "b-2").is_none());
        assert_eq!(hub.hang_up("x", "b", "b-2", t0), Err(CallError::NotFound));
        assert!(hub.ring_timeout("x", t0).is_none());

        let ended = hub
            .hang_up("x", "b", "b-1", t0 + Duration::seconds(125))
            .unwrap();
        assert_eq!(
            (ended.result, ended.duration_seconds),
            (ChatCallResult::Completed, 125)
        );
        assert!(!hub.ping("x", "a", "a-1", t0));
    }

    #[test]
    fn each_account_has_at_most_one_call() {
        let hub = CallHub::default();
        let now = Utc::now();
        start(&hub, "x", "a", "b", now).unwrap();
        assert_eq!(start(&hub, "y", "b", "a", now), Err(CallError::PeerCalling));
        assert_eq!(start(&hub, "y", "a", "c", now), Err(CallError::SelfBusy));
        assert_eq!(start(&hub, "y", "c", "b", now), Err(CallError::PeerBusy));
        // 被叫的任一设备都可以拒绝。
        let ended = hub.hang_up("x", "b", "b-9", now).unwrap();
        assert_eq!(ended.result, ChatCallResult::Declined);
        assert!(start(&hub, "y", "b", "a", now).is_ok());
        let ended = hub.hang_up("y", "b", "b-1", now).unwrap();
        assert_eq!(ended.result, ChatCallResult::Cancelled);
    }

    #[test]
    fn unanswered_and_dropped_calls_are_cleaned_up() {
        let hub = CallHub::default();
        let t0 = Utc::now();
        start(&hub, "x", "a", "b", t0).unwrap();
        assert!(hub
            .sweep(t0 + Duration::seconds(CALL_RING_SECONDS))
            .is_empty());
        let missed = hub
            .ring_timeout("x", t0 + Duration::seconds(CALL_RING_SECONDS))
            .unwrap();
        assert_eq!(missed.result, ChatCallResult::Missed);

        start(&hub, "y", "a", "b", t0).unwrap();
        hub.accept("y", "b", "b-1", t0).unwrap();
        let later = t0 + Duration::seconds(40);
        assert!(hub.ping("y", "a", "a-1", later) && hub.ping("y", "b", "b-1", later));
        // 之后只有主叫还在上报。
        let end = later + Duration::seconds(CALL_PING_TIMEOUT_SECONDS);
        assert!(hub.ping("y", "a", "a-1", end));
        let dropped = hub.sweep(end);
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].duration_seconds, 40);
        assert!(hub.sweep(end).is_empty());
    }

    #[test]
    fn turn_credentials_follow_the_shared_secret_scheme() {
        let now = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        let (username, credential) = turn_credentials("secret", "u1", now);
        assert_eq!(username, "1700043200:u1");
        // 与 `openssl dgst -sha1 -hmac secret -binary | base64` 的结果一致。
        assert_eq!(credential, "vTpXA5Dsr2VmWy27UjqUicByjiQ=");
        assert!(ice_servers(&[], Some("secret"), "u1", now).is_empty());
        assert!(ice_servers(&["turn:x".into()], None, "u1", now).is_empty());
        let servers = ice_servers(&["turn:x".into()], Some("secret"), "u1", now);
        assert_eq!(servers[0].username.as_deref(), Some("1700043200:u1"));
    }
}
