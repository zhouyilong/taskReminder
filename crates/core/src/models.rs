//! 共享核心业务模型与规范化函数。

use serde::{Deserialize, Serialize};

use crate::kinds::{ReminderAction, ReminderKind, RepeatMode, TaskStatus, TaskType};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub description: String,
    pub sticky_content: Option<String>,
    #[serde(rename = "type")]
    pub task_type: TaskType,
    pub status: TaskStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub reminder_time: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
    /// 标签（已去重、去掉前导 `#`），数据库中以逗号分隔存储。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 优先级：0 无、1 低、2 中、3 高。
    #[serde(default)]
    pub priority: i64,
    /// 截止时间（v2.1）；提醒时间仍是 `reminder_time`（= 截止时间 - 提前量）。
    #[serde(default)]
    pub due_at: Option<String>,
    /// 便签颜色（v2.1），空字符串为默认颜色。
    #[serde(default)]
    pub sticky_color: String,
    /// 手动排序位置（v2.1），越小越靠前；空表示未手动排序。
    #[serde(default)]
    pub sort_order: Option<f64>,
    /// 项目（v2.2），空字符串为未分组；读写经 `normalize_project`。
    #[serde(default)]
    pub project: String,
    /// 是否加急（v2.2.5），待办清单便签与列表中醒目标识。
    #[serde(default)]
    pub urgent: bool,
    /// 多次提醒（v3.2.0）：截止时间前的各提醒点（分钟，降序），见 [`normalize_reminder_offsets`]。
    /// 有值时 `reminder_time` 是“下一个待触发的提醒点”；为空时沿用单一的 `reminder_time`。
    #[serde(default)]
    pub reminder_offsets: Option<Vec<i64>>,
    /// 记事便签（v3.2.5）：不是待办，不进入便签集合、待办、今天与四象限，只在便签页和桌面上。
    #[serde(default)]
    pub is_note: bool,
}

/// 一个待办最多几个提醒点（v3.2.0）。
pub const MAX_REMINDER_POINTS: usize = 5;
/// 提醒点最多提前多少分钟（30 天）。
pub const MAX_REMINDER_OFFSET_MINUTES: i64 = 30 * 24 * 60;

/// 规范化多次提醒的提前量：去掉越界值、去重、按提前量从大到小排列（最早的提醒点在前），最多
/// [`MAX_REMINDER_POINTS`] 个。少于两个时返回 None：单个提醒点沿用 `reminder_time`，与旧版本一致。
pub fn normalize_reminder_offsets(offsets: &[i64]) -> Option<Vec<i64>> {
    let mut values: Vec<i64> = offsets
        .iter()
        .copied()
        .filter(|value| (0..=MAX_REMINDER_OFFSET_MINUTES).contains(value))
        .collect();
    values.sort_unstable_by(|a, b| b.cmp(a));
    values.dedup();
    values.truncate(MAX_REMINDER_POINTS);
    (values.len() >= 2).then_some(values)
}

/// 提醒点写库（JSON 整数数组）；没有时为 NULL。
pub fn reminder_offsets_to_db(offsets: Option<&[i64]>) -> Option<String> {
    offsets
        .and_then(normalize_reminder_offsets)
        .map(|values| serde_json::Value::from(values).to_string())
}

/// 提醒点读库；不是整数数组或规范化后不足两个时为 None。
pub fn reminder_offsets_from_db(value: Option<&str>) -> Option<Vec<i64>> {
    let values: Vec<i64> = serde_json::from_str(value?).ok()?;
    normalize_reminder_offsets(&values)
}

pub const MAX_PROJECT_CHARS: usize = 32;

/// 规范化项目名：去掉首尾空白、前导 `@`、控制字符，截断过长的名字。前端 `normalizeProject` 与之一致。
pub fn normalize_project(value: &str) -> String {
    value
        .trim()
        .trim_start_matches(['@', '＠'])
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_PROJECT_CHARS)
        .collect::<String>()
        .trim()
        .to_string()
}

