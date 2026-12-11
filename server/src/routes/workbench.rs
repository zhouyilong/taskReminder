//! 工作台（v3.2.8）：客户端拉取已上架的子应用目录、保存常用应用；后台上架 / 下架与修改展示信息。
//!
//! 每次后台改动都在同一事务里把 `workbench_meta.catalog_version` 加一，提交后经 SSE `workbench`
//! 事件通知全部在线账号重新拉取目录，并写审计日志。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{NaiveDateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use sqlx::{mysql::MySqlRow, MySql, QueryBuilder, Row};
use task_reminder_core::permissions;
use task_reminder_core::workbench::{
    find_builtin_app, normalize_app_description, normalize_app_name, normalize_category_name,
    normalize_favorites, normalize_keywords, normalize_min_version, validate_app_key,
    validate_category_key, validate_color, validate_icon, AdminWorkbenchApp,
    AdminWorkbenchAppPatch, AdminWorkbenchCategory, AdminWorkbenchCategoryInput,
    AdminWorkbenchStatusRequest, AdminWorkbenchStatusResponse, WorkbenchAppInfo, WorkbenchCatalog,
    WorkbenchCategory, WorkbenchEventPayload, WorkbenchPrefs, WorkbenchPrefsUpdate, MAX_FAVORITES,
};

use crate::audit::{self, AuditEvent};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::routes::auth::format_utc_datetime;
use crate::state::AppState;

/// 一次批量上架 / 下架的上限。
const MAX_BATCH: usize = 100;

const APP_COLUMNS: &str = "app_key, kind, name, description, CAST(keywords AS CHAR) AS keywords,
     category_key, icon, color, sort_order, featured, published, min_client_version, updated_at, updated_by";

fn app_from_row(row: &MySqlRow) -> ServerResult<AdminWorkbenchApp> {
    let key: String = row.try_get("app_key")?;
    let keywords: Option<String> = row.try_get("keywords")?;
    let updated_at: NaiveDateTime = row.try_get("updated_at")?;
    Ok(AdminWorkbenchApp {
        builtin: find_builtin_app(&key).is_some(),
        info: WorkbenchAppInfo {
            key,
            kind: row.try_get("kind")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            keywords: keywords
                .and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_default(),
            category: row.try_get("category_key")?,
            icon: row.try_get("icon")?,
            color: row.try_get("color")?,
            sort_order: row.try_get("sort_order")?,
            featured: row.try_get::<bool, _>("featured")?,
            min_client_version: row.try_get("min_client_version")?,
        },
        published: row.try_get::<bool, _>("published")?,
        updated_at: format_utc_datetime(updated_at),
        updated_by: row.try_get("updated_by")?,
    })
}

async fn catalog_version<'e, E>(executor: E) -> ServerResult<i64>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let version: Option<i64> =
        sqlx::query_scalar("SELECT catalog_version FROM workbench_meta WHERE id = 1")
            .fetch_optional(executor)
            .await?;
    Ok(version.unwrap_or(0))
}

/// 目录版本加一并返回新版本（须在写操作的事务里调用）。
async fn bump_version(tx: &mut sqlx::Transaction<'_, MySql>) -> ServerResult<i64> {
    sqlx::query(
        "INSERT INTO workbench_meta (id, catalog_version) VALUES (1, 2)
         ON DUPLICATE KEY UPDATE catalog_version = catalog_version + 1",
    )
    .execute(&mut **tx)
    .await?;
    catalog_version(&mut **tx).await
}

fn notify(state: &AppState, catalog_version: i64) {
    state
        .events
        .publish_all(ServerEvent::Workbench(WorkbenchEventPayload {
            catalog_version,
        }));
}

async fn load_categories(state: &AppState) -> ServerResult<Vec<AdminWorkbenchCategory>> {
    let rows = sqlx::query(
        "SELECT c.category_key, c.name, c.sort_order,
                (SELECT COUNT(*) FROM workbench_apps a WHERE a.category_key = c.category_key) AS app_count
         FROM workbench_categories c
         ORDER BY c.sort_order, c.category_key",
    )
    .fetch_all(&state.pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(AdminWorkbenchCategory {
                key: row.try_get("category_key")?,
                name: row.try_get("name")?,
                sort_order: row.try_get("sort_order")?,
                app_count: row.try_get("app_count")?,
            })
        })
        .collect()
}

