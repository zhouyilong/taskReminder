//! 采购（v3.2.24）：采购项增改删、入库（加到关联的物品上或新建一件物品）与库存不足时自动加入。
//!
//! 采购项与物品同属一个空间，写入用同一个 `seq`，删除只写墓碑。入库在一个事务里同时改采购项与物品。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::{Duration, NaiveDateTime, Utc};
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, QueryBuilder, Row};
use task_reminder_core::inventory::{
    format_money, format_quantity, needs_restock, normalize_channel, normalize_item_name,
    normalize_link, normalize_price, normalize_purchase_note, normalize_quantity, normalize_unit,
    restock_quantity, validate_id, IdsRequest, InventoryItem, InventoryMutation, InventoryPurchase,
    PurchaseInput, PurchasePatch, ReceivePurchasesRequest, MAX_BATCH_ITEMS, MAX_ITEMS_PER_SPACE,
    MAX_PENDING_PURCHASES, PURCHASE_HISTORY_DAYS, PURCHASE_PENDING, PURCHASE_RECEIVED,
    PURCHASE_SOURCE_LOWSTOCK, PURCHASE_SOURCE_MANUAL, SPACE_FAMILY, STATUS_STORED, STATUS_USED_UP,
};
use task_reminder_core::presence::Presence;
use uuid::Uuid;

use super::family_todo::{linked_before, sync_linked};
use super::{
    existing_space_of, fetch_items_by_ids, insert_item, normalize_ids, notify_data, now_utc,
    opt_date, parse_date, presence_date, presence_id, push_in_list, qty, update_item_row,
    InventoryUser, WriteCtx,
};
use crate::error::{ServerError, ServerResult};
use crate::routes::family::purchases::{begin_linked, notify_todos};
use crate::routes::inventory::{bad, format_date, format_time};
use crate::state::AppState;

pub(crate) const PURCHASE_COLUMNS: &str = "id, item_id, name, category_id, quantity, unit, est_price, channel, link,
     location_id, assignee_user_id, need_by, note, source, status, received_quantity, paid_amount, purchase_date,
     received_at, received_by, received_item_id, bought_at, bought_by,
     (SELECT fe.id FROM family_entries fe
      WHERE fe.id = inventory_purchases.family_entry_id AND fe.deleted_at IS NULL) AS family_entry_id, seq, created_by, updated_by, created_at, updated_at, deleted_at";

pub(crate) fn purchase_from_row(row: &MySqlRow) -> ServerResult<InventoryPurchase> {
    Ok(InventoryPurchase {
        id: row.try_get("id")?,
        item_id: row.try_get("item_id")?,
        name: row.try_get("name")?,
        category_id: row.try_get("category_id")?,
        quantity: row.try_get("quantity")?,
        unit: row.try_get("unit")?,
        est_price: row.try_get("est_price")?,
        channel: row.try_get("channel")?,
        link: row.try_get("link")?,
        location_id: row.try_get("location_id")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        need_by: format_date(row.try_get("need_by")?),
        note: row.try_get("note")?,
        source: row.try_get("source")?,
        status: row.try_get("status")?,
        received_quantity: row.try_get("received_quantity")?,
        paid_amount: row.try_get("paid_amount")?,
        purchase_date: format_date(row.try_get("purchase_date")?),
        received_at: row
            .try_get::<Option<NaiveDateTime>, _>("received_at")?
            .map(format_time),
        received_by: row.try_get("received_by")?,
        received_item_id: row.try_get("received_item_id")?,
        family_entry_id: row.try_get("family_entry_id")?,
        bought_at: row
            .try_get::<Option<NaiveDateTime>, _>("bought_at")?
            .map(format_time),
        bought_by: row.try_get("bought_by")?,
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

pub(crate) async fn fetch_purchases_by_ids(
    conn: &mut MySqlConnection,
    space_id: &str,
    ids: &[String],
) -> ServerResult<Vec<InventoryPurchase>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {PURCHASE_COLUMNS} FROM inventory_purchases WHERE space_id = "
    ));
    qb.push_bind(space_id.to_string()).push(" AND id");
    push_in_list(&mut qb, ids);
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(purchase_from_row).collect()
}

