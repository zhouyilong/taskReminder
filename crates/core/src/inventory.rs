//! 物品收纳（v3.2.9）：收纳空间（个人 / 家庭）、成员与邀请、位置树、分类、物品、照片与动态的协议 DTO 与校验。
//!
//! 收纳数据只存云端（与聊天相同），不进入客户端 SQLite 业务库与同步协议，与 `SCHEMA_VERSION` 无关。
//! 每个空间有一个变更序号 `seq`：每次写入在同一事务里加一并写到改动的每一行，客户端按
//! `changes?after=<seq>` 增量补拉（含删除墓碑）。

use serde::{Deserialize, Serialize};

use crate::presence::Presence;

/// 服务端支持物品收纳（健康接口 `inventoryFeatures`）。
pub const INVENTORY_FEATURE_CORE: &str = "inventory.core";
pub const INVENTORY_FEATURES: &[&str] = &[INVENTORY_FEATURE_CORE];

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

pub const SPACE_PERSONAL: &str = "personal";
pub const SPACE_FAMILY: &str = "family";
pub const ROLE_OWNER: &str = "owner";
pub const ROLE_MEMBER: &str = "member";

pub const LOCATION_KINDS: &[&str] = &["room", "furniture", "container", "area"];
pub const ITEM_STATUSES: &[&str] = &["stored", "in_use", "lent", "used_up", "disposed"];
pub const STATUS_STORED: &str = "stored";
pub const STATUS_LENT: &str = "lent";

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

    #[test]
    fn preset_categories_use_known_icons() {
        for preset in PRESET_CATEGORIES {
            assert!(CATEGORY_ICONS.contains(&preset.icon), "{}", preset.icon);
        }
    }
}
