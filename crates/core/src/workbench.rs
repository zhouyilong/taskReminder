//! 工作台与子应用（v3.2.8）：内置应用清单、目录与常用的协议 DTO、后台管理 DTO 与校验。
//!
//! 子应用的代码随客户端发布，[`BUILTIN_APPS`] 是唯一来源：服务端启动时把新出现的应用登记到
//! `workbench_apps`（之后以库里为准，不覆盖后台改过的内容），客户端在本地模式与旧服务端下
//! 用它作为兜底目录。后台只决定上架 / 下架与展示信息，不能凭空新增应用。

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::version::{compare_versions, parse_version};

/// 服务端支持下发工作台目录（`GET /workbench/catalog`）。
pub const WORKBENCH_FEATURE_CATALOG: &str = "workbench.catalog";
/// 服务端支持保存常用应用（`GET/PUT /workbench/prefs`）。
pub const WORKBENCH_FEATURE_PREFS: &str = "workbench.prefs";
/// 健康接口 `workbenchFeatures`。
pub const WORKBENCH_FEATURES: &[&str] = &[WORKBENCH_FEATURE_CATALOG, WORKBENCH_FEATURE_PREFS];

/// 常用应用最多几个。
pub const MAX_FAVORITES: usize = 16;
/// 内置子应用（代码随客户端发布）。预留其他类型（如链接应用）。
pub const APP_KIND_BUILTIN: &str = "builtin";

pub const MAX_APP_NAME_CHARS: usize = 20;
pub const MAX_APP_DESCRIPTION_CHARS: usize = 60;
pub const MAX_KEYWORDS: usize = 10;
pub const MAX_KEYWORD_CHARS: usize = 20;
pub const MAX_CATEGORY_NAME_CHARS: usize = 10;

/// 内置图标库（客户端 `src/workbench/icons.ts` 必须有同名图标，单测校验）。
pub const WORKBENCH_ICONS: &[&str] = &[
    "calendar-check",
    "clock",
    "braces",
    "qr",
    "shuffle",
    "key",
    "calculator",
    "globe",
    "file-text",
    "image",
    "link",
    "ruler",
    "hash",
    "lock",
    "book",
    "chart",
    "note",
    "timer",
    "list",
    "palette",
    "compass",
    "terminal",
    "gift",
    "star",
    // v3.2.9
    "box",
    // v3.2.18
    "folder",
    // v3.2.27
    "users",
];

