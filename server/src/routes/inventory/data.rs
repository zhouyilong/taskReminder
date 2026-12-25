//! 物品数据：快照与增量、位置、分类、物品（增改删、批量、回收站、跨空间移动）、采购（v3.2.24）与动态。

mod family_todo;
mod purchases;

pub(crate) use family_todo::{family_todo_changed, notify_family_todo, FamilyTodoChange};
pub use family_todo::{mark_not_bought, send_to_family};
use purchases::{auto_restock, changed_purchases, fetch_purchases_by_ids, snapshot_purchases};
pub use purchases::{create_purchase, delete_purchases, receive_purchases, update_purchase};

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Duration;
use serde::Deserialize;
use sqlx::{MySql, MySqlConnection, QueryBuilder, Row, Transaction};
use task_reminder_core::inventory::{
    format_quantity, normalize_category_name, normalize_date, normalize_item_name,
    normalize_lent_to, normalize_location_name, normalize_location_note, normalize_note,
    normalize_photos, normalize_price, normalize_quantity, normalize_unit, photo_hashes,
    status_label, validate_category_icon, validate_id, validate_item_status,
    validate_location_kind, BatchItemsRequest, CategoryInput, CategoryPatch, IdsRequest,
    InventoryActivity, InventoryActivityPage, InventoryChanges, InventoryItem, InventoryMutation,
    InventorySnapshot, InventoryTrash, ItemInput, ItemPatch, LocationDeleteMode, LocationInput,
    LocationPatch, TransferItemsRequest, ACTIVITY_PAGE_SIZE, MAX_BATCH_ITEMS,
    MAX_CATEGORIES_PER_SPACE, MAX_ITEMS_PER_SPACE, MAX_LOCATIONS_PER_SPACE, MAX_LOCATION_DEPTH,
    SPACE_FAMILY, STATUS_LENT, STATUS_STORED,
};
use task_reminder_core::models::normalize_tags;
use task_reminder_core::presence::Presence;
use uuid::Uuid;