/// `GET /workbench/catalog`：已上架的应用与分类（客户端再按本机代码与版本过滤）。
pub async fn catalog(
    State(state): State<AppState>,
    _auth: AuthUser,
) -> ServerResult<Json<WorkbenchCatalog>> {
    let version = catalog_version(&state.pool).await?;
    let rows = sqlx::query(&format!(
        "SELECT {APP_COLUMNS} FROM workbench_apps WHERE published = 1 ORDER BY sort_order, app_key"
    ))
    .fetch_all(&state.pool)
    .await?;
    let apps = rows
        .iter()
        .map(|row| app_from_row(row).map(|app| app.info))
        .collect::<ServerResult<Vec<_>>>()?;
    let categories = load_categories(&state)
        .await?
        .into_iter()
        .map(|category| WorkbenchCategory {
            key: category.key,
            name: category.name,
            sort_order: category.sort_order,
        })
        .collect();
    Ok(Json(WorkbenchCatalog {
        catalog_version: version,
        categories,
        apps,
    }))
}

/// 从未保存过常用的账号：已上架的推荐应用。
async fn featured_keys(state: &AppState) -> ServerResult<Vec<String>> {
    let keys: Vec<String> = sqlx::query_scalar(
        "SELECT app_key FROM workbench_apps WHERE published = 1 AND featured = 1
         ORDER BY sort_order, app_key LIMIT ?",
    )
    .bind(MAX_FAVORITES as i64)
    .fetch_all(&state.pool)
    .await?;
    Ok(keys)
}

/// `GET /workbench/prefs`
pub async fn get_prefs(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<WorkbenchPrefs>> {
    let row = sqlx::query(
        "SELECT CAST(favorites AS CHAR) AS favorites, updated_at FROM workbench_prefs WHERE user_id = ?",
    )
    .bind(&auth.user_id)
    .fetch_optional(&state.pool)
    .await?;
    match row {
        Some(row) => {
            let text: String = row.try_get("favorites")?;
            let favorites: Vec<String> = serde_json::from_str(&text).unwrap_or_default();
            let updated_at: NaiveDateTime = row.try_get("updated_at")?;
            Ok(Json(WorkbenchPrefs {
                favorites: normalize_favorites(&favorites),
                updated_at: Some(format_utc_datetime(updated_at)),
            }))
        }
        None => Ok(Json(WorkbenchPrefs {
            favorites: featured_keys(&state).await?,
            updated_at: None,
        })),
    }
}

/// `PUT /workbench/prefs`：整体覆盖（后写为准）。下架的应用也保留，重新上架后自动回来。
pub async fn put_prefs(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<WorkbenchPrefsUpdate>,
) -> ServerResult<Json<WorkbenchPrefs>> {
    let favorites = normalize_favorites(&body.favorites);
    let now = Utc::now().naive_utc();
    let text = serde_json::to_string(&favorites).unwrap_or_else(|_| "[]".to_string());
    sqlx::query(
        "INSERT INTO workbench_prefs (user_id, favorites, updated_at) VALUES (?, ?, ?)
         ON DUPLICATE KEY UPDATE favorites = VALUES(favorites), updated_at = VALUES(updated_at)",
    )
    .bind(&auth.user_id)
    .bind(&text)
    .bind(now)
    .execute(&state.pool)
    .await?;
    Ok(Json(WorkbenchPrefs {
        favorites,
        updated_at: Some(format_utc_datetime(now)),
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminAppQuery {
    /// `published` / `unlisted`；空为全部。
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    category: Option<String>,
    /// 名称、key 或关键词。
    #[serde(default)]
    q: Option<String>,
}

/// `GET /admin/workbench/apps`
pub async fn admin_list_apps(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(query): Query<AdminAppQuery>,
) -> ServerResult<Json<Vec<AdminWorkbenchApp>>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {APP_COLUMNS} FROM workbench_apps WHERE 1 = 1"
    ));
    match query.status.as_deref() {
        Some("published") => {
            qb.push(" AND published = 1");
        }
        Some("unlisted") => {
            qb.push(" AND published = 0");
        }
        _ => {}
    }
    if let Some(category) = query.category.as_deref().filter(|c| !c.is_empty()) {
        qb.push(" AND category_key = ")
            .push_bind(category.to_string());
    }
    if let Some(keyword) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        let pattern = task_reminder_core::chat::like_pattern(keyword);
        qb.push(" AND (name LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '!' OR app_key LIKE ")
            .push_bind(pattern.clone())
            .push(" ESCAPE '!' OR CAST(keywords AS CHAR) LIKE ")
            .push_bind(pattern)
            .push(" ESCAPE '!')");
    }
    qb.push(" ORDER BY sort_order, app_key");
    let rows = qb.build().fetch_all(&state.pool).await?;
    let apps = rows
        .iter()
        .map(app_from_row)
        .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(apps))
}

