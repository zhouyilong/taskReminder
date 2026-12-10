//! 扫码登录会话中心（v3.2.7）：进程内存储，会话 2 分钟有效、一次性。
//!
//! 只保存随机码与轮询令牌的 SHA-256；状态变化经 `watch` 通道唤醒发起方的长轮询。
//! 服务重启后会话全部失效，发起方刷新二维码即可。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, Duration, Utc};
use rand::Rng;
use sha2::{Digest, Sha256};
use task_reminder_core::qr_login::{
    QrLoginClientKind, QrLoginStatus, QR_LOGIN_CODE_LEN, QR_LOGIN_CONFIRM_WINDOW_SECONDS,
    QR_LOGIN_TTL_SECONDS,
};
use tokio::sync::watch;
use uuid::Uuid;

/// 同时存在的会话上限（防止匿名创建撑爆内存）。
pub const MAX_SESSIONS: usize = 5000;
/// 确认后等待发起方取令牌的额外时间。
const CONFIRMED_GRACE_SECONDS: i64 = 30;

const ALPHANUMERIC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

fn random_code() -> String {
    let mut rng = rand::thread_rng();
    (0..QR_LOGIN_CODE_LEN)
        .map(|_| ALPHANUMERIC[rng.gen_range(0..ALPHANUMERIC.len())] as char)
        .collect()
}

fn digest(value: &str) -> String {
    hex::encode(Sha256::digest(value.as_bytes()))
}

/// 发起方信息（创建会话时记录，扫码后展示给手机端）。
#[derive(Clone, Debug)]
pub struct Requester {
    pub kind: QrLoginClientKind,
    pub device_id: String,
    pub device_name: String,
    pub ip: String,
    pub user_agent: String,
}

/// 扫码的账号。
#[derive(Clone, Debug)]
pub struct Scanner {
    pub user_id: String,
    pub display_name: String,
    pub session_id: String,
}

struct Entry {
    code_hash: String,
    poll_hash: String,
    requester: Requester,
    created_at: DateTime<Utc>,
    expires_at: DateTime<Utc>,
    status: QrLoginStatus,
    scanner: Option<Scanner>,
    notify: watch::Sender<QrLoginStatus>,
}

impl Entry {
    /// 当前状态：过了有效期的未完成会话视为过期。
    fn status_at(&self, now: DateTime<Utc>) -> QrLoginStatus {
        match self.status {
            QrLoginStatus::Pending | QrLoginStatus::Scanned if now >= self.expires_at => {
                QrLoginStatus::Expired
            }
            QrLoginStatus::Confirmed
                if now >= self.expires_at + Duration::seconds(CONFIRMED_GRACE_SECONDS) =>
            {
                QrLoginStatus::Expired
            }
            status => status,
        }
    }

    fn set_status(&mut self, status: QrLoginStatus) {
        self.status = status;
        self.notify.send_replace(status);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QrError {
    /// 会话数达到上限。
    Full,
    /// 随机码无效、已过期或已被取走。
    NotFound,
    /// 已被其他账号扫描。
    OtherScanner,
    /// 没有先扫码就确认，或已取消。
    NotScanned,
    /// 已确认，不能再扫码或取消。
    AlreadyConfirmed,
}

impl QrError {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Full => "扫码登录请求过多，请稍后再试",
            Self::NotFound => "二维码无效或已过期，请在电脑上刷新二维码",
            Self::OtherScanner => "该二维码已被其他账号扫描",
            Self::NotScanned => "请先扫码，或二维码已被取消",
            Self::AlreadyConfirmed => "该二维码已确认登录",
        }
    }
}

/// 新建会话的结果。
pub struct Created {
    pub session_id: String,
    pub code: String,
    pub poll_token: String,
    pub expires_at: DateTime<Utc>,
}

/// 发起方轮询看到的状态。
pub struct PollView {
    pub status: QrLoginStatus,
    pub expires_at: DateTime<Utc>,
    pub scanner_name: Option<String>,
    pub changes: watch::Receiver<QrLoginStatus>,
}

/// 确认后取走的登录授权。
#[derive(Debug, Clone)]
pub struct Grant {
    pub requester: Requester,
    pub scanner: Scanner,
}

/// 手机端扫码看到的发起方信息。
#[derive(Debug, Clone)]
pub struct ScanView {
    pub status: QrLoginStatus,
    pub requester: Requester,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Default)]
struct Inner {
    sessions: HashMap<String, Entry>,
    /// 随机码哈希 → 会话 ID。
    by_code: HashMap<String, String>,
}

