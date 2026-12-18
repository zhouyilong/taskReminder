//! 服务端共享应用状态。

use std::sync::Arc;

use chrono::{DateTime, Utc};
use sqlx::MySqlPool;

use crate::calls::CallHub;
use crate::config::ServerConfig;
use crate::events::EventHub;
use crate::limiter::{LoginLimiter, SendLimiter, TypingThrottle};
use crate::qr_login::QrLoginHub;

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
    /// 语音通话状态（v3.2.17，只在内存）与按账号的呼叫、信令限流。
    pub calls: CallHub,
    pub call_start_limiter: SendLimiter,
    pub call_signal_limiter: SendLimiter,
    /// 扫码登录会话（v3.2.7，只在内存）。
    pub qr_logins: QrLoginHub,
    /// 匿名创建扫码会话按 IP 限流。
    pub qr_create_limiter: SendLimiter,
    /// 手机端扫码 / 确认 / 取消按账号限流。
    pub qr_mobile_limiter: SendLimiter,
    /// 收纳邀请按账号每小时限流（v3.2.9）。
    pub inventory_invite_limiter: SendLimiter,
    /// 收纳照片上传按账号限流。
    pub inventory_upload_limiter: SendLimiter,
    /// 阅读邀请按账号每小时限流、封面上传按账号限流（v3.2.14）。
    pub reading_invite_limiter: SendLimiter,
    pub reading_upload_limiter: SendLimiter,
    /// 微盘分享（v3.2.23）：提取码输错按“IP + 分享”与按分享计数，查不存在的分享码按 IP 计数，新建按账号限流。
    pub share_failure_limiter: SendLimiter,
    pub share_total_failure_limiter: SendLimiter,
    pub share_lookup_limiter: SendLimiter,
    pub share_create_limiter: SendLimiter,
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
            calls: CallHub::default(),
            call_start_limiter: SendLimiter::default(),
            call_signal_limiter: SendLimiter::default(),
            qr_logins: QrLoginHub::default(),
            qr_create_limiter: SendLimiter::default(),
            qr_mobile_limiter: SendLimiter::default(),
            inventory_invite_limiter: SendLimiter::with_window(std::time::Duration::from_secs(
                3600,
            )),
            inventory_upload_limiter: SendLimiter::default(),
            reading_invite_limiter: SendLimiter::with_window(std::time::Duration::from_secs(3600)),
            reading_upload_limiter: SendLimiter::default(),
            share_failure_limiter: SendLimiter::with_window(std::time::Duration::from_secs(600)),
            share_total_failure_limiter: SendLimiter::with_window(std::time::Duration::from_secs(
                3600,
            )),
            share_lookup_limiter: SendLimiter::with_window(std::time::Duration::from_secs(600)),
            share_create_limiter: SendLimiter::with_window(std::time::Duration::from_secs(60)),
            started_at: Utc::now(),
        }
    }
}
