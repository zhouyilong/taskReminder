//! 本地接口的家庭日历工具（v3.2.27）：家庭与家人、日程与待办的查询、新增、修改、完成与删除。
//!
//! - 只在云端模式且服务端支持家庭日历时可用；由本机设置 `family_scope` 决定是否开放（默认不开放）。
//! - 数据直接读桌面端镜像（[`crate::family`]，由事件保持最新），不另建缓存；连不上服务端时照常回答并标
//!   `stale`，写入一律拒绝。
//! - 写入走与界面相同的请求，带 `X-Client-Source: local-api`（动态里标“经本地 AI”），镜像与界面随之更新。
//! - 不提供创建与解散家庭、邀请与移出成员、增改家人、恢复已删除的内容、修改提醒开关。

use std::collections::HashSet;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use task_reminder_core::family::{
    format_date, parse_date, parse_time, FamilyBoardData, FamilyCompletion, FamilyEntry,
    FamilyMutation, FamilyRule, FREQS, KIND_EVENT, KIND_TODO, OCCURRENCE_ONCE,
};
use task_reminder_core::family_rules::{self, DoneIndex};

use super::family_query::{self as q, AgendaFilter};
use super::inventory::{
    bool_arg, http_error, int_arg, parse, required, str_arg, with_staleness, Reply,
};
use super::tools::{ToolError, ToolResult};
use crate::models::FamilyScope;

const DEFAULT_DAYS: i64 = 7;
const MAX_DAYS: i64 = 92;
const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 100;

/// 当前账号与镜像内容。
#[derive(Clone, Debug, Default)]
pub struct FamilyView {
    pub cloud: bool,
    /// 服务端是否支持；还没核对过时为空。
    pub supported: Option<bool>,
    pub online: bool,
    pub user_id: String,
    pub boards: Vec<FamilyBoardData>,
}

/// 访问家庭日历的方式（正式实现见 `backend.rs`，测试用内存实现）。网络不通时返回 `Err(说明)`。
pub trait FamilyRemote: Send + Sync {
    fn view(&self) -> FamilyView;
    fn request(&self, method: &str, path: &str, body: Value) -> Result<Reply, String>;
}

pub struct FamilyTools {
    remote: Box<dyn FamilyRemote>,
}

/// 由请求 ID 得到稳定的内容 ID：同一请求重试得到同一 ID，服务端按 ID 去重。
/// 同一家庭的成员共用一份数据，因此带上账号，免得不同人的请求 ID 撞在一起。
fn stable_id(user_id: &str, space_id: &str, seed: &str) -> String {
    let digest = Sha256::digest(
        format!("task-reminder/local-api/family/{user_id}/{space_id}/{seed}").as_bytes(),
    );
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

fn text_arg<'a>(args: &'a Map<String, Value>, key: &str) -> ToolResult<Option<&'a str>> {
    Ok(str_arg(args, key)?.map(str::trim).filter(|s| !s.is_empty()))
}

fn date_value(value: &str, key: &str) -> ToolResult<NaiveDate> {
    parse_date(value).ok_or_else(|| ToolError::Invalid(format!("{key} 须为 YYYY-MM-DD 格式的日期")))
}

fn time_value(value: &str, key: &str) -> ToolResult<String> {
    parse_time(value)
        .map(|time| time.format("%H:%M").to_string())
        .ok_or_else(|| ToolError::Invalid(format!("{key} 须为 HH:mm 格式的时间")))
}

/// `event` / `todo`，也接受“日程”“待办”。
fn kind_arg(args: &Map<String, Value>) -> ToolResult<Option<&'static str>> {
    match text_arg(args, "kind")? {
        None => Ok(None),
        Some("event" | "日程") => Ok(Some(KIND_EVENT)),
        Some("todo" | "待办") => Ok(Some(KIND_TODO)),
        Some(other) => Err(ToolError::Invalid(format!(
            "kind 无效：{other}，可选：event（日程）、todo（待办）"
        ))),
    }
}

fn rule_value(value: &Value) -> ToolResult<FamilyRule> {
    let rule: FamilyRule = serde_json::from_value(value.clone()).map_err(|_| {
        ToolError::Invalid(
            "repeat 须为 { freq, interval, weekdays, until }，或 null（不重复）".to_string(),
        )
    })?;
    if !FREQS.contains(&rule.freq.as_str()) {
        return Err(ToolError::Invalid(format!(
            "repeat.freq 无效：{}，可选：{}",
            rule.freq,
            FREQS.join("、")
        )));
    }
    Ok(rule)
}