impl Inner {
    fn prune(&mut self, now: DateTime<Utc>) {
        let expired: Vec<String> = self
            .sessions
            .iter()
            .filter(|(_, entry)| {
                entry.status_at(now).is_final() && entry.status_at(now) != QrLoginStatus::Confirmed
            })
            .filter(|(_, entry)| {
                // 终态再留一会儿，让正在等待的发起方读到“已取消 / 已过期”。
                now >= entry.expires_at + Duration::seconds(CONFIRMED_GRACE_SECONDS)
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            self.remove(&id);
        }
    }

    fn remove(&mut self, id: &str) -> Option<Entry> {
        let entry = self.sessions.remove(id)?;
        self.by_code.remove(&entry.code_hash);
        Some(entry)
    }

    fn find_by_code(&mut self, code: &str) -> Option<&mut Entry> {
        let id = self.by_code.get(&digest(code))?.clone();
        self.sessions.get_mut(&id)
    }

    fn find_for_poll(&mut self, id: &str, poll_token: &str) -> Option<&mut Entry> {
        let entry = self.sessions.get_mut(id)?;
        let actual = digest(poll_token);
        // 两个都是定长十六进制哈希，比较内容不会泄露原文。
        (entry.poll_hash == actual).then_some(entry)
    }
}

#[derive(Clone, Default)]
pub struct QrLoginHub {
    inner: Arc<Mutex<Inner>>,
}

impl QrLoginHub {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn create(&self, requester: Requester, now: DateTime<Utc>) -> Result<Created, QrError> {
        let mut inner = self.lock();
        inner.prune(now);
        if inner.sessions.len() >= MAX_SESSIONS {
            return Err(QrError::Full);
        }
        let session_id = Uuid::new_v4().to_string();
        let code = random_code();
        let poll_token = hex::encode(rand::thread_rng().gen::<[u8; 32]>());
        let expires_at = now + Duration::seconds(QR_LOGIN_TTL_SECONDS);
        let code_hash = digest(&code);
        inner.by_code.insert(code_hash.clone(), session_id.clone());
        inner.sessions.insert(
            session_id.clone(),
            Entry {
                code_hash,
                poll_hash: digest(&poll_token),
                requester,
                created_at: now,
                expires_at,
                status: QrLoginStatus::Pending,
                scanner: None,
                notify: watch::channel(QrLoginStatus::Pending).0,
            },
        );
        Ok(Created {
            session_id,
            code,
            poll_token,
            expires_at,
        })
    }

    /// 发起方查看状态；会话不存在或令牌不符返回 `None`（按过期处理）。
    pub fn poll(&self, session_id: &str, poll_token: &str, now: DateTime<Utc>) -> Option<PollView> {
        let mut inner = self.lock();
        let entry = inner.find_for_poll(session_id, poll_token)?;
        Some(PollView {
            status: entry.status_at(now),
            expires_at: entry.expires_at,
            scanner_name: entry.scanner.as_ref().map(|s| s.display_name.clone()),
            changes: entry.notify.subscribe(),
        })
    }

    /// 取走已确认的授权（一次性）：只有状态为已确认时移除会话并返回。
    pub fn take_confirmed(
        &self,
        session_id: &str,
        poll_token: &str,
        now: DateTime<Utc>,
    ) -> Option<Grant> {
        let mut inner = self.lock();
        let entry = inner.find_for_poll(session_id, poll_token)?;
        if entry.status_at(now) != QrLoginStatus::Confirmed {
            return None;
        }
        let entry = inner.remove(session_id)?;
        entry.notify.send_replace(QrLoginStatus::Expired);
        Some(Grant {
            requester: entry.requester,
            scanner: entry.scanner?,
        })
    }

    /// 发起方放弃（关闭登录框或刷新二维码）。
    pub fn cancel(&self, session_id: &str, poll_token: &str) -> bool {
        let mut inner = self.lock();
        if inner.find_for_poll(session_id, poll_token).is_none() {
            return false;
        }
        if let Some(entry) = inner.remove(session_id) {
            entry.notify.send_replace(QrLoginStatus::Expired);
        }
        true
    }

    /// 发起方类型（手机端扫码前用于校验后台权限）。
    pub fn peek_kind(&self, code: &str, now: DateTime<Utc>) -> Result<QrLoginClientKind, QrError> {
        let mut inner = self.lock();
        let entry = inner.find_by_code(code).ok_or(QrError::NotFound)?;
        match entry.status_at(now) {
            QrLoginStatus::Pending | QrLoginStatus::Scanned => Ok(entry.requester.kind),
            QrLoginStatus::Confirmed => Err(QrError::AlreadyConfirmed),
            _ => Err(QrError::NotFound),
        }
    }

