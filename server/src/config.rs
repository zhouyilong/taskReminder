//! 服务端环境变量配置契约。

use std::env;
use std::path::PathBuf;

use chrono_tz::Tz;
use task_reminder_core::chat::{DEFAULT_CHAT_FILE_MAX_MB, DEFAULT_CHAT_IMAGE_MAX_MB};
use task_reminder_core::drive::{DEFAULT_QUOTA_MB, DEFAULT_TRASH_DAYS as DEFAULT_DRIVE_TRASH_DAYS};
use task_reminder_core::inventory::{
    DEFAULT_ACTIVITY_RETENTION_DAYS, DEFAULT_PHOTO_MAX_MB, DEFAULT_TRASH_DAYS,
};

const MIB: usize = 1024 * 1024;
// 单文件限额之外，给有界的表单字段与 multipart 编码留出空间。
const UPLOAD_FORM_OVERHEAD: usize = 128 * 1024;
pub const DEFAULT_BUSINESS_TIMEZONE: Tz = chrono_tz::Asia::Shanghai;
pub const DEFAULT_AUDIT_RETENTION_DAYS: i64 = 180;
pub const DEFAULT_CHAT_RATE_LIMIT_PER_10S: usize = 20;
pub const DEFAULT_REFRESH_TOKEN_REUSE_GRACE_HOURS: i64 = 24;

fn env_bool(name: &str, default: bool) -> Result<bool, String> {
    match env::var(name) {
        Ok(value) => match value.trim().to_ascii_lowercase().as_str() {
            "" => Ok(default),
            "1" | "true" | "yes" | "on" => Ok(true),
            "0" | "false" | "no" | "off" => Ok(false),
            _ => Err(format!("{} 只能为 true 或 false", name)),
        },
        Err(_) => Ok(default),
    }
}

/// 读取以 MB 为单位的正整数上限（最大 4096 MB），返回字节数。
fn env_megabytes(name: &str, default: u64) -> Result<u64, String> {
    let value = match env::var(name) {
        Ok(value) if !value.trim().is_empty() => value
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|size| (1..=4096).contains(size))
            .ok_or_else(|| format!("{} 必须是 1 到 4096 之间的整数", name))?,
        _ => default,
    };
    Ok(value * MIB as u64)
}