use super::{
    bad, bump_seq, category_from_row, fetch_items_by_ids, fetch_locations_by_ids, format_time,
    item_from_row, load_members, load_space, load_tree, location_from_row, normalize_ids,
    notify_space, now_utc, parse_date, path_of, record_activity, require_member, user_display_name,
    Activity, InventoryUser, LocationTree, SpaceAccess, CATEGORY_COLUMNS, ITEM_COLUMNS,
    LOCATION_COLUMNS,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

// ---------- 快照与增量 ----------

/// `GET /inventory/spaces/{id}/snapshot`：未删除的全部数据（同一事务内读取，保证一致）。
pub async fn snapshot(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<InventorySnapshot>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let mut tx = state.pool.begin().await?;
    let space = load_space(&mut tx, &space_id, &auth.user_id).await?;
    let members = load_members(&mut tx, &space_id).await?;
    let locations = sqlx::query(&format!(
        "SELECT {LOCATION_COLUMNS} FROM inventory_locations
         WHERE space_id = ? AND deleted_at IS NULL ORDER BY sort_order, name"
    ))
    .bind(&space_id)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(location_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let categories = sqlx::query(&format!(
        "SELECT {CATEGORY_COLUMNS} FROM inventory_categories
         WHERE space_id = ? AND deleted_at IS NULL ORDER BY sort_order, name"
    ))
    .bind(&space_id)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(category_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let items = sqlx::query(&format!(
        "SELECT {ITEM_COLUMNS} FROM inventory_items
         WHERE space_id = ? AND deleted_at IS NULL ORDER BY updated_at DESC"
    ))
    .bind(&space_id)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(item_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let purchases = snapshot_purchases(&mut tx, &space_id).await?;
    tx.commit().await?;
    Ok(Json(InventorySnapshot {
        seq: space.seq,
        space,
        members,
        locations,
        categories,
        items,
        purchases,
    }))
}

#[derive(Debug, Deserialize)]
pub struct ChangesQuery {
    after: i64,
}

/// `GET /inventory/spaces/{id}/changes?after=`：序号大于游标的行（含墓碑）。游标过期返回 410。
pub async fn changes(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Query(query): Query<ChangesQuery>,
) -> ServerResult<Json<InventoryChanges>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let mut tx = state.pool.begin().await?;
    let min_seq: i64 = sqlx::query_scalar("SELECT min_seq FROM inventory_spaces WHERE id = ?")
        .bind(&space_id)
        .fetch_one(&mut *tx)
        .await?;
    let space = load_space(&mut tx, &space_id, &auth.user_id).await?;
    if query.after < min_seq || query.after > space.seq {
        return Err(ServerError::Gone("本机数据已过期，请重新加载".to_string()));
    }
    let members = load_members(&mut tx, &space_id).await?;
    let locations = sqlx::query(&format!(
        "SELECT {LOCATION_COLUMNS} FROM inventory_locations WHERE space_id = ? AND seq > ?"
    ))
    .bind(&space_id)
    .bind(query.after)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(location_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let categories = sqlx::query(&format!(
        "SELECT {CATEGORY_COLUMNS} FROM inventory_categories WHERE space_id = ? AND seq > ?"
    ))
    .bind(&space_id)
    .bind(query.after)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(category_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let items = sqlx::query(&format!(
        "SELECT {ITEM_COLUMNS} FROM inventory_items WHERE space_id = ? AND seq > ?"
    ))
    .bind(&space_id)
    .bind(query.after)
    .fetch_all(&mut *tx)
    .await?
    .iter()
    .map(item_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let purchases = changed_purchases(&mut tx, &space_id, query.after).await?;
    tx.commit().await?;
    Ok(Json(InventoryChanges {
        seq: space.seq,
        space,
        members,
        locations,
        categories,
        items,
        purchases,
    }))
}

// ---------- 位置树辅助 ----------

/// 位置所在层级（房间为 1）。
fn depth_of(tree: &LocationTree, id: &str) -> usize {
    let mut depth = 0;
    let mut current = Some(id.to_string());
    while let Some(key) = current {
        depth += 1;
        if depth > MAX_LOCATION_DEPTH * 2 {
            break;
        }
        current = tree.get(&key).and_then(|(_, parent)| parent.clone());
    }
    depth
}

/// 全部子孙位置（不含自身）。
fn descendants(tree: &LocationTree, id: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut frontier = vec![id.to_string()];
    while let Some(current) = frontier.pop() {
        for (child, (_, parent)) in tree {
            if parent.as_deref() == Some(current.as_str()) && !out.contains(child) && child != id {
                out.push(child.clone());
                frontier.push(child.clone());
            }
        }
    }
    out
}

/// 以 `id` 为根的子树有几层（叶子为 1）。
fn subtree_height(tree: &LocationTree, id: &str) -> usize {
    let base = depth_of(tree, id);
    descendants(tree, id)
        .iter()
        .map(|child| depth_of(tree, child) - base + 1)
        .max()
        .unwrap_or(1)
}

async fn category_names(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<HashMap<String, String>> {
    let rows = sqlx::query(
        "SELECT id, name FROM inventory_categories WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("name")?)))
        .collect()
}

async fn member_names(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<HashMap<String, String>> {
    Ok(load_members(conn, space_id)
        .await?
        .into_iter()
        .map(|m| {
            let name = super::display_name(&m.nickname, &m.username);
            (m.user_id, name)
        })
        .collect())
}

/// 写操作共用的上下文：锁住空间后的序号、操作者与空间里的名称表。
struct WriteCtx {
    access: SpaceAccess,
    seq: i64,
    actor_id: String,
    actor_name: String,
    tree: LocationTree,
    categories: HashMap<String, String>,
    members: HashMap<String, String>,
}

impl WriteCtx {
    async fn begin(
        tx: &mut Transaction<'_, MySql>,
        user_id: &str,
        space_id: &str,
    ) -> ServerResult<Self> {
        let access = require_member(&mut **tx, user_id, space_id).await?;
        let seq = bump_seq(tx, space_id).await?;
        let actor_name = user_display_name(tx, user_id).await?;
        let tree = load_tree(tx, space_id).await?;
        let categories = category_names(tx, space_id).await?;
        let members = member_names(tx, space_id).await?;
        Ok(Self {
            access,
            seq,
            actor_id: user_id.to_string(),
            actor_name,
            tree,
            categories,
            members,
        })
    }

    fn space_id(&self) -> &str {
        &self.access.id
    }

    fn path(&self, id: Option<&str>) -> String {
        path_of(&self.tree, id)
    }

    fn category(&self, id: Option<&str>) -> String {
        id.and_then(|id| self.categories.get(id).cloned())
            .unwrap_or_else(|| "未分类".to_string())
    }

    fn owner(&self, id: Option<&str>) -> String {
        match id {
            None => "家庭公共".to_string(),
            Some(id) => self
                .members
                .get(id)
                .cloned()
                .unwrap_or_else(|| "已退出成员".to_string()),
        }
    }

    async fn activity(
        &self,
        conn: &mut MySqlConnection,
        action: &str,
        target_type: &str,
        target_id: &str,
        target_name: &str,
        summary: String,
    ) -> ServerResult<()> {
        record_activity(
            conn,
            Activity {
                space_id: self.space_id(),
                actor_id: &self.actor_id,
                actor_name: &self.actor_name,
                action,
                target_type,
                target_id: Some(target_id),
                target_name,
                summary,
            },
        )
        .await
    }

    /// 校验物品引用：位置、分类存在，归属为成员，照片已上传。
    async fn check_item_refs(
        &self,
        conn: &mut MySqlConnection,
        item: &mut InventoryItem,
    ) -> ServerResult<()> {
        if let Some(location) = item.location_id.as_deref() {
            if !self.tree.contains_key(location) {
                return Err(bad("位置不存在或已删除"));
            }
        }
        if let Some(category) = item.category_id.as_deref() {
            if !self.categories.contains_key(category) {
                return Err(bad("分类不存在或已删除"));
            }
        }
        if self.access.kind != SPACE_FAMILY {
            item.owner_user_id = None;
        } else if let Some(owner) = item.owner_user_id.as_deref() {
            if !self.members.contains_key(owner) {
                return Err(bad("归属的成员不在这个家庭里"));
            }
        }
        ensure_files_exist(conn, &photo_hashes(&item.photos)).await
    }
}

async fn ensure_files_exist(conn: &mut MySqlConnection, hashes: &[String]) -> ServerResult<()> {
    if hashes.is_empty() {
        return Ok(());
    }
    let mut qb: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT sha256 FROM inventory_files WHERE sha256 IN (");
    let mut list = qb.separated(", ");
    for hash in hashes {
        list.push_bind(hash.clone());
    }
    // 直到物品引用提交前，清理任务不得删除这些照片。
    qb.push(") FOR SHARE");
    let files = qb.build().fetch_all(&mut *conn).await?;
    if files.len() != hashes.len() {
        return Err(bad("照片还没有上传完成，请重试"));
    }
    Ok(())
}

async fn notify_data(state: &AppState, space_id: &str, seq: i64) {
    notify_space(state, space_id, seq, "data").await;
}

// ---------- 位置 ----------

async fn existing_space_of(
    conn: &mut MySqlConnection,
    table: &str,
    id: &str,
) -> ServerResult<Option<String>> {
    Ok(
        sqlx::query_scalar(&format!("SELECT space_id FROM {table} WHERE id = ?"))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// `POST /inventory/spaces/{id}/locations`
pub async fn create_location(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<LocationInput>,
) -> ServerResult<(StatusCode, Json<InventoryMutation>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let name = normalize_location_name(&body.name).map_err(bad)?;
    let kind = validate_location_kind(&body.kind).map_err(bad)?;
    let note = normalize_location_note(&body.note).map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    match existing_space_of(&mut tx, "inventory_locations", &id).await? {
        Some(owner) if owner == space_id => {
            let locations = fetch_locations_by_ids(&mut tx, &space_id, &[id]).await?;
            tx.rollback().await?;
            return Ok((
                StatusCode::OK,
                Json(InventoryMutation {
                    seq: ctx.seq - 1,
                    locations,
                    ..Default::default()
                }),
            ));
        }
        Some(_) => return Err(ServerError::Conflict("位置 ID 冲突".to_string())),
        None => {}
    }
    if ctx.tree.len() as i64 >= MAX_LOCATIONS_PER_SPACE {
        return Err(bad(format!(
            "每个空间最多 {MAX_LOCATIONS_PER_SPACE} 个位置"
        )));
    }
    let parent = body.parent_id.filter(|p| !p.is_empty());
    if let Some(parent) = parent.as_deref() {
        if !ctx.tree.contains_key(parent) {
            return Err(bad("上级位置不存在或已删除"));
        }
        if depth_of(&ctx.tree, parent) + 1 > MAX_LOCATION_DEPTH {
            return Err(bad(format!("位置最多 {MAX_LOCATION_DEPTH} 层")));
        }
    }
    let sort_order = match body.sort_order {
        Some(order) => order,
        None => {
            let max: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(sort_order) FROM inventory_locations
                 WHERE space_id = ? AND parent_id <=> ? AND deleted_at IS NULL",
            )
            .bind(&space_id)
            .bind(&parent)
            .fetch_one(&mut *tx)
            .await?;
            max.unwrap_or(0) + 10
        }
    };
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_locations
           (id, space_id, parent_id, name, kind, note, sort_order, seq, created_by, updated_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&space_id)
    .bind(&parent)
    .bind(&name)
    .bind(&kind)
    .bind(&note)
    .bind(sort_order)
    .bind(ctx.seq)
    .bind(&auth.user_id)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let summary = match parent.as_deref() {
        Some(parent) => format!("新建在 {}", ctx.path(Some(parent))),
        None => "新建在顶层".to_string(),
    };
    ctx.activity(&mut tx, "location.create", "location", &id, &name, summary)
        .await?;
    let locations = fetch_locations_by_ids(&mut tx, &space_id, &[id]).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok((
        StatusCode::CREATED,
        Json(InventoryMutation {
            seq: ctx.seq,
            locations,
            ..Default::default()
        }),
    ))
}

/// `PATCH /inventory/spaces/{id}/locations/{locId}`：改名、类型、备注、排序或移到其他位置下。
pub async fn update_location(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, location_id)): Path<(String, String)>,
    Json(patch): Json<LocationPatch>,
) -> ServerResult<Json<InventoryMutation>> {
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let current = fetch_locations_by_ids(&mut tx, &space_id, std::slice::from_ref(&location_id))
        .await?
        .into_iter()
        .find(|l| l.deleted_at.is_none())
        .ok_or_else(|| ServerError::NotFound("位置不存在或已删除".to_string()))?;
    let mut next = current.clone();
    let mut changed: Vec<&str> = Vec::new();
    if let Some(name) = patch.name.as_deref() {
        next.name = normalize_location_name(name).map_err(bad)?;
        if next.name != current.name {
            changed.push("名称");
        }
    }
    if let Some(kind) = patch.kind.as_deref() {
        next.kind = validate_location_kind(kind).map_err(bad)?;
        if next.kind != current.kind {
            changed.push("类型");
        }
    }
    if let Some(note) = patch.note.as_deref() {
        next.note = normalize_location_note(note).map_err(bad)?;
        if next.note != current.note {
            changed.push("备注");
        }
    }
    if let Some(order) = patch.sort_order {
        next.sort_order = order;
    }
    let moved = match &patch.parent_id {
        Presence::Absent => false,
        Presence::Null => {
            next.parent_id = None;
            current.parent_id.is_some()
        }
        Presence::Value(parent) => {
            if parent == &location_id || descendants(&ctx.tree, &location_id).contains(parent) {
                return Err(bad("不能移到它自己或它里面的位置下"));
            }
            if !ctx.tree.contains_key(parent) {
                return Err(bad("目标位置不存在或已删除"));
            }
            if depth_of(&ctx.tree, parent) + subtree_height(&ctx.tree, &location_id)
                > MAX_LOCATION_DEPTH
            {
                return Err(bad(format!("位置最多 {MAX_LOCATION_DEPTH} 层")));
            }
            next.parent_id = Some(parent.clone());
            current.parent_id.as_deref() != Some(parent.as_str())
        }
    };
    if next == current {
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            locations: vec![current],
            ..Default::default()
        }));
    }
    sqlx::query(
        "UPDATE inventory_locations
         SET parent_id = ?, name = ?, kind = ?, note = ?, sort_order = ?, seq = ?, updated_by = ?, updated_at = ?
         WHERE id = ? AND space_id = ?",
    )
    .bind(&next.parent_id)
    .bind(&next.name)
    .bind(&next.kind)
    .bind(&next.note)
    .bind(next.sort_order)
    .bind(ctx.seq)
    .bind(&auth.user_id)
    .bind(now_utc())
    .bind(&location_id)
    .bind(&space_id)
    .execute(&mut *tx)
    .await?;
    if moved {
        let from = ctx.path(current.parent_id.as_deref());
        let to = ctx.path(next.parent_id.as_deref());
        ctx.activity(
            &mut tx,
            "location.move",
            "location",
            &location_id,
            &next.name,
            format!("{from} → {to}"),
        )
        .await?;
    } else if !changed.is_empty() {
        let summary = if changed == ["名称"] {
            format!("名称 {} → {}", current.name, next.name)
        } else {
            format!("修改了{}", changed.join("、"))
        };
        ctx.activity(
            &mut tx,
            "location.update",
            "location",
            &location_id,
            &next.name,
            summary,
        )
        .await?;
    }
    let locations = fetch_locations_by_ids(&mut tx, &space_id, &[location_id]).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        locations,
        ..Default::default()
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct DeleteLocationQuery {
    #[serde(default)]
    mode: LocationDeleteMode,
}

fn push_in_list(qb: &mut QueryBuilder<'_, MySql>, ids: &[String]) {
    qb.push(" IN (");
    let mut list = qb.separated(", ");
    for id in ids {
        list.push_bind(id.clone());
    }
    qb.push(")");
}

/// `DELETE /inventory/spaces/{id}/locations/{locId}?mode=lift|cascade`
pub async fn delete_location(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, location_id)): Path<(String, String)>,
    Query(query): Query<DeleteLocationQuery>,
) -> ServerResult<Json<InventoryMutation>> {
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let Some((name, parent)) = ctx.tree.get(&location_id).cloned() else {
        return Err(ServerError::NotFound("位置不存在或已删除".to_string()));
    };
    let now = now_utc();
    let (location_ids, item_ids, summary) = match query.mode {
        LocationDeleteMode::Lift => {
            let children: Vec<String> = descendants(&ctx.tree, &location_id)
                .into_iter()
                .filter(|child| {
                    ctx.tree.get(child).and_then(|(_, p)| p.as_deref())
                        == Some(location_id.as_str())
                })
                .collect();
            let items: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM inventory_items WHERE space_id = ? AND location_id = ? AND deleted_at IS NULL",
            )
            .bind(&space_id)
            .bind(&location_id)
            .fetch_all(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE inventory_locations SET parent_id = ?, seq = ?, updated_by = ?, updated_at = ?
                 WHERE space_id = ? AND parent_id = ? AND deleted_at IS NULL",
            )
            .bind(&parent)
            .bind(ctx.seq)
            .bind(&auth.user_id)
            .bind(now)
            .bind(&space_id)
            .bind(&location_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE inventory_items SET location_id = ?, seq = ?, updated_by = ?, updated_at = ?
                 WHERE space_id = ? AND location_id = ? AND deleted_at IS NULL",
            )
            .bind(&parent)
            .bind(ctx.seq)
            .bind(&auth.user_id)
            .bind(now)
            .bind(&space_id)
            .bind(&location_id)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE inventory_locations SET deleted_at = ?, seq = ?, updated_by = ?, updated_at = ?
                 WHERE id = ? AND space_id = ?",
            )
            .bind(now)
            .bind(ctx.seq)
            .bind(&auth.user_id)
            .bind(now)
            .bind(&location_id)
            .bind(&space_id)
            .execute(&mut *tx)
            .await?;
            let target = ctx.path(parent.as_deref());
            let summary = if children.is_empty() && items.is_empty() {
                "删除了位置".to_string()
            } else {
                format!(
                    "删除了位置，里面的 {} 个位置、{} 件物品移到 {target}",
                    children.len(),
                    items.len()
                )
            };
            let mut locations = children;
            locations.push(location_id.clone());
            (locations, items, summary)
        }
        LocationDeleteMode::Cascade => {
            let mut locations = descendants(&ctx.tree, &location_id);
            locations.push(location_id.clone());
            let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
                "SELECT id FROM inventory_items WHERE deleted_at IS NULL AND space_id = ",
            );
            qb.push_bind(space_id.clone()).push(" AND location_id");
            push_in_list(&mut qb, &locations);
            let items: Vec<String> = qb.build_query_scalar().fetch_all(&mut *tx).await?;
            for (table, ids) in [
                ("inventory_locations", &locations),
                ("inventory_items", &items),
            ] {
                if ids.is_empty() {
                    continue;
                }
                let mut qb: QueryBuilder<MySql> =
                    QueryBuilder::new(format!("UPDATE {table} SET deleted_at = "));
                qb.push_bind(now)
                    .push(", seq = ")
                    .push_bind(ctx.seq)
                    .push(", updated_by = ")
                    .push_bind(auth.user_id.clone())
                    .push(", updated_at = ")
                    .push_bind(now)
                    .push(" WHERE space_id = ")
                    .push_bind(space_id.clone())
                    .push(" AND id");
                push_in_list(&mut qb, ids);
                qb.build().execute(&mut *tx).await?;
            }
            let summary = format!(
                "连同里面的 {} 个位置、{} 件物品一起删除（可在回收站恢复）",
                locations.len() - 1,
                items.len()
            );
            (locations, items, summary)
        }
    };
    ctx.activity(
        &mut tx,
        "location.delete",
        "location",
        &location_id,
        &name,
        summary,
    )
    .await?;
    let locations = fetch_locations_by_ids(&mut tx, &space_id, &location_ids).await?;
    let items = fetch_items_by_ids(&mut tx, &space_id, &item_ids).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        locations,
        items,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/locations/restore`：恢复位置（上级已删除时放到顶层），
/// 同时恢复与它一起被删除的物品。
pub async fn restore_locations(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<IdsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    let mut tx = state.pool.begin().await?;
    let mut ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let deleted: Vec<_> = fetch_locations_by_ids(&mut tx, &space_id, &ids)
        .await?
        .into_iter()
        .filter(|l| l.deleted_at.is_some())
        .collect();
    let purged: Vec<String> = {
        let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
            "SELECT id FROM inventory_locations WHERE purged_at IS NOT NULL AND space_id = ",
        );
        qb.push_bind(space_id.clone()).push(" AND id");
        push_in_list(&mut qb, &ids);
        qb.build_query_scalar().fetch_all(&mut *tx).await?
    };
    let now = now_utc();
    let mut restored: Vec<String> = Vec::new();
    let mut restored_items: Vec<String> = Vec::new();
    // 先恢复上级，再恢复下级：按删除前的层级不好排，这里多轮处理直到没有变化。
    let mut pending: Vec<_> = deleted
        .into_iter()
        .filter(|l| !purged.contains(&l.id))
        .collect();
    loop {
        let before = pending.len();
        let mut rest = Vec::new();
        for location in pending {
            let parent_pending = location.parent_id.as_deref().is_some_and(|p| {
                !ctx.tree.contains_key(p)
                    && ids.iter().any(|id| id == p)
                    && !restored.iter().any(|r| r == p)
            });
            if parent_pending {
                rest.push(location);
                continue;
            }
            let parent = location
                .parent_id
                .clone()
                .filter(|p| ctx.tree.contains_key(p));
            sqlx::query(
                "UPDATE inventory_locations SET deleted_at = NULL, parent_id = ?, seq = ?, updated_by = ?, updated_at = ?
                 WHERE id = ? AND space_id = ?",
            )
            .bind(&parent)
            .bind(ctx.seq)
            .bind(&auth.user_id)
            .bind(now)
            .bind(&location.id)
            .bind(&space_id)
            .execute(&mut *tx)
            .await?;
            // 与位置同一时刻被删除的物品一并恢复。
            let deleted_at = location.deleted_at.clone().unwrap_or_default();
            let items: Vec<String> = sqlx::query_scalar(
                "SELECT id FROM inventory_items
                 WHERE space_id = ? AND location_id = ? AND deleted_at IS NOT NULL AND purged_at IS NULL",
            )
            .bind(&space_id)
            .bind(&location.id)
            .fetch_all(&mut *tx)
            .await?;
            for item_id in items {
                let row = fetch_items_by_ids(&mut tx, &space_id, std::slice::from_ref(&item_id))
                    .await?
                    .pop();
                if row.and_then(|r| r.deleted_at).as_deref() == Some(deleted_at.as_str()) {
                    sqlx::query(
                        "UPDATE inventory_items SET deleted_at = NULL, seq = ?, updated_by = ?, updated_at = ?
                         WHERE id = ?",
                    )
                    .bind(ctx.seq)
                    .bind(&auth.user_id)
                    .bind(now)
                    .bind(&item_id)
                    .execute(&mut *tx)
                    .await?;
                    restored_items.push(item_id);
                }
            }
            ctx.tree
                .insert(location.id.clone(), (location.name.clone(), parent));
            ctx.activity(
                &mut tx,
                "location.restore",
                "location",
                &location.id,
                &location.name,
                format!("从回收站恢复到 {}", ctx.path(Some(&location.id))),
            )
            .await?;
            restored.push(location.id);
        }
        if rest.is_empty() || rest.len() == before {
            // 剩下的（上级不在恢复列表里）放到顶层处理过了；没有进展时结束。
            break;
        }
        pending = rest;
    }
    if restored.is_empty() {
        return Err(bad("没有可恢复的位置"));
    }
    let locations = fetch_locations_by_ids(&mut tx, &space_id, &restored).await?;
    let items = fetch_items_by_ids(&mut tx, &space_id, &restored_items).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        locations,
        items,
        ..Default::default()
    }))
}

// ---------- 分类 ----------

/// `POST /inventory/spaces/{id}/categories`
pub async fn create_category(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<CategoryInput>,
) -> ServerResult<(StatusCode, Json<InventoryMutation>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let name = normalize_category_name(&body.name).map_err(bad)?;
    let icon = validate_category_icon(&body.icon).map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    if existing_space_of(&mut tx, "inventory_categories", &id)
        .await?
        .is_some()
    {
        return Err(ServerError::Conflict("分类 ID 冲突".to_string()));
    }
    if ctx.categories.len() as i64 >= MAX_CATEGORIES_PER_SPACE {
        return Err(bad(format!(
            "每个空间最多 {MAX_CATEGORIES_PER_SPACE} 个分类"
        )));
    }
    if ctx.categories.values().any(|existing| existing == &name) {
        return Err(ServerError::Conflict("已有同名分类".to_string()));
    }
    let sort_order = match body.sort_order {
        Some(order) => order,
        None => {
            let max: Option<i32> = sqlx::query_scalar(
                "SELECT MAX(sort_order) FROM inventory_categories WHERE space_id = ? AND deleted_at IS NULL",
            )
            .bind(&space_id)
            .fetch_one(&mut *tx)
            .await?;
            max.unwrap_or(0) + 10
        }
    };
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_categories (id, space_id, name, icon, sort_order, seq, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&space_id)
    .bind(&name)
    .bind(&icon)
    .bind(sort_order)
    .bind(ctx.seq)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let categories = fetch_categories(&mut tx, &space_id, &[id]).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok((
        StatusCode::CREATED,
        Json(InventoryMutation {
            seq: ctx.seq,
            categories,
            ..Default::default()
        }),
    ))
}

async fn fetch_categories(
    conn: &mut MySqlConnection,
    space_id: &str,
    ids: &[String],
) -> ServerResult<Vec<task_reminder_core::inventory::InventoryCategory>> {
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {CATEGORY_COLUMNS} FROM inventory_categories WHERE space_id = "
    ));
    qb.push_bind(space_id.to_string()).push(" AND id");
    push_in_list(&mut qb, ids);
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(category_from_row).collect()
}

/// `PATCH /inventory/spaces/{id}/categories/{catId}`
pub async fn update_category(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, category_id)): Path<(String, String)>,
    Json(patch): Json<CategoryPatch>,
) -> ServerResult<Json<InventoryMutation>> {
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let Some(current_name) = ctx.categories.get(&category_id).cloned() else {
        return Err(ServerError::NotFound("分类不存在或已删除".to_string()));
    };
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new("UPDATE inventory_categories SET seq = ");
    qb.push_bind(ctx.seq)
        .push(", updated_at = ")
        .push_bind(now_utc());
    if let Some(name) = patch.name.as_deref() {
        let name = normalize_category_name(name).map_err(bad)?;
        if name != current_name && ctx.categories.values().any(|existing| existing == &name) {
            return Err(ServerError::Conflict("已有同名分类".to_string()));
        }
        qb.push(", name = ").push_bind(name);
    }
    if let Some(icon) = patch.icon.as_deref() {
        qb.push(", icon = ")
            .push_bind(validate_category_icon(icon).map_err(bad)?);
    }
    if let Some(order) = patch.sort_order {
        qb.push(", sort_order = ").push_bind(order);
    }
    qb.push(" WHERE id = ")
        .push_bind(category_id.clone())
        .push(" AND space_id = ")
        .push_bind(space_id.clone());
    qb.build().execute(&mut *tx).await?;
    let categories = fetch_categories(&mut tx, &space_id, &[category_id]).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        categories,
        ..Default::default()
    }))
}

/// `DELETE /inventory/spaces/{id}/categories/{catId}`：其中的物品变为“未分类”。
pub async fn delete_category(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, category_id)): Path<(String, String)>,
) -> ServerResult<Json<InventoryMutation>> {
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    if !ctx.categories.contains_key(&category_id) {
        return Err(ServerError::NotFound("分类不存在或已删除".to_string()));
    }
    let now = now_utc();
    let item_ids: Vec<String> =
        sqlx::query_scalar("SELECT id FROM inventory_items WHERE space_id = ? AND category_id = ?")
            .bind(&space_id)
            .bind(&category_id)
            .fetch_all(&mut *tx)
            .await?;
    sqlx::query(
        "UPDATE inventory_items SET category_id = NULL, seq = ?, updated_at = ? WHERE space_id = ? AND category_id = ?",
    )
    .bind(ctx.seq)
    .bind(now)
    .bind(&space_id)
    .bind(&category_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE inventory_categories SET deleted_at = ?, seq = ?, updated_at = ? WHERE id = ? AND space_id = ?",
    )
    .bind(now)
    .bind(ctx.seq)
    .bind(now)
    .bind(&category_id)
    .bind(&space_id)
    .execute(&mut *tx)
    .await?;
    let categories = fetch_categories(&mut tx, &space_id, &[category_id]).await?;
    let items = fetch_items_by_ids(&mut tx, &space_id, &item_ids).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        categories,
        items,
        ..Default::default()
    }))
}

// ---------- 物品 ----------

fn opt_date(value: Option<&str>, label: &str) -> ServerResult<Option<String>> {
    value
        .filter(|v| !v.trim().is_empty())
        .map(|v| normalize_date(v, label).map_err(bad))
        .transpose()
}

fn presence_date(value: &Presence<String>, label: &str) -> ServerResult<Option<Option<String>>> {
    Ok(match value {
        Presence::Absent => None,
        Presence::Null => Some(None),
        Presence::Value(v) => Some(opt_date(Some(v), label)?),
    })
}

fn presence_id(value: &Presence<String>) -> Option<Option<String>> {
    match value {
        Presence::Absent => None,
        Presence::Null => Some(None),
        Presence::Value(v) if v.trim().is_empty() => Some(None),
        Presence::Value(v) => Some(Some(v.trim().to_string())),
    }
}

/// 借出状态的一致性：借出必须有对象；不是借出时清掉借出信息。
fn finalize_status(item: &mut InventoryItem) -> ServerResult<()> {
    if item.status == STATUS_LENT {
        if item.lent_to.is_none() {
            return Err(bad("借出时请填写借给谁"));
        }
    } else {
        item.lent_to = None;
        item.lent_due = None;
    }
    Ok(())
}

fn item_from_input(input: &ItemInput, actor: &str) -> ServerResult<InventoryItem> {
    let mut item = InventoryItem {
        id: validate_id(&input.id).map_err(bad)?,
        location_id: input.location_id.clone().filter(|v| !v.is_empty()),
        category_id: input.category_id.clone().filter(|v| !v.is_empty()),
        name: normalize_item_name(&input.name).map_err(bad)?,
        quantity: normalize_quantity(input.quantity).map_err(bad)?,
        unit: normalize_unit(&input.unit).map_err(bad)?,
        min_quantity: input
            .min_quantity
            .map(normalize_quantity)
            .transpose()
            .map_err(bad)?,
        owner_user_id: input.owner_user_id.clone().filter(|v| !v.is_empty()),
        status: validate_item_status(input.status.as_deref().unwrap_or(STATUS_STORED))
            .map_err(bad)?,
        tags: normalize_tags(&input.tags),
        purchase_date: opt_date(input.purchase_date.as_deref(), "购买日期")?,
        price: input.price.map(normalize_price).transpose().map_err(bad)?,
        expire_date: opt_date(input.expire_date.as_deref(), "到期日")?,
        warranty_until: opt_date(input.warranty_until.as_deref(), "保修截止日")?,
        lent_to: normalize_lent_to(input.lent_to.as_deref()).map_err(bad)?,
        lent_due: opt_date(input.lent_due.as_deref(), "应还日期")?,
        note: normalize_note(&input.note).map_err(bad)?,
        photos: normalize_photos(&input.photos).map_err(bad)?,
        seq: 0,
        created_by: Some(actor.to_string()),
        updated_by: Some(actor.to_string()),
        created_at: String::new(),
        updated_at: String::new(),
        deleted_at: None,
    };
    finalize_status(&mut item)?;
    Ok(item)
}

fn apply_patch(item: &mut InventoryItem, patch: &ItemPatch) -> ServerResult<()> {
    if let Some(name) = patch.name.as_deref() {
        item.name = normalize_item_name(name).map_err(bad)?;
    }
    if let Some(value) = presence_id(&patch.location_id) {
        item.location_id = value;
    }
    if let Some(value) = presence_id(&patch.category_id) {
        item.category_id = value;
    }
    if let Some(quantity) = patch.quantity {
        item.quantity = normalize_quantity(quantity).map_err(bad)?;
    }
    if let Some(unit) = patch.unit.as_deref() {
        item.unit = normalize_unit(unit).map_err(bad)?;
    }
    match &patch.min_quantity {
        Presence::Absent => {}
        Presence::Null => item.min_quantity = None,
        Presence::Value(v) => item.min_quantity = Some(normalize_quantity(*v).map_err(bad)?),
    }
    if let Some(value) = presence_id(&patch.owner_user_id) {
        item.owner_user_id = value;
    }
    if let Some(status) = patch.status.as_deref() {
        item.status = validate_item_status(status).map_err(bad)?;
    }
    if let Some(tags) = patch.tags.as_ref() {
        item.tags = normalize_tags(tags);
    }
    if let Some(value) = presence_date(&patch.purchase_date, "购买日期")? {
        item.purchase_date = value;
    }
    match &patch.price {
        Presence::Absent => {}
        Presence::Null => item.price = None,
        Presence::Value(v) => item.price = Some(normalize_price(*v).map_err(bad)?),
    }
    if let Some(value) = presence_date(&patch.expire_date, "到期日")? {
        item.expire_date = value;
    }
    if let Some(value) = presence_date(&patch.warranty_until, "保修截止日")? {
        item.warranty_until = value;
    }
    match &patch.lent_to {
        Presence::Absent => {}
        Presence::Null => item.lent_to = None,
        Presence::Value(v) => item.lent_to = normalize_lent_to(Some(v)).map_err(bad)?,
    }
    if let Some(value) = presence_date(&patch.lent_due, "应还日期")? {
        item.lent_due = value;
    }
    if let Some(note) = patch.note.as_deref() {
        item.note = normalize_note(note).map_err(bad)?;
    }
    if let Some(photos) = patch.photos.as_ref() {
        item.photos = normalize_photos(photos).map_err(bad)?;
    }
    finalize_status(item)
}

fn qty(item: &InventoryItem) -> String {
    format!("{}{}", format_quantity(item.quantity), item.unit)
}

fn or_none(value: &Option<String>) -> String {
    value.clone().unwrap_or_else(|| "无".to_string())
}

/// 物品改动的动态：只改了位置时是“移动”，否则列出改动的字段。
fn describe_change(
    ctx: &WriteCtx,
    old: &InventoryItem,
    new: &InventoryItem,
) -> Option<(&'static str, String)> {
    let mut parts: Vec<String> = Vec::new();
    let location_changed = old.location_id != new.location_id;
    if old.name != new.name {
        parts.push(format!("名称 {} → {}", old.name, new.name));
    }
    if old.quantity != new.quantity || old.unit != new.unit {
        parts.push(format!("数量 {} → {}", qty(old), qty(new)));
    }
    if old.category_id != new.category_id {
        parts.push(format!(
            "分类 {} → {}",
            ctx.category(old.category_id.as_deref()),
            ctx.category(new.category_id.as_deref())
        ));
    }
    if old.owner_user_id != new.owner_user_id {
        parts.push(format!(
            "归属 {} → {}",
            ctx.owner(old.owner_user_id.as_deref()),
            ctx.owner(new.owner_user_id.as_deref())
        ));
    }
    if old.status != new.status {
        let mut text = format!(
            "状态 {} → {}",
            status_label(&old.status),
            status_label(&new.status)
        );
        if let Some(to) = new.lent_to.as_deref() {
            text.push_str(&format!("（借给 {to}）"));
        }
        parts.push(text);
    } else if old.lent_to != new.lent_to || old.lent_due != new.lent_due {
        parts.push("借出信息".to_string());
    }
    if old.expire_date != new.expire_date {
        parts.push(format!(
            "到期日 {} → {}",
            or_none(&old.expire_date),
            or_none(&new.expire_date)
        ));
    }
    if old.warranty_until != new.warranty_until {
        parts.push("保修截止日".to_string());
    }
    if old.purchase_date != new.purchase_date || old.price != new.price {
        parts.push("购买信息".to_string());
    }
    if old.min_quantity != new.min_quantity {
        parts.push("库存提醒".to_string());
    }
    if old.tags != new.tags {
        parts.push("标签".to_string());
    }
    if old.note != new.note {
        parts.push("备注".to_string());
    }
    if old.photos != new.photos {
        parts.push(format!(
            "照片 {} → {} 张",
            old.photos.len(),
            new.photos.len()
        ));
    }
    let move_text = format!(
        "{} → {}",
        ctx.path(old.location_id.as_deref()),
        ctx.path(new.location_id.as_deref())
    );
    match (location_changed, parts.is_empty()) {
        (false, true) => None,
        (true, true) => Some(("item.move", move_text)),
        (true, false) => {
            parts.insert(0, format!("位置 {move_text}"));
            Some(("item.update", parts.join("；")))
        }
        (false, false) => Some(("item.update", parts.join("；"))),
    }
}

async fn write_item_files(
    conn: &mut MySqlConnection,
    space_id: &str,
    item: &InventoryItem,
) -> ServerResult<()> {
    sqlx::query("DELETE FROM inventory_item_files WHERE item_id = ?")
        .bind(&item.id)
        .execute(&mut *conn)
        .await?;
    for hash in photo_hashes(&item.photos) {
        sqlx::query(
            "INSERT IGNORE INTO inventory_item_files (item_id, space_id, sha256) VALUES (?, ?, ?)",
        )
        .bind(&item.id)
        .bind(space_id)
        .bind(hash)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

fn to_json(value: &impl serde::Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "[]".to_string())
}

async fn insert_item(
    conn: &mut MySqlConnection,
    space_id: &str,
    item: &InventoryItem,
    seq: i64,
) -> ServerResult<()> {
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_items
           (id, space_id, location_id, category_id, name, quantity, unit, min_quantity, owner_user_id, status,
            tags, purchase_date, price, expire_date, warranty_until, lent_to, lent_due, note, photos,
            seq, created_by, updated_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, CAST(? AS JSON), ?, ?, ?, ?, ?, ?, ?, CAST(? AS JSON), ?, ?, ?, ?, ?)",
    )
    .bind(&item.id)
    .bind(space_id)
    .bind(&item.location_id)
    .bind(&item.category_id)
    .bind(&item.name)
    .bind(item.quantity)
    .bind(&item.unit)
    .bind(item.min_quantity)
    .bind(&item.owner_user_id)
    .bind(&item.status)
    .bind(to_json(&item.tags))
    .bind(parse_date(item.purchase_date.as_ref()))
    .bind(item.price)
    .bind(parse_date(item.expire_date.as_ref()))
    .bind(parse_date(item.warranty_until.as_ref()))
    .bind(&item.lent_to)
    .bind(parse_date(item.lent_due.as_ref()))
    .bind(&item.note)
    .bind(to_json(&item.photos))
    .bind(seq)
    .bind(&item.created_by)
    .bind(&item.updated_by)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    write_item_files(conn, space_id, item).await
}

async fn update_item_row(
    conn: &mut MySqlConnection,
    space_id: &str,
    item: &InventoryItem,
    seq: i64,
    actor: &str,
) -> ServerResult<()> {
    sqlx::query(
        "UPDATE inventory_items SET
           location_id = ?, category_id = ?, name = ?, quantity = ?, unit = ?, min_quantity = ?,
           owner_user_id = ?, status = ?, tags = CAST(? AS JSON), purchase_date = ?, price = ?,
           expire_date = ?, warranty_until = ?, lent_to = ?, lent_due = ?, note = ?, photos = CAST(? AS JSON),
           seq = ?, updated_by = ?, updated_at = ?
         WHERE id = ? AND space_id = ?",
    )
    .bind(&item.location_id)
    .bind(&item.category_id)
    .bind(&item.name)
    .bind(item.quantity)
    .bind(&item.unit)
    .bind(item.min_quantity)
    .bind(&item.owner_user_id)
    .bind(&item.status)
    .bind(to_json(&item.tags))
    .bind(parse_date(item.purchase_date.as_ref()))
    .bind(item.price)
    .bind(parse_date(item.expire_date.as_ref()))
    .bind(parse_date(item.warranty_until.as_ref()))
    .bind(&item.lent_to)
    .bind(parse_date(item.lent_due.as_ref()))
    .bind(&item.note)
    .bind(to_json(&item.photos))
    .bind(seq)
    .bind(actor)
    .bind(now_utc())
    .bind(&item.id)
    .bind(space_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// `POST /inventory/spaces/{id}/items`：新建（客户端生成的 ID 重复提交时直接返回已有的）。
pub async fn create_item(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<ItemInput>,
) -> ServerResult<(StatusCode, Json<InventoryMutation>)> {
    let mut item = item_from_input(&body, &auth.user_id)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    match existing_space_of(&mut tx, "inventory_items", &item.id).await? {
        Some(owner) if owner == space_id => {
            let items =
                fetch_items_by_ids(&mut tx, &space_id, std::slice::from_ref(&item.id)).await?;
            tx.rollback().await?;
            return Ok((
                StatusCode::OK,
                Json(InventoryMutation {
                    seq: ctx.seq - 1,
                    items,
                    ..Default::default()
                }),
            ));
        }
        Some(_) => return Err(ServerError::Conflict("物品 ID 冲突".to_string())),
        None => {}
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_items WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(&space_id)
    .fetch_one(&mut *tx)
    .await?;
    if count >= MAX_ITEMS_PER_SPACE {
        return Err(bad(format!("每个空间最多 {MAX_ITEMS_PER_SPACE} 件物品")));
    }
    ctx.check_item_refs(&mut tx, &mut item).await?;
    insert_item(&mut tx, &space_id, &item, ctx.seq).await?;
    ctx.activity(
        &mut tx,
        "item.create",
        "item",
        &item.id,
        &item.name,
        format!(
            "新增到 {}（{}）",
            ctx.path(item.location_id.as_deref()),
            qty(&item)
        ),
    )
    .await?;
    let auto: Vec<String> = auto_restock(&mut tx, &ctx, None, &item)
        .await?
        .into_iter()
        .collect();
    let items = fetch_items_by_ids(&mut tx, &space_id, &[item.id]).await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &auto).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok((
        StatusCode::CREATED,
        Json(InventoryMutation {
            seq: ctx.seq,
            items,
            purchases,
            ..Default::default()
        }),
    ))
}

/// `PATCH /inventory/spaces/{id}/items/{itemId}`：只改传了的字段（字段级后写为准）。
pub async fn update_item(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, item_id)): Path<(String, String)>,
    Json(patch): Json<ItemPatch>,
) -> ServerResult<Json<InventoryMutation>> {
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let current = fetch_items_by_ids(&mut tx, &space_id, std::slice::from_ref(&item_id))
        .await?
        .into_iter()
        .find(|item| item.deleted_at.is_none())
        .ok_or_else(|| ServerError::NotFound("物品不存在或已删除".to_string()))?;
    let mut next = current.clone();
    apply_patch(&mut next, &patch)?;
    let Some((action, summary)) = describe_change(&ctx, &current, &next) else {
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            items: vec![current],
            ..Default::default()
        }));
    };
    ctx.check_item_refs(&mut tx, &mut next).await?;
    update_item_row(&mut tx, &space_id, &next, ctx.seq, &auth.user_id).await?;
    if next.photos != current.photos {
        write_item_files(&mut tx, &space_id, &next).await?;
    }
    ctx.activity(&mut tx, action, "item", &item_id, &next.name, summary)
        .await?;
    let auto: Vec<String> = auto_restock(&mut tx, &ctx, Some(&current), &next)
        .await?
        .into_iter()
        .collect();
    let items = fetch_items_by_ids(&mut tx, &space_id, &[item_id]).await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &auto).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        items,
        purchases,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/items/batch`：批量移动、改分类、改状态、改归属、加减标签。
pub async fn batch_items(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<BatchItemsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    if body.status.as_deref() == Some(STATUS_LENT) {
        return Err(bad("批量操作不支持设为借出"));
    }
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let items: Vec<InventoryItem> = fetch_items_by_ids(&mut tx, &space_id, &ids)
        .await?
        .into_iter()
        .filter(|item| item.deleted_at.is_none())
        .collect();
    let add_tags = normalize_tags(&body.add_tags);
    let remove_tags: Vec<String> = normalize_tags(&body.remove_tags)
        .into_iter()
        .map(|t| t.to_lowercase())
        .collect();
    let mut changed_ids = Vec::new();
    let mut auto: Vec<String> = Vec::new();
    for current in items {
        let mut next = current.clone();
        let patch = ItemPatch {
            location_id: body.location_id.clone(),
            category_id: body.category_id.clone(),
            status: body.status.clone(),
            owner_user_id: body.owner_user_id.clone(),
            ..Default::default()
        };
        apply_patch(&mut next, &patch)?;
        if !add_tags.is_empty() || !remove_tags.is_empty() {
            let mut tags: Vec<String> = next
                .tags
                .iter()
                .filter(|t| !remove_tags.contains(&t.to_lowercase()))
                .cloned()
                .collect();
            tags.extend(add_tags.iter().cloned());
            next.tags = normalize_tags(&tags);
        }
        let Some((action, summary)) = describe_change(&ctx, &current, &next) else {
            continue;
        };
        ctx.check_item_refs(&mut tx, &mut next).await?;
        update_item_row(&mut tx, &space_id, &next, ctx.seq, &auth.user_id).await?;
        ctx.activity(&mut tx, action, "item", &next.id, &next.name, summary)
            .await?;
        if let Some(id) = auto_restock(&mut tx, &ctx, Some(&current), &next).await? {
            auto.push(id);
        }
        changed_ids.push(next.id);
    }
    if changed_ids.is_empty() {
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            ..Default::default()
        }));
    }
    let items = fetch_items_by_ids(&mut tx, &space_id, &changed_ids).await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &auto).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        items,
        purchases,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/items/delete`：进回收站。
pub async fn delete_items(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<IdsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let items: Vec<InventoryItem> = fetch_items_by_ids(&mut tx, &space_id, &ids)
        .await?
        .into_iter()
        .filter(|item| item.deleted_at.is_none())
        .collect();
    let now = now_utc();
    for item in &items {
        sqlx::query(
            "UPDATE inventory_items SET deleted_at = ?, seq = ?, updated_by = ?, updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(ctx.seq)
        .bind(&auth.user_id)
        .bind(now)
        .bind(&item.id)
        .execute(&mut *tx)
        .await?;
        ctx.activity(
            &mut tx,
            "item.delete",
            "item",
            &item.id,
            &item.name,
            format!(
                "从 {} 删除（可在回收站恢复）",
                ctx.path(item.location_id.as_deref())
            ),
        )
        .await?;
    }
    let changed: Vec<String> = items.into_iter().map(|i| i.id).collect();
    let items = fetch_items_by_ids(&mut tx, &space_id, &changed).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        items,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/items/restore`：从回收站恢复（原位置已删除时放到“未放置”）。
