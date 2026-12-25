//! 本地接口的工具：定义（MCP `tools/list`）、权限分类与执行。REST 路由也转换成同名工具调用。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate};
use serde_json::{json, Map, Value};

use super::family::FamilyTools;
use super::inventory::{self as inventory_tools, InventoryTools};
use super::query::{self, KindFilter, ParsedQuery, StatusFilter, TaskFilter};
use super::reading::ReadingTools;
use crate::kinds::{RepeatMode, TaskStatus};
use crate::models::{FamilyScope, LocalApiConfig, RecurringTask, RepeatOptions, Task};
use crate::time;

/// 工具执行失败。`code` 返回给调用方，REST 映射为对应的 HTTP 状态码。
#[derive(Debug, Clone, PartialEq)]
pub enum ToolError {
    NotFound(String),
    Conflict(String),
    Invalid(String),
    Forbidden(String),
    Busy,
    StickyOpen,
    /// 暂时用不了（如物品管理需要云端模式、连不上服务端），v3.2.10。
    Unavailable(String),
    Internal(String),
}

impl ToolError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::Invalid(_) => "invalid",
            Self::Forbidden(_) => "forbidden",
            Self::Busy => "busy",
            Self::StickyOpen => "sticky_open",
            Self::Unavailable(_) => "unavailable",
            Self::Internal(_) => "internal",
        }
    }

    pub fn http_status(&self) -> u16 {
        match self {
            Self::NotFound(_) => 404,
            Self::Conflict(_) | Self::StickyOpen => 409,
            Self::Invalid(_) => 400,
            Self::Forbidden(_) => 403,
            Self::Busy | Self::Unavailable(_) => 503,
            Self::Internal(_) => 500,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::NotFound(msg)
            | Self::Conflict(msg)
            | Self::Invalid(msg)
            | Self::Forbidden(msg)
            | Self::Unavailable(msg)
            | Self::Internal(msg) => msg.clone(),
            Self::Busy => "正在切换模式或合并数据，请稍后重试".to_string(),
            Self::StickyOpen => {
                "这个待办的便签窗口正在编辑，不能修改正文；请关闭便签后重试，其他字段不受影响"
                    .to_string()
            }
        }
    }

    pub fn to_json(&self) -> Value {
        json!({ "code": self.code(), "message": self.message() })
    }
}

impl From<String> for ToolError {
    /// 应用命令返回的错误多为参数或状态不符（如“提醒时间需晚于当前时间”）。
    fn from(message: String) -> Self {
        Self::Invalid(message)
    }
}

pub type ToolResult<T> = Result<T, ToolError>;

/// 工具读写应用数据的入口。正式实现调用与界面相同的 Tauri 命令（见 `backend.rs`），测试用内存实现。
pub trait Backend: Send + Sync {
    /// 全部未删除的待办（含已完成）。
    fn tasks(&self) -> ToolResult<Vec<Task>>;
    /// 单个待办（含回收站中的）。
    fn task(&self, id: &str) -> ToolResult<Option<Task>>;
    /// 全部未删除的循环提醒。
    fn recurring(&self) -> ToolResult<Vec<RecurringTask>>;
    fn recurring_task(&self, id: &str) -> ToolResult<Option<RecurringTask>>;
    /// 以下各项的 `payload` 与界面调用对应命令时的参数相同。
    fn create_task(&self, payload: Value) -> ToolResult<Task>;
    fn update_task(&self, payload: Value) -> ToolResult<()>;
    fn set_urgent(&self, id: &str, urgent: bool) -> ToolResult<()>;
    /// 转为记事或待办（v3.2.5）。
    fn set_note(&self, id: &str, is_note: bool) -> ToolResult<()>;
    fn complete_task(&self, id: &str) -> ToolResult<()>;
    fn reopen_task(&self, id: &str) -> ToolResult<()>;
    fn delete_task(&self, id: &str) -> ToolResult<()>;
    fn restore_task(&self, id: &str) -> ToolResult<()>;
    fn create_recurring(&self, payload: Value) -> ToolResult<RecurringTask>;
    fn update_recurring(&self, task: RecurringTask) -> ToolResult<()>;
    fn pause_recurring(&self, id: &str) -> ToolResult<()>;
    fn resume_recurring(&self, id: &str) -> ToolResult<()>;
    fn delete_recurring(&self, id: &str) -> ToolResult<()>;
    /// 正在合并或切换模式，暂不允许写入。
    fn busy(&self) -> bool;
    /// 这个待办的便签窗口是否打开着。
    fn sticky_open(&self, id: &str) -> bool;
    /// 写入成功后通知界面刷新。
    fn changed(&self);
    /// 物品管理工具（v3.2.10）；测试用的后端没有时为 None。
    fn inventory(&self) -> Option<&InventoryTools> {
        None
    }
    /// 阅读成长工具（v3.2.15）；测试用的后端没有时为 None。
    fn reading(&self) -> Option<&ReadingTools> {
        None
    }
    /// 家庭日历工具（v3.2.27）；测试用的后端没有时为 None。
    fn family(&self) -> Option<&FamilyTools> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
    Delete,
}

/// 物品管理的工具都以 `inventory_` 开头，另受访问范围控制（v3.2.10）。
pub fn is_inventory_tool(name: &str) -> bool {
    name.starts_with("inventory_")
}

/// 阅读成长的工具都以 `reading_` 开头，另受访问范围控制（v3.2.15）。
pub fn is_reading_tool(name: &str) -> bool {
    name.starts_with("reading_")
}

/// 采购发到家庭待办（v3.2.28）：会写入家庭日历并提醒家人，因此也要开放家庭日历。
const SEND_PURCHASES: &str = "inventory_send_purchases";

/// 家庭日历的工具都以 `family_` 开头，另受访问范围控制（v3.2.27）。
pub fn is_family_tool(name: &str) -> bool {
    name.starts_with("family_")
}

/// 工具在当前设置下是否可用（读写权限 + 物品管理 / 阅读成长 / 家庭日历范围）。
fn tool_allowed(name: &str, access: Access, config: &LocalApiConfig) -> bool {
    access.allowed(config)
        && (!is_inventory_tool(name)
            || config.inventory_scope != crate::models::InventoryScope::None)
        && (!is_reading_tool(name) || config.reading_scope != crate::models::ReadingScope::None)
        && (!(is_family_tool(name) || name == SEND_PURCHASES)
            || config.family_scope != FamilyScope::None)
}

impl Access {
    pub fn allowed(self, config: &LocalApiConfig) -> bool {
        match self {
            Access::Read => true,
            Access::Write => config.allow_write,
            Access::Delete => config.allow_write && config.allow_delete,
        }
    }
}

struct ToolDef {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    access: Access,
    schema: fn() -> Value,
}

const TIME_HINT: &str =
    "本地时间 YYYY-MM-DDTHH:mm:ss（也接受带时区偏移的 ISO 8601，会换算成本地时间）";

fn id_schema(what: &str) -> Value {
    json!({
        "type": "object",
        "properties": { "id": { "type": "string", "description": what } },
        "required": ["id"],
        "additionalProperties": false
    })
}

