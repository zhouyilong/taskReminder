//! 登录失败限流（进程内内存实现）：同一用户名 + 来源 IP 在窗口期内失败过多次后临时锁定。

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAX_FAILURES: usize = 5;
pub const FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);
pub const LOCK_DURATION: Duration = Duration::from_secs(15 * 60);
const PRUNE_THRESHOLD: usize = 4096;

#[derive(Default)]
struct Entry {
    failures: Vec<Instant>,
    locked_until: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct LoginLimiter {
    inner: Arc<Mutex<HashMap<String, Entry>>>,
}

pub fn limiter_key(username: &str, ip: &str) -> String {
    format!("{}|{}", username.trim().to_lowercase(), ip)
}

impl LoginLimiter {
    /// 返回剩余锁定时长；未锁定时返回 `None`。
    pub fn locked_for(&self, key: &str) -> Option<Duration> {
        self.locked_for_at(key, Instant::now())
    }

    /// 记录一次失败；返回是否因此进入锁定。
    pub fn record_failure(&self, key: &str) -> bool {
        self.record_failure_at(key, Instant::now())
    }

    pub fn record_success(&self, key: &str) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(key);
    }

    fn locked_for_at(&self, key: &str, now: Instant) -> Option<Duration> {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.get(key)
            .and_then(|entry| entry.locked_until)
            .filter(|until| *until > now)
            .map(|until| until - now)
    }

    fn record_failure_at(&self, key: &str, now: Instant) -> bool {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > PRUNE_THRESHOLD {
            map.retain(|_, entry| {
                entry.locked_until.is_some_and(|until| until > now)
                    || entry
                        .failures
                        .iter()
                        .any(|t| now.duration_since(*t) < FAILURE_WINDOW)
            });
        }
        let entry = map.entry(key.to_string()).or_default();
        if entry.locked_until.is_some_and(|until| until <= now) {
            entry.locked_until = None;
            entry.failures.clear();
        }
        entry
            .failures
            .retain(|t| now.duration_since(*t) < FAILURE_WINDOW);
        entry.failures.push(now);
        if entry.failures.len() >= MAX_FAILURES {
            entry.locked_until = Some(now + LOCK_DURATION);
            entry.failures.clear();
            return true;
        }
        false
    }
}

/// 发消息限流的滑动窗口长度。
pub const SEND_WINDOW: Duration = Duration::from_secs(10);

/// 按账号限制窗口期内的发消息条数（进程内内存实现）。
#[derive(Clone)]
pub struct SendLimiter {
    inner: Arc<Mutex<HashMap<String, VecDeque<Instant>>>>,
    window: Duration,
}

impl Default for SendLimiter {
    fn default() -> Self {
        Self::with_window(SEND_WINDOW)
    }
}

impl SendLimiter {
    /// 指定窗口长度（如收纳邀请按小时计数，v3.2.9）。
    pub fn with_window(window: Duration) -> Self {
        Self {
            inner: Arc::default(),
            window,
        }
    }

    /// 窗口内未达上限时记一次并放行。
    pub fn try_acquire(&self, key: &str, limit: usize) -> bool {
        self.try_acquire_at(key, limit, Instant::now())
    }

    /// 窗口内是否已达上限（只查看，不计数）：用于“失败才计数”的场景（v3.2.23 分享提取码）。
    pub fn exceeded(&self, key: &str, limit: usize) -> bool {
        self.exceeded_at(key, limit, Instant::now())
    }

    fn exceeded_at(&self, key: &str, limit: usize, now: Instant) -> bool {
        let map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        map.get(key).is_some_and(|sent| {
            sent.iter()
                .filter(|at| now.duration_since(**at) < self.window)
                .count()
                >= limit
        })
    }

    fn try_acquire_at(&self, key: &str, limit: usize, now: Instant) -> bool {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > PRUNE_THRESHOLD {
            map.retain(|_, sent| {
                sent.back()
                    .is_some_and(|last| now.duration_since(*last) < self.window)
            });
        }
        let sent = map.entry(key.to_string()).or_default();
        while sent
            .front()
            .is_some_and(|first| now.duration_since(*first) >= self.window)
        {
            sent.pop_front();
        }
        if sent.len() >= limit {
            return false;
        }
        sent.push_back(now);
        true
    }
}