pub async fn restore_items(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<IdsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        "SELECT id FROM inventory_items WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND space_id = ",
    );
    qb.push_bind(space_id.clone()).push(" AND id");
    push_in_list(&mut qb, &ids);
    let restorable: Vec<String> = qb.build_query_scalar().fetch_all(&mut *tx).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_items WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(&space_id)
    .fetch_one(&mut *tx)
    .await?;
    if count + restorable.len() as i64 > MAX_ITEMS_PER_SPACE {
        return Err(bad(format!("每个空间最多 {MAX_ITEMS_PER_SPACE} 件物品")));
    }
    let items = fetch_items_by_ids(&mut tx, &space_id, &restorable).await?;
    let now = now_utc();
    for item in &items {
        let location = item
            .location_id
            .clone()
            .filter(|l| ctx.tree.contains_key(l));
        let category = item
            .category_id
            .clone()
            .filter(|c| ctx.categories.contains_key(c));
        // 归属的成员退出后仍保留（显示“已退出成员”）；个人空间没有归属。
        let owner = item
            .owner_user_id
            .clone()
            .filter(|_| ctx.access.kind == SPACE_FAMILY);
        sqlx::query(
            "UPDATE inventory_items
             SET deleted_at = NULL, location_id = ?, category_id = ?, owner_user_id = ?, seq = ?, updated_by = ?, updated_at = ?
             WHERE id = ?",
        )
        .bind(&location)
        .bind(&category)
        .bind(&owner)
        .bind(ctx.seq)
        .bind(&auth.user_id)
        .bind(now)
        .bind(&item.id)
        .execute(&mut *tx)
        .await?;
        ctx.activity(
            &mut tx,
            "item.restore",
            "item",
            &item.id,
            &item.name,
            format!("从回收站恢复到 {}", ctx.path(location.as_deref())),
        )
        .await?;
    }
    let items = fetch_items_by_ids(&mut tx, &space_id, &restorable).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        items,
        ..Default::default()
    }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurgeRequest {
    #[serde(default)]
    item_ids: Vec<String>,
    #[serde(default)]
    location_ids: Vec<String>,
    /// 清空回收站。
    #[serde(default)]
    all: bool,
}