#[derive(Clone)]
pub struct ServerConfig {
    pub server_addr: String,
    pub database_url: String,
    pub jwt_secret: String,
    pub init_admin_username: String,
    pub init_admin_password: Option<String>,
    pub access_token_ttl_minutes: i64,
    pub refresh_token_ttl_days: i64,
    /// 上一枚刷新令牌在新令牌被使用前仍可换取新令牌的时长（`REFRESH_TOKEN_REUSE_GRACE_HOURS`，
    /// 默认 24，0 为关闭，v3.2.3）：客户端没收到轮换后的响应（网络中断、进程退出）时不会掉登录。
    pub refresh_token_reuse_grace_hours: i64,
    pub updates_storage_dir: PathBuf,
    pub updates_max_upload_bytes: usize,
    pub release_upload_token: Option<String>,
    /// 是否允许后台查看/维护他人业务数据（`ADMIN_DATA_ACCESS_ENABLED`，默认开启）。
    pub admin_data_access_enabled: bool,
    /// 业务时间所在时区（`BUSINESS_TIMEZONE`，默认 `Asia/Shanghai`），用于后台写入 `updated_at`。
    pub business_timezone: Tz,
    /// 审计日志保留天数（`AUDIT_RETENTION_DAYS`，默认 180）。
    pub audit_retention_days: i64,
    /// 是否信任 `X-Forwarded-For` 获取来源 IP（`TRUST_PROXY_HEADERS`，反向代理部署时开启）。
    pub trust_proxy_headers: bool,
    /// 在线聊天总开关（`CHAT_ENABLED`，默认开启）。
    pub chat_enabled: bool,
    /// 聊天消息保留天数（`CHAT_RETENTION_DAYS`，默认 0 即永久保留）。
    pub chat_retention_days: i64,
    /// 单个账号每 10 秒最多发送的消息条数（`CHAT_RATE_LIMIT_PER_10S`，默认 20）。
    pub chat_rate_limit_per_10s: usize,
    /// 聊天图片与文件的存放目录（`CHAT_FILES_STORAGE_DIR`，v3.2.6），同一内容按 SHA-256 只存一份。
    pub chat_files_storage_dir: PathBuf,
    /// 单张图片上限（`CHAT_IMAGE_MAX_MB`，默认 10）。
    pub chat_image_max_bytes: u64,
    /// 单个文件上限（`CHAT_FILE_MAX_MB`，默认 50）。
    pub chat_file_max_bytes: u64,
    /// 一对一语音通话（`CHAT_CALLS_ENABLED`，v3.2.17）：默认在配置了中继时开启；
    /// 没有中继时也可显式开启，但只有双方在同一局域网等能直连的情况才能接通。
    pub chat_calls_enabled: bool,
    /// 中继（coturn）地址（`TURN_URLS`，逗号分隔），如 `turn:example.com:3478?transport=udp`。
    pub turn_urls: Vec<String>,
    /// 与 coturn `static-auth-secret` 相同的共享密钥（`TURN_SECRET`），用来签发限时凭据。
    pub turn_secret: Option<String>,
    /// 微盘总开关（`DRIVE_ENABLED`，默认开启，v3.2.18）；聊天关闭时微盘也不可用。
    pub drive_enabled: bool,
    /// 每个微盘的容量上限（`DRIVE_QUOTA_MB`，默认 2048，0 为不限，含回收站）。
    pub drive_quota_bytes: i64,
    /// 微盘回收站保留天数（`DRIVE_TRASH_DAYS`，默认 30）。
    pub drive_trash_days: i64,
    /// 微盘分享开关（`DRIVE_SHARE_ENABLED`，默认开启，v3.2.23）；关闭时已有链接全部打不开。
    pub drive_share_enabled: bool,
    /// 分享链接的对外地址（`DRIVE_SHARE_BASE_URL`，可选，不带末尾 `/`）；为空时客户端用自己连接的服务器地址。
    pub drive_share_base_url: Option<String>,
    /// 物品管理总开关（`INVENTORY_ENABLED`，默认开启，v3.2.9）。
    pub inventory_enabled: bool,
    /// 收纳照片存放目录（`INVENTORY_FILES_STORAGE_DIR`），同一内容按 SHA-256 只存一份。
    pub inventory_files_storage_dir: PathBuf,
    /// 收纳照片单张上限（`INVENTORY_PHOTO_MAX_MB`，默认 2；前端已压缩到约 200 KB）。
    pub inventory_photo_max_bytes: u64,
    /// 回收站保留天数（`INVENTORY_TRASH_DAYS`，默认 30），解散的家庭同样保留这么久。
    pub inventory_trash_days: i64,
    /// 空间动态保留天数（`INVENTORY_ACTIVITY_RETENTION_DAYS`，默认 365）。
    pub inventory_activity_retention_days: i64,
    /// 阅读成长总开关（`READING_ENABLED`，默认开启，v3.2.14）。
    pub reading_enabled: bool,
    /// 阅读封面存放目录（`READING_FILES_STORAGE_DIR`），同一内容按 SHA-256 只存一份。
    pub reading_files_storage_dir: PathBuf,
    /// 家庭日历总开关（`FAMILY_ENABLED`，默认开启，v3.2.27）；是否可用看 [`ServerConfig::family_available`]。
    pub family_enabled: bool,
}

