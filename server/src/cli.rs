//! 应急兜底运维 CLI 子命令（`docker exec` 直接调用）。

use chrono::Utc;
use clap::{Args, Subcommand};
use sqlx::{MySqlPool, Row};
use task_reminder_core::permissions::{effective_permissions, ADMIN_ROLE};
use uuid::Uuid;

use crate::auth::{generate_random_password, hash_password, validate_password, validate_username};

#[derive(Subcommand, Debug)]
pub enum AdminCommand {
    /// 列出全部账号元数据
    List,
    /// 创建新账号
    Create(CreateUserArgs),
    /// 重置指定账号密码并强制下线其全部设备
    ResetPassword(ResetPasswordArgs),
    /// 启用或禁用账号
    SetStatus(SetStatusArgs),
    /// 列出全部角色及其权限点
    Roles,
    /// 修改账号角色（可设为 admin、user 或自定义角色）
    SetRole(SetRoleArgs),
}

#[derive(Args, Debug)]
pub struct SetRoleArgs {
    #[arg(long)]
    pub username: String,
    /// 角色 key（如 admin、user、operator）
    #[arg(long)]
    pub role: String,
}

async fn ensure_role_exists(pool: &MySqlPool, role: &str) -> Result<String, String> {
    let role = role.trim().to_string();
    let exists = sqlx::query("SELECT role_key FROM roles WHERE role_key = ?")
        .bind(&role)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("查询角色失败: {}", e))?;
    if exists.is_none() {
        return Err(format!(
            "角色 {} 不存在，可用 `admin roles` 查看全部角色",
            role
        ));
    }
    Ok(role)
}

#[derive(Args, Debug)]
pub struct CreateUserArgs {
    #[arg(long)]
    pub username: String,
    #[arg(long, default_value = "")]
    pub nickname: String,
    #[arg(long, default_value = "user")]
    pub role: String,
    /// 不指定时自动生成 16 位随机密码并打印
    #[arg(long)]
    pub password: Option<String>,
    /// 是否要求首次登录修改密码
    #[arg(long, default_value_t = false)]
    pub must_change_password: bool,
}

#[derive(Args, Debug)]
pub struct ResetPasswordArgs {
    #[arg(long)]
    pub username: String,
    /// 不指定时自动生成 16 位随机密码并打印
    #[arg(long)]
    pub password: Option<String>,
}

#[derive(Args, Debug)]
pub struct SetStatusArgs {
    #[arg(long)]
    pub username: String,
    #[arg(long)]
    pub enabled: bool,
}

