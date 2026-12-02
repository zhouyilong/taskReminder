//! 服务端共享应用状态。

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::MySqlPool;

use crate::config::ServerConfig;
use crate::events::EventHub;
use crate::limiter::LoginLimiter;

#[derive(Clone)]
pub struct AppState {
    pub pool: MySqlPool,
    pub config: Arc<ServerConfig>,
    pub events: EventHub,
    pub login_limiter: LoginLimiter,
    pub started_at: DateTime<Utc>,
}

impl AppState {
    pub fn new(pool: MySqlPool, config: ServerConfig) -> Self {
        Self {
            pool,
            config: Arc::new(config),
            events: EventHub::new(),
            login_limiter: LoginLimiter::default(),
            started_at: Utc::now(),
        }
    }
}
