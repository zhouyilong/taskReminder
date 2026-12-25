//! 采购发到家庭待办（v3.2.28）：发送、没买到，以及两边改动时的联动。
//!
//! 一项采购同一时间只在一条家庭待办里（`family_entry_id`）；待办勾完成只记下“已买到”（`bought_at`），
//! 状态仍是待购买，入库由采购页处理。清单文字与待办的写入在 `routes::family::purchases`。
//! 可能改动已关联采购项的写操作都从 `begin_linked` 开始事务（加锁顺序见那里的说明）。

use std::collections::{BTreeSet, HashMap};

use axum::{
    extract::{Path, State},
    Json,
};
use sqlx::{MySql, MySqlConnection, QueryBuilder, Row, Transaction};
use task_reminder_core::family::FamilyEntry;
use task_reminder_core::inventory::{
    validate_id, IdsRequest, InventoryMutation, InventoryPurchase, PurchaseFamilyTodoRequest,
    MAX_BATCH_ITEMS, MAX_FAMILY_TODO_PURCHASES, PURCHASE_PENDING, SPACE_FAMILY,
};

use super::purchases::{fetch_purchases_by_ids, purchase_from_row, PURCHASE_COLUMNS};
use super::{normalize_ids, notify_data, now_utc, push_in_list, InventoryUser, WriteCtx};
use crate::error::{ServerError, ServerResult};
use crate::routes::family::purchases as todos;
use crate::routes::inventory::{bad, require_member};
use crate::state::AppState;

/// 待办里的采购项，按待办 ID 分组。
type Linked = HashMap<String, Vec<InventoryPurchase>>;

/// 固定的先后顺序：标题里的名称按它取，改动前后才能对上。
fn sort_purchases(purchases: &mut [InventoryPurchase]) {
    purchases.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
}

async fn linked_rows(
    conn: &mut MySqlConnection,
    space_id: &str,
    entry_ids: &[String],
) -> ServerResult<Linked> {
    let mut out = Linked::new();
    if entry_ids.is_empty() {
        return Ok(out);
    }
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!(
        "SELECT {PURCHASE_COLUMNS} FROM inventory_purchases WHERE deleted_at IS NULL AND space_id = "
    ));
    qb.push_bind(space_id.to_string())
        .push(" AND inventory_purchases.family_entry_id");
    push_in_list(&mut qb, entry_ids);
    for row in &qb.build().fetch_all(&mut *conn).await? {
        let purchase = purchase_from_row(row)?;
        if let Some(entry_id) = purchase.family_entry_id.clone() {
            out.entry(entry_id).or_default().push(purchase);
        }
    }
    out.values_mut().for_each(|list| sort_purchases(list));
    Ok(out)
}

/// 改动前：这些采购项所在的待办，以及待办里的全部采购项。
pub(super) async fn linked_before(
    conn: &mut MySqlConnection,
    space_id: &str,
    purchases: &[InventoryPurchase],
) -> ServerResult<Linked> {
    let ids: BTreeSet<String> = purchases
        .iter()
        .filter_map(|p| p.family_entry_id.clone())
        .collect();
    linked_rows(conn, space_id, &ids.into_iter().collect::<Vec<_>>()).await
}

/// 改动后、提交前：更新所在的待办。返回原来的事务与家庭日历的新序号（没有改动时为空）。
pub(super) async fn sync_linked(
    mut tx: Transaction<'static, MySql>,
    board_seq: Option<i64>,
    user_id: &str,
    space_id: &str,
    before: Linked,
) -> ServerResult<(Transaction<'static, MySql>, Option<i64>)> {
    let Some(board_seq) = board_seq.filter(|_| !before.is_empty()) else {
        return Ok((tx, None));
    };
    let ids: Vec<String> = before.keys().cloned().collect();
    let after = linked_rows(&mut tx, space_id, &ids).await?;
    todos::sync_todos(tx, board_seq, user_id, space_id, &before, &after).await
}

// ---------- 家庭待办那边的改动 ----------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FamilyTodoChange {
    /// 勾了完成：东西已买到。
    Bought,
    /// 取消完成。
    Reopened,
    /// 待办被删除或恢复：采购项的 `familyEntryId` 随之消失或出现。
    Visibility,
}

