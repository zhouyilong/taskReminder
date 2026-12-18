//! 微盘分享（v3.2.23）：分享链接 + 提取码 + 有效期。
//!
//! 链接为 `<服务器地址>/s/<分享码>`，浏览器打开时由服务端自带的分享页展示；
//! 同一服务器的账号也可以在应用内打开并保存到自己的微盘。

use serde::{Deserialize, Serialize};

use crate::presence::Presence;

/// 服务端支持微盘分享（经健康接口 `chatFeatures` 声明；微盘或分享关闭时不声明）。
pub const CHAT_FEATURE_DRIVE_SHARE: &str = "drive.share";
/// 分享码长度（字母与数字）。
pub const CODE_LEN: usize = 10;
pub const PASSWORD_MIN: usize = 4;
pub const PASSWORD_MAX: usize = 8;
/// 系统随机提取码用的字符：小写字母与数字，去掉容易看错的 0 o 1 l i。
pub const PASSWORD_ALPHABET: &str = "abcdefghjkmnpqrstuvwxyz23456789";
/// 一次最多分享多少项。
pub const MAX_ITEMS: usize = 100;
/// 每个账号最多保留多少个分享（含已失效、尚未清理的）。
pub const MAX_SHARES_PER_USER: i64 = 1000;
/// 有效期上限（天）；`null` 为永久。
pub const MAX_EXPIRES_DAYS: i64 = 365;
/// 失效（过期）多少天后由清理任务删除。
pub const EXPIRED_KEEP_DAYS: i64 = 30;

pub const STATUS_ACTIVE: &str = "active";
pub const STATUS_EXPIRED: &str = "expired";
/// 文件都被删除了，或分享人已不能访问这个微盘。
pub const STATUS_INVALID: &str = "invalid";

/// 我的分享里的一项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveShare {
    pub id: String,
    pub code: String,
    /// 服务端配置了 `DRIVE_SHARE_BASE_URL` 时的完整链接；否则为空，由客户端用服务器地址拼出。
    #[serde(default)]
    pub url: Option<String>,
    /// 所在微盘：`personal` 或会话 ID。
    pub space_key: String,
    pub space_name: String,
    /// 第一项的名称，多项时为“名称 等 N 项”。
    pub title: String,
    /// 分享时选了几项（之后被删除的也算）。
    pub item_count: i64,
    /// 还在的项数（不含回收站）。
    pub live_count: i64,
    /// 只有一项且是文件夹。
    pub folder: bool,
    /// 提取码原文，未设置时为空。
    #[serde(default)]
    pub password: Option<String>,
    #[serde(default)]
    pub expires_at: Option<String>,
    pub created_at: String,
    /// `active` / `expired` / `invalid`。
    pub status: String,
    pub view_count: i64,
    pub download_count: i64,
    pub save_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDriveShareRequest {
    pub ids: Vec<String>,
    /// 有效天数，`null` 为永久。
    #[serde(default)]
    pub expires_in_days: Option<i64>,
    /// 提取码，`null` 或空为不设。
    #[serde(default)]
    pub password: Option<String>,
}

/// 修改分享：省略的字段不变，显式 `null` 为永久 / 去掉提取码。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDriveShareRequest {
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub expires_in_days: Presence<i64>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub password: Presence<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveShareIds {
    pub ids: Vec<String>,
}

/// 打开分享时提交的提取码。
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareUnlockRequest {
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareUnlockResponse {
    pub token: String,
}

/// 打开链接时看到的分享信息（不需要提取码）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedInfo {
    pub code: String,
    pub title: String,
    pub sharer_name: String,
    pub created_at: String,
    #[serde(default)]
    pub expires_at: Option<String>,
    pub needs_password: bool,
    /// `active` / `expired` / `invalid`。
    pub status: String,
}

