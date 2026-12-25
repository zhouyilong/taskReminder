//! 本地接口的阅读成长工具（v3.2.15）：读者、概况、书架、阅读记录、计划进度与年度统计，
//! 以及（允许修改时）记阅读、加书 / 改书、建计划 / 改计划，（允许删除时）删阅读记录。
//!
//! - 只在云端模式且服务端支持阅读成长时可用；能访问哪些读者由本机设置 `reading_scope` 决定。
//! - 数据来自内存镜像：每次调用先取读者列表（很小，带每位读者的版本号），版本变了才重新拉该读者的快照；
//!   连不上服务端时用镜像里已有的数据回答并标 `stale`，写入一律拒绝。
//! - 写入走与界面相同的服务端接口，带 `X-Client-Source: local-api`（服务端在动态里标“经本地 AI”）。
//! - 书和计划在服务端是直接删除（不进回收站），不提供删除工具；只能删阅读记录。

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use task_reminder_core::reading::{
    ReaderSnapshot, ReadingBook, ReadingLog, ReadingLogPage, ReadingMutation, ReadingPlan,
    ReadingReader, ReadingReaderList, MAX_MINUTES, READER_SELF, ROLE_OWNER,
};

use super::inventory::{
    bool_arg, http_error, int_arg, parse, required, str_arg, with_staleness, RemoteStatus, Reply,
};
use super::reading_query::{self as q, BookMatch};
use super::tools::{ToolError, ToolResult};
use crate::models::ReadingScope;

const DEFAULT_BOOK_LIMIT: usize = 50;
const DEFAULT_LOG_LIMIT: usize = 50;
const MAX_LIST_LIMIT: usize = 200;
/// 查询阅读记录时最多往前补取几年（快照只带近 400 天）。
const MAX_LOG_YEARS: i32 = 5;
const RECENT_LOGS: usize = 10;

/// 访问阅读成长服务端的方式（正式实现见 `backend.rs`，测试用内存实现）。网络不通时返回 `Err(说明)`。
pub trait ReadingRemote: Send + Sync {
    fn status(&self) -> RemoteStatus;
    fn request(&self, method: &str, path: &str, body: Option<Value>) -> Result<Reply, String>;
    /// 写入成功后通知界面（已打开的阅读成长立即刷新）。
    fn changed(&self, reader_id: &str, version: i64);
}

pub struct ReadingTools {
    remote: Box<dyn ReadingRemote>,
    cache: Mutex<Cache>,
}

#[derive(Default)]
struct Cache {
    user_id: String,
    readers: Option<(Vec<ReadingReader>, String)>,
    /// 读者 ID → (快照, 同步时间)。
    snapshots: HashMap<String, (ReaderSnapshot, String)>,
    /// (读者 ID, 年份) → (读者版本号, 当年的记录)。
    years: HashMap<(String, i32), (i64, Vec<ReadingLog>)>,
}

/// 一位读者的数据（来自镜像）。
struct View {
    reader: ReadingReader,
    snap: ReaderSnapshot,
    stale: bool,
    synced_at: String,
}

fn offline(detail: &str) -> ToolError {
    ToolError::Unavailable(format!("连不上云端，暂时无法访问阅读成长（{}）", detail))
}

fn today() -> String {
    q::ymd(crate::time::now().date())
}

/// 由请求 ID 得到稳定的记录 ID：同一请求重试得到同一 ID，服务端按 ID 去重。
fn stable_uuid(kind: &str, reader_id: &str, seed: &str) -> String {
    let digest = Sha256::digest(
        format!("task-reminder/local-api/reading/{kind}/{reader_id}/{seed}").as_bytes(),
    );
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

fn new_id(kind: &str, reader_id: &str, args: &Map<String, Value>) -> ToolResult<String> {
    Ok(
        match str_arg(args, "requestId")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(seed) => stable_uuid(kind, reader_id, seed),
            None => uuid::Uuid::new_v4().to_string(),
        },
    )
}

fn date_arg(args: &Map<String, Value>, key: &str) -> ToolResult<Option<String>> {
    match str_arg(args, key)?.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(value) => q::parse_ymd(value)
            .map(|d| Some(q::ymd(d)))
            .ok_or_else(|| ToolError::Invalid(format!("{key} 须为 YYYY-MM-DD 格式的日期"))),
    }
}

/// 可清除的字段：省略为不改，`null`（或空字符串）为清除。返回 None 表示省略。
fn clearable<'a>(args: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    args.get(key)
}

