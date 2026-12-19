//! 服务端启动迁移与初始管理员自动创建。

use chrono::Utc;
use sqlx::{MySqlPool, Row};
use task_reminder_core::chat::{PUBLIC_LOBBY_ID, PUBLIC_LOBBY_NAME};
use task_reminder_core::workbench::{
    BuiltinApp, BuiltinCategory, BUILTIN_APPS, BUILTIN_CATEGORIES,
};
use uuid::Uuid;

use crate::auth::{generate_random_password, hash_password, validate_username};
use crate::config::ServerConfig;
use crate::error::ServerResult;

pub async fn run_migrations(pool: &MySqlPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

/// 幂等创建内置全员频道「公共大厅」。
pub async fn ensure_public_lobby(pool: &MySqlPool) -> ServerResult<()> {
    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT IGNORE INTO chat_conversations (id, kind, name, created_at, updated_at)
         VALUES (?, 'channel', ?, ?, ?)",
    )
    .bind(PUBLIC_LOBBY_ID)
    .bind(PUBLIC_LOBBY_NAME)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

/// 登记工作台内置分类与应用（v3.2.8）：只插入从未登记过的项，后台改过或删过的不再写回。
/// 新登记的应用所在分类不存在时（后台删过）一并补回。
pub async fn ensure_workbench_catalog(pool: &MySqlPool) -> ServerResult<()> {
    let mut changed = false;
    for category in BUILTIN_CATEGORIES {
        if claim_seed(pool, &format!("category:{}", category.key)).await? {
            insert_category(pool, category).await?;
            changed = true;
        }
    }
    for app in BUILTIN_APPS {
        if !claim_seed(pool, &format!("app:{}", app.key)).await? {
            continue;
        }
        if let Some(category) = BUILTIN_CATEGORIES.iter().find(|c| c.key == app.category) {
            insert_category(pool, category).await?;
        }
        insert_app(pool, app).await?;
        changed = true;
    }
    for rename in BUILTIN_RENAMES {
        if claim_seed(pool, rename.seed).await? && apply_rename(pool, rename).await? {
            changed = true;
        }
    }
    if changed {
        sqlx::query("UPDATE workbench_meta SET catalog_version = catalog_version + 1 WHERE id = 1")
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// 内置应用改名：只改仍是旧默认名称与说明的（后台改过的不动），每项只执行一次。
struct BuiltinRename {
    seed: &'static str,
    key: &'static str,
    old_name: &'static str,
    old_description: &'static str,
}

const BUILTIN_RENAMES: &[BuiltinRename] = &[
    // v3.2.24：物品收纳 → 物品管理（增加采购）。
    BuiltinRename {
        seed: "rename:inventory:3.2.24",
        key: "inventory",
        old_name: "物品收纳",
        old_description: "记录东西放在哪，家人一起查找",
    },
];

async fn apply_rename(pool: &MySqlPool, rename: &BuiltinRename) -> ServerResult<bool> {
    let Some(app) = BUILTIN_APPS.iter().find(|app| app.key == rename.key) else {
        return Ok(false);
    };
    let keywords = serde_json::to_string(app.keywords).unwrap_or_else(|_| "[]".to_string());
    let mut changed = sqlx::query(
        "UPDATE workbench_apps SET name = ?, updated_at = ? WHERE app_key = ? AND name = ?",
    )
    .bind(app.name)
    .bind(Utc::now().naive_utc())
    .bind(rename.key)
    .bind(rename.old_name)
    .execute(pool)
    .await?
    .rows_affected()
        > 0;
    changed |= sqlx::query(
        "UPDATE workbench_apps SET description = ?, keywords = ?, updated_at = ?
         WHERE app_key = ? AND description = ?",
    )
    .bind(app.description)
    .bind(keywords)
    .bind(Utc::now().naive_utc())
    .bind(rename.key)
    .bind(rename.old_description)
    .execute(pool)
    .await?
    .rows_affected()
        > 0;
    Ok(changed)
}

/// 记下登记过的项；之前没有登记过时返回 true。
async fn claim_seed(pool: &MySqlPool, key: &str) -> ServerResult<bool> {
    let result =
        sqlx::query("INSERT IGNORE INTO workbench_seeds (seed_key, created_at) VALUES (?, ?)")
            .bind(key)
            .bind(Utc::now().naive_utc())
            .execute(pool)
            .await?;
    Ok(result.rows_affected() > 0)
}

async fn insert_category(pool: &MySqlPool, category: &BuiltinCategory) -> ServerResult<()> {
    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT IGNORE INTO workbench_categories (category_key, name, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(category.key)
    .bind(category.name)
    .bind(category.sort_order)
    .bind(now)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

async fn insert_app(pool: &MySqlPool, app: &BuiltinApp) -> ServerResult<()> {
    let keywords = serde_json::to_string(app.keywords).unwrap_or_else(|_| "[]".to_string());
    sqlx::query(
        "INSERT IGNORE INTO workbench_apps
           (app_key, kind, name, description, keywords, category_key, icon, color, sort_order,
            featured, published, min_client_version, updated_at, updated_by)
         VALUES (?, 'builtin', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL)",
    )
    .bind(app.key)
    .bind(app.name)
    .bind(app.description)
    .bind(keywords)
    .bind(app.category)
    .bind(app.icon)
    .bind(app.color)
    .bind(app.sort_order)
    .bind(app.featured)
    .bind(app.default_published)
    .bind(app.since_version)
    .bind(Utc::now().naive_utc())
    .execute(pool)
    .await?;
    Ok(())
}

/// 首次启动检查是否存在 `role = 'admin'` 的账号；若不存在则自动创建。
pub async fn ensure_initial_admin(pool: &MySqlPool, config: &ServerConfig) -> ServerResult<()> {
    let count: i64 = sqlx::query("SELECT COUNT(*) AS cnt FROM users WHERE role = 'admin'")
        .fetch_one(pool)
        .await?
        .try_get("cnt")?;

    if count > 0 {
        return Ok(());
    }

    let username = validate_username(&config.init_admin_username)?;
    let (password, generated) = match &config.init_admin_password {
        Some(pw) if !pw.is_empty() => (pw.clone(), false),
        _ => (generate_random_password(16), true),
    };
    let password_hash = hash_password(&password)?;
    let user_id = Uuid::new_v4().to_string();

    sqlx::query(
        "INSERT INTO users (id, username, nickname, password_hash, role, status, must_change_password)
         VALUES (?, ?, ?, ?, 'admin', 1, ?)",
    )
    .bind(&user_id)
    .bind(&username)
    .bind("管理员")
    .bind(&password_hash)
    .bind(if generated { 1 } else { 0 })
    .execute(pool)
    .await?;

    if generated {
        tracing::warn!(
            username = %username,
            initial_password = %password,
            "已自动创建初始管理员账号（此随机密码仅在首次启动日志中打印一次，请妥善保存并在登录后及时修改）"
        );
    } else {
        tracing::info!(username = %username, "已根据环境变量创建初始管理员账号");
    }

    Ok(())
}