/// 标题、时间、重复、提醒等字段：新建与修改共用，只收传了的；`null` 为清除。
fn entry_fields(args: &Map<String, Value>) -> ToolResult<Map<String, Value>> {
    let mut out = Map::new();
    if let Some(kind) = kind_arg(args)? {
        out.insert("kind".into(), json!(kind));
    }
    for key in ["title", "location", "note"] {
        if let Some(text) = str_arg(args, key)? {
            out.insert(key.into(), json!(text));
        }
    }
    for key in ["startDate", "endDate", "startTime", "endTime"] {
        if !args.contains_key(key) {
            continue;
        }
        let value = match text_arg(args, key)? {
            None => Value::Null,
            Some(text) if key.ends_with("Date") => json!(format_date(date_value(text, key)?)),
            Some(text) => json!(time_value(text, key)?),
        };
        out.insert(key.into(), value);
    }
    match args.get("repeat") {
        None => {}
        Some(Value::Null) => {
            out.insert("rule".into(), Value::Null);
        }
        Some(value) => {
            out.insert("rule".into(), json!(rule_value(value)?));
        }
    }
    match args.get("reminders") {
        None | Some(Value::Null) => {}
        Some(Value::Array(values)) if values.iter().all(Value::is_i64) => {
            out.insert("reminders".into(), json!(values));
        }
        Some(_) => {
            return Err(ToolError::Invalid(
                "reminders 须为整数数组（提前的分钟数），空数组为不提醒".to_string(),
            ))
        }
    }
    Ok(out)
}

/// `people`：名称或 ID 的数组（也接受一个字符串），换成家人 ID；空数组为全家。
fn people_arg(
    args: &Map<String, Value>,
    board: &FamilyBoardData,
) -> ToolResult<Option<Vec<String>>> {
    let names: Vec<&str> = match args.get("people") {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(one)) => vec![one.as_str()],
        Some(Value::Array(values)) if values.iter().all(Value::is_string) => {
            values.iter().filter_map(Value::as_str).collect()
        }
        Some(_) => {
            return Err(ToolError::Invalid(
                "people 须为家人名称的数组，空数组为全家".to_string(),
            ))
        }
    };
    let mut ids: Vec<String> = Vec::new();
    for name in names.iter().map(|name| name.trim()) {
        if name.is_empty() || name == "全家" {
            continue;
        }
        let person = q::find_person(board, name).map_err(ToolError::Invalid)?;
        if !ids.contains(&person.id) {
            ids.push(person.id.clone());
        }
    }
    Ok(Some(ids))
}

/// 只改了开始时间、没说结束时间时，结束时间跟着移动，保持原来的时长。
fn keep_duration(entry: &FamilyEntry, patch: &mut Map<String, Value>) {
    if patch.contains_key("endTime") || patch.contains_key("endDate") || entry.end_date.is_some() {
        return;
    }
    let minutes = |text: Option<&str>| {
        text.and_then(parse_time)
            .map(|time| chrono::Timelike::num_seconds_from_midnight(&time) / 60)
    };
    let (Some(from), Some(to), Some(start)) = (
        minutes(entry.start_time.as_deref()),
        minutes(entry.end_time.as_deref()),
        minutes(patch.get("startTime").and_then(Value::as_str)),
    ) else {
        return;
    };
    let end = start + to.saturating_sub(from);
    let value = if end < 24 * 60 {
        json!(format!("{:02}:{:02}", end / 60, end % 60))
    } else {
        // 移动后会跨到第二天：去掉结束时间（按 1 小时算），不擅自变成跨天的日程。
        Value::Null
    };
    patch.insert("endTime".into(), value);
}

/// 一次调用的上下文：当前账号能看到的家庭。
struct Ctx<'a> {
    remote: &'a dyn FamilyRemote,
    view: FamilyView,
    now: NaiveDateTime,
}

impl FamilyTools {
    pub fn new(remote: Box<dyn FamilyRemote>) -> Self {
        Self { remote }
    }

