//! 物品管理（v3.2.9 起，v3.2.24 前叫“物品管理”）：空间（个人 / 家庭）、成员与邀请、位置树、分类、物品、
//! 照片、动态与采购（v3.2.24）的协议 DTO 与校验。
//!
//! 收纳数据只存云端（与聊天相同），不进入客户端 SQLite 业务库与同步协议，与 `SCHEMA_VERSION` 无关。
//! 每个空间有一个变更序号 `seq`：每次写入在同一事务里加一并写到改动的每一行，客户端按
//! `changes?after=<seq>` 增量补拉（含删除墓碑）。

use serde::{Deserialize, Serialize};

use crate::presence::Presence;

/// 服务端支持物品管理（健康接口 `inventoryFeatures`）。
pub const INVENTORY_FEATURE_CORE: &str = "inventory.core";
/// 服务端支持采购（v3.2.24）。
pub const INVENTORY_FEATURE_PURCHASE: &str = "inventory.purchase";
/// 服务端支持把采购发到家庭待办（v3.2.28）；家庭日历关闭时不声明。
pub const INVENTORY_FEATURE_PURCHASE_FAMILY: &str = "inventory.purchase_family";
pub const INVENTORY_FEATURES: &[&str] = &[INVENTORY_FEATURE_CORE, INVENTORY_FEATURE_PURCHASE];

/// 一人最多加入的家庭空间数。
pub const MAX_FAMILY_SPACES: usize = 5;
/// 一个家庭最多成员数（含管理员）。
pub const MAX_FAMILY_MEMBERS: usize = 20;
pub const MAX_ITEMS_PER_SPACE: i64 = 10_000;
pub const MAX_LOCATIONS_PER_SPACE: i64 = 2_000;
pub const MAX_CATEGORIES_PER_SPACE: i64 = 100;
/// 位置树最多几层（房间为第 1 层）。
pub const MAX_LOCATION_DEPTH: usize = 6;
pub const MAX_PHOTOS_PER_ITEM: usize = 6;
pub const MAX_BATCH_ITEMS: usize = 200;
pub const MAX_SPACE_NAME_CHARS: usize = 20;
pub const MAX_LOCATION_NAME_CHARS: usize = 30;
pub const MAX_CATEGORY_NAME_CHARS: usize = 10;
pub const MAX_ITEM_NAME_CHARS: usize = 40;
pub const MAX_UNIT_CHARS: usize = 8;
pub const MAX_LENT_TO_CHARS: usize = 30;
pub const MAX_NOTE_CHARS: usize = 2_000;
pub const MAX_LOCATION_NOTE_CHARS: usize = 200;
pub const MAX_QUANTITY: f64 = 1_000_000.0;
pub const MAX_PRICE: f64 = 100_000_000.0;
/// 邀请有效期。
pub const INVITE_EXPIRE_DAYS: i64 = 7;
/// 搜索可邀请的用户：关键字至少几个字符、最多返回几个。
pub const MIN_USER_QUERY_CHARS: usize = 2;
pub const MAX_USER_RESULTS: usize = 20;
/// 每人每小时最多发出的邀请数。
pub const MAX_INVITES_PER_HOUR: usize = 30;
/// 照片单张上限默认值（MB，`INVENTORY_PHOTO_MAX_MB`）：前端已压缩到约 200 KB。
pub const DEFAULT_PHOTO_MAX_MB: u64 = 2;
pub const DEFAULT_TRASH_DAYS: i64 = 30;
pub const DEFAULT_ACTIVITY_RETENTION_DAYS: i64 = 365;
/// 动态每页条数。
pub const ACTIVITY_PAGE_SIZE: i64 = 50;
/// 每个空间最多几项待购买（v3.2.24）。
pub const MAX_PENDING_PURCHASES: i64 = 500;
/// 一条家庭待办最多带几项采购（v3.2.28）。
pub const MAX_FAMILY_TODO_PURCHASES: usize = 100;
/// 快照只带近多少天入库的采购记录。
pub const PURCHASE_HISTORY_DAYS: i64 = 400;
pub const MAX_CHANNEL_CHARS: usize = 20;
pub const MAX_LINK_CHARS: usize = 500;
pub const MAX_PURCHASE_NOTE_CHARS: usize = 500;

