//! 物品收纳的查询纯函数（v3.2.10，本地接口用）：位置路径与按路径解析、搜索、需关注分类。
//!
//! 搜索与提醒规则与界面（`src/workbench/apps/inventory/logic.ts`）一致，两边共用
//! `src/workbench/apps/inventory/testdata/search-cases.json` 的用例。

use std::collections::HashMap;

use chrono::NaiveDate;
use task_reminder_core::inventory::{location_path, InventoryItem, InventoryLocation};

/// 位置查找表：id → (名称, 上级)。
pub struct Places<'a> {
    by_id: HashMap<&'a str, &'a InventoryLocation>,
    all: &'a [InventoryLocation],
}

impl<'a> Places<'a> {
    pub fn new(locations: &'a [InventoryLocation]) -> Self {
        Self {
            by_id: locations.iter().map(|l| (l.id.as_str(), l)).collect(),
            all: locations,
        }
    }

    pub fn get(&self, id: &str) -> Option<&'a InventoryLocation> {
        self.by_id.get(id).copied()
    }

    /// `主卧 › 衣柜 › 第二层`；没有位置为“未放置”。
    pub fn path(&self, id: Option<&str>) -> String {
        location_path(id, |key| {
            self.by_id
                .get(key)
                .map(|l| (l.name.clone(), l.parent_id.clone()))
        })
    }

    /// 上级不存在的按顶层处理（与界面一致）。
    fn parent_of(&self, location: &InventoryLocation) -> Option<&'a str> {
        location
            .parent_id
            .as_deref()
            .and_then(|p| self.by_id.get(p).map(|l| l.id.as_str()))
    }

    fn children(&self, parent: Option<&str>) -> Vec<&'a InventoryLocation> {
        self.all
            .iter()
            .filter(|l| self.parent_of(l) == parent)
            .collect()
    }

    /// 左侧位置树复制的文本包含空间名。只在指定空间内按完整路径匹配，避免误用同名子位置。
    pub fn resolve_in_space(
        &self,
        space: &str,
        raw: &str,
    ) -> Result<&'a InventoryLocation, String> {
        if let Some(full) = raw
            .trim()
            .strip_prefix(space)
            .and_then(|s| s.strip_prefix(" › "))
        {
            let mut matches = self.all.iter().filter(|l| self.path(Some(&l.id)) == full);
            if let Some(location) = matches.next() {
                if matches.next().is_none() {
                    return Ok(location);
                }
                return Err(format!("位置“{raw}”不唯一，请用 locationId"));
            }
        }
        self.resolve(raw)
    }

    /// 按路径找位置：`主卧 › 衣柜`、`主卧/衣柜`、`主卧>衣柜` 都可以。先从顶层逐级精确匹配；
    /// 不行时找“路径以这几级结尾”的唯一位置（如只写“衣柜”）。找不到或有歧义时返回说明与候选。
    pub fn resolve(&self, raw: &str) -> Result<&'a InventoryLocation, String> {
        let segments: Vec<String> = raw
            .split(['›', '/', '／', '>', '＞', '\\'])
            .map(|s| s.trim().to_lowercase())
            .filter(|s| !s.is_empty())
            .collect();
        if segments.is_empty() {
            return Err("位置路径为空".to_string());
        }
        // 从顶层逐级匹配。
        let mut parent: Option<&str> = None;
        let mut found: Option<&'a InventoryLocation> = None;
        for segment in &segments {
            let matches: Vec<_> = self
                .children(parent)
                .into_iter()
                .filter(|l| l.name.trim().to_lowercase() == *segment)
                .collect();
            match matches.as_slice() {
                [one] => {
                    found = Some(one);
                    parent = Some(one.id.as_str());
                }
                _ => {
                    found = None;
                    break;
                }
            }
        }
        if let Some(location) = found {
            return Ok(location);
        }
        // 路径以这几级结尾的位置。
        let wanted = segments.join("\u{1}");
        let candidates: Vec<&'a InventoryLocation> = self
            .all
            .iter()
            .filter(|l| {
                let names: Vec<String> = self
                    .path(Some(&l.id))
                    .split(" › ")
                    .map(|s| s.trim().to_lowercase())
                    .collect();
                names.len() >= segments.len()
                    && names[names.len() - segments.len()..].join("\u{1}") == wanted
            })
            .collect();
        match candidates.as_slice() {
            [one] => Ok(one),
            [] => {
                let last = segments.last().map(String::as_str).unwrap_or_default();
                let similar: Vec<String> = self
                    .all
                    .iter()
                    .filter(|l| {
                        let name = l.name.to_lowercase();
                        name.contains(last) || last.contains(name.as_str())
                    })
                    .take(10)
                    .map(|l| self.path(Some(&l.id)))
                    .collect();
                if similar.is_empty() {
                    Err(format!(
                        "没有找到位置“{}”，可先用 inventory_list_locations 查看，或用 inventory_create_location 新建",
                        raw.trim()
                    ))
                } else {
                    Err(format!(
                        "没有找到位置“{}”。相近的位置：{}",
                        raw.trim(),
                        similar.join("；")
                    ))
                }
            }
            many => Err(format!(
                "位置“{}”不唯一，请写出完整路径或用 locationId：{}",
                raw.trim(),
                many.iter()
                    .take(10)
                    .map(|l| format!("{}（{}）", self.path(Some(&l.id)), l.id))
                    .collect::<Vec<_>>()
                    .join("；")
            )),
        }
    }
}

