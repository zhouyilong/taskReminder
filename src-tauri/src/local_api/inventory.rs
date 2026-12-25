//! 本地接口的物品管理工具（v3.2.10）：找东西、空间与位置、需关注、物品详情，以及（允许修改时）
//! 新增 / 修改 / 移动物品、新建位置，（允许删除时）删除物品到回收站。
//!
//! - 只在云端模式且服务端支持收纳时可用；能访问的空间由本机设置 `inventory_scope` 决定。
//! - 数据来自内存镜像：每个空间第一次用时拉快照，之后每次查询前按 `seq` 补拉一次增量（很小），
//!   游标过期（410）时重新拉快照；连不上服务端时用镜像里已有的数据回答并标 `stale`。
//! - 写入走与界面相同的服务端接口，带 `X-Client-Source: local-api`（服务端在动态里标“经本地 AI”）。
//! - 照片（v3.2.12）：读取本机图片文件或 base64，按界面同样的规格重新编码后秒传 / 上传，再写进物品。
//! - 采购（v3.2.24）：采购清单的查看、添加、修改、入库、删除与发到家庭待办（v3.2.28），见子模块 `purchase`。

mod purchase;

pub use purchase::purchase_field_schema;

use std::collections::HashMap;
use std::sync::Mutex;

use chrono::NaiveDate;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use task_reminder_core::inventory::{
    format_quantity, status_label, InventoryActivityPage, InventoryCategory, InventoryItem,
    InventoryLocation, InventoryMember, InventoryMutation, InventoryPhoto, InventoryPurchase,
    InventorySnapshot, InventorySpace, InventorySpaceList, LOCATION_KINDS, MAX_PHOTOS_PER_ITEM,
    PURCHASE_PENDING, SPACE_PERSONAL,
};

use super::inventory_photo as photo;
use super::inventory_query::{self as q, Places};
use super::tools::{ToolError, ToolResult};
use crate::models::InventoryScope;

/// 找东西默认 / 最多返回条数。
const DEFAULT_LIMIT: usize = 20;
const MAX_LIMIT: usize = 50;
const MAX_MOVE: usize = 50;
const MAX_REMINDER_DAYS: i64 = 90;

/// 一次 HTTP 请求的结果：状态码与 JSON（错误时是 `{ code, message }`）。
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub body: Value,
}

/// 云端账号与服务端能力。
#[derive(Clone, Debug, Default)]
pub struct RemoteStatus {
    pub cloud: bool,
    pub supported: bool,
    /// 服务端支持采购（v3.2.24）。
    pub purchase: bool,
    /// 服务端支持把采购发到家庭待办（v3.2.28）。
    pub purchase_family: bool,
    pub user_id: String,
}

/// 访问收纳服务端的方式（正式实现见 `backend.rs`，测试用内存实现）。网络不通时返回 `Err(说明)`。
pub trait Remote: Send + Sync {
    fn status(&self) -> RemoteStatus;
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Reply, String>;
    /// 上传一张已压缩的照片（服务端已有同一内容时秒传），返回 SHA-256；失败返回说明（v3.2.12）。
    fn upload_photo(&self, bytes: Vec<u8>) -> Result<String, String>;
    /// 写入成功后通知界面（已打开的收纳页立即刷新）。
    fn changed(&self, space_id: &str, seq: i64);
}

#[derive(Clone)]
struct CachedSpace {
    space: InventorySpace,
    members: Vec<InventoryMember>,
    seq: i64,
    locations: HashMap<String, InventoryLocation>,
    categories: HashMap<String, InventoryCategory>,
    items: HashMap<String, InventoryItem>,
    purchases: HashMap<String, InventoryPurchase>,
    synced_at: String,
}

impl CachedSpace {
    fn from_snapshot(snapshot: InventorySnapshot) -> Self {
        let mut cached = Self {
            seq: snapshot.seq,
            space: snapshot.space,
            members: snapshot.members,
            locations: HashMap::new(),
            categories: HashMap::new(),
            items: HashMap::new(),
            purchases: HashMap::new(),
            synced_at: crate::time::now_string(),
        };
        cached.merge(
            snapshot.locations,
            snapshot.categories,
            snapshot.items,
            snapshot.purchases,
        );
        cached
    }

    fn merge(
        &mut self,
        locations: Vec<InventoryLocation>,
        categories: Vec<InventoryCategory>,
        items: Vec<InventoryItem>,
        purchases: Vec<InventoryPurchase>,
    ) {
        for row in purchases {
            if self.purchases.get(&row.id).is_some_and(|c| c.seq > row.seq) {
                continue;
            }
            if row.deleted_at.is_some() {
                self.purchases.remove(&row.id);
            } else {
                self.purchases.insert(row.id.clone(), row);
            }
        }
        for row in locations {
            if self.locations.get(&row.id).is_some_and(|c| c.seq > row.seq) {
                continue;
            }
            if row.deleted_at.is_some() {
                self.locations.remove(&row.id);
            } else {
                self.locations.insert(row.id.clone(), row);
            }
        }
        for row in categories {
            if self
                .categories
                .get(&row.id)
                .is_some_and(|c| c.seq > row.seq)
            {
                continue;
            }
            if row.deleted_at.is_some() {
                self.categories.remove(&row.id);
            } else {
                self.categories.insert(row.id.clone(), row);
            }
        }
        for row in items {
            if self.items.get(&row.id).is_some_and(|c| c.seq > row.seq) {
                continue;
            }
            if row.deleted_at.is_some() {
                self.items.remove(&row.id);
            } else {
                self.items.insert(row.id.clone(), row);
            }
        }
    }
}

/// 一个空间的只读视图（查询时用）。
pub struct SpaceView {
    pub space: InventorySpace,
    pub members: Vec<InventoryMember>,
    pub locations: Vec<InventoryLocation>,
    pub categories: Vec<InventoryCategory>,
    pub items: Vec<InventoryItem>,
    pub purchases: Vec<InventoryPurchase>,
    pub stale: bool,
    pub synced_at: String,
}

impl SpaceView {
    fn category_name(&self, id: Option<&str>) -> Option<&str> {
        id.and_then(|id| self.categories.iter().find(|c| c.id == id))
            .map(|c| c.name.as_str())
    }

    fn member_name(&self, id: &str) -> String {
        self.members
            .iter()
            .find(|m| m.user_id == id)
            .map(|m| {
                if m.nickname.trim().is_empty() {
                    m.username.clone()
                } else {
                    m.nickname.trim().to_string()
                }
            })
            .unwrap_or_else(|| "已退出成员".to_string())
    }
}

/// 收纳工具的执行者：持有镜像，按访问范围过滤空间。
pub struct InventoryTools {
    remote: Box<dyn Remote>,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    user_id: String,
    spaces: Option<(Vec<InventorySpace>, String)>,
    data: HashMap<String, CachedSpace>,
}

pub(super) fn http_error(reply: &Reply) -> ToolError {
    let message = reply
        .body
        .get("message")
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("服务端返回错误（HTTP {}）", reply.status));
    match reply.status {
        400 | 413 | 422 => ToolError::Invalid(message),
        403 => ToolError::Forbidden(message),
        404 => ToolError::NotFound(message),
        409 => ToolError::Conflict(message),
        _ => ToolError::Unavailable(message),
    }
}

fn offline(detail: &str) -> ToolError {
    ToolError::Unavailable(format!("连不上云端，暂时无法访问物品管理（{}）", detail))
}

pub(super) fn parse<T: serde::de::DeserializeOwned>(value: Value) -> ToolResult<T> {
    serde_json::from_value(value)
        .map_err(|err| ToolError::Internal(format!("解析服务端响应失败：{}", err)))
}

