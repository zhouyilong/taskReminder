//! 物品管理的采购工具（v3.2.24）：查看采购清单、加入采购（可关联已有物品补货）、修改、入库与删除；
//! 发到家庭待办（v3.2.28）。
//!
//! 入库后补货的数量加到原物品上，其余新建物品；没有位置的列在 `unplaced` 里，
//! 提示调用方用 `inventory_move_items` 补上位置。

use chrono::{Datelike, NaiveDate, NaiveTime};
use serde_json::{json, Map, Value};
use task_reminder_core::inventory::{
    format_quantity, InventoryItem, InventoryPurchase, MAX_BATCH_ITEMS, MAX_FAMILY_TODO_PURCHASES,
    PURCHASE_PENDING, PURCHASE_RECEIVED, PURCHASE_SOURCE_LOWSTOCK, SPACE_PERSONAL,
};

use super::{
    bool_arg, ids_arg, int_arg, required, stable_uuid, str_arg, with_staleness, InventoryTools,
    SpaceView,
};
use crate::local_api::inventory_query::{self as q, Places};
use crate::local_api::tools::{ToolError, ToolResult};
use crate::models::InventoryScope;

const DEFAULT_LIST: usize = 50;
const MAX_LIST: usize = 200;

/// 金额保留两位小数。
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn money(value: f64) -> String {
    format!("¥{}", format_quantity(round2(value)))
}

fn number_arg(args: &Map<String, Value>, key: &str) -> ToolResult<Option<Option<f64>>> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(value) => value
            .as_f64()
            .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
            .map(|n| Some(Some(n)))
            .ok_or_else(|| ToolError::Invalid(format!("{key} 必须是数字"))),
    }
}

/// 日期参数：省略 = 不改，`null` / 空串 = 清除，否则须是 YYYY-MM-DD。
fn date_arg(args: &Map<String, Value>, key: &str) -> ToolResult<Option<Option<String>>> {
    match args.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(Some(None)),
        Some(Value::String(text)) => {
            NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
                .map_err(|_| ToolError::Invalid(format!("{key} 必须是 YYYY-MM-DD 格式的日期")))?;
            Ok(Some(Some(text.trim().to_string())))
        }
        Some(_) => Err(ToolError::Invalid(format!("{key} 必须是字符串"))),
    }
}

/// 名称与某件物品完全相同（忽略大小写与首尾空白，不含已处理的）时返回它；同名多件取最近修改的。
fn match_item<'a>(view: &'a SpaceView, name: &str) -> Option<&'a InventoryItem> {
    let wanted = name.trim().to_lowercase();
    view.items
        .iter()
        .filter(|i| i.status != "disposed" && i.name.trim().to_lowercase() == wanted)
        .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
}

fn find_purchase<'a>(view: &'a SpaceView, id: &str) -> ToolResult<&'a InventoryPurchase> {
    view.purchases
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| ToolError::NotFound(format!("没有这个采购项或已删除：{id}")))
}

fn status_text(purchase: &InventoryPurchase) -> &'static str {
    if purchase.status == PURCHASE_RECEIVED {
        "已入库"
    } else if purchase.bought_at.is_some() {
        "已买到，待入库"
    } else {
        "待购买"
    }
}

/// 可以发到家庭待办的：还没买到，也不在别的家庭待办里（v3.2.28）。
fn sendable(purchase: &InventoryPurchase) -> bool {
    purchase.status == PURCHASE_PENDING
        && purchase.bought_at.is_none()
        && purchase.family_entry_id.is_none()
}