/// 搜索词：按空白拆开、小写、去空。
pub fn search_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect()
}

/// 匹配名称、分类、标签、备注、借出对象与位置路径；多个词为“且”，`#词` 只按前缀匹配标签。
/// 不按状态过滤（调用方决定是否去掉已用完 / 已处理）。
pub fn matches(
    item: &InventoryItem,
    terms: &[String],
    places: &Places<'_>,
    category: Option<&str>,
) -> bool {
    if terms.is_empty() {
        return false;
    }
    let path = places.path(item.location_id.as_deref());
    let tags: Vec<String> = item.tags.iter().map(|t| t.to_lowercase()).collect();
    let mut parts = vec![
        item.name.as_str(),
        category.unwrap_or_default(),
        item.note.as_str(),
        item.lent_to.as_deref().unwrap_or_default(),
        path.as_str(),
    ];
    parts.extend(item.tags.iter().map(String::as_str));
    let haystack = parts.join("\n").to_lowercase();
    terms.iter().all(|term| match term.strip_prefix('#') {
        Some(tag) if !tag.is_empty() => tags.iter().any(|t| t.starts_with(tag)),
        _ => haystack.contains(term.as_str()),
    })
}

/// 默认列表里不显示的状态（已用完、已处理）。
pub fn is_inactive(item: &InventoryItem) -> bool {
    matches!(item.status.as_str(), "used_up" | "disposed")
}

/// 需关注的一条。
#[derive(Clone, Debug, PartialEq)]
pub struct Reminder<'a> {
    pub item: &'a InventoryItem,
    /// `expired` / `soon` / `warranty` / `lowstock` / `lent`
    pub kind: &'static str,
    pub date: Option<String>,
    pub days: Option<i64>,
}

fn days_between(from: NaiveDate, to: &str) -> Option<i64> {
    NaiveDate::parse_from_str(to, "%Y-%m-%d")
        .ok()
        .map(|date| (date - from).num_days())
}