impl InventoryTools {
    pub fn new(remote: Box<dyn Remote>) -> Self {
        Self {
            remote,
            cache: Mutex::new(Cache::default()),
        }
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 检查运行条件；账号变了就清空镜像。返回账号与服务端能力。
    fn ready(&self, scope: InventoryScope) -> ToolResult<RemoteStatus> {
        if scope == InventoryScope::None {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了物品管理的访问".to_string(),
            ));
        }
        let status = self.remote.status();
        if !status.cloud {
            return Err(ToolError::Unavailable(
                "物品管理需要云端模式并登录".to_string(),
            ));
        }
        let mut cache = self.cache();
        if cache.user_id != status.user_id {
            *cache = Cache {
                user_id: status.user_id.clone(),
                ..Cache::default()
            };
        }
        drop(cache);
        if !status.supported {
            return Err(ToolError::Unavailable(
                "当前服务端版本不支持物品管理".to_string(),
            ));
        }
        Ok(status)
    }

    /// 可访问的空间（按范围过滤）；连不上时用上次的列表。
    fn spaces(&self, scope: InventoryScope) -> ToolResult<(Vec<InventorySpace>, bool, String)> {
        let (spaces, stale, synced_at) = match self.remote.request("GET", "inventory/spaces", None)
        {
            Ok(reply) if (200..300).contains(&reply.status) => {
                let list: InventorySpaceList = parse(reply.body)?;
                let now = crate::time::now_string();
                self.cache().spaces = Some((list.spaces.clone(), now.clone()));
                (list.spaces, false, now)
            }
            Ok(reply) => return Err(http_error(&reply)),
            Err(detail) => match self.cache().spaces.clone() {
                Some((spaces, at)) => (spaces, true, at),
                None => return Err(offline(&detail)),
            },
        };
        let allowed = spaces
            .into_iter()
            .filter(|s| scope == InventoryScope::All || s.kind == SPACE_PERSONAL)
            .collect();
        Ok((allowed, stale, synced_at))
    }

    fn allowed_space(&self, scope: InventoryScope, space_id: &str) -> ToolResult<InventorySpace> {
        self.spaces(scope)?
            .0
            .into_iter()
            .find(|s| s.id == space_id)
            .ok_or_else(|| {
                ToolError::NotFound(format!(
                    "没有这个空间或无权访问：{space_id}（可用 inventory_list_spaces 查看）"
                ))
            })
    }

    /// 取空间数据：有镜像时按序号补拉增量，410 时重拉快照；连不上时用镜像（标 stale）。
    fn view(&self, space_id: &str) -> ToolResult<SpaceView> {
        let cached_seq = self.cache().data.get(space_id).map(|c| c.seq);
        let refreshed: Result<(), String> = match cached_seq {
            Some(seq) => {
                match self.remote.request(
                    "GET",
                    &format!("inventory/spaces/{space_id}/changes?after={seq}"),
                    None,
                ) {
                    Ok(reply) if (200..300).contains(&reply.status) => {
                        let changes: InventorySnapshot = parse(reply.body)?;
                        let mut cache = self.cache();
                        if let Some(entry) = cache.data.get_mut(space_id) {
                            entry.merge(
                                changes.locations,
                                changes.categories,
                                changes.items,
                                changes.purchases,
                            );
                            entry.members = changes.members;
                            entry.space = changes.space;
                            entry.seq = entry.seq.max(changes.seq);
                            entry.synced_at = crate::time::now_string();
                        }
                        Ok(())
                    }
                    Ok(reply) if reply.status == 410 => self.load_snapshot(space_id),
                    Ok(reply) => {
                        if reply.status == 404 {
                            self.cache().data.remove(space_id);
                        }
                        return Err(http_error(&reply));
                    }
                    Err(detail) => Err(detail),
                }
            }
            None => self.load_snapshot(space_id),
        };
        let cache = self.cache();
        let entry = match (cache.data.get(space_id), &refreshed) {
            (Some(entry), _) => entry,
            (None, Err(detail)) => return Err(offline(detail)),
            (None, Ok(())) => return Err(ToolError::Internal("读取空间数据失败".to_string())),
        };
        Ok(SpaceView {
            space: entry.space.clone(),
            members: entry.members.clone(),
            locations: entry.locations.values().cloned().collect(),
            categories: entry.categories.values().cloned().collect(),
            items: entry.items.values().cloned().collect(),
            purchases: entry.purchases.values().cloned().collect(),
            stale: refreshed.is_err(),
            synced_at: entry.synced_at.clone(),
        })
    }

    /// 拉快照写入镜像；网络不通返回 `Err(说明)`，服务端错误直接作为工具错误返回。
    fn load_snapshot(&self, space_id: &str) -> Result<(), String> {
        match self.remote.request(
            "GET",
            &format!("inventory/spaces/{space_id}/snapshot"),
            None,
        ) {
            Ok(reply) if (200..300).contains(&reply.status) => {
                let snapshot: InventorySnapshot =
                    serde_json::from_value(reply.body).map_err(|e| e.to_string())?;
                self.cache()
                    .data
                    .insert(space_id.to_string(), CachedSpace::from_snapshot(snapshot));
                Ok(())
            }
            Ok(reply) => Err(http_error(&reply).message()),
            Err(detail) => Err(detail),
        }
    }

    /// 写入：带来源头，成功后把返回的行合并进镜像并通知界面。
    fn write(
        &self,
        method: &str,
        path: &str,
        space_id: &str,
        body: Value,
    ) -> ToolResult<InventoryMutation> {
        let reply = self
            .remote
            .request(method, path, Some(body))
            .map_err(|detail| offline(&detail))?;
        if !(200..300).contains(&reply.status) {
            return Err(http_error(&reply));
        }
        let mutation: InventoryMutation = parse(reply.body)?;
        {
            let mut cache = self.cache();
            if let Some(entry) = cache.data.get_mut(space_id) {
                entry.merge(
                    mutation.locations.clone(),
                    mutation.categories.clone(),
                    mutation.items.clone(),
                    mutation.purchases.clone(),
                );
                // 只有紧接着本机序号时才前移，否则下次查询补拉（不漏家人的改动）。
                if mutation.seq == entry.seq + 1 {
                    entry.seq = mutation.seq;
                }
            }
        }
        self.remote.changed(space_id, mutation.seq);
        Ok(mutation)
    }

    pub fn run(
        &self,
        scope: InventoryScope,
        name: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let status = self.ready(scope)?;
        let user_id = status.user_id;
        if name.contains("_purchase") && !status.purchase {
            return Err(ToolError::Unavailable(
                "当前服务端版本不支持采购（需要 3.2.24 或更高）".to_string(),
            ));
        }
        if name == "inventory_send_purchases" && !status.purchase_family {
            return Err(ToolError::Unavailable(
                "服务端不支持把采购发到家庭待办（需要 3.2.28 或更高，并开启家庭日历）".to_string(),
            ));
        }
        match name {
            "inventory_list_spaces" => self.list_spaces(scope),
            "inventory_find" => self.find(scope, &user_id, args),
            "inventory_get_item" => self.get_item(scope, &user_id, args),
            "inventory_list_locations" => self.list_locations(scope, args),
            "inventory_reminders" => self.reminders(scope, &user_id, args),
            "inventory_create_item" => self.create_item(scope, &user_id, args),
            "inventory_update_item" => self.update_item(scope, &user_id, args),
            "inventory_move_items" => self.move_items(scope, args),
            "inventory_create_location" => self.create_location(scope, args),
            "inventory_delete_items" => self.delete_items(scope, args),
            "inventory_add_photos" => self.add_photos(scope, user_id.as_str(), args),
            "inventory_remove_photos" => self.remove_photos(scope, user_id.as_str(), args),
            "inventory_list_purchases" => self.list_purchases(scope, &user_id, args),
            "inventory_add_purchase" => self.add_purchase(scope, &user_id, args),
            "inventory_update_purchase" => self.update_purchase(scope, &user_id, args),
            "inventory_receive_purchases" => self.receive_purchases(scope, args),
            "inventory_send_purchases" => self.send_purchases(scope, &user_id, args),
            "inventory_delete_purchases" => self.delete_purchases(scope, args),
            _ => Err(ToolError::NotFound(format!("没有这个工具：{}", name))),
        }
    }

    // ---------- 读 ----------

    fn list_spaces(&self, scope: InventoryScope) -> ToolResult<Value> {
        let (spaces, stale, synced_at) = self.spaces(scope)?;
        let list: Vec<Value> = spaces
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "kind": if s.kind == SPACE_PERSONAL { "个人空间" } else { "家庭" },
                    "myRole": if s.my_role == "owner" { "管理员" } else { "成员" },
                    "memberCount": s.member_count,
                    "itemCount": s.item_count,
                })
            })
            .collect();
        Ok(with_staleness(json!({ "spaces": list }), stale, &synced_at))
    }

    /// 要查的空间：指定了就只查那一个（须在范围内），否则全部可访问的空间。
    fn target_spaces(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<Vec<InventorySpace>> {
        match str_arg(args, "spaceId")? {
            Some(id) => Ok(vec![self.allowed_space(scope, id)?]),
            None => Ok(self.spaces(scope)?.0),
        }
    }

    fn find(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let query = str_arg(args, "query")?
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .ok_or_else(|| ToolError::Invalid("请提供要找的东西（query）".to_string()))?;
        let include_inactive = bool_arg(args, "includeInactive")?.unwrap_or(false);
        let limit = int_arg(args, "limit")?
            .map(|n| n.clamp(1, MAX_LIMIT as i64) as usize)
            .unwrap_or(DEFAULT_LIMIT);
        let terms = q::search_terms(query);
        let mut results: Vec<(String, Value)> = Vec::new();
        let mut stale = false;
        let mut synced: Vec<String> = Vec::new();
        for space in self.target_spaces(scope, args)? {
            let view = self.view(&space.id)?;
            stale |= view.stale;
            if view.stale {
                synced.push(view.synced_at.clone());
            }
            let places = Places::new(&view.locations);
            for item in &view.items {
                if !include_inactive && q::is_inactive(item) {
                    continue;
                }
                if q::matches(
                    item,
                    &terms,
                    &places,
                    view.category_name(item.category_id.as_deref()),
                ) {
                    results.push((
                        item.updated_at.clone(),
                        item_summary(&view, &places, item, user_id),
                    ));
                }
            }
        }
        results.sort_by(|a, b| b.0.cmp(&a.0));
        let total = results.len();
        let list: Vec<Value> = results.into_iter().take(limit).map(|(_, v)| v).collect();
        let mut out = json!({ "query": query, "total": total, "results": list });
        if total == 0 {
            out["hint"] = json!("没有找到。可换个说法，或用 #标签、位置名（如“书房”）查找");
        }
        Ok(with_staleness(
            out,
            stale,
            synced.first().map(String::as_str).unwrap_or_default(),
        ))
    }

    fn get_item(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let id = required(args, "id")?;
        let view = self.view(space_id)?;
        let places = Places::new(&view.locations);
        let item = view
            .items
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ToolError::NotFound(format!("没有这件物品或已删除：{id}")))?;
        let mut out = item_detail(&view, &places, item, user_id);
        match self.remote.request(
            "GET",
            &format!("inventory/spaces/{space_id}/activities?targetId={id}"),
            None,
        ) {
            Ok(reply) if (200..300).contains(&reply.status) => {
                if let Ok(page) = serde_json::from_value::<InventoryActivityPage>(reply.body) {
                    out["history"] = json!(page
                        .items
                        .iter()
                        .take(10)
                        .map(|a| json!({
                            "time": a.created_at,
                            "by": a.actor_name,
                            "action": a.action,
                            "summary": a.summary,
                        }))
                        .collect::<Vec<_>>());
                }
            }
            _ => out["history"] = json!([]),
        }
        Ok(with_staleness(out, view.stale, &view.synced_at))
    }

    fn list_locations(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let view = self.view(space_id)?;
        let places = Places::new(&view.locations);
        let parent = str_arg(args, "parentId")?;
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let mut unplaced = 0usize;
        for item in view.items.iter().filter(|i| !q::is_inactive(i)) {
            match item
                .location_id
                .as_deref()
                .filter(|l| places.get(l).is_some())
            {
                Some(mut current) => loop {
                    *counts.entry(current).or_default() += 1;
                    match places
                        .get(current)
                        .and_then(|l| l.parent_id.as_deref())
                        .filter(|p| places.get(p).is_some())
                    {
                        Some(next) => current = next,
                        None => break,
                    }
                },
                None => unplaced += 1,
            }
        }
        let mut rows: Vec<(String, Value)> = view
            .locations
            .iter()
            .filter(|l| match parent {
                Some(p) => l.parent_id.as_deref() == Some(p),
                None => true,
            })
            .map(|l| {
                let path = places.path(Some(&l.id));
                (
                    path.clone(),
                    json!({
                        "id": l.id,
                        "name": l.name,
                        "kind": kind_label(&l.kind),
                        "path": path,
                        "parentId": l.parent_id,
                        "itemCount": counts.get(l.id.as_str()).copied().unwrap_or(0),
                    }),
                )
            })
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let out = json!({
            "space": view.space.name,
            "locations": rows.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
            "unplacedCount": unplaced,
        });
        Ok(with_staleness(out, view.stale, &view.synced_at))
    }

    fn reminders(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let days = int_arg(args, "days")?
            .unwrap_or(30)
            .clamp(0, MAX_REMINDER_DAYS);
        let today = crate::time::now().date();
        let mut entries: Vec<Value> = Vec::new();
        let mut stale = false;
        for space in self.target_spaces(scope, args)? {
            let view = self.view(&space.id)?;
            stale |= view.stale;
            let places = Places::new(&view.locations);
            for reminder in q::reminders(&view.items, today, days) {
                let mut entry = item_summary(&view, &places, reminder.item, user_id);
                entry["reminder"] = json!(match reminder.kind {
                    "expired" => "已过期",
                    "soon" => "即将到期",
                    "warranty" => "保修将到期",
                    "lowstock" => "库存不足",
                    _ => "借出未还",
                });
                entry["state"] = json!(q::reminder_state(&reminder));
                entry["date"] = json!(reminder.date);
                if reminder.kind == "lowstock" {
                    entry["inPurchaseList"] = json!(view.purchases.iter().any(|p| {
                        p.status == PURCHASE_PENDING
                            && p.item_id.as_deref() == Some(&reminder.item.id)
                    }));
                }
                entries.push(entry);
            }
        }
        Ok(with_staleness(
            json!({ "days": days, "total": entries.len(), "reminders": entries }),
            stale,
            "",
        ))
    }

    // ---------- 写 ----------

    /// `locationId` / `locationPath` / `unplaced` 解析为位置 ID（`None` 为未放置）。参数都没给时返回 `Ok(None)` 且 `given = false`。
    fn location_arg(
        view: &SpaceView,
        args: &Map<String, Value>,
        id_key: &str,
        path_key: &str,
    ) -> ToolResult<(bool, Option<String>)> {
        if bool_arg(args, "unplaced")? == Some(true) {
            return Ok((true, None));
        }
        let places = Places::new(&view.locations);
        if let Some(id) = str_arg(args, id_key)?.filter(|v| !v.is_empty()) {
            places
                .get(id)
                .ok_or_else(|| ToolError::NotFound(format!("没有这个位置：{id}")))?;
            return Ok((true, Some(id.to_string())));
        }
        if let Some(path) = str_arg(args, path_key)?.filter(|v| !v.trim().is_empty()) {
            let location = places
                .resolve_in_space(&view.space.name, path)
                .map_err(ToolError::Invalid)?;
            return Ok((true, Some(location.id.clone())));
        }
        Ok((false, None))
    }

    fn category_arg(
        view: &SpaceView,
        args: &Map<String, Value>,
    ) -> ToolResult<Option<Option<String>>> {
        if let Some(id) = str_arg(args, "categoryId")? {
            if id.is_empty() {
                return Ok(Some(None));
            }
            view.categories
                .iter()
                .find(|c| c.id == id)
                .ok_or_else(|| ToolError::NotFound(format!("没有这个分类：{id}")))?;
            return Ok(Some(Some(id.to_string())));
        }
        match args.get("category") {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(name)) if name.trim().is_empty() || name.trim() == "未分类" => {
                Ok(Some(None))
            }
            Some(Value::String(name)) => {
                let wanted = name.trim().to_lowercase();
                view.categories
                    .iter()
                    .find(|c| c.name.to_lowercase() == wanted)
                    .map(|c| Some(Some(c.id.clone())))
                    .ok_or_else(|| {
                        ToolError::Invalid(format!(
                            "没有分类“{}”。现有分类：{}",
                            name.trim(),
                            view.categories
                                .iter()
                                .map(|c| c.name.as_str())
                                .collect::<Vec<_>>()
                                .join("、")
                        ))
                    })
            }
            Some(_) => Err(ToolError::Invalid("category 必须是字符串".to_string())),
        }
    }

    fn owner_arg(
        view: &SpaceView,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Option<Option<String>>> {
        match args.get("owner") {
            None => Ok(None),
            Some(Value::Null) => Ok(Some(None)),
            Some(Value::String(value)) => {
                if view.space.kind == SPACE_PERSONAL {
                    return Ok(Some(None));
                }
                match value.trim() {
                    "" | "public" | "公共" | "家庭公共" => Ok(Some(None)),
                    "me" | "我" => Ok(Some(Some(user_id.to_string()))),
                    other => view
                        .members
                        .iter()
                        .find(|m| {
                            m.user_id == other || m.username == other || m.nickname.trim() == other
                        })
                        .map(|m| Some(Some(m.user_id.clone())))
                        .ok_or_else(|| ToolError::Invalid(format!("“{other}”不是这个家庭的成员"))),
                }
            }
            Some(_) => Err(ToolError::Invalid("owner 必须是字符串".to_string())),
        }
    }

    /// 物品的普通字段（新建与修改共用）：省略 = 不改，`null` = 清除。
    fn item_fields(args: &Map<String, Value>, body: &mut Map<String, Value>) -> ToolResult<()> {
        for key in ["name", "unit", "note"] {
            if let Some(value) = str_arg(args, key)? {
                body.insert(key.to_string(), json!(value));
            }
        }
        for key in ["quantity", "minQuantity", "price"] {
            match args.get(key) {
                None => {}
                Some(Value::Null) if key != "quantity" => {
                    body.insert(key.to_string(), Value::Null);
                }
                Some(value) => {
                    let number = value
                        .as_f64()
                        .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
                        .ok_or_else(|| ToolError::Invalid(format!("{key} 必须是数字")))?;
                    body.insert(key.to_string(), json!(number));
                }
            }
        }
        if let Some(status) = str_arg(args, "status")? {
            let status = match status {
                "收纳中" => "stored",
                "在用" => "in_use",
                "借出" => "lent",
                "已用完" => "used_up",
                "已处理" => "disposed",
                other => other,
            };
            body.insert("status".to_string(), json!(status));
        }
        for key in [
            "expireDate",
            "warrantyUntil",
            "purchaseDate",
            "lentDue",
            "lentTo",
        ] {
            match args.get(key) {
                None => {}
                Some(Value::Null) => {
                    body.insert(key.to_string(), Value::Null);
                }
                Some(Value::String(text)) if text.trim().is_empty() => {
                    body.insert(key.to_string(), Value::Null);
                }
                Some(Value::String(text)) => {
                    if key != "lentTo"
                        && NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d").is_err()
                    {
                        return Err(ToolError::Invalid(format!(
                            "{key} 必须是 YYYY-MM-DD 格式的日期"
                        )));
                    }
                    body.insert(key.to_string(), json!(text.trim()));
                }
                Some(_) => return Err(ToolError::Invalid(format!("{key} 必须是字符串"))),
            }
        }
        if let Some(tags) = args.get("tags") {
            let list: Vec<String> = match tags {
                Value::Null => Vec::new(),
                Value::Array(values) => values
                    .iter()
                    .map(|v| {
                        v.as_str()
                            .map(str::to_string)
                            .ok_or_else(|| ToolError::Invalid("tags 必须是字符串数组".to_string()))
                    })
                    .collect::<ToolResult<_>>()?,
                _ => return Err(ToolError::Invalid("tags 必须是字符串数组".to_string())),
            };
            body.insert("tags".to_string(), json!(list));
        }
        // 借出时要有借给谁：给了借出对象但没给状态时，自动设为借出。
        if body.get("lentTo").is_some_and(|v| v.is_string()) && !body.contains_key("status") {
            body.insert("status".to_string(), json!("lent"));
        }
        Ok(())
    }

    fn create_item(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        required(args, "name")?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(offline("只能查询"));
        }
        let mut body = Map::new();
        let id = match str_arg(args, "requestId")?.filter(|r| !r.trim().is_empty()) {
            Some(request) => stable_uuid(&format!("{space_id}:{request}")),
            None => uuid::Uuid::new_v4().to_string(),
        };
        body.insert("id".to_string(), json!(id));
        Self::item_fields(args, &mut body)?;
        let (_, location) = Self::location_arg(&view, args, "locationId", "locationPath")?;
        body.insert("locationId".to_string(), json!(location));
        if let Some(category) = Self::category_arg(&view, args)? {
            body.insert("categoryId".to_string(), json!(category));
        }
        if let Some(owner) = Self::owner_arg(&view, user_id, args)? {
            body.insert("ownerUserId".to_string(), json!(owner));
        }
        // 照片（v3.2.12）：先校验其他参数再上传，避免白传。
        let photos = self.upload_photos(args.get("photos"), 0)?;
        if !photos.is_empty() {
            body.insert("photos".to_string(), json!(photos));
        }
        // 新建接口里没有的值不能是 null（服务端按缺省处理）。
        body.retain(|_, v| !v.is_null());
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/items"),
            space_id,
            Value::Object(body),
        )?;
        self.mutated_item(space_id, user_id, &mutation, &id)
    }

    fn update_item(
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
            return Err(offline("只能查询"));
        }
        let item = view
            .items
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ToolError::NotFound(format!("没有这件物品或已删除：{id}")))?;
        if let Some(expected) = str_arg(args, "expectedUpdatedAt")?.filter(|e| !e.is_empty()) {
            if expected != item.updated_at {
                return Err(ToolError::Conflict(format!(
                    "这件物品已被修改（最新修改时间 {}），请重新读取后再改",
                    item.updated_at
                )));
            }
        }
        let mut body = Map::new();
        Self::item_fields(args, &mut body)?;
        let (given, location) = Self::location_arg(&view, args, "locationId", "locationPath")?;
        if given {
            body.insert("locationId".to_string(), json!(location));
        }
        if let Some(category) = Self::category_arg(&view, args)? {
            body.insert("categoryId".to_string(), json!(category));
        }
        if let Some(owner) = Self::owner_arg(&view, user_id, args)? {
            body.insert("ownerUserId".to_string(), json!(owner));
        }
        if body.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        let mutation = self.write(
            "PATCH",
            &format!("inventory/spaces/{space_id}/items/{id}"),
            space_id,
            Value::Object(body),
        )?;
        self.mutated_item(space_id, user_id, &mutation, id)
    }

    fn move_items(&self, scope: InventoryScope, args: &Map<String, Value>) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let ids = ids_arg(args)?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(offline("只能查询"));
        }
        let (given, location) = Self::location_arg(&view, args, "locationId", "locationPath")?;
        if !given {
            return Err(ToolError::Invalid(
                "请提供目标位置：locationId、locationPath，或 unplaced: true".to_string(),
            ));
        }
        let missing: Vec<&String> = ids
            .iter()
            .filter(|id| !view.items.iter().any(|i| &i.id == *id))
            .collect();
        if !missing.is_empty() {
            return Err(ToolError::NotFound(format!(
                "没有这些物品或已删除：{}",
                missing
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            )));
        }
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/items/batch"),
            space_id,
            json!({ "ids": ids, "locationId": location }),
        )?;
        let places = Places::new(&view.locations);
        Ok(json!({
            "moved": mutation.items.len(),
            "to": places.path(location.as_deref()),
            "items": mutation.items.iter().map(|i| json!({ "id": i.id, "name": i.name })).collect::<Vec<_>>(),
        }))
    }

    fn create_location(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let name = required(args, "name")?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(offline("只能查询"));
        }
        let (_, parent) = Self::location_arg(&view, args, "parentId", "parentPath")?;
        let places = Places::new(&view.locations);
        let kind = match str_arg(args, "kind")? {
            Some(kind) => {
                let kind = match kind {
                    "房间" => "room",
                    "家具" => "furniture",
                    "收纳容器" | "容器" | "箱子" => "container",
                    "区域" => "area",
                    other => other,
                };
                if !LOCATION_KINDS.contains(&kind) {
                    return Err(ToolError::Invalid(
                        "kind 只能是 room、furniture、container、area".to_string(),
                    ));
                }
                kind.to_string()
            }
            None => match parent
                .as_deref()
                .and_then(|p| places.get(p))
                .map(|l| l.kind.as_str())
            {
                None => "room".to_string(),
                Some("room") => "furniture".to_string(),
                Some("furniture") => "area".to_string(),
                Some(_) => "container".to_string(),
            },
        };
        let id = match str_arg(args, "requestId")?.filter(|r| !r.trim().is_empty()) {
            Some(request) => stable_uuid(&format!("{space_id}:location:{request}")),
            None => uuid::Uuid::new_v4().to_string(),
        };
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/locations"),
            space_id,
            json!({
                "id": id,
                "parentId": parent,
                "name": name,
                "kind": kind,
                "note": str_arg(args, "note")?.unwrap_or_default(),
            }),
        )?;
        let created = mutation
            .locations
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| ToolError::Internal("新建位置后没有返回结果".to_string()))?;
        let mut locations = view.locations.clone();
        locations.push(created.clone());
        let places = Places::new(&locations);
        Ok(json!({
            "id": created.id,
            "name": created.name,
            "kind": kind_label(&created.kind),
            "path": places.path(Some(&created.id)),
        }))
    }

    fn delete_items(&self, scope: InventoryScope, args: &Map<String, Value>) -> ToolResult<Value> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let ids = ids_arg(args)?;
        let mutation = self.write(
            "POST",
            &format!("inventory/spaces/{space_id}/items/delete"),
            space_id,
            json!({ "ids": ids }),
        )?;
        Ok(json!({
            "deleted": mutation.items.len(),
            "items": mutation.items.iter().map(|i| json!({ "id": i.id, "name": i.name })).collect::<Vec<_>>(),
            "note": "已移到回收站，30 天内可在物品管理的回收站恢复",
        }))
    }

    // ---------- 照片（v3.2.12） ----------

    /// 读取、重新编码并上传照片（大图与缩略图）。`existing` 为物品已有的张数。
    fn upload_photos(
        &self,
        value: Option<&Value>,
        existing: usize,
    ) -> ToolResult<Vec<InventoryPhoto>> {
        let room = MAX_PHOTOS_PER_ITEM.saturating_sub(existing);
        let sources = photo::parse_sources(value, MAX_PHOTOS_PER_ITEM)?;
        if sources.len() > room {
            return Err(ToolError::Invalid(format!(
                "每件物品最多 {MAX_PHOTOS_PER_ITEM} 张照片，已有 {existing} 张，最多还能加 {room} 张"
            )));
        }
        // 先全部读出并编码：有一张读不了就整体不传。
        let encoded = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                photo::read_source(source)
                    .and_then(|bytes| photo::encode(&bytes))
                    .map_err(|err| match err {
                        ToolError::Invalid(message) if sources.len() > 1 => {
                            ToolError::Invalid(format!("第 {} 张：{message}", index + 1))
                        }
                        other => other,
                    })
            })
            .collect::<ToolResult<Vec<_>>>()?;
        let upload = |bytes: Vec<u8>| {
            self.remote
                .upload_photo(bytes)
                .map_err(|detail| ToolError::Unavailable(format!("上传照片失败：{detail}")))
        };
        encoded
            .into_iter()
            .map(|photo| {
                Ok(InventoryPhoto {
                    sha256: upload(photo.full)?,
                    thumb: upload(photo.thumb)?,
                    width: photo.width,
                    height: photo.height,
                })
            })
            .collect()
    }

    /// 照片相关工具的公共部分：校验空间与物品、乐观并发，返回当前物品。
    fn photo_target(
        &self,
        scope: InventoryScope,
        args: &Map<String, Value>,
    ) -> ToolResult<(String, InventoryItem)> {
        let space_id = required(args, "spaceId")?;
        self.allowed_space(scope, space_id)?;
        let id = required(args, "id")?;
        let view = self.view(space_id)?;
        if view.stale {
            return Err(offline("只能查询"));
        }
        let item = view
            .items
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ToolError::NotFound(format!("没有这件物品或已删除：{id}")))?;
        if let Some(expected) = str_arg(args, "expectedUpdatedAt")?.filter(|e| !e.is_empty()) {
            if expected != item.updated_at {
                return Err(ToolError::Conflict(format!(
                    "这件物品已被修改（最新修改时间 {}），请重新读取后再改",
                    item.updated_at
                )));
            }
        }
        Ok((space_id.to_string(), item))
    }

    fn save_photos(
        &self,
        space_id: &str,
        user_id: &str,
        item: &InventoryItem,
        photos: Vec<InventoryPhoto>,
    ) -> ToolResult<Value> {
        let mutation = self.write(
            "PATCH",
            &format!("inventory/spaces/{space_id}/items/{}", item.id),
            space_id,
            json!({ "photos": photos }),
        )?;
        self.mutated_item(space_id, user_id, &mutation, &item.id)
    }

    fn add_photos(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let (space_id, item) = self.photo_target(scope, args)?;
        if args.get("photos").is_none_or(Value::is_null) {
            return Err(ToolError::Invalid(
                "请提供照片 photos：本机图片路径或 base64".to_string(),
            ));
        }
        let added = self.upload_photos(args.get("photos"), item.photos.len())?;
        let count = added.len();
        let photos = if bool_arg(args, "cover")?.unwrap_or(false) {
            added
                .into_iter()
                .chain(item.photos.iter().cloned())
                .collect()
        } else {
            item.photos.iter().cloned().chain(added).collect()
        };
        let mut out = self.save_photos(&space_id, user_id, &item, photos)?;
        out["added"] = json!(count);
        Ok(out)
    }

    fn remove_photos(
        &self,
        scope: InventoryScope,
        user_id: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let (space_id, item) = self.photo_target(scope, args)?;
        let total = item.photos.len();
        if total == 0 {
            return Err(ToolError::Invalid("这件物品没有照片".to_string()));
        }
        let remove: Vec<usize> = if bool_arg(args, "all")?.unwrap_or(false) {
            (1..=total).collect()
        } else {
            let list = match args.get("indexes") {
                Some(Value::Array(values)) => values.clone(),
                Some(value @ (Value::Number(_) | Value::String(_))) => vec![value.clone()],
                _ => {
                    return Err(ToolError::Invalid(
                        "请提供要删除的照片序号 indexes（从 1 开始），或 all: true".to_string(),
                    ))
                }
            };
            let mut indexes = Vec::with_capacity(list.len());
            for value in list {
                let index = value
                    .as_u64()
                    .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
                    .filter(|n| (1..=total as u64).contains(n))
                    .ok_or_else(|| {
                        ToolError::Invalid(format!("照片序号必须是 1 到 {total} 之间的整数"))
                    })?;
                indexes.push(index as usize);
            }
            indexes
        };
        let photos: Vec<InventoryPhoto> = item
            .photos
            .iter()
            .enumerate()
            .filter(|(index, _)| !remove.contains(&(index + 1)))
            .map(|(_, photo)| photo.clone())
            .collect();
        let removed = total - photos.len();
        let mut out = self.save_photos(&space_id, user_id, &item, photos)?;
        out["removed"] = json!(removed);
        Ok(out)
    }

    fn mutated_item(
        &self,
        space_id: &str,
        user_id: &str,
        mutation: &InventoryMutation,
        id: &str,
    ) -> ToolResult<Value> {
        let item = mutation
            .items
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| ToolError::Internal("保存后没有返回物品".to_string()))?;
        let cache = self.cache();
        let entry = cache.data.get(space_id);
        let view = SpaceView {
            space: entry
                .map(|e| e.space.clone())
                .unwrap_or_else(|| placeholder_space(space_id)),
            members: entry.map(|e| e.members.clone()).unwrap_or_default(),
            locations: entry
                .map(|e| e.locations.values().cloned().collect())
                .unwrap_or_default(),
            categories: entry
                .map(|e| e.categories.values().cloned().collect())
                .unwrap_or_default(),
            items: Vec::new(),
            purchases: Vec::new(),
            stale: false,
            synced_at: String::new(),
        };
        drop(cache);
        let places = Places::new(&view.locations);
        Ok(item_detail(&view, &places, item, user_id))
    }
}