    fn ready(&self, scope: FamilyScope) -> ToolResult<Ctx<'_>> {
        if scope == FamilyScope::None {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了家庭日历的访问".to_string(),
            ));
        }
        let view = self.remote.view();
        if !view.cloud {
            return Err(ToolError::Unavailable(
                "家庭日历需要云端模式并登录".to_string(),
            ));
        }
        if view.supported == Some(false) {
            return Err(ToolError::Unavailable(
                "当前服务端不支持家庭日历，请先升级服务端".to_string(),
            ));
        }
        if !view.online && view.boards.is_empty() {
            return Err(ToolError::Unavailable(
                "连不上云端，本机也没有缓存，暂时无法访问家庭日历".to_string(),
            ));
        }
        Ok(Ctx {
            remote: &*self.remote,
            view,
            now: crate::time::now(),
        })
    }

    pub fn run(
        &self,
        scope: FamilyScope,
        name: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let ctx = self.ready(scope)?;
        match name {
            "family_list_families" => Ok(ctx.families()),
            "family_get_agenda" => ctx.agenda(args),
            "family_find" => ctx.find(args),
            "family_create_entry" => ctx.create(args),
            "family_update_entry" => ctx.update(args),
            "family_complete_todo" => ctx.complete(args),
            "family_delete_entry" => ctx.delete(args),
            _ => Err(ToolError::NotFound(format!("没有这个工具：{}", name))),
        }
    }

    /// `get_agenda` 附带的家庭内容：只含与自己有关、没完成的，外加之前逾期的待办。用不了时返回空。
    pub fn own_agenda(
        &self,
        scope: FamilyScope,
        from: NaiveDate,
        days: i64,
    ) -> Option<(Vec<Value>, bool)> {
        let ctx = self.ready(scope).ok()?;
        let boards: Vec<_> = ctx.view.boards.iter().collect();
        let filter = AgendaFilter {
            done: Some(false),
            ..Default::default()
        };
        let agenda = q::agenda(
            &boards,
            &ctx.view.user_id,
            from,
            from + Duration::days(days - 1),
            &filter,
            ctx.now,
        );
        let items = agenda
            .overdue
            .into_iter()
            .chain(agenda.items)
            .filter(|item| item["mine"] == true)
            .collect();
        Some((items, !ctx.view.online))
    }
}