/// 需关注的物品（与界面“提醒”页同一规则），按紧急程度排序。
pub fn reminders<'a>(
    items: &'a [InventoryItem],
    today: NaiveDate,
    soon_days: i64,
) -> Vec<Reminder<'a>> {
    let mut out: Vec<Reminder<'a>> = Vec::new();
    for item in items
        .iter()
        .filter(|i| !is_inactive(i) && i.deleted_at.is_none())
    {
        if let Some(date) = item.expire_date.as_deref() {
            if let Some(days) = days_between(today, date) {
                if days < 0 || days <= soon_days {
                    out.push(Reminder {
                        item,
                        kind: if days < 0 { "expired" } else { "soon" },
                        date: Some(date.to_string()),
                        days: Some(days),
                    });
                }
            }
        }
        if let Some(date) = item.warranty_until.as_deref() {
            if let Some(days) = days_between(today, date).filter(|d| (0..=soon_days).contains(d)) {
                out.push(Reminder {
                    item,
                    kind: "warranty",
                    date: Some(date.to_string()),
                    days: Some(days),
                });
            }
        }
        if item.min_quantity.is_some_and(|min| item.quantity <= min) {
            out.push(Reminder {
                item,
                kind: "lowstock",
                date: None,
                days: None,
            });
        }
        if item.status == "lent" {
            out.push(Reminder {
                item,
                kind: "lent",
                date: item.lent_due.clone(),
                days: item
                    .lent_due
                    .as_deref()
                    .and_then(|d| days_between(today, d)),
            });
        }
    }
    let rank = |kind: &str| match kind {
        "expired" => 0,
        "lent" => 1,
        "soon" => 2,
        "lowstock" => 3,
        _ => 4,
    };
    out.sort_by(|a, b| {
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then(a.days.unwrap_or(99_999).cmp(&b.days.unwrap_or(99_999)))
            .then(a.item.name.cmp(&b.item.name))
    });
    out
}