/// 快照里的采购：待购买的与近 [`PURCHASE_HISTORY_DAYS`] 天入库的。
pub(crate) async fn snapshot_purchases(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<Vec<InventoryPurchase>> {
    let since = now_utc() - Duration::days(PURCHASE_HISTORY_DAYS);
    let rows = sqlx::query(&format!(
        "SELECT {PURCHASE_COLUMNS} FROM inventory_purchases
         WHERE space_id = ? AND deleted_at IS NULL AND (status = ? OR received_at >= ?)
         ORDER BY created_at"
    ))
    .bind(space_id)
    .bind(PURCHASE_PENDING)
    .bind(since)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(purchase_from_row).collect()
}

/// 增量：序号大于游标的采购项（含墓碑）。
pub(crate) async fn changed_purchases(
    conn: &mut MySqlConnection,
    space_id: &str,
    after: i64,
) -> ServerResult<Vec<InventoryPurchase>> {
    let rows = sqlx::query(&format!(
        "SELECT {PURCHASE_COLUMNS} FROM inventory_purchases WHERE space_id = ? AND seq > ?"
    ))
    .bind(space_id)
    .bind(after)
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(purchase_from_row).collect()
}

async fn pending_count(conn: &mut MySqlConnection, space_id: &str) -> ServerResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_purchases WHERE space_id = ? AND status = ? AND deleted_at IS NULL",
    )
    .bind(space_id)
    .bind(PURCHASE_PENDING)
    .fetch_one(&mut *conn)
    .await?)
}

fn purchase_qty(p: &InventoryPurchase) -> String {
    format!("{}{}", format_quantity(p.quantity), p.unit)
}

