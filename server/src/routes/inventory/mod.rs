//! 物品管理（v3.2.9）：个人 / 家庭空间、成员与邀请、位置、分类、物品、照片与动态。
//!
//! - 每个接口都先校验空间成员身份（非成员一律 404）；`INVENTORY_ENABLED=false` 时整体返回 403。
//! - 写操作在事务里锁住空间行并把 `seq` 加一，改动的每一行写上新序号，同时写一条或多条动态；
//!   提交后经 SSE `event: inventory` 通知该空间的全部成员，客户端按 `changes?after=` 补拉。
//! - 删除只写墓碑（`deleted_at`）；回收站“永久删除”写 `purged_at`；保留期后由清理任务物理删除，
//!   并把 `min_seq` 推进到被删墓碑的最大序号（更早的游标返回 410，客户端重新加载快照）。

mod data;
mod files;
mod maintenance;
mod spaces;

use std::collections::HashMap;

use axum::{extract::FromRequestParts, http::request::Parts};
use chrono::{DateTime, NaiveDate, NaiveDateTime, SecondsFormat, Utc};
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, QueryBuilder, Row, Transaction};
use task_reminder_core::inventory::{
    location_path, InventoryCategory, InventoryEventPayload, InventoryItem, InventoryLocation,
    InventoryMember, InventoryPhoto, InventorySpace, ROLE_OWNER, SPACE_PERSONAL,
};

use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::state::AppState;

pub use data::{
    activities, batch_items, changes, create_category, create_item, create_location,
    create_purchase, delete_category, delete_items, delete_location, delete_purchases,
    mark_not_bought, purge_trash, receive_purchases, restore_items, restore_locations,
    send_to_family, snapshot, transfer_items, trash, update_category, update_item, update_location,
    update_purchase,
};
pub(crate) use data::{family_todo_changed, notify_family_todo, FamilyTodoChange};
pub use files::{download_file, lookup_file, upload_file};
pub use maintenance::{
    admin_stats, handle_user_deleted, run_cleanup, spawn_cleanup_task, user_families,
};
pub use spaces::{
    accept_invite, cancel_invite, create_family, create_invites, decline_invite, dissolve_space,
    list_members, list_space_invites, list_spaces, remove_member, rename_space, search_users,
    transfer_owner,
};

tokio::task_local! {
    /// 本次请求的来源（请求头 `X-Client-Source`，v3.2.10）：桌面端本地接口为 `local-api`。
    static CLIENT_SOURCE: Option<String>;
}

/// 记下请求来源，供写动态时标注“经本地 AI”。挂在整个 API 路由上，开销可忽略。
pub async fn capture_client_source(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let source = request
        .headers()
        .get("x-client-source")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    CLIENT_SOURCE.scope(source, next.run(request)).await
}

/// 动态说明的来源后缀（经桌面端本地接口写入时为“ · 经本地 AI”）；阅读成长共用（v3.2.15）。
pub(crate) fn source_suffix() -> &'static str {
    let local_api = CLIENT_SOURCE
        .try_with(|source| source.as_deref() == Some("local-api"))
        .unwrap_or(false);
    if local_api {
        " · 经本地 AI"
    } else {
        ""
    }
}

/// 已登录且收纳功能开启时的请求上下文。
pub struct InventoryUser(pub AuthUser);

impl FromRequestParts<AppState> for InventoryUser {
    type Rejection = ServerError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ServerResult<Self> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if !state.config.inventory_enabled {
            return Err(ServerError::Forbidden(
                "服务端已关闭物品管理功能".to_string(),
            ));
        }
        Ok(Self(user))
    }
}

pub(crate) fn now_utc() -> NaiveDateTime {
    Utc::now().naive_utc()
}

pub(crate) fn format_time(value: NaiveDateTime) -> String {
    DateTime::<Utc>::from_naive_utc_and_offset(value, Utc)
        .to_rfc3339_opts(SecondsFormat::Millis, true)
}

fn format_date(value: Option<NaiveDate>) -> Option<String> {
    value.map(|date| date.format("%Y-%m-%d").to_string())
}

fn parse_date(value: Option<&String>) -> Option<NaiveDate> {
    value.and_then(|text| NaiveDate::parse_from_str(text, "%Y-%m-%d").ok())
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::BadRequest(message.into())
}