pub const PURCHASE_PENDING: &str = "pending";
pub const PURCHASE_RECEIVED: &str = "received";
/// 采购项来源：手动添加 / 库存不足时自动加入。
pub const PURCHASE_SOURCE_MANUAL: &str = "manual";
pub const PURCHASE_SOURCE_LOWSTOCK: &str = "lowstock";

pub const SPACE_PERSONAL: &str = "personal";
pub const SPACE_FAMILY: &str = "family";
pub const ROLE_OWNER: &str = "owner";
pub const ROLE_MEMBER: &str = "member";

pub const LOCATION_KINDS: &[&str] = &["room", "furniture", "container", "area"];
pub const ITEM_STATUSES: &[&str] = &["stored", "in_use", "lent", "used_up", "disposed"];
pub const STATUS_STORED: &str = "stored";
pub const STATUS_LENT: &str = "lent";
pub const STATUS_USED_UP: &str = "used_up";
pub const STATUS_DISPOSED: &str = "disposed";

pub const INVITE_PENDING: &str = "pending";
pub const INVITE_ACCEPTED: &str = "accepted";
pub const INVITE_DECLINED: &str = "declined";
pub const INVITE_CANCELLED: &str = "cancelled";

/// 分类图标（客户端 `apps/inventory/icons.ts` 必须有同名图标，单测校验）。
pub const CATEGORY_ICONS: &[&str] = &[
    "shirt", "cup", "pill", "file", "device", "tool", "home", "sparkle", "book", "toy", "gift",
    "box",
];

pub struct PresetCategory {
    pub name: &'static str,
    pub icon: &'static str,
}

/// 新空间预置的分类。
pub const PRESET_CATEGORIES: &[PresetCategory] = &[
    PresetCategory {
        name: "衣物鞋包",
        icon: "shirt",
    },
    PresetCategory {
        name: "食品饮料",
        icon: "cup",
    },
    PresetCategory {
        name: "药品保健",
        icon: "pill",
    },
    PresetCategory {
        name: "证件文件",
        icon: "file",
    },
    PresetCategory {
        name: "数码电器",
        icon: "device",
    },
    PresetCategory {
        name: "工具五金",
        icon: "tool",
    },
    PresetCategory {
        name: "日用品",
        icon: "home",
    },
    PresetCategory {
        name: "美妆个护",
        icon: "sparkle",
    },
    PresetCategory {
        name: "书籍文具",
        icon: "book",
    },
    PresetCategory {
        name: "玩具母婴",
        icon: "toy",
    },
    PresetCategory {
        name: "收藏纪念",
        icon: "gift",
    },
    PresetCategory {
        name: "其他",
        icon: "box",
    },
];

/// 创建家庭时可一键创建的常见房间。
pub const PRESET_ROOMS: &[&str] = &[
    "客厅",
    "主卧",
    "次卧",
    "厨房",
    "卫生间",
    "书房",
    "阳台",
    "储藏室",
];