async fn lock_app(
    tx: &mut sqlx::Transaction<'_, MySql>,
    key: &str,
) -> ServerResult<AdminWorkbenchApp> {
    let row = sqlx::query(&format!(
        "SELECT {APP_COLUMNS} FROM workbench_apps WHERE app_key = ? FOR UPDATE"
    ))
    .bind(key)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(|| ServerError::NotFound("应用不存在".to_string()))?;
    app_from_row(&row)
}

async fn category_exists(tx: &mut sqlx::Transaction<'_, MySql>, key: &str) -> ServerResult<bool> {
    let found: Option<i64> =
        sqlx::query_scalar("SELECT 1 FROM workbench_categories WHERE category_key = ?")
            .bind(key)
            .fetch_optional(&mut **tx)
            .await?;
    Ok(found.is_some())
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::BadRequest(message.into())
}

/// `PATCH /admin/workbench/apps/{key}`
pub async fn admin_update_app(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(key): Path<String>,
    Json(patch): Json<AdminWorkbenchAppPatch>,
) -> ServerResult<Json<AdminWorkbenchApp>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let key = validate_app_key(&key).map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let current = lock_app(&mut tx, &key).await?;
    if let Some(expected) = patch.expected_updated_at.as_deref() {
        if expected != current.updated_at {
            return Err(ServerError::Conflict(
                "该应用已被其他人修改，请刷新后重试".to_string(),
            ));
        }
    }
    let mut next = current.clone();
    if let Some(name) = patch.name.as_deref() {
        next.info.name = normalize_app_name(name).map_err(bad)?;
    }
    if let Some(description) = patch.description.as_deref() {
        next.info.description = normalize_app_description(description).map_err(bad)?;
    }
    if let Some(keywords) = patch.keywords.as_deref() {
        next.info.keywords = normalize_keywords(keywords).map_err(bad)?;
    }
    if let Some(category) = patch.category.as_deref() {
        let category = validate_category_key(category).map_err(bad)?;
        if !category_exists(&mut tx, &category).await? {
            return Err(bad("分类不存在"));
        }
        next.info.category = category;
    }
    if let Some(icon) = patch.icon.as_deref() {
        next.info.icon = validate_icon(icon).map_err(bad)?;
    }
    if let Some(color) = patch.color.as_deref() {
        next.info.color = validate_color(color).map_err(bad)?;
    }
    if let Some(sort_order) = patch.sort_order {
        next.info.sort_order = sort_order.clamp(-9999, 9999);
    }
    if let Some(featured) = patch.featured {
        next.info.featured = featured;
    }
    if let Some(published) = patch.published {
        next.published = published;
    }
    if let Some(version) = patch.min_client_version.as_deref() {
        next.info.min_client_version = normalize_min_version(version).map_err(bad)?;
    }
    if next == current {
        tx.rollback().await?;
        return Ok(Json(current));
    }
    let now = Utc::now().naive_utc();
    sqlx::query(
        "UPDATE workbench_apps
         SET name = ?, description = ?, keywords = ?, category_key = ?, icon = ?, color = ?,
             sort_order = ?, featured = ?, published = ?, min_client_version = ?,
             updated_at = ?, updated_by = ?
         WHERE app_key = ?",
    )
    .bind(&next.info.name)
    .bind(&next.info.description)
    .bind(serde_json::to_string(&next.info.keywords).unwrap_or_else(|_| "[]".to_string()))
    .bind(&next.info.category)
    .bind(&next.info.icon)
    .bind(&next.info.color)
    .bind(next.info.sort_order)
    .bind(next.info.featured)
    .bind(next.published)
    .bind(&next.info.min_client_version)
    .bind(now)
    .bind(&auth.username)
    .bind(&key)
    .execute(&mut *tx)
    .await?;
    let version = bump_version(&mut tx).await?;
    let updated = lock_app(&mut tx, &key).await?;
    tx.commit().await?;
    notify(&state, version);

    let status_changed = current.published != updated.published;
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "workbench.app_update")
            .target("workbench_app", Some(&key))
            .summary(json!({
                "name": updated.info.name,
                "published": updated.published,
                "statusChanged": status_changed,
                "changes": changed_fields(&current, &updated),
            })),
    )
    .await;
    Ok(Json(updated))
}