    /// 手机端扫码：同一账号可重复扫（刷新确认页），其他账号已扫过时拒绝。
    pub fn scan(
        &self,
        code: &str,
        scanner: Scanner,
        now: DateTime<Utc>,
    ) -> Result<ScanView, QrError> {
        let mut inner = self.lock();
        let entry = inner.find_by_code(code).ok_or(QrError::NotFound)?;
        match entry.status_at(now) {
            QrLoginStatus::Pending => {}
            QrLoginStatus::Scanned => {
                if entry.scanner.as_ref().map(|s| s.user_id.as_str())
                    != Some(scanner.user_id.as_str())
                {
                    return Err(QrError::OtherScanner);
                }
            }
            QrLoginStatus::Confirmed => return Err(QrError::AlreadyConfirmed),
            QrLoginStatus::Cancelled | QrLoginStatus::Expired => return Err(QrError::NotFound),
        }
        let min_expiry = now + Duration::seconds(QR_LOGIN_CONFIRM_WINDOW_SECONDS);
        if entry.expires_at < min_expiry {
            entry.expires_at = min_expiry;
        }
        entry.scanner = Some(scanner);
        entry.set_status(QrLoginStatus::Scanned);
        Ok(ScanView {
            status: QrLoginStatus::Scanned,
            requester: entry.requester.clone(),
            created_at: entry.created_at,
            expires_at: entry.expires_at,
        })
    }

    /// 手机端确认：只能由扫码的账号确认；重复确认视为成功。
    pub fn confirm(
        &self,
        code: &str,
        user_id: &str,
        now: DateTime<Utc>,
    ) -> Result<Requester, QrError> {
        let mut inner = self.lock();
        let entry = inner.find_by_code(code).ok_or(QrError::NotFound)?;
        let same_scanner = entry.scanner.as_ref().is_some_and(|s| s.user_id == user_id);
        match entry.status_at(now) {
            QrLoginStatus::Scanned if same_scanner => {
                entry.set_status(QrLoginStatus::Confirmed);
                Ok(entry.requester.clone())
            }
            QrLoginStatus::Confirmed if same_scanner => Ok(entry.requester.clone()),
            QrLoginStatus::Scanned | QrLoginStatus::Confirmed => Err(QrError::OtherScanner),
            QrLoginStatus::Pending => Err(QrError::NotScanned),
            QrLoginStatus::Cancelled | QrLoginStatus::Expired => Err(QrError::NotFound),
        }
    }