// ---------- DTO ----------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySpace {
    pub id: String,
    /// `personal` / `family`
    pub kind: String,
    pub name: String,
    pub owner_id: String,
    /// 本人在该空间的角色：`owner` / `member`。
    pub my_role: String,
    pub member_count: i64,
    pub item_count: i64,
    pub seq: i64,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySpaceList {
    pub spaces: Vec<InventorySpace>,
    /// 收到的待处理邀请。
    pub invites: Vec<InventoryInvite>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryMember {
    pub user_id: String,
    pub username: String,
    pub nickname: String,
    pub role: String,
    pub joined_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryInvite {
    pub id: String,
    pub space_id: String,
    pub space_name: String,
    pub member_count: i64,
    pub inviter_id: String,
    pub inviter_name: String,
    pub invitee_id: String,
    pub invitee_name: String,
    pub invitee_username: String,
    pub status: String,
    pub created_at: String,
    pub expires_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryUser {
    pub id: String,
    pub username: String,
    pub nickname: String,
    /// 已是该空间成员。
    #[serde(default)]
    pub member: bool,
    /// 已有待处理的邀请。
    #[serde(default)]
    pub invited: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryPhoto {
    /// 大图（长边 ≤ 1280 px）的 SHA-256。
    pub sha256: String,
    /// 缩略图（长边 240 px）的 SHA-256。
    pub thumb: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryLocation {
    pub id: String,
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub note: String,
    pub sort_order: i32,
    pub seq: i64,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryCategory {
    pub id: String,
    pub name: String,
    pub icon: String,
    pub sort_order: i32,
    pub seq: i64,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryItem {
    pub id: String,
    pub location_id: Option<String>,
    pub category_id: Option<String>,
    pub name: String,
    pub quantity: f64,
    pub unit: String,
    /// 低库存阈值：数量小于等于它时提醒。
    pub min_quantity: Option<f64>,
    /// 归属成员；空为家庭公共（个人空间不显示）。
    pub owner_user_id: Option<String>,
    pub status: String,
    pub tags: Vec<String>,
    /// `YYYY-MM-DD`
    pub purchase_date: Option<String>,
    pub price: Option<f64>,
    pub expire_date: Option<String>,
    pub warranty_until: Option<String>,
    pub lent_to: Option<String>,
    pub lent_due: Option<String>,
    pub note: String,
    pub photos: Vec<InventoryPhoto>,
    pub seq: i64,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventorySnapshot {
    pub space: InventorySpace,
    pub members: Vec<InventoryMember>,
    pub locations: Vec<InventoryLocation>,
    pub categories: Vec<InventoryCategory>,
    pub items: Vec<InventoryItem>,
    /// 采购（v3.2.24）：待购买的与近 [`PURCHASE_HISTORY_DAYS`] 天入库的；旧服务端没有。
    #[serde(default)]
    pub purchases: Vec<InventoryPurchase>,
    pub seq: i64,
}

/// 增量：`seq` 大于游标的行（含墓碑）+ 当前空间信息与成员。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryChanges {
    pub space: InventorySpace,
    pub members: Vec<InventoryMember>,
    pub locations: Vec<InventoryLocation>,
    pub categories: Vec<InventoryCategory>,
    pub items: Vec<InventoryItem>,
    #[serde(default)]
    pub purchases: Vec<InventoryPurchase>,
    pub seq: i64,
}

/// 写操作的结果：改动后的行与新序号，客户端直接合并。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryMutation {
    pub seq: i64,
    #[serde(default)]
    pub locations: Vec<InventoryLocation>,
    #[serde(default)]
    pub categories: Vec<InventoryCategory>,
    #[serde(default)]
    pub items: Vec<InventoryItem>,
    /// 改动的采购项（含物品写入时自动加入的，v3.2.24）。
    #[serde(default)]
    pub purchases: Vec<InventoryPurchase>,
}

/// 采购项（v3.2.24）：待购买 → 已入库。入库时加到关联的物品上，或新建一件物品。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryPurchase {
    pub id: String,
    /// 补货：入库时数量加到这件物品上。
    pub item_id: Option<String>,
    pub name: String,
    pub category_id: Option<String>,
    pub quantity: f64,
    pub unit: String,
    /// 预计单价。
    pub est_price: Option<f64>,
    /// 购买渠道（京东、超市…）。
    pub channel: String,
    /// 商品链接（http / https）。
    pub link: String,
    /// 计划放到的位置。
    pub location_id: Option<String>,
    /// 谁去买（家庭成员）。
    pub assignee_user_id: Option<String>,
    /// 希望在这天前买到（`YYYY-MM-DD`）。
    pub need_by: Option<String>,
    pub note: String,
    /// `manual` / `lowstock`
    pub source: String,
    /// `pending` / `received`
    pub status: String,
    pub received_quantity: Option<f64>,
    /// 实付合计。
    pub paid_amount: Option<f64>,
    /// 购买日期（入库时填写）。
    pub purchase_date: Option<String>,
    pub received_at: Option<String>,
    pub received_by: Option<String>,
    /// 入库到的物品。
    pub received_item_id: Option<String>,
    /// 所在的家庭待办（v3.2.28）；待办已删除时为空。
    #[serde(default)]
    pub family_entry_id: Option<String>,
    /// 家庭待办勾了完成：已买到、还没入库（状态仍为 `pending`）。
    #[serde(default)]
    pub bought_at: Option<String>,
    #[serde(default)]
    pub bought_by: Option<String>,
    pub seq: i64,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    pub deleted_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryTrash {
    pub locations: Vec<InventoryLocation>,
    pub items: Vec<InventoryItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryActivity {
    pub id: i64,
    pub actor_id: Option<String>,
    pub actor_name: String,
    /// 如 `item.create`、`item.move`、`location.delete`、`member.join`。
    pub action: String,
    pub target_type: String,
    pub target_id: Option<String>,
    pub target_name: String,
    /// 服务端生成的一行说明（如“阳台 › 晾晒区 → 主卧 › 衣柜”）。
    pub summary: String,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryActivityPage {
    pub items: Vec<InventoryActivity>,
    pub has_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryUploadedFile {
    pub sha256: String,
    pub size: i64,
    pub mime: String,
    pub deduplicated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryFileLookup {
    pub sha256: String,
    pub size: i64,
}

/// SSE `event: inventory`。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryEventPayload {
    /// 空为与具体空间无关（如收到邀请）。
    pub space_id: Option<String>,
    pub seq: i64,
    /// `data`（物品 / 位置 / 分类）、`members`（成员或空间信息）、`invite`（邀请）、`removed`（被移出或解散）。
    pub kind: String,
}

// ---------- 请求 ----------

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateFamilyRequest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub rooms: Vec<String>,
    /// 把个人空间的物品、位置与自建分类一并移入。
    #[serde(default)]
    pub import_personal: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameSpaceRequest {
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DissolveSpaceRequest {
    pub confirm_name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferOwnerRequest {
    pub user_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteRequest {
    pub user_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationInput {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// 显式 `null` 为移到顶层。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub parent_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryInput {
    pub id: String,
    pub name: String,
    pub icon: String,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<i32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub location_id: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default = "default_quantity")]
    pub quantity: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub min_quantity: Option<f64>,
    #[serde(default)]
    pub owner_user_id: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub purchase_date: Option<String>,
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub expire_date: Option<String>,
    #[serde(default)]
    pub warranty_until: Option<String>,
    #[serde(default)]
    pub lent_to: Option<String>,
    #[serde(default)]
    pub lent_due: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub photos: Vec<InventoryPhoto>,
}

fn default_quantity() -> f64 {
    1.0
}

/// 只带改动的字段：省略 = 不改，可空字段显式 `null` = 清除。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub location_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub category_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub min_quantity: Presence<f64>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub owner_user_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tags: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub purchase_date: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub price: Presence<f64>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub expire_date: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub warranty_until: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub lent_to: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub lent_due: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub photos: Option<Vec<InventoryPhoto>>,
}

/// 批量修改（移动、改分类、改状态、改归属、加减标签）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchItemsRequest {
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub location_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub category_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub owner_user_id: Presence<String>,
    #[serde(default)]
    pub add_tags: Vec<String>,
    #[serde(default)]
    pub remove_tags: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IdsRequest {
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferItemsRequest {
    pub ids: Vec<String>,
    pub target_space_id: String,
    #[serde(default)]
    pub target_location_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseInput {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default = "default_quantity")]
    pub quantity: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub est_price: Option<f64>,
    #[serde(default)]
    pub channel: String,
    #[serde(default)]
    pub link: String,
    #[serde(default)]
    pub location_id: Option<String>,
    #[serde(default)]
    pub assignee_user_id: Option<String>,
    #[serde(default)]
    pub need_by: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// 只带改动的字段：省略 = 不改，可空字段显式 `null` = 清除。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchasePatch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub item_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub category_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub est_price: Presence<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub location_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub assignee_user_id: Presence<String>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub need_by: Presence<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// 以下只对已入库的记录有意义（更正实付与日期）。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub paid_amount: Presence<f64>,
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub purchase_date: Presence<String>,
}

/// 入库的一项。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceiveEntry {
    pub id: String,
    /// 实际数量；省略为计划数量。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quantity: Option<f64>,
    /// 实付合计。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paid_amount: Option<f64>,
    /// 到期日（保质期）；填了时写到物品上。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expire_date: Option<String>,
    /// 放到哪里：省略为默认（补货为物品现在的位置，新物品为计划位置），`null` 为未放置。
    #[serde(default, skip_serializing_if = "Presence::is_absent")]
    pub location_id: Presence<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReceivePurchasesRequest {
    /// 购买日期，省略为服务端业务时区的今天。
    #[serde(default)]
    pub purchase_date: Option<String>,
    pub entries: Vec<ReceiveEntry>,
}

/// 把采购发到家庭待办（v3.2.28）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PurchaseFamilyTodoRequest {
    /// 待办 ID，由客户端生成；重复提交返回已有的结果。
    pub id: String,
    /// 要发送的采购项；已买到、已入库或已在别的待办里的会跳过。
    pub ids: Vec<String>,
    #[serde(default)]
    pub start_date: Option<String>,
    #[serde(default)]
    pub start_time: Option<String>,
    /// 谁去买（成员的账号 ID）；为空表示谁都可以。
    #[serde(default)]
    pub user_ids: Vec<String>,
}

/// 删除位置时里面的东西怎么办。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocationDeleteMode {
    /// 子位置与物品移到上一级（默认）。
    #[default]
    Lift,
    /// 一并删除（进回收站）。
    Cascade,
}

// ---------- 后台 ----------

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryStats {
    pub personal_spaces: i64,
    pub family_spaces: i64,
    pub items: i64,
    pub photo_files: i64,
    pub photo_bytes: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserFamilyInfo {
    pub space_id: String,
    pub name: String,
    pub role: String,
    pub member_count: i64,
}

// ---------- 校验 ----------

fn bounded(value: &str, max: usize, label: &str) -> Result<String, String> {
    let cleaned: String = value.chars().filter(|c| !c.is_control()).collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        return Err(format!("{label}不能为空"));
    }
    if cleaned.chars().count() > max {
        return Err(format!("{label}不能超过 {max} 个字"));
    }
    Ok(cleaned.to_string())
}

fn optional_text(value: &str, max: usize, label: &str) -> Result<String, String> {
    let cleaned: String = value
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.chars().count() > max {
        return Err(format!("{label}不能超过 {max} 个字"));
    }
    Ok(cleaned.to_string())
}

pub fn normalize_space_name(value: &str) -> Result<String, String> {
    bounded(value, MAX_SPACE_NAME_CHARS, "家庭名称")
}

pub fn normalize_location_name(value: &str) -> Result<String, String> {
    bounded(value, MAX_LOCATION_NAME_CHARS, "位置名称")
}

pub fn normalize_category_name(value: &str) -> Result<String, String> {
    bounded(value, MAX_CATEGORY_NAME_CHARS, "分类名称")
}

pub fn normalize_item_name(value: &str) -> Result<String, String> {
    bounded(value, MAX_ITEM_NAME_CHARS, "物品名称")
}

pub fn normalize_unit(value: &str) -> Result<String, String> {
    optional_text(value, MAX_UNIT_CHARS, "单位")
}

pub fn normalize_note(value: &str) -> Result<String, String> {
    optional_text(value, MAX_NOTE_CHARS, "备注")
}

pub fn normalize_location_note(value: &str) -> Result<String, String> {
    optional_text(value, MAX_LOCATION_NOTE_CHARS, "位置备注")
}

pub fn normalize_channel(value: &str) -> Result<String, String> {
    optional_text(value, MAX_CHANNEL_CHARS, "购买渠道").map(|v| v.replace(['\n', '\t'], " "))
}

pub fn normalize_purchase_note(value: &str) -> Result<String, String> {
    optional_text(value, MAX_PURCHASE_NOTE_CHARS, "备注")
}

/// 商品链接：空，或 `http://` / `https://` 开头、不含空白。
pub fn normalize_link(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(String::new());
    }
    let lower = value.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://"))
        || value.chars().any(|c| c.is_whitespace() || c.is_control())
        || value.len() <= "https://".len()
    {
        return Err("商品链接须以 http:// 或 https:// 开头".to_string());
    }
    if value.chars().count() > MAX_LINK_CHARS {
        return Err(format!("商品链接不能超过 {MAX_LINK_CHARS} 个字符"));
    }
    Ok(value.to_string())
}

/// 物品是否需要补货：设置了库存提醒，且数量 ≤ 阈值或已用完（已处理的不算）。
pub fn needs_restock(item: &InventoryItem) -> bool {
    match item.min_quantity {
        Some(min) => {
            item.deleted_at.is_none()
                && item.status != STATUS_DISPOSED
                && (item.status == STATUS_USED_UP || item.quantity <= min)
        }
        None => false,
    }
}

/// 自动加入采购时的数量：阈值向上取整，至少 1。
pub fn restock_quantity(min_quantity: Option<f64>) -> f64 {
    min_quantity
        .filter(|v| v.is_finite())
        .map(|v| v.ceil().max(1.0))
        .unwrap_or(1.0)
        .min(MAX_QUANTITY)
}

/// 金额的简短写法：`¥12`、`¥12.5`。
pub fn format_money(value: f64) -> String {
    format!("¥{}", format_quantity(value))
}

/// 借出对象：空白视为没有。
pub fn normalize_lent_to(value: Option<&str>) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(raw) => {
            let text = optional_text(raw, MAX_LENT_TO_CHARS, "借出对象")?;
            Ok((!text.is_empty()).then_some(text))
        }
    }
}

pub fn validate_location_kind(kind: &str) -> Result<String, String> {
    LOCATION_KINDS
        .contains(&kind)
        .then(|| kind.to_string())
        .ok_or_else(|| "位置类型无效".to_string())
}

pub fn validate_item_status(status: &str) -> Result<String, String> {
    ITEM_STATUSES
        .contains(&status)
        .then(|| status.to_string())
        .ok_or_else(|| "物品状态无效".to_string())
}

pub fn validate_category_icon(icon: &str) -> Result<String, String> {
    CATEGORY_ICONS
        .contains(&icon)
        .then(|| icon.to_string())
        .ok_or_else(|| "分类图标无效".to_string())
}

/// 客户端生成的 ID：8–36 位字母、数字或 `-`。
pub fn validate_id(id: &str) -> Result<String, String> {
    let id = id.trim();
    if (8..=36).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        Ok(id.to_ascii_lowercase())
    } else {
        Err("ID 格式无效".to_string())
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn normalize_quantity(value: f64) -> Result<f64, String> {
    if !value.is_finite() || !(0.0..=MAX_QUANTITY).contains(&value) {
        return Err("数量需在 0 到 1000000 之间".to_string());
    }
    Ok(round2(value))
}

pub fn normalize_price(value: f64) -> Result<f64, String> {
    if !value.is_finite() || !(0.0..=MAX_PRICE).contains(&value) {
        return Err("价格无效".to_string());
    }
    Ok(round2(value))
}

/// `YYYY-MM-DD` 的合法日期。
pub fn normalize_date(value: &str, label: &str) -> Result<String, String> {
    let value = value.trim();
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(|date| date.format("%Y-%m-%d").to_string())
        .map_err(|_| format!("{label}格式无效"))
}

pub fn normalize_photos(photos: &[InventoryPhoto]) -> Result<Vec<InventoryPhoto>, String> {
    if photos.len() > MAX_PHOTOS_PER_ITEM {
        return Err(format!("每件物品最多 {MAX_PHOTOS_PER_ITEM} 张照片"));
    }
    let mut out: Vec<InventoryPhoto> = Vec::with_capacity(photos.len());
    for photo in photos {
        let sha256 = photo.sha256.trim().to_ascii_lowercase();
        let thumb = photo.thumb.trim().to_ascii_lowercase();
        if !crate::chat::is_sha256_hex(&sha256) || !crate::chat::is_sha256_hex(&thumb) {
            return Err("照片标识无效".to_string());
        }
        if out.iter().any(|p| p.sha256 == sha256) {
            continue;
        }
        out.push(InventoryPhoto {
            sha256,
            thumb,
            width: photo.width.min(20_000),
            height: photo.height.min(20_000),
        });
    }
    Ok(out)
}

/// 照片引用的全部文件哈希（大图与缩略图）。
pub fn photo_hashes(photos: &[InventoryPhoto]) -> Vec<String> {
    let mut out = Vec::with_capacity(photos.len() * 2);
    for photo in photos {
        for hash in [&photo.sha256, &photo.thumb] {
            if !out.contains(hash) {
                out.push(hash.clone());
            }
        }
    }
    out
}

/// 允许作为收纳照片的格式（按文件头识别）。
pub fn photo_mime(head: &[u8]) -> Option<&'static str> {
    match crate::chat::detect_image_mime(head) {
        Some(mime @ ("image/webp" | "image/jpeg" | "image/png")) => Some(mime),
        _ => None,
    }
}

/// 名称末尾的“×数量”写法：`电池 ×4`、`电池 x 4`、`电池*4` → (`电池`, 4)。
pub fn parse_name_quantity(raw: &str) -> (String, Option<f64>) {
    let trimmed = raw.trim();
    let Some(pos) = trimmed.rfind(['×', 'x', 'X', '*', '＊']) else {
        return (trimmed.to_string(), None);
    };
    let (name, rest) = trimmed.split_at(pos);
    let digits = rest.chars().skip(1).collect::<String>().trim().to_string();
    let name = name.trim();
    match digits.parse::<f64>() {
        Ok(value) if !name.is_empty() && value > 0.0 && value <= MAX_QUANTITY => {
            (name.to_string(), Some(round2(value)))
        }
        _ => (trimmed.to_string(), None),
    }
}

/// 位置路径：`主卧 › 衣柜 › 第二层`。`lookup` 返回 (名称, 上级)。
pub fn location_path<F>(id: Option<&str>, lookup: F) -> String
where
    F: Fn(&str) -> Option<(String, Option<String>)>,
{
    let mut names: Vec<String> = Vec::new();
    let mut current = id.map(str::to_string);
    while let Some(key) = current {
        if names.len() > MAX_LOCATION_DEPTH * 2 {
            break;
        }
        match lookup(&key) {
            Some((name, parent)) => {
                names.push(name);
                current = parent;
            }
            None => break,
        }
    }
    if names.is_empty() {
        return "未放置".to_string();
    }
    names.reverse();
    names.join(" › ")
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "stored" => "收纳中",
        "in_use" => "在用",
        "lent" => "借出",
        "used_up" => "已用完",
        "disposed" => "已处理",
        _ => "未知",
    }
}

/// 数量的简短写法：整数不带小数点。
pub fn format_quantity(value: f64) -> String {
    if (value - value.round()).abs() < 1e-9 {
        format!("{}", value.round() as i64)
    } else {
        let text = format!("{value:.2}");
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_quantity_is_parsed() {
        assert_eq!(
            parse_name_quantity("5 号电池 ×4"),
            ("5 号电池".to_string(), Some(4.0))
        );
        assert_eq!(
            parse_name_quantity("毛巾x2"),
            ("毛巾".to_string(), Some(2.0))
        );
        assert_eq!(
            parse_name_quantity("大米 * 2.5"),
            ("大米".to_string(), Some(2.5))
        );
        assert_eq!(parse_name_quantity("Xbox"), ("Xbox".to_string(), None));
        assert_eq!(parse_name_quantity("×3"), ("×3".to_string(), None));
        assert_eq!(
            parse_name_quantity("盒子 x0"),
            ("盒子 x0".to_string(), None)
        );
    }

    #[test]
    fn validators() {
        assert!(normalize_item_name("  ").is_err());
        assert_eq!(normalize_item_name(" 护照 ").unwrap(), "护照");
        assert!(normalize_item_name(&"长".repeat(41)).is_err());
        assert!(validate_location_kind("room").is_ok());
        assert!(validate_location_kind("garage").is_err());
        assert!(validate_item_status("lent").is_ok());
        assert!(validate_item_status("lost").is_err());
        assert_eq!(normalize_quantity(1.234).unwrap(), 1.23);
        assert!(normalize_quantity(-1.0).is_err());
        assert!(normalize_quantity(f64::NAN).is_err());
        assert_eq!(normalize_date("2026-2-3", "到期日").unwrap(), "2026-02-03");
        assert!(normalize_date("2026-02-30", "到期日").is_err());
        assert!(validate_id("0f8fad5b-d9cb-469f-a165-70867728950e").is_ok());
        assert!(validate_id("../etc").is_err());
        assert_eq!(normalize_lent_to(Some("  ")).unwrap(), None);
        assert!(normalize_note(&"字".repeat(2001)).is_err());
    }

    #[test]
    fn photos_are_validated_and_deduped() {
        let a = "a".repeat(64);
        let b = "b".repeat(64);
        let photos = vec![
            InventoryPhoto {
                sha256: a.clone(),
                thumb: b.clone(),
                width: 10,
                height: 10,
            },
            InventoryPhoto {
                sha256: a.to_uppercase(),
                thumb: b.clone(),
                width: 10,
                height: 10,
            },
        ];
        let out = normalize_photos(&photos).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(photo_hashes(&out), vec![a.clone(), b]);
        let bad = vec![InventoryPhoto {
            sha256: "x".into(),
            thumb: a,
            width: 0,
            height: 0,
        }];
        assert!(normalize_photos(&bad).is_err());
    }

    #[test]
    fn photo_formats() {
        assert_eq!(photo_mime(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(photo_mime(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(photo_mime(b"GIF89a"), None);
        assert_eq!(photo_mime(b"<svg"), None);
    }

    #[test]
    fn path_is_built_from_root() {
        let lookup = |id: &str| match id {
            "a" => Some(("主卧".to_string(), None)),
            "b" => Some(("衣柜".to_string(), Some("a".to_string()))),
            _ => None,
        };
        assert_eq!(location_path(Some("b"), lookup), "主卧 › 衣柜");
        assert_eq!(location_path(None, lookup), "未放置");
        // 环不会死循环。
        let cyclic = |id: &str| Some((id.to_string(), Some(id.to_string())));
        assert!(!location_path(Some("x"), cyclic).is_empty());
    }

    #[test]
    fn patch_distinguishes_absent_and_null() {
        let patch: ItemPatch = serde_json::from_str(r#"{"quantity":2,"expireDate":null}"#).unwrap();
        assert_eq!(patch.quantity, Some(2.0));
        assert!(patch.location_id.is_absent());
        assert_eq!(patch.expire_date, Presence::Null);
        let json = serde_json::to_string(&patch).unwrap();
        assert!(json.contains("\"expireDate\":null"));
        assert!(!json.contains("locationId"));
    }

    #[test]
    fn quantity_format() {
        assert_eq!(format_quantity(2.0), "2");
        assert_eq!(format_quantity(0.5), "0.5");
        assert_eq!(format_quantity(1.25), "1.25");
    }

    fn sample_item(quantity: f64, min: Option<f64>, status: &str) -> InventoryItem {
        InventoryItem {
            id: "item-0001".into(),
            location_id: None,
            category_id: None,
            name: "纸巾".into(),
            quantity,
            unit: "包".into(),
            min_quantity: min,
            owner_user_id: None,
            status: status.into(),
            tags: Vec::new(),
            purchase_date: None,
            price: None,
            expire_date: None,
            warranty_until: None,
            lent_to: None,
            lent_due: None,
            note: String::new(),
            photos: Vec::new(),
            seq: 1,
            created_by: None,
            updated_by: None,
            created_at: String::new(),
            updated_at: String::new(),
            deleted_at: None,
        }
    }

    #[test]
    fn restock_rules() {
        assert!(!needs_restock(&sample_item(1.0, None, "stored")));
        assert!(needs_restock(&sample_item(2.0, Some(2.0), "stored")));
        assert!(!needs_restock(&sample_item(3.0, Some(2.0), "in_use")));
        assert!(needs_restock(&sample_item(5.0, Some(2.0), "used_up")));
        assert!(!needs_restock(&sample_item(0.0, Some(2.0), "disposed")));
        assert_eq!(restock_quantity(Some(2.0)), 2.0);
        assert_eq!(restock_quantity(Some(0.5)), 1.0);
        assert_eq!(restock_quantity(Some(0.0)), 1.0);
        assert_eq!(restock_quantity(Some(2.5)), 3.0);
        assert_eq!(restock_quantity(None), 1.0);
    }

    #[test]
    fn purchase_fields() {
        assert_eq!(normalize_link("").unwrap(), "");
        assert_eq!(
            normalize_link(" https://item.jd.com/1.html ").unwrap(),
            "https://item.jd.com/1.html"
        );
        assert!(normalize_link("javascript:alert(1)").is_err());
        assert!(normalize_link("https://a b").is_err());
        assert!(normalize_link("https://").is_err());
        assert_eq!(normalize_channel(" 京东 ").unwrap(), "京东");
        assert!(normalize_channel(&"店".repeat(21)).is_err());
        assert_eq!(format_money(12.5), "¥12.5");
        let patch: PurchasePatch =
            serde_json::from_str(r#"{"estPrice":null,"needBy":"2026-12-20"}"#).unwrap();
        assert_eq!(patch.est_price, Presence::Null);
        assert!(patch.item_id.is_absent());
        let entry: ReceiveEntry = serde_json::from_str(r#"{"id":"p1","locationId":null}"#).unwrap();
        assert_eq!(entry.location_id, Presence::Null);
        let entry: ReceiveEntry = serde_json::from_str(r#"{"id":"p1"}"#).unwrap();
        assert!(entry.location_id.is_absent());
    }

    #[test]
    fn old_snapshots_without_purchases_still_parse() {
        let json = r#"{"space":{"id":"s","kind":"personal","name":"我的物品","ownerId":"u","myRole":"owner","memberCount":1,"itemCount":0,"seq":1,"createdAt":""},"members":[],"locations":[],"categories":[],"items":[],"seq":1}"#;
        let snapshot: InventorySnapshot = serde_json::from_str(json).unwrap();
        assert!(snapshot.purchases.is_empty());
    }

    #[test]
    fn preset_categories_use_known_icons() {
        for preset in PRESET_CATEGORIES {
            assert!(CATEGORY_ICONS.contains(&preset.icon), "{}", preset.icon);
        }
    }
}