/// `POST /inventory/spaces/{id}/trash/purge`：永久删除（不再显示；墓碑保留到清理任务）。
pub async fn purge_trash(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<PurgeRequest>,
) -> ServerResult<StatusCode> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let now = now_utc();
    for (table, ids) in [
        ("inventory_items", &body.item_ids),
        ("inventory_locations", &body.location_ids),
    ] {
        let mut qb: QueryBuilder<MySql> =
            QueryBuilder::new(format!("UPDATE {table} SET purged_at = "));
        qb.push_bind(now)
            .push(" WHERE deleted_at IS NOT NULL AND purged_at IS NULL AND space_id = ")
            .push_bind(space_id.clone());
        if !body.all {
            if ids.is_empty() {
                continue;
            }
            let ids = normalize_ids(ids, MAX_BATCH_ITEMS)?;
            qb.push(" AND id");
            push_in_list(&mut qb, &ids);
        }
        qb.build().execute(&state.pool).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /inventory/spaces/{id}/trash`
pub async fn trash(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<InventoryTrash>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let since = now_utc() - Duration::days(state.config.inventory_trash_days);
    let locations = sqlx::query(&format!(
        "SELECT {LOCATION_COLUMNS} FROM inventory_locations
         WHERE space_id = ? AND deleted_at IS NOT NULL AND purged_at IS NULL AND deleted_at >= ?
         ORDER BY deleted_at DESC LIMIT 500"
    ))
    .bind(&space_id)
    .bind(since)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(location_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let items = sqlx::query(&format!(
        "SELECT {ITEM_COLUMNS} FROM inventory_items
         WHERE space_id = ? AND deleted_at IS NOT NULL AND purged_at IS NULL AND deleted_at >= ?
         ORDER BY deleted_at DESC LIMIT 1000"
    ))
    .bind(&space_id)
    .bind(since)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(item_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(InventoryTrash { locations, items }))
}

// ---------- 跨空间移动 ----------

pub(crate) struct MovedItems {
    pub from_seq: i64,
    pub to_seq: i64,
    /// 目标空间里新建的物品。
    pub items: Vec<InventoryItem>,
    /// 源空间里留下的墓碑（不进回收站）。
    pub tombstones: Vec<InventoryItem>,
}

/// 把物品移到另一个空间：目标空间新建一行（新 ID，照片随行，分类按同名匹配），源空间写墓碑。
/// 调用方须已锁住源空间（`from_seq` 为本次的新序号）。
#[allow(clippy::too_many_arguments)]
pub(crate) async fn move_items_to_space(
    tx: &mut Transaction<'_, MySql>,
    from_space: &str,
    from_seq: i64,
    to_space: &str,
    to_location: Option<&str>,
    ids: &[String],
    actor_id: &str,
    actor_name: &str,
) -> ServerResult<MovedItems> {
    let to_seq = bump_seq(tx, to_space).await?;
    let names: HashMap<String, String> =
        sqlx::query("SELECT id, name FROM inventory_spaces WHERE id IN (?, ?)")
            .bind(from_space)
            .bind(to_space)
            .fetch_all(&mut **tx)
            .await?
            .iter()
            .map(|row| Ok((row.try_get("id")?, row.try_get("name")?)))
            .collect::<ServerResult<_>>()?;
    let from_name = names.get(from_space).cloned().unwrap_or_default();
    let to_name = names.get(to_space).cloned().unwrap_or_default();
    let to_kind: String = sqlx::query_scalar("SELECT kind FROM inventory_spaces WHERE id = ?")
        .bind(to_space)
        .fetch_one(&mut **tx)
        .await?;
    let from_categories = category_names(tx, from_space).await?;
    let to_categories: HashMap<String, String> = category_names(tx, to_space)
        .await?
        .into_iter()
        .map(|(id, name)| (name, id))
        .collect();
    let to_members = super::member_ids(&mut **tx, to_space).await?;
    let to_tree = load_tree(tx, to_space).await?;
    let from_tree = load_tree(tx, from_space).await?;
    if let Some(location) = to_location {
        if !to_tree.contains_key(location) {
            return Err(bad("目标位置不存在或已删除"));
        }
    }
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_items WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(to_space)
    .fetch_one(&mut **tx)
    .await?;
    let sources: Vec<InventoryItem> = fetch_items_by_ids(tx, from_space, ids)
        .await?
        .into_iter()
        .filter(|item| item.deleted_at.is_none())
        .collect();
    if count + sources.len() as i64 > MAX_ITEMS_PER_SPACE {
        return Err(bad(format!("目标空间最多 {MAX_ITEMS_PER_SPACE} 件物品")));
    }
    let now = now_utc();
    let mut new_ids = Vec::new();
    for source in &sources {
        let mut item = source.clone();
        item.id = Uuid::new_v4().to_string();
        item.location_id = to_location.map(str::to_string);
        item.category_id = source
            .category_id
            .as_ref()
            .and_then(|id| from_categories.get(id))
            .and_then(|name| to_categories.get(name))
            .cloned();
        item.owner_user_id = if to_kind == SPACE_FAMILY {
            source
                .owner_user_id
                .clone()
                .filter(|owner| to_members.contains(owner))
        } else {
            None
        };
        item.updated_by = Some(actor_id.to_string());
        insert_item(tx, to_space, &item, to_seq).await?;
        sqlx::query(
            "UPDATE inventory_items SET deleted_at = ?, purged_at = ?, seq = ?, updated_by = ?, updated_at = ? WHERE id = ?",
        )
        .bind(now)
        .bind(now)
        .bind(from_seq)
        .bind(actor_id)
        .bind(now)
        .bind(&source.id)
        .execute(&mut **tx)
        .await?;
        record_activity(
            tx,
            Activity {
                space_id: from_space,
                actor_id,
                actor_name,
                action: "item.transfer_out",
                target_type: "item",
                target_id: Some(&source.id),
                target_name: &source.name,
                summary: format!(
                    "从 {} 移到「{}」",
                    path_of(&from_tree, source.location_id.as_deref()),
                    to_name
                ),
            },
        )
        .await?;
        record_activity(
            tx,
            Activity {
                space_id: to_space,
                actor_id,
                actor_name,
                action: "item.transfer_in",
                target_type: "item",
                target_id: Some(&item.id),
                target_name: &item.name,
                summary: format!(
                    "从「{}」移入 {}",
                    from_name,
                    path_of(&to_tree, item.location_id.as_deref())
                ),
            },
        )
        .await?;
        new_ids.push(item.id);
    }
    let source_ids: Vec<String> = sources.into_iter().map(|s| s.id).collect();
    Ok(MovedItems {
        from_seq,
        to_seq,
        items: fetch_items_by_ids(tx, to_space, &new_ids).await?,
        tombstones: fetch_items_by_ids(tx, from_space, &source_ids).await?,
    })
}

/// `POST /inventory/spaces/{id}/items/transfer`：移到其他空间（个人 ↔ 家庭、家庭 ↔ 家庭）。
pub async fn transfer_items(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<TransferItemsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    if body.target_space_id == space_id {
        return Err(bad("目标空间与当前空间相同"));
    }
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    require_member(&state.pool, &auth.user_id, &body.target_space_id).await?;
    let mut tx = state.pool.begin().await?;
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    let from_seq = bump_seq(&mut tx, &space_id).await?;
    let moved = move_items_to_space(
        &mut tx,
        &space_id,
        from_seq,
        &body.target_space_id,
        body.target_location_id.as_deref().filter(|l| !l.is_empty()),
        &ids,
        &auth.user_id,
        &actor_name,
    )
    .await?;
    tx.commit().await?;
    notify_data(&state, &space_id, moved.from_seq).await;
    notify_data(&state, &body.target_space_id, moved.to_seq).await;
    Ok(Json(InventoryMutation {
        seq: moved.from_seq,
        items: moved.tombstones,
        ..Default::default()
    }))
}

// ---------- 动态 ----------

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    #[serde(default)]
    before: Option<i64>,
    #[serde(default)]
    target_id: Option<String>,
    #[serde(default)]
    actor_id: Option<String>,
}

/// `GET /inventory/spaces/{id}/activities?before=&targetId=&actorId=`
pub async fn activities(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Query(query): Query<ActivityQuery>,
) -> ServerResult<Json<InventoryActivityPage>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(
        "SELECT id, actor_id, actor_name, action, target_type, target_id, target_name, summary, created_at
         FROM inventory_activities WHERE space_id = ",
    );
    qb.push_bind(space_id.clone());
    if let Some(before) = query.before {
        qb.push(" AND id < ").push_bind(before);
    }
    if let Some(target) = query.target_id.filter(|t| !t.is_empty()) {
        qb.push(" AND target_id = ").push_bind(target);
    }
    if let Some(actor) = query.actor_id.filter(|a| !a.is_empty()) {
        qb.push(" AND actor_id = ").push_bind(actor);
    }
    qb.push(" ORDER BY id DESC LIMIT ")
        .push_bind(ACTIVITY_PAGE_SIZE + 1);
    let rows = qb.build().fetch_all(&state.pool).await?;
    let mut items = rows
        .iter()
        .map(|row| {
            Ok(InventoryActivity {
                id: row.try_get("id")?,
                actor_id: row.try_get("actor_id")?,
                actor_name: row.try_get("actor_name")?,
                action: row.try_get("action")?,
                target_type: row.try_get("target_type")?,
                target_id: row.try_get("target_id")?,
                target_name: row.try_get("target_name")?,
                summary: row.try_get("summary")?,
                created_at: format_time(row.try_get("created_at")?),
            })
        })
        .collect::<ServerResult<Vec<_>>>()?;
    let has_more = items.len() as i64 > ACTIVITY_PAGE_SIZE;
    items.truncate(ACTIVITY_PAGE_SIZE as usize);
    Ok(Json(InventoryActivityPage { items, has_more }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(pairs: &[(&str, Option<&str>)]) -> LocationTree {
        pairs
            .iter()
            .map(|(id, parent)| (id.to_string(), (id.to_string(), parent.map(str::to_string))))
            .collect()
    }

    #[test]
    fn depth_and_descendants() {
        let t = tree(&[
            ("a", None),
            ("b", Some("a")),
            ("c", Some("b")),
            ("d", Some("a")),
        ]);
        assert_eq!(depth_of(&t, "a"), 1);
        assert_eq!(depth_of(&t, "c"), 3);
        let mut d = descendants(&t, "a");
        d.sort();
        assert_eq!(d, vec!["b", "c", "d"]);
        assert_eq!(subtree_height(&t, "a"), 3);
        assert_eq!(subtree_height(&t, "c"), 1);
    }

    #[test]
    fn lent_status_requires_target_and_clears_otherwise() {
        let input = ItemInput {
            id: "item-0001".into(),
            name: "投影仪".into(),
            status: Some("lent".into()),
            quantity: 1.0,
            ..Default::default()
        };
        assert!(item_from_input(&input, "u").is_err());
        let mut item = item_from_input(
            &ItemInput {
                lent_to: Some("小王".into()),
                lent_due: Some("2026-12-20".into()),
                ..input
            },
            "u",
        )
        .unwrap();
        assert_eq!(item.lent_to.as_deref(), Some("小王"));
        apply_patch(
            &mut item,
            &ItemPatch {
                status: Some("stored".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(item.lent_to.is_none() && item.lent_due.is_none());
    }
}