pub(crate) fn display_name(nickname: &str, username: &str) -> String {
    if nickname.trim().is_empty() {
        username.to_string()
    } else {
        nickname.trim().to_string()
    }
}

async fn user_display_name(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<String> {
    let row = sqlx::query("SELECT username, nickname FROM users WHERE id = ?")
        .bind(user_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(match row {
        Some(row) => display_name(
            &row.try_get::<String, _>("nickname")?,
            &row.try_get::<String, _>("username")?,
        ),
        None => "已删除账号".to_string(),
    })
}

/// 当前账号在某个空间中的身份。
#[derive(Clone, Debug)]
pub(crate) struct SpaceAccess {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub role: String,
}

impl SpaceAccess {
    fn is_personal(&self) -> bool {
        self.kind == SPACE_PERSONAL
    }

    fn require_owner(&self) -> ServerResult<()> {
        if self.is_personal() {
            return Err(bad("个人空间不支持该操作"));
        }
        if self.role != ROLE_OWNER {
            return Err(ServerError::Forbidden("只有家庭管理员可以操作".to_string()));
        }
        Ok(())
    }
}

/// 校验空间存在、未解散且当前账号是成员（否则一律 404，不暴露空间是否存在）。
pub(crate) async fn require_member<'e, E>(
    executor: E,
    user_id: &str,
    space_id: &str,
) -> ServerResult<SpaceAccess>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let row = sqlx::query(
        "SELECT s.id, s.kind, s.name, m.role
         FROM inventory_spaces s
         INNER JOIN inventory_members m ON m.space_id = s.id AND m.user_id = ?
         WHERE s.id = ? AND s.deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(space_id)
    .fetch_optional(executor)
    .await?
    .ok_or_else(|| ServerError::NotFound("空间不存在或你已不是成员".to_string()))?;
    Ok(SpaceAccess {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        role: row.try_get("role")?,
    })
}

/// 锁住空间行、把序号加一并返回新序号（须在写操作的事务里调用）。
pub(crate) async fn bump_seq(conn: &mut MySqlConnection, space_id: &str) -> ServerResult<i64> {
    let row = sqlx::query("SELECT seq, deleted_at FROM inventory_spaces WHERE id = ? FOR UPDATE")
        .bind(space_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ServerError::NotFound("空间不存在".to_string()))?;
    if row
        .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
        .is_some()
    {
        return Err(ServerError::NotFound("家庭已解散".to_string()));
    }
    let seq = row.try_get::<i64, _>("seq")? + 1;
    sqlx::query("UPDATE inventory_spaces SET seq = ?, updated_at = ? WHERE id = ?")
        .bind(seq)
        .bind(now_utc())
        .bind(space_id)
        .execute(&mut *conn)
        .await?;
    Ok(seq)
}

pub(crate) async fn member_ids<'e, E>(executor: E, space_id: &str) -> ServerResult<Vec<String>>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    Ok(
        sqlx::query_scalar("SELECT user_id FROM inventory_members WHERE space_id = ?")
            .bind(space_id)
            .fetch_all(executor)
            .await?,
    )
}

/// 通知空间的全部成员（提交事务之后调用）。
pub(crate) async fn notify_space(state: &AppState, space_id: &str, seq: i64, kind: &str) {
    match member_ids(&state.pool, space_id).await {
        Ok(ids) => notify_users(state, &ids, Some(space_id), seq, kind),
        Err(err) => tracing::warn!(error = %err, "读取收纳空间成员失败"),
    }
}

pub(crate) fn notify_users(
    state: &AppState,
    user_ids: &[String],
    space_id: Option<&str>,
    seq: i64,
    kind: &str,
) {
    state.events.publish_to_users(
        user_ids,
        ServerEvent::Inventory(InventoryEventPayload {
            space_id: space_id.map(str::to_string),
            seq,
            kind: kind.to_string(),
        }),
    );
}

/// 一条待写入的动态。
pub(crate) struct Activity<'a> {
    pub space_id: &'a str,
    pub actor_id: &'a str,
    pub actor_name: &'a str,
    pub action: &'a str,
    pub target_type: &'a str,
    pub target_id: Option<&'a str>,
    pub target_name: &'a str,
    pub summary: String,
}