/// 应用色板（深浅主题各有一套令牌 `--app-<色>-bg` / `--app-<色>-fg`）。
pub const WORKBENCH_COLORS: &[&str] = &[
    "blue", "violet", "green", "amber", "rose", "cyan", "orange", "slate",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinCategory {
    pub key: &'static str,
    pub name: &'static str,
    pub sort_order: i32,
}

pub const BUILTIN_CATEGORIES: &[BuiltinCategory] = &[
    BuiltinCategory {
        key: "time",
        name: "时间日期",
        sort_order: 10,
    },
    BuiltinCategory {
        key: "dev",
        name: "开发工具",
        sort_order: 20,
    },
    BuiltinCategory {
        key: "efficiency",
        name: "效率",
        sort_order: 30,
    },
    BuiltinCategory {
        key: "life",
        name: "生活",
        sort_order: 40,
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltinApp {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub keywords: &'static [&'static str],
    pub category: &'static str,
    pub icon: &'static str,
    pub color: &'static str,
    pub sort_order: i32,
    /// 推荐：从未设置过常用的账号以推荐应用作为初始常用。
    pub featured: bool,
    /// 服务端首次登记时是否上架。
    pub default_published: bool,
    /// 首次随哪个客户端版本发布，登记为最低客户端版本。
    pub since_version: &'static str,
}

pub const BUILTIN_APPS: &[BuiltinApp] = &[
    BuiltinApp {
        key: "workday-calc",
        name: "工作日计算",
        description: "两个日期间的工作日数，加减 N 个工作日",
        keywords: &["工作日", "节假日", "日期", "gzr"],
        category: "time",
        icon: "calendar-check",
        color: "blue",
        sort_order: 10,
        featured: true,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "timestamp",
        name: "时间戳转换",
        description: "秒 / 毫秒时间戳与本地时间互转",
        keywords: &["timestamp", "unix", "时间", "sjc"],
        category: "dev",
        icon: "clock",
        color: "cyan",
        sort_order: 20,
        featured: true,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "json-format",
        name: "JSON 格式化",
        description: "格式化、压缩、校验并定位错误行列",
        keywords: &["json", "格式化", "校验", "gsh"],
        category: "dev",
        icon: "braces",
        color: "violet",
        sort_order: 30,
        featured: true,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "qr-generate",
        name: "二维码生成",
        description: "文本或链接生成二维码，一键复制为图片",
        keywords: &["二维码", "qrcode", "ewm"],
        category: "efficiency",
        icon: "qr",
        color: "green",
        sort_order: 40,
        featured: true,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "random-pick",
        name: "随机抽签",
        description: "从名单抽取若干人，或随机分组",
        keywords: &["抽签", "抽奖", "分组", "随机", "cq"],
        category: "life",
        icon: "shuffle",
        color: "rose",
        sort_order: 50,
        featured: false,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "password-gen",
        name: "密码生成",
        description: "按长度和字符集生成强密码，不保存",
        keywords: &["密码", "password", "随机", "mm"],
        category: "dev",
        icon: "key",
        color: "orange",
        sort_order: 60,
        featured: false,
        default_published: true,
        since_version: "3.2.8",
    },
    BuiltinApp {
        key: "inventory",
        name: "物品管理",
        description: "东西放在哪、采购与库存，家人一起管理",
        keywords: &[
            "物品",
            "收纳",
            "采购",
            "购物",
            "补货",
            "找东西",
            "家庭",
            "到期",
            "wpgl",
            "wpsn",
        ],
        category: "life",
        icon: "box",
        color: "amber",
        sort_order: 5,
        featured: true,
        default_published: true,
        since_version: "3.2.9",
    },
    BuiltinApp {
        key: "reading",
        name: "阅读成长",
        description: "读书计划与每日打卡，可为孩子代管",
        keywords: &["阅读", "读书", "计划", "打卡", "孩子", "书架", "ydcz"],
        category: "life",
        icon: "book",
        color: "green",
        sort_order: 6,
        featured: true,
        default_published: true,
        since_version: "3.2.14",
    },
    BuiltinApp {
        key: "family",
        name: "家庭日历",
        description: "全家共用的日程与待办，到点提醒相关的人",
        keywords: &["家庭", "日历", "日程", "共同待办", "家人", "孩子", "jtrl"],
        category: "life",
        icon: "users",
        color: "rose",
        sort_order: 3,
        featured: true,
        default_published: true,
        since_version: "3.2.27",
    },
    BuiltinApp {
        key: "drive",
        name: "微盘",
        description: "存放文件，与聊天会话共享",
        keywords: &["微盘", "网盘", "文件", "共享", "聊天文件", "wp"],
        category: "efficiency",
        icon: "folder",
        color: "blue",
        sort_order: 4,
        featured: true,
        default_published: true,
        since_version: "3.2.18",
    },
];

pub fn find_builtin_app(key: &str) -> Option<&'static BuiltinApp> {
    BUILTIN_APPS.iter().find(|app| app.key == key)
}

pub fn is_builtin_category(key: &str) -> bool {
    BUILTIN_CATEGORIES
        .iter()
        .any(|category| category.key == key)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchCategory {
    pub key: String,
    pub name: String,
    pub sort_order: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchAppInfo {
    pub key: String,
    #[serde(default = "default_kind")]
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub keywords: Vec<String>,
    pub category: String,
    pub icon: String,
    pub color: String,
    #[serde(default)]
    pub sort_order: i32,
    #[serde(default)]
    pub featured: bool,
    #[serde(default)]
    pub min_client_version: Option<String>,
}

fn default_kind() -> String {
    APP_KIND_BUILTIN.to_string()
}

impl From<&BuiltinApp> for WorkbenchAppInfo {
    fn from(app: &BuiltinApp) -> Self {
        Self {
            key: app.key.to_string(),
            kind: APP_KIND_BUILTIN.to_string(),
            name: app.name.to_string(),
            description: app.description.to_string(),
            keywords: app.keywords.iter().map(|k| k.to_string()).collect(),
            category: app.category.to_string(),
            icon: app.icon.to_string(),
            color: app.color.to_string(),
            sort_order: app.sort_order,
            featured: app.featured,
            min_client_version: Some(app.since_version.to_string()),
        }
    }
}

impl From<&BuiltinCategory> for WorkbenchCategory {
    fn from(category: &BuiltinCategory) -> Self {
        Self {
            key: category.key.to_string(),
            name: category.name.to_string(),
            sort_order: category.sort_order,
        }
    }
}

/// `GET /workbench/catalog`：已上架的应用与分类。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchCatalog {
    /// 目录版本：后台每次改动加一，客户端据此判断是否需要刷新。
    pub catalog_version: i64,
    pub categories: Vec<WorkbenchCategory>,
    pub apps: Vec<WorkbenchAppInfo>,
}

impl WorkbenchCatalog {
    /// 内置清单中默认上架的应用（本地模式与旧服务端的兜底目录）。
    pub fn builtin() -> Self {
        Self {
            catalog_version: 0,
            categories: BUILTIN_CATEGORIES.iter().map(Into::into).collect(),
            apps: BUILTIN_APPS
                .iter()
                .filter(|app| app.default_published)
                .map(Into::into)
                .collect(),
        }
    }
}

/// 常用应用（`GET/PUT /workbench/prefs`）。`updated_at` 为空表示从未保存过（此时 `favorites` 是推荐应用）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchPrefs {
    pub favorites: Vec<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchPrefsUpdate {
    pub favorites: Vec<String>,
}

/// SSE `event: workbench` 的数据：后台改了目录。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchEventPayload {
    pub catalog_version: i64,
}

/// 后台应用列表的一行。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchApp {
    #[serde(flatten)]
    pub info: WorkbenchAppInfo,
    pub published: bool,
    /// 是否在本服务端版本的内置清单中（不在的是更新版本客户端带来的、或已移除的应用）。
    pub builtin: bool,
    pub updated_at: String,
    #[serde(default)]
    pub updated_by: Option<String>,
}