/// 家庭待办改动后更新清单里还没入库的采购项（同一事务，日历行已锁住）。返回空间的新序号，没有关联时为空。
pub(crate) async fn family_todo_changed(
    tx: &mut Transaction<'static, MySql>,
    user_id: &str,
    space_id: &str,
    entry: &FamilyEntry,
    change: FamilyTodoChange,
) -> ServerResult<Option<i64>> {
    let scope = match change {
        FamilyTodoChange::Bought => " AND bought_at IS NULL",
        FamilyTodoChange::Reopened => " AND bought_at IS NOT NULL",
        FamilyTodoChange::Visibility => "",
    };
    let filter = format!(
        "WHERE space_id = ? AND family_entry_id = ? AND status = ? AND deleted_at IS NULL{scope}"
    );
    let count: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*) FROM inventory_purchases {filter}"
    ))
    .bind(space_id)
    .bind(&entry.id)
    .bind(PURCHASE_PENDING)
    .fetch_one(&mut **tx)
    .await?;
    if count == 0 {
        return Ok(None);
    }
    let ctx = WriteCtx::begin(tx, user_id, space_id).await?;
    let now = now_utc();
    let bought = (change == FamilyTodoChange::Bought).then_some(now);
    let set = if change == FamilyTodoChange::Visibility {
        ""
    } else {
        "bought_at = ?, bought_by = ?, "
    };
    let sql = format!(
        "UPDATE inventory_purchases SET {set}seq = ?, updated_by = ?, updated_at = ? {filter}"
    );
    let mut query = sqlx::query(&sql);
    if change != FamilyTodoChange::Visibility {
        query = query.bind(bought).bind(bought.map(|_| user_id));
    }
    query
        .bind(ctx.seq)
        .bind(user_id)
        .bind(now)
        .bind(space_id)
        .bind(&entry.id)
        .bind(PURCHASE_PENDING)
        .execute(&mut **tx)
        .await?;
    let activity = match change {
        FamilyTodoChange::Bought => Some((
            "purchase.bought",
            format!("{count} 项已买到，待入库（家庭待办已完成）"),
        )),
        FamilyTodoChange::Reopened => Some((
            "purchase.reopen",
            format!("{count} 项恢复为待购买（家庭待办取消完成）"),
        )),
        FamilyTodoChange::Visibility => None,
    };
    if let Some((action, summary)) = activity {
        ctx.activity(tx, action, "purchase", &entry.id, &entry.title, summary)
            .await?;
    }
    Ok(Some(ctx.seq))
}

/// 提交后通知成员采购有改动。
pub(crate) async fn notify_family_todo(state: &AppState, space_id: &str, seq: Option<i64>) {
    if let Some(seq) = seq {
        notify_data(state, space_id, seq).await;
    }
}

// ---------- 接口 ----------