/// 提醒的一句话状态（与界面文案一致）。
pub fn reminder_state(reminder: &Reminder<'_>) -> String {
    let quantity = task_reminder_core::inventory::format_quantity(reminder.item.quantity);
    match (reminder.kind, reminder.days) {
        ("lowstock", _) => format!("剩 {}{}", quantity, reminder.item.unit),
        ("lent", None) => "未约定归还".to_string(),
        ("lent", Some(d)) if d < 0 => format!("超期 {} 天", -d),
        ("lent", Some(0)) => "今天应还".to_string(),
        ("lent", Some(d)) => format!("{d} 天后应还"),
        ("expired", Some(d)) => format!("过期 {} 天", -d),
        ("soon", Some(0)) => "今天到期".to_string(),
        ("soon", Some(d)) => format!("{d} 天后到期"),
        ("warranty", Some(0)) => "保修今天到期".to_string(),
        ("warranty", Some(d)) => format!("保修 {d} 天后到期"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const CASES: &str =
        include_str!("../../../src/workbench/apps/inventory/testdata/search-cases.json");

    fn location(id: &str, name: &str, parent: Option<&str>) -> InventoryLocation {
        InventoryLocation {
            id: id.to_string(),
            parent_id: parent.map(str::to_string),
            name: name.to_string(),
            kind: "room".to_string(),
            note: String::new(),
            sort_order: 0,
            seq: 1,
            created_by: None,
            updated_by: None,
            created_at: String::new(),
            updated_at: String::new(),
            deleted_at: None,
        }
    }

    pub(crate) fn item(id: &str, name: &str) -> InventoryItem {
        InventoryItem {
            id: id.to_string(),
            location_id: None,
            category_id: None,
            name: name.to_string(),
            quantity: 1.0,
            unit: String::new(),
            min_quantity: None,
            owner_user_id: None,
            status: "stored".to_string(),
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

    fn str_of(value: &Value) -> Option<String> {
        value.as_str().map(str::to_string)
    }

    #[test]
    fn shared_search_cases_match_the_ui() {
        let data: Value = serde_json::from_str(CASES).unwrap();
        let locations: Vec<InventoryLocation> = data["locations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                location(
                    l["id"].as_str().unwrap(),
                    l["name"].as_str().unwrap(),
                    l["parentId"].as_str(),
                )
            })
            .collect();
        let categories: HashMap<String, String> = data["categories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (str_of(&c["id"]).unwrap(), str_of(&c["name"]).unwrap()))
            .collect();
        let items: Vec<InventoryItem> = data["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| InventoryItem {
                location_id: str_of(&i["locationId"]),
                category_id: str_of(&i["categoryId"]),
                tags: i["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(str_of)
                    .collect(),
                note: str_of(&i["note"]).unwrap_or_default(),
                lent_to: str_of(&i["lentTo"]),
                status: str_of(&i["status"]).unwrap(),
                ..item(i["id"].as_str().unwrap(), i["name"].as_str().unwrap())
            })
            .collect();
        let places = Places::new(&locations);
        for case in data["cases"].as_array().unwrap() {
            let query = case["query"].as_str().unwrap();
            let terms = search_terms(query);
            let found: Vec<&str> = items
                .iter()
                .filter(|i| {
                    matches(
                        i,
                        &terms,
                        &places,
                        i.category_id
                            .as_ref()
                            .and_then(|c| categories.get(c))
                            .map(String::as_str),
                    )
                })
                .map(|i| i.id.as_str())
                .collect();
            let expect: Vec<&str> = case["expect"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            assert_eq!(found, expect, "query {query:?}");
        }
    }

    #[test]
    fn paths_are_resolved_by_full_path_or_unique_suffix() {
        let locations = vec![
            location("bed", "主卧", None),
            location("w1", "衣柜", Some("bed")),
            location("guest", "次卧", None),
            location("w2", "衣柜", Some("guest")),
            location("s", "储藏室", None),
            location("box", "工具箱", Some("s")),
        ];
        let places = Places::new(&locations);
        assert_eq!(
            places
                .resolve_in_space("我家", "我家 › 主卧 › 衣柜")
                .unwrap()
                .id,
            "w1"
        );
        assert!(places
            .resolve_in_space("我家", "老家 › 主卧 › 衣柜")
            .is_err());
        assert!(places.resolve_in_space("我家", "我家 › 工具箱").is_err());
        assert_eq!(places.resolve("主卧 › 衣柜").unwrap().id, "w1");
        assert_eq!(places.resolve(" 次卧/衣柜 ").unwrap().id, "w2");
        assert_eq!(places.resolve("工具箱").unwrap().id, "box");
        let err = places.resolve("衣柜").unwrap_err();
        assert!(err.contains("不唯一") && err.contains("主卧 › 衣柜"));
        let err = places.resolve("储藏室/工具柜").unwrap_err();
        assert!(err.contains("没有找到"));
        assert!(places.resolve(" / ").is_err());
        assert_eq!(places.path(Some("box")), "储藏室 › 工具箱");
    }

    #[test]
    fn reminders_follow_ui_rules() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let items = vec![
            InventoryItem {
                expire_date: Some("2026-12-07".into()),
                ..item("a", "布洛芬")
            },
            InventoryItem {
                expire_date: Some("2026-12-13".into()),
                ..item("b", "牛奶")
            },
            InventoryItem {
                expire_date: Some("2027-06-01".into()),
                ..item("c", "大米")
            },
            InventoryItem {
                quantity: 2.0,
                min_quantity: Some(3.0),
                unit: "包".into(),
                ..item("d", "抽纸")
            },
            InventoryItem {
                status: "lent".into(),
                lent_to: Some("小王".into()),
                lent_due: Some("2026-12-05".into()),
                ..item("e", "投影仪")
            },
            InventoryItem {
                status: "disposed".into(),
                expire_date: Some("2026-01-01".into()),
                ..item("f", "旧药")
            },
        ];
        let list = reminders(&items, today, 30);
        let kinds: Vec<(&str, &str)> = list.iter().map(|r| (r.item.id.as_str(), r.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("a", "expired"),
                ("e", "lent"),
                ("b", "soon"),
                ("d", "lowstock")
            ]
        );
        assert_eq!(reminder_state(&list[0]), "过期 3 天");
        assert_eq!(reminder_state(&list[1]), "超期 5 天");
        assert_eq!(reminder_state(&list[2]), "3 天后到期");
        assert_eq!(reminder_state(&list[3]), "剩 2包");
    }
}