/// 一条采购项的说明。
fn purchase_json(
    view: &SpaceView,
    places: &Places<'_>,
    purchase: &InventoryPurchase,
    user_id: &str,
) -> Value {
    let person = |id: &str| {
        if id == user_id {
            "我".to_string()
        } else {
            view.member_name(id)
        }
    };
    let quantity = purchase.received_quantity.unwrap_or(purchase.quantity);
    let mut out = json!({
        "spaceId": view.space.id,
        "space": view.space.name,
        "id": purchase.id,
        "name": purchase.name,
        "status": status_text(purchase),
        "quantity": format!("{}{}", format_quantity(quantity), purchase.unit),
        "quantityValue": quantity,
        "unit": purchase.unit,
        "source": if purchase.source == PURCHASE_SOURCE_LOWSTOCK { "库存不足自动加入" } else { "手动添加" },
        "updatedAt": purchase.updated_at,
    });
    if let Some(category) = view.category_name(purchase.category_id.as_deref()) {
        out["category"] = json!(category);
    }
    for (key, value) in [
        ("channel", &purchase.channel),
        ("link", &purchase.link),
        ("note", &purchase.note),
    ] {
        if !value.is_empty() {
            out[key] = json!(value);
        }
    }
    if let Some(need_by) = &purchase.need_by {
        out["needBy"] = json!(need_by);
    }
    if let Some(price) = purchase.est_price {
        out["estPrice"] = json!(price);
        out["estTotal"] = json!(round2(price * purchase.quantity));
    }
    if view.space.kind != SPACE_PERSONAL {
        if let Some(assignee) = purchase.assignee_user_id.as_deref() {
            out["assignee"] = json!(person(assignee));
        }
    }
    let linked = purchase
        .item_id
        .as_deref()
        .and_then(|id| view.items.iter().find(|i| i.id == id));
    if purchase.status == PURCHASE_RECEIVED {
        out["purchaseDate"] = json!(purchase.purchase_date);
        out["paidAmount"] = json!(purchase.paid_amount);
        if let Some(by) = purchase.received_by.as_deref() {
            out["receivedBy"] = json!(person(by));
        }
        match purchase
            .received_item_id
            .as_deref()
            .and_then(|id| view.items.iter().find(|i| i.id == id))
        {
            Some(item) => {
                out["item"] = json!({
                    "id": item.id,
                    "name": item.name,
                    "location": places.path(item.location_id.as_deref()),
                    "quantity": format!("{}{}", format_quantity(item.quantity), item.unit),
                });
            }
            None => out["item"] = Value::Null,
        }
    } else {
        if let Some(item) = linked {
            out["restockFor"] = json!({
                "id": item.id,
                "name": item.name,
                "location": places.path(item.location_id.as_deref()),
                "quantity": format!("{}{}", format_quantity(item.quantity), item.unit),
            });
        }
        // 发到家庭待办（v3.2.28）：ID 可用于 family_ 工具。
        if let Some(entry) = &purchase.family_entry_id {
            out["inFamilyTodo"] = json!(true);
            out["familyTodoId"] = json!(entry);
        }
        if let Some(at) = &purchase.bought_at {
            out["boughtAt"] = json!(at);
            if let Some(by) = purchase.bought_by.as_deref() {
                out["boughtBy"] = json!(person(by));
            }
        }
        // 入库默认放到：补货为物品现在的位置，否则为计划位置。
        let place = match linked {
            Some(item) => item.location_id.as_deref(),
            None => purchase.location_id.as_deref(),
        };
        out["willPlaceAt"] = json!(places.path(place.filter(|id| places.get(id).is_some())));
    }
    out
}

impl InventoryTools {
    /// 家庭成员：me（我）或成员的 ID / 账号 / 昵称。
    fn member_id(view: &SpaceView, user_id: &str, name: &str) -> ToolResult<String> {
        if name == "me" || name == "我" {
            return Ok(user_id.to_string());
        }
        view.members
            .iter()
            .find(|m| m.user_id == name || m.username == name || m.nickname.trim() == name)
            .map(|m| m.user_id.clone())
            .ok_or_else(|| ToolError::Invalid(format!("“{name}”不是这个家庭的成员")))
    }

    fn assignee_arg(
        view: &SpaceView,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Option<Option<String>>> {
        match args.get("assignee") {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(value)) => {
                if view.space.kind == SPACE_PERSONAL {
                    return Ok(Some(None));
                }
                match value.trim() {
                    "" | "none" | "不指定" => Ok(Some(None)),
                    other => Self::member_id(view, user_id, other).map(|id| Some(Some(id))),
                }
            }
            Some(_) => Err(ToolError::Invalid("assignee 必须是字符串".to_string())),
        }
    }