fn placeholder_space(id: &str) -> InventorySpace {
    InventorySpace {
        id: id.to_string(),
        kind: String::new(),
        name: String::new(),
        owner_id: String::new(),
        my_role: String::new(),
        member_count: 0,
        item_count: 0,
        seq: 0,
        created_at: String::new(),
    }
}

/// 由请求 ID 得到稳定的物品 ID：同一请求重试得到同一 ID，服务端按 ID 去重。
fn stable_uuid(seed: &str) -> String {
    let digest = Sha256::digest(format!("task-reminder/local-api/inventory/{seed}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "room" => "房间",
        "furniture" => "家具",
        "container" => "收纳容器",
        _ => "区域",
    }
}

fn owner_text(view: &SpaceView, owner: Option<&str>, user_id: &str) -> Option<String> {
    if view.space.kind == SPACE_PERSONAL {
        return None;
    }
    Some(match owner {
        None => "家庭公共".to_string(),
        Some(id) if id == user_id => "我".to_string(),
        Some(id) => view.member_name(id),
    })
}

/// 搜索结果与需关注列表里的一条。
fn item_summary(
    view: &SpaceView,
    places: &Places<'_>,
    item: &InventoryItem,
    user_id: &str,
) -> Value {
    let mut out = json!({
        "spaceId": view.space.id,
        "space": view.space.name,
        "id": item.id,
        "name": item.name,
        "location": places.path(item.location_id.as_deref()),
        "quantity": format!("{}{}", format_quantity(item.quantity), item.unit),
        "status": status_label(&item.status),
        "updatedAt": item.updated_at,
    });
    if let Some(category) = view.category_name(item.category_id.as_deref()) {
        out["category"] = json!(category);
    }
    if let Some(owner) = owner_text(view, item.owner_user_id.as_deref(), user_id) {
        out["owner"] = json!(owner);
    }
    if let Some(date) = &item.expire_date {
        out["expireDate"] = json!(date);
    }
    if let Some(to) = &item.lent_to {
        out["lentTo"] = json!(to);
    }
    if let Some(by) = item.updated_by.as_deref() {
        out["updatedBy"] = json!(if by == user_id {
            "我".to_string()
        } else {
            view.member_name(by)
        });
    }
    out
}

/// 单件物品的全部字段（不含照片内容，只给张数与序号，删除照片时按序号指定）。
fn item_detail(
    view: &SpaceView,
    places: &Places<'_>,
    item: &InventoryItem,
    user_id: &str,
) -> Value {
    let mut out = item_summary(view, places, item, user_id);
    out["locationId"] = json!(item.location_id);
    out["categoryId"] = json!(item.category_id);
    out["quantityValue"] = json!(item.quantity);
    out["unit"] = json!(item.unit);
    out["statusCode"] = json!(item.status);
    out["tags"] = json!(item.tags);
    out["minQuantity"] = json!(item.min_quantity);
    out["purchaseDate"] = json!(item.purchase_date);
    out["price"] = json!(item.price);
    out["warrantyUntil"] = json!(item.warranty_until);
    out["lentDue"] = json!(item.lent_due);
    out["note"] = json!(item.note);
    out["photoCount"] = json!(item.photos.len());
    out["photos"] = json!(item
        .photos
        .iter()
        .enumerate()
        .map(|(index, photo)| json!({ "index": index + 1, "width": photo.width, "height": photo.height }))
        .collect::<Vec<_>>());
    out["createdAt"] = json!(item.created_at);
    out
}

pub(super) fn with_staleness(mut value: Value, stale: bool, synced_at: &str) -> Value {
    if stale {
        value["stale"] = json!(true);
        value["notice"] = json!("连不上云端，以下是本机上次同步的数据，可能不是最新");
        if !synced_at.is_empty() {
            value["syncedAt"] = json!(synced_at);
        }
    }
    value
}

// ---------- 参数 ----------

pub(super) fn str_arg<'a>(args: &'a Map<String, Value>, key: &str) -> ToolResult<Option<&'a str>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(ToolError::Invalid(format!("{} 必须是字符串", key))),
    }
}