pub(crate) async fn record_activity(
    conn: &mut MySqlConnection,
    activity: Activity<'_>,
) -> ServerResult<()> {
    let mut summary: String = activity.summary.chars().take(470).collect();
    summary.push_str(source_suffix());
    let target_name: String = activity.target_name.chars().take(150).collect();
    sqlx::query(
        "INSERT INTO inventory_activities
           (space_id, actor_id, actor_name, action, target_type, target_id, target_name, summary, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(activity.space_id)
    .bind(activity.actor_id)
    .bind(activity.actor_name)
    .bind(activity.action)
    .bind(activity.target_type)
    .bind(activity.target_id)
    .bind(target_name)
    .bind(summary)
    .bind(now_utc())
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---------- 行读取 ----------

pub(crate) const LOCATION_COLUMNS: &str = "id, parent_id, name, kind, note, sort_order, seq, created_by, updated_by, created_at, updated_at, deleted_at";
pub(crate) const CATEGORY_COLUMNS: &str = "id, name, icon, sort_order, seq, deleted_at";
pub(crate) const ITEM_COLUMNS: &str = "id, location_id, category_id, name, quantity, unit, min_quantity, owner_user_id, status,
     CAST(tags AS CHAR) AS tags, purchase_date, price, expire_date, warranty_until, lent_to, lent_due, note,
     CAST(photos AS CHAR) AS photos, seq, created_by, updated_by, created_at, updated_at, deleted_at";

pub(crate) fn location_from_row(row: &MySqlRow) -> ServerResult<InventoryLocation> {
    Ok(InventoryLocation {
        id: row.try_get("id")?,
        parent_id: row.try_get("parent_id")?,
        name: row.try_get("name")?,
        kind: row.try_get("kind")?,
        note: row.try_get("note")?,
        sort_order: row.try_get("sort_order")?,
        seq: row.try_get("seq")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
        deleted_at: row
            .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
            .map(format_time),
    })
}

pub(crate) fn category_from_row(row: &MySqlRow) -> ServerResult<InventoryCategory> {
    Ok(InventoryCategory {
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        icon: row.try_get("icon")?,
        sort_order: row.try_get("sort_order")?,
        seq: row.try_get("seq")?,
        deleted_at: row
            .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
            .map(format_time),
    })
}

fn json_list<T: serde::de::DeserializeOwned>(row: &MySqlRow, column: &str) -> ServerResult<Vec<T>> {
    let text: Option<String> = row.try_get(column)?;
    Ok(text
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

pub(crate) fn item_from_row(row: &MySqlRow) -> ServerResult<InventoryItem> {
    Ok(InventoryItem {
        id: row.try_get("id")?,
        location_id: row.try_get("location_id")?,
        category_id: row.try_get("category_id")?,
        name: row.try_get("name")?,
        quantity: row.try_get("quantity")?,
        unit: row.try_get("unit")?,
        min_quantity: row.try_get("min_quantity")?,
        owner_user_id: row.try_get("owner_user_id")?,
        status: row.try_get("status")?,
        tags: json_list(row, "tags")?,
        purchase_date: format_date(row.try_get("purchase_date")?),
        price: row.try_get("price")?,
        expire_date: format_date(row.try_get("expire_date")?),
        warranty_until: format_date(row.try_get("warranty_until")?),
        lent_to: row.try_get("lent_to")?,
        lent_due: format_date(row.try_get("lent_due")?),
        note: row
            .try_get::<Option<String>, _>("note")?
            .unwrap_or_default(),
        photos: json_list::<InventoryPhoto>(row, "photos")?,
        seq: row.try_get("seq")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
        deleted_at: row
            .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
            .map(format_time),
    })
}

pub(crate) async fn fetch_items_by_ids(
    conn: &mut MySqlConnection,
    space_id: &str,
    ids: &[String],
) -> ServerResult<Vec<InventoryItem>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {ITEM_COLUMNS} FROM inventory_items WHERE space_id = "
    ));
    qb.push_bind(space_id.to_string()).push(" AND id IN (");
    let mut list = qb.separated(", ");
    for id in ids {
        list.push_bind(id.clone());
    }
    qb.push(")");
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(item_from_row).collect()
}

pub(crate) async fn fetch_locations_by_ids(
    conn: &mut MySqlConnection,
    space_id: &str,
    ids: &[String],
) -> ServerResult<Vec<InventoryLocation>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {LOCATION_COLUMNS} FROM inventory_locations WHERE space_id = "
    ));
    qb.push_bind(space_id.to_string()).push(" AND id IN (");
    let mut list = qb.separated(", ");
    for id in ids {
        list.push_bind(id.clone());
    }
    qb.push(")");
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(location_from_row).collect()
}