    /// 手机端取消：等待扫码或由本人扫码的会话变为已取消。
    pub fn reject(&self, code: &str, user_id: &str, now: DateTime<Utc>) -> Result<(), QrError> {
        let mut inner = self.lock();
        let entry = inner.find_by_code(code).ok_or(QrError::NotFound)?;
        let other = entry.scanner.as_ref().is_some_and(|s| s.user_id != user_id);
        match entry.status_at(now) {
            QrLoginStatus::Pending => {}
            QrLoginStatus::Scanned if !other => {}
            QrLoginStatus::Scanned => return Err(QrError::OtherScanner),
            QrLoginStatus::Confirmed => return Err(QrError::AlreadyConfirmed),
            QrLoginStatus::Cancelled => return Ok(()),
            QrLoginStatus::Expired => return Err(QrError::NotFound),
        }
        entry.set_status(QrLoginStatus::Cancelled);
        Ok(())
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.lock().sessions.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requester(kind: QrLoginClientKind) -> Requester {
        Requester {
            kind,
            device_id: "dev-1".into(),
            device_name: "PC (Windows)".into(),
            ip: "10.0.0.2".into(),
            user_agent: "test".into(),
        }
    }

    fn scanner(user_id: &str) -> Scanner {
        Scanner {
            user_id: user_id.into(),
            display_name: format!("{user_id} 昵称"),
            session_id: format!("{user_id}-mobile"),
        }
    }

    fn t0() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-12-09T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn full_flow_is_one_shot() {
        let hub = QrLoginHub::default();
        let now = t0();
        let created = hub
            .create(requester(QrLoginClientKind::Desktop), now)
            .unwrap();
        assert_eq!(created.code.len(), QR_LOGIN_CODE_LEN);

        let view = hub
            .poll(&created.session_id, &created.poll_token, now)
            .unwrap();
        assert_eq!(view.status, QrLoginStatus::Pending);
        assert!(hub
            .take_confirmed(&created.session_id, &created.poll_token, now)
            .is_none());

        let mut changes = view.changes;
        let scan = hub.scan(&created.code, scanner("u1"), now).unwrap();
        assert_eq!(scan.requester.device_name, "PC (Windows)");
        assert!(changes.has_changed().unwrap());
        assert_eq!(*changes.borrow_and_update(), QrLoginStatus::Scanned);

        let view = hub
            .poll(&created.session_id, &created.poll_token, now)
            .unwrap();
        assert_eq!(view.status, QrLoginStatus::Scanned);
        assert_eq!(view.scanner_name.as_deref(), Some("u1 昵称"));

        hub.confirm(&created.code, "u1", now).unwrap();
        // 重复确认幂等
        hub.confirm(&created.code, "u1", now).unwrap();

        let grant = hub
            .take_confirmed(&created.session_id, &created.poll_token, now)
            .unwrap();
        assert_eq!(grant.scanner.user_id, "u1");
        assert!(hub
            .take_confirmed(&created.session_id, &created.poll_token, now)
            .is_none());
        assert!(hub
            .poll(&created.session_id, &created.poll_token, now)
            .is_none());
        assert_eq!(
            hub.scan(&created.code, scanner("u1"), now).unwrap_err(),
            QrError::NotFound
        );
    }

    #[test]
    fn wrong_poll_token_sees_nothing() {
        let hub = QrLoginHub::default();
        let created = hub
            .create(requester(QrLoginClientKind::Desktop), t0())
            .unwrap();
        assert!(hub.poll(&created.session_id, &created.code, t0()).is_none());
        assert!(!hub.cancel(&created.session_id, "nope"));
        assert!(hub.cancel(&created.session_id, &created.poll_token));
        assert_eq!(hub.len(), 0);
    }

    #[test]
    fn only_scanner_can_confirm_or_reject() {
        let hub = QrLoginHub::default();
        let now = t0();
        let created = hub
            .create(requester(QrLoginClientKind::Console), now)
            .unwrap();
        assert_eq!(
            hub.confirm(&created.code, "u1", now).unwrap_err(),
            QrError::NotScanned
        );
        assert_eq!(
            hub.peek_kind(&created.code, now).unwrap(),
            QrLoginClientKind::Console
        );
        hub.scan(&created.code, scanner("u1"), now).unwrap();
        // 本人再扫一次可以
        hub.scan(&created.code, scanner("u1"), now).unwrap();
        assert_eq!(
            hub.scan(&created.code, scanner("u2"), now).unwrap_err(),
            QrError::OtherScanner
        );
        assert_eq!(
            hub.confirm(&created.code, "u2", now).unwrap_err(),
            QrError::OtherScanner
        );
        assert_eq!(
            hub.reject(&created.code, "u2", now).unwrap_err(),
            QrError::OtherScanner
        );
        hub.reject(&created.code, "u1", now).unwrap();
        let view = hub
            .poll(&created.session_id, &created.poll_token, now)
            .unwrap();
        assert_eq!(view.status, QrLoginStatus::Cancelled);
        assert_eq!(
            hub.confirm(&created.code, "u1", now).unwrap_err(),
            QrError::NotFound
        );
    }

    #[test]
    fn expires_and_scan_extends_window() {
        let hub = QrLoginHub::default();
        let now = t0();
        let created = hub
            .create(requester(QrLoginClientKind::Desktop), now)
            .unwrap();
        let late = now + Duration::seconds(QR_LOGIN_TTL_SECONDS - 10);
        hub.scan(&created.code, scanner("u1"), late).unwrap();
        // 原本 10 秒后过期，扫码后顺延到 60 秒
        let confirm_at = late + Duration::seconds(40);
        hub.confirm(&created.code, "u1", confirm_at).unwrap();

        let other = hub
            .create(requester(QrLoginClientKind::Desktop), now)
            .unwrap();
        let after = now + Duration::seconds(QR_LOGIN_TTL_SECONDS);
        assert_eq!(
            hub.poll(&other.session_id, &other.poll_token, after)
                .unwrap()
                .status,
            QrLoginStatus::Expired
        );
        assert_eq!(
            hub.scan(&other.code, scanner("u1"), after).unwrap_err(),
            QrError::NotFound
        );

        // 过期很久后被清理
        let much_later = now + Duration::seconds(QR_LOGIN_TTL_SECONDS + 600);
        hub.create(requester(QrLoginClientKind::Desktop), much_later)
            .unwrap();
        assert_eq!(hub.len(), 1);
    }

    #[test]
    fn confirmed_but_never_taken_expires() {
        let hub = QrLoginHub::default();
        let now = t0();
        let created = hub
            .create(requester(QrLoginClientKind::Desktop), now)
            .unwrap();
        hub.scan(&created.code, scanner("u1"), now).unwrap();
        hub.confirm(&created.code, "u1", now).unwrap();
        let later = now + Duration::seconds(QR_LOGIN_TTL_SECONDS + CONFIRMED_GRACE_SECONDS);
        assert!(hub
            .take_confirmed(&created.session_id, &created.poll_token, later)
            .is_none());
    }
}