impl ServerConfig {
    pub fn from_env() -> Result<Self, String> {
        let server_addr = env::var("SERVER_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
        let database_url =
            env::var("DATABASE_URL").map_err(|_| "缺少必需环境变量 DATABASE_URL".to_string())?;
        let jwt_secret = env::var("JWT_SECRET")
            .unwrap_or_else(|_| "dev-insecure-jwt-secret-please-override-32bytes".to_string());
        let init_admin_username = env::var("INIT_ADMIN_USERNAME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "admin".to_string());
        let init_admin_password = env::var("INIT_ADMIN_PASSWORD")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let access_token_ttl_minutes = env::var("ACCESS_TOKEN_TTL_MINUTES")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(5, 1440);
        let refresh_token_ttl_days = env::var("REFRESH_TOKEN_TTL_DAYS")
            .ok()
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(30)
            .clamp(1, 365);
        let updates_storage_dir = env::var_os("UPDATES_STORAGE_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/task-reminder/updates"));
        let refresh_token_reuse_grace_hours = env::var("REFRESH_TOKEN_REUSE_GRACE_HOURS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_REFRESH_TOKEN_REUSE_GRACE_HOURS)
            .clamp(0, 24 * 30);
        let updates_max_upload_bytes = env::var("UPDATES_MAX_UPLOAD_MB")
            .unwrap_or_else(|_| "100".to_string())
            .parse::<usize>()
            .ok()
            .filter(|&size| size > 0)
            .and_then(|size| size.checked_mul(MIB))
            .filter(|&size| size <= usize::MAX - UPLOAD_FORM_OVERHEAD)
            .ok_or_else(|| "UPDATES_MAX_UPLOAD_MB 必须是有效的正整数".to_string())?;
        let release_upload_token = env::var("RELEASE_UPLOAD_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());

        let admin_data_access_enabled = env_bool("ADMIN_DATA_ACCESS_ENABLED", true)?;
        let business_timezone = match env::var("BUSINESS_TIMEZONE") {
            Ok(value) if !value.trim().is_empty() => value
                .trim()
                .parse::<Tz>()
                .map_err(|_| format!("BUSINESS_TIMEZONE 不是有效的 IANA 时区：{}", value.trim()))?,
            _ => DEFAULT_BUSINESS_TIMEZONE,
        };
        let audit_retention_days = env::var("AUDIT_RETENTION_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_AUDIT_RETENTION_DAYS)
            .clamp(1, 3650);
        let trust_proxy_headers = env_bool("TRUST_PROXY_HEADERS", false)?;
        let chat_enabled = env_bool("CHAT_ENABLED", true)?;
        let chat_retention_days = env::var("CHAT_RETENTION_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(0)
            .clamp(0, 3650);
        let chat_rate_limit_per_10s = env::var("CHAT_RATE_LIMIT_PER_10S")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(DEFAULT_CHAT_RATE_LIMIT_PER_10S)
            .clamp(1, 1000);

        let chat_files_storage_dir = env::var_os("CHAT_FILES_STORAGE_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/task-reminder/chat-files"));
        let chat_image_max_bytes = env_megabytes("CHAT_IMAGE_MAX_MB", DEFAULT_CHAT_IMAGE_MAX_MB)?;
        let chat_file_max_bytes = env_megabytes("CHAT_FILE_MAX_MB", DEFAULT_CHAT_FILE_MAX_MB)?;
        let turn_urls: Vec<String> = env::var("TURN_URLS")
            .unwrap_or_default()
            .split(',')
            .map(|url| url.trim().to_string())
            .filter(|url| !url.is_empty())
            .collect();
        if turn_urls
            .iter()
            .any(|url| !url.starts_with("turn:") && !url.starts_with("turns:"))
        {
            return Err("TURN_URLS 的每一项都要以 turn: 或 turns: 开头".to_string());
        }
        let turn_secret = env::var("TURN_SECRET")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if turn_urls.is_empty() != turn_secret.is_none() {
            return Err("TURN_URLS 与 TURN_SECRET 需要同时配置".to_string());
        }
        let chat_calls_enabled = env_bool("CHAT_CALLS_ENABLED", turn_secret.is_some())?;
        let drive_enabled = env_bool("DRIVE_ENABLED", true)?;
        let drive_quota_bytes = match env::var("DRIVE_QUOTA_MB") {
            Ok(value) if !value.trim().is_empty() => value
                .trim()
                .parse::<i64>()
                .ok()
                .filter(|size| (0..=1024 * 1024).contains(size))
                .ok_or_else(|| "DRIVE_QUOTA_MB 必须是 0 到 1048576 之间的整数".to_string())?,
            _ => DEFAULT_QUOTA_MB as i64,
        } * MIB as i64;
        let drive_trash_days = env::var("DRIVE_TRASH_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_DRIVE_TRASH_DAYS)
            .clamp(1, 365);
        let drive_share_enabled = env_bool("DRIVE_SHARE_ENABLED", true)?;
        let drive_share_base_url = match env::var("DRIVE_SHARE_BASE_URL") {
            Ok(value) if !value.trim().is_empty() => {
                let value = value.trim().trim_end_matches('/').to_string();
                if !(value.starts_with("http://") || value.starts_with("https://")) {
                    return Err("DRIVE_SHARE_BASE_URL 须以 http:// 或 https:// 开头".to_string());
                }
                Some(value)
            }
            _ => None,
        };
        let inventory_enabled = env_bool("INVENTORY_ENABLED", true)?;
        let inventory_files_storage_dir = env::var_os("INVENTORY_FILES_STORAGE_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/task-reminder/inventory-files"));
        let inventory_photo_max_bytes =
            env_megabytes("INVENTORY_PHOTO_MAX_MB", DEFAULT_PHOTO_MAX_MB)?;
        let inventory_trash_days = env::var("INVENTORY_TRASH_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_TRASH_DAYS)
            .clamp(1, 365);
        let inventory_activity_retention_days = env::var("INVENTORY_ACTIVITY_RETENTION_DAYS")
            .ok()
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(DEFAULT_ACTIVITY_RETENTION_DAYS)
            .clamp(1, 3650);
        let reading_enabled = env_bool("READING_ENABLED", true)?;
        let reading_files_storage_dir = env::var_os("READING_FILES_STORAGE_DIR")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/var/lib/task-reminder/reading-files"));
        let family_enabled = env_bool("FAMILY_ENABLED", true)?;

        Ok(Self {
            server_addr,
            database_url,
            jwt_secret,
            init_admin_username,
            init_admin_password,
            access_token_ttl_minutes,
            refresh_token_ttl_days,
            refresh_token_reuse_grace_hours,
            updates_storage_dir,
            updates_max_upload_bytes,
            release_upload_token,
            admin_data_access_enabled,
            business_timezone,
            audit_retention_days,
            trust_proxy_headers,
            chat_enabled,
            chat_retention_days,
            chat_rate_limit_per_10s,
            chat_files_storage_dir,
            chat_image_max_bytes,
            chat_file_max_bytes,
            chat_calls_enabled,
            turn_urls,
            turn_secret,
            drive_enabled,
            drive_quota_bytes,
            drive_trash_days,
            drive_share_enabled,
            drive_share_base_url,
            inventory_enabled,
            inventory_files_storage_dir,
            inventory_photo_max_bytes,
            inventory_trash_days,
            inventory_activity_retention_days,
            reading_enabled,
            reading_files_storage_dir,
            family_enabled,
        })
    }

    /// 家庭日历沿用物品管理的家庭与成员接口，关闭物品管理时一并不可用。
    pub fn family_available(&self) -> bool {
        self.family_enabled && self.inventory_enabled
    }

    pub fn release_upload_body_limit(&self) -> usize {
        self.updates_max_upload_bytes + UPLOAD_FORM_OVERHEAD
    }

    /// 聊天文件上传的请求体上限：图片与文件上限中较大的一个加表单开销。
    pub fn chat_upload_body_limit(&self) -> usize {
        let max = self.chat_image_max_bytes.max(self.chat_file_max_bytes);
        usize::try_from(max)
            .unwrap_or(usize::MAX - UPLOAD_FORM_OVERHEAD)
            .saturating_add(UPLOAD_FORM_OVERHEAD)
    }

    /// 阅读封面上传的请求体上限。
    pub fn reading_upload_body_limit(&self) -> usize {
        usize::try_from(task_reminder_core::reading::COVER_MAX_BYTES)
            .unwrap_or(usize::MAX - UPLOAD_FORM_OVERHEAD)
            .saturating_add(UPLOAD_FORM_OVERHEAD)
    }

    /// 收纳照片上传的请求体上限。
    pub fn inventory_upload_body_limit(&self) -> usize {
        usize::try_from(self.inventory_photo_max_bytes)
            .unwrap_or(usize::MAX - UPLOAD_FORM_OVERHEAD)
            .saturating_add(UPLOAD_FORM_OVERHEAD)
    }
}