fn changed_fields(before: &AdminWorkbenchApp, after: &AdminWorkbenchApp) -> Vec<&'static str> {
    let (a, b) = (&before.info, &after.info);
    let mut fields = Vec::new();
    let checks: [(&'static str, bool); 10] = [
        ("name", a.name != b.name),
        ("description", a.description != b.description),
        ("keywords", a.keywords != b.keywords),
        ("category", a.category != b.category),
        ("icon", a.icon != b.icon),
        ("color", a.color != b.color),
        ("sortOrder", a.sort_order != b.sort_order),
        ("featured", a.featured != b.featured),
        (
            "minClientVersion",
            a.min_client_version != b.min_client_version,
        ),
        ("published", before.published != after.published),
    ];
    for (name, changed) in checks {
        if changed {
            fields.push(name);
        }
    }
    fields
}

/// `POST /admin/workbench/apps/status`：批量上架 / 下架。
pub async fn admin_set_status(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Json(body): Json<AdminWorkbenchStatusRequest>,
) -> ServerResult<Json<AdminWorkbenchStatusResponse>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let mut keys: Vec<String> = Vec::new();
    for key in &body.keys {
        let key = validate_app_key(key).map_err(bad)?;
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    if keys.is_empty() {
        return Err(bad("请选择应用"));
    }
    if keys.len() > MAX_BATCH {
        return Err(bad(format!("一次最多 {MAX_BATCH} 个应用")));
    }
    let mut tx = state.pool.begin().await?;
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new("UPDATE workbench_apps SET published = ");
    qb.push_bind(body.published)
        .push(", updated_at = ")
        .push_bind(Utc::now().naive_utc())
        .push(", updated_by = ")
        .push_bind(auth.username.clone())
        .push(" WHERE published <> ")
        .push_bind(body.published)
        .push(" AND app_key IN (");
    let mut separated = qb.separated(", ");
    for key in &keys {
        separated.push_bind(key.clone());
    }
    separated.push_unseparated(")");
    let changed = qb.build().execute(&mut *tx).await?.rows_affected();
    let version = if changed > 0 {
        bump_version(&mut tx).await?
    } else {
        catalog_version(&mut *tx).await?
    };
    tx.commit().await?;
    if changed > 0 {
        notify(&state, version);
        audit::record(
            &state.pool,
            AuditEvent::new(&auth, &client, "workbench.app_status")
                .target("workbench_app", keys.first().map(String::as_str))
                .summary(json!({
                    "keys": keys,
                    "published": body.published,
                    "changed": changed,
                })),
        )
        .await;
    }
    Ok(Json(AdminWorkbenchStatusResponse {
        changed,
        catalog_version: version,
    }))
}

/// `GET /admin/workbench/categories`
pub async fn admin_list_categories(
    State(state): State<AppState>,
    auth: AuthUser,
) -> ServerResult<Json<Vec<AdminWorkbenchCategory>>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    Ok(Json(load_categories(&state).await?))
}