pub(super) fn required<'a>(args: &'a Map<String, Value>, key: &str) -> ToolResult<&'a str> {
    str_arg(args, key)?
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| ToolError::Invalid(format!("缺少参数 {}", key)))
}

pub(super) fn bool_arg(args: &Map<String, Value>, key: &str) -> ToolResult<Option<bool>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(text)) if text == "true" || text == "1" => Ok(Some(true)),
        Some(Value::String(text)) if text == "false" || text == "0" => Ok(Some(false)),
        Some(_) => Err(ToolError::Invalid(format!("{} 必须是 true 或 false", key))),
    }
}

pub(super) fn int_arg(args: &Map<String, Value>, key: &str) -> ToolResult<Option<i64>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .or_else(|| value.as_str().and_then(|t| t.trim().parse().ok()))
            .map(Some)
            .ok_or_else(|| ToolError::Invalid(format!("{} 必须是整数", key))),
    }
}

fn ids_arg(args: &Map<String, Value>) -> ToolResult<Vec<String>> {
    let ids: Vec<String> = match args.get("ids") {
        Some(Value::Array(values)) => values
            .iter()
            .filter_map(|v| {
                v.as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            })
            .collect(),
        Some(Value::String(one)) if !one.trim().is_empty() => vec![one.trim().to_string()],
        _ => return Err(ToolError::Invalid("请提供物品 ID 列表 ids".to_string())),
    };
    if ids.is_empty() {
        return Err(ToolError::Invalid("请提供物品 ID 列表 ids".to_string()));
    }
    if ids.len() > MAX_MOVE {
        return Err(ToolError::Invalid(format!("一次最多 {MAX_MOVE} 件")));
    }
    Ok(ids)
}