pub const PRIORITY_MAX: i64 = 3;

/// 便签可选颜色（空字符串为默认颜色）。不认识的值原样保存、按默认颜色显示。
pub const STICKY_COLORS: &[&str] = &["yellow", "blue", "green", "pink", "purple", "gray"];

/// 规范化便签颜色：认识的颜色或空字符串，其余返回 None（命令中拒绝写入）。
pub fn normalize_sticky_color(value: &str) -> Option<String> {
    let value = value.trim().to_ascii_lowercase();
    (value.is_empty() || STICKY_COLORS.contains(&value.as_str())).then_some(value)
}

pub const MAX_TAGS_PER_TASK: usize = 10;
pub const MAX_TAG_CHARS: usize = 24;

/// 规范化标签：去掉首尾空白与前导 `#`，去掉逗号（存储分隔符），按不区分大小写去重，
/// 截断过长的标签并限制数量。
pub fn normalize_tags<I, S>(tags: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut result: Vec<String> = Vec::new();
    for raw in tags {
        let cleaned: String = raw
            .as_ref()
            .trim()
            .trim_start_matches(['#', '＃'])
            .chars()
            .filter(|c| *c != ',' && *c != '，' && !c.is_control())
            .take(MAX_TAG_CHARS)
            .collect::<String>()
            .trim()
            .to_string();
        if cleaned.is_empty() {
            continue;
        }
        if result
            .iter()
            .any(|existing| existing.to_lowercase() == cleaned.to_lowercase())
        {
            continue;
        }
        result.push(cleaned);
        if result.len() >= MAX_TAGS_PER_TASK {
            break;
        }
    }
    result
}

pub fn tags_to_db(tags: &[String]) -> String {
    normalize_tags(tags).join(",")
}

pub fn tags_from_db(value: Option<String>) -> Vec<String> {
    normalize_tags(value.unwrap_or_default().split(','))
}