impl Ctx<'_> {
    // ---------- 查询 ----------

    fn reply(&self, value: Value) -> Value {
        with_staleness(value, !self.view.online, "")
    }

    fn families(&self) -> Value {
        self.reply(json!({
            "families": self.view.boards.iter().map(q::family_json).collect::<Vec<_>>(),
        }))
    }

    /// 读取时的家庭：省略为全部。
    fn boards(&self, args: &Map<String, Value>) -> ToolResult<Vec<&FamilyBoardData>> {
        match text_arg(args, "family")? {
            None => Ok(self.view.boards.iter().collect()),
            Some(wanted) => q::find_family(&self.view.boards, wanted)
                .map(|board| vec![board])
                .map_err(ToolError::NotFound),
        }
    }

    /// 新增时的家庭：省略且只有一个时用它。
    fn board_to_write(&self, args: &Map<String, Value>) -> ToolResult<&FamilyBoardData> {
        if let Some(wanted) = text_arg(args, "family")? {
            return q::find_family(&self.view.boards, wanted).map_err(ToolError::NotFound);
        }
        match self.view.boards.as_slice() {
            [board] => Ok(board),
            [] => Err(ToolError::NotFound(
                "还没有加入家庭，请让用户先在“家庭日历”里创建或接受邀请".to_string(),
            )),
            boards => Err(ToolError::Invalid(format!(
                "你在 {} 个家庭里，请用 family 指明是哪个：{}",
                boards.len(),
                boards
                    .iter()
                    .map(|board| board.space_name.as_str())
                    .collect::<Vec<_>>()
                    .join("、")
            ))),
        }
    }

    fn agenda(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let from = match text_arg(args, "startDate")? {
            Some(text) => date_value(text, "startDate")?,
            None => self.now.date(),
        };
        let days = int_arg(args, "days")?.unwrap_or(DEFAULT_DAYS);
        if !(1..=MAX_DAYS).contains(&days) {
            return Err(ToolError::Invalid(format!(
                "days 需在 1 到 {MAX_DAYS} 之间"
            )));
        }
        let to = from + Duration::days(days - 1);
        let mut boards = self.boards(args)?;
        let mut filter = AgendaFilter {
            kind: kind_arg(args)?,
            done: bool_arg(args, "done")?,
            people: None,
        };
        if let Some(name) = text_arg(args, "person")? {
            // 每个家庭里各有一份家人名单，只看有这个人的家庭。
            let mut ids = HashSet::new();
            let mut problem = None;
            boards.retain(|board| match q::find_person(board, name) {
                Ok(person) => ids.insert(person.id.clone()),
                Err(message) => {
                    problem.get_or_insert(message);
                    false
                }
            });
            if ids.is_empty() {
                return Err(ToolError::NotFound(
                    problem.unwrap_or_else(|| "还没有加入家庭".to_string()),
                ));
            }
            filter.people = Some(ids);
        }
        let agenda = q::agenda(&boards, &self.view.user_id, from, to, &filter, self.now);
        Ok(self.reply(json!({
            "from": format_date(from),
            "until": format_date(to),
            "now": crate::time::format_datetime(&self.now),
            "items": agenda.items,
            "overdueTodos": agenda.overdue,
            "undatedTodos": agenda.undated,
        })))
    }

    fn find(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let boards = self.boards(args)?;
        let limit = int_arg(args, "limit")?
            .unwrap_or(DEFAULT_LIMIT)
            .clamp(1, MAX_LIMIT) as usize;
        let query = text_arg(args, "query")?.unwrap_or_default();
        let found = q::find(&boards, query, kind_arg(args)?, self.now);
        Ok(self.reply(json!({
            "total": found.len(),
            "entries": found.into_iter().take(limit).map(|(_, _, value)| value).collect::<Vec<_>>(),
        })))
    }

    // ---------- 写入 ----------

    fn request(&self, method: &str, path: &str, body: Value) -> ToolResult<Reply> {
        let offline =
            || ToolError::Unavailable("连不上云端，现在不能修改家庭日历，请联网后再试".to_string());
        if !self.view.online {
            return Err(offline());
        }
        self.remote
            .request(method, path, body)
            .map_err(|_| offline())
    }

    fn write(&self, method: &str, path: &str, body: Value) -> ToolResult<FamilyMutation> {
        let reply = self.request(method, path, body)?;
        if !(200..300).contains(&reply.status) {
            return Err(match reply.body.get("code").and_then(Value::as_str) {
                Some("NOTE_CONFLICT") => ToolError::Conflict(
                    "备注刚被别人改过，请用 family_find 重新读取后，在新内容的基础上再改"
                        .to_string(),
                ),
                _ => http_error(&reply),
            });
        }
        parse(reply.body)
    }

    fn entry(&self, args: &Map<String, Value>) -> ToolResult<(&FamilyBoardData, &FamilyEntry)> {
        let id = required(args, "id")?;
        self.view
            .boards
            .iter()
            .find_map(|board| {
                let entry = board.entries.iter().find(|entry| entry.id == id)?;
                Some((board, entry))
            })
            .ok_or_else(|| {
                ToolError::NotFound(
                    "没有这条家庭内容（可能已被删除），请用 family_find 查找".to_string(),
                )
            })
    }

    /// 重复内容的某一次；不是现有的一次时报错。
    fn occurrence(&self, args: &Map<String, Value>, entry: &FamilyEntry) -> ToolResult<String> {
        let Some(text) = text_arg(args, "occurrence")? else {
            return Err(ToolError::Invalid(
                "这条内容是重复的，请用 occurrence 指明是哪一天的那次（YYYY-MM-DD，见 family_get_agenda）"
                    .to_string(),
            ));
        };
        let key = format_date(date_value(text, "occurrence")?);
        if !family_rules::is_occurrence(entry, &key) {
            return Err(ToolError::Invalid(format!(
                "“{}”在 {key} 没有这一次，请用 family_get_agenda 确认日期",
                entry.title
            )));
        }
        Ok(key)
    }

    /// 重复内容必须指明范围；不重复的忽略。
    fn scope<'a>(
        &self,
        args: &'a Map<String, Value>,
        entry: &FamilyEntry,
        allowed: &[&str],
    ) -> ToolResult<Option<&'a str>> {
        if !entry.is_repeating() {
            return Ok(None);
        }
        match text_arg(args, "scope")? {
            Some(scope) if allowed.contains(&scope) => Ok(Some(scope)),
            _ => Err(ToolError::Invalid(format!(
                "“{}”是重复的，请先向用户确认范围，再用 scope 指明（{}）",
                entry.title,
                allowed.join(" / ")
            ))),
        }
    }

    /// 写入后的完整内容。`board` 的家人名单用写入前的，这里的写入不会改动它。
    fn saved(&self, board: &FamilyBoardData, mutation: &FamilyMutation, id: &str) -> Value {
        match mutation.entries.iter().find(|entry| entry.id == id) {
            Some(entry) => q::entry_json(board, entry, self.now),
            None => json!({ "id": id }),
        }
    }

    fn create(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let board = self.board_to_write(args)?;
        required(args, "title")?;
        let mut body = entry_fields(args)?;
        if !body.contains_key("kind") {
            return Err(ToolError::Invalid(
                "请用 kind 指明是 event（日程）还是 todo（待办）".to_string(),
            ));
        }
        if let Some(people) = people_arg(args, board)? {
            body.insert("people".into(), json!(people));
        }
        let id = match text_arg(args, "requestId")? {
            Some(seed) => stable_id(&self.view.user_id, &board.space_id, seed),
            None => uuid::Uuid::new_v4().to_string(),
        };
        body.insert("id".into(), json!(id));
        let path = format!("family/spaces/{}/entries", board.space_id);
        let mutation = self.write("POST", &path, Value::Object(body))?;
        Ok(self.saved(board, &mutation, &id))
    }

    fn update(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let (board, entry) = self.entry(args)?;
        let mut patch = entry_fields(args)?;
        if let Some(people) = people_arg(args, board)? {
            patch.insert("people".into(), json!(people));
        }
        if patch.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        if patch.contains_key("note") {
            let rev = int_arg(args, "noteRev")?.ok_or_else(|| {
                ToolError::Invalid(
                    "修改备注时要带 noteRev（先用 family_find 读取当前的备注与 noteRev）"
                        .to_string(),
                )
            })?;
            patch.insert("noteRev".into(), json!(rev));
        }
        keep_duration(entry, &mut patch);
        let base = format!("family/spaces/{}/entries/{}", board.space_id, entry.id);
        if self.scope(args, entry, &["one", "all"])? == Some("one") {
            if patch.contains_key("rule") {
                return Err(ToolError::Invalid(
                    "只改这一次时不能改重复规则；要改规则请用 scope=all".to_string(),
                ));
            }
            let occurrence = self.occurrence(args, entry)?;
            let id = uuid::Uuid::new_v4().to_string();
            let body = json!({ "occurrence": occurrence, "id": id, "patch": patch });
            let mutation = self.write("POST", &format!("{base}/split"), body)?;
            let mut value = self.saved(board, &mutation, &id);
            value["notice"] =
                json!("只改了这一次：它已成为一条单独的内容（新的 id），其余各次不变");
            return Ok(value);
        }
        let mutation = self.write("PATCH", &base, Value::Object(patch))?;
        Ok(self.saved(board, &mutation, &entry.id))
    }

    fn complete(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let (board, entry) = self.entry(args)?;
        if !entry.is_todo() {
            return Err(ToolError::Invalid(format!(
                "“{}”是日程，只有待办可以标记完成",
                entry.title
            )));
        }
        let done = bool_arg(args, "done")?.unwrap_or(true);
        let occurrence = if entry.is_repeating() {
            self.occurrence(args, entry)?
        } else {
            OCCURRENCE_ONCE.to_string()
        };
        let path = format!(
            "family/spaces/{}/entries/{}/complete",
            board.space_id, entry.id
        );
        let mutation = self.write(
            "POST",
            &path,
            json!({ "occurrence": occurrence, "done": done }),
        )?;
        let mut value = json!({
            "id": entry.id,
            "family": board.space_name,
            "title": entry.title,
            "occurrence": occurrence,
            "done": done,
        });
        if entry.is_repeating() {
            // 下一次要做的：把刚写入的这一次算进去。
            let mut rows: Vec<FamilyCompletion> = board
                .completions
                .iter()
                .filter(|row| !(row.entry_id == entry.id && row.occurrence == occurrence))
                .cloned()
                .collect();
            rows.extend(mutation.completions);
            let index = DoneIndex::new(&rows);
            let next = family_rules::current_todo(
                entry,
                |key| index.is_done(&entry.id, key),
                self.now.date(),
            );
            value["next"] = json!(next.map(|state| state.key));
        }
        Ok(value)
    }

    fn delete(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let (board, entry) = self.entry(args)?;
        let scope = self
            .scope(args, entry, &["one", "after", "all"])?
            .unwrap_or("all");
        let mut body = json!({ "scope": scope });
        let mut value = json!({
            "id": entry.id,
            "family": board.space_name,
            "title": entry.title,
            "scope": scope,
            "deleted": true,
            "notice": "可以在家庭日历里恢复：整条内容在“最近删除”里保留 30 天",
        });
        if scope != "all" {
            let occurrence = self.occurrence(args, entry)?;
            body["occurrence"] = json!(occurrence);
            value["occurrence"] = json!(occurrence);
            value["notice"] = json!(if scope == "one" {
                "只删了这一次，其余各次不变"
            } else {
                "已删除这一次及以后，之前的保留"
            });
        }
        let path = format!(
            "family/spaces/{}/entries/{}/delete",
            board.space_id, entry.id
        );
        self.write("POST", &path, body)?;
        Ok(value)
    }
}

