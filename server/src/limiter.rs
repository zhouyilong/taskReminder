//! 登录失败限流（进程内内存实现）：同一用户名 + 来源 IP 在窗口期内失败过多次后临时锁定。

use std::collections::HashMap;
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
}