async fn category_orders(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<HashMap<String, (i64, String)>> {
    sqlx::query(
        "SELECT id, name, CAST(sort_order AS SIGNED) AS sort_order FROM inventory_categories
         WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .map(|row| {
        Ok((
            row.try_get("id")?,
            (row.try_get("sort_order")?, row.try_get("name")?),
        ))
    })
    .collect()
}

/// `POST /inventory/spaces/{id}/purchases/family-todo`：把待购买的项合成一条家庭待办。
/// 已买到、已入库或已在别的待办里的跳过；同一个待办 ID 重复提交返回已有的结果。
pub async fn send_to_family(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<PurchaseFamilyTodoRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let entry_id = validate_id(&body.id).map_err(bad)?;
    let ids = normalize_ids(&body.ids, MAX_FAMILY_TODO_PURCHASES)?;
    if !state.config.family_available() {
        return Err(ServerError::Forbidden(
            "服务端已关闭家庭日历功能".to_string(),
        ));
    }
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    if access.kind != SPACE_FAMILY {
        return Err(bad("个人空间没有家庭待办，请先切换到家庭"));
    }
    let mut write = crate::routes::family::Write::begin(&state, &auth.user_id, &space_id).await?;
    if todos::todo_exists(&mut write, &entry_id).await? {
        let mut linked =
            linked_rows(&mut write.tx, &space_id, std::slice::from_ref(&entry_id)).await?;
        let seq = sqlx::query_scalar("SELECT seq FROM inventory_spaces WHERE id = ?")
            .bind(&space_id)
            .fetch_one(&mut *write.tx)
            .await?;
        write.tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq,
            purchases: linked.remove(&entry_id).unwrap_or_default(),
            ..Default::default()
        }));
    }
    let ctx = WriteCtx::begin(&mut write.tx, &auth.user_id, &space_id).await?;
    let mut purchases: Vec<InventoryPurchase> =
        fetch_purchases_by_ids(&mut write.tx, &space_id, &ids)
            .await?
            .into_iter()
            .filter(|p| {
                p.deleted_at.is_none()
                    && p.status == PURCHASE_PENDING
                    && p.bought_at.is_none()
                    && p.family_entry_id.is_none()
            })
            .collect();
    if purchases.is_empty() {
        return Err(bad("选中的东西已买到，或已经在家庭待办里"));
    }
    sort_purchases(&mut purchases);
    let categories = category_orders(&mut write.tx, &space_id).await?;
    let title = todos::create_todo(
        &mut write,
        todos::NewTodo {
            id: entry_id.clone(),
            purchases: &purchases,
            categories: &categories,
            start_date: body.start_date,
            start_time: body.start_time,
            user_ids: &body.user_ids,
        },
    )
    .await?;
    let sent: Vec<String> = purchases.into_iter().map(|p| p.id).collect();
    let mut qb: QueryBuilder<MySql> =
        QueryBuilder::new("UPDATE inventory_purchases SET family_entry_id = ");
    qb.push_bind(&entry_id)
        .push(", seq = ")
        .push_bind(ctx.seq)
        .push(", updated_by = ")
        .push_bind(&auth.user_id)
        .push(", updated_at = ")
        .push_bind(now_utc())
        .push(" WHERE space_id = ")
        .push_bind(&space_id)
        .push(" AND id");
    push_in_list(&mut qb, &sent);
    qb.build().execute(&mut *write.tx).await?;
    ctx.activity(
        &mut write.tx,
        "purchase.family",
        "purchase",
        &entry_id,
        &title,
        format!("{} 项发到家庭待办", sent.len()),
    )
    .await?;
    let purchases = fetch_purchases_by_ids(&mut write.tx, &space_id, &sent).await?;
    todos::finish(write, &state).await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        purchases,
        ..Default::default()
    }))
}

/// `POST /inventory/spaces/{id}/purchases/not-bought`：其实没买到。回到待购买并离开原来的待办，可以重新发送。
pub async fn mark_not_bought(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<IdsRequest>,
) -> ServerResult<Json<InventoryMutation>> {
    let ids = normalize_ids(&body.ids, MAX_BATCH_ITEMS)?;
    let (mut tx, _) = todos::begin_linked(&state, &space_id).await?;
    let ctx = WriteCtx::begin(&mut tx, &auth.user_id, &space_id).await?;
    let purchases: Vec<InventoryPurchase> = fetch_purchases_by_ids(&mut tx, &space_id, &ids)
        .await?
        .into_iter()
        .filter(|p| p.deleted_at.is_none() && p.status == PURCHASE_PENDING && p.bought_at.is_some())
        .collect();
    if purchases.is_empty() {
        tx.rollback().await?;
        return Ok(Json(InventoryMutation {
            seq: ctx.seq - 1,
            ..Default::default()
        }));
    }
    for purchase in &purchases {
        sqlx::query(
            "UPDATE inventory_purchases
             SET family_entry_id = NULL, bought_at = NULL, bought_by = NULL, seq = ?, updated_by = ?, updated_at = ?
             WHERE id = ? AND space_id = ?",
        )
        .bind(ctx.seq)
        .bind(&auth.user_id)
        .bind(now_utc())
        .bind(&purchase.id)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
        ctx.activity(
            &mut tx,
            "purchase.reopen",
            "purchase",
            &purchase.id,
            &purchase.name,
            "没买到，恢复为待购买".to_string(),
        )
        .await?;
    }
    let changed: Vec<String> = purchases.into_iter().map(|p| p.id).collect();
    let purchases = fetch_purchases_by_ids(&mut tx, &space_id, &changed).await?;
    tx.commit().await?;
    notify_data(&state, &space_id, ctx.seq).await;
    Ok(Json(InventoryMutation {
        seq: ctx.seq,
        purchases,
        ..Default::default()
    }))
}