/// 调用记录里的对象：家庭与标题，不记搜索词与备注。
pub fn call_target(args: &Value, result: Option<&Value>) -> String {
    let pick = |key: &str| {
        result
            .and_then(|value| value.get(key))
            .or_else(|| args.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    [pick("family"), pick("title")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::family::mirror::tests::{board, daily, done, entry};
    use std::sync::{Arc, Mutex};

    type Calls = Arc<Mutex<Vec<(String, String, Value)>>>;

    #[derive(Clone, Default)]
    struct FakeRemote {
        view: Arc<Mutex<FamilyView>>,
        reply: Arc<Mutex<Option<Reply>>>,
        calls: Calls,
    }

    impl FamilyRemote for FakeRemote {
        fn view(&self) -> FamilyView {
            self.view.lock().unwrap().clone()
        }

        fn request(&self, method: &str, path: &str, body: Value) -> Result<Reply, String> {
            self.calls
                .lock()
                .unwrap()
                .push((method.into(), path.into(), body.clone()));
            if let Some(reply) = self.reply.lock().unwrap().clone() {
                return Ok(reply);
            }
            let mut mutation = json!({ "seq": 6, "people": [], "entries": [], "completions": [] });
            if method == "POST" && path.ends_with("/entries") {
                let mut added = entry(body["id"].as_str().unwrap(), "todo", None, None);
                added.kind = body["kind"].as_str().unwrap().into();
                added.title = body["title"].as_str().unwrap().into();
                added.start_date = body["startDate"].as_str().map(Into::into);
                added.people = serde_json::from_value(body["people"].clone()).unwrap_or_default();
                added.reminders = vec![30];
                mutation["entries"] = json!([added]);
            }
            Ok(Reply {
                status: 200,
                body: mutation,
            })
        }
    }

    fn setup() -> (FamilyTools, FakeRemote, crate::time::FixedNow) {
        let now = crate::time::fix_now("2027-01-05T12:00:00");
        let mut class = daily(entry(
            "class",
            KIND_EVENT,
            Some("2027-01-01"),
            Some("17:00"),
        ));
        class.end_time = Some("18:30".into());
        let mut home = board(vec![
            class,
            daily(entry("trash", KIND_TODO, Some("2027-01-01"), None)),
            entry("bill", KIND_TODO, Some("2027-01-03"), None),
            entry("trip", KIND_EVENT, Some("2027-01-06"), None),
        ]);
        home.completions = vec![done("trash", "2027-01-04", 4)];
        let remote = FakeRemote::default();
        *remote.view.lock().unwrap() = FamilyView {
            cloud: true,
            supported: Some(true),
            online: true,
            user_id: "u-dad".into(),
            boards: vec![home],
        };
        (FamilyTools::new(Box::new(remote.clone())), remote, now)
    }

    fn call(tools: &FamilyTools, name: &str, args: Value) -> ToolResult<Value> {
        tools.run(FamilyScope::All, name, args.as_object().unwrap())
    }

    fn last(remote: &FakeRemote) -> (String, String, Value) {
        remote.calls.lock().unwrap().last().cloned().unwrap()
    }

    #[test]
    fn needs_scope_cloud_and_server_support() {
        let (tools, remote, _now) = setup();
        let err = tools
            .run(FamilyScope::None, "family_find", &Map::new())
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");
        remote.view.lock().unwrap().supported = Some(false);
        let err = call(&tools, "family_find", json!({})).unwrap_err();
        assert!(err.message().contains("升级服务端"));
        remote.view.lock().unwrap().cloud = false;
        let err = call(&tools, "family_find", json!({})).unwrap_err();
        assert!(err.message().contains("云端模式"));
        assert!(tools
            .own_agenda(FamilyScope::All, crate::time::now().date(), 1)
            .is_none());
    }

    #[test]
    fn offline_answers_from_the_mirror_but_refuses_writes() {
        let (tools, remote, _now) = setup();
        remote.view.lock().unwrap().online = false;
        let found = call(&tools, "family_find", json!({ "query": "bill" })).unwrap();
        assert_eq!(found["total"], 1);
        assert_eq!(found["stale"], true);
        let err = call(&tools, "family_complete_todo", json!({ "id": "bill" })).unwrap_err();
        assert_eq!(err.code(), "unavailable");
        assert!(remote.calls.lock().unwrap().is_empty());
        remote.view.lock().unwrap().boards.clear();
        let err = call(&tools, "family_list_families", json!({})).unwrap_err();
        assert!(err.message().contains("没有缓存"));
    }

    #[test]
    fn create_matches_people_and_reports_who_is_reminded() {
        let (tools, remote, _now) = setup();
        let args = json!({
            "kind": "日程", "title": "看牙", "startDate": "2027-01-09", "startTime": "15:00",
            "people": ["我", "kid"], "requestId": "r1",
        });
        let created = call(&tools, "family_create_entry", args.clone()).unwrap();
        let (method, path, body) = last(&remote);
        assert_eq!(
            (method.as_str(), path.as_str()),
            ("POST", "family/spaces/home/entries")
        );
        assert_eq!(body["kind"], "event");
        assert_eq!(body["people"], json!(["dad", "kid"]));
        assert_eq!(created["reminds"], json!(["我"]));
        // 同一 requestId 得到同一 ID，换一个账号则不同。
        call(&tools, "family_create_entry", args.clone()).unwrap();
        assert_eq!(last(&remote).2["id"], body["id"]);
        remote.view.lock().unwrap().user_id = "u-mom".into();
        call(&tools, "family_create_entry", args).unwrap();
        assert_ne!(last(&remote).2["id"], body["id"]);

        let before = remote.calls.lock().unwrap().len();
        for (args, expected) in [
            (json!({ "title": "x" }), "kind"),
            (
                json!({ "kind": "todo", "title": "x", "people": ["外婆"] }),
                "没有叫“外婆”的家人",
            ),
            (
                json!({ "kind": "todo", "title": "x", "startDate": "周六" }),
                "YYYY-MM-DD",
            ),
            (
                json!({ "kind": "todo", "title": "x", "repeat": { "freq": "hourly" } }),
                "repeat.freq",
            ),
        ] {
            let err = call(&tools, "family_create_entry", args).unwrap_err();
            assert_eq!(err.code(), "invalid");
            assert!(err.message().contains(expected), "{}", err.message());
        }
        assert_eq!(remote.calls.lock().unwrap().len(), before);
    }

    #[test]
    fn several_families_must_be_named_when_writing() {
        let (tools, remote, _now) = setup();
        let mut other = board(vec![entry("cake", KIND_TODO, None, None)]);
        other.space_id = "grandma".into();
        other.space_name = "外婆家".into();
        remote.view.lock().unwrap().boards.push(other);
        let args = json!({ "kind": "todo", "title": "买菜" });
        let err = call(&tools, "family_create_entry", args).unwrap_err();
        assert!(err.message().contains("我家、外婆家"));
        let args = json!({ "kind": "todo", "title": "买菜", "family": "外婆家" });
        call(&tools, "family_create_entry", args).unwrap();
        assert_eq!(last(&remote).1, "family/spaces/grandma/entries");
        let all = call(&tools, "family_find", json!({})).unwrap();
        assert_eq!(all["total"], 5);
        let one = call(&tools, "family_find", json!({ "family": "外婆家" })).unwrap();
        assert_eq!(one["total"], 1);
    }

    #[test]
    fn repeating_entries_need_a_scope() {
        let (tools, remote, _now) = setup();
        let update = |args: Value| call(&tools, "family_update_entry", args);
        let err = update(json!({ "id": "class", "startTime": "18:00" })).unwrap_err();
        assert!(err.message().contains("one / all"), "{}", err.message());
        let err =
            update(json!({ "id": "class", "startTime": "18:00", "scope": "one" })).unwrap_err();
        assert!(err.message().contains("occurrence"));
        let err = update(json!({
            "id": "class", "startTime": "18:00", "scope": "one", "occurrence": "2026-12-31"
        }))
        .unwrap_err();
        assert!(err.message().contains("没有这一次"));
        assert!(remote.calls.lock().unwrap().is_empty());

        // 只改开始时间：结束时间跟着移动。
        update(json!({
            "id": "class", "startTime": "18:00", "scope": "one", "occurrence": "2027-01-06"
        }))
        .unwrap();
        let (_, path, body) = last(&remote);
        assert_eq!(path, "family/spaces/home/entries/class/split");
        assert_eq!(body["occurrence"], "2027-01-06");
        assert_eq!(
            body["patch"],
            json!({ "startTime": "18:00", "endTime": "19:30" })
        );
        update(json!({ "id": "class", "location": "体育馆", "scope": "all" })).unwrap();
        let (method, path, body) = last(&remote);
        assert_eq!(
            (method.as_str(), path.as_str()),
            ("PATCH", "family/spaces/home/entries/class")
        );
        assert_eq!(body, json!({ "location": "体育馆" }));
        // 不重复的不需要。
        update(json!({ "id": "trip", "startDate": "2027-01-07", "people": [] })).unwrap();
        assert_eq!(
            last(&remote).2,
            json!({ "startDate": "2027-01-07", "people": [] })
        );

        let delete = |args: Value| call(&tools, "family_delete_entry", args);
        assert!(delete(json!({ "id": "class" }))
            .unwrap_err()
            .message()
            .contains("one / after / all"));
        delete(json!({ "id": "class", "scope": "after", "occurrence": "2027-01-06" })).unwrap();
        assert_eq!(
            last(&remote).2,
            json!({ "scope": "after", "occurrence": "2027-01-06" })
        );
        delete(json!({ "id": "trip" })).unwrap();
        assert_eq!(last(&remote).2, json!({ "scope": "all" }));
    }

    #[test]
    fn notes_need_the_revision_they_are_based_on() {
        let (tools, remote, _now) = setup();
        let err = call(
            &tools,
            "family_update_entry",
            json!({ "id": "bill", "note": "户号" }),
        )
        .unwrap_err();
        assert!(err.message().contains("noteRev"));
        *remote.reply.lock().unwrap() = Some(Reply {
            status: 409,
            body: json!({ "code": "NOTE_CONFLICT", "message": "备注刚被别人改过" }),
        });
        let args = json!({ "id": "bill", "note": "户号", "noteRev": 0 });
        let err = call(&tools, "family_update_entry", args).unwrap_err();
        assert_eq!(err.code(), "conflict");
        assert!(err.message().contains("重新读取"));
    }

    #[test]
    fn completing_a_repeating_todo_needs_the_occurrence() {
        let (tools, remote, _now) = setup();
        let complete = |args: Value| call(&tools, "family_complete_todo", args);
        assert!(complete(json!({ "id": "trash" }))
            .unwrap_err()
            .message()
            .contains("occurrence"));
        assert!(complete(json!({ "id": "trip" }))
            .unwrap_err()
            .message()
            .contains("日程"));
        complete(json!({ "id": "bill" })).unwrap();
        assert_eq!(
            last(&remote).2,
            json!({ "occurrence": "once", "done": true })
        );
        *remote.reply.lock().unwrap() = Some(Reply {
            status: 200,
            body: json!({ "seq": 6, "completions": [done("trash", "2027-01-05", 6)] }),
        });
        let value = complete(json!({ "id": "trash", "occurrence": "2027-01-05" })).unwrap();
        assert_eq!(value["next"], "2027-01-06");
    }

    #[test]
    fn agenda_checks_its_range_and_the_person() {
        let (tools, _, _now) = setup();
        let agenda = |args: Value| call(&tools, "family_get_agenda", args);
        let value = agenda(json!({ "days": "2" })).unwrap();
        assert_eq!(
            (&value["from"], &value["until"]),
            (&json!("2027-01-05"), &json!("2027-01-06"))
        );
        assert_eq!(value["items"].as_array().unwrap().len(), 5);
        assert_eq!(value["overdueTodos"][0]["id"], "bill");
        assert!(agenda(json!({ "days": 93 })).is_err());
        assert!(agenda(json!({ "person": "kid" })).unwrap()["items"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            agenda(json!({ "person": "外婆" })).unwrap_err().code(),
            "not_found"
        );
    }

    #[test]
    fn own_agenda_keeps_only_what_concerns_me() {
        let (tools, remote, _now) = setup();
        remote.view.lock().unwrap().boards[0].entries[3].people = vec!["mom".into()];
        let (items, stale) = tools
            .own_agenda(FamilyScope::All, crate::time::now().date(), 2)
            .unwrap();
        let ids: Vec<_> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["bill", "trash", "class", "trash", "class"]);
        assert!(!stale);
    }

    #[test]
    fn call_records_never_contain_searches_or_notes() {
        assert_eq!(call_target(&json!({ "query": "体检报告" }), None), "");
        assert_eq!(
            call_target(
                &json!({ "id": "a", "note": "密码 123" }),
                Some(&json!({ "family": "我家", "title": "交电费" }))
            ),
            "我家 · 交电费"
        );
    }
}