    /// 新建与修改共用的字段：省略 = 不改，`null` = 清除。
    fn purchase_fields(
        view: &SpaceView,
        user_id: &str,
        args: &Map<String, Value>,
        body: &mut Map<String, Value>,
    ) -> ToolResult<()> {
        for key in ["name", "unit", "channel", "link", "note"] {
            if let Some(value) = str_arg(args, key)? {
                body.insert(key.to_string(), json!(value.trim()));
            }
        }
        if let Some(Some(quantity)) = number_arg(args, "quantity")? {
            if quantity <= 0.0 {
                return Err(ToolError::Invalid("quantity 须大于 0".to_string()));
            }
            body.insert("quantity".to_string(), json!(quantity));
        }
        if let Some(price) = number_arg(args, "estPrice")? {
            body.insert("estPrice".to_string(), json!(price));
        }
        if let Some(need_by) = date_arg(args, "needBy")? {
            body.insert("needBy".to_string(), json!(need_by));
        }
        if let Some(category) = Self::category_arg(view, args)? {
            body.insert("categoryId".to_string(), json!(category));
        }
        if let Some(assignee) = Self::assignee_arg(view, user_id, args)? {
            body.insert("assigneeUserId".to_string(), json!(assignee));
        }
        let (given, location) = Self::location_arg(view, args, "locationId", "locationPath")?;
        if given {
            body.insert("locationId".to_string(), json!(location));
        }
        Ok(())
    }