/// 空间里未删除的位置：id → (名称, 上级)。用于路径、层级与防环校验。
pub(crate) type LocationTree = HashMap<String, (String, Option<String>)>;

pub(crate) async fn load_tree(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<LocationTree> {
    let rows = sqlx::query(
        "SELECT id, name, parent_id FROM inventory_locations WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut tree = LocationTree::with_capacity(rows.len());
    for row in rows {
        tree.insert(
            row.try_get("id")?,
            (row.try_get("name")?, row.try_get("parent_id")?),
        );
    }
    Ok(tree)
}

pub(crate) fn path_of(tree: &LocationTree, id: Option<&str>) -> String {
    location_path(id, |key| tree.get(key).cloned())
}

pub(crate) async fn load_members(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<Vec<InventoryMember>> {
    let rows = sqlx::query(
        "SELECT m.user_id, u.username, u.nickname, m.role, m.joined_at
         FROM inventory_members m
         INNER JOIN users u ON u.id = m.user_id
         WHERE m.space_id = ?
         ORDER BY (m.role = 'owner') DESC, m.joined_at, u.username",
    )
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(InventoryMember {
                user_id: row.try_get("user_id")?,
                username: row.try_get("username")?,
                nickname: row.try_get("nickname")?,
                role: row.try_get("role")?,
                joined_at: format_time(row.try_get("joined_at")?),
            })
        })
        .collect()
}

pub(crate) async fn load_space(
    conn: &mut MySqlConnection,
    space_id: &str,
    user_id: &str,
) -> ServerResult<InventorySpace> {
    let row = sqlx::query(
        "SELECT s.id, s.kind, s.name, s.owner_id, s.seq, s.created_at, m.role,
                (SELECT COUNT(*) FROM inventory_members x WHERE x.space_id = s.id) AS member_count,
                (SELECT COUNT(*) FROM inventory_items i WHERE i.space_id = s.id AND i.deleted_at IS NULL) AS item_count
         FROM inventory_spaces s
         INNER JOIN inventory_members m ON m.space_id = s.id AND m.user_id = ?
         WHERE s.id = ? AND s.deleted_at IS NULL",
    )
    .bind(user_id)
    .bind(space_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ServerError::NotFound("空间不存在或你已不是成员".to_string()))?;
    space_from_row(&row)
}

pub(crate) fn space_from_row(row: &MySqlRow) -> ServerResult<InventorySpace> {
    Ok(InventorySpace {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        name: row.try_get("name")?,
        owner_id: row.try_get("owner_id")?,
        my_role: row.try_get("role")?,
        member_count: row.try_get("member_count")?,
        item_count: row.try_get("item_count")?,
        seq: row.try_get("seq")?,
        created_at: format_time(row.try_get("created_at")?),
    })
}

/// 在新空间里写入预置分类。
pub(crate) async fn insert_preset_categories(
    tx: &mut Transaction<'_, MySql>,
    space_id: &str,
    seq: i64,
) -> ServerResult<()> {
    let now = now_utc();
    for (index, preset) in task_reminder_core::inventory::PRESET_CATEGORIES
        .iter()
        .enumerate()
    {
        sqlx::query(
            "INSERT INTO inventory_categories (id, space_id, name, icon, sort_order, seq, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(uuid::Uuid::new_v4().to_string())
        .bind(space_id)
        .bind(preset.name)
        .bind(preset.icon)
        .bind((index as i32 + 1) * 10)
        .bind(seq)
        .bind(now)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// 把 `ids` 去重并限制数量。
pub(crate) fn normalize_ids(ids: &[String], max: usize) -> ServerResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        let id = task_reminder_core::inventory::validate_id(id).map_err(bad)?;
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        return Err(bad("请选择要操作的项目"));
    }
    if out.len() > max {
        return Err(bad(format!("一次最多操作 {max} 项")));
    }
    Ok(out)
}
