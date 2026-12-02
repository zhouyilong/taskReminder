//! 后台操作审计日志：写入、合并查看类记录与按保留期清理。

use chrono::{Duration, Utc};
use serde_json::Value;
use sqlx::{MySql, MySqlPool, Row};

use crate::auth::{AuthUser, ClientMeta};

/// 一条待写入的审计事件。
#[derive(Clone, Debug, Default)]
pub struct AuditEvent {
    pub actor_user_id: Option<String>,
    pub actor_username: String,
    pub action: String,
    pub target_type: String,
    pub target_user_id: Option<String>,
    pub target_id: Option<String>,
    pub summary: Option<Value>,
    pub ip: String,
    pub user_agent: String,
}

impl AuditEvent {
    pub fn new(actor: &AuthUser, client: &ClientMeta, action: &str) -> Self {
        Self {
            actor_user_id: Some(actor.user_id.clone()),
            actor_username: actor.username.clone(),
            action: action.to_string(),
            ip: client.ip.clone(),
            user_agent: client.user_agent.clone(),
            ..Self::default()
        }
    }

    /// 无登录主体的事件（如发布令牌操作、登录失败）。
    pub fn anonymous(actor_username: &str, client: &ClientMeta, action: &str) -> Self {
        Self {
            actor_username: actor_username.chars().take(64).collect(),
            action: action.to_string(),
            ip: client.ip.clone(),
            user_agent: client.user_agent.clone(),
            ..Self::default()
        }
    }

    pub fn target(mut self, target_type: &str, target_id: Option<&str>) -> Self {
        self.target_type = target_type.to_string();
        self.target_id = target_id.map(|id| id.chars().take(64).collect());
        self
    }

    pub fn target_user(mut self, user_id: &str) -> Self {
        self.target_user_id = Some(user_id.to_string());
        self
    }

    pub fn summary(mut self, summary: Value) -> Self {
        self.summary = Some(summary);
        self
    }
}

/// 在给定执行器（连接池或事务）中写入审计日志。
pub async fn write<'e, E>(executor: E, event: &AuditEvent) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let summary = event.summary.as_ref().map(Value::to_string);
    sqlx::query(
        "INSERT INTO audit_logs
           (actor_user_id, actor_username, action, target_type, target_user_id, target_id, summary, ip, user_agent)
         VALUES (?, ?, ?, ?, ?, ?, CAST(? AS JSON), ?, ?)",
    )
    .bind(&event.actor_user_id)
    .bind(&event.actor_username)
    .bind(&event.action)
    .bind(&event.target_type)
    .bind(&event.target_user_id)
    .bind(&event.target_id)
    .bind(summary)
    .bind(&event.ip)
    .bind(&event.user_agent)
    .execute(executor)
    .await?;
    Ok(())
}

/// 尽力写入（失败只记日志，不影响已经完成的业务操作）。
pub async fn record(pool: &MySqlPool, event: AuditEvent) {
    if let Err(err) = write(pool, &event).await {
        tracing::error!(error = %err, action = %event.action, "写入审计日志失败");
    }
}

/// 查看类事件合并：同一操作者对同一目标账号在 `window_minutes` 内只记录一次。
pub async fn record_view_merged(pool: &MySqlPool, event: AuditEvent, window_minutes: i64) {
    let since = Utc::now().naive_utc() - Duration::minutes(window_minutes);
    let exists = sqlx::query(
        "SELECT id FROM audit_logs
         WHERE actor_user_id <=> ? AND target_user_id <=> ? AND action = ? AND created_at >= ?
         LIMIT 1",
    )
    .bind(&event.actor_user_id)
    .bind(&event.target_user_id)
    .bind(&event.action)
    .bind(since)
    .fetch_optional(pool)
    .await;
    match exists {
        Ok(Some(_)) => {}
        Ok(None) => record(pool, event).await,
        Err(err) => tracing::error!(error = %err, "查询审计日志失败"),
    }
}

/// 删除超过保留期的审计日志，返回删除条数。
pub async fn purge_expired(pool: &MySqlPool, retention_days: i64) -> Result<u64, sqlx::Error> {
    let cutoff = Utc::now().naive_utc() - Duration::days(retention_days);
    let result = sqlx::query("DELETE FROM audit_logs WHERE created_at < ?")
        .bind(cutoff)
        .execute(pool)
        .await?;
    Ok(result.rows_affected())
}

/// 后台每日清理任务（服务启动时立即执行一次）。
pub fn spawn_retention_task(pool: MySqlPool, retention_days: i64) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(24 * 60 * 60));
        loop {
            interval.tick().await;
            match purge_expired(&pool, retention_days).await {
                Ok(0) => {}
                Ok(n) => tracing::info!(deleted = n, "已清理过期审计日志"),
                Err(err) => tracing::error!(error = %err, "清理过期审计日志失败"),
            }
        }
    });
}

/// 读取 `audit_logs.summary`（`CAST(summary AS CHAR)`）。
pub fn parse_summary(row: &sqlx::mysql::MySqlRow, column: &str) -> Option<Value> {
    row.try_get::<Option<String>, _>(column)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
}