pub fn normalize_priority(value: i64) -> i64 {
    value.clamp(0, PRIORITY_MAX)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringTask {
    pub id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub task_type: TaskType,
    pub status: TaskStatus,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub reminder_time: Option<String>,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
    pub interval_minutes: i64,
    pub last_triggered: Option<String>,
    pub next_trigger: String,
    pub is_paused: bool,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
    pub repeat_mode: RepeatMode,
    pub schedule_time: Option<String>,
    pub schedule_weekday: Option<i64>,
    /// 每周多天位掩码（周一 = bit0 … 周日 = bit6）；`schedule_weekday` 保留为其中最早的一天以兼容旧版本。
    #[serde(default)]
    pub schedule_weekdays: Option<i64>,
    pub schedule_day: Option<i64>,
    pub cron_expression: Option<String>,
    /// 标签（v2.1），与待办相同的规范化。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 结束日期（v2.2，`YYYY-MM-DD`，含当天）；空为不限。
    #[serde(default)]
    pub ends_on: Option<String>,
    /// 剩余提醒次数（v2.2），每次触发减一，到 0 时结束；空为不限。
    #[serde(default)]
    pub remaining_count: Option<i64>,
    /// 临时提醒时间（v2.2.4）：到点提醒一次后清空；空为没有临时提醒。
    #[serde(default)]
    pub temp_trigger: Option<String>,
    /// 临时提醒替代的那一次常规提醒的原定时间（v2.2.4）；空为不替代，只多提醒一次。
    #[serde(default)]
    pub temp_replaces: Option<String>,
    /// 新重复规则的附加参数（v3.2.0），见 [`RepeatOptions`]；空为没有。
    #[serde(default)]
    pub repeat_options: Option<RepeatOptions>,
}

/// 循环提醒的附加参数（v3.2.0，`recurring_tasks.repeat_options`，JSON 对象）。
///
/// 整个对象原样保存：本版本不认识的键（更新版本加入的参数）、类型不符的值都不丢，
/// 读写只经下面的访问方法。日、时间、周几仍在 `schedule_day` / `schedule_time` / `schedule_weekdays`。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RepeatOptions(pub serde_json::Map<String, serde_json::Value>);

impl RepeatOptions {
    /// 月（1–12）：`YEARLY` / `LUNAR_YEARLY`。
    pub const MONTH: &'static str = "month";
    /// 目标为农历闰月：`LUNAR_YEARLY`。
    pub const LEAP: &'static str = "leap";
    /// 闰月也提醒：`LUNAR_YEARLY`。
    pub const INCLUDE_LEAP: &'static str = "includeLeap";
    /// 间隔：`EVERY_N_WEEKS`（周）/ `EVERY_N_MONTHS`（月）。
    pub const INTERVAL: &'static str = "interval";
    /// 锚点：`EVERY_N_WEEKS` 为锚点周的周一 `YYYY-MM-DD`；`EVERY_N_MONTHS` 为 `YYYY-MM`。
    pub const ANCHOR: &'static str = "anchor";
    /// 提前几天再提醒一次（v3.2.0 阶段 2）：每月类、每隔几周 / 几个月、每年类模式。
    pub const ADVANCE_DAYS: &'static str = "advanceDays";
    /// 起始年份（v3.2.0 阶段 3）：每年类模式据此显示“第 N 周年”。农历按农历年计算。
    pub const SINCE_YEAR: &'static str = "sinceYear";
    /// 仅法定工作日生效（v3.2.3）：落在非工作日的那一次跳过。除工作日类模式外都可用。
    pub const WORKDAY_ONLY: &'static str = "workdayOnly";
    /// 到点生成便签待办（v3.2.8）：每次触发时新建一条当天 17:30 截止的待办。区间间隔模式不可用。
    pub const TODO_ON_TRIGGER: &'static str = "todoOnTrigger";
    /// 休息时段（v3.2.19）：`INTERVAL_RANGE`，`[{"start":"HH:mm","end":"HH:mm"}]`，期间不提醒。
    pub const REST_PERIODS: &'static str = "restPeriods";
    /// 提前提醒避开非工作日（v3.2.22）：提前的那天不是法定工作日时继续往前，挪到最近的工作日。
    /// 只认 true，只在设置了提前提醒时保留。
    pub const ADVANCE_WORKDAY: &'static str = "advanceWorkday";
    /// 本版本按模式管理的键；其他键（含后续版本新增的）原样保留。
    pub const RULE_KEYS: [&'static str; 11] = [
        Self::MONTH,
        Self::LEAP,
        Self::INCLUDE_LEAP,
        Self::INTERVAL,
        Self::ANCHOR,
        Self::ADVANCE_DAYS,
        Self::ADVANCE_WORKDAY,
        Self::SINCE_YEAR,
        Self::WORKDAY_ONLY,
        Self::TODO_ON_TRIGGER,
        Self::REST_PERIODS,
    ];

    /// 解析数据库中的 JSON 文本；不是 JSON 对象时为 None（调用方应保留原文本，见 `db` 层）。
    pub fn from_json(text: &str) -> Option<Self> {
        match serde_json::from_str::<serde_json::Value>(text).ok()? {
            serde_json::Value::Object(map) => Some(Self(map)),
            _ => None,
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::Value::Object(self.0.clone()).to_string()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// 非负整数参数；不存在或类型不符时为 None。
    pub fn get_u32(&self, key: &str) -> Option<u32> {
        self.0
            .get(key)?
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
    }

    pub fn get_bool(&self, key: &str) -> bool {
        self.0.get(key).and_then(serde_json::Value::as_bool) == Some(true)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }

    pub fn set_u32(&mut self, key: &str, value: Option<u32>) {
        match value {
            Some(value) => {
                self.0.insert(key.to_string(), value.into());
            }
            None => {
                self.0.remove(key);
            }
        }
    }

    /// `false` 不写入，保持对象简短。
    pub fn set_bool(&mut self, key: &str, value: bool) {
        if value {
            self.0.insert(key.to_string(), true.into());
        } else {
            self.0.remove(key);
        }
    }

    pub fn set_str(&mut self, key: &str, value: Option<String>) {
        match value {
            Some(value) => {
                self.0.insert(key.to_string(), value.into());
            }
            None => {
                self.0.remove(key);
            }
        }
    }

    /// 只保留 `keep` 中的规则键，其他规则键删除；不属于 [`Self::RULE_KEYS`] 的键不动。
    pub fn retain_rule_keys(&mut self, keep: &[&str]) {
        self.0.retain(|key, _| {
            keep.contains(&key.as_str()) || !Self::RULE_KEYS.contains(&key.as_str())
        });
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReminderRecord {
    pub id: String,
    pub reminder_id: String,
    pub description: String,
    #[serde(rename = "type")]
    pub reminder_type: ReminderKind,
    pub trigger_time: String,
    pub close_time: Option<String>,
    pub action: ReminderAction,
    pub updated_at: Option<String>,
    pub deleted_at: Option<String>,
}

/// 待办清单便签（v2.2.4）的窗口状态。本机设置（`settings.todo_sticky_state`，JSON），不参与同步。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TodoStickyState {
    /// 是否打开（重启应用后恢复）。
    pub open: bool,
    /// 窗口位置（逻辑像素）；空为还没有放过，按默认位置显示。
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub width: f64,
    pub height: f64,
    /// 是否锚定：置顶（v2.2.6 起不再锁定位置）。
    pub pinned: bool,
    /// 清单颜色（v2.2.5），取值同便签颜色（`STICKY_COLORS`），空字符串为默认颜色。
    pub color: String,
    /// 不显示家庭待办（v3.2.27）；缺省为显示。
    pub hide_family: bool,
}

/// 便签窗口的默认尺寸（逻辑像素，v2.2.6 起为横向长方形，此前为 284 × 280）。
pub const STICKY_NOTE_WIDTH: f64 = 420.0;
pub const STICKY_NOTE_HEIGHT: f64 = 300.0;
/// 2.2.6 之前的默认尺寸，也是 `sticky_width` / `sticky_height` 列的默认值：
/// 关闭状态下仍是这个尺寸的便签（没调整过大小）重新打开时改用新的默认尺寸。
pub const LEGACY_STICKY_NOTE_WIDTH: f64 = 284.0;
pub const LEGACY_STICKY_NOTE_HEIGHT: f64 = 280.0;
pub const STICKY_NOTE_MIN_WIDTH: f64 = 220.0;
pub const STICKY_NOTE_MIN_HEIGHT: f64 = 180.0;

/// 是否为 2.2.6 之前的默认尺寸（没有调整过大小）。
pub fn is_legacy_sticky_size(width: f64, height: f64) -> bool {
    (width - LEGACY_STICKY_NOTE_WIDTH).abs() < 0.5
        && (height - LEGACY_STICKY_NOTE_HEIGHT).abs() < 0.5
}

pub const TODO_STICKY_WIDTH: f64 = 300.0;
pub const TODO_STICKY_HEIGHT: f64 = 420.0;
pub const TODO_STICKY_MIN_WIDTH: f64 = 240.0;
pub const TODO_STICKY_MIN_HEIGHT: f64 = 220.0;

impl Default for TodoStickyState {
    fn default() -> Self {
        Self {
            open: false,
            x: None,
            y: None,
            width: TODO_STICKY_WIDTH,
            height: TODO_STICKY_HEIGHT,
            pinned: false,
            color: String::new(),
            hide_family: false,
        }
    }
}

impl TodoStickyState {
    /// 从设置列解析；空值、无法解析或数值异常的按默认处理。
    pub fn parse(value: &str) -> Self {
        let mut state: Self = serde_json::from_str(value).unwrap_or_default();
        let finite = |v: Option<f64>| v.filter(|v| v.is_finite());
        state.x = finite(state.x);
        state.y = finite(state.y);
        if state.x.is_none() || state.y.is_none() {
            state.x = None;
            state.y = None;
        }
        state.width = if state.width.is_finite() {
            state.width.max(TODO_STICKY_MIN_WIDTH)
        } else {
            TODO_STICKY_WIDTH
        };
        state.height = if state.height.is_finite() {
            state.height.max(TODO_STICKY_MIN_HEIGHT)
        } else {
            TODO_STICKY_HEIGHT
        };
        state.color = normalize_sticky_color(&state.color).unwrap_or_default();
        state
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyNote {
    pub task_id: String,
    pub title: String,
    pub note_type: String,
    pub content: String,
    pub pos_x: f64,
    pub pos_y: f64,
    pub width: f64,
    pub height: f64,
    pub is_open: bool,
    pub is_pinned: bool,
    pub created_at: String,
    pub updated_at: String,
    pub reminder_time: Option<String>,
    /// 便签颜色（v2.1），空字符串为默认颜色。
    #[serde(default)]
    pub color: String,
    /// 截止时间（v3.2.5 起在便签窗口显示）。
    #[serde(default)]
    pub due_at: Option<String>,
    /// 记事便签（v3.2.5），不进入便签集合。
    #[serde(default)]
    pub is_note: bool,
    /// 优先级 0–3（v3.2.7 起在便签窗口显示）。
    #[serde(default)]
    pub priority: i64,
    /// 加急（v3.2.7 起在便签窗口显示）。
    #[serde(default)]
    pub urgent: bool,
}

#[cfg(test)]
mod repeat_options_tests {
    use super::RepeatOptions;

    #[test]
    fn keeps_unknown_keys_and_typed_access() {
        let mut options =
            RepeatOptions::from_json(r#"{"month":3,"leap":true,"future":{"x":1},"interval":"2"}"#)
                .unwrap();
        assert_eq!(options.get_u32(RepeatOptions::MONTH), Some(3));
        assert!(options.get_bool(RepeatOptions::LEAP));
        // 类型不符时读不出来，但原样保留。
        assert_eq!(options.get_u32(RepeatOptions::INTERVAL), None);
        options.retain_rule_keys(&[RepeatOptions::MONTH]);
        assert_eq!(
            serde_json::to_value(&options).unwrap(),
            serde_json::json!({ "month": 3, "future": { "x": 1 } })
        );
        options.set_u32(RepeatOptions::MONTH, None);
        options.set_bool(RepeatOptions::INCLUDE_LEAP, false);
        assert_eq!(options.to_json(), r#"{"future":{"x":1}}"#);
        assert!(RepeatOptions::from_json("[1]").is_none());
        assert!(RepeatOptions::from_json("oops").is_none());
    }
}

#[cfg(test)]
mod reminder_offsets_tests {
    use super::*;

    #[test]
    fn normalizes_offsets() {
        assert_eq!(
            normalize_reminder_offsets(&[60, 1440, 60, 0, -5, 99_999]),
            Some(vec![1440, 60, 0])
        );
        assert_eq!(
            normalize_reminder_offsets(&[60]),
            None,
            "单个提醒点沿用 reminder_time"
        );
        assert_eq!(normalize_reminder_offsets(&[60, 60]), None);
        assert_eq!(
            normalize_reminder_offsets(&[1, 2, 3, 4, 5, 6]),
            Some(vec![6, 5, 4, 3, 2])
        );
    }

    #[test]
    fn database_round_trip() {
        assert_eq!(
            reminder_offsets_to_db(Some(&[0, 1440, 60])).as_deref(),
            Some("[1440,60,0]")
        );
        assert_eq!(reminder_offsets_to_db(Some(&[30])), None);
        assert_eq!(reminder_offsets_to_db(None), None);
        assert_eq!(
            reminder_offsets_from_db(Some("[60,1440]")),
            Some(vec![1440, 60])
        );
        assert_eq!(reminder_offsets_from_db(Some("{}")), None);
        assert_eq!(reminder_offsets_from_db(Some("[5]")), None);
        assert_eq!(reminder_offsets_from_db(None), None);
    }
}