// ---------- 工具定义 ----------

const LOCATION_PATH_HINT: &str =
    "位置路径，如“主卧 › 衣柜”或“主卧/衣柜”。也可粘贴位置树复制的“我家 › 主卧 › 衣柜”，spaceId 仍须指定对应空间。只写最后一级时须唯一。";

pub fn item_field_schema() -> Map<String, Value> {
    json!({
        "name": { "type": "string", "description": "名称，最多 40 字" },
        "quantity": { "type": "number", "minimum": 0, "description": "数量（可有两位小数）" },
        "unit": { "type": "string", "description": "单位，如 件、盒、包" },
        "category": { "type": ["string", "null"], "description": "分类名称（如 药品保健、证件文件）；null 或“未分类”为清除" },
        "owner": { "type": ["string", "null"], "description": "归属：me（我）、public（家庭公共）或成员 ID / 账号 / 昵称；个人空间忽略" },
        "status": { "type": "string", "enum": ["stored", "in_use", "lent", "used_up", "disposed"], "description": "状态：stored 收纳中、in_use 在用、lent 借出（须有 lentTo）、used_up 已用完、disposed 已处理" },
        "tags": { "type": "array", "items": { "type": "string" }, "description": "标签（不带 #），整体替换" },
        "expireDate": { "type": ["string", "null"], "description": "到期日（保质期 / 有效期）YYYY-MM-DD；null 清除" },
        "warrantyUntil": { "type": ["string", "null"], "description": "保修截止 YYYY-MM-DD；null 清除" },
        "purchaseDate": { "type": ["string", "null"], "description": "购买日期 YYYY-MM-DD；null 清除" },
        "price": { "type": ["number", "null"], "description": "价格（元）；null 清除" },
        "lentTo": { "type": ["string", "null"], "description": "借给谁（给了且没写 status 时自动设为借出）" },
        "lentDue": { "type": ["string", "null"], "description": "应还日期 YYYY-MM-DD" },
        "minQuantity": { "type": ["number", "null"], "description": "库存提醒：数量小于等于它时列入“库存不足”；null 清除" },
        "note": { "type": "string", "description": "备注，最多 2000 字" },
        "locationId": { "type": ["string", "null"], "description": "位置 ID（来自 inventory_list_locations）" },
        "locationPath": { "type": "string", "description": LOCATION_PATH_HINT },
        "unplaced": { "type": "boolean", "description": "true 表示放到“未放置”" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    type Calls = Arc<Mutex<Vec<(String, String, Option<Value>)>>>;

    /// 内存版服务端：记录请求，按路径返回预设结果。
    #[derive(Default)]
    struct FakeRemote {
        offline: Mutex<bool>,
        supported: bool,
        purchase: bool,
        purchase_family: bool,
        replies: Mutex<HashMap<String, Reply>>,
        calls: Calls,
        uploads: Mutex<Vec<Vec<u8>>>,
    }

    impl Remote for FakeRemote {
        fn status(&self) -> RemoteStatus {
            RemoteStatus {
                cloud: true,
                supported: self.supported,
                purchase: self.purchase,
                purchase_family: self.purchase_family,
                user_id: "u-me".into(),
            }
        }
        fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Reply, String> {
            self.calls
                .lock()
                .unwrap()
                .push((method.into(), path.into(), body));
            if *self.offline.lock().unwrap() {
                return Err("网络请求失败".into());
            }
            let key = format!("{method} {}", path.split('?').next().unwrap());
            Ok(self
                .replies
                .lock()
                .unwrap()
                .get(&key)
                .cloned()
                .unwrap_or(Reply {
                    status: 404,
                    body: json!({ "message": "未模拟" }),
                }))
        }
        fn upload_photo(&self, bytes: Vec<u8>) -> Result<String, String> {
            if *self.offline.lock().unwrap() {
                return Err("网络请求失败".into());
            }
            let sha = format!("{:x}", Sha256::digest(&bytes));
            self.uploads.lock().unwrap().push(bytes);
            Ok(sha)
        }
        fn changed(&self, _space_id: &str, _seq: i64) {}
    }

    fn space(id: &str, kind: &str) -> Value {
        json!({ "id": id, "kind": kind, "name": if kind == "personal" { "我的物品" } else { "我家" }, "ownerId": "u-me",
                "myRole": "owner", "memberCount": 2, "itemCount": 1, "seq": 3, "createdAt": "2026-12-01T00:00:00Z" })
    }

    fn row_location(id: &str, name: &str, parent: Option<&str>) -> Value {
        json!({ "id": id, "parentId": parent, "name": name, "kind": if parent.is_some() { "furniture" } else { "room" }, "note": "",
                "sortOrder": 0, "seq": 1, "createdBy": null, "updatedBy": null, "createdAt": "", "updatedAt": "", "deletedAt": null })
    }

    fn row_item(id: &str, name: &str, location: Option<&str>, extra: Value) -> Value {
        let mut base = json!({ "id": id, "locationId": location, "categoryId": null, "name": name, "quantity": 1.0, "unit": "",
            "minQuantity": null, "ownerUserId": null, "status": "stored", "tags": [], "purchaseDate": null, "price": null,
            "expireDate": null, "warrantyUntil": null, "lentTo": null, "lentDue": null, "note": "", "photos": [], "seq": 2,
            "createdBy": "u-me", "updatedBy": "u-mom", "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-05T00:00:00Z", "deletedAt": null });
        if let (Value::Object(base), Value::Object(extra)) = (&mut base, extra) {
            base.extend(extra);
        }
        base
    }

    fn fixture() -> (InventoryTools, Calls, Arc<FakeRemote>) {
        let remote = Arc::new(FakeRemote {
            supported: true,
            purchase: true,
            purchase_family: true,
            ..FakeRemote::default()
        });
        let mut replies = remote.replies.lock().unwrap();
        replies.insert("GET inventory/spaces".into(), Reply { status: 200, body: json!({ "spaces": [space("p", "personal"), space("f", "family")], "invites": [] }) });
        let members = json!([{ "userId": "u-me", "username": "zhou", "nickname": "周", "role": "owner", "joinedAt": "" },
                             { "userId": "u-mom", "username": "mom", "nickname": "妈妈", "role": "member", "joinedAt": "" }]);
        replies.insert("GET inventory/spaces/f/snapshot".into(), Reply { status: 200, body: json!({
            "space": space("f", "family"), "members": members, "seq": 3,
            "locations": [row_location("bed", "主卧", None), row_location("w", "衣柜", Some("bed")), row_location("s", "书房", None)],
            "categories": [{ "id": "doc", "name": "证件文件", "icon": "file", "sortOrder": 1, "seq": 1, "deletedAt": null }],
            "items": [row_item("quilt", "冬季被芯", Some("w"), json!({ "ownerUserId": "u-mom" })),
                      row_item("milk", "牛奶", None, json!({ "expireDate": "2000-01-01" }))]
        })});
        replies.insert("GET inventory/spaces/f/changes".into(), Reply { status: 200, body: json!({
            "space": space("f", "family"), "members": members, "seq": 3, "locations": [], "categories": [], "items": [] })});
        replies.insert("GET inventory/spaces/p/snapshot".into(), Reply { status: 200, body: json!({
            "space": space("p", "personal"), "members": [], "seq": 1, "locations": [], "categories": [],
            "items": [row_item("passport", "护照", None, json!({}))] })});
        replies.insert("GET inventory/spaces/p/changes".into(), Reply { status: 200, body: json!({
            "space": space("p", "personal"), "members": [], "seq": 1, "locations": [], "categories": [], "items": [] })});
        drop(replies);
        let calls = remote.calls.clone();
        struct Shared(Arc<FakeRemote>);
        impl Remote for Shared {
            fn status(&self) -> RemoteStatus {
                self.0.status()
            }
            fn request(&self, m: &str, p: &str, b: Option<Value>) -> Result<Reply, String> {
                self.0.request(m, p, b)
            }
            fn upload_photo(&self, bytes: Vec<u8>) -> Result<String, String> {
                self.0.upload_photo(bytes)
            }
            fn changed(&self, s: &str, q: i64) {
                self.0.changed(s, q)
            }
        }
        (
            InventoryTools::new(Box::new(Shared(remote.clone()))),
            calls,
            remote,
        )
    }

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    #[test]
    fn scope_filters_spaces_and_none_is_forbidden() {
        let (tools, _, _) = fixture();
        let err = tools
            .run(InventoryScope::None, "inventory_list_spaces", &Map::new())
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        let personal = tools
            .run(
                InventoryScope::Personal,
                "inventory_list_spaces",
                &Map::new(),
            )
            .unwrap();
        assert_eq!(personal["spaces"].as_array().unwrap().len(), 1);
        let all = tools
            .run(InventoryScope::All, "inventory_list_spaces", &Map::new())
            .unwrap();
        assert_eq!(all["spaces"].as_array().unwrap().len(), 2);
        // 仅个人空间时不能读家庭。
        let err = tools
            .run(
                InventoryScope::Personal,
                "inventory_list_locations",
                &args(json!({ "spaceId": "f" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "not_found");
    }

    #[test]
    fn find_returns_full_paths_and_uses_increments_after_first_load() {
        let (tools, calls, _) = fixture();
        let found = tools
            .run(
                InventoryScope::All,
                "inventory_find",
                &args(json!({ "query": "衣柜" })),
            )
            .unwrap();
        assert_eq!(found["total"], 1);
        assert_eq!(found["results"][0]["location"], "主卧 › 衣柜");
        assert_eq!(found["results"][0]["owner"], "妈妈");
        assert_eq!(found["results"][0]["updatedBy"], "妈妈");
        tools
            .run(
                InventoryScope::All,
                "inventory_find",
                &args(json!({ "query": "护照" })),
            )
            .unwrap();
        let paths: Vec<String> = calls.lock().unwrap().iter().map(|c| c.1.clone()).collect();
        assert_eq!(
            paths.iter().filter(|p| p.ends_with("/snapshot")).count(),
            2,
            "{paths:?}"
        );
        assert!(paths.iter().any(|p| p.contains("/changes?after=3")));
    }

    #[test]
    fn reminders_and_offline_reads_are_stale() {
        let (tools, _, remote) = fixture();
        let list = tools
            .run(InventoryScope::All, "inventory_reminders", &Map::new())
            .unwrap();
        assert_eq!(list["reminders"][0]["name"], "牛奶");
        assert_eq!(list["reminders"][0]["reminder"], "已过期");
        *remote.offline.lock().unwrap() = true;
        let found = tools
            .run(
                InventoryScope::All,
                "inventory_find",
                &args(json!({ "query": "被芯" })),
            )
            .unwrap();
        assert_eq!(found["stale"], true);
        assert_eq!(found["total"], 1);
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_move_items",
                &args(json!({ "spaceId": "f", "ids": ["quilt"], "locationPath": "书房" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
    }

    #[test]
    fn writes_resolve_paths_categories_and_conflicts() {
        let (tools, calls, remote) = fixture();
        remote.replies.lock().unwrap().insert("POST inventory/spaces/f/items".into(), Reply { status: 201, body: json!({
            "seq": 4, "locations": [], "categories": [],
            "items": [row_item(&stable_uuid("f:req-1"), "护照", Some("s"), json!({ "categoryId": "doc" }))] })});
        let created = tools
            .run(InventoryScope::All, "inventory_create_item", &args(json!({
                "spaceId": "f", "name": "护照", "locationPath": "我家 › 书房", "category": "证件文件", "owner": "me", "requestId": "req-1" })))
            .unwrap();
        assert_eq!(created["location"], "书房");
        let (_, path, body) = calls
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| c.0 == "POST")
            .cloned()
            .unwrap();
        assert_eq!(path, "inventory/spaces/f/items");
        let body = body.unwrap();
        assert_eq!(body["id"], stable_uuid("f:req-1"));
        assert_eq!(body["locationId"], "s");
        assert_eq!(body["categoryId"], "doc");
        assert_eq!(body["ownerUserId"], "u-me");

        let err = tools
            .run(
                InventoryScope::All,
                "inventory_create_item",
                &args(json!({ "spaceId": "f", "name": "x", "category": "不存在" })),
            )
            .unwrap_err();
        assert!(err.message().contains("现有分类：证件文件"));
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_move_items",
                &args(json!({ "spaceId": "f", "ids": ["quilt"], "locationPath": "储藏室" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
        let err = tools
            .run(InventoryScope::All, "inventory_update_item", &args(json!({ "spaceId": "f", "id": "quilt", "quantity": 2, "expectedUpdatedAt": "旧的" })))
            .unwrap_err();
        assert_eq!(err.code(), "conflict");
        // 修改只带改动的字段；借出对象自动带上状态。
        remote.replies.lock().unwrap().insert("PATCH inventory/spaces/f/items/quilt".into(), Reply { status: 200, body: json!({
            "seq": 5, "locations": [], "categories": [], "items": [row_item("quilt", "冬季被芯", Some("w"), json!({ "status": "lent", "lentTo": "小王" }))] })});
        tools
            .run(
                InventoryScope::All,
                "inventory_update_item",
                &args(json!({ "spaceId": "f", "id": "quilt", "lentTo": "小王" })),
            )
            .unwrap();
        let (_, _, body) = calls
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| c.0 == "PATCH")
            .cloned()
            .unwrap();
        assert_eq!(body.unwrap(), json!({ "lentTo": "小王", "status": "lent" }));
    }

    fn png_base64(width: u32, height: u32) -> String {
        use base64::Engine;
        let image = image::RgbImage::from_pixel(width, height, image::Rgb([200, 120, 40]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(out)
        )
    }

    fn last_body(calls: &Calls, method: &str) -> Value {
        calls
            .lock()
            .unwrap()
            .iter()
            .rev()
            .find(|c| c.0 == method)
            .and_then(|c| c.2.clone())
            .unwrap()
    }

    #[test]
    fn photos_are_encoded_uploaded_and_saved() {
        let (tools, calls, remote) = fixture();
        let photo = |sha: char| json!({ "sha256": sha.to_string().repeat(64), "thumb": sha.to_string().repeat(64), "width": 10, "height": 10 });
        remote.replies.lock().unwrap().insert("PATCH inventory/spaces/f/items/quilt".into(), Reply { status: 200, body: json!({
            "seq": 4, "locations": [], "categories": [],
            "items": [row_item("quilt", "冬季被芯", Some("w"), json!({ "photos": [photo('a'), photo('b')] }))] })});
        let out = tools
            .run(
                InventoryScope::All,
                "inventory_add_photos",
                &args(json!({
                "spaceId": "f", "id": "quilt", "photos": [png_base64(1600, 800)] })),
            )
            .unwrap();
        assert_eq!(out["added"], 1);
        assert_eq!(out["photoCount"], 2);
        assert_eq!(out["photos"][1]["index"], 2);
        // 大图与缩略图各上传一份，都是 JPEG。
        let uploads = remote.uploads.lock().unwrap().clone();
        assert_eq!(uploads.len(), 2);
        assert!(uploads.iter().all(|b| b.starts_with(&[0xFF, 0xD8])));
        let body = last_body(&calls, "PATCH");
        let sent = body["photos"].as_array().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["width"], 1280);
        assert_eq!(sent[0]["height"], 640);
        assert_eq!(
            sent[0]["sha256"],
            format!("{:x}", Sha256::digest(&uploads[0]))
        );
        assert_eq!(
            sent[0]["thumb"],
            format!("{:x}", Sha256::digest(&uploads[1]))
        );

        // 读不了的图片整体不上传；超过 6 张拒绝。
        let err = tools
            .run(InventoryScope::All, "inventory_add_photos", &args(json!({
                "spaceId": "f", "id": "quilt", "photos": [png_base64(8, 8), "C:/不存在/secret.txt"] })))
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
        assert!(err.message().starts_with("第 2 张"));
        assert_eq!(remote.uploads.lock().unwrap().len(), 2);
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_add_photos",
                &args(json!({
                "spaceId": "f", "id": "quilt", "photos": vec![png_base64(4, 4); 7] })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");

        // 新建物品时直接带照片。
        remote.replies.lock().unwrap().insert(
            "POST inventory/spaces/f/items".into(),
            Reply {
                status: 201,
                body: json!({
            "seq": 5, "locations": [], "categories": [],
            "items": [row_item(&stable_uuid("f:req-photo"), "台灯", None, json!({}))] }),
            },
        );
        tools
            .run(InventoryScope::All, "inventory_create_item", &args(json!({
                "spaceId": "f", "name": "台灯", "requestId": "req-photo", "photos": [{ "data": png_base64(20, 20) }] })))
            .unwrap();
        assert_eq!(
            last_body(&calls, "POST")["photos"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn photos_are_removed_by_index() {
        let (tools, calls, remote) = fixture();
        let photo = |sha: char| json!({ "sha256": sha.to_string().repeat(64), "thumb": sha.to_string().repeat(64), "width": 1, "height": 1 });
        let with_photos = json!({
            "space": space("f", "family"), "members": [], "seq": 3,
            "locations": [], "categories": [],
            "items": [row_item("quilt", "冬季被芯", None, json!({ "photos": [photo('a'), photo('b'), photo('c')] }))] });
        remote.replies.lock().unwrap().insert(
            "GET inventory/spaces/f/snapshot".into(),
            Reply {
                status: 200,
                body: with_photos,
            },
        );
        remote.replies.lock().unwrap().insert(
            "PATCH inventory/spaces/f/items/quilt".into(),
            Reply {
                status: 200,
                body: json!({
            "seq": 4, "locations": [], "categories": [],
            "items": [row_item("quilt", "冬季被芯", None, json!({ "photos": [photo('b')] }))] }),
            },
        );
        let out = tools
            .run(
                InventoryScope::All,
                "inventory_remove_photos",
                &args(json!({
                "spaceId": "f", "id": "quilt", "indexes": [1, "3"] })),
            )
            .unwrap();
        assert_eq!(out["removed"], 2);
        let body = last_body(&calls, "PATCH");
        assert_eq!(body["photos"], json!([photo('b')]));
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_remove_photos",
                &args(json!({
                "spaceId": "f", "id": "quilt", "indexes": [9] })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
    }

    #[test]
    fn stable_ids_are_uuid_shaped() {
        let a = stable_uuid("f:x");
        assert_eq!(a, stable_uuid("f:x"));
        assert_ne!(a, stable_uuid("p:x"));
        assert_eq!(a.len(), 36);
    }

    fn row_purchase(id: &str, name: &str, item: Option<&str>, extra: Value) -> Value {
        let mut base = json!({ "id": id, "itemId": item, "name": name, "categoryId": null, "quantity": 2.0, "unit": "盒",
            "estPrice": 6.5, "channel": "", "link": "", "locationId": null, "assigneeUserId": null, "needBy": null, "note": "",
            "source": "manual", "status": "pending", "receivedQuantity": null, "paidAmount": null, "purchaseDate": null,
            "receivedAt": null, "receivedBy": null, "receivedItemId": null, "seq": 4, "createdBy": "u-me", "updatedBy": "u-me",
            "createdAt": "2026-12-18T00:00:00Z", "updatedAt": "2026-12-18T00:00:00Z", "deletedAt": null });
        if let (Value::Object(base), Value::Object(extra)) = (&mut base, extra) {
            base.extend(extra);
        }
        base
    }

    #[test]
    fn purchases_link_items_and_receive_into_places() {
        let (tools, calls, remote) = fixture();
        let pid = stable_uuid("f:purchase:buy-1");
        remote.replies.lock().unwrap().insert(
            "POST inventory/spaces/f/purchases".into(),
            Reply { status: 201, body: json!({ "seq": 4, "purchases": [row_purchase(&pid, "牛奶", Some("milk"), json!({ "assigneeUserId": "u-mom" }))] }) },
        );
        // 只给名称：与已有物品同名时自动关联补货。
        let added = tools
            .run(InventoryScope::All, "inventory_add_purchase", &args(json!({
                "spaceId": "f", "name": " 牛奶 ", "quantity": 2, "channel": "盒马", "assignee": "妈妈", "requestId": "buy-1" })))
            .unwrap();
        assert_eq!(added["linkedByName"], true);
        assert_eq!(added["restockFor"]["name"], "牛奶");
        let body = last_body(&calls, "POST");
        assert_eq!(body["id"], pid);
        assert_eq!(body["itemId"], "milk");
        assert_eq!(body["name"], "牛奶");
        assert_eq!(body["channel"], "盒马");
        assert_eq!(body["assigneeUserId"], "u-mom");
        assert!(body.get("locationId").is_none());

        // 镜像里已有待购买：不重复添加。
        let posts = calls
            .lock()
            .unwrap()
            .iter()
            .filter(|c| c.0 == "POST")
            .count();
        let again = tools
            .run(
                InventoryScope::All,
                "inventory_add_purchase",
                &args(json!({ "spaceId": "f", "itemId": "milk" })),
            )
            .unwrap();
        assert_eq!(again["alreadyInList"], true);
        assert_eq!(
            calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.0 == "POST")
                .count(),
            posts
        );

        let listed = tools
            .run(InventoryScope::All, "inventory_list_purchases", &Map::new())
            .unwrap();
        assert_eq!(listed["total"], 1);
        assert_eq!(listed["summary"]["pending"], 1);
        assert_eq!(listed["summary"]["estimatedTotal"], "¥13");
        assert_eq!(listed["purchases"][0]["assignee"], "妈妈");
        let reminders = tools
            .run(
                InventoryScope::All,
                "inventory_reminders",
                &args(json!({ "spaceId": "f" })),
            )
            .unwrap();
        assert!(reminders["reminders"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r.get("inPurchaseList").is_none()));

        // 入库：放到“未放置”的列进 unplaced。
        remote.replies.lock().unwrap().insert(
            "POST inventory/spaces/f/purchases/receive".into(),
            Reply { status: 200, body: json!({ "seq": 5,
                "items": [row_item("milk", "牛奶", None, json!({ "quantity": 3.0, "seq": 5 }))],
                "purchases": [row_purchase(&pid, "牛奶", Some("milk"), json!({ "status": "received", "seq": 5, "paidAmount": 12.0,
                    "purchaseDate": "2026-12-18", "receivedItemId": "milk" }))] }) },
        );
        let received = tools
            .run(InventoryScope::All, "inventory_receive_purchases", &args(json!({
                "spaceId": "f", "purchaseDate": "2026-12-18",
                "entries": [{ "id": pid, "paidAmount": 12, "expireDate": "2026-12-30", "unplaced": true }] })))
            .unwrap();
        let body = last_body(&calls, "POST");
        assert_eq!(body["purchaseDate"], "2026-12-18");
        assert_eq!(body["entries"][0]["paidAmount"], 12.0);
        assert_eq!(body["entries"][0]["expireDate"], "2026-12-30");
        assert!(body["entries"][0]["locationId"].is_null());
        assert_eq!(received["received"], 1);
        assert_eq!(received["items"][0]["result"], "补货（数量已加到原物品）");
        assert_eq!(received["unplaced"][0]["id"], "milk");
        assert!(received["hint"]
            .as_str()
            .unwrap()
            .contains("inventory_move_items"));

        let history = tools
            .run(
                InventoryScope::All,
                "inventory_list_purchases",
                &args(json!({ "status": "received" })),
            )
            .unwrap();
        assert_eq!(history["purchases"][0]["paidAmount"], 12.0);
        assert_eq!(history["summary"]["pending"], 0);

        let err = tools
            .run(
                InventoryScope::All,
                "inventory_add_purchase",
                &args(json!({ "spaceId": "f" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_add_purchase",
                &args(json!({ "spaceId": "f", "name": "x", "needBy": "明天" })),
            )
            .unwrap_err();
        assert!(err.message().contains("YYYY-MM-DD"));
    }

    #[test]
    fn purchases_go_to_one_family_todo() {
        let (tools, calls, remote) = fixture();
        let run = |name: &str, value: Value| tools.run(InventoryScope::All, name, &args(value));
        // 镜像里放三项：没发过的、已在待办里的、已买到的。
        remote.replies.lock().unwrap().insert(
            "POST inventory/spaces/f/purchases".into(),
            Reply { status: 201, body: json!({ "seq": 4, "purchases": [
                row_purchase("p1", "电池", None, json!({})),
                row_purchase("p2", "鸡蛋", None, json!({ "familyEntryId": "todo-0" })),
                row_purchase("p3", "肥皂", None, json!({ "familyEntryId": "todo-0", "boughtAt": "2026-12-18T10:00:00Z", "boughtBy": "u-mom" })),
                row_purchase(&stable_uuid("f:purchase:r0"), "纸巾", None, json!({ "status": "received" })),
            ] }) },
        );
        run(
            "inventory_add_purchase",
            json!({ "spaceId": "f", "name": "纸巾", "requestId": "r0" }),
        )
        .unwrap();
        let listed = run("inventory_list_purchases", json!({ "spaceId": "f" })).unwrap();
        assert_eq!(listed["summary"]["pending"], 2);
        assert_eq!(listed["summary"]["boughtNotReceived"], 1);
        let row = |id: &str| {
            listed["purchases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["id"] == id)
                .unwrap()
                .clone()
        };
        assert!(row("p1").get("inFamilyTodo").is_none());
        assert_eq!(row("p2")["familyTodoId"], "todo-0");
        assert_eq!(row("p3")["status"], "已买到，待入库");
        assert_eq!(row("p3")["boughtBy"], "妈妈");

        let todo = stable_uuid("f:purchase-family:send-1");
        remote.replies.lock().unwrap().insert(
            "POST inventory/spaces/f/purchases/family-todo".into(),
            Reply {
                status: 200,
                body: json!({ "seq": 5, "purchases": [
                row_purchase("p1", "电池", None, json!({ "seq": 5, "familyEntryId": todo }))] }),
            },
        );
        let send = json!({ "spaceId": "f", "ids": ["p1", "p2", "p3"], "date": "2026-12-26", "time": "10:00",
            "assignees": ["我", "妈妈"], "requestId": "send-1" });
        let sent = run("inventory_send_purchases", send.clone()).unwrap();
        let body = last_body(&calls, "POST");
        assert_eq!(body["id"], todo);
        assert_eq!(body["ids"], json!(["p1"]));
        assert_eq!(body["startDate"], "2026-12-26");
        assert_eq!(body["startTime"], "10:00");
        assert_eq!(body["userIds"], json!(["u-me", "u-mom"]));
        assert_eq!(sent["sent"], 1);
        assert_eq!(sent["skipped"][0]["reason"], "已经在家庭待办里");
        assert_eq!(sent["skipped"][1]["reason"], "已买到，待入库");
        // 同一个 requestId 重试：不再请求。
        let count = calls.lock().unwrap().len();
        let again = run("inventory_send_purchases", send).unwrap();
        assert_eq!(again["alreadySent"], true);
        assert!(calls.lock().unwrap()[count..].iter().all(|c| c.0 != "POST"));

        for (value, text) in [
            (json!({ "spaceId": "f" }), "没有可以发送的"),
            (json!({ "spaceId": "p" }), "个人空间"),
        ] {
            let err = run("inventory_send_purchases", value).unwrap_err();
            assert!(err.message().contains(text), "{}", err.message());
        }
    }

    #[test]
    fn purchase_tools_need_a_new_server() {
        let remote = FakeRemote {
            supported: true,
            purchase: false,
            ..FakeRemote::default()
        };
        let tools = InventoryTools::new(Box::new(remote));
        let err = tools
            .run(InventoryScope::All, "inventory_list_purchases", &Map::new())
            .unwrap_err();
        assert!(err.message().contains("不支持采购"));
        let tools = InventoryTools::new(Box::new(FakeRemote {
            supported: true,
            purchase: true,
            ..FakeRemote::default()
        }));
        let err = tools
            .run(
                InventoryScope::All,
                "inventory_send_purchases",
                &args(json!({ "spaceId": "f" })),
            )
            .unwrap_err();
        assert!(err.message().contains("3.2.28"));
    }
}