fn task_fields() -> Map<String, Value> {
    json!({
        "description": { "type": "string", "description": "标题（待办内容），最多 500 字" },
        "stickyContent": { "type": "string", "description": "便签正文（Markdown），可写详细说明或勾选清单 - [ ]" },
        "reminderTime": { "type": ["string", "null"], "description": format!("提醒时间，{}；null 清除", TIME_HINT) },
        "dueAt": { "type": ["string", "null"], "description": format!("截止时间，{}；null 清除。修改截止时间不会自动移动提醒时间", TIME_HINT) },
        "reminderOffsets": { "type": ["array", "null"], "items": { "type": "integer", "minimum": 0 }, "description": "多次提醒：截止前多少分钟各提醒一次（需同时有截止时间），如 [1440, 60, 0]" },
        "tags": { "type": "array", "items": { "type": "string" }, "description": "标签（不带 #）；修改时为整体替换" },
        "project": { "type": "string", "description": "项目名，空字符串为不属于任何项目" },
        "priority": { "type": "integer", "minimum": 0, "maximum": 3, "description": "优先级：0 无、1 低、2 中、3 高（中、高视为“重要”）" },
        "urgent": { "type": "boolean", "description": "是否加急（四象限中的“紧急”）" },
        "isNote": { "type": "boolean", "description": "记事便签：true 为记事（不是待办，不进入待办、今天、四象限与日程，只在便签页），false 为待办；修改时可互相转换" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn recurring_fields() -> Map<String, Value> {
    json!({
        "description": { "type": "string", "description": "提醒内容" },
        "repeatMode": {
            "type": "string",
            "enum": ["INTERVAL_RANGE", "DAILY", "WORKDAY", "WEEKLY", "MONTHLY", "MONTHLY_LAST_DAY", "MONTHLY_LAST_WORKDAY", "YEARLY", "LUNAR_YEARLY", "EVERY_N_WEEKS", "EVERY_N_MONTHS", "CRON"],
            "description": "重复模式：INTERVAL_RANGE 时段内每隔 N 分钟；DAILY 每天；WORKDAY 中国法定工作日；WEEKLY 每周几；MONTHLY 每月几号；MONTHLY_LAST_DAY 每月最后一天；MONTHLY_LAST_WORKDAY 每月最后一个工作日；YEARLY 每年公历某月某日；LUNAR_YEARLY 每年农历某月某日；EVERY_N_WEEKS 每隔 N 周的周几；EVERY_N_MONTHS 每隔 N 个月的几号；CRON 5 段 Cron 表达式"
        },
        "scheduleTime": { "type": "string", "description": "触发时间 HH:mm（INTERVAL_RANGE、CRON 以外的模式必填）" },
        "scheduleWeekdays": { "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 7 }, "description": "周几（1 = 周一 … 7 = 周日）：WEEKLY、EVERY_N_WEEKS" },
        "scheduleDay": { "type": "integer", "minimum": 1, "maximum": 31, "description": "几号（MONTHLY、YEARLY、EVERY_N_MONTHS）或农历初几（LUNAR_YEARLY，1–30）" },
        "month": { "type": "integer", "minimum": 1, "maximum": 12, "description": "月份：YEARLY、LUNAR_YEARLY" },
        "interval": { "type": "integer", "minimum": 2, "description": "间隔：EVERY_N_WEEKS 为周数（2–52），EVERY_N_MONTHS 为月数（2–12）" },
        "anchor": { "type": "string", "description": "起点：EVERY_N_WEEKS 为起始周的周一 YYYY-MM-DD，EVERY_N_MONTHS 为起始月 YYYY-MM；省略时从本周 / 本月起" },
        "leap": { "type": "boolean", "description": "LUNAR_YEARLY：目标为农历闰月" },
        "includeLeap": { "type": "boolean", "description": "LUNAR_YEARLY：闰月也提醒" },
        "sinceYear": { "type": "integer", "description": "YEARLY、LUNAR_YEARLY：起始年份，用于显示“第 N 周年”" },
        "advanceDays": { "type": ["integer", "null"], "description": "提前几天再提醒一次（每月类、每隔几周 / 几个月、每年类）" },
        "advanceWorkday": { "type": ["boolean", "null"], "description": "提前提醒避开非工作日：提前的那天是法定节假日或周末时继续往前，挪到最近的工作日（需同时设置 advanceDays）" },
        "workdayOnly": { "type": "boolean", "description": "仅法定工作日生效：落在法定节假日和周末的那一次跳过，调休上班日照常提醒（WORKDAY、MONTHLY_LAST_WORKDAY 以外的模式）" },
        "todoOnTrigger": { "type": "boolean", "description": "到点生成便签待办：每次提醒时新建一条待办（标题为提醒描述，当天 17:30 截止，已过 17:30 则次日），一天最多一条（INTERVAL_RANGE 以外的模式）" },
        "intervalMinutes": { "type": "integer", "minimum": 1, "description": "INTERVAL_RANGE：间隔分钟数，默认 60" },
        "startTime": { "type": ["string", "null"], "description": "INTERVAL_RANGE：每天开始时间 HH:mm" },
        "endTime": { "type": ["string", "null"], "description": "INTERVAL_RANGE：每天结束时间 HH:mm" },
        "restPeriods": {
            "type": ["array", "null"],
            "maxItems": 6,
            "items": {
                "type": "object",
                "properties": {
                    "start": { "type": "string", "description": "开始 HH:mm（含）" },
                    "end": { "type": "string", "description": "结束 HH:mm（不含），早于开始表示跨午夜" }
                },
                "required": ["start", "end"],
                "additionalProperties": false
            },
            "description": "INTERVAL_RANGE：休息时段，落在其中的提醒跳过、结束时不补，其余仍按原间隔，如 [{\"start\":\"12:00\",\"end\":\"14:00\"}]；null 为清除"
        },
        "cronExpression": { "type": "string", "description": "CRON：5 段表达式“分 时 日 月 周”，如 0 9 * * 1-5" },
        "tags": { "type": "array", "items": { "type": "string" }, "description": "标签（不带 #）" },
        "endsOn": { "type": ["string", "null"], "description": "结束日期 YYYY-MM-DD（含当天），null 为不限" },
        "remainingCount": { "type": ["integer", "null"], "minimum": 0, "description": "还剩几次，null 为不限" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn object_schema(properties: Map<String, Value>, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false
    })
}

fn with(mut base: Map<String, Value>, extra: Value) -> Map<String, Value> {
    if let Value::Object(extra) = extra {
        base.extend(extra);
    }
    base
}

const REQUEST_ID: &str = "可选：客户端生成的唯一 ID。网络超时后用同一 ID 重试不会重复创建";
const EXPECTED: &str =
    "建议传入：读取时的 updatedAt。与当前值不一致时返回冲突，避免覆盖用户刚做的修改";

fn tool_defs() -> Vec<ToolDef> {
    vec![
        ToolDef {
            name: "list_tasks",
            title: "查询待办",
            description: "按状态、关键词、标签、项目、优先级、加急、时间范围查询待办，返回精简字段与总数（不含便签正文，需要时用 get_task）。默认只列待办，记事便签用 kind 查询。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "status": { "type": "string", "enum": ["active", "completed", "all"], "description": "active 未完成（默认）、completed 已完成、all 全部" },
                        "kind": { "type": "string", "enum": ["todo", "note", "all"], "description": "todo 只看待办（默认）、note 只看记事便签、all 两者都看" },
                        "query": { "type": "string", "description": "关键词：多个词为“且”；#标签、@项目 为前缀匹配；其他词匹配标题、标签、项目、正文" },
                        "tags": { "type": "array", "items": { "type": "string" }, "description": "必须全部带有的标签" },
                        "project": { "type": "string", "description": "项目名（完全一致）" },
                        "minPriority": { "type": "integer", "minimum": 0, "maximum": 3, "description": "最低优先级" },
                        "urgent": { "type": "boolean", "description": "只看加急 / 只看不加急" },
                        "dueFrom": { "type": "string", "description": format!("时间（截止时间优先，其次提醒时间）不早于，{}", TIME_HINT) },
                        "dueTo": { "type": "string", "description": format!("时间不晚于，{}", TIME_HINT) },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回条数，默认 50" },
                        "offset": { "type": "integer", "minimum": 0, "description": "跳过条数，用于翻页" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &[],
                )
            },
        },
        ToolDef {
            name: "get_task",
            title: "查看待办",
            description: "查看一个待办的完整信息，包括便签正文（Markdown）、多次提醒与 updatedAt。",
            access: Access::Read,
            schema: || id_schema("待办 ID"),
        },
        ToolDef {
            name: "list_recurring",
            title: "查询循环提醒",
            description: "列出循环提醒，含可读的规则说明（如“每周一、三 09:00 · 仅工作日”）、下次触发时间、下一次提前提醒（nextAdvanceAlert）与临时提醒（tempTrigger）。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "query": { "type": "string", "description": "关键词（同 list_tasks）" },
                        "includePaused": { "type": "boolean", "description": "是否包含已暂停的，默认 true" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &[],
                )
            },
        },
        ToolDef {
            name: "get_recurring",
            title: "查看循环提醒",
            description: "查看一条循环提醒的完整规则。",
            access: Access::Read,
            schema: || id_schema("循环提醒 ID"),
        },
        ToolDef {
            name: "get_agenda",
            title: "查看日程",
            description: "查看指定日期起若干天的日程：逾期未完成的待办、时间落在范围内的待办、循环提醒的预计提醒时间（kind：regular 常规触发、advance 提前提醒及它提前的那一次 occurrence、temp 临时提醒）。记事便签不列入。开放了家庭日历时另有 family 数组：家庭里与我有关、还没完成的日程与待办（含逾期的），其中的 id 只能用于 family_ 工具，不能用于 complete_task 等。适合回答“今天 / 这周要做什么”。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "date": { "type": "string", "description": "起始日期 YYYY-MM-DD，默认今天" },
                        "days": { "type": "integer", "minimum": 1, "maximum": 14, "description": "天数，默认 1" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &[],
                )
            },
        },
        ToolDef {
            name: "list_labels",
            title: "查看标签与项目",
            description: "列出全部标签与项目，以及各自的未完成待办数量（循环提醒、记事便签另计）。新建待办前可先查看，沿用已有的标签和项目名。",
            access: Access::Read,
            schema: || object_schema(Map::new(), &[]),
        },
        ToolDef {
            name: "create_task",
            title: "新建待办",
            description: "新建一个待办（isNote 为 true 时新建记事便签）。设置提醒时间后会按时弹出提醒。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(task_fields(), json!({ "requestId": { "type": "string", "description": REQUEST_ID } })),
                    &["description"],
                )
            },
        },
        ToolDef {
            name: "update_task",
            title: "修改待办",
            description: "修改待办：只改传入的字段，省略的保持不变，传 null 清除。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        task_fields(),
                        json!({
                            "id": { "type": "string", "description": "待办 ID" },
                            "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                        }),
                    ),
                    &["id"],
                )
            },
        },
        ToolDef {
            name: "complete_task",
            title: "完成待办",
            description: "把待办标记为已完成（与界面勾选相同：撤下提醒弹窗、收起便签）。",
            access: Access::Write,
            schema: || id_schema("待办 ID"),
        },
        ToolDef {
            name: "reopen_task",
            title: "取消完成",
            description: "把已完成的待办改回未完成。",
            access: Access::Write,
            schema: || id_schema("待办 ID"),
        },
        ToolDef {
            name: "restore_task",
            title: "从回收站恢复待办",
            description: "恢复已删除（在回收站中）的待办。",
            access: Access::Write,
            schema: || id_schema("待办 ID"),
        },
        ToolDef {
            name: "create_recurring",
            title: "新建循环提醒",
            description: "新建循环提醒（每天、每周、每月、每年、农历、法定工作日、Cron 等）。参数无效时返回原因，可据此修正后重试。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(recurring_fields(), json!({ "requestId": { "type": "string", "description": REQUEST_ID } })),
                    &["description", "repeatMode"],
                )
            },
        },
        ToolDef {
            name: "update_recurring",
            title: "修改循环提醒",
            description: "修改循环提醒：只改传入的字段（含重复规则），改规则后重新计算下次触发。暂停与继续请用 pause_recurring / resume_recurring。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        recurring_fields(),
                        json!({
                            "id": { "type": "string", "description": "循环提醒 ID" },
                            "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                        }),
                    ),
                    &["id"],
                )
            },
        },
        ToolDef {
            name: "pause_recurring",
            title: "暂停循环提醒",
            description: "暂停一条循环提醒。",
            access: Access::Write,
            schema: || id_schema("循环提醒 ID"),
        },
        ToolDef {
            name: "resume_recurring",
            title: "继续循环提醒",
            description: "继续已暂停的循环提醒，从现在起重新计算下次触发。",
            access: Access::Write,
            schema: || id_schema("循环提醒 ID"),
        },
        ToolDef {
            name: "delete_task",
            title: "删除待办",
            description: "删除待办（移到回收站，保留期内可用 restore_task 恢复）。删除前请先向用户确认。",
            access: Access::Delete,
            schema: || id_schema("待办 ID"),
        },
        ToolDef {
            name: "delete_recurring",
            title: "删除循环提醒",
            description: "删除循环提醒（移到回收站）。删除前请先向用户确认。",
            access: Access::Delete,
            schema: || id_schema("循环提醒 ID"),
        },
        // ---- 物品管理（v3.2.10，受“物品管理”访问范围控制） ----
        ToolDef {
            name: "inventory_list_spaces",
            title: "物品管理：空间",
            description: "列出可访问的收纳空间（个人空间与家庭）：ID、名称、成员数、物品数。其他收纳工具的 spaceId 从这里取。",
            access: Access::Read,
            schema: || object_schema(Map::new(), &[]),
        },
        ToolDef {
            name: "inventory_find",
            title: "物品管理：找东西",
            description: "按名称、分类、标签、备注、借给谁以及位置名查找物品，返回每件物品的完整位置（如“主卧 › 衣柜 › 第二层”）。多个词为“且”；#词 只匹配标签。默认查全部可访问的空间，不含已用完 / 已处理的物品。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "query": { "type": "string", "description": "要找的东西，如“护照”“充电器 书房”“#证件”" },
                        "spaceId": { "type": "string", "description": "只在这个空间里找（省略为全部可访问的空间）" },
                        "includeInactive": { "type": "boolean", "description": "也包括已用完、已处理的物品，默认 false" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "最多返回几条，默认 20" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["query"],
                )
            },
        },
        ToolDef {
            name: "inventory_get_item",
            title: "物品管理：物品详情",
            description: "查看一件物品的全部信息与最近的位置 / 修改记录（谁在什么时候移动或修改过）。photos 列出照片序号与尺寸（不含图片内容）。",
            access: Access::Read,
            schema: || inventory_item_ref_schema(),
        },
        ToolDef {
            name: "inventory_list_locations",
            title: "物品管理：位置",
            description: "列出某个空间的位置（房间、家具、收纳容器、区域）及完整路径和物品数，用于选择存放位置。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "parentId": { "type": "string", "description": "只列出这个位置下一层（省略为全部）" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId"],
                )
            },
        },
        ToolDef {
            name: "inventory_reminders",
            title: "物品管理：需关注",
            description: "列出需关注的物品：已过期或 N 天内到期、保修将到期、库存不足、借出未还（与物品管理的“提醒”页一致）。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "只看这个空间（省略为全部可访问的空间）" },
                        "days": { "type": "integer", "minimum": 0, "maximum": 90, "description": "多少天内到期算“即将到期”，默认 30" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &[],
                )
            },
        },
        ToolDef {
            name: "inventory_list_purchases",
            title: "物品管理：采购清单",
            description: "查看采购清单：待购买（默认，含已买到、待入库的）或已入库的采购项，含数量、渠道、希望日期、谁去买、预计 / 实付金额，补货项会给出对应物品与现有数量；inFamilyTodo 表示已发到家庭待办，boughtBy / boughtAt 为家人勾完成的记录；summary 给出待购买数、已买到待入库数、预计合计与本月已花。库存不足的物品（设置了库存提醒）会被自动加入。",
            access: Access::Read,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "只看这个空间（省略为全部可访问的空间）" },
                        "status": { "type": "string", "enum": ["pending", "received", "all"], "description": "pending 待购买（默认）、received 已入库（近 400 天）、all 全部" },
                        "query": { "type": "string", "description": "按名称、渠道、备注筛选" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回几条，默认 50" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &[],
                )
            },
        },
        ToolDef {
            name: "inventory_create_item",
            title: "物品管理：新增物品",
            description: "在某个空间新增一件物品。位置用 locationPath（如“储藏室/工具箱”）或 locationId；位置不存在时不会自动新建，请先用 inventory_create_location。可用 photos 同时附上照片（本机图片路径或 base64）。家庭空间里的改动家人都能看到，动态里会标注“经本地 AI”。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        inventory_tools::item_field_schema(),
                        json!({
                            "spaceId": { "type": "string", "description": "空间 ID" },
                            "requestId": { "type": "string", "description": REQUEST_ID },
                            "photos": photos_schema()
                        }),
                    ),
                    &["spaceId", "name"],
                )
            },
        },
        ToolDef {
            name: "inventory_update_item",
            title: "物品管理：修改物品",
            description: "修改一件物品：只改传了的字段（数量、状态、借出、到期、备注、分类、归属、位置等）；可清除的字段传 null。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        inventory_tools::item_field_schema(),
                        json!({
                            "spaceId": { "type": "string", "description": "空间 ID" },
                            "id": { "type": "string", "description": "物品 ID" },
                            "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                        }),
                    ),
                    &["spaceId", "id"],
                )
            },
        },
        ToolDef {
            name: "inventory_move_items",
            title: "物品管理：移动物品",
            description: "把同一空间里的一件或多件物品（最多 50 件）移到另一个位置，或放到“未放置”。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "ids": { "type": "array", "items": { "type": "string" }, "description": "物品 ID 列表" },
                        "locationId": { "type": "string", "description": "目标位置 ID" },
                        "locationPath": { "type": "string", "description": "目标位置路径，如“主卧/衣柜”" },
                        "unplaced": { "type": "boolean", "description": "true 表示移到“未放置”" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "ids"],
                )
            },
        },
        ToolDef {
            name: "inventory_create_location",
            title: "物品管理：新建位置",
            description: "在某个空间新建位置（房间、家具、收纳容器或区域），最多 6 层。省略 kind 时按上级推断：顶层为房间。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "name": { "type": "string", "description": "位置名称，如“工具箱”" },
                        "kind": { "type": "string", "enum": ["room", "furniture", "container", "area"], "description": "类型：room 房间、furniture 家具、container 收纳容器、area 区域" },
                        "parentId": { "type": "string", "description": "上级位置 ID（省略为顶层）" },
                        "parentPath": { "type": "string", "description": "上级位置路径，如“储藏室”" },
                        "note": { "type": "string", "description": "备注" },
                        "requestId": { "type": "string", "description": REQUEST_ID }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "name"],
                )
            },
        },
        ToolDef {
            name: "inventory_add_photos",
            title: "物品管理：添加照片",
            description: "给一件物品添加照片（每件最多 6 张）。图片用本机文件路径（推荐，如 C:\\Users\\me\\Pictures\\a.jpg）或 base64；支持 JPEG、PNG、WebP、GIF、BMP，会自动摆正方向、压缩到长边 1280 像素并生成缩略图。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "id": { "type": "string", "description": "物品 ID" },
                        "photos": photos_schema(),
                        "cover": { "type": "boolean", "description": "true 时把新照片放在最前面（作为封面），默认加在后面" },
                        "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "id", "photos"],
                )
            },
        },
        ToolDef {
            name: "inventory_remove_photos",
            title: "物品管理：删除照片",
            description: "删除物品的部分或全部照片。序号见 inventory_get_item 返回的 photos（从 1 开始）。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "id": { "type": "string", "description": "物品 ID" },
                        "indexes": { "type": "array", "items": { "type": "integer", "minimum": 1 }, "description": "要删除的照片序号" },
                        "all": { "type": "boolean", "description": "true 时删除全部照片" },
                        "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "id"],
                )
            },
        },
        ToolDef {
            name: "inventory_add_purchase",
            title: "物品管理：加入采购",
            description: "把要买的东西加入某个空间的采购清单。给已有物品补货时传 itemId（单位、分类、预计单价按物品填好）；只给 name 且与已有物品同名时自动关联为补货（linkExisting: false 可关闭）。这件物品已在清单里时不重复添加。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        inventory_tools::purchase_field_schema(),
                        json!({
                            "spaceId": { "type": "string", "description": "空间 ID" },
                            "itemId": { "type": "string", "description": "补货：要补的物品 ID（来自 inventory_find / inventory_reminders）" },
                            "linkExisting": { "type": "boolean", "description": "名称与已有物品相同时自动关联补货，默认 true" },
                            "requestId": { "type": "string", "description": REQUEST_ID }
                        }),
                    ),
                    &["spaceId"],
                )
            },
        },
        ToolDef {
            name: "inventory_update_purchase",
            title: "物品管理：修改采购",
            description: "修改一个采购项，只改传了的字段；可清除的字段传 null。已入库的只能改 paidAmount（实付合计）、purchaseDate、channel、note。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        inventory_tools::purchase_field_schema(),
                        json!({
                            "spaceId": { "type": "string", "description": "空间 ID" },
                            "id": { "type": "string", "description": "采购项 ID" },
                            "itemId": { "type": ["string", "null"], "description": "改为给这件物品补货；null 取消关联" },
                            "paidAmount": { "type": ["number", "null"], "description": "实付合计（元，只对已入库的有效）" },
                            "purchaseDate": { "type": "string", "description": "购买日期 YYYY-MM-DD（只对已入库的有效）" },
                            "expectedUpdatedAt": { "type": "string", "description": EXPECTED }
                        }),
                    ),
                    &["spaceId", "id"],
                )
            },
        },
        ToolDef {
            name: SEND_PURCHASES,
            title: "物品管理：采购发到家庭待办",
            description: "把待购买的采购项合成一条家庭待办，全家都能看到，有日期时会提醒到家人，发送前请先向用户确认。省略 ids 时发送全部还没发过的；已买到、已在家庭待办里的自动跳过。家人勾完成后，这些采购项变为“已买到，待入库”。只能用于家庭空间，并且需要用户同时开放家庭日历。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "家庭空间 ID" },
                        "ids": { "type": "array", "items": { "type": "string" }, "description": "采购项 ID 列表（最多 50 个），省略为全部还没发过的" },
                        "date": { "type": ["string", "null"], "description": "哪天去买 YYYY-MM-DD；省略为没有日期、不提醒" },
                        "time": { "type": ["string", "null"], "description": "几点 HH:mm（须同时给 date）；省略为不限时间" },
                        "assignees": { "type": "array", "items": { "type": "string" }, "description": "谁去买：me（我）或家庭成员的 ID / 账号 / 昵称；省略为谁都可以" },
                        "requestId": { "type": "string", "description": REQUEST_ID }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId"],
                )
            },
        },
        ToolDef {
            name: "inventory_receive_purchases",
            title: "物品管理：采购入库",
            description: "把买到的采购项入库（一次最多 200 项）：补货的数量加到原物品上并更新购买日期与单价，其余新建物品。每项可给实际数量、实付合计、保质期与放到哪里（省略为默认：补货放原处，新物品放计划位置）。返回的 unplaced 是还没有位置的物品，可问用户后用 inventory_move_items 放好。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "purchaseDate": { "type": "string", "description": "购买日期 YYYY-MM-DD，省略为今天" },
                        "ids": { "type": "array", "items": { "type": "string" }, "description": "按计划数量入库的采购项 ID（与 entries 二选一）" },
                        "entries": {
                            "type": "array",
                            "description": "逐项入库",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "id": { "type": "string", "description": "采购项 ID" },
                                    "quantity": { "type": "number", "exclusiveMinimum": 0, "description": "实际买到的数量，省略为计划数量" },
                                    "paidAmount": { "type": "number", "minimum": 0, "description": "这一项的实付合计（元）" },
                                    "expireDate": { "type": "string", "description": "保质期 / 有效期 YYYY-MM-DD" },
                                    "locationId": { "type": "string", "description": "放到的位置 ID" },
                                    "locationPath": { "type": "string", "description": "放到的位置路径，如“厨房 › 冰箱”" },
                                    "unplaced": { "type": "boolean", "description": "true 表示先放“未放置”" }
                                },
                                "required": ["id"]
                            }
                        }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId"],
                )
            },
        },
        ToolDef {
            name: "inventory_delete_items",
            title: "物品管理：删除物品",
            description: "删除物品（移到回收站，30 天内可在物品管理里恢复）。删除前请先向用户确认。",
            access: Access::Delete,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "ids": { "type": "array", "items": { "type": "string" }, "description": "物品 ID 列表（最多 50 件）" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "ids"],
                )
            },
        },
        ToolDef {
            name: "inventory_delete_purchases",
            title: "物品管理：删除采购",
            description: "从采购清单删除采购项（不进回收站；已入库的物品不受影响）。删除前请先向用户确认。",
            access: Access::Delete,
            schema: || {
                object_schema(
                    json!({
                        "spaceId": { "type": "string", "description": "空间 ID" },
                        "ids": { "type": "array", "items": { "type": "string" }, "description": "采购项 ID 列表（最多 50 个）" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["spaceId", "ids"],
                )
            },
        },
        // ---- 阅读成长（v3.2.15，受“阅读成长”访问范围控制） ----
        ToolDef {
            name: "reading_list_readers",
            title: "阅读成长：读者",
            description: "列出可访问的读者（我、孩子等代管读者）：ID、名称、今天读了多少分钟、连续阅读天数。其他阅读工具的 readerId 从这里取（省略时为“我”，也可直接写读者名称）。",
            access: Access::Read,
            schema: || object_schema(Map::new(), &[]),
        },
        ToolDef {
            name: "reading_overview",
            title: "阅读成长：概况",
            description: "某位读者的阅读概况：今天 / 本周 / 本月的分钟与天数、连续天数、在读的书（读到第几页）、进行中的计划与进度（落后几天、落后几本或超前几天）、最近 10 条记录。回答“这周读书达标了吗”时先用它。",
            access: Access::Read,
            schema: || object_schema(reader_field(), &[]),
        },
        ToolDef {
            name: "reading_list_books",
            title: "阅读成长：书架",
            description: "列出书架上的书：分类、状态（想读 / 在读 / 读完 / 放弃）、页数与读到第几页、开始 / 读完日期、评分、短评。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        reader_field(),
                        json!({
                            "status": { "type": "string", "description": "只看这个状态：想读 / 在读 / 读完 / 放弃（或 want / reading / finished / abandoned）" },
                            "query": { "type": "string", "description": "按书名或作者筛选" },
                            "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回几本，默认 50" }
                        }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_list_logs",
            title: "阅读成长：阅读记录",
            description: "列出某段日期的阅读记录（默认最近 30 天），附合计分钟与天数；可只看某本书。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), book_ref_fields()),
                        json!({
                            "from": { "type": "string", "description": "开始日期 YYYY-MM-DD（默认 to 往前 30 天）" },
                            "to": { "type": "string", "description": "结束日期 YYYY-MM-DD（默认今天）" },
                            "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "最多返回几条，默认 50（合计仍按全部记录算）" }
                        }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_list_plans",
            title: "阅读成长：计划",
            description: "列出读书计划与进度（与阅读成长界面同一算法：只按已过去的天数比较，今天还没读不算落后）。默认只列进行中和未开始的。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        reader_field(),
                        json!({ "includeEnded": { "type": "boolean", "description": "也列出已结束的计划，默认 false" } }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_stats",
            title: "阅读成长：年度统计",
            description: "某一年每月的阅读分钟与天数、全年合计，以及当年读完的书。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        reader_field(),
                        json!({ "year": { "type": "integer", "description": "年份，默认今年" } }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_add_log",
            title: "阅读成长：记一次阅读",
            description: "记录一次阅读（如“今天读了 30 分钟《小王子》读到 80 页”）。书用 bookTitle 或 bookId，不写为自由阅读；书不在书架上时会报错并列出相近的书，请先用 reading_add_book 加入书架。最多补记 30 天内的。共同管理人能在动态里看到“经本地 AI”。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), book_ref_fields()),
                        json!({
                            "minutes": { "type": "integer", "minimum": 1, "maximum": 600, "description": "阅读分钟数" },
                            "readOn": { "type": "string", "description": "阅读日期 YYYY-MM-DD，默认今天" },
                            "pageTo": { "type": "integer", "minimum": 1, "description": "读到第几页" },
                            "note": { "type": "string", "description": "感想（最多 500 字）" },
                            "together": { "type": "boolean", "description": "亲子共读" },
                            "finishBook": { "type": "boolean", "description": "同时把这本书标记为读完" },
                            "requestId": { "type": "string", "description": REQUEST_ID }
                        }),
                    ),
                    &["minutes"],
                )
            },
        },
        ToolDef {
            name: "reading_update_log",
            title: "阅读成长：修改阅读记录",
            description: "修改一条阅读记录，只改传了的字段（pageTo 传 null 清除；bookId 传 null 改为自由阅读）。只有记录人或读者的所有人能改。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), book_ref_fields()),
                        json!({
                            "logId": { "type": "string", "description": "记录 ID（见 reading_list_logs）" },
                            "minutes": { "type": "integer", "minimum": 1, "maximum": 600 },
                            "readOn": { "type": "string", "description": "YYYY-MM-DD" },
                            "pageTo": { "type": ["integer", "null"] },
                            "note": { "type": "string" },
                            "together": { "type": "boolean" }
                        }),
                    ),
                    &["logId"],
                )
            },
        },
        ToolDef {
            name: "reading_delete_log",
            title: "阅读成长：删除阅读记录",
            description: "删除一条记错的阅读记录（直接删除，不能恢复）。删除前请先向用户确认。只有记录人或读者的所有人能删。",
            access: Access::Delete,
            schema: || {
                object_schema(
                    with(
                        reader_field(),
                        json!({ "logId": { "type": "string", "description": "记录 ID（见 reading_list_logs）" } }),
                    ),
                    &["logId"],
                )
            },
        },
        ToolDef {
            name: "reading_add_book",
            title: "阅读成长：加入书架",
            description: "把一本书加入读者的书架。书架上已有同名的书时会提示，不重复添加。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), book_fields()),
                        json!({
                            "title": { "type": "string", "description": "书名（最多 60 字）" },
                            "requestId": { "type": "string", "description": REQUEST_ID }
                        }),
                    ),
                    &["title"],
                )
            },
        },
        ToolDef {
            name: "reading_update_book",
            title: "阅读成长：修改书",
            description: "修改书的信息，只改传了的字段。改成“读完”且没给 finishedOn 时为今天；totalPages、rating、startedOn、finishedOn 传 null 清除。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(with(reader_field(), book_ref_fields()), book_fields()),
                        json!({ "title": { "type": "string", "description": "新书名" } }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_create_plan",
            title: "阅读成长：新建计划",
            description: "新建读书计划。period 为 week（本周一到周日）/ month（本月）/ custom（自定义，默认 30 天）；省略日期时按周期取当前这一期。名称省略时自动生成（如“12 月阅读计划”）。目标可设每日分钟、每周天数与书单。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), plan_fields()),
                        json!({ "requestId": { "type": "string", "description": REQUEST_ID } }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "reading_update_plan",
            title: "阅读成长：修改计划",
            description: "修改读书计划，只改传了的字段；dailyMinutes、weeklyDays 传 null 清除；bookIds / bookTitles 为整体替换书单。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(reader_field(), plan_fields()),
                        json!({ "planId": { "type": "string", "description": "计划 ID（见 reading_list_plans）" } }),
                    ),
                    &["planId"],
                )
            },
        },
        ToolDef {
            name: "family_list_families",
            title: "家庭日历：查看家庭",
            description: "列出我所在的家庭与家人：名称、有没有账号（没有账号的收不到提醒）、哪个是我。",
            access: Access::Read,
            schema: || object_schema(Map::new(), &[]),
        },
        ToolDef {
            name: "family_get_agenda",
            title: "家庭日历：查看安排",
            description: "查看一段日期内全家的日程与待办（重复的已展开成每一次），另外返回之前逾期没完成的待办 overdueTodos 与没有日期的待办 undatedTodos。每项的 occurrence 是“哪一次”，修改、完成或删除重复内容的某一次时要用；mine 表示会提醒到我；missed 表示重复的待办那次没做、已经到了下一次。适合回答“这周家里有什么安排”“小明周末有什么课”。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        family_field(),
                        json!({
                            "startDate": { "type": "string", "description": "起始日期 YYYY-MM-DD，默认今天" },
                            "days": { "type": "integer", "minimum": 1, "maximum": 92, "description": "天数，默认 7" },
                            "person": { "type": "string", "description": "只看选了这位家人的（名称或 ID，“我”为自己）；没有选人的全家内容不包含在内" },
                            "kind": family_kind_schema(),
                            "done": { "type": "boolean", "description": "true 只看已完成的待办；false 不含已完成的；省略为全部" }
                        }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "family_find",
            title: "家庭日历：查找",
            description: "按标题、地点、备注查找家庭日程与待办，返回完整字段（备注、noteRev、重复规则、提醒、会提醒谁）与下一次 next。修改、删除前用它定位；不写 query 时列出全部。",
            access: Access::Read,
            schema: || {
                object_schema(
                    with(
                        family_field(),
                        json!({
                            "query": { "type": "string", "description": "关键词，空格分开的都要匹配" },
                            "kind": family_kind_schema(),
                            "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "最多返回几条，默认 20" }
                        }),
                    ),
                    &[],
                )
            },
        },
        ToolDef {
            name: "family_create_entry",
            title: "家庭日历：新增日程或待办",
            description: "在家庭日历里新增日程（event，必须有日期）或待办（todo，日期可省略）。全家都能看到，到点会提醒 people 里有账号的人，没选人或选的人都没有账号时提醒全家；返回的 reminds 是会提醒到的人，请告诉用户。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        with(family_field(), family_entry_fields()),
                        json!({
                            "title": { "type": "string", "description": "标题（最多 60 字）" },
                            "note": { "type": "string", "description": "备注（Markdown）" },
                            "requestId": { "type": "string", "description": REQUEST_ID }
                        }),
                    ),
                    &["kind", "title"],
                )
            },
        },
        ToolDef {
            name: "family_update_entry",
            title: "家庭日历：修改日程或待办",
            description: "修改一条家庭日程或待办，只改传了的字段，传 null 清除。重复的内容必须先问清用户再用 scope 指明：one 只改某一次（要带 occurrence，改完成为一条单独的内容）、all 改全部（此时 startDate 是第一次的日期）。改备注要带 family_find 返回的 noteRev。全家都能看到改动。",
            access: Access::Write,
            schema: || {
                object_schema(
                    with(
                        family_entry_fields().as_object().cloned().unwrap_or_default(),
                        json!({
                            "id": { "type": "string", "description": "内容 ID（见 family_find、family_get_agenda）" },
                            "scope": { "type": "string", "enum": ["one", "all"], "description": "重复的内容必填" },
                            "occurrence": { "type": "string", "description": "scope 为 one 时必填：哪一次，YYYY-MM-DD" },
                            "title": { "type": "string", "description": "标题（最多 60 字）" },
                            "note": { "type": "string", "description": "备注（Markdown），整体替换" },
                            "noteRev": { "type": "integer", "description": "改备注时必填：读取到的 noteRev" }
                        }),
                    ),
                    &["id"],
                )
            },
        },
        ToolDef {
            name: "family_complete_todo",
            title: "家庭日历：完成待办",
            description: "把家庭待办标为完成（done 为 false 时取消完成）。重复的待办要带 occurrence。完成后全家都不再提醒。",
            access: Access::Write,
            schema: || {
                object_schema(
                    json!({
                        "id": { "type": "string", "description": "内容 ID（见 family_get_agenda）" },
                        "occurrence": { "type": "string", "description": "重复的待办必填：哪一次，YYYY-MM-DD" },
                        "done": { "type": "boolean", "description": "默认 true" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["id"],
                )
            },
        },
        ToolDef {
            name: "family_delete_entry",
            title: "家庭日历：删除日程或待办",
            description: "删除一条家庭日程或待办，全家都会看不到，删除前先向用户确认。重复的内容必须用 scope 指明：one 只删某一次、after 删某一次及以后（这两种要带 occurrence）、all 全部删除。",
            access: Access::Delete,
            schema: || {
                object_schema(
                    json!({
                        "id": { "type": "string", "description": "内容 ID（见 family_find、family_get_agenda）" },
                        "scope": { "type": "string", "enum": ["one", "after", "all"], "description": "重复的内容必填" },
                        "occurrence": { "type": "string", "description": "scope 为 one / after 时必填：哪一次，YYYY-MM-DD" }
                    })
                    .as_object()
                    .cloned()
                    .unwrap_or_default(),
                    &["id"],
                )
            },
        },
    ]
}

fn family_field() -> Map<String, Value> {
    json!({
        "family": { "type": "string", "description": "家庭名称或 ID（见 family_list_families）。查询时省略为全部家庭；新增时只有一个家庭可以省略" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn family_kind_schema() -> Value {
    json!({ "type": "string", "enum": ["event", "todo"], "description": "event 日程（有起止时间），todo 待办（要有人去做、可以勾掉）" })
}

fn family_entry_fields() -> Value {
    json!({
        "kind": family_kind_schema(),
        "startDate": { "type": ["string", "null"], "description": "日期 YYYY-MM-DD；待办为截止日期，null 为没有日期" },
        "startTime": { "type": ["string", "null"], "description": "时间 HH:mm，null 或省略为全天；待办为截止时间" },
        "endDate": { "type": ["string", "null"], "description": "跨天日程的最后一天（含）" },
        "endTime": { "type": ["string", "null"], "description": "日程的结束时间 HH:mm" },
        "location": { "type": "string", "description": "地点（只用于日程）" },
        "people": { "type": "array", "items": { "type": "string" }, "description": "相关的人（家人名称或 ID，“我”为自己），空数组为全家；修改时为整体替换。没有这个家人时会报错，不会自动添加" },
        "repeat": {
            "type": ["object", "null"],
            "description": "重复规则，从 startDate 起算；null 为不重复",
            "properties": {
                "freq": { "type": "string", "enum": ["daily", "weekly", "monthly", "yearly", "lunarYearly"], "description": "每天 / 每周 / 每月 / 每年 / 每年农历" },
                "interval": { "type": "integer", "minimum": 1, "maximum": 12, "description": "每隔几周 / 几个月，默认 1" },
                "weekdays": { "type": "array", "items": { "type": "integer", "minimum": 1, "maximum": 7 }, "description": "每周的周几，1 为周一" },
                "until": { "type": ["string", "null"], "description": "最后一天 YYYY-MM-DD" }
            },
            "required": ["freq"]
        },
        "reminders": { "type": "array", "items": { "type": "integer" }, "maxItems": 3, "description": "提前多少分钟提醒；全天的相对当天 0 点，负数为当天几点（-540 是当天 9:00）。空数组为不提醒；省略时用默认（日程提前 30 分钟、待办准时、全天当天 9:00）" }
    })
}

fn reader_field() -> Map<String, Value> {
    json!({
        "readerId": { "type": "string", "description": "读者 ID 或名称（见 reading_list_readers），省略为“我”" }
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn book_ref_fields() -> Value {
    json!({
        "bookId": { "type": ["string", "null"], "description": "书 ID（见 reading_list_books）" },
        "bookTitle": { "type": "string", "description": "按书名找书（忽略书名号）；有多本匹配时会报错并列出候选" }
    })
}

fn book_fields() -> Value {
    json!({
        "author": { "type": "string", "description": "作者" },
        "totalPages": { "type": ["integer", "null"], "minimum": 1, "description": "总页数" },
        "category": { "type": "string", "description": "分类：绘本、童书、文学、科普、历史、社科、成长、外语、教辅、其他" },
        "status": { "type": "string", "description": "状态：想读（默认）/ 在读 / 读完 / 放弃" },
        "startedOn": { "type": ["string", "null"], "description": "开始日期 YYYY-MM-DD" },
        "finishedOn": { "type": ["string", "null"], "description": "读完日期 YYYY-MM-DD" },
        "rating": { "type": ["integer", "null"], "minimum": 1, "maximum": 5, "description": "评分 1–5" },
        "review": { "type": "string", "description": "短评（最多 500 字）" }
    })
}

fn plan_fields() -> Value {
    json!({
        "title": { "type": "string", "description": "计划名称（最多 40 字）" },
        "period": { "type": "string", "enum": ["week", "month", "custom"], "description": "周期，默认 week" },
        "startDate": { "type": "string", "description": "开始日期 YYYY-MM-DD" },
        "endDate": { "type": "string", "description": "结束日期 YYYY-MM-DD（最长 366 天）" },
        "dailyMinutes": { "type": ["integer", "null"], "minimum": 1, "maximum": 600, "description": "每日阅读分钟目标" },
        "weeklyDays": { "type": ["integer", "null"], "minimum": 1, "maximum": 7, "description": "每周至少读几天" },
        "bookIds": { "type": "array", "items": { "type": "string" }, "description": "书单（书 ID）" },
        "bookTitles": { "type": "array", "items": { "type": "string" }, "description": "书单（书名，须已在书架上）" },
        "note": { "type": "string", "description": "备注" }
    })
}

/// 照片参数（v3.2.12）：本机图片路径、data 地址，或 { path } / { data } 对象。
fn photos_schema() -> Value {
    json!({
        "type": "array",
        "maxItems": 6,
        "description": "照片列表。每项是本机图片的完整路径（推荐），或 data:image/...;base64,... 地址，或 { \"path\": ... } / { \"data\": base64 }",
        "items": {
            "anyOf": [
                { "type": "string" },
                {
                    "type": "object",
                    "properties": {
                        "path": { "type": "string", "description": "本机图片文件路径" },
                        "data": { "type": "string", "description": "图片的 base64（可带 data: 前缀）" }
                    }
                }
            ]
        }
    })
}

fn inventory_item_ref_schema() -> Value {
    object_schema(
        json!({
            "spaceId": { "type": "string", "description": "空间 ID" },
            "id": { "type": "string", "description": "物品 ID" }
        })
        .as_object()
        .cloned()
        .unwrap_or_default(),
        &["spaceId", "id"],
    )
}

/// 工具的访问级别；不存在的工具为 None。
pub fn access_of(name: &str) -> Option<Access> {
    tool_defs()
        .into_iter()
        .find(|def| def.name == name)
        .map(|def| def.access)
}

/// MCP `tools/list`：只列出当前权限允许的工具。
pub fn definitions(config: &LocalApiConfig) -> Vec<Value> {
    tool_defs()
        .into_iter()
        .filter(|def| tool_allowed(def.name, def.access, config))
        .map(|def| {
            json!({
                "name": def.name,
                "title": def.title,
                "description": def.description,
                "inputSchema": (def.schema)(),
                "annotations": {
                    "title": def.title,
                    "readOnlyHint": def.access == Access::Read,
                    "destructiveHint": def.access == Access::Delete,
                    "idempotentHint": def.access != Access::Write,
                    "openWorldHint": false
                }
            })
        })
        .collect()
}

const IDEMPOTENCY_TTL: Duration = Duration::from_secs(10 * 60);
const IDEMPOTENCY_MAX: usize = 1000;

/// 执行工具调用：权限检查、参数解析、防重复创建，写入成功后通知界面刷新。
#[derive(Clone)]
pub struct Dispatcher {
    backend: Arc<dyn Backend>,
    created: Arc<Mutex<HashMap<String, (Instant, Value)>>>,
}

impl Dispatcher {
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            created: Arc::default(),
        }
    }

    pub fn call(&self, config: &LocalApiConfig, name: &str, args: Value) -> ToolResult<Value> {
        let access = access_of(name)
            .ok_or_else(|| ToolError::NotFound(format!("没有这个工具：{}", name)))?;
        if is_inventory_tool(name) && config.inventory_scope == crate::models::InventoryScope::None
        {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了物品管理的访问".to_string(),
            ));
        }
        if is_reading_tool(name) && config.reading_scope == crate::models::ReadingScope::None {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了阅读成长的访问".to_string(),
            ));
        }
        if (is_family_tool(name) || name == SEND_PURCHASES)
            && config.family_scope == FamilyScope::None
        {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了家庭日历的访问".to_string(),
            ));
        }
        if !access.allowed(config) {
            return Err(ToolError::Forbidden(match access {
                Access::Delete => "已在“设置 → AI 与本地接口”中关闭了“允许删除”".to_string(),
                _ => "已在“设置 → AI 与本地接口”中关闭了“允许修改”，目前只能查询".to_string(),
            }));
        }
        let args = match args {
            Value::Object(map) => map,
            Value::Null => Map::new(),
            _ => return Err(ToolError::Invalid("参数必须是对象".to_string())),
        };
        if access != Access::Read && self.backend.busy() {
            return Err(ToolError::Busy);
        }
        let request_key = request_id(&args).map(|id| format!("{}:{}", name, id));
        if let Some(key) = &request_key {
            if let Some(value) = self.cached(key) {
                return Ok(value);
            }
        }
        let result = if is_inventory_tool(name) {
            self.backend
                .inventory()
                .ok_or_else(|| ToolError::Unavailable("物品管理暂不可用".to_string()))?
                .run(config.inventory_scope, name, &args)?
        } else if is_reading_tool(name) {
            self.backend
                .reading()
                .ok_or_else(|| ToolError::Unavailable("阅读成长暂不可用".to_string()))?
                .run(config.reading_scope, name, &args)?
        } else if is_family_tool(name) {
            self.backend
                .family()
                .ok_or_else(|| ToolError::Unavailable("家庭日历暂不可用".to_string()))?
                .run(config.family_scope, name, &args)?
        } else if name == "get_agenda" {
            get_agenda(self.backend.as_ref(), &args, config.family_scope)?
        } else {
            self.run(name, &args)?
        };
        if access != Access::Read {
            self.backend.changed();
        }
        if let Some(key) = request_key {
            self.remember(key, result.clone());
        }
        Ok(result)
    }

    fn cached(&self, key: &str) -> Option<Value> {
        let mut created = self.created.lock().unwrap_or_else(|e| e.into_inner());
        created.retain(|_, (at, _)| at.elapsed() < IDEMPOTENCY_TTL);
        created.get(key).map(|(_, value)| value.clone())
    }

    fn remember(&self, key: String, value: Value) {
        let mut created = self.created.lock().unwrap_or_else(|e| e.into_inner());
        if created.len() >= IDEMPOTENCY_MAX {
            if let Some(oldest) = created
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(key, _)| key.clone())
            {
                created.remove(&oldest);
            }
        }
        created.insert(key, (Instant::now(), value));
    }

    fn run(&self, name: &str, args: &Map<String, Value>) -> ToolResult<Value> {
        let b = self.backend.as_ref();
        match name {
            "list_tasks" => list_tasks(b, args),
            "get_task" => Ok(query::task_json(&existing_task(b, args)?, true)),
            "list_recurring" => list_recurring(b, args),
            "get_recurring" => Ok(query::recurring_json(&existing_recurring(b, args)?)),
            "list_labels" => Ok(query::labels(&b.tasks()?, &b.recurring()?)),
            "create_task" => create_task(b, args),
            "update_task" => update_task(b, args),
            "complete_task" => {
                let task = live_task(b, args)?;
                if task.status != TaskStatus::Completed {
                    b.complete_task(&task.id)?;
                }
                refreshed_task(b, &task.id)
            }
            "reopen_task" => {
                let task = live_task(b, args)?;
                if task.status == TaskStatus::Completed {
                    b.reopen_task(&task.id)?;
                }
                refreshed_task(b, &task.id)
            }
            "delete_task" => {
                let task = live_task(b, args)?;
                b.delete_task(&task.id)?;
                Ok(json!({ "id": task.id, "deleted": true, "description": task.description }))
            }
            "restore_task" => {
                let task = existing_task(b, args)?;
                if task.deleted_at.is_none() {
                    return Err(ToolError::Invalid("这个待办不在回收站中".to_string()));
                }
                b.restore_task(&task.id)?;
                refreshed_task(b, &task.id)
            }
            "create_recurring" => create_recurring(b, args),
            "update_recurring" => update_recurring(b, args),
            "pause_recurring" => {
                let task = live_recurring(b, args)?;
                if !task.is_paused {
                    b.pause_recurring(&task.id)?;
                }
                refreshed_recurring(b, &task.id)
            }
            "resume_recurring" => {
                let task = live_recurring(b, args)?;
                if task.is_paused {
                    b.resume_recurring(&task.id)?;
                }
                refreshed_recurring(b, &task.id)
            }
            "delete_recurring" => {
                let task = live_recurring(b, args)?;
                b.delete_recurring(&task.id)?;
                Ok(json!({ "id": task.id, "deleted": true, "description": task.description }))
            }
            _ => Err(ToolError::NotFound(format!("没有这个工具：{}", name))),
        }
    }
}