/// “正在输入”转发节流（v3.2.6）：同一账号在同一会话里 [`TYPING_INTERVAL`] 内只转发一次。
#[derive(Clone, Default)]
pub struct TypingThrottle {
    inner: Arc<Mutex<HashMap<String, Instant>>>,
}

pub const TYPING_INTERVAL: Duration = Duration::from_secs(2);

impl TypingThrottle {
    pub fn allow(&self, key: &str) -> bool {
        self.allow_at(key, Instant::now())
    }

    fn allow_at(&self, key: &str, now: Instant) -> bool {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if map.len() > PRUNE_THRESHOLD {
            map.retain(|_, last| now.duration_since(*last) < TYPING_INTERVAL);
        }
        match map.get(key) {
            Some(last) if now.duration_since(*last) < TYPING_INTERVAL => false,
            _ => {
                map.insert(key.to_string(), now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_after_max_failures_and_unlocks_after_duration() {
        let limiter = LoginLimiter::default();
        let key = limiter_key("Alice", "1.2.3.4");
        let start = Instant::now();
        for i in 0..MAX_FAILURES - 1 {
            assert!(!limiter.record_failure_at(&key, start + Duration::from_secs(i as u64)));
        }
        assert!(limiter.locked_for_at(&key, start).is_none());
        assert!(limiter.record_failure_at(&key, start + Duration::from_secs(10)));
        assert!(limiter
            .locked_for_at(&key, start + Duration::from_secs(11))
            .is_some());
        let after = start + Duration::from_secs(11) + LOCK_DURATION;
        assert!(limiter.locked_for_at(&key, after).is_none());
    }

    #[test]
    fn send_limiter_uses_a_sliding_window() {
        let limiter = SendLimiter::default();
        let start = Instant::now();
        assert!(limiter.try_acquire_at("u", 2, start));
        assert!(limiter.try_acquire_at("u", 2, start + Duration::from_secs(4)));
        assert!(!limiter.try_acquire_at("u", 2, start + Duration::from_secs(5)));
        assert!(limiter.try_acquire_at("other", 2, start + Duration::from_secs(5)));
        assert!(limiter.try_acquire_at("u", 2, start + SEND_WINDOW));
        assert!(!limiter.try_acquire_at("u", 2, start + SEND_WINDOW));
    }

    #[test]
    fn exceeded_only_looks() {
        let limiter = SendLimiter::default();
        let start = Instant::now();
        assert!(!limiter.exceeded_at("k", 2, start));
        assert!(limiter.try_acquire_at("k", 2, start));
        assert!(limiter.try_acquire_at("k", 2, start));
        assert!(limiter.exceeded_at("k", 2, start));
        assert!(limiter.exceeded_at("k", 2, start), "查看不计数");
        assert!(!limiter.exceeded_at("k", 2, start + SEND_WINDOW));
    }

    #[test]
    fn old_failures_expire_and_success_resets() {
        let limiter = LoginLimiter::default();
        let key = limiter_key("bob", "::1");
        let start = Instant::now();
        for _ in 0..MAX_FAILURES - 1 {
            limiter.record_failure_at(&key, start);
        }
        // 窗口期外的失败不累计
        assert!(!limiter.record_failure_at(&key, start + FAILURE_WINDOW + Duration::from_secs(1)));
        limiter.record_success(&key);
        assert!(limiter.locked_for_at(&key, start).is_none());
    }

    #[test]
    fn typing_throttle_forwards_once_per_interval() {
        let throttle = TypingThrottle::default();
        let start = Instant::now();
        assert!(throttle.allow_at("u:c", start));
        assert!(!throttle.allow_at("u:c", start + Duration::from_millis(500)));
        assert!(throttle.allow_at("u:other", start));
        assert!(throttle.allow_at("u:c", start + TYPING_INTERVAL));
    }
}