async fn insert_purchase(
    conn: &mut MySqlConnection,
    space_id: &str,
    p: &InventoryPurchase,
    seq: i64,
) -> ServerResult<()> {
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_purchases
           (id, space_id, item_id, name, category_id, quantity, unit, est_price, channel, link, location_id,
            assignee_user_id, need_by, note, source, status, seq, created_by, updated_by, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&p.id)
    .bind(space_id)
    .bind(&p.item_id)
    .bind(&p.name)
    .bind(&p.category_id)
    .bind(p.quantity)
    .bind(&p.unit)
    .bind(p.est_price)
    .bind(&p.channel)
    .bind(&p.link)
    .bind(&p.location_id)
    .bind(&p.assignee_user_id)
    .bind(parse_date(p.need_by.as_ref()))
    .bind(&p.note)
    .bind(&p.source)
    .bind(PURCHASE_PENDING)
    .bind(seq)
    .bind(&p.created_by)
    .bind(&p.created_by)
    .bind(now)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

async fn update_purchase_row(
    conn: &mut MySqlConnection,
    space_id: &str,
    p: &InventoryPurchase,
    seq: i64,
    actor: &str,
) -> ServerResult<()> {
    sqlx::query(
        "UPDATE inventory_purchases SET
           item_id = ?, name = ?, category_id = ?, quantity = ?, unit = ?, est_price = ?, channel = ?, link = ?,
           location_id = ?, assignee_user_id = ?, need_by = ?, note = ?, paid_amount = ?, purchase_date = ?,
           seq = ?, updated_by = ?, updated_at = ?
         WHERE id = ? AND space_id = ?",
    )
    .bind(&p.item_id)
    .bind(&p.name)
    .bind(&p.category_id)
    .bind(p.quantity)
    .bind(&p.unit)
    .bind(p.est_price)
    .bind(&p.channel)
    .bind(&p.link)
    .bind(&p.location_id)
    .bind(&p.assignee_user_id)
    .bind(parse_date(p.need_by.as_ref()))
    .bind(&p.note)
    .bind(p.paid_amount)
    .bind(parse_date(p.purchase_date.as_ref()))
    .bind(seq)
    .bind(actor)
    .bind(now_utc())
    .bind(&p.id)
    .bind(space_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

fn purchase_from_input(input: &PurchaseInput, actor: &str) -> ServerResult<InventoryPurchase> {
    Ok(InventoryPurchase {
        id: validate_id(&input.id).map_err(bad)?,
        item_id: input.item_id.clone().filter(|v| !v.trim().is_empty()),
        name: normalize_item_name(&input.name).map_err(bad)?,
        category_id: input.category_id.clone().filter(|v| !v.is_empty()),
        quantity: positive_quantity(input.quantity)?,
        unit: normalize_unit(&input.unit).map_err(bad)?,
        est_price: input
            .est_price
            .map(normalize_price)
            .transpose()
            .map_err(bad)?,
        channel: normalize_channel(&input.channel).map_err(bad)?,
        link: normalize_link(&input.link).map_err(bad)?,
        location_id: input.location_id.clone().filter(|v| !v.is_empty()),
        assignee_user_id: input.assignee_user_id.clone().filter(|v| !v.is_empty()),
        need_by: opt_date(input.need_by.as_deref(), "希望买到的日期")?,
        note: normalize_purchase_note(&input.note).map_err(bad)?,
        source: PURCHASE_SOURCE_MANUAL.to_string(),
        status: PURCHASE_PENDING.to_string(),
        received_quantity: None,
        paid_amount: None,
        purchase_date: None,
        received_at: None,
        received_by: None,
        received_item_id: None,
        family_entry_id: None,
        bought_at: None,
        bought_by: None,
        seq: 0,
        created_by: Some(actor.to_string()),
        updated_by: Some(actor.to_string()),
        created_at: String::new(),
        updated_at: String::new(),
        deleted_at: None,
    })
}

fn positive_quantity(value: f64) -> ServerResult<f64> {
    let value = normalize_quantity(value).map_err(bad)?;
    if value <= 0.0 {
        return Err(bad("采购数量须大于 0"));
    }
    Ok(value)
}

/// 应用修改；已入库的只能改实付、购买日期、渠道与备注。
fn apply_purchase_patch(p: &mut InventoryPurchase, patch: &PurchasePatch) -> ServerResult<()> {
    let received = p.status == PURCHASE_RECEIVED;
    let plan_fields = patch.name.is_some()
        || !patch.item_id.is_absent()
        || !patch.category_id.is_absent()
        || patch.quantity.is_some()
        || patch.unit.is_some()
        || !patch.est_price.is_absent()
        || patch.link.is_some()
        || !patch.location_id.is_absent()
        || !patch.assignee_user_id.is_absent()
        || !patch.need_by.is_absent();
    if received && plan_fields {
        return Err(bad("已入库的采购只能修改实付、购买日期、渠道与备注"));
    }
    if let Some(name) = patch.name.as_deref() {
        p.name = normalize_item_name(name).map_err(bad)?;
    }
    if let Some(value) = presence_id(&patch.item_id) {
        p.item_id = value;
    }
    if let Some(value) = presence_id(&patch.category_id) {
        p.category_id = value;
    }
    if let Some(quantity) = patch.quantity {
        p.quantity = positive_quantity(quantity)?;
    }
    if let Some(unit) = patch.unit.as_deref() {
        p.unit = normalize_unit(unit).map_err(bad)?;
    }
    match &patch.est_price {
        Presence::Absent => {}
        Presence::Null => p.est_price = None,
        Presence::Value(v) => p.est_price = Some(normalize_price(*v).map_err(bad)?),
    }
    if let Some(channel) = patch.channel.as_deref() {
        p.channel = normalize_channel(channel).map_err(bad)?;
    }
    if let Some(link) = patch.link.as_deref() {
        p.link = normalize_link(link).map_err(bad)?;
    }
    if let Some(value) = presence_id(&patch.location_id) {
        p.location_id = value;
    }
    if let Some(value) = presence_id(&patch.assignee_user_id) {
        p.assignee_user_id = value;
    }
    if let Some(value) = presence_date(&patch.need_by, "希望买到的日期")? {
        p.need_by = value;
    }
    if let Some(note) = patch.note.as_deref() {
        p.note = normalize_purchase_note(note).map_err(bad)?;
    }
    if received {
        match &patch.paid_amount {
            Presence::Absent => {}
            Presence::Null => p.paid_amount = None,
            Presence::Value(v) => p.paid_amount = Some(normalize_price(*v).map_err(bad)?),
        }
        if let Some(value) = presence_date(&patch.purchase_date, "购买日期")? {
            p.purchase_date = value.or_else(|| p.purchase_date.clone());
        }
    }
    Ok(())
}

impl WriteCtx {
    /// 校验采购项引用：关联物品、位置、分类存在，谁去买是成员。
    async fn check_purchase_refs(
        &self,
        conn: &mut MySqlConnection,
        p: &mut InventoryPurchase,
    ) -> ServerResult<()> {
        if let Some(item_id) = p.item_id.as_deref() {
            let alive = fetch_items_by_ids(conn, self.space_id(), &[item_id.to_string()])
                .await?
                .into_iter()
                .any(|item| item.deleted_at.is_none());
            if !alive {
                return Err(bad("关联的物品不存在或已删除"));
            }
        }
        if let Some(location) = p.location_id.as_deref() {
            if !self.tree.contains_key(location) {
                return Err(bad("位置不存在或已删除"));
            }
        }
        if let Some(category) = p.category_id.as_deref() {
            if !self.categories.contains_key(category) {
                return Err(bad("分类不存在或已删除"));
            }
        }
        if self.access.kind != SPACE_FAMILY {
            p.assignee_user_id = None;
        } else if let Some(user) = p.assignee_user_id.as_deref() {
            if !self.members.contains_key(user) {
                return Err(bad("负责采购的人不在这个家庭里"));
            }
        }
        Ok(())
    }

    fn assignee(&self, id: Option<&str>) -> Option<String> {
        id.map(|id| {
            self.members
                .get(id)
                .cloned()
                .unwrap_or_else(|| "已退出成员".to_string())
        })
    }
}

/// 库存不足时自动加入采购（在同一事务里）：物品从“不缺”变为“缺”且没有待购买的采购项时加一条。
/// 返回新建的采购项 ID。
pub(super) async fn auto_restock(
    conn: &mut MySqlConnection,
    ctx: &WriteCtx,
    before: Option<&InventoryItem>,
    after: &InventoryItem,
) -> ServerResult<Option<String>> {
    if !needs_restock(after) || before.is_some_and(needs_restock) {
        return Ok(None);
    }
    let space_id = ctx.space_id();
    let existing: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_purchases
         WHERE space_id = ? AND item_id = ? AND status = ? AND deleted_at IS NULL",
    )
    .bind(space_id)
    .bind(&after.id)
    .bind(PURCHASE_PENDING)
    .fetch_one(&mut *conn)
    .await?;
    if existing > 0 || pending_count(conn, space_id).await? >= MAX_PENDING_PURCHASES {
        return Ok(None);
    }
    let purchase = InventoryPurchase {
        id: Uuid::new_v4().to_string(),
        item_id: Some(after.id.clone()),
        name: after.name.clone(),
        category_id: after.category_id.clone(),
        quantity: restock_quantity(after.min_quantity),
        unit: after.unit.clone(),
        est_price: after.price,
        channel: String::new(),
        link: String::new(),
        location_id: after.location_id.clone(),
        assignee_user_id: None,
        need_by: None,
        note: String::new(),
        source: PURCHASE_SOURCE_LOWSTOCK.to_string(),
        status: PURCHASE_PENDING.to_string(),
        received_quantity: None,
        paid_amount: None,
        purchase_date: None,
        received_at: None,
        received_by: None,
        received_item_id: None,
        family_entry_id: None,
        bought_at: None,
        bought_by: None,
        seq: ctx.seq,
        created_by: Some(ctx.actor_id.clone()),
        updated_by: Some(ctx.actor_id.clone()),
        created_at: String::new(),
        updated_at: String::new(),
        deleted_at: None,
    };
    insert_purchase(conn, space_id, &purchase, ctx.seq).await?;
    let reason = if after.status == STATUS_USED_UP {
        "已用完".to_string()
    } else {
        format!("库存不足（剩 {}）", qty(after))
    };
    ctx.activity(
        conn,
        "purchase.auto",
        "purchase",
        &purchase.id,
        &purchase.name,
        format!("{reason}，自动加入采购清单（{}）", purchase_qty(&purchase)),
    )
    .await?;
    Ok(Some(purchase.id))
}

// ---------- 接口 ----------

/// `POST /inventory/spaces/{id}/purchases`：加入采购清单（客户端生成的 ID 重复提交时返回已有的）。
pub async fn create_purchase(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<PurchaseInput>,
) -> ServerResult<(StatusCode, Json<InventoryMutation>)> {
    let mut purchase = purchase_from_input(&body, &auth.user_id)?;
    let mut tx = state.pool.begin().await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    match existing_space_of(&mut tx, "inventory_purchases", &purchase.id).await? {
        Some(owner) if owner == space_id => {
            let purchases =
                fetch_purchases_by_ids(&mut tx, &space_id, std::slice::from_ref(&purchase.id))
                    .await?;
            tx.rollback().await?;
            return Ok((
                StatusCode::OK,
                Json(InventoryMutation {
                    seq: ctx.seq - 1,
                    purchases,
                    ..Default::default()
                }),
            ));
        }
        Some(_) => return Err(ServerError::Conflict("采购项 ID 冲突".to_string())),
        None => {}
    }
    if pending_count(&mut tx, &space_id).await? >= MAX_PENDING_PURCHASES {
        return Err(bad(format!(
            "每个空间最多 {MAX_PENDING_PURCHASES} 项待购买"
        )));
    }
    ctx.check_purchase_refs(&mut tx, &mut purchase).await?;
    insert_purchase(&mut tx, &space_id, &purchase, ctx.seq).await?;
    let mut summary = format!("加入采购清单（{}）", purchase_qty(&purchase));
    if purchase.item_id.is_some() {
        summary.push_str("，补货");
    }
    if let Some(who) = ctx.assignee(purchase.assignee_user_id.as_deref()) {
        summary.push_str(&format!("，{who} 去买"));
    }
    ctx.activity(
        &mut tx,
        "purchase.create",
        "purchase",
        &purchase.id,
        &purchase.name,
        summary,
    )
    .await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &[purchase.id]).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok((
        StatusCode::CREATED,
        Json(InventoryMutation {
            seq: ctx.seq,
            purchases,
            ..Default::default()
        }),
    ))
}

/// 修改说明：列出改动的字段。
fn describe_purchase_change(old: &InventoryPurchase, new: &InventoryPurchase) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if old.name != new.name {
        parts.push(format!("名称 {} → {}", old.name, new.name));
    }
    if old.quantity != new.quantity || old.unit != new.unit {
        parts.push(format!(
            "数量 {} → {}",
            purchase_qty(old),
            purchase_qty(new)
        ));
    }
    let labels: [(&str, bool); 10] = [
        ("关联物品", old.item_id != new.item_id),
        ("分类", old.category_id != new.category_id),
        ("预计单价", old.est_price != new.est_price),
        ("渠道", old.channel != new.channel),
        ("链接", old.link != new.link),
        ("计划位置", old.location_id != new.location_id),
        ("谁去买", old.assignee_user_id != new.assignee_user_id),
        ("日期", old.need_by != new.need_by),
        ("实付", old.paid_amount != new.paid_amount),
        ("购买日期", old.purchase_date != new.purchase_date),
    ];
    for (label, changed) in labels {
        if changed {
            parts.push(label.to_string());
        }
    }
    if old.note != new.note {
        parts.push("备注".to_string());
    }
    (!parts.is_empty()).then(|| format!("修改了采购：{}", parts.join("、")))
}

