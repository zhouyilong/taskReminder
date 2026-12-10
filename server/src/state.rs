//! 服务端共享应用状态。

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::MySqlPool;

use crate::config::ServerConfig;
use crate::events::EventHub;
use crate::limiter::{LoginLimiter, SendLimiter, TypingThrottle};

#[derive(Clone)]
pub struct AppState {
    pub pool: MySqlPool,
    pub config: Arc<ServerConfig>,
    pub events: EventHub,
    pub login_limiter: LoginLimiter,
    pub chat_send_limiter: SendLimiter,
    /// 聊天文件上传的限流（v3.2.6），与发消息分开计数。
    pub chat_upload_limiter: SendLimiter,
    pub typing_throttle: TypingThrottle,
    pub started_at: DateTime<Utc>,
}

impl AppState {
    pub fn new(pool: MySqlPool, config: ServerConfig) -> Self {
        Self {
            pool,
            config: Arc::new(config),
            events: EventHub::new(),
            login_limiter: LoginLimiter::default(),
            chat_send_limiter: SendLimiter::default(),
            chat_upload_limiter: SendLimiter::default(),
            typing_throttle: TypingThrottle::default(),
            started_at: Utc::now(),
        }
    }
}