fn request_id(args: &Map<String, Value>) -> Option<String> {
    args.get("requestId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .map(|id| id.chars().take(200).collect())
}

// ---- 参数读取 ----

fn opt_str<'a>(args: &'a Map<String, Value>, key: &str) -> ToolResult<Option<&'a str>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.as_str())),
        Some(_) => Err(ToolError::Invalid(format!("{} 必须是字符串", key))),
    }
}

fn opt_i64(args: &Map<String, Value>, key: &str) -> ToolResult<Option<i64>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_i64()
            .or_else(|| value.as_str().and_then(|text| text.trim().parse().ok()))
            .map(Some)
            .ok_or_else(|| ToolError::Invalid(format!("{} 必须是整数", key))),
    }
}

fn opt_bool(args: &Map<String, Value>, key: &str) -> ToolResult<Option<bool>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(value)) => Ok(Some(*value)),
        Some(Value::String(text)) if text == "true" || text == "1" => Ok(Some(true)),
        Some(Value::String(text)) if text == "false" || text == "0" => Ok(Some(false)),
        Some(_) => Err(ToolError::Invalid(format!("{} 必须是 true 或 false", key))),
    }
}

fn opt_strings(args: &Map<String, Value>, key: &str) -> ToolResult<Option<Vec<String>>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(|text| text.trim().to_string())
                    .ok_or_else(|| ToolError::Invalid(format!("{} 只能包含字符串", key)))
            })
            .collect::<ToolResult<Vec<_>>>()
            .map(Some),
        // REST 查询参数：逗号分隔。
        Some(Value::String(text)) => Ok(Some(
            text.split(',')
                .map(|part| part.trim().to_string())
                .filter(|part| !part.is_empty())
                .collect(),
        )),
        Some(_) => Err(ToolError::Invalid(format!("{} 必须是字符串数组", key))),
    }
}