/// `PATCH /admin/workbench/apps/{key}`：只改传了的字段；`minClientVersion` 传空字符串表示清除。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchAppPatch {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub keywords: Option<Vec<String>>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i32>,
    #[serde(default)]
    pub featured: Option<bool>,
    #[serde(default)]
    pub published: Option<bool>,
    #[serde(default)]
    pub min_client_version: Option<String>,
    /// 乐观并发：与库里的 `updatedAt` 不一致时返回 409。
    #[serde(default)]
    pub expected_updated_at: Option<String>,
}

/// `POST /admin/workbench/apps/status`：批量上架 / 下架。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchStatusRequest {
    pub keys: Vec<String>,
    pub published: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchStatusResponse {
    pub changed: u64,
    pub catalog_version: i64,
}

/// 后台分类列表的一行。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchCategory {
    pub key: String,
    pub name: String,
    pub sort_order: i32,
    pub app_count: i64,
}

/// 新建（带 `key`）或修改分类。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminWorkbenchCategoryInput {
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub sort_order: Option<i32>,
}

/// 应用 key：2–32 位小写字母、数字或连字符，以字母开头。
pub fn validate_app_key(key: &str) -> Result<String, &'static str> {
    validate_slug(key).map_err(|_| "应用标识需为 2 到 32 位小写字母、数字或连字符，且以字母开头")
}

/// 分类 key：规则同应用 key。
pub fn validate_category_key(key: &str) -> Result<String, &'static str> {
    validate_slug(key).map_err(|_| "分类标识需为 2 到 32 位小写字母、数字或连字符，且以字母开头")
}

fn validate_slug(key: &str) -> Result<String, ()> {
    let key = key.trim();
    let mut chars = key.chars();
    let first = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    let rest = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if (2..=32).contains(&key.len()) && first && rest {
        Ok(key.to_string())
    } else {
        Err(())
    }
}

fn bounded_text(value: &str, min: usize, max: usize, label: &str) -> Result<String, String> {
    let value = value.trim();
    let count = value.chars().count();
    if count < min || count > max {
        return Err(if min > 0 {
            format!("{label}需为 {min} 到 {max} 个字")
        } else {
            format!("{label}最多 {max} 个字")
        });
    }
    Ok(value.to_string())
}

pub fn normalize_app_name(value: &str) -> Result<String, String> {
    bounded_text(value, 1, MAX_APP_NAME_CHARS, "应用名称")
}

pub fn normalize_app_description(value: &str) -> Result<String, String> {
    bounded_text(value, 0, MAX_APP_DESCRIPTION_CHARS, "应用说明")
}

pub fn normalize_category_name(value: &str) -> Result<String, String> {
    bounded_text(value, 1, MAX_CATEGORY_NAME_CHARS, "分类名称")
}

/// 关键词：去空白、去重（不区分大小写），最多 [`MAX_KEYWORDS`] 个，每个最多 [`MAX_KEYWORD_CHARS`] 字。
pub fn normalize_keywords(values: &[String]) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        if value.chars().count() > MAX_KEYWORD_CHARS {
            return Err(format!("每个关键词最多 {MAX_KEYWORD_CHARS} 个字"));
        }
        if !out.iter().any(|k| k.eq_ignore_ascii_case(value)) {
            out.push(value.to_string());
        }
    }
    if out.len() > MAX_KEYWORDS {
        return Err(format!("关键词最多 {MAX_KEYWORDS} 个"));
    }
    Ok(out)
}

pub fn validate_icon(icon: &str) -> Result<String, &'static str> {
    WORKBENCH_ICONS
        .iter()
        .find(|known| **known == icon.trim())
        .map(|known| known.to_string())
        .ok_or("不认识的图标")
}

pub fn validate_color(color: &str) -> Result<String, &'static str> {
    WORKBENCH_COLORS
        .iter()
        .find(|known| **known == color.trim())
        .map(|known| known.to_string())
        .ok_or("不认识的颜色")
}