    pub(super) fn list_purchases(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let status = str_arg(args, "status")?.unwrap_or("pending");
        if !["pending", "received", "all"].contains(&status) {
            return Err(ToolError::Invalid(
                "status 只能是 pending、received 或 all".to_string(),
            ));
        }
        let terms = q::search_terms(str_arg(args, "query")?.unwrap_or_default());
        let limit = int_arg(args, "limit")?
            .map(|n| n.clamp(1, MAX_LIST as i64) as usize)
            .unwrap_or(DEFAULT_LIST);
        let month = crate::time::now().date().format("%Y-%m").to_string();
        let mut rows: Vec<(String, Value)> = Vec::new();
        let mut pending = 0usize;
        let mut bought = 0usize;
        let mut estimated = 0.0;
        let mut month_spent = 0.0;
        let mut stale = false;
        let mut synced = String::new();
        for space in self.target_spaces(scope, args)? {
            let view = self.view(&space.id)?;
            if view.stale {
                stale = true;
                synced = view.synced_at.clone();
            }
            let places = Places::new(&view.locations);
            for purchase in &view.purchases {
                let is_pending = purchase.status == PURCHASE_PENDING;
                if is_pending && purchase.bought_at.is_some() {
                    bought += 1;
                } else if is_pending {
                    pending += 1;
                    estimated += purchase.est_price.unwrap_or(0.0) * purchase.quantity;
                } else if purchase
                    .purchase_date
                    .as_deref()
                    .is_some_and(|d| d.starts_with(&month))
                {
                    month_spent += purchase.paid_amount.unwrap_or(0.0);
                }
                let wanted = match status {
                    "pending" => is_pending,
                    "received" => !is_pending,
                    _ => true,
                };
                let haystack = format!(
                    "{} {} {}",
                    purchase.name.to_lowercase(),
                    purchase.channel.to_lowercase(),
                    purchase.note.to_lowercase()
                );
                if !wanted || !terms.iter().all(|t| haystack.contains(t.as_str())) {
                    continue;
                }
                // 待购买按希望日期、再按添加先后；已入库按购买日期新的在前。
                let key = if is_pending {
                    format!(
                        "0{}{}",
                        purchase.need_by.as_deref().unwrap_or("9999-12-31"),
                        purchase.created_at
                    )
                } else {
                    let date = purchase.purchase_date.as_deref().unwrap_or("0000-00-00");
                    let days = NaiveDate::parse_from_str(date, "%Y-%m-%d")
                        .map(|d| 99_999_999 - d.num_days_from_ce())
                        .unwrap_or(99_999_999);
                    format!("1{days:09}")
                };
                rows.push((key, purchase_json(&view, &places, purchase, user_id)));
            }
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let total = rows.len();
        let list: Vec<Value> = rows.into_iter().take(limit).map(|(_, v)| v).collect();
        Ok(with_staleness(
            json!({
                "status": status,
                "total": total,
                "purchases": list,
                "summary": {
                    "pending": pending,
                    "boughtNotReceived": bought,
                    "estimatedTotal": money(estimated),
                    "spentThisMonth": money(month_spent),
                },
            }),
            stale,
            &synced,
        ))
    }

    pub(super) fn add_purchase(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(super::offline("只能查询"));
        }
        let name = str_arg(args, "name")?.map(str::trim).unwrap_or_default();
        let link_existing = bool_arg(args, "linkExisting")?.unwrap_or(true);
        let item = match str_arg(args, "itemId")?.filter(|v| !v.is_empty()) {
            Some(id) => Some(
                view.items
                    .iter()
                    .find(|i| i.id == id)
                    .ok_or_else(|| ToolError::NotFound(format!("没有这件物品或已删除：{id}")))?,
            ),
            None if link_existing && !name.is_empty() => match_item(&view, name),
            None => None,
        };
        if item.is_none() && name.is_empty() {
            return Err(ToolError::Invalid(
                "请提供要买的东西（name），或要补货的物品 itemId".to_string(),
            ));
        }
        let places = Places::new(&view.locations);
        if let Some(item) = item {
            if let Some(existing) = view.purchases.iter().find(|p| {
                p.status == PURCHASE_PENDING && p.item_id.as_deref() == Some(item.id.as_str())
            }) {
                let mut out = purchase_json(&view, &places, existing, user_id);
                out["alreadyInList"] = json!(true);
                out["hint"] = json!("这件物品已经在采购清单里，没有重复添加；要改数量请用 inventory_update_purchase");
                return Ok(out);
            }
        }
        let id = match str_arg(args, "requestId")?.filter(|r| !r.trim().is_empty()) {
            Some(request) => stable_uuid(&format!("{space_id}:purchase:{request}")),
            None => uuid::Uuid::new_v4().to_string(),
        };
        let mut body = Map::new();
        // 补货时先填物品的单位、分类与价格，调用方给了的再覆盖。
        if let Some(item) = item {
            body.insert("itemId".to_string(), json!(item.id));
            body.insert("name".to_string(), json!(item.name));
            body.insert("unit".to_string(), json!(item.unit));
            body.insert("categoryId".to_string(), json!(item.category_id));
            body.insert("estPrice".to_string(), json!(item.price));
            let quantity = item.min_quantity.map(|m| m.ceil().max(1.0)).unwrap_or(1.0);
            body.insert("quantity".to_string(), json!(quantity));
        }
        Self::purchase_fields(&view, user_id, args, &mut body)?;
        if item.is_some() {
            // 名称以物品为准；位置跟着物品走，不单独计划。
            body.insert("name".to_string(), json!(item.map(|i| i.name.clone())));
            body.remove("locationId");
        }
        body.insert("id".to_string(), json!(id));
        body.retain(|_, v| !v.is_null());
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/purchases"),
            space_id,
            Value::Object(body),
        )?;
        let created = mutation
            .purchases
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| ToolError::Internal("加入采购后没有返回结果".to_string()))?;
        let mut out = purchase_json(&view, &places, created, user_id);
        if item.is_some() && str_arg(args, "itemId")?.is_none() {
            out["linkedByName"] = json!(true);
            out["hint"] = json!("名称与已有物品相同，已关联为补货：入库时数量加到原物品上（不想关联可传 linkExisting: false）");
        }
        Ok(out)
    }

    pub(super) fn update_purchase(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let id = required(args, "id")?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(super::offline("只能查询"));
        }
        let purchase = find_purchase(&view, id)?;
        if let Some(expected) = str_arg(args, "expectedUpdatedAt")?.filter(|e| !e.is_empty()) {
            if expected != purchase.updated_at {
                return Err(ToolError::Conflict(format!(
                    "这个采购项已被修改（最新修改时间 {}），请重新读取后再改",
                    purchase.updated_at
                )));
            }
        }
        let mut body = Map::new();
        Self::purchase_fields(&view, user_id, args, &mut body)?;
        match args.get("itemId") {
            None => {}
            Some(Value::Null) => {
                body.insert("itemId".to_string(), Value::Null);
            }
            Some(Value::String(item)) if item.is_empty() => {
                body.insert("itemId".to_string(), Value::Null);
            }
            Some(Value::String(item)) => {
                if !view.items.iter().any(|i| &i.id == item) {
                    return Err(ToolError::NotFound(format!("没有这件物品或已删除：{item}")));
                }
                body.insert("itemId".to_string(), json!(item));
            }
            Some(_) => return Err(ToolError::Invalid("itemId 必须是字符串".to_string())),
        }
        if let Some(paid) = number_arg(args, "paidAmount")? {
            body.insert("paidAmount".to_string(), json!(paid));
        }
        if let Some(date) = date_arg(args, "purchaseDate")? {
            body.insert("purchaseDate".to_string(), json!(date));
        }
        if body.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        let mutation = self.write(
            "PATCH",
            &format!("inventory/spaces/{space_id}/purchases/{id}"),
            space_id,
            Value::Object(body),
        )?;
        let updated = mutation
            .purchases
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| ToolError::Internal("保存后没有返回采购项".to_string()))?;
        let places = Places::new(&view.locations);
        Ok(purchase_json(&view, &places, updated, user_id))
    }

    pub(super) fn receive_purchases(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(super::offline("只能查询"));
        }
        let raw: Vec<Map<String, Value>> = match args.get("entries") {
            Some(Value::Array(values)) => values
                .iter()
                .map(|v| match v {
                    Value::Object(map) => Ok(map.clone()),
                    Value::String(id) => Ok(json!({ "id": id }).as_object().cloned().unwrap()),
                    _ => Err(ToolError::Invalid(
                        "entries 的每一项须是对象（至少含 id）".to_string(),
                    )),
                })
                .collect::<ToolResult<_>>()?,
            Some(_) => return Err(ToolError::Invalid("entries 必须是数组".to_string())),
            None => ids_arg(args)?
                .into_iter()
                .map(|id| json!({ "id": id }).as_object().cloned().unwrap())
                .collect(),
        };
        if raw.is_empty() {
            return Err(ToolError::Invalid(
                "请提供要入库的采购项（entries 或 ids）".to_string(),
            ));
        }
        if raw.len() > MAX_BATCH_ITEMS {
            return Err(ToolError::Invalid(format!(
                "一次最多入库 {MAX_BATCH_ITEMS} 项"
            )));
        }
        let purchase_date = date_arg(args, "purchaseDate")?.flatten();
        let mut entries: Vec<Value> = Vec::new();
        let mut already: Vec<String> = Vec::new();
        for entry in &raw {
            let id = required(entry, "id")?;
            let purchase = find_purchase(&view, id)?;
            if purchase.status == PURCHASE_RECEIVED {
                already.push(purchase.name.clone());
            }
            let mut body = Map::new();
            body.insert("id".to_string(), json!(id));
            if let Some(Some(quantity)) = number_arg(entry, "quantity")? {
                if quantity <= 0.0 {
                    return Err(ToolError::Invalid("quantity 须大于 0".to_string()));
                }
                body.insert("quantity".to_string(), json!(quantity));
            }
            if let Some(Some(paid)) = number_arg(entry, "paidAmount")? {
                body.insert("paidAmount".to_string(), json!(paid));
            }
            if let Some(Some(date)) = date_arg(entry, "expireDate")? {
                body.insert("expireDate".to_string(), json!(date));
            }
            let (given, location) = Self::location_arg(&view, entry, "locationId", "locationPath")?;
            if given {
                body.insert("locationId".to_string(), json!(location));
            }
            entries.push(Value::Object(body));
        }
        let mut body = json!({ "entries": entries });
        if let Some(date) = purchase_date {
            body["purchaseDate"] = json!(date);
        }
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/purchases/receive"),
            space_id,
            body,
        )?;
        let places = Places::new(&view.locations);
        let located = |item: &InventoryItem| {
            item.location_id
                .as_deref()
                .is_some_and(|id| places.get(id).is_some())
        };
        let items: Vec<Value> = mutation
            .items
            .iter()
            .map(|item| {
                let restocked = view.items.iter().any(|i| i.id == item.id);
                json!({
                    "id": item.id,
                    "name": item.name,
                    "result": if restocked { "补货（数量已加到原物品）" } else { "新增物品" },
                    "quantity": format!("{}{}", format_quantity(item.quantity), item.unit),
                    "location": places.path(item.location_id.as_deref()),
                })
            })
            .collect();
        let unplaced: Vec<Value> = mutation
            .items
            .iter()
            .filter(|i| !located(i))
            .map(|i| json!({ "id": i.id, "name": i.name }))
            .collect();
        let mut out = json!({
            "received": mutation.purchases.iter().filter(|p| p.status == PURCHASE_RECEIVED).count(),
            "items": items,
            "unplaced": unplaced,
        });
        if !unplaced.is_empty() {
            out["hint"] = json!("有物品还没有位置，可问用户放在哪里后用 inventory_move_items 补上（ids 为上面 unplaced 的 id）");
        }
        if !already.is_empty() {
            out["alreadyReceived"] = json!(already);
        }
        Ok(out)
    }

    /// 合成一条家庭待办（v3.2.28）。省略 `ids` 时为全部还能发的。
    pub(super) fn send_purchases(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(super::offline("只能查询"));
        }
        if view.space.kind == SPACE_PERSONAL {
            return Err(ToolError::Invalid(
                "个人空间没有家庭待办，请换成家庭空间".to_string(),
            ));
        }
        let entry_id = match str_arg(args, "requestId")?.filter(|r| !r.trim().is_empty()) {
            Some(request) => stable_uuid(&format!("{space_id}:purchase-family:{request}")),
            None => uuid::Uuid::new_v4().to_string(),
        };
        // 同一个 requestId 已经发过：返回当时的结果。
        let sent: Vec<&InventoryPurchase> = view
            .purchases
            .iter()
            .filter(|p| p.family_entry_id.as_deref() == Some(entry_id.as_str()))
            .collect();
        if !sent.is_empty() {
            return Ok(json!({
                "familyTodoId": entry_id,
                "sent": sent.len(),
                "names": sent.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
                "alreadySent": true,
            }));
        }
        let mut skipped: Vec<Value> = Vec::new();
        let ids: Vec<String> = if args.get("ids").is_some_and(|v| !v.is_null()) {
            let mut ids = Vec::new();
            for id in ids_arg(args)? {
                let purchase = find_purchase(&view, &id)?;
                if sendable(purchase) {
                    ids.push(id);
                } else {
                    let reason = match status_text(purchase) {
                        "待购买" => "已经在家庭待办里",
                        other => other,
                    };
                    skipped.push(json!({ "id": id, "name": purchase.name, "reason": reason }));
                }
            }
            ids
        } else {
            view.purchases
                .iter()
                .filter(|p| sendable(p))
                .map(|p| p.id.clone())
                .collect()
        };
        if ids.is_empty() {
            return Err(ToolError::Invalid(
                "没有可以发送的采购项：都已买到、已入库，或已经在家庭待办里".to_string(),
            ));
        }
        if ids.len() > MAX_FAMILY_TODO_PURCHASES {
            return Err(ToolError::Invalid(format!(
                "一次最多发送 {MAX_FAMILY_TODO_PURCHASES} 项，请用 ids 分几次发送"
            )));
        }
        let date = date_arg(args, "date")?.flatten();
        let time = str_arg(args, "time")?
            .map(str::trim)
            .filter(|t| !t.is_empty());
        if let Some(time) = time {
            if date.is_none() {
                return Err(ToolError::Invalid("给了 time 时须同时给 date".to_string()));
            }
            NaiveTime::parse_from_str(time, "%H:%M")
                .map_err(|_| ToolError::Invalid("time 必须是 HH:mm 格式的时间".to_string()))?;
        }
        let names: Vec<&str> = match args.get("assignees") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(one)) => vec![one.as_str()],
            Some(Value::Array(values)) => values
                .iter()
                .map(|v| {
                    v.as_str().ok_or_else(|| {
                        ToolError::Invalid("assignees 须为家庭成员名称的数组".to_string())
                    })
                })
                .collect::<ToolResult<_>>()?,
            Some(_) => {
                return Err(ToolError::Invalid(
                    "assignees 须为家庭成员名称的数组".to_string(),
                ))
            }
        };
        let mut user_ids: Vec<String> = Vec::new();
        for name in names.iter().map(|n| n.trim()).filter(|n| !n.is_empty()) {
            let id = Self::member_id(&view, user_id, name)?;
            if !user_ids.contains(&id) {
                user_ids.push(id);
            }
        }
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/purchases/family-todo"),
            space_id,
            json!({ "id": entry_id, "ids": ids, "startDate": date, "startTime": time, "userIds": user_ids }),
        )?;
        let mut out = json!({
            "familyTodoId": entry_id,
            "sent": mutation.purchases.len(),
            "names": mutation.purchases.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            "date": date,
            "note": "家人都能看到这条待办；勾完成后这些采购项变为“已买到，待入库”，再用 inventory_receive_purchases 入库",
        });
        if !skipped.is_empty() {
            out["skipped"] = json!(skipped);
        }
        Ok(out)
    }

    pub(super) fn delete_purchases(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let ids = ids_arg(args)?;
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/purchases/delete"),
            space_id,
            json!({ "ids": ids }),
        )?;
        Ok(json!({
            "deleted": mutation.purchases.len(),
            "purchases": mutation.purchases.iter().map(|p| json!({ "id": p.id, "name": p.name })).collect::<Vec<_>>(),
            "note": "采购项删除后不进回收站；已入库的物品不受影响",
        }))
    }
}