fn labeled(table: &[(&'static str, &str)], value: &str, what: &str) -> ToolResult<&'static str> {
    q::key_of(table, value).ok_or_else(|| {
        let options: Vec<String> = table.iter().map(|(k, l)| format!("{l}（{k}）")).collect();
        ToolError::Invalid(format!("{what}无效：{value}，可选：{}", options.join("、")))
    })
}

fn role_label(role: &str) -> &'static str {
    if role == ROLE_OWNER {
        "所有人"
    } else {
        "共同管理人"
    }
}

fn sorted_logs(mut logs: Vec<ReadingLog>) -> Vec<ReadingLog> {
    logs.sort_by(|a, b| {
        b.read_on
            .cmp(&a.read_on)
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    logs
}

impl ReadingTools {
    pub fn new(remote: Box<dyn ReadingRemote>) -> Self {
        Self {
            remote,
            cache: Mutex::new(Cache::default()),
        }
    }

    fn cache(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 检查运行条件；账号变了就清空镜像。返回本人 ID。
    fn ready(&self, scope: ReadingScope) -> ToolResult<String> {
        if scope == ReadingScope::None {
            return Err(ToolError::Forbidden(
                "已在“设置 → AI 与本地接口”中关闭了阅读成长的访问".to_string(),
            ));
        }
        let status = self.remote.status();
        if !status.cloud {
            return Err(ToolError::Unavailable(
                "阅读成长需要云端模式并登录".to_string(),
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
                "当前服务端版本不支持阅读成长".to_string(),
            ));
        }
        Ok(status.user_id)
    }

    pub fn run(
        &self,
        scope: ReadingScope,
        name: &str,
        args: &Map<String, Value>,
    ) -> ToolResult<Value> {
        let me = self.ready(scope)?;
        let ctx = Ctx {
            tools: self,
            scope,
            me: &me,
        };
        match name {
            "reading_list_readers" => ctx.list_readers(),
            "reading_overview" => ctx.overview(args),
            "reading_list_books" => ctx.list_books(args),
            "reading_list_logs" => ctx.list_logs(args),
            "reading_list_plans" => ctx.list_plans(args),
            "reading_stats" => ctx.stats(args),
            "reading_add_log" => ctx.add_log(args),
            "reading_update_log" => ctx.update_log(args),
            "reading_delete_log" => ctx.delete_log(args),
            "reading_add_book" => ctx.add_book(args),
            "reading_update_book" => ctx.update_book(args),
            "reading_create_plan" => ctx.create_plan(args),
            "reading_update_plan" => ctx.update_plan(args),
            _ => Err(ToolError::NotFound(format!("没有这个工具：{}", name))),
        }
    }
}

/// 一次工具调用的上下文。
struct Ctx<'a> {
    tools: &'a ReadingTools,
    scope: ReadingScope,
    me: &'a str,
}

impl Ctx<'_> {
    // ---------- 数据 ----------

    /// 能访问的读者（按范围过滤）；连不上时用上次的列表。
    fn readers(&self) -> ToolResult<(Vec<ReadingReader>, bool, String)> {
        let t = self.tools;
        let (readers, stale, synced_at) = match t.remote.request("GET", "reading/readers", None) {
            Ok(reply) if (200..300).contains(&reply.status) => {
                let list: ReadingReaderList = parse(reply.body)?;
                let now = crate::time::now_string();
                t.cache().readers = Some((list.readers.clone(), now.clone()));
                (list.readers, false, now)
            }
            Ok(reply) => return Err(http_error(&reply)),
            Err(detail) => match t.cache().readers.clone() {
                Some((readers, at)) => (readers, true, at),
                None => return Err(offline(&detail)),
            },
        };
        let allowed = readers
            .into_iter()
            .filter(|r| self.scope == ReadingScope::All || self.is_me(r))
            .collect();
        Ok((allowed, stale, synced_at))
    }

    fn is_me(&self, reader: &ReadingReader) -> bool {
        reader.kind == READER_SELF && reader.self_user_id.as_deref() == Some(self.me)
    }

    /// `readerId`：省略或 `me` 为本人；也接受读者名称（须唯一）。
    fn reader(&self, args: &Map<String, Value>) -> ToolResult<(ReadingReader, bool)> {
        let (readers, stale, _) = self.readers()?;
        let wanted = str_arg(args, "readerId")?
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let found = match wanted {
            None | Some("me") | Some("我") => readers.iter().find(|r| self.is_me(r)),
            Some(key) => readers.iter().find(|r| r.id == key).or_else(|| {
                let named: Vec<_> = readers.iter().filter(|r| r.name == key).collect();
                (named.len() == 1).then(|| named[0])
            }),
        };
        match found {
            Some(reader) => Ok((reader.clone(), stale)),
            None => {
                let names: Vec<String> = readers
                    .iter()
                    .map(|r| format!("{}（{}）", r.name, r.id))
                    .collect();
                Err(ToolError::NotFound(format!(
                    "没有这位读者或无权访问{}。可访问的读者：{}",
                    wanted.map(|w| format!("：{w}")).unwrap_or_default(),
                    if names.is_empty() {
                        "无".to_string()
                    } else {
                        names.join("、")
                    }
                )))
            }
        }
    }

    /// 取读者快照：镜像里版本相同就直接用，否则重新拉；连不上时用镜像（标 stale）。
    fn view(&self, reader: &ReadingReader, list_stale: bool) -> ToolResult<View> {
        let t = self.tools;
        let cached = t.cache().snapshots.get(&reader.id).cloned();
        if let Some((snap, at)) = &cached {
            if list_stale || snap.reader.version == reader.version {
                return Ok(View {
                    reader: reader.clone(),
                    snap: snap.clone(),
                    stale: list_stale,
                    synced_at: at.clone(),
                });
            }
        }
        match t.remote.request(
            "GET",
            &format!("reading/readers/{}/snapshot", reader.id),
            None,
        ) {
            Ok(reply) if (200..300).contains(&reply.status) => {
                let snap: ReaderSnapshot = parse(reply.body)?;
                let now = crate::time::now_string();
                t.cache()
                    .snapshots
                    .insert(reader.id.clone(), (snap.clone(), now.clone()));
                Ok(View {
                    reader: snap.reader.clone(),
                    snap,
                    stale: false,
                    synced_at: now,
                })
            }
            Ok(reply) => {
                if reply.status == 404 {
                    t.cache().snapshots.remove(&reader.id);
                }
                Err(http_error(&reply))
            }
            Err(detail) => match cached {
                Some((snap, at)) => Ok(View {
                    reader: reader.clone(),
                    snap,
                    stale: true,
                    synced_at: at,
                }),
                None => Err(offline(&detail)),
            },
        }
    }

    fn reader_view(&self, args: &Map<String, Value>) -> ToolResult<View> {
        let (reader, stale) = self.reader(args)?;
        self.view(&reader, stale)
    }

    /// 某段日期内的阅读记录：快照里没有的（早于 `logs_since`）按年份补取。
    fn logs_between(&self, view: &View, from: &str, to: &str) -> ToolResult<Vec<ReadingLog>> {
        let since = view.snap.logs_since.as_str();
        let mut logs: Vec<ReadingLog> = view
            .snap
            .logs
            .iter()
            .filter(|l| l.read_on.as_str() >= from && l.read_on.as_str() <= to)
            .cloned()
            .collect();
        if from >= since || since.is_empty() {
            return Ok(logs);
        }
        let first: i32 = from.get(..4).and_then(|y| y.parse().ok()).unwrap_or(0);
        let last: i32 = to
            .min(since)
            .get(..4)
            .and_then(|y| y.parse().ok())
            .unwrap_or(first);
        let first = first.max(last - MAX_LOG_YEARS + 1);
        let seen: HashSet<String> = logs.iter().map(|l| l.id.clone()).collect();
        for year in first..=last {
            for log in self.year_logs(view, year)? {
                if log.read_on.as_str() >= from
                    && log.read_on.as_str() <= to
                    && log.read_on.as_str() < since
                    && !seen.contains(&log.id)
                {
                    logs.push(log);
                }
            }
        }
        Ok(logs)
    }

    fn year_logs(&self, view: &View, year: i32) -> ToolResult<Vec<ReadingLog>> {
        let t = self.tools;
        let key = (view.reader.id.clone(), year);
        let cached = t.cache().years.get(&key).cloned();
        if let Some((version, logs)) = &cached {
            if *version == view.reader.version || view.stale {
                return Ok(logs.clone());
            }
        }
        match t.remote.request(
            "GET",
            &format!("reading/readers/{}/logs?year={year}", view.reader.id),
            None,
        ) {
            Ok(reply) if (200..300).contains(&reply.status) => {
                let page: ReadingLogPage = parse(reply.body)?;
                t.cache()
                    .years
                    .insert(key, (view.reader.version, page.logs.clone()));
                Ok(page.logs)
            }
            Ok(reply) => Err(http_error(&reply)),
            Err(detail) => cached.map(|(_, logs)| logs).ok_or_else(|| offline(&detail)),
        }
    }

    /// 写入：成功后让镜像失效并通知界面，返回新的版本号。
    fn write(
        &self,
        method: &str,
        path: &str,
        reader_id: &str,
        body: Option<Value>,
    ) -> ToolResult<i64> {
        let t = self.tools;
        let reply = t.remote.request(method, path, body).map_err(|detail| {
            ToolError::Unavailable(format!("连不上云端，暂时无法修改阅读成长（{}）", detail))
        })?;
        if !(200..300).contains(&reply.status) {
            return Err(http_error(&reply));
        }
        let mutation: ReadingMutation = parse(reply.body)?;
        {
            let mut cache = t.cache();
            cache.snapshots.remove(reader_id);
            cache.readers = None;
        }
        t.remote.changed(reader_id, mutation.version);
        Ok(mutation.version)
    }

    fn ensure_fresh(view: &View) -> ToolResult<()> {
        if view.stale {
            Err(offline("当前离线"))
        } else {
            Ok(())
        }
    }

    // ---------- 书 ----------

    fn book_by_id<'v>(view: &'v View, id: &str) -> ToolResult<&'v ReadingBook> {
        view.snap
            .books
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| ToolError::NotFound(format!("书架上没有这本书：{id}")))
    }

    fn book_by_title<'v>(view: &'v View, title: &str) -> ToolResult<&'v ReadingBook> {
        let list = |books: &[&ReadingBook]| {
            books
                .iter()
                .map(|b| format!("《{}》（{}）", b.title, b.id))
                .collect::<Vec<_>>()
                .join("、")
        };
        match q::match_book(&view.snap.books, title) {
            BookMatch::Found(book) => Ok(book),
            BookMatch::Ambiguous(books) => Err(ToolError::Invalid(format!(
                "有多本书与“{title}”匹配，请用 bookId 指定：{}",
                list(&books)
            ))),
            BookMatch::Missing(near) => Err(ToolError::NotFound(format!(
                "{}的书架上没有《{}》，可先用 reading_add_book 加入书架{}",
                view.reader.name,
                title.trim().trim_matches(['《', '》']),
                if near.is_empty() {
                    String::new()
                } else {
                    format!("。相近的书：{}", list(&near))
                }
            ))),
        }
    }

    /// `bookId` 或 `bookTitle`；都没有时为 None。
    fn book_arg<'v>(
        view: &'v View,
        args: &Map<String, Value>,
    ) -> ToolResult<Option<&'v ReadingBook>> {
        if let Some(id) = str_arg(args, "bookId")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Self::book_by_id(view, id).map(Some);
        }
        match str_arg(args, "bookTitle")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(title) => Self::book_by_title(view, title).map(Some),
            None => Ok(None),
        }
    }

    fn book_json(view: &View, book: &ReadingBook) -> Value {
        json!({
            "id": book.id,
            "title": book.title,
            "author": book.author,
            "category": q::category_label(&book.category),
            "status": q::status_label(&book.status),
            "totalPages": book.total_pages,
            "lastPage": q::last_page(&book.id, &view.snap.logs),
            "startedOn": book.started_on,
            "finishedOn": book.finished_on,
            "rating": book.rating,
            "review": book.review,
            "addedAt": book.created_at,
        })
    }

    fn log_json(&self, log: &ReadingLog) -> Value {
        json!({
            "id": log.id,
            "readOn": log.read_on,
            "minutes": log.minutes,
            "book": if log.book_title.is_empty() { "自由阅读".to_string() } else { log.book_title.clone() },
            "bookId": log.book_id,
            "pageTo": log.page_to,
            "note": log.note,
            "together": log.together,
            "recordedBy": if log.recorded_by == self.me { "我".to_string() } else { log.recorded_by_name.clone() },
            "createdAt": log.created_at,
        })
    }

    fn plan_json(
        &self,
        view: &View,
        plan: &ReadingPlan,
        logs: &[ReadingLog],
        today: &str,
    ) -> Value {
        let progress = q::plan_progress(plan, logs, &view.snap.books, today);
        let books: Vec<Value> = plan
            .books
            .iter()
            .filter_map(|item| {
                view.snap.books.iter().find(|b| b.id == item.book_id).map(|b| {
                    json!({ "id": b.id, "title": b.title, "status": q::status_label(&b.status), "due": item.due })
                })
            })
            .collect();
        json!({
            "id": plan.id,
            "title": plan.title,
            "period": q::period_label(&plan.period),
            "startDate": plan.start_date,
            "endDate": plan.end_date,
            "dailyMinutes": plan.daily_minutes,
            "weeklyDays": plan.weekly_days,
            "books": books,
            "note": plan.note,
            "createdBy": if plan.created_by == self.me { "我".to_string() } else { plan.created_by_name.clone() },
            "progress": {
                "phase": match progress.phase { "upcoming" => "未开始", "ended" => "已结束", _ => "进行中" },
                "pace": q::pace_text(&progress),
                "minutes": progress.minutes,
                "targetMinutes": progress.target_minutes,
                "readDays": progress.read_days,
                "targetDays": progress.target_days,
                "booksDone": progress.books_done,
                "booksTotal": progress.books_total,
                "totalDays": progress.total_days,
                "remainingDays": progress.remaining_days,
                "achieved": progress.achieved,
            }
        })
    }

    /// 今天的分钟与连续天数。
    fn today_stats(view: &View, today: &str) -> (i64, i64, bool) {
        let minutes = q::minutes_between(&view.snap.logs, today, today);
        let (streak, read_today) = q::streak(&view.snap.logs, today);
        (minutes, streak, read_today)
    }

    fn reader_json(&self, reader: &ReadingReader, view: Option<&View>, today: &str) -> Value {
        let kind = if self.is_me(reader) {
            "本人（我）"
        } else if reader.kind == READER_SELF {
            "本人（对方的账号）"
        } else {
            "代管"
        };
        let mut out = json!({
            "id": reader.id,
            "name": reader.name,
            "kind": kind,
            "myRole": role_label(&reader.my_role),
            "birthYear": reader.birth_year,
            "lastReadOn": reader.last_read_on,
        });
        if let Some(view) = view {
            let (minutes, streak, read_today) = Self::today_stats(view, today);
            out["todayMinutes"] = json!(minutes);
            out["readToday"] = json!(read_today);
            out["streakDays"] = json!(streak);
        }
        out
    }

    // ---------- 读 ----------

    fn list_readers(&self) -> ToolResult<Value> {
        let (readers, stale, synced_at) = self.readers()?;
        let today = today();
        let list: Vec<Value> = readers
            .iter()
            .map(|reader| {
                let view = self.view(reader, stale).ok();
                self.reader_json(reader, view.as_ref(), &today)
            })
            .collect();
        Ok(with_staleness(
            json!({ "today": today, "readers": list }),
            stale,
            &synced_at,
        ))
    }

    fn overview(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        let today = today();
        let (week_start, week_end) = q::default_range("week", &today);
        let (month_start, month_end) = q::default_range("month", &today);
        let logs = &view.snap.logs;
        let mut reading: Vec<&ReadingBook> = view
            .snap
            .books
            .iter()
            .filter(|b| b.status == "reading")
            .collect();
        reading.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        let mut plans: Vec<&ReadingPlan> = view
            .snap
            .plans
            .iter()
            .filter(|p| p.end_date.as_str() >= today.as_str())
            .collect();
        plans.sort_by(|a, b| a.start_date.cmp(&b.start_date));
        let year = &today[..4];
        let finished_this_year = view
            .snap
            .books
            .iter()
            .filter(|b| {
                b.status == "finished"
                    && b.finished_on
                        .as_deref()
                        .is_some_and(|d| d.starts_with(year))
            })
            .count();
        let recent: Vec<Value> = sorted_logs(logs.clone())
            .iter()
            .take(RECENT_LOGS)
            .map(|l| self.log_json(l))
            .collect();
        let mut out = json!({
            "today": today,
            "reader": self.reader_json(&view.reader, Some(&view), &today),
            "thisWeek": {
                "from": week_start, "to": week_end,
                "minutes": q::minutes_between(logs, &week_start, &week_end),
                "days": q::days_between(logs, &week_start, &week_end),
            },
            "thisMonth": {
                "from": month_start, "to": month_end,
                "minutes": q::minutes_between(logs, &month_start, &month_end),
                "days": q::days_between(logs, &month_start, &month_end),
            },
            "finishedThisYear": finished_this_year,
            "readingBooks": reading.iter().map(|b| Self::book_json(&view, b)).collect::<Vec<_>>(),
            "plans": plans.iter().map(|p| self.plan_json(&view, p, logs, &today)).collect::<Vec<_>>(),
            "recentLogs": recent,
        });
        if view.snap.books.is_empty() {
            out["hint"] = json!("书架还是空的，可以用 reading_add_book 加书");
        }
        Ok(with_staleness(out, view.stale, &view.synced_at))
    }

    fn list_books(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        let status = match str_arg(args, "status")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(value) => Some(labeled(q::STATUS_LABELS, value, "状态")?),
            None => None,
        };
        let query = str_arg(args, "query")?.unwrap_or("").trim().to_lowercase();
        let limit = int_arg(args, "limit")?
            .map(|n| n.clamp(1, MAX_LIST_LIMIT as i64) as usize)
            .unwrap_or(DEFAULT_BOOK_LIMIT);
        let order = |s: &str| match s {
            "reading" => 0,
            "want" => 1,
            "finished" => 2,
            _ => 3,
        };
        let mut books: Vec<&ReadingBook> = view
            .snap
            .books
            .iter()
            .filter(|b| status.is_none_or(|s| b.status == s))
            .filter(|b| {
                query.is_empty()
                    || b.title.to_lowercase().contains(&query)
                    || b.author.to_lowercase().contains(&query)
            })
            .collect();
        books.sort_by(|a, b| {
            order(&a.status)
                .cmp(&order(&b.status))
                .then_with(|| b.updated_at.cmp(&a.updated_at))
        });
        let total = books.len();
        let list: Vec<Value> = books
            .iter()
            .take(limit)
            .map(|b| Self::book_json(&view, b))
            .collect();
        Ok(with_staleness(
            json!({ "reader": view.reader.name, "total": total, "books": list }),
            view.stale,
            &view.synced_at,
        ))
    }

    fn list_logs(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        let today = today();
        let to = date_arg(args, "to")?.unwrap_or_else(|| today.clone());
        let from = date_arg(args, "from")?.unwrap_or_else(|| q::add_days(&to, -29));
        if from > to {
            return Err(ToolError::Invalid("from 不能晚于 to".to_string()));
        }
        let book = Self::book_arg(&view, args)?.map(|b| b.id.clone());
        let limit = int_arg(args, "limit")?
            .map(|n| n.clamp(1, MAX_LIST_LIMIT as i64) as usize)
            .unwrap_or(DEFAULT_LOG_LIMIT);
        let logs: Vec<ReadingLog> = self
            .logs_between(&view, &from, &to)?
            .into_iter()
            .filter(|l| book.is_none() || l.book_id == book)
            .collect();
        let logs = sorted_logs(logs);
        let minutes: i64 = logs.iter().map(|l| i64::from(l.minutes)).sum();
        let days = logs
            .iter()
            .map(|l| l.read_on.as_str())
            .collect::<HashSet<_>>()
            .len();
        Ok(with_staleness(
            json!({
                "reader": view.reader.name,
                "from": from,
                "to": to,
                "count": logs.len(),
                "totalMinutes": minutes,
                "days": days,
                "logs": logs.iter().take(limit).map(|l| self.log_json(l)).collect::<Vec<_>>(),
            }),
            view.stale,
            &view.synced_at,
        ))
    }

    fn list_plans(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        let today = today();
        let include_ended = bool_arg(args, "includeEnded")?.unwrap_or(false);
        let rank = |p: &ReadingPlan| {
            if p.start_date.as_str() > today.as_str() {
                1
            } else if p.end_date.as_str() < today.as_str() {
                2
            } else {
                0
            }
        };
        let mut plans: Vec<&ReadingPlan> = view
            .snap
            .plans
            .iter()
            .filter(|p| include_ended || p.end_date.as_str() >= today.as_str())
            .collect();
        plans.sort_by(|a, b| {
            rank(a).cmp(&rank(b)).then_with(|| match rank(a) {
                2 => b.end_date.cmp(&a.end_date),
                _ => a.start_date.cmp(&b.start_date),
            })
        });
        let mut list = Vec::new();
        for plan in plans {
            let logs = if plan.start_date.as_str() < view.snap.logs_since.as_str() {
                self.logs_between(&view, &plan.start_date, &plan.end_date)?
            } else {
                view.snap.logs.clone()
            };
            list.push(self.plan_json(&view, plan, &logs, &today));
        }
        let mut out = json!({ "reader": view.reader.name, "today": today, "plans": list });
        if !include_ended {
            let ended = view
                .snap
                .plans
                .iter()
                .filter(|p| p.end_date.as_str() < today.as_str())
                .count();
            if ended > 0 {
                out["endedPlans"] = json!(ended);
            }
        }
        Ok(with_staleness(out, view.stale, &view.synced_at))
    }

    fn stats(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        let today = today();
        let this_year: i32 = today[..4].parse().unwrap_or(2026);
        let year = int_arg(args, "year")?.unwrap_or(i64::from(this_year));
        if !(2000..=i64::from(this_year)).contains(&year) {
            return Err(ToolError::Invalid(format!(
                "year 须在 2000–{this_year} 之间"
            )));
        }
        let year = year as i32;
        let logs = self.logs_between(&view, &format!("{year}-01-01"), &format!("{year}-12-31"))?;
        let (months, minutes, days) = q::year_months(&logs, year);
        let prefix = format!("{year}-");
        let mut finished: Vec<&ReadingBook> = view
            .snap
            .books
            .iter()
            .filter(|b| {
                b.status == "finished"
                    && b.finished_on
                        .as_deref()
                        .is_some_and(|d| d.starts_with(&prefix))
            })
            .collect();
        finished.sort_by(|a, b| b.finished_on.cmp(&a.finished_on));
        Ok(with_staleness(
            json!({
                "reader": view.reader.name,
                "year": year,
                "minutes": minutes,
                "days": days,
                "months": months.iter().enumerate().map(|(i, (m, d))| json!({ "month": i + 1, "minutes": m, "days": d })).collect::<Vec<_>>(),
                "finishedBooks": finished.iter().map(|b| json!({ "id": b.id, "title": b.title, "author": b.author, "finishedOn": b.finished_on, "rating": b.rating })).collect::<Vec<_>>(),
            }),
            view.stale,
            &view.synced_at,
        ))
    }

    // ---------- 写 ----------

    fn add_log(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let minutes = int_arg(args, "minutes")?
            .ok_or_else(|| ToolError::Invalid("缺少参数 minutes（阅读分钟数）".to_string()))?;
        if !(1..=i64::from(MAX_MINUTES)).contains(&minutes) {
            return Err(ToolError::Invalid(format!(
                "minutes 须在 1–{MAX_MINUTES} 之间"
            )));
        }
        let read_on = date_arg(args, "readOn")?.unwrap_or_else(today);
        let book = Self::book_arg(&view, args)?;
        let finish_book = bool_arg(args, "finishBook")?.unwrap_or(false);
        if finish_book && book.is_none() {
            return Err(ToolError::Invalid(
                "finishBook 需要同时指定书（bookId 或 bookTitle）".to_string(),
            ));
        }
        let id = new_id("log", &view.reader.id, args)?;
        let mut body = json!({
            "id": id,
            "bookId": book.map(|b| b.id.clone()),
            "readOn": read_on,
            "minutes": minutes,
            "note": str_arg(args, "note")?.unwrap_or(""),
            "together": bool_arg(args, "together")?.unwrap_or(false),
            "finishBook": finish_book,
        });
        if let Some(page) = int_arg(args, "pageTo")? {
            body["pageTo"] = json!(page);
        }
        let book_title = book.map(|b| b.title.clone());
        let reader = view.reader.clone();
        self.write(
            "POST",
            &format!("reading/readers/{}/logs", reader.id),
            &reader.id,
            Some(body),
        )?;
        let mut out = json!({
            "ok": true,
            "logId": id,
            "reader": reader.name,
            "book": book_title.unwrap_or_else(|| "自由阅读".to_string()),
            "readOn": read_on,
            "minutes": minutes,
        });
        if finish_book {
            out["finishedBook"] = json!(true);
        }
        // 顺带告诉 AI 今天累计与连续天数（重新拉一次快照；失败不影响结果）。
        if let Ok((fresh, stale)) = self.reader(&Map::from_iter([(
            "readerId".to_string(),
            json!(reader.id),
        )])) {
            if let Ok(view) = self.view(&fresh, stale) {
                let (today_minutes, streak, _) = Self::today_stats(&view, &today());
                out["todayMinutes"] = json!(today_minutes);
                out["streakDays"] = json!(streak);
            }
        }
        Ok(out)
    }

    fn log_target<'v>(
        view: &'v View,
        args: &Map<String, Value>,
    ) -> ToolResult<(String, Option<&'v ReadingLog>)> {
        let id = required(args, "logId")?.to_string();
        let log = view.snap.logs.iter().find(|l| l.id == id);
        Ok((id, log))
    }

    fn update_log(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let (id, current) = Self::log_target(&view, args)?;
        let mut body = Map::new();
        if let Some(date) = date_arg(args, "readOn")? {
            body.insert("readOn".into(), json!(date));
        }
        if let Some(minutes) = int_arg(args, "minutes")? {
            body.insert("minutes".into(), json!(minutes));
        }
        if let Some(note) = str_arg(args, "note")? {
            body.insert("note".into(), json!(note));
        }
        if let Some(together) = bool_arg(args, "together")? {
            body.insert("together".into(), json!(together));
        }
        match clearable(args, "pageTo") {
            Some(Value::Null) => {
                body.insert("pageTo".into(), Value::Null);
            }
            Some(_) => {
                body.insert("pageTo".into(), json!(int_arg(args, "pageTo")?));
            }
            None => {}
        }
        let clear_book = matches!(clearable(args, "bookId"), Some(Value::Null))
            || matches!(clearable(args, "bookTitle"), Some(Value::Null))
            || matches!(clearable(args, "bookId"), Some(Value::String(s)) if s.trim().is_empty());
        if clear_book {
            body.insert("bookId".into(), Value::Null);
        } else if let Some(book) = Self::book_arg(&view, args)? {
            body.insert("bookId".into(), json!(book.id));
        }
        if body.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        let reader = view.reader.clone();
        let before = current.map(|l| self.log_json(l));
        self.write(
            "PATCH",
            &format!("reading/readers/{}/logs/{}", reader.id, id),
            &reader.id,
            Some(Value::Object(body)),
        )?;
        Ok(json!({ "ok": true, "logId": id, "reader": reader.name, "before": before }))
    }

    fn delete_log(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let (id, current) = Self::log_target(&view, args)?;
        let reader = view.reader.clone();
        let deleted = current.map(|l| self.log_json(l));
        self.write(
            "DELETE",
            &format!("reading/readers/{}/logs/{}", reader.id, id),
            &reader.id,
            None,
        )?;
        Ok(json!({ "ok": true, "logId": id, "reader": reader.name, "deleted": deleted }))
    }

    /// 书的字段（新建与修改共用）：只放传了的。
    fn book_fields(args: &Map<String, Value>, body: &mut Map<String, Value>) -> ToolResult<()> {
        for key in ["author", "review"] {
            if let Some(value) = str_arg(args, key)? {
                body.insert(key.into(), json!(value));
            }
        }
        if let Some(value) = str_arg(args, "category")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            body.insert(
                "category".into(),
                json!(labeled(q::CATEGORY_LABELS, value, "分类")?),
            );
        }
        if let Some(value) = str_arg(args, "status")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            body.insert(
                "status".into(),
                json!(labeled(q::STATUS_LABELS, value, "状态")?),
            );
        }
        for key in ["totalPages", "rating"] {
            match clearable(args, key) {
                Some(Value::Null) => {
                    body.insert(key.into(), Value::Null);
                }
                Some(_) => {
                    body.insert(key.into(), json!(int_arg(args, key)?));
                }
                None => {}
            }
        }
        if let Some(rating) = body.get("rating").and_then(Value::as_i64) {
            if !(1..=5).contains(&rating) {
                return Err(ToolError::Invalid("rating 须在 1–5 之间".to_string()));
            }
        }
        for key in ["startedOn", "finishedOn"] {
            match clearable(args, key) {
                Some(Value::Null) => {
                    body.insert(key.into(), Value::Null);
                }
                Some(_) => {
                    if let Some(date) = date_arg(args, key)? {
                        body.insert(key.into(), json!(date));
                    } else {
                        body.insert(key.into(), Value::Null);
                    }
                }
                None => {}
            }
        }
        Ok(())
    }

    fn add_book(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let title = required(args, "title")?
            .trim_matches(['《', '》'])
            .trim()
            .to_string();
        let id = new_id("book", &view.reader.id, args)?;
        let request_retry =
            str_arg(args, "requestId")?.is_some() && view.snap.books.iter().any(|b| b.id == id);
        if !request_retry {
            if let BookMatch::Found(existing) = q::match_book(&view.snap.books, &title) {
                if existing.title.trim() == title {
                    return Err(ToolError::Conflict(format!(
                        "{}的书架上已有《{}》（ID {}，{}），不用重复添加",
                        view.reader.name,
                        existing.title,
                        existing.id,
                        q::status_label(&existing.status)
                    )));
                }
            }
        }
        let mut body = Map::new();
        body.insert("id".into(), json!(id));
        body.insert("title".into(), json!(title));
        Self::book_fields(args, &mut body)?;
        for key in ["totalPages", "rating", "startedOn", "finishedOn"] {
            if body.get(key) == Some(&Value::Null) {
                body.remove(key);
            }
        }
        let reader = view.reader.clone();
        self.write(
            "POST",
            &format!("reading/readers/{}/books", reader.id),
            &reader.id,
            Some(Value::Object(body.clone())),
        )?;
        Ok(json!({
            "ok": true,
            "bookId": id,
            "reader": reader.name,
            "title": title,
            "status": q::status_label(body.get("status").and_then(Value::as_str).unwrap_or("want")),
        }))
    }

    fn update_book(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let book = Self::book_arg(&view, args)?
            .ok_or_else(|| ToolError::Invalid("请用 bookId 或 bookTitle 指定书".to_string()))?;
        let mut body = Map::new();
        if let Some(title) = str_arg(args, "title")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            body.insert(
                "title".into(),
                json!(title.trim_matches(['《', '》']).trim()),
            );
        }
        Self::book_fields(args, &mut body)?;
        if body.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        let (reader, book_id, before) = (
            view.reader.clone(),
            book.id.clone(),
            Self::book_json(&view, book),
        );
        self.write(
            "PATCH",
            &format!("reading/readers/{}/books/{}", reader.id, book_id),
            &reader.id,
            Some(Value::Object(body)),
        )?;
        Ok(json!({ "ok": true, "bookId": book_id, "reader": reader.name, "before": before }))
    }

    /// `bookIds` / `bookTitles` 合并成书 ID 列表（去重，保持顺序）；都没传时为 None。
    fn plan_books_arg(view: &View, args: &Map<String, Value>) -> ToolResult<Option<Vec<String>>> {
        let strings = |key: &str| -> ToolResult<Option<Vec<String>>> {
            match args.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::Array(values)) => Ok(Some(
                    values
                        .iter()
                        .filter_map(|v| {
                            v.as_str()
                                .map(str::trim)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                        })
                        .collect(),
                )),
                Some(_) => Err(ToolError::Invalid(format!("{key} 必须是字符串数组"))),
            }
        };
        let ids = strings("bookIds")?;
        let titles = strings("bookTitles")?;
        if ids.is_none() && titles.is_none() {
            return Ok(None);
        }
        let mut out: Vec<String> = Vec::new();
        for id in ids.unwrap_or_default() {
            let book = Self::book_by_id(view, &id)?;
            if !out.contains(&book.id) {
                out.push(book.id.clone());
            }
        }
        for title in titles.unwrap_or_default() {
            let book = Self::book_by_title(view, &title)?;
            if !out.contains(&book.id) {
                out.push(book.id.clone());
            }
        }
        Ok(Some(out))
    }

    fn period_arg(args: &Map<String, Value>) -> ToolResult<Option<&'static str>> {
        match str_arg(args, "period")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            None => Ok(None),
            Some("本周" | "周") => Ok(Some("week")),
            Some("本月" | "月") => Ok(Some("month")),
            Some(value) => labeled(q::PERIOD_LABELS, value, "周期").map(Some),
        }
    }

    fn target_args(args: &Map<String, Value>, body: &mut Map<String, Value>) -> ToolResult<()> {
        for (key, max, label) in [
            ("dailyMinutes", MAX_MINUTES as i64, "每日分钟"),
            ("weeklyDays", 7, "每周天数"),
        ] {
            match clearable(args, key) {
                Some(Value::Null) => {
                    body.insert(key.into(), Value::Null);
                }
                Some(_) => {
                    let value = int_arg(args, key)?;
                    if let Some(v) = value {
                        if !(1..=max).contains(&v) {
                            return Err(ToolError::Invalid(format!("{label}须在 1–{max} 之间")));
                        }
                    }
                    body.insert(key.into(), json!(value));
                }
                None => {}
            }
        }
        Ok(())
    }

    fn create_plan(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let today = today();
        let period = Self::period_arg(args)?.unwrap_or("week");
        let start = date_arg(args, "startDate")?;
        let end = date_arg(args, "endDate")?;
        let (start, end) = match (start, end) {
            (None, None) => q::default_range(period, &today),
            (Some(start), None) => match period {
                "week" => (start.clone(), q::add_days(&start, 6)),
                "month" => (start.clone(), q::default_range("month", &start).1),
                _ => (start.clone(), q::add_days(&start, 29)),
            },
            (None, Some(_)) => {
                return Err(ToolError::Invalid(
                    "指定了 endDate 时也要指定 startDate".to_string(),
                ))
            }
            (Some(start), Some(end)) => (start, end),
        };
        let title = str_arg(args, "title")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| q::default_plan_title(period, &start, &end));
        let books = Self::plan_books_arg(&view, args)?.unwrap_or_default();
        let id = new_id("plan", &view.reader.id, args)?;
        let mut body = Map::new();
        body.insert("id".into(), json!(id));
        body.insert("title".into(), json!(title));
        body.insert("period".into(), json!(period));
        body.insert("startDate".into(), json!(start));
        body.insert("endDate".into(), json!(end));
        body.insert(
            "books".into(),
            json!(books
                .iter()
                .map(|id| json!({ "bookId": id, "due": null }))
                .collect::<Vec<_>>()),
        );
        body.insert("note".into(), json!(str_arg(args, "note")?.unwrap_or("")));
        Self::target_args(args, &mut body)?;
        let reader = view.reader.clone();
        self.write(
            "POST",
            &format!("reading/readers/{}/plans", reader.id),
            &reader.id,
            Some(Value::Object(body)),
        )?;
        Ok(json!({
            "ok": true,
            "planId": id,
            "reader": reader.name,
            "title": title,
            "startDate": start,
            "endDate": end,
            "books": books.len(),
        }))
    }

    fn update_plan(&self, args: &Map<String, Value>) -> ToolResult<Value> {
        let view = self.reader_view(args)?;
        Self::ensure_fresh(&view)?;
        let id = required(args, "planId")?;
        let plan = view.snap.plans.iter().find(|p| p.id == id).ok_or_else(|| {
            ToolError::NotFound(format!(
                "没有这个计划：{id}（可用 reading_list_plans 查看）"
            ))
        })?;
        let mut body = Map::new();
        if let Some(title) = str_arg(args, "title")?
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            body.insert("title".into(), json!(title));
        }
        if let Some(period) = Self::period_arg(args)? {
            body.insert("period".into(), json!(period));
        }
        for key in ["startDate", "endDate"] {
            if let Some(date) = date_arg(args, key)? {
                body.insert(key.into(), json!(date));
            }
        }
        if let Some(note) = str_arg(args, "note")? {
            body.insert("note".into(), json!(note));
        }
        Self::target_args(args, &mut body)?;
        if let Some(books) = Self::plan_books_arg(&view, args)? {
            // 保留已在书单里的书的目标日期。
            let list: Vec<Value> = books
                .iter()
                .map(|id| {
                    let due = plan
                        .books
                        .iter()
                        .find(|b| &b.book_id == id)
                        .and_then(|b| b.due.clone());
                    json!({ "bookId": id, "due": due })
                })
                .collect();
            body.insert("books".into(), json!(list));
        }
        if body.is_empty() {
            return Err(ToolError::Invalid("没有要修改的字段".to_string()));
        }
        let (reader, plan_id, title) = (view.reader.clone(), plan.id.clone(), plan.title.clone());
        self.write(
            "PATCH",
            &format!("reading/readers/{}/plans/{}", reader.id, plan_id),
            &reader.id,
            Some(Value::Object(body)),
        )?;
        Ok(json!({ "ok": true, "planId": plan_id, "reader": reader.name, "title": title }))
    }
}