/// 最低客户端版本：空为不限；否则须为合法 SemVer。
pub fn normalize_min_version(value: &str) -> Result<Option<String>, &'static str> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    parse_version(value)
        .map(|_| Some(value.to_string()))
        .map_err(|_| "最低客户端版本需为合法的版本号，如 3.2.8")
}

/// 常用应用：去掉不合法的 key、去重，最多 [`MAX_FAVORITES`] 个（保持顺序）。
pub fn normalize_favorites(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if let Ok(key) = validate_app_key(value) {
            if !out.contains(&key) {
                out.push(key);
            }
        }
        if out.len() >= MAX_FAVORITES {
            break;
        }
    }
    out
}

/// 客户端版本是否满足应用的最低版本要求；无法解析的版本一律视为满足（不因格式问题隐藏）。
pub fn client_supports(min_client_version: Option<&str>, client_version: &str) -> bool {
    let Some(min) = min_client_version.filter(|v| !v.trim().is_empty()) else {
        return true;
    };
    match (
        parse_version(min.trim()),
        parse_version(client_version.trim()),
    ) {
        (Ok(min), Ok(client)) => compare_versions(&client, &min) != Ordering::Less,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_manifest_is_consistent() {
        let mut keys = Vec::new();
        for app in BUILTIN_APPS {
            assert_eq!(validate_app_key(app.key).as_deref(), Ok(app.key));
            assert!(validate_icon(app.icon).is_ok(), "{}", app.icon);
            assert!(validate_color(app.color).is_ok(), "{}", app.color);
            assert!(is_builtin_category(app.category), "{}", app.category);
            assert!(normalize_app_name(app.name).is_ok());
            assert!(normalize_app_description(app.description).is_ok());
            assert!(normalize_min_version(app.since_version).is_ok());
            assert!(!keys.contains(&app.key));
            keys.push(app.key);
        }
        for category in BUILTIN_CATEGORIES {
            assert!(validate_category_key(category.key).is_ok());
            assert!(normalize_category_name(category.name).is_ok());
        }
        assert_eq!(WorkbenchCatalog::builtin().apps.len(), BUILTIN_APPS.len());
    }

    #[test]
    fn validators() {
        assert!(validate_app_key("a").is_err());
        assert!(validate_app_key("1abc").is_err());
        assert!(validate_app_key("Json").is_err());
        assert_eq!(validate_app_key(" json-format ").unwrap(), "json-format");
        assert!(normalize_app_name("  ").is_err());
        assert!(normalize_app_name(&"字".repeat(21)).is_err());
        assert_eq!(normalize_app_description("").unwrap(), "");
        assert_eq!(
            normalize_keywords(&[" json ".into(), "JSON".into(), "".into(), "格式".into()])
                .unwrap(),
            vec!["json".to_string(), "格式".to_string()]
        );
        assert!(normalize_keywords(&(0..11).map(|i| format!("k{i}")).collect::<Vec<_>>()).is_err());
        assert_eq!(normalize_min_version(" ").unwrap(), None);
        assert!(normalize_min_version("3.2").is_err());
        assert!(validate_icon("rocket").is_err());
        assert!(validate_color("red").is_err());
    }

    #[test]
    fn favorites_are_deduped_and_capped() {
        let input: Vec<String> = ["json-format", "BAD", "json-format", "timestamp"]
            .iter()
            .map(|s| s.to_string())
            .chain((0..30).map(|i| format!("app-{i}")))
            .collect();
        let out = normalize_favorites(&input);
        assert_eq!(out.len(), MAX_FAVORITES);
        assert_eq!(
            &out[..2],
            &["json-format".to_string(), "timestamp".to_string()]
        );
    }

    #[test]
    fn version_gate() {
        assert!(client_supports(None, "3.2.7"));
        assert!(client_supports(Some("3.2.8"), "3.2.8"));
        assert!(client_supports(Some("3.2.8"), "3.3.0"));
        assert!(!client_supports(Some("3.2.8"), "3.2.7"));
        assert!(client_supports(Some("bad"), "3.2.7"));
    }

    #[test]
    fn app_info_serializes_camel_case() {
        let info: WorkbenchAppInfo = (&BUILTIN_APPS[0]).into();
        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["sortOrder"], 10);
        assert_eq!(json["minClientVersion"], "3.2.8");
        let admin = AdminWorkbenchApp {
            info,
            published: true,
            builtin: true,
            updated_at: "2026-12-10T00:00:00Z".into(),
            updated_by: None,
        };
        let json = serde_json::to_value(&admin).unwrap();
        assert_eq!(json["key"], "workday-calc");
        assert_eq!(json["published"], true);
    }
}
