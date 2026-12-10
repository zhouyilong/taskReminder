//! 扫码登录（v3.2.7）：向服务端申请二维码，由已登录的手机 App 扫码确认，
//! 长轮询拿到令牌后与密码登录走同一套收尾（`finish_login`）。
//!
//! 轮询令牌只保存在这里，前端只拿到会话 ID 与二维码内容。

use std::time::Duration;

use serde::Serialize;
use task_reminder_core::qr_login::{
    QrLoginCancelRequest, QrLoginCreateRequest, QrLoginCreateResponse, QrLoginPollRequest,
    QrLoginPollResponse, QrLoginStatus,
};

use super::{format_network_error, parse_response, CloudSyncService};
use crate::errors::AppError;
use crate::models::CloudStatus;

/// 单次长轮询的等待秒数（客户端请求超时为 30 秒）。
const POLL_WAIT_SECONDS: u64 = 20;
/// 长轮询请求的超时：等待时间再加一些网络余量。
const POLL_TIMEOUT: Duration = Duration::from_secs(POLL_WAIT_SECONDS + 10);

pub(super) struct PendingQrLogin {
    session_id: String,
    poll_token: String,
    base: String,
}

/// 交给界面显示的二维码。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginTicket {
    pub session_id: String,
    pub qr_content: String,
    pub expires_at: String,
    pub expires_in_seconds: i64,
}

/// 一次轮询的结果；确认登录后 `cloud` 为登录后的云端状态。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginProgress {
    pub status: QrLoginStatus,
    pub expires_at: Option<String>,
    pub scanner_name: Option<String>,
    pub cloud: Option<CloudStatus>,
}

impl QrLoginProgress {
    fn expired() -> Self {
        Self {
            status: QrLoginStatus::Expired,
            expires_at: None,
            scanner_name: None,
            cloud: None,
        }
    }
}

impl CloudSyncService {
    fn take_pending_qr(&self, session_id: &str) -> Option<PendingQrLogin> {
        let mut guard = self.qr_login.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref().is_some_and(|p| p.session_id == session_id) {
            guard.take()
        } else {
            None
        }
    }

    /// 申请新的二维码；之前未完成的会话会先在服务端取消。
    pub async fn qr_login_start(
        &self,
        server_url: Option<String>,
    ) -> Result<QrLoginTicket, AppError> {
        let base = self.use_login_server_url(server_url)?;
        let previous = self
            .qr_login
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(previous) = previous {
            self.cancel_on_server(&previous).await;
        }
        let settings = self.db.load_settings()?;
        let resp = self
            .client
            .get()
            .post(format!("{}/api/v1/auth/qr/sessions", base))
            .json(&QrLoginCreateRequest {
                device_id: settings.device_id.clone(),
                device_name: Self::device_name(),
            })
            .send()
            .await
            .map_err(|e| format_network_error("连接服务端失败", &e))?;
        let created: QrLoginCreateResponse = parse_response(resp).await?;
        *self.qr_login.lock().unwrap_or_else(|e| e.into_inner()) = Some(PendingQrLogin {
            session_id: created.session_id.clone(),
            poll_token: created.poll_token,
            base,
        });
        Ok(QrLoginTicket {
            session_id: created.session_id,
            qr_content: created.qr_content,
            expires_at: created.expires_at,
            expires_in_seconds: created.expires_in_seconds,
        })
    }

    /// 长轮询一次：状态与 `known` 不同或等待超时后返回；确认后完成登录。
    pub async fn qr_login_poll(
        &self,
        session_id: &str,
        known: Option<QrLoginStatus>,
    ) -> Result<QrLoginProgress, AppError> {
        let (poll_token, base) = {
            let guard = self.qr_login.lock().unwrap_or_else(|e| e.into_inner());
            match guard.as_ref() {
                Some(p) if p.session_id == session_id => (p.poll_token.clone(), p.base.clone()),
                // 已取消或被新的二维码取代
                _ => return Ok(QrLoginProgress::expired()),
            }
        };
        let resp = self
            .client
            .get()
            .post(format!("{}/api/v1/auth/qr/poll", base))
            .timeout(POLL_TIMEOUT)
            .json(&QrLoginPollRequest {
                session_id: session_id.to_string(),
                poll_token,
                known_status: known,
                wait_seconds: Some(POLL_WAIT_SECONDS),
            })
            .send()
            .await
            .map_err(|e| format_network_error("连接服务端失败", &e))?;
        let result = parse_response::<QrLoginPollResponse>(resp).await;
        let polled = match result {
            Ok(polled) => polled,
            Err(error) => {
                // 确认后账号被禁用等：会话已在服务端作废
                self.take_pending_qr(session_id);
                return Err(error);
            }
        };
        // 等待期间界面已取消或换了新二维码：不再登录
        if polled.status.is_final() && self.take_pending_qr(session_id).is_none() {
            return Ok(QrLoginProgress::expired());
        }
        let cloud = match (polled.status, polled.auth.as_ref()) {
            (QrLoginStatus::Confirmed, Some(auth)) => Some(self.finish_login(auth).await?),
            (QrLoginStatus::Confirmed, None) => {
                return Err(AppError::Invalid(
                    "服务端未返回登录凭据，请重试".to_string(),
                ))
            }
            _ => None,
        };
        Ok(QrLoginProgress {
            status: polled.status,
            expires_at: polled.expires_at,
            scanner_name: polled.scanner_name,
            cloud,
        })
    }

    /// 界面关闭或切回账号密码登录时取消。
    pub async fn qr_login_cancel(&self, session_id: &str) {
        if let Some(pending) = self.take_pending_qr(session_id) {
            self.cancel_on_server(&pending).await;
        }
    }

    async fn cancel_on_server(&self, pending: &PendingQrLogin) {
        let _ = self
            .client
            .get()
            .post(format!("{}/api/v1/auth/qr/cancel", pending.base))
            .timeout(Duration::from_secs(5))
            .json(&QrLoginCancelRequest {
                session_id: pending.session_id.clone(),
                poll_token: pending.poll_token.clone(),
            })
            .send()
            .await;
    }
}