async fn find_category(state: &AppState, key: &str) -> ServerResult<AdminWorkbenchCategory> {
    load_categories(state)
        .await?
        .into_iter()
        .find(|category| category.key == key)
        .ok_or_else(|| ServerError::NotFound("分类不存在".to_string()))
}

/// `POST /admin/workbench/categories`
pub async fn admin_create_category(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Json(input): Json<AdminWorkbenchCategoryInput>,
) -> ServerResult<Json<AdminWorkbenchCategory>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let key = validate_category_key(input.key.as_deref().unwrap_or("")).map_err(bad)?;
    let name = normalize_category_name(input.name.as_deref().unwrap_or("")).map_err(bad)?;
    let sort_order = input.sort_order.unwrap_or(100).clamp(-9999, 9999);
    let mut tx = state.pool.begin().await?;
    if category_exists(&mut tx, &key).await? {
        return Err(ServerError::Conflict("分类标识已存在".to_string()));
    }
    let now = Utc::now().naive_utc();
    sqlx::query(
        "INSERT INTO workbench_categories (category_key, name, sort_order, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&key)
    .bind(&name)
    .bind(sort_order)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let version = bump_version(&mut tx).await?;
    tx.commit().await?;
    notify(&state, version);
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "workbench.category_create")
            .target("workbench_category", Some(&key))
            .summary(json!({ "name": name, "sortOrder": sort_order })),
    )
    .await;
    Ok(Json(find_category(&state, &key).await?))
}

/// `PATCH /admin/workbench/categories/{key}`
pub async fn admin_update_category(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(key): Path<String>,
    Json(input): Json<AdminWorkbenchCategoryInput>,
) -> ServerResult<Json<AdminWorkbenchCategory>> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let key = validate_category_key(&key).map_err(bad)?;
    let current = find_category(&state, &key).await?;
    let name = match input.name.as_deref() {
        Some(name) => normalize_category_name(name).map_err(bad)?,
        None => current.name.clone(),
    };
    let sort_order = input
        .sort_order
        .map(|v| v.clamp(-9999, 9999))
        .unwrap_or(current.sort_order);
    if name == current.name && sort_order == current.sort_order {
        return Ok(Json(current));
    }
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE workbench_categories SET name = ?, sort_order = ?, updated_at = ? WHERE category_key = ?",
    )
    .bind(&name)
    .bind(sort_order)
    .bind(Utc::now().naive_utc())
    .bind(&key)
    .execute(&mut *tx)
    .await?;
    let version = bump_version(&mut tx).await?;
    tx.commit().await?;
    notify(&state, version);
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "workbench.category_update")
            .target("workbench_category", Some(&key))
            .summary(json!({ "name": name, "sortOrder": sort_order })),
    )
    .await;
    Ok(Json(find_category(&state, &key).await?))
}

/// `DELETE /admin/workbench/categories/{key}`：分类下还有应用时拒绝。
pub async fn admin_delete_category(
    State(state): State<AppState>,
    auth: AuthUser,
    client: ClientMeta,
    Path(key): Path<String>,
) -> ServerResult<StatusCode> {
    auth.require(permissions::WORKBENCH_MANAGE)?;
    let key = validate_category_key(&key).map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    if !category_exists(&mut tx, &key).await? {
        return Err(ServerError::NotFound("分类不存在".to_string()));
    }
    let used: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM workbench_apps WHERE category_key = ? FOR UPDATE")
            .bind(&key)
            .fetch_one(&mut *tx)
            .await?;
    if used > 0 {
        return Err(ServerError::Conflict(format!(
            "该分类下还有 {used} 个应用，请先把它们移到其他分类"
        )));
    }
    sqlx::query("DELETE FROM workbench_categories WHERE category_key = ?")
        .bind(&key)
        .execute(&mut *tx)
        .await?;
    let version = bump_version(&mut tx).await?;
    tx.commit().await?;
    notify(&state, version);
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "workbench.category_delete")
            .target("workbench_category", Some(&key)),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}
