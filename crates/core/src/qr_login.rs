//! 扫码登录协议（v3.2.7）。
//!
//! 发起方（桌面端、Web 后台）创建会话，屏幕上显示二维码；已登录的手机 App 扫码后在手机上确认，
//! 发起方轮询到确认后取得与密码登录相同的令牌。二维码里只有随机码 `code`，取令牌要用只发给发起方的
//! `pollToken`，看到屏幕的人无法冒领。手机端对接说明见 `docs/guide/qr-login-mobile.md`。

use serde::{Deserialize, Serialize};

use crate::protocol::AuthTokenResponse;

/// 健康接口 `authFeatures` 中声明支持扫码登录的标识。
pub const AUTH_FEATURE_QR_LOGIN: &str = "auth.qr";
/// 服务端支持的认证能力。
pub const AUTH_FEATURES: &[&str] = &[AUTH_FEATURE_QR_LOGIN];

/// 二维码内容前缀；完整内容为 `taskreminder://qr-login?v=1&code=<code>`。
pub const QR_LOGIN_SCHEME: &str = "taskreminder://qr-login";
/// 当前二维码格式版本。
pub const QR_LOGIN_CONTENT_VERSION: u32 = 1;
/// 二维码随机码长度（字母与数字，约 190 位熵）。
pub const QR_LOGIN_CODE_LEN: usize = 32;
/// 会话有效期（秒）。
pub const QR_LOGIN_TTL_SECONDS: i64 = 120;
/// 扫码后至少还留给确认的时间（秒）。
pub const QR_LOGIN_CONFIRM_WINDOW_SECONDS: i64 = 60;
/// 长轮询最长等待（秒）。
pub const QR_LOGIN_MAX_WAIT_SECONDS: u64 = 25;

/// 扫码登录会话状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrLoginStatus {
    /// 等待扫码。
    Pending,
    /// 已扫码，等待手机上确认。
    Scanned,
    /// 已确认；发起方本次轮询会拿到令牌。
    Confirmed,
    /// 手机端取消。
    Cancelled,
    /// 过期、已被取走或不存在（更新的服务端返回的未知状态也按过期处理）。
    #[serde(other)]
    Expired,
}

impl QrLoginStatus {
    /// 终态：不会再变化，发起方应停止轮询。
    pub fn is_final(self) -> bool {
        matches!(self, Self::Confirmed | Self::Cancelled | Self::Expired)
    }
}

/// 发起登录的客户端类型（按设备 ID 前缀判定）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QrLoginClientKind {
    /// 桌面客户端。
    Desktop,
    /// Web 管理后台（设备 ID 以 `web-console-` 开头）。
    Console,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginCreateRequest {
    pub device_id: String,
    pub device_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginCreateResponse {
    pub session_id: String,
    /// 只给发起方：轮询、取消时携带，不要显示或写进二维码。
    pub poll_token: String,
    /// 二维码里的随机码。
    pub code: String,
    /// 完整的二维码内容（[`qr_login_content`]）。
    pub qr_content: String,
    /// UTC RFC 3339。
    pub expires_at: String,
    pub expires_in_seconds: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginPollRequest {
    pub session_id: String,
    pub poll_token: String,
    /// 发起方已知的状态：服务端在状态与之不同或超时时返回。缺省立即返回。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_status: Option<QrLoginStatus>,
    /// 最长等待秒数（0–25），缺省 0。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_seconds: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginPollResponse {
    pub status: QrLoginStatus,
    /// 当前有效期（扫码后会顺延）；终态时为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// 扫码账号的显示名（`scanned` / `confirmed`）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanner_name: Option<String>,
    /// 仅 `confirmed` 时返回，且只返回一次。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth: Option<AuthTokenResponse>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginCancelRequest {
    pub session_id: String,
    pub poll_token: String,
}

/// 手机端扫码 / 确认 / 取消的请求体：`code` 为二维码里的随机码（也接受完整二维码内容）。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginCodeRequest {
    pub code: String,
}

/// 扫码后返回给手机端的发起方信息，用于确认页展示。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginScanInfo {
    pub status: QrLoginStatus,
    pub client_kind: QrLoginClientKind,
    /// 发起方设备名（桌面端为“电脑名 (系统)”，后台为浏览器描述）。
    pub device_name: String,
    /// 发起方 IP（经反向代理且未开启 `TRUST_PROXY_HEADERS` 时为代理地址）。
    pub ip: String,
    pub user_agent: String,
    pub created_at: String,
    pub expires_at: String,
}

/// 生成二维码内容。
pub fn qr_login_content(code: &str) -> String {
    format!("{QR_LOGIN_SCHEME}?v={QR_LOGIN_CONTENT_VERSION}&code={code}")
}

/// 随机码格式：字母与数字，16–64 位。
pub fn is_valid_qr_code(code: &str) -> bool {
    (16..=64).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 从扫到的文本中取出随机码：接受完整二维码内容或单独的随机码；格式不对返回 `None`。
pub fn parse_qr_login_content(text: &str) -> Option<String> {
    let text = text.trim();
    if is_valid_qr_code(text) {
        return Some(text.to_string());
    }
    let query = text.strip_prefix(QR_LOGIN_SCHEME)?.strip_prefix('?')?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(key, _)| *key == "code")
        .map(|(_, value)| value.to_string())
        .filter(|code| is_valid_qr_code(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "Ab3dEf6hIj9kLmN0pQrStUvWxYz12345";

    #[test]
    fn content_roundtrip() {
        let content = qr_login_content(CODE);
        assert_eq!(
            content,
            "taskreminder://qr-login?v=1&code=Ab3dEf6hIj9kLmN0pQrStUvWxYz12345"
        );
        assert_eq!(parse_qr_login_content(&content).as_deref(), Some(CODE));
        assert_eq!(parse_qr_login_content(CODE).as_deref(), Some(CODE));
        assert_eq!(
            parse_qr_login_content(&format!("  {QR_LOGIN_SCHEME}?code={CODE}&v=2&x=1 ")).as_deref(),
            Some(CODE)
        );
    }

    #[test]
    fn rejects_foreign_or_malformed_content() {
        assert_eq!(
            parse_qr_login_content("https://example.com/?code=abc"),
            None
        );
        assert_eq!(
            parse_qr_login_content(&format!("{QR_LOGIN_SCHEME}?v=1")),
            None
        );
        assert_eq!(
            parse_qr_login_content(&format!("{QR_LOGIN_SCHEME}?code=short")),
            None
        );
        assert_eq!(
            parse_qr_login_content(&format!("{QR_LOGIN_SCHEME}?code={CODE}%27")),
            None
        );
        assert!(!is_valid_qr_code("has space in it 0123456789"));
    }

    #[test]
    fn unknown_status_is_expired() {
        let status: QrLoginStatus = serde_json::from_str("\"approved_later\"").unwrap();
        assert_eq!(status, QrLoginStatus::Expired);
        let status: QrLoginStatus = serde_json::from_str("\"scanned\"").unwrap();
        assert_eq!(status, QrLoginStatus::Scanned);
        assert!(QrLoginStatus::Cancelled.is_final());
        assert!(!QrLoginStatus::Scanned.is_final());
    }
}