/// 采购工具的参数说明（`tools.rs` 用）。
pub fn purchase_field_schema() -> Map<String, Value> {
    json!({
        "name": { "type": "string", "description": "要买的东西，最多 40 字（给了 itemId 时以物品名称为准）" },
        "quantity": { "type": "number", "exclusiveMinimum": 0, "description": "数量，默认 1（补货默认为库存提醒值）" },
        "unit": { "type": "string", "description": "单位，如 盒、包、件" },
        "category": { "type": ["string", "null"], "description": "分类名称；null 或“未分类”为清除" },
        "estPrice": { "type": ["number", "null"], "description": "预计单价（元）；null 清除" },
        "channel": { "type": "string", "description": "购买渠道，如 京东、超市，最多 20 字" },
        "link": { "type": "string", "description": "商品链接，须是 http(s) 地址；空串清除" },
        "needBy": { "type": ["string", "null"], "description": "希望在这天前买到 YYYY-MM-DD；null 清除" },
        "assignee": { "type": ["string", "null"], "description": "谁去买：me（我）或家庭成员的 ID / 账号 / 昵称；null 不指定；个人空间忽略" },
        "note": { "type": "string", "description": "备注（规格、口味等），最多 500 字" },
        "locationId": { "type": ["string", "null"], "description": "买回来放到的位置 ID（补货时忽略，跟着物品走）" },
        "locationPath": { "type": "string", "description": "买回来放到的位置路径，如“厨房 › 冰箱”" },
        "unplaced": { "type": "boolean", "description": "true 表示还没想好放哪（入库时再定）" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}