pub async fn run_admin_command(pool: &MySqlPool, cmd: AdminCommand) -> Result<(), String> {
    match cmd {
        AdminCommand::List => {
            let rows = sqlx::query(
                "SELECT username, nickname, role, status, must_change_password, last_login_at, created_at
                 FROM users ORDER BY created_at ASC",
            )
            .fetch_all(pool)
            .await
            .map_err(|e| format!("查询账号失败: {}", e))?;

            println!(
                "{:<20} {:<16} {:<12} {:<8} {:<24}",
                "USERNAME", "NICKNAME", "ROLE", "STATUS", "LAST_LOGIN"
            );
            for row in rows {
                let username: String = row.try_get("username").unwrap_or_default();
                let nickname: String = row.try_get("nickname").unwrap_or_default();
                let role: String = row.try_get("role").unwrap_or_default();
                let status: i8 = row.try_get("status").unwrap_or(0);
                let last_login: Option<chrono::NaiveDateTime> =
                    row.try_get("last_login_at").unwrap_or(None);
                let status_label = if status == 1 { "enabled" } else { "disabled" };
                let last_login_str = last_login
                    .map(|dt| dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
                    .unwrap_or_else(|| "-".to_string());
                println!(
                    "{:<20} {:<16} {:<12} {:<8} {:<24}",
                    username, nickname, role, status_label, last_login_str
                );
            }
            Ok(())
        }
        AdminCommand::Create(args) => {
            let username = validate_username(&args.username).map_err(|e| e.to_string())?;
            let role = ensure_role_exists(pool, &args.role).await?;
            let (password, generated) = match args.password {
                Some(pw) if !pw.is_empty() => {
                    validate_password(&pw).map_err(|e| e.to_string())?;
                    (pw, false)
                }
                _ => (generate_random_password(16), true),
            };
            let hash = hash_password(&password).map_err(|e| e.to_string())?;
            let id = Uuid::new_v4().to_string();

            sqlx::query(
                "INSERT INTO users (id, username, nickname, password_hash, role, status, must_change_password)
                 VALUES (?, ?, ?, ?, ?, 1, ?)",
            )
            .bind(&id)
            .bind(&username)
            .bind(args.nickname.trim())
            .bind(&hash)
            .bind(&role)
            .bind(if args.must_change_password { 1 } else { 0 })
            .execute(pool)
            .await
            .map_err(|e| format!("创建账号失败: {}", e))?;

            println!("已创建账号 {} (role={})", username, role);
            if generated {
                println!("初始随机密码: {}", password);
            }
            Ok(())
        }
        AdminCommand::ResetPassword(args) => {
            let (password, generated) = match args.password {
                Some(pw) if !pw.is_empty() => {
                    validate_password(&pw).map_err(|e| e.to_string())?;
                    (pw, false)
                }
                _ => (generate_random_password(16), true),
            };
            let hash = hash_password(&password).map_err(|e| e.to_string())?;
            let now = Utc::now().naive_utc();

            let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
            let row = sqlx::query("SELECT id FROM users WHERE username = ?")
                .bind(args.username.trim())
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("账号 {} 不存在", args.username))?;
            let user_id: String = row.try_get("id").map_err(|e| e.to_string())?;

            sqlx::query(
                "UPDATE users SET password_hash = ?, must_change_password = 1 WHERE id = ?",
            )
            .bind(&hash)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            sqlx::query(
                "UPDATE user_sessions SET revoked_at = ? WHERE user_id = ? AND revoked_at IS NULL",
            )
            .bind(now)
            .bind(&user_id)
            .execute(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;

            tx.commit().await.map_err(|e| e.to_string())?;

            println!("已重置账号 {} 的密码并吊销全部在线会话", args.username);
            if generated {
                println!("临时新密码: {}", password);
            }
            Ok(())
        }
        AdminCommand::SetStatus(args) => {
            let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
            let row =
                sqlx::query("SELECT id, role, status FROM users WHERE username = ? FOR UPDATE")
                    .bind(args.username.trim())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("账号 {} 不存在", args.username))?;
            let user_id: String = row.try_get("id").map_err(|e| e.to_string())?;
            let role_str: String = row.try_get("role").map_err(|e| e.to_string())?;
            let current_enabled = row.try_get::<i8, _>("status").unwrap_or(0) == 1;

            if !args.enabled && current_enabled && role_str == ADMIN_ROLE {
                let cnt: i64 = sqlx::query(
                    "SELECT COUNT(*) AS cnt FROM users WHERE role = 'admin' AND status = 1",
                )
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .try_get("cnt")
                .map_err(|e| e.to_string())?;
                if cnt <= 1 {
                    return Err("至少保留一个启用状态的管理员账号".to_string());
                }
            }

            sqlx::query("UPDATE users SET status = ? WHERE id = ?")
                .bind(if args.enabled { 1 } else { 0 })
                .bind(&user_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;

            if !args.enabled {
                let now = Utc::now().naive_utc();
                sqlx::query(
                    "UPDATE user_sessions SET revoked_at = ? WHERE user_id = ? AND revoked_at IS NULL",
                )
                .bind(now)
                .bind(&user_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            }

            tx.commit().await.map_err(|e| e.to_string())?;
            println!(
                "已将账号 {} 状态设为 {}",
                args.username,
                if args.enabled { "启用" } else { "禁用" }
            );
            Ok(())
        }
        AdminCommand::Roles => {
            let rows = sqlx::query(
                "SELECT r.role_key, r.name, r.is_system, CAST(r.permissions AS CHAR) AS permissions,
                        (SELECT COUNT(*) FROM users u WHERE u.role = r.role_key) AS user_count
                 FROM roles r ORDER BY r.is_system DESC, r.created_at ASC",
            )
            .fetch_all(pool)
            .await
            .map_err(|e| format!("查询角色失败: {}", e))?;
            println!(
                "{:<16} {:<12} {:<8} {:<6} PERMISSIONS",
                "ROLE", "NAME", "SYSTEM", "USERS"
            );
            for row in rows {
                let key: String = row.try_get("role_key").unwrap_or_default();
                let name: String = row.try_get("name").unwrap_or_default();
                let is_system = row.try_get::<i8, _>("is_system").unwrap_or(0) != 0;
                let raw: Option<String> = row.try_get("permissions").unwrap_or(None);
                let users: i64 = row.try_get("user_count").unwrap_or(0);
                let stored: Vec<String> = raw
                    .and_then(|v| serde_json::from_str(&v).ok())
                    .unwrap_or_default();
                let perms = effective_permissions(&key, &stored);
                println!(
                    "{:<16} {:<12} {:<8} {:<6} {}",
                    key,
                    name,
                    if is_system { "yes" } else { "no" },
                    users,
                    if perms.is_empty() {
                        "-".to_string()
                    } else {
                        perms.join(",")
                    }
                );
            }
            Ok(())
        }
        AdminCommand::SetRole(args) => {
            let role = ensure_role_exists(pool, &args.role).await?;
            let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
            let row =
                sqlx::query("SELECT id, role, status FROM users WHERE username = ? FOR UPDATE")
                    .bind(args.username.trim())
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| format!("账号 {} 不存在", args.username))?;
            let user_id: String = row.try_get("id").map_err(|e| e.to_string())?;
            let current: String = row.try_get("role").map_err(|e| e.to_string())?;
            let enabled = row.try_get::<i8, _>("status").unwrap_or(0) == 1;
            if current == ADMIN_ROLE && role != ADMIN_ROLE && enabled {
                let cnt: i64 = sqlx::query(
                    "SELECT COUNT(*) AS cnt FROM users WHERE role = 'admin' AND status = 1",
                )
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| e.to_string())?
                .try_get("cnt")
                .map_err(|e| e.to_string())?;
                if cnt <= 1 {
                    return Err("至少保留一个启用状态的管理员账号".to_string());
                }
            }
            sqlx::query("UPDATE users SET role = ? WHERE id = ?")
                .bind(&role)
                .bind(&user_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| e.to_string())?;
            tx.commit().await.map_err(|e| e.to_string())?;
            println!("已将账号 {} 的角色设为 {}", args.username, role);
            Ok(())
        }
    }
}