fn required_id(args: &Map<String, Value>) -> ToolResult<&str> {
    opt_str(args, "id")?
        .map(str::trim)
        .filter(|id| !id.is_empty())
        .ok_or_else(|| ToolError::Invalid("缺少 id".to_string()))
}

/// 时间字段：本地时间或带偏移的 ISO 8601，统一成 `YYYY-MM-DDTHH:mm:ss`；null / 空字符串为 None。
fn opt_time(args: &Map<String, Value>, key: &str) -> ToolResult<Option<String>> {
    match opt_str(args, key)?.map(str::trim) {
        None | Some("") => Ok(None),
        Some(raw) => query::parse_input_datetime(raw)
            .map(|value| Some(time::format_datetime(&value)))
            .ok_or_else(|| {
                ToolError::Invalid(format!("{} 格式无效：{}（应为 {}）", key, raw, TIME_HINT))
            }),
    }
}

fn check_text(value: &str, field: &str, max: usize) -> ToolResult<()> {
    if value.chars().count() > max {
        return Err(ToolError::Invalid(format!("{} 不能超过 {} 字", field, max)));
    }
    Ok(())
}

// ---- 读取 ----

fn existing_task(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Task> {
    let id = required_id(args)?;
    b.task(id)?
        .ok_or_else(|| ToolError::NotFound(format!("找不到待办 {}", id)))
}

/// 未删除的待办。
fn live_task(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Task> {
    let task = existing_task(b, args)?;
    if task.deleted_at.is_some() {
        return Err(ToolError::NotFound(format!(
            "待办 {} 已删除（在回收站中，可用 restore_task 恢复）",
            task.id
        )));
    }
    Ok(task)
}

fn refreshed_task(b: &dyn Backend, id: &str) -> ToolResult<Value> {
    let task = b
        .task(id)?
        .ok_or_else(|| ToolError::NotFound(format!("找不到待办 {}", id)))?;
    Ok(query::task_json(&task, true))
}

fn existing_recurring(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<RecurringTask> {
    let id = required_id(args)?;
    b.recurring_task(id)?
        .ok_or_else(|| ToolError::NotFound(format!("找不到循环提醒 {}", id)))
}

fn live_recurring(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<RecurringTask> {
    let task = existing_recurring(b, args)?;
    if task.deleted_at.is_some() {
        return Err(ToolError::NotFound(format!("循环提醒 {} 已删除", task.id)));
    }
    Ok(task)
}

fn refreshed_recurring(b: &dyn Backend, id: &str) -> ToolResult<Value> {
    let task = b
        .recurring_task(id)?
        .ok_or_else(|| ToolError::NotFound(format!("找不到循环提醒 {}", id)))?;
    Ok(query::recurring_json(&task))
}

fn list_tasks(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let status = match opt_str(args, "status")? {
        None => StatusFilter::Active,
        Some(value) => StatusFilter::parse(value).ok_or_else(|| {
            ToolError::Invalid("status 只能为 active、completed 或 all".to_string())
        })?,
    };
    let kind = match opt_str(args, "kind")? {
        None => KindFilter::Todo,
        Some(value) => KindFilter::parse(value)
            .ok_or_else(|| ToolError::Invalid("kind 只能为 todo、note 或 all".to_string()))?,
    };
    let filter = TaskFilter {
        status,
        kind,
        query: opt_str(args, "query")?
            .filter(|text| !text.trim().is_empty())
            .map(ParsedQuery::parse),
        tags: opt_strings(args, "tags")?.unwrap_or_default(),
        project: opt_str(args, "project")?.map(str::to_string),
        min_priority: opt_i64(args, "minPriority")?,
        urgent: opt_bool(args, "urgent")?,
        due_from: opt_time(args, "dueFrom")?
            .as_deref()
            .and_then(time::parse_datetime_any),
        due_to: opt_time(args, "dueTo")?
            .as_deref()
            .and_then(time::parse_datetime_any),
    };
    let limit = opt_i64(args, "limit")?.unwrap_or(50).clamp(1, 200) as usize;
    let offset = opt_i64(args, "offset")?.unwrap_or(0).max(0) as usize;
    let mut tasks: Vec<Task> = b
        .tasks()?
        .into_iter()
        .filter(|task| filter.matches(task))
        .collect();
    query::sort_tasks(&mut tasks);
    let total = tasks.len();
    let items: Vec<Value> = tasks
        .iter()
        .skip(offset)
        .take(limit)
        .map(|task| query::task_json(task, false))
        .collect();
    Ok(json!({ "total": total, "offset": offset, "limit": limit, "items": items }))
}

fn list_recurring(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let query = opt_str(args, "query")?
        .filter(|text| !text.trim().is_empty())
        .map(ParsedQuery::parse);
    let include_paused = opt_bool(args, "includePaused")?.unwrap_or(true);
    let mut items: Vec<RecurringTask> = b
        .recurring()?
        .into_iter()
        .filter(|task| task.deleted_at.is_none())
        .filter(|task| include_paused || !task.is_paused)
        .filter(|task| {
            query
                .as_ref()
                .is_none_or(|query| query.matches(&[&task.description], &task.tags, ""))
        })
        .collect();
    items.sort_by(|a, b| {
        a.is_paused
            .cmp(&b.is_paused)
            .then(a.next_trigger.cmp(&b.next_trigger))
    });
    Ok(json!({
        "total": items.len(),
        "items": items.iter().map(query::recurring_json).collect::<Vec<_>>(),
    }))
}

fn get_agenda(
    b: &dyn Backend,
    args: &Map<String, Value>,
    family_scope: FamilyScope,
) -> ToolResult<Value> {
    let now = time::now();
    let date = match opt_str(args, "date")? {
        None => now.date(),
        Some(raw) => query::parse_input_date(raw)
            .ok_or_else(|| ToolError::Invalid("date 格式应为 YYYY-MM-DD".to_string()))?,
    };
    let days = opt_i64(args, "days")?.unwrap_or(1).clamp(1, 14);
    let mut value = query::agenda(&b.tasks()?, &b.recurring()?, date, days, now);
    // 家庭里与自己有关的一并返回（v3.2.27），否则问“今天要做什么”会漏掉。
    if let Some((items, stale)) = b
        .family()
        .and_then(|family| family.own_agenda(family_scope, date, days))
    {
        value["family"] = json!(items);
        if stale {
            value["familyStale"] = json!(true);
        }
    }
    Ok(value)
}

// ---- 待办写入 ----

fn task_meta_fields(args: &Map<String, Value>, payload: &mut Map<String, Value>) -> ToolResult<()> {
    if let Some(tags) = opt_strings(args, "tags")? {
        payload.insert("tags".into(), json!(tags));
    }
    if let Some(priority) = opt_i64(args, "priority")? {
        if !(0..=3).contains(&priority) {
            return Err(ToolError::Invalid("priority 只能为 0 到 3".to_string()));
        }
        payload.insert("priority".into(), json!(priority));
    }
    if let Some(project) = opt_str(args, "project")? {
        payload.insert("project".into(), json!(project.trim()));
    }
    Ok(())
}

fn offsets_arg(args: &Map<String, Value>) -> ToolResult<Option<Value>> {
    match args.get("reminderOffsets") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(Value::Null)),
        Some(Value::Array(items)) => {
            let values = items
                .iter()
                .map(|item| {
                    item.as_i64()
                        .filter(|minutes| *minutes >= 0)
                        .ok_or_else(|| {
                            ToolError::Invalid("reminderOffsets 只能是非负整数（分钟）".to_string())
                        })
                })
                .collect::<ToolResult<Vec<_>>>()?;
            Ok(Some(json!(values)))
        }
        Some(_) => Err(ToolError::Invalid(
            "reminderOffsets 必须是整数数组".to_string(),
        )),
    }
}

fn create_task(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let description = opt_str(args, "description")?.unwrap_or_default().trim();
    if description.is_empty() {
        return Err(ToolError::Invalid("description 不能为空".to_string()));
    }
    check_text(description, "description", 500)?;
    let note = opt_str(args, "stickyContent")?.unwrap_or_default();
    check_text(note, "stickyContent", 100_000)?;
    let mut payload = Map::new();
    payload.insert("description".into(), json!(description));
    if !note.trim().is_empty() {
        payload.insert("stickyContent".into(), json!(note));
    }
    payload.insert(
        "reminderTime".into(),
        json!(opt_time(args, "reminderTime")?),
    );
    payload.insert("dueAt".into(), json!(opt_time(args, "dueAt")?));
    if let Some(Value::Array(offsets)) = offsets_arg(args)? {
        payload.insert("reminderOffsets".into(), Value::Array(offsets));
    }
    task_meta_fields(args, &mut payload)?;
    let is_note = opt_bool(args, "isNote")?;
    let urgent = opt_bool(args, "urgent")?;
    let task = b.create_task(Value::Object(payload))?;
    if urgent == Some(true) {
        b.set_urgent(&task.id, true)?;
    }
    if is_note == Some(true) {
        b.set_note(&task.id, true)?;
    }
    refreshed_task(b, &task.id)
}

fn update_task(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let current = live_task(b, args)?;
    if let Some(expected) = opt_str(args, "expectedUpdatedAt")? {
        if !query::same_instant(current.updated_at.as_deref(), expected) {
            return Err(ToolError::Conflict(format!(
                "待办已被修改（当前 updatedAt 为 {}），请重新读取后再改",
                current.updated_at.as_deref().unwrap_or("空")
            )));
        }
    }
    let note = opt_str(args, "stickyContent")?;
    if let Some(note) = note {
        check_text(note, "stickyContent", 100_000)?;
        if b.sticky_open(&current.id) {
            return Err(ToolError::StickyOpen);
        }
    }
    let description = match opt_str(args, "description")?.map(str::trim) {
        Some("") => return Err(ToolError::Invalid("description 不能为空".to_string())),
        Some(text) => {
            check_text(text, "description", 500)?;
            text.to_string()
        }
        None => current.description.clone(),
    };
    let mut payload = Map::new();
    payload.insert("id".into(), json!(current.id));
    payload.insert("description".into(), json!(description));
    payload.insert(
        "stickyContent".into(),
        json!(note.map(str::to_string).or(current.sticky_content.clone())),
    );
    let reminder = if args.contains_key("reminderTime") {
        opt_time(args, "reminderTime")?
    } else {
        current.reminder_time.clone()
    };
    payload.insert("reminderTime".into(), json!(reminder));
    // 命令的 tags / priority 要一起给（省略时两者都保留）。
    payload.insert("tags".into(), json!(current.tags));
    payload.insert("priority".into(), json!(current.priority));
    task_meta_fields(args, &mut payload)?;
    if args.contains_key("dueAt") {
        payload.insert("dueAt".into(), json!(opt_time(args, "dueAt")?));
    }
    if let Some(offsets) = offsets_arg(args)? {
        payload.insert("reminderOffsets".into(), offsets);
    }
    let urgent = opt_bool(args, "urgent")?;
    let is_note = opt_bool(args, "isNote")?;
    b.update_task(Value::Object(payload))?;
    if let Some(urgent) = urgent {
        if urgent != current.urgent {
            b.set_urgent(&current.id, urgent)?;
        }
    }
    if let Some(is_note) = is_note {
        if is_note != current.is_note {
            b.set_note(&current.id, is_note)?;
        }
    }
    refreshed_task(b, &current.id)
}

// ---- 循环提醒写入 ----

fn parse_mode(raw: &str) -> ToolResult<RepeatMode> {
    let mode = RepeatMode::parse(raw);
    if !mode.is_known() {
        return Err(ToolError::Invalid(format!("不支持的 repeatMode：{}", raw)));
    }
    Ok(mode)
}

fn weekdays_arg(args: &Map<String, Value>) -> ToolResult<Option<i64>> {
    match args.get("scheduleWeekdays") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => {
            let days = items
                .iter()
                .map(|item| {
                    item.as_i64().ok_or_else(|| {
                        ToolError::Invalid("scheduleWeekdays 只能是 1–7 的整数".to_string())
                    })
                })
                .collect::<ToolResult<Vec<_>>>()?;
            query::mask_of_weekdays(&days).map(Some).ok_or_else(|| {
                ToolError::Invalid("scheduleWeekdays 只能是 1–7 的整数，且至少一天".to_string())
            })
        }
        Some(_) => Err(ToolError::Invalid(
            "scheduleWeekdays 必须是整数数组".to_string(),
        )),
    }
}

fn first_weekday(mask: i64) -> Option<i64> {
    (1..=7).find(|day| mask & crate::recurrence::weekday_bit(*day) != 0)
}

/// 每隔几周 / 几个月缺少起点时，从本周（周一）/ 本月起。
fn default_anchor(mode: &RepeatMode, options: &mut Map<String, Value>) {
    if options.contains_key(RepeatOptions::ANCHOR) {
        return;
    }
    let today = time::now().date();
    let anchor = match mode {
        RepeatMode::EveryNWeeks => {
            let monday =
                today - chrono::Duration::days(i64::from(today.weekday().num_days_from_monday()));
            monday.format("%Y-%m-%d").to_string()
        }
        RepeatMode::EveryNMonths => NaiveDate::from_ymd_opt(today.year(), today.month(), 1)
            .map(|first| first.format("%Y-%m").to_string())
            .unwrap_or_default(),
        _ => return,
    };
    options.insert(RepeatOptions::ANCHOR.to_string(), json!(anchor));
}

fn create_recurring(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let description = opt_str(args, "description")?.unwrap_or_default().trim();
    if description.is_empty() {
        return Err(ToolError::Invalid("description 不能为空".to_string()));
    }
    check_text(description, "description", 500)?;
    let mode_raw = opt_str(args, "repeatMode")?
        .ok_or_else(|| ToolError::Invalid("缺少 repeatMode".to_string()))?;
    let mode = parse_mode(mode_raw)?;
    let mask = weekdays_arg(args)?;
    let mut options = query::merge_repeat_options(None, args);
    default_anchor(&mode, &mut options);
    let payload = json!({
        "description": description,
        "intervalMinutes": opt_i64(args, "intervalMinutes")?.unwrap_or(60),
        "startTime": opt_str(args, "startTime")?,
        "endTime": opt_str(args, "endTime")?,
        "repeatMode": mode.as_str(),
        "scheduleTime": opt_str(args, "scheduleTime")?,
        "scheduleWeekday": mask.and_then(first_weekday),
        "scheduleWeekdays": mask,
        "scheduleDay": opt_i64(args, "scheduleDay")?,
        "cronExpression": opt_str(args, "cronExpression")?,
        "tags": opt_strings(args, "tags")?.unwrap_or_default(),
        "endsOn": opt_str(args, "endsOn")?,
        "remainingCount": opt_i64(args, "remainingCount")?,
        "repeatOptions": if options.is_empty() { Value::Null } else { Value::Object(options) },
    });
    let task = b.create_recurring(payload)?;
    refreshed_recurring(b, &task.id)
}

fn update_recurring(b: &dyn Backend, args: &Map<String, Value>) -> ToolResult<Value> {
    let current = live_recurring(b, args)?;
    if let Some(expected) = opt_str(args, "expectedUpdatedAt")? {
        if !query::same_instant(current.updated_at.as_deref(), expected) {
            return Err(ToolError::Conflict(format!(
                "循环提醒已被修改（当前 updatedAt 为 {}），请重新读取后再改",
                current.updated_at.as_deref().unwrap_or("空")
            )));
        }
    }
    let mut task = current.clone();
    if let Some(text) = opt_str(args, "description")?.map(str::trim) {
        if text.is_empty() {
            return Err(ToolError::Invalid("description 不能为空".to_string()));
        }
        check_text(text, "description", 500)?;
        task.description = text.to_string();
    }
    if let Some(raw) = opt_str(args, "repeatMode")? {
        task.repeat_mode = parse_mode(raw)?;
    }
    if args.contains_key("scheduleTime") {
        task.schedule_time = opt_str(args, "scheduleTime")?.map(str::to_string);
    }
    if let Some(mask) = weekdays_arg(args)? {
        task.schedule_weekdays = Some(mask);
        task.schedule_weekday = first_weekday(mask);
    }
    if args.contains_key("scheduleDay") {
        task.schedule_day = opt_i64(args, "scheduleDay")?;
    }
    if let Some(minutes) = opt_i64(args, "intervalMinutes")? {
        task.interval_minutes = minutes.max(1);
    }
    if args.contains_key("startTime") {
        task.start_time = opt_str(args, "startTime")?.map(str::to_string);
    }
    if args.contains_key("endTime") {
        task.end_time = opt_str(args, "endTime")?.map(str::to_string);
    }
    if args.contains_key("cronExpression") {
        task.cron_expression = opt_str(args, "cronExpression")?.map(str::to_string);
    }
    if let Some(tags) = opt_strings(args, "tags")? {
        task.tags = crate::models::normalize_tags(&tags);
    }
    if args.contains_key("endsOn") {
        task.ends_on = opt_str(args, "endsOn")?.map(str::to_string);
    }
    if args.contains_key("remainingCount") {
        task.remaining_count = opt_i64(args, "remainingCount")?;
    }
    let mut options = query::merge_repeat_options(current.repeat_options.as_ref(), args);
    default_anchor(&task.repeat_mode, &mut options);
    task.repeat_options = (!options.is_empty()).then_some(RepeatOptions(options));
    b.update_recurring(task)?;
    refreshed_recurring(b, &current.id)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::kinds::TaskType;

    /// 内存中的后端：记录收到的命令参数，按参数修改数据。
    #[derive(Default)]
    pub struct MemoryBackend {
        pub tasks: Mutex<Vec<Task>>,
        pub recurring: Mutex<Vec<RecurringTask>>,
        pub calls: Mutex<Vec<(String, Value)>>,
        pub busy: std::sync::atomic::AtomicBool,
        pub sticky_open: Mutex<Vec<String>>,
        pub changes: std::sync::atomic::AtomicUsize,
    }

    pub fn sample_task(id: &str, description: &str) -> Task {
        Task {
            id: id.to_string(),
            description: description.to_string(),
            sticky_content: None,
            task_type: TaskType::OneTime,
            status: TaskStatus::Pending,
            created_at: "2026-12-01T08:00:00".to_string(),
            completed_at: None,
            reminder_time: None,
            updated_at: Some("2026-12-01T08:00:00".to_string()),
            deleted_at: None,
            tags: Vec::new(),
            priority: 0,
            due_at: None,
            sticky_color: String::new(),
            sort_order: None,
            project: String::new(),
            urgent: false,
            reminder_offsets: None,
            is_note: Default::default(),
        }
    }

    impl MemoryBackend {
        fn log(&self, name: &str, value: Value) {
            self.calls.lock().unwrap().push((name.to_string(), value));
        }

        pub fn calls_named(&self, name: &str) -> Vec<Value> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|(call, _)| call == name)
                .map(|(_, value)| value.clone())
                .collect()
        }

        fn edit(&self, id: &str, f: impl FnOnce(&mut Task)) -> ToolResult<()> {
            let mut tasks = self.tasks.lock().unwrap();
            let task = tasks
                .iter_mut()
                .find(|task| task.id == id)
                .ok_or_else(|| ToolError::NotFound(id.to_string()))?;
            f(task);
            task.updated_at = Some("2026-12-08T10:00:00".to_string());
            Ok(())
        }
    }

    impl Backend for MemoryBackend {
        fn tasks(&self) -> ToolResult<Vec<Task>> {
            Ok(self
                .tasks
                .lock()
                .unwrap()
                .iter()
                .filter(|task| task.deleted_at.is_none())
                .cloned()
                .collect())
        }
        fn task(&self, id: &str) -> ToolResult<Option<Task>> {
            Ok(self
                .tasks
                .lock()
                .unwrap()
                .iter()
                .find(|task| task.id == id)
                .cloned())
        }
        fn recurring(&self) -> ToolResult<Vec<RecurringTask>> {
            Ok(self.recurring.lock().unwrap().clone())
        }
        fn recurring_task(&self, id: &str) -> ToolResult<Option<RecurringTask>> {
            Ok(self
                .recurring
                .lock()
                .unwrap()
                .iter()
                .find(|task| task.id == id)
                .cloned())
        }
        fn create_task(&self, payload: Value) -> ToolResult<Task> {
            self.log("create_task", payload.clone());
            let id = format!("t{}", self.tasks.lock().unwrap().len() + 1);
            let mut task = sample_task(&id, payload["description"].as_str().unwrap());
            task.reminder_time = payload["reminderTime"].as_str().map(str::to_string);
            self.tasks.lock().unwrap().push(task.clone());
            Ok(task)
        }
        fn update_task(&self, payload: Value) -> ToolResult<()> {
            self.log("update_task", payload.clone());
            let id = payload["id"].as_str().unwrap().to_string();
            self.edit(&id, |task| {
                task.description = payload["description"].as_str().unwrap().to_string();
                task.reminder_time = payload["reminderTime"].as_str().map(str::to_string);
            })
        }
        fn set_urgent(&self, id: &str, urgent: bool) -> ToolResult<()> {
            self.log("set_urgent", json!({ "id": id, "urgent": urgent }));
            self.edit(id, |task| task.urgent = urgent)
        }
        fn set_note(&self, id: &str, is_note: bool) -> ToolResult<()> {
            self.log("set_note", json!({ "id": id, "isNote": is_note }));
            self.edit(id, |task| task.is_note = is_note)
        }
        fn complete_task(&self, id: &str) -> ToolResult<()> {
            self.log("complete_task", json!(id));
            self.edit(id, |task| task.status = TaskStatus::Completed)
        }
        fn reopen_task(&self, id: &str) -> ToolResult<()> {
            self.log("reopen_task", json!(id));
            self.edit(id, |task| task.status = TaskStatus::Pending)
        }
        fn delete_task(&self, id: &str) -> ToolResult<()> {
            self.log("delete_task", json!(id));
            self.edit(id, |task| {
                task.deleted_at = Some("2026-12-08T10:00:00".to_string())
            })
        }
        fn restore_task(&self, id: &str) -> ToolResult<()> {
            self.log("restore_task", json!(id));
            self.edit(id, |task| task.deleted_at = None)
        }
        fn create_recurring(&self, payload: Value) -> ToolResult<RecurringTask> {
            self.log("create_recurring", payload);
            Err(ToolError::Invalid("内存后端不建循环提醒".to_string()))
        }
        fn update_recurring(&self, task: RecurringTask) -> ToolResult<()> {
            self.log("update_recurring", json!(task.id));
            Ok(())
        }
        fn pause_recurring(&self, id: &str) -> ToolResult<()> {
            self.log("pause_recurring", json!(id));
            Ok(())
        }
        fn resume_recurring(&self, id: &str) -> ToolResult<()> {
            self.log("resume_recurring", json!(id));
            Ok(())
        }
        fn delete_recurring(&self, id: &str) -> ToolResult<()> {
            self.log("delete_recurring", json!(id));
            Ok(())
        }
        fn busy(&self) -> bool {
            self.busy.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn sticky_open(&self, id: &str) -> bool {
            self.sticky_open
                .lock()
                .unwrap()
                .iter()
                .any(|open| open == id)
        }
        fn changed(&self) {
            self.changes
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    pub fn dispatcher() -> (Dispatcher, Arc<MemoryBackend>) {
        let backend = Arc::new(MemoryBackend::default());
        backend
            .tasks
            .lock()
            .unwrap()
            .push(sample_task("a", "写周报"));
        (Dispatcher::new(backend.clone()), backend)
    }

    fn config() -> LocalApiConfig {
        LocalApiConfig {
            enabled: true,
            ..LocalApiConfig::default()
        }
    }

    #[test]
    fn definitions_follow_permissions() {
        // 默认不开放物品管理：不列出 inventory_ 工具。
        let default = definitions(&config());
        assert!(default.iter().all(|t| {
            let name = t["name"].as_str().unwrap();
            !name.starts_with("inventory_")
                && !name.starts_with("reading_")
                && !name.starts_with("family_")
        }));
        let all = definitions(&LocalApiConfig {
            inventory_scope: crate::models::InventoryScope::All,
            reading_scope: crate::models::ReadingScope::All,
            family_scope: FamilyScope::All,
            ..config()
        });
        assert_eq!(all.len(), tool_defs().len());
        // 家庭日历（v3.2.27）：3 个读、3 个写、1 个删除。
        let family = |allow_write, allow_delete| {
            definitions(&LocalApiConfig {
                family_scope: FamilyScope::All,
                allow_write,
                allow_delete,
                ..config()
            })
            .iter()
            .filter(|t| is_family_tool(t["name"].as_str().unwrap()))
            .count()
        };
        assert_eq!(
            (family(false, true), family(true, false), family(true, true)),
            (3, 6, 7)
        );
        // 采购发到家庭待办（v3.2.28）：物品管理与家庭日历都开放才列出。
        let send = |family_scope| {
            definitions(&LocalApiConfig {
                inventory_scope: crate::models::InventoryScope::All,
                family_scope,
                ..config()
            })
            .iter()
            .any(|t| t["name"] == SEND_PURCHASES)
        };
        assert!(!send(FamilyScope::None));
        assert!(send(FamilyScope::All));
        // 阅读成长（v3.2.15）：只读时 6 个，允许修改不允许删除时 12 个（只有删记录是删除级）。
        let reading = |config: LocalApiConfig| {
            definitions(&config)
                .iter()
                .filter(|t| t["name"].as_str().unwrap().starts_with("reading_"))
                .count()
        };
        assert_eq!(
            reading(LocalApiConfig {
                reading_scope: crate::models::ReadingScope::SelfOnly,
                allow_write: false,
                ..config()
            }),
            6
        );
        assert_eq!(
            reading(LocalApiConfig {
                reading_scope: crate::models::ReadingScope::All,
                allow_delete: false,
                ..config()
            }),
            12
        );
        let inventory_read_only = definitions(&LocalApiConfig {
            inventory_scope: crate::models::InventoryScope::Personal,
            allow_write: false,
            ..config()
        });
        assert_eq!(
            inventory_read_only
                .iter()
                .filter(|t| t["name"].as_str().unwrap().starts_with("inventory_"))
                .count(),
            6
        );
        let read_only = definitions(&LocalApiConfig {
            allow_write: false,
            ..config()
        });
        assert!(read_only
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true));
        let no_delete = definitions(&LocalApiConfig {
            allow_delete: false,
            ..config()
        });
        assert!(no_delete
            .iter()
            .all(|tool| tool["annotations"]["destructiveHint"] == false));
        assert!(no_delete.iter().any(|tool| tool["name"] == "create_task"));
    }

    #[test]
    fn inventory_tools_need_scope_and_a_backend() {
        let (dispatcher, _) = dispatcher();
        let err = dispatcher
            .call(&config(), "inventory_find", json!({ "query": "护照" }))
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        let scoped = LocalApiConfig {
            inventory_scope: crate::models::InventoryScope::All,
            ..config()
        };
        let err = dispatcher
            .call(&scoped, "inventory_find", json!({ "query": "护照" }))
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
        assert_eq!(err.http_status(), 503);
    }

    #[test]
    fn reading_tools_need_scope_and_a_backend() {
        let (dispatcher, _) = dispatcher();
        let err = dispatcher
            .call(&config(), "reading_overview", json!({}))
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        assert!(err.message().contains("阅读成长"));
        let scoped = LocalApiConfig {
            reading_scope: crate::models::ReadingScope::SelfOnly,
            ..config()
        };
        let err = dispatcher
            .call(&scoped, "reading_overview", json!({}))
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
        let read_only = LocalApiConfig {
            allow_write: false,
            ..scoped
        };
        let err = dispatcher
            .call(&read_only, "reading_add_log", json!({ "minutes": 10 }))
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
    }

    #[test]
    fn family_tools_need_scope_and_a_backend() {
        let (dispatcher, _) = dispatcher();
        let err = dispatcher
            .call(&config(), "family_find", json!({}))
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        assert!(err.message().contains("家庭日历"));
        let scoped = LocalApiConfig {
            family_scope: FamilyScope::All,
            ..config()
        };
        let err = dispatcher
            .call(&scoped, "family_find", json!({}))
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
        // 用不了家庭日历时，日程照常返回，只是没有 family。
        let agenda = dispatcher.call(&scoped, "get_agenda", json!({})).unwrap();
        assert!(agenda.get("tasks").is_some() && agenda.get("family").is_none());
    }

    #[test]
    fn permissions_and_busy_are_enforced() {
        let (dispatcher, backend) = dispatcher();
        let read_only = LocalApiConfig {
            allow_write: false,
            ..config()
        };
        let err = dispatcher
            .call(&read_only, "complete_task", json!({ "id": "a" }))
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        let no_delete = LocalApiConfig {
            allow_delete: false,
            ..config()
        };
        assert_eq!(
            dispatcher
                .call(&no_delete, "delete_task", json!({ "id": "a" }))
                .unwrap_err()
                .code(),
            "forbidden"
        );
        assert!(dispatcher.call(&read_only, "list_tasks", json!({})).is_ok());

        backend
            .busy
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(
            dispatcher
                .call(&config(), "complete_task", json!({ "id": "a" }))
                .unwrap_err(),
            ToolError::Busy
        );
        assert!(dispatcher
            .call(&config(), "get_task", json!({ "id": "a" }))
            .is_ok());
        assert_eq!(
            dispatcher
                .call(&config(), "nope", json!({}))
                .unwrap_err()
                .code(),
            "not_found"
        );
    }

    #[test]
    fn create_task_normalizes_times_and_is_idempotent() {
        let (dispatcher, backend) = dispatcher();
        let args = json!({
            "description": " 评审 ",
            "reminderTime": "2099-12-08 15:00",
            "tags": ["工作"],
            "priority": 3,
            "urgent": true,
            "requestId": "req-1"
        });
        let first = dispatcher
            .call(&config(), "create_task", args.clone())
            .unwrap();
        assert_eq!(first["description"], "评审");
        assert_eq!(first["urgent"], true);
        let created = backend.calls_named("create_task");
        assert_eq!(created[0]["reminderTime"], "2099-12-08T15:00:00");
        assert_eq!(created[0]["priority"], 3);
        // 同一 requestId 重试：不再创建。
        let again = dispatcher.call(&config(), "create_task", args).unwrap();
        assert_eq!(again["id"], first["id"]);
        assert_eq!(backend.calls_named("create_task").len(), 1);
        assert_eq!(backend.changes.load(std::sync::atomic::Ordering::SeqCst), 1);

        let err = dispatcher
            .call(
                &config(),
                "create_task",
                json!({ "description": "x", "dueAt": "下周" }),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
        assert!(dispatcher
            .call(&config(), "create_task", json!({ "description": "  " }))
            .is_err());
    }

    #[test]
    fn notes_can_be_created_listed_and_converted() {
        let (dispatcher, backend) = dispatcher();
        let note = dispatcher
            .call(
                &config(),
                "create_task",
                json!({ "description": "会议纪要", "isNote": true }),
            )
            .unwrap();
        assert_eq!(note["isNote"], true);
        let todo = dispatcher
            .call(&config(), "create_task", json!({ "description": "写周报" }))
            .unwrap();
        assert_eq!(todo["isNote"], false);
        assert!(backend.calls_named("set_note").len() == 1);

        let list = |args: Value| dispatcher.call(&config(), "list_tasks", args).unwrap();
        let ids = |value: Value| -> Vec<String> {
            value["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["id"].as_str().unwrap().to_string())
                .collect()
        };
        let todos = ids(list(json!({})));
        let note_id = note["id"].as_str().unwrap().to_string();
        assert!(todos.contains(&todo["id"].as_str().unwrap().to_string()));
        assert!(!todos.contains(&note_id));
        assert_eq!(ids(list(json!({ "kind": "note" }))), [note_id]);
        assert_eq!(
            list(json!({ "kind": "all" }))["total"],
            json!(todos.len() + 1)
        );
        assert_eq!(
            dispatcher
                .call(&config(), "list_tasks", json!({ "kind": "memo" }))
                .unwrap_err()
                .code(),
            "invalid"
        );

        // 转为待办；值没变时不再写。
        let converted = dispatcher
            .call(
                &config(),
                "update_task",
                json!({ "id": note["id"], "isNote": false }),
            )
            .unwrap();
        assert_eq!(converted["isNote"], false);
        dispatcher
            .call(
                &config(),
                "update_task",
                json!({ "id": note["id"], "isNote": false }),
            )
            .unwrap();
        assert_eq!(backend.calls_named("set_note").len(), 2);
    }

    #[test]
    fn update_task_merges_fields_and_checks_conflicts() {
        let (dispatcher, backend) = dispatcher();
        {
            let mut tasks = backend.tasks.lock().unwrap();
            tasks[0].reminder_time = Some("2099-01-01T09:00:00".into());
            tasks[0].tags = vec!["工作".into()];
            tasks[0].priority = 2;
        }
        let err = dispatcher
            .call(&config(), "update_task", json!({ "id": "a", "description": "新", "expectedUpdatedAt": "2026-11-30T00:00:00" }))
            .unwrap_err();
        assert_eq!(err.code(), "conflict");

        let updated = dispatcher
            .call(&config(), "update_task", json!({ "id": "a", "description": "改标题", "expectedUpdatedAt": "2026-12-01T08:00:00" }))
            .unwrap();
        assert_eq!(updated["description"], "改标题");
        let payload = &backend.calls_named("update_task")[0];
        // 没传的字段沿用当前值，没传截止时间与提醒点时不带这两个键（命令按“保留”处理）。
        assert_eq!(payload["reminderTime"], "2099-01-01T09:00:00");
        assert_eq!(payload["tags"], json!(["工作"]));
        assert_eq!(payload["priority"], 2);
        assert!(payload.get("dueAt").is_none() && payload.get("reminderOffsets").is_none());

        dispatcher
            .call(
                &config(),
                "update_task",
                json!({ "id": "a", "reminderTime": null, "dueAt": null }),
            )
            .unwrap();
        let payload = &backend.calls_named("update_task")[1];
        assert_eq!(payload["reminderTime"], Value::Null);
        assert_eq!(payload["dueAt"], Value::Null);

        backend.sticky_open.lock().unwrap().push("a".into());
        let err = dispatcher
            .call(
                &config(),
                "update_task",
                json!({ "id": "a", "stickyContent": "x" }),
            )
            .unwrap_err();
        assert_eq!(err, ToolError::StickyOpen);
        assert!(dispatcher
            .call(
                &config(),
                "update_task",
                json!({ "id": "a", "priority": 1 })
            )
            .is_ok());
    }

    #[test]
    fn complete_delete_and_restore_flow() {
        let (dispatcher, backend) = dispatcher();
        let done = dispatcher
            .call(&config(), "complete_task", json!({ "id": "a" }))
            .unwrap();
        assert_eq!(done["status"], "completed");
        // 已完成再完成：不重复调用命令。
        dispatcher
            .call(&config(), "complete_task", json!({ "id": "a" }))
            .unwrap();
        assert_eq!(backend.calls_named("complete_task").len(), 1);
        dispatcher
            .call(&config(), "delete_task", json!({ "id": "a" }))
            .unwrap();
        assert_eq!(
            dispatcher
                .call(&config(), "complete_task", json!({ "id": "a" }))
                .unwrap_err()
                .code(),
            "not_found"
        );
        let listed = dispatcher
            .call(&config(), "list_tasks", json!({ "status": "all" }))
            .unwrap();
        assert_eq!(listed["total"], 0);
        let restored = dispatcher
            .call(&config(), "restore_task", json!({ "id": "a" }))
            .unwrap();
        assert!(restored.get("deletedAt").is_none());
        assert_eq!(
            dispatcher
                .call(&config(), "restore_task", json!({ "id": "a" }))
                .unwrap_err()
                .code(),
            "invalid"
        );
    }

    #[test]
    fn list_tasks_validates_arguments() {
        let (dispatcher, _) = dispatcher();
        assert_eq!(
            dispatcher
                .call(&config(), "list_tasks", json!({ "status": "x" }))
                .unwrap_err()
                .code(),
            "invalid"
        );
        assert_eq!(
            dispatcher
                .call(&config(), "list_tasks", json!("bad"))
                .unwrap_err()
                .code(),
            "invalid"
        );
        let value = dispatcher
            .call(
                &config(),
                "list_tasks",
                json!({ "query": "周报", "limit": "5" }),
            )
            .unwrap();
        assert_eq!(value["total"], 1);
        assert_eq!(value["limit"], 5);
        assert!(value["items"][0].get("stickyContent").is_none());
    }
}