/// 调用记录里的“对象”：读者名与书名（不记感想、短评）。
pub fn call_target(args: &Value, result: Option<&Value>) -> String {
    let pick = |value: Option<&Value>, key: &str| {
        value
            .and_then(|v| v.get(key))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let reader = pick(result, "reader")
        .or_else(|| pick(result.and_then(|r| r.get("reader")), "name"))
        .or_else(|| pick(Some(args), "readerId"));
    let book = pick(result, "book")
        .or_else(|| pick(result, "title"))
        .or_else(|| pick(Some(args), "bookTitle"))
        .or_else(|| pick(Some(args), "title"));
    match (reader, book) {
        (Some(r), Some(b)) => format!("{r} · {b}"),
        (Some(r), None) => r,
        (None, Some(b)) => b,
        (None, None) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    type Calls = Arc<Mutex<Vec<(String, String, Option<Value>)>>>;

    /// 内存版服务端：记录请求，按“方法 路径”返回预设结果。
    #[derive(Default)]
    struct FakeRemote {
        offline: Mutex<bool>,
        supported: bool,
        replies: Mutex<HashMap<String, Reply>>,
        calls: Calls,
        changed: Mutex<Vec<(String, i64)>>,
    }

    impl ReadingRemote for Arc<FakeRemote> {
        fn status(&self) -> RemoteStatus {
            RemoteStatus {
                cloud: true,
                supported: self.supported,
                purchase: false,
                purchase_family: false,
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
            let key = format!("{method} {path}");
            let short = format!("{method} {}", path.split('?').next().unwrap());
            let replies = self.replies.lock().unwrap();
            Ok(replies
                .get(&key)
                .or_else(|| replies.get(&short))
                .cloned()
                .unwrap_or(Reply {
                    status: if method == "GET" { 404 } else { 200 },
                    body: if method == "GET" {
                        json!({ "message": "未模拟" })
                    } else {
                        json!({ "version": 9 })
                    },
                }))
        }
        fn changed(&self, reader_id: &str, version: i64) {
            self.changed
                .lock()
                .unwrap()
                .push((reader_id.into(), version));
        }
    }

    fn reader(id: &str, kind: &str, name: &str, self_user: Option<&str>, version: i64) -> Value {
        json!({ "id": id, "kind": kind, "name": name, "color": "green", "birthYear": null, "selfUserId": self_user,
                "ownerId": "u-me", "myRole": "owner", "version": version, "lastReadOn": null, "createdAt": "" })
    }

    fn book(id: &str, title: &str, status: &str) -> Value {
        json!({ "id": id, "title": title, "author": "", "totalPages": 200, "category": "literature", "status": status,
                "startedOn": null, "finishedOn": if status == "finished" { json!("2026-11-20") } else { Value::Null },
                "rating": null, "review": "", "cover": null, "createdBy": "u-me", "createdAt": "", "updatedAt": "" })
    }

    fn log(id: &str, day: &str, minutes: i32, book: Option<(&str, &str)>) -> Value {
        json!({ "id": id, "bookId": book.map(|b| b.0), "bookTitle": book.map(|b| b.1).unwrap_or(""), "readOn": day,
                "minutes": minutes, "pageTo": null, "note": "", "together": false, "recordedBy": "u-mom",
                "recordedByName": "妈妈", "createdAt": format!("{day}T10:00:00Z") })
    }

    fn snapshot(reader_value: Value, books: Value, logs: Value, plans: Value) -> Value {
        json!({ "reader": reader_value, "managers": [], "invites": [], "books": books, "plans": plans,
                "logs": logs, "logsSince": "2025-11-08", "activities": [] })
    }

    fn fixture() -> (ReadingTools, Arc<FakeRemote>) {
        let remote = Arc::new(FakeRemote {
            supported: true,
            ..FakeRemote::default()
        });
        {
            let mut r = remote.replies.lock().unwrap();
            let me = reader("r-me", "self", "我", Some("u-me"), 3);
            let kid = reader("r-kid", "managed", "小明", None, 5);
            r.insert(
                "GET reading/readers".into(),
                Reply {
                    status: 200,
                    body: json!({ "readers": [me, kid], "invites": [], "sent": [] }),
                },
            );
            r.insert(
                "GET reading/readers/r-me/snapshot".into(),
                Reply {
                    status: 200,
                    body: snapshot(
                        me.clone(),
                        json!([]),
                        json!([log("m1", "2026-12-13", 15, None)]),
                        json!([]),
                    ),
                },
            );
            r.insert(
                "GET reading/readers/r-kid/snapshot".into(),
                Reply {
                    status: 200,
                    body: snapshot(
                        kid.clone(),
                        json!([book("b1", "小王子", "reading"), book("b2", "哈利·波特与魔法石", "want"), book("b3", "哈利·波特与密室", "finished")]),
                        json!([log("k1", "2026-12-13", 20, Some(("b1", "小王子"))), log("k2", "2026-12-12", 30, Some(("b1", "小王子"))),
                               log("k3", "2026-12-10", 10, None)]),
                        json!([{ "id": "p1", "title": "12 月阅读计划", "period": "month", "startDate": "2026-12-01", "endDate": "2026-12-31",
                                 "dailyMinutes": 20, "weeklyDays": null, "books": [{ "bookId": "b1", "due": null }], "note": "",
                                 "createdBy": "u-mom", "createdByName": "妈妈", "createdAt": "", "updatedAt": "" }]),
                    ),
                },
            );
            r.insert(
                "GET reading/readers/r-kid/logs?year=2024".into(),
                Reply {
                    status: 200,
                    body: json!({ "year": 2024, "logs": [log("old", "2024-05-01", 40, None)] }),
                },
            );
            r.insert(
                "GET reading/readers/r-kid/logs?year=2025".into(),
                Reply {
                    status: 200,
                    body: json!({ "year": 2025, "logs": [log("o25", "2025-03-01", 25, None)] }),
                },
            );
        }
        (ReadingTools::new(Box::new(remote.clone())), remote)
    }

    fn args(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn calls(remote: &FakeRemote, method: &str) -> Vec<(String, Option<Value>)> {
        remote
            .calls
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _, _)| m == method)
            .map(|(_, p, b)| (p.clone(), b.clone()))
            .collect()
    }

    #[test]
    fn scope_filters_readers() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, _) = fixture();
        let err = tools
            .run(ReadingScope::None, "reading_list_readers", &Map::new())
            .unwrap_err();
        assert_eq!(err.code(), "forbidden");

        let mine = tools
            .run(ReadingScope::SelfOnly, "reading_list_readers", &Map::new())
            .unwrap();
        let readers = mine["readers"].as_array().unwrap();
        assert_eq!(readers.len(), 1);
        assert_eq!(readers[0]["kind"], "本人（我）");
        assert_eq!(readers[0]["todayMinutes"], 15);
        let err = tools
            .run(
                ReadingScope::SelfOnly,
                "reading_overview",
                &args(json!({ "readerId": "r-kid" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "not_found");

        let all = tools
            .run(ReadingScope::All, "reading_list_readers", &Map::new())
            .unwrap();
        assert_eq!(all["readers"].as_array().unwrap().len(), 2);
        assert_eq!(all["readers"][1]["streakDays"], 2);
        assert_eq!(all["readers"][1]["kind"], "代管");
    }

    #[test]
    fn overview_and_lists_use_cached_snapshot_until_version_changes() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, remote) = fixture();
        let by_name = args(json!({ "readerId": "小明" }));
        let overview = tools
            .run(ReadingScope::All, "reading_overview", &by_name)
            .unwrap();
        assert_eq!(overview["reader"]["name"], "小明");
        assert_eq!(overview["thisWeek"]["minutes"], 60);
        assert_eq!(overview["readingBooks"][0]["title"], "小王子");
        assert_eq!(overview["plans"][0]["progress"]["pace"], "落后 9 天");
        assert_eq!(overview["recentLogs"][0]["recordedBy"], "妈妈");

        tools
            .run(
                ReadingScope::All,
                "reading_list_books",
                &args(json!({ "readerId": "r-kid", "status": "在读" })),
            )
            .unwrap();
        let snapshots = calls(&remote, "GET")
            .iter()
            .filter(|(p, _)| p.ends_with("/snapshot"))
            .count();
        assert_eq!(snapshots, 1, "版本没变时不重新拉快照");

        let books = tools
            .run(
                ReadingScope::All,
                "reading_list_books",
                &args(json!({ "readerId": "r-kid", "query": "哈利" })),
            )
            .unwrap();
        assert_eq!(books["total"], 2);
        let err = tools
            .run(
                ReadingScope::All,
                "reading_list_books",
                &args(json!({ "readerId": "r-kid", "status": "随便" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");

        // 版本变了重新拉。
        remote.replies.lock().unwrap().insert(
            "GET reading/readers".into(),
            Reply { status: 200, body: json!({ "readers": [reader("r-me", "self", "我", Some("u-me"), 3), reader("r-kid", "managed", "小明", None, 6)], "invites": [], "sent": [] }) },
        );
        tools
            .run(
                ReadingScope::All,
                "reading_list_plans",
                &args(json!({ "readerId": "r-kid" })),
            )
            .unwrap();
        let snapshots = calls(&remote, "GET")
            .iter()
            .filter(|(p, _)| p.ends_with("/snapshot"))
            .count();
        assert_eq!(snapshots, 2);
    }

    #[test]
    fn old_logs_are_fetched_by_year() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, _) = fixture();
        let logs = tools
            .run(
                ReadingScope::All,
                "reading_list_logs",
                &args(json!({ "readerId": "r-kid", "from": "2024-01-01", "to": "2026-12-31" })),
            )
            .unwrap();
        assert_eq!(logs["count"], 5);
        assert_eq!(logs["totalMinutes"], 125);
        let stats = tools
            .run(
                ReadingScope::All,
                "reading_stats",
                &args(json!({ "readerId": "r-kid", "year": 2024 })),
            )
            .unwrap();
        assert_eq!(stats["minutes"], 40);
        assert_eq!(stats["months"][4]["minutes"], 40);
        let recent = tools
            .run(
                ReadingScope::All,
                "reading_list_logs",
                &args(json!({ "readerId": "r-kid", "bookTitle": "小王子" })),
            )
            .unwrap();
        assert_eq!(recent["count"], 2);
    }

    #[test]
    fn add_log_resolves_books_and_reports_today() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, remote) = fixture();
        let result = tools
            .run(
                ReadingScope::All,
                "reading_add_log",
                &args(json!({ "readerId": "小明", "bookTitle": "《小王子》", "minutes": 30, "pageTo": 80, "requestId": "r1" })),
            )
            .unwrap();
        assert_eq!(result["book"], "小王子");
        assert_eq!(result["readOn"], "2026-12-13");
        let posts = calls(&remote, "POST");
        assert_eq!(posts[0].0, "reading/readers/r-kid/logs");
        let body = posts[0].1.clone().unwrap();
        assert_eq!(body["bookId"], "b1");
        assert_eq!(body["pageTo"], 80);
        assert_eq!(body["id"], stable_uuid("log", "r-kid", "r1"));
        assert_eq!(remote.changed.lock().unwrap()[0], ("r-kid".to_string(), 9));

        let err = tools
            .run(
                ReadingScope::All,
                "reading_add_log",
                &args(json!({ "readerId": "小明", "bookTitle": "西游记", "minutes": 10 })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "not_found");
        assert!(err.message().contains("reading_add_book"));
        let err = tools
            .run(
                ReadingScope::All,
                "reading_add_log",
                &args(json!({ "readerId": "小明", "bookTitle": "哈利·波特", "minutes": 10 })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
        assert!(err.message().contains("b2") && err.message().contains("b3"));
        let err = tools
            .run(
                ReadingScope::All,
                "reading_add_log",
                &args(json!({ "minutes": 0 })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "invalid");
    }

    #[test]
    fn book_and_plan_writes() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, remote) = fixture();
        let err = tools
            .run(
                ReadingScope::All,
                "reading_add_book",
                &args(json!({ "readerId": "r-kid", "title": "小王子" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "conflict");
        tools
            .run(
                ReadingScope::All,
                "reading_add_book",
                &args(json!({ "readerId": "r-kid", "title": "《西游记》", "category": "文学", "status": "在读", "totalPages": 300 })),
            )
            .unwrap();
        let body = calls(&remote, "POST").last().unwrap().1.clone().unwrap();
        assert_eq!(body["title"], "西游记");
        assert_eq!(body["category"], "literature");
        assert_eq!(body["status"], "reading");

        tools
            .run(ReadingScope::All, "reading_update_book", &args(json!({ "readerId": "r-kid", "bookTitle": "小王子", "status": "读完", "rating": 5 })))
            .unwrap();
        let (path, body) = calls(&remote, "PATCH").last().unwrap().clone();
        assert_eq!(path, "reading/readers/r-kid/books/b1");
        assert_eq!(body.unwrap(), json!({ "status": "finished", "rating": 5 }));

        let plan = tools
            .run(
                ReadingScope::All,
                "reading_create_plan",
                &args(json!({ "readerId": "r-kid", "period": "本周", "dailyMinutes": 20, "bookTitles": ["魔法石"] })),
            )
            .unwrap();
        assert_eq!(plan["title"], "12/7–12/13 周计划");
        let body = calls(&remote, "POST").last().unwrap().1.clone().unwrap();
        assert_eq!(body["startDate"], "2026-12-07");
        assert_eq!(body["books"], json!([{ "bookId": "b2", "due": null }]));
        assert_eq!(body["dailyMinutes"], 20);

        tools
            .run(ReadingScope::All, "reading_update_plan", &args(json!({ "readerId": "r-kid", "planId": "p1", "weeklyDays": null, "bookIds": ["b1", "b3"] })))
            .unwrap();
        let body = calls(&remote, "PATCH").last().unwrap().1.clone().unwrap();
        assert_eq!(body["weeklyDays"], Value::Null);
        assert_eq!(body["books"].as_array().unwrap().len(), 2);

        tools
            .run(ReadingScope::All, "reading_update_log", &args(json!({ "readerId": "r-kid", "logId": "k3", "bookTitle": "小王子", "pageTo": null })))
            .unwrap();
        let body = calls(&remote, "PATCH").last().unwrap().1.clone().unwrap();
        assert_eq!(body, json!({ "bookId": "b1", "pageTo": null }));
        tools
            .run(
                ReadingScope::All,
                "reading_delete_log",
                &args(json!({ "readerId": "r-kid", "logId": "k3" })),
            )
            .unwrap();
        assert_eq!(
            calls(&remote, "DELETE")[0].0,
            "reading/readers/r-kid/logs/k3"
        );
    }

    #[test]
    fn offline_reads_are_stale_and_writes_refused() {
        let _now = crate::time::fix_now("2026-12-13T20:00:00");
        let (tools, remote) = fixture();
        tools
            .run(
                ReadingScope::All,
                "reading_overview",
                &args(json!({ "readerId": "r-kid" })),
            )
            .unwrap();
        *remote.offline.lock().unwrap() = true;
        let overview = tools
            .run(
                ReadingScope::All,
                "reading_overview",
                &args(json!({ "readerId": "r-kid" })),
            )
            .unwrap();
        assert_eq!(overview["stale"], true);
        let err = tools
            .run(
                ReadingScope::All,
                "reading_add_log",
                &args(json!({ "readerId": "r-kid", "minutes": 10 })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
        let err = tools
            .run(
                ReadingScope::All,
                "reading_overview",
                &args(json!({ "readerId": "r-me" })),
            )
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
    }

    #[test]
    fn unsupported_server_and_call_target() {
        let remote = Arc::new(FakeRemote::default());
        let tools = ReadingTools::new(Box::new(remote));
        let err = tools
            .run(ReadingScope::All, "reading_list_readers", &Map::new())
            .unwrap_err();
        assert_eq!(err.code(), "unavailable");
        assert_eq!(
            call_target(
                &json!({ "readerId": "r-kid" }),
                Some(&json!({ "reader": "小明", "book": "小王子" }))
            ),
            "小明 · 小王子"
        );
        assert_eq!(
            call_target(&json!({ "bookTitle": "西游记" }), None),
            "西游记"
        );
    }
}