/// `PATCH /inventory/spaces/{id}/purchases/{pid}`
pub async fn update_purchase(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path((space_id, purchase_id)): Path<(String, String)>,
    Json(patch): Json<PurchasePatch>,
) -> ServerResult<Json<InventoryMutation>> {
    let (mut tx, board_seq) = begin_linked(&state, &space_id).await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let current = fetch_purchases_by_ids(&mut tx, &space_id, std::slice::from_ref(&purchase_id))
        .await?
        .into_iter()
        .find(|p| p.deleted_at.is_none())
        .ok_or_else(|| ServerError::NotFound("采购项不存在或已删除".to_string()))?;
    let mut next = current.clone();
    apply_purchase_patch(&mut next, &patch)?;
    let Some(summary) = describe_purchase_change(&current, &next) else {
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            purchases: vec![current],
            ..Default::default()
        }));
    };
    if next.status == PURCHASE_PENDING {
        // 只校验改动过的引用：关联物品、位置后来被删除或负责人退出时，改别的字段不应失败。
        let mut check = next.clone();
        if check.item_id == current.item_id {
            check.item_id = None;
        }
        if check.location_id == current.location_id {
            check.location_id = None;
        }
        if check.category_id == current.category_id {
            check.category_id = None;
        }
        let assignee_changed = check.assignee_user_id != current.assignee_user_id;
        if !assignee_changed {
            check.assignee_user_id = None;
        }
        ctx.check_purchase_refs(&mut tx, &mut check).await?;
        if assignee_changed {
            next.assignee_user_id = check.assignee_user_id;
        }
    }
    let linked = linked_before(&mut tx, &space_id, std::slice::from_ref(&current)).await?;
    update_purchase_row(&mut tx, &space_id, &next, ctx.seq, &auth.user_id).await?;
    ctx.activity(
        &mut tx,
        "purchase.update",
        "purchase",
        &purchase_id,
        &next.name,
        summary,
    )
    .await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &[purchase_id]).await?;
    let (tx, todo_seq) = sync_linked(tx, board_seq, &auth.user_id, &space_id, linked).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    notify_todos(&state, &space_id, todo_seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        purchases,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/purchases/delete`：从采购清单删除（写墓碑，不进回收站）。
pub async fn delete_purchases(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<IdsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    let (mut tx, board_seq) = begin_linked(&state, &space_id).await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let purchases: Vec<InventoryPurchase> = fetch_purchases_by_ids(&mut tx, &space_id, &ids)
        .await?
        .into_iter()
        .filter(|p| p.deleted_at.is_none())
        .collect();
    let linked = linked_before(&mut tx, &space_id, &purchases).await?;
    let now = now_utc();
    for purchase in &purchases {
        sqlx::query(
            "UPDATE inventory_purchases SET deleted_at = ?, purged_at = ?, seq = ?, updated_by = ?, updated_at = ?
             WHERE id = ? AND space_id = ?",
        )
        .bind(now)
        .bind(now)
        .bind(ctx.seq)
        .bind(&auth.user_id)
        .bind(now)
        .bind(&purchase.id)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
        ctx.activity(
            &mut tx,
            "purchase.delete",
            "purchase",
            &purchase.id,
            &purchase.name,
            if purchase.status == PURCHASE_RECEIVED {
                "删除了采购记录".to_string()
            } else {
                "从采购清单删除".to_string()
            },
        )
        .await?;
    }
    let changed: Vec<String> = purchases.into_iter().map(|p| p.id).collect();
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &changed).await?;
    let (tx, todo_seq) = sync_linked(tx, board_seq, &auth.user_id, &space_id, linked).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    notify_todos(&state, &space_id, todo_seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        purchases,
        ..Default::default()
    }))
}

fn business_today(state: &AppState) -> String {
    Utc::now()
        .with_timezone(&state.config.business_timezone)
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// `POST /inventory/spaces/{id}/purchases/receive`：入库。关联了物品的加到那件物品上，
/// 否则新建一件物品；已入库的项跳过（重复提交不会加两次）。
pub async fn receive_purchases(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<ReceivePurchasesRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(
        &body
            .entries
            .iter()
            .map(|e| e.id.clone())
            .collect::<Vec<_>>(),
        MAX_BATCH_ITEMS,
    )?;
    if ids.len() != body.entries.len() {
        return Err(bad("入库的采购项不能重复"));
    }
    let purchase_date = match opt_date(body.purchase_date.as_deref(), "购买日期")? {
        Some(date) => date,
        None => business_today(&state),
    };
    let (mut tx, board_seq) = begin_linked(&state, &space_id).await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &ids).await?;
    let linked = linked_before(&mut tx, &space_id, &purchases).await?;
    let now = now_utc();
    let mut item_ids: Vec<String> = Vec::new();
    let mut changed: Vec<String> = Vec::new();
    for entry in &body.entries {
        let id = validate_id(&entry.id).map_err(bad)?;
        let purchase = purchases
            .iter()
            .find(|p| p.id == id && p.deleted_at.is_none())
            .ok_or_else(|| ServerError::NotFound("采购项不存在或已删除".to_string()))?;
        if purchase.status == PURCHASE_RECEIVED {
            continue;
        }
        let quantity = match entry.quantity {
            Some(value) => positive_quantity(value)?,
            None => purchase.quantity,
        };
        let paid = entry
            .paid_amount
            .map(normalize_price)
            .transpose()
            .map_err(bad)?;
        let unit_price = paid
            .map(|total| normalize_price(total / quantity))
            .transpose()
            .map_err(bad)?;
        let expire = opt_date(entry.expire_date.as_deref(), "到期日")?;
        let target = match purchase.item_id.as_deref() {
            Some(item_id) => fetch_items_by_ids(&mut tx, &space_id, &[item_id.to_string()])
                .await?
                .into_iter()
                .find(|item| item.deleted_at.is_none()),
            None => None,
        };
        let location = match &entry.location_id {
            Presence::Absent => match &target {
                Some(item) => item.location_id.clone(),
                None => purchase
                    .location_id
                    .clone()
                    .filter(|l| ctx.tree.contains_key(l)),
            },
            Presence::Null => None,
            Presence::Value(l) if l.trim().is_empty() => None,
            Presence::Value(l) => {
                if !ctx.tree.contains_key(l.as_str()) {
                    return Err(bad("位置不存在或已删除"));
                }
                Some(l.clone())
            }
        };
        let mut detail = format!("采购入库 +{}{}", format_quantity(quantity), purchase.unit);
        if let Some(total) = paid {
            detail.push_str(&format!("，{}", format_money(total)));
        }
        if !purchase.channel.is_empty() {
            detail.push_str(&format!("，{}", purchase.channel));
        }
        let item_id = match target {
            Some(current) => {
                let mut next = current.clone();
                next.quantity = normalize_quantity(current.quantity + quantity).map_err(bad)?;
                next.purchase_date = Some(purchase_date.clone());
                if unit_price.is_some() {
                    next.price = unit_price;
                }
                if expire.is_some() {
                    next.expire_date = expire.clone();
                }
                if current.status == STATUS_USED_UP {
                    next.status = STATUS_STORED.to_string();
                }
                next.location_id = location.clone();
                update_item_row(&mut tx, &space_id, &next, ctx.seq, &auth.user_id).await?;
                let mut summary = format!("{detail}，现有 {}", qty(&next));
                if next.location_id != current.location_id {
                    summary.push_str(&format!("，放到 {}", ctx.path(location.as_deref())));
                }
                ctx.activity(
                    &mut tx,
                    "item.purchase",
                    "item",
                    &next.id,
                    &next.name,
                    summary,
                )
                .await?;
                next.id
            }
            None => {
                let count: i64 = sqlx::query_scalar(
                    "SELECT COUNT(*) FROM inventory_items WHERE space_id = ? AND deleted_at IS NULL",
                )
                .bind(&space_id)
                .fetch_one(&mut *tx)
                .await?;
                if count >= MAX_ITEMS_PER_SPACE {
                    return Err(bad(format!("每个空间最多 {MAX_ITEMS_PER_SPACE} 件物品")));
                }
                let item = InventoryItem {
                    id: Uuid::new_v4().to_string(),
                    location_id: location.clone(),
                    category_id: purchase
                        .category_id
                        .clone()
                        .filter(|c| ctx.categories.contains_key(c)),
                    name: purchase.name.clone(),
                    quantity,
                    unit: purchase.unit.clone(),
                    min_quantity: None,
                    owner_user_id: None,
                    status: STATUS_STORED.to_string(),
                    tags: Vec::new(),
                    purchase_date: Some(purchase_date.clone()),
                    price: unit_price,
                    expire_date: expire.clone(),
                    warranty_until: None,
                    lent_to: None,
                    lent_due: None,
                    note: String::new(),
                    photos: Vec::new(),
                    seq: ctx.seq,
                    created_by: Some(auth.user_id.clone()),
                    updated_by: Some(auth.user_id.clone()),
                    created_at: String::new(),
                    updated_at: String::new(),
                    deleted_at: None,
                };
                insert_item(&mut tx, &space_id, &item, ctx.seq).await?;
                ctx.activity(
                    &mut tx,
                    "item.purchase",
                    "item",
                    &item.id,
                    &item.name,
                    format!("{detail}，新增到 {}", ctx.path(location.as_deref())),
                )
                .await?;
                item.id
            }
        };
        sqlx::query(
            "UPDATE inventory_purchases SET status = ?, received_quantity = ?, paid_amount = ?, purchase_date = ?,
               received_at = ?, received_by = ?, received_item_id = ?, seq = ?, updated_by = ?, updated_at = ?
             WHERE id = ? AND space_id = ?",
        )
        .bind(PURCHASE_RECEIVED)
        .bind(quantity)
        .bind(paid)
        .bind(parse_date(Some(&purchase_date)))
        .bind(now)
        .bind(&auth.user_id)
        .bind(&item_id)
        .bind(ctx.seq)
        .bind(&auth.user_id)
        .bind(now)
        .bind(&purchase.id)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
        if !item_ids.contains(&item_id) {
            item_ids.push(item_id);
        }
        changed.push(purchase.id.clone());
    }
    if changed.is_empty() {
        let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &ids).await?;
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            purchases,
            ..Default::default()
        }));
    }
    let items = fetch_items_by_ids(&mut tx, &space_id, &item_ids).await?;
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &changed).await?;
    let (tx, todo_seq) = sync_linked(tx, board_seq, &auth.user_id, &space_id, linked).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    notify_todos(&state, &space_id, todo_seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        items,
        purchases,
        ..Default::default()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PurchaseInput {
        PurchaseInput {
            id: "purchase-01".into(),
            name: " 牛奶 ".into(),
            quantity: 2.0,
            unit: "盒".into(),
            channel: " 盒马 ".into(),
            ..Default::default()
        }
    }

    #[test]
    fn input_is_normalized() {
        let p = purchase_from_input(&input(), "u").unwrap();
        assert_eq!(p.name, "牛奶");
        assert_eq!(p.channel, "盒马");
        assert_eq!(p.status, PURCHASE_PENDING);
        assert_eq!(p.source, PURCHASE_SOURCE_MANUAL);
        assert!(purchase_from_input(
            &PurchaseInput {
                quantity: 0.0,
                ..input()
            },
            "u"
        )
        .is_err());
        assert!(purchase_from_input(
            &PurchaseInput {
                link: "ftp://x".into(),
                ..input()
            },
            "u"
        )
        .is_err());
    }

    #[test]
    fn received_purchases_only_allow_record_fields() {
        let mut p = purchase_from_input(&input(), "u").unwrap();
        p.status = PURCHASE_RECEIVED.to_string();
        p.purchase_date = Some("2026-12-01".into());
        assert!(apply_purchase_patch(
            &mut p,
            &PurchasePatch {
                quantity: Some(3.0),
                ..Default::default()
            }
        )
        .is_err());
        apply_purchase_patch(
            &mut p,
            &PurchasePatch {
                paid_amount: Presence::Value(25.5),
                channel: Some("京东".into()),
                purchase_date: Presence::Null,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(p.paid_amount, Some(25.5));
        assert_eq!(p.channel, "京东");
        // 已入库的购买日期不能清空。
        assert_eq!(p.purchase_date.as_deref(), Some("2026-12-01"));
        let old = purchase_from_input(&input(), "u").unwrap();
        let mut new = old.clone();
        assert!(describe_purchase_change(&old, &new).is_none());
        new.quantity = 3.0;
        new.channel = "京东".into();
        assert_eq!(
            describe_purchase_change(&old, &new).unwrap(),
            "修改了采购：数量 2盒 → 3盒、渠道"
        );
    }
}
