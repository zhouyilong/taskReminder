//! 后台概览与审计日志查询。

use axum::{
    extract::{Query, State},
    Json,
};
use chrono::{Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use sqlx::{MySql, QueryBuilder, Row};
use task_reminder_core::console::{AdminOverview, AuditLogEntry, OverviewRelease, PagedResponse};
use task_reminder_core::permissions;
use task_reminder_core::protocol::SCHEMA_VERSION;

use crate::audit::parse_summary;
use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::routes::auth::format_utc_datetime;
use crate::routes::{clamp_page, DEFAULT_PAGE_SIZE};
use crate::state::AppState;

async fn count(state: &AppState, sql: &str) -> ServerResult<i64> {
    Ok(sqlx::query(sql)
        .fetch_one(&state.pool)
        .await?
        .try_get::<i64, _>(0)?)
}

pub async fn overview(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<AdminOverview>> {
    auth.require(permissions::CONSOLE_ACCESS)?;
    let now = Utc::now();
    let now_naive = now.naive_utc();

    let users = sqlx::query(
        "SELECT COUNT(*) AS total,
                CAST(COALESCE(SUM(status = 1), 0) AS SIGNED) AS enabled,
                CAST(COALESCE(SUM(role = 'admin'), 0) AS SIGNED) AS admins
         FROM users",
    )
    .fetch_one(&state.pool)
    .await?;
    let user_count: i64 = users.try_get("total")?;
    let enabled_user_count: i64 = users.try_get("enabled")?;
    let admin_count: i64 = users.try_get("admins")?;

    // 7 日活跃：最近 7 天登录或续期过令牌的账号。
    let active_users_7d: i64 = sqlx::query(
        "SELECT COUNT(DISTINCT user_id) AS cnt FROM user_sessions WHERE last_used_at >= ?",
    )
    .bind(now_naive - Duration::days(7))
    .fetch_one(&state.pool)
    .await?
    .try_get("cnt")?;
    let online_session_count: i64 = sqlx::query(
        "SELECT COUNT(*) AS cnt FROM user_sessions WHERE revoked_at IS NULL AND expires_at > ?",
    )
    .bind(now_naive)
    .fetch_one(&state.pool)
    .await?
    .try_get("cnt")?;

    let task_count = count(
        &state,
        "SELECT COUNT(*) FROM tasks WHERE deleted_at IS NULL",
    )
    .await?;
    let recurring_count = count(
        &state,
        "SELECT COUNT(*) FROM recurring_tasks WHERE deleted_at IS NULL",
    )
    .await?;
    let record_count = count(
        &state,
        "SELECT COUNT(*) FROM reminder_records WHERE deleted_at IS NULL",
    )
    .await?;

    // 每个平台各取最新一条。不能只看最近几条：一个平台连续发版会把另一个平台挤掉。
    let release_rows = sqlx::query(
        "SELECT r.version, r.platform, r.published_at FROM app_releases r
         WHERE r.is_published = 1
         ORDER BY r.published_at DESC",
    )
    .fetch_all(&state.pool)
    .await?;
    let mut latest_releases: Vec<OverviewRelease> = Vec::new();
    for row in &release_rows {
        let platform: String = row.try_get("platform")?;
        if latest_releases.iter().any(|r| r.platform == platform) {
            continue;
        }
        let published_at: NaiveDateTime = row.try_get("published_at")?;
        latest_releases.push(OverviewRelease {
            version: row.try_get("version")?,
            platform,
            published_at: format_utc_datetime(published_at),
        });
    }

    Ok(Json(AdminOverview {
        server_version: env!("CARGO_PKG_VERSION").to_string(),
        schema_version: SCHEMA_VERSION.to_string(),
        started_at: state.started_at.to_rfc3339(),
        uptime_seconds: (now - state.started_at).num_seconds().max(0),
        data_access_enabled: state.config.admin_data_access_enabled,
        business_timezone: state.config.business_timezone.name().to_string(),
        user_count,
        enabled_user_count,
        disabled_user_count: user_count - enabled_user_count,
        admin_count,
        active_users_7d,
        online_session_count,
        task_count,
        recurring_count,
        record_count,
        latest_releases,
        inventory: if state.config.inventory_enabled {
            Some(crate::routes::inventory::admin_stats(&state.pool).await?)
        } else {
            None
        },
        reading: if state.config.reading_enabled {
            Some(crate::routes::reading::admin_stats(&state.pool).await?)
        } else {
            None
        },
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditQuery {
    pub actor: Option<String>,
    pub target_user_id: Option<String>,
    /// 操作类型前缀，如 `user.`、`data.task.update`。
    pub action: Option<String>,
    /// RFC 3339 或 `YYYY-MM-DDTHH:MM[:SS]`（按 UTC 解释）。
    pub from: Option<String>,
    pub to: Option<String>,
    pub page: Option<i64>,
    pub page_size: Option<i64>,
}

fn parse_query_time(value: &str) -> ServerResult<NaiveDateTime> {
    let value = value.trim();
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(value) {
        return Ok(dt.naive_utc());
    }
    task_reminder_core::lww::parse_business_datetime(value)
        .or_else(|| {
            chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
        })
        .ok_or_else(|| ServerError::BadRequest(format!("无法解析时间：{}", value)))
}

pub async fn audit_logs(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<AuditQuery>,
) -> ServerResult<Json<PagedResponse<AuditLogEntry>>> {
    auth.require(permissions::AUDIT_VIEW)?;
    let (page, page_size) =
        clamp_page(query.page.or(Some(1)), query.page_size).unwrap_or((1, DEFAULT_PAGE_SIZE));

    let from = query
        .from
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .map(parse_query_time)
        .transpose()?;
    let to = query
        .to
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .map(parse_query_time)
        .transpose()?;

    let push_filters = |qb: &mut QueryBuilder<'_, MySql>| {
        qb.push(" WHERE 1 = 1");
        if let Some(actor) = query
            .actor
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            qb.push(" AND (a.actor_username = ")
                .push_bind(actor.to_string())
                .push(" OR a.actor_user_id = ")
                .push_bind(actor.to_string())
                .push(")");
        }
        if let Some(target) = query
            .target_user_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            qb.push(" AND a.target_user_id = ")
                .push_bind(target.to_string());
        }
        if let Some(action) = query
            .action
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            qb.push(" AND a.action LIKE ")
                .push_bind(format!("{}%", crate::routes::admin::escape_like(action)));
        }
        if let Some(from) = from {
            qb.push(" AND a.created_at >= ").push_bind(from);
        }
        if let Some(to) = to {
            qb.push(" AND a.created_at < ").push_bind(to);
        }
    };

    let mut count_qb = QueryBuilder::<MySql>::new("SELECT COUNT(*) AS cnt FROM audit_logs a");
    push_filters(&mut count_qb);
    let total: i64 = count_qb
        .build()
        .fetch_one(&state.pool)
        .await?
        .try_get("cnt")?;

    let mut qb = QueryBuilder::<MySql>::new(
        "SELECT a.id, a.actor_user_id, a.actor_username, a.action, a.target_type, a.target_user_id,
                tu.username AS target_username, a.target_id, CAST(a.summary AS CHAR) AS summary,
                a.ip, a.user_agent, a.created_at
         FROM audit_logs a LEFT JOIN users tu ON tu.id = a.target_user_id",
    );
    push_filters(&mut qb);
    qb.push(" ORDER BY a.created_at DESC, a.id DESC LIMIT ")
        .push_bind(page_size)
        .push(" OFFSET ")
        .push_bind((page - 1) * page_size);
    let rows = qb.build().fetch_all(&state.pool).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let created_at: NaiveDateTime = row.try_get("created_at")?;
        items.push(AuditLogEntry {
            id: row.try_get("id")?,
            actor_user_id: row.try_get("actor_user_id")?,
            actor_username: row.try_get("actor_username")?,
            action: row.try_get("action")?,
            target_type: row.try_get("target_type")?,
            target_user_id: row.try_get("target_user_id")?,
            target_username: row.try_get("target_username")?,
            target_id: row.try_get("target_id")?,
            summary: parse_summary(row, "summary"),
            ip: row.try_get("ip")?,
            user_agent: row.try_get("user_agent")?,
            created_at: format_utc_datetime(created_at),
        });
    }
    Ok(Json(PagedResponse {
        items,
        total,
        page,
        page_size,
    }))
}
