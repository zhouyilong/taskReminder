//! 服务端环境变量配置契约。

use std::env;
use std::path::PathBuf;

const MIB: usize = 1024 * 1024;
// 单文件限额之外，给有界的表单字段与 multipart 编码留出空间。
const UPLOAD_FORM_OVERHEAD: usize = 128 * 1024;

#[derive(Clone)]
pub struct ServerConfig {
    pub server_addr: String,
    pub database_url: String,
    pub jwt_secret: String,
    pub init_admin_username: String,
    pub init_admin_password: Option<String>,
    pub access_token_ttl_minutes: i64,
    pub refresh_token_ttl_days: i64,
    pub updates_storage_dir: PathBuf,
    pub updates_max_upload_bytes: usize,
    pub release_upload_token: Option<String>,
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

        Ok(Self {
            server_addr,
            database_url,
            jwt_secret,
            init_admin_username,
            init_admin_password,
            access_token_ttl_minutes,
            refresh_token_ttl_days,
            updates_storage_dir,
            updates_max_upload_bytes,
            release_upload_token,
        })
    }

    pub fn release_upload_body_limit(&self) -> usize {
        self.updates_max_upload_bytes + UPLOAD_FORM_OVERHEAD
    }
}