/// 分享里的一项：分享的那几项 `parent_id` 为空，下级保持原来的层级。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedNode {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    /// `folder` / `file`。
    pub kind: String,
    pub name: String,
    pub size: i64,
    #[serde(default)]
    pub mime: String,
    /// 文件内容的 SHA-256（客户端按它缓存）；文件夹或已被清理时为空。
    #[serde(default)]
    pub sha256: String,
    /// 服务端生成的缩略图的 SHA-256（只有图片可能有）。
    #[serde(default)]
    pub thumbnail_sha256: Option<String>,
    pub updated_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedContent {
    pub info: SharedInfo,
    pub nodes: Vec<SharedNode>,
    /// 访问令牌：文件列表与下载都要带上（`?t=`）。
    pub token: String,
    /// 应用内打开时：是否自己的分享。
    #[serde(default)]
    pub own: bool,
}

/// 保存分享的内容到自己能管理的微盘。
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveDriveShareRequest {
    pub code: String,
    #[serde(default)]
    pub password: Option<String>,
    /// 要保存的项（分享里的 ID），为空时保存全部。
    #[serde(default)]
    pub ids: Vec<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
}

/// 提取码：去掉首尾空白、转小写；空为不设。只允许 4–8 位字母或数字。
pub fn normalize_password(raw: Option<&str>) -> Result<Option<String>, String> {
    let value = raw.unwrap_or_default().trim().to_ascii_lowercase();
    if value.is_empty() {
        return Ok(None);
    }
    let len = value.chars().count();
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&len)
        || !value.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return Err(format!(
            "提取码须为 {PASSWORD_MIN}–{PASSWORD_MAX} 位字母或数字"
        ));
    }
    Ok(Some(value))
}

/// 有效天数：`None` 为永久。
pub fn validate_expires_days(days: Option<i64>) -> Result<Option<i64>, String> {
    match days {
        Some(days) if !(1..=MAX_EXPIRES_DAYS).contains(&days) => {
            Err(format!("有效期须为 1–{MAX_EXPIRES_DAYS} 天或永久"))
        }
        other => Ok(other),
    }
}

/// 分享码的格式（字母与数字，长度固定）；不符合的直接按不存在处理，不查库。
pub fn is_valid_code(code: &str) -> bool {
    code.len() == CODE_LEN && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 分享的标题：一项时为它的名称，多项时为“第一项 等 N 项”。
pub fn share_title(first: &str, count: usize) -> String {
    if count > 1 {
        format!("{first} 等 {count} 项")
    } else {
        first.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_normalized() {
        assert_eq!(normalize_password(None).unwrap(), None);
        assert_eq!(normalize_password(Some("  ")).unwrap(), None);
        assert_eq!(
            normalize_password(Some(" AbC1 ")).unwrap().as_deref(),
            Some("abc1")
        );
        assert!(normalize_password(Some("12345678")).is_ok());
        for bad in ["abc", "123456789", "ab c1", "提取码1", "ab-1"] {
            assert!(normalize_password(Some(bad)).is_err(), "{bad}");
        }
        assert!(PASSWORD_ALPHABET
            .chars()
            .all(|c| normalize_password(Some(&c.to_string().repeat(4))).is_ok()));
    }

    #[test]
    fn expiry_and_codes_are_checked() {
        assert_eq!(validate_expires_days(None).unwrap(), None);
        assert_eq!(validate_expires_days(Some(7)).unwrap(), Some(7));
        assert!(validate_expires_days(Some(0)).is_err());
        assert!(validate_expires_days(Some(MAX_EXPIRES_DAYS + 1)).is_err());
        assert!(is_valid_code("Ab12Cd34Ef"));
        assert!(!is_valid_code("Ab12Cd34E"));
        assert!(!is_valid_code("Ab12Cd34E/"));
    }

    #[test]
    fn titles_and_updates_serialize() {
        assert_eq!(share_title("合同.pdf", 1), "合同.pdf");
        assert_eq!(share_title("合同.pdf", 3), "合同.pdf 等 3 项");
        let update: UpdateDriveShareRequest =
            serde_json::from_value(serde_json::json!({ "expiresInDays": null })).unwrap();
        assert_eq!(update.expires_in_days, Presence::Null);
        assert!(update.password.is_absent());
    }
}
