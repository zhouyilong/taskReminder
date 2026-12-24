//! 家庭日历的数据服务：启动与重新连上时核对全部家庭，收到事件后补拉一个家庭，转发写请求。
//!
//! 网络核对只在一个后台任务里进行，请求期间的新事件合并到下一轮。切换账号、服务器或模式后
//! `generation` 变化，进行中的请求结果丢弃。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::{NaiveDate, NaiveDateTime};
use serde::de::DeserializeOwned;
use serde::Serialize;
use task_reminder_core::family::{FamilyBoardData, FamilyMutation};
use task_reminder_core::family_rules::MAX_RANGE_DAYS;
use task_reminder_core::inventory::{InventorySpaceList, SPACE_FAMILY};
use tauri::{AppHandle, Emitter};
use tokio::sync::Notify;

use super::alerts::{self, AlertState, FamilyAlert, FamilyReminder, LocalReminders, Snooze};
use super::mirror::{self, FamilyOccurrenceRow, FamilyTodoCard, FamilyTodoRow};
use crate::cloud::{CloudSyncService, FamilySession, InventoryApiResponse};
use crate::db::DbManager;
use crate::errors::AppError;
use crate::{paths, time};

/// 镜像或状态有变化（载荷为家庭 ID，空为全部）。
pub const FAMILY_CHANGED_EVENT: &str = "family-changed";
/// 启动后多久核对一次。
const STARTUP_DELAY: Duration = Duration::from_secs(5);
/// 收到事件后等一小会儿，合并短时间内的多次改动。
const REFRESH_DEBOUNCE: Duration = Duration::from_millis(400);
/// 核对失败后多久再试；重新连上时会立即重试。
const RETRY_DELAY: Duration = Duration::from_secs(60);
/// 启动或切换账号后先等核对有结果再提醒（离线期间可能已被家人完成），最多等这么久。
const ALERT_WAIT: Duration = Duration::from_secs(20);
/// 没有临近的提醒时多久重算一次。
const MAX_ALERT_SLEEP: Duration = Duration::from_secs(3600);
/// 增量结果被丢弃（期间有本机改动）时最多连续重取几次。
const MAX_REFETCH: usize = 3;

/// 应用据此显示说明页、离线提示或内容。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyStatus {
    /// 云端模式且已登录。
    pub cloud: bool,
    pub user_id: String,
    pub user_name: String,
    /// 连得上服务端，可以修改。
    pub online: bool,
    /// 服务端是否支持；还没有核对过时为空。
    pub supported: Option<bool>,
    /// 本次运行已经和服务端核对过。
    pub checked: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyState {
    pub status: FamilyStatus,
    pub boards: Vec<FamilyBoardData>,
    /// 还没完成的待办。
    pub todos: Vec<FamilyTodoRow>,
    /// 本机关闭了提醒的家庭。
    pub muted: BTreeSet<String>,
}

#[derive(Default)]
struct Inner {
    generation: u64,
    session: Option<FamilySession>,
    boards: BTreeMap<String, FamilyBoardData>,
    supported: Option<bool>,
    /// 最近一次请求成功。
    reachable: bool,
    checked: bool,
    refresh_all: bool,
    refresh_spaces: BTreeSet<String>,
    /// 稍后提醒等本机状态，与镜像一起存放。
    reminders: LocalReminders,
    /// 换到这个账号的时刻，以及之后是否已有一次核对结束（成功或失败）。
    opened: Option<Instant>,
    attempted: bool,
}

#[derive(Clone)]
pub struct FamilyService {
    app: AppHandle,
    db: DbManager,
    sync: CloudSyncService,
    inner: Arc<Mutex<Inner>>,
    wake: Arc<Notify>,
    /// 镜像、本机设置或稍后提醒有变化：提醒要重新核对与计时。
    alerts: Arc<Notify>,
}

/// 待办的核对范围。
struct RefreshJob {
    generation: u64,
    all: bool,
    spaces: BTreeSet<String>,
}

fn cache_dir(app: &AppHandle, user_id: &str) -> Result<PathBuf, AppError> {
    if user_id.is_empty()
        || !user_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(AppError::Invalid("账号标识无效".to_string()));
    }
    Ok(paths::resolve_data_dir(app)?
        .join("cache")
        .join("family")
        .join(user_id))
}

/// 退出登录时删除该账号的缓存。
pub fn remove_cache(app: &AppHandle, user_id: &str) {
    if let Ok(dir) = cache_dir(app, user_id) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn parse_body<T: DeserializeOwned>(resp: InventoryApiResponse) -> Result<T, AppError> {
    if !resp.ok {
        return Err(response_error(&resp));
    }
    serde_json::from_value(resp.body)
        .map_err(|e| AppError::Sync(format!("服务端返回的内容无法识别: {}", e)))
}

fn response_error(resp: &InventoryApiResponse) -> AppError {
    let message = resp.body["message"].as_str().unwrap_or("请求失败");
    AppError::Sync(message.to_string())
}

/// 从 `family/spaces/{id}/...` 里取出家庭 ID。
fn space_of(path: &str) -> Option<&str> {
    path.trim_start_matches('/')
        .strip_prefix("family/spaces/")?
        .split(['/', '?'])
        .next()
        .filter(|id| !id.is_empty())
}

impl FamilyService {
    pub fn new(app: AppHandle, db: DbManager, sync: CloudSyncService) -> Self {
        let service = Self {
            app,
            db,
            sync,
            inner: Arc::default(),
            wake: Arc::new(Notify::new()),
            alerts: Arc::new(Notify::new()),
        };
        service.sync_session();
        service
    }

    /// 启动核对任务。
    pub fn start(&self) {
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(STARTUP_DELAY).await;
            service.request_refresh_all();
            loop {
                service.wake.notified().await;
                tokio::time::sleep(REFRESH_DEBOUNCE).await;
                while let Some(job) = service.take_job() {
                    if service.run_job(job).await {
                        continue;
                    }
                    // 失败的范围已放回：等重新连上，或过一会儿再试。
                    tokio::select! {
                        _ = tokio::time::sleep(RETRY_DELAY) => {}
                        _ = service.wake.notified() => {}
                    }
                }
            }
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 与当前登录状态对齐：账号、服务器或模式变化时清空镜像，改用新账号的离线缓存。返回是否有变化。
    fn sync_session(&self) -> bool {
        let session = self.sync.family_session();
        let mut inner = self.lock();
        let same = match (&inner.session, &session) {
            (Some(a), Some(b)) => a.server == b.server && a.user_id == b.user_id,
            (None, None) => true,
            _ => false,
        };
        if same {
            inner.session = session;
            return false;
        }
        let (boards, reminders) = session
            .as_ref()
            .and_then(|session| cache_dir(&self.app, &session.user_id).ok())
            .map(|dir| (mirror::load_boards(&dir), mirror::load_reminders(&dir)))
            .unwrap_or_default();
        *inner = Inner {
            generation: inner.generation + 1,
            session,
            boards: boards
                .into_iter()
                .map(|board| (board.space_id.clone(), board))
                .collect(),
            reminders,
            opened: Some(Instant::now()),
            ..Default::default()
        };
        true
    }

    /// 切换账号、服务器或模式之后调用。
    pub fn session_changed(&self) {
        if self.sync_session() {
            self.request_refresh_all();
            self.changed(None);
        }
    }

    pub fn request_refresh_all(&self) {
        self.lock().refresh_all = true;
        self.wake.notify_one();
    }

    fn request_refresh(&self, space_id: &str) {
        self.lock().refresh_spaces.insert(space_id.to_string());
        self.wake.notify_one();
    }

    /// 收到某个家庭的变更事件；本机已经是这个版本（自己的改动）时不请求。
    pub fn on_board_event(&self, space_id: &str, seq: i64) {
        let current = self
            .lock()
            .boards
            .get(space_id)
            .is_some_and(|board| board.seq >= seq);
        if !current {
            self.request_refresh(space_id);
        }
    }

    fn take_job(&self) -> Option<RefreshJob> {
        self.sync_session();
        let mut inner = self.lock();
        let all = std::mem::take(&mut inner.refresh_all);
        let spaces = std::mem::take(&mut inner.refresh_spaces);
        (inner.session.is_some() && (all || !spaces.is_empty())).then_some(RefreshJob {
            generation: inner.generation,
            all,
            spaces,
        })
    }

    /// 执行一次核对；失败时把范围放回并返回 false。
    async fn run_job(&self, job: RefreshJob) -> bool {
        let result = if job.all {
            self.refresh_all(job.generation).await
        } else {
            self.refresh_spaces(&job).await
        };
        let failed = result.is_err();
        let was_reachable = {
            let mut inner = self.lock();
            if inner.generation != job.generation {
                return true;
            }
            if failed {
                inner.refresh_all |= job.all;
                inner.refresh_spaces.extend(job.spaces);
            }
            inner.attempted = true;
            std::mem::replace(&mut inner.reachable, !failed)
        };
        self.alerts.notify_one();
        if let Err(err) = result {
            eprintln!("[family] 核对家庭日历失败: {}", err);
        }
        if was_reachable == failed {
            self.changed(None);
        }
        !failed
    }

    async fn refresh_spaces(&self, job: &RefreshJob) -> Result<(), AppError> {
        if self.lock().supported != Some(true) {
            return self.refresh_all(job.generation).await;
        }
        for space_id in &job.spaces {
            self.refresh_board(job.generation, space_id).await?;
        }
        Ok(())
    }

    /// 核对服务端能力、家庭列表与每个家庭的内容。
    async fn refresh_all(&self, generation: u64) -> Result<(), AppError> {
        let supported = self.sync.family_supported().await?;
        let listed: BTreeSet<String> = if supported {
            let list: InventorySpaceList = parse_body(
                self.sync
                    .inventory_api("GET", "inventory/spaces", None)
                    .await?,
            )?;
            list.spaces
                .into_iter()
                .filter(|space| space.kind == SPACE_FAMILY)
                .map(|space| space.id)
                .collect()
        } else {
            BTreeSet::new()
        };
        let gone: Vec<String> = {
            let mut inner = self.lock();
            if inner.generation != generation {
                return Ok(());
            }
            inner.supported = Some(supported);
            let gone = inner
                .boards
                .keys()
                .filter(|id| !listed.contains(*id))
                .cloned()
                .collect();
            // 服务端临时关闭功能时保留离线缓存文件，只是不显示。
            if !supported {
                inner.boards.clear();
            }
            gone
        };
        if supported {
            for space_id in &gone {
                self.remove_board(generation, space_id);
            }
        }
        for space_id in &listed {
            self.refresh_board(generation, space_id).await?;
        }
        {
            let mut inner = self.lock();
            if inner.generation == generation {
                inner.checked = true;
            }
        }
        self.changed(None);
        Ok(())
    }

    /// 补拉一个家庭；没有镜像或游标已过期时下载完整快照。
    async fn refresh_board(&self, generation: u64, space_id: &str) -> Result<(), AppError> {
        let mut full = false;
        for _ in 0..MAX_REFETCH {
            let after = {
                let inner = self.lock();
                if inner.generation != generation {
                    return Ok(());
                }
                inner.boards.get(space_id).map(|board| board.seq)
            };
            let after = after.filter(|_| !full);
            let path = match after {
                Some(after) => format!("family/spaces/{space_id}/changes?after={after}"),
                None => format!("family/spaces/{space_id}/snapshot"),
            };
            let resp = self.sync.family_request("GET", &path, None, None).await?;
            match resp.status {
                410 => {
                    full = true;
                    continue;
                }
                // 已被移出，或家庭已解散。
                404 => {
                    self.remove_board(generation, space_id);
                    return Ok(());
                }
                _ => {}
            }
            let data: FamilyBoardData = parse_body(resp)?;
            if self.store(generation, data, after.is_none()) {
                return Ok(());
            }
        }
        // 本机一直在改动：留给下一轮。
        self.request_refresh(space_id);
        Ok(())
    }

    /// 写入镜像与缓存文件；增量已经过时时返回 false。
    fn store(&self, generation: u64, data: FamilyBoardData, full: bool) -> bool {
        let space_id = data.space_id.clone();
        let (board, dir) = {
            let mut inner = self.lock();
            if inner.generation != generation {
                return true;
            }
            let before = inner.boards.get(&space_id).cloned();
            match inner.boards.get_mut(&space_id) {
                // 游标过期：以服务端为准整份替换（服务端恢复过备份时序号也可能更小）。
                Some(board) if full => *board = data,
                Some(board) => {
                    if !mirror::apply_changes(board, data) {
                        return false;
                    }
                }
                None => {
                    inner.boards.insert(space_id.clone(), data);
                    let now = time::now_string();
                    inner.reminders.since.insert(space_id.clone(), now);
                    self.persist_reminders(&inner);
                }
            }
            let board = inner.boards[&space_id].clone();
            if before.as_ref() == Some(&board) {
                return true;
            }
            (board, self.dir_of(&inner))
        };
        self.persist(dir.as_deref(), &board);
        self.changed(Some(&space_id));
        true
    }

    fn dir_of(&self, inner: &Inner) -> Option<PathBuf> {
        let session = inner.session.as_ref()?;
        cache_dir(&self.app, &session.user_id).ok()
    }

    fn persist(&self, dir: Option<&Path>, board: &FamilyBoardData) {
        if let Some(dir) = dir {
            if let Err(err) = mirror::save_board(dir, board) {
                eprintln!("[family] 保存离线缓存失败: {}", err);
            }
        }
    }

    fn persist_reminders(&self, inner: &Inner) {
        if let Some(dir) = self.dir_of(inner) {
            if let Err(err) = mirror::save_reminders(&dir, &inner.reminders) {
                eprintln!("[family] 保存稍后提醒失败: {}", err);
            }
        }
    }

    fn remove_board(&self, generation: u64, space_id: &str) {
        let dir = {
            let mut inner = self.lock();
            if inner.generation != generation {
                return;
            }
            inner.boards.remove(space_id);
            inner.reminders.since.remove(space_id);
            inner
                .reminders
                .snoozes
                .retain(|snooze| snooze.reminder.space_id != space_id);
            self.persist_reminders(&inner);
            self.dir_of(&inner)
        };
        if let Some(dir) = dir {
            mirror::remove_board(&dir, space_id);
        }
        self.changed(Some(space_id));
    }

    /// 通知全部窗口与提醒调度。
    fn changed(&self, space_id: Option<&str>) {
        self.alerts.notify_one();
        let _ = self.app.emit(FAMILY_CHANGED_EVENT, space_id);
        crate::windows::family_sticky::reconcile(&self.app, self);
    }

    // ---------- 供界面使用 ----------

    pub fn status(&self) -> FamilyStatus {
        if self.sync_session() {
            self.request_refresh_all();
        }
        let online = self.sync.is_online();
        let inner = self.lock();
        let session = inner.session.clone();
        FamilyStatus {
            cloud: session.is_some(),
            user_id: session
                .as_ref()
                .map(|s| s.user_id.clone())
                .unwrap_or_default(),
            user_name: session.map(|s| s.user_name).unwrap_or_default(),
            online: online && inner.reachable,
            supported: inner.supported,
            checked: inner.checked,
        }
    }

    /// 当前账号；本地模式为空。
    pub fn user_id(&self) -> String {
        let inner = self.lock();
        inner
            .session
            .as_ref()
            .map(|session| session.user_id.clone())
            .unwrap_or_default()
    }

    pub fn state(&self) -> Result<FamilyState, AppError> {
        let status = self.status();
        let boards: Vec<FamilyBoardData> = self.lock().boards.values().cloned().collect();
        let now = time::now();
        let todos = boards
            .iter()
            .flat_map(|board| mirror::todo_rows(board, &status.user_id, now))
            .collect();
        Ok(FamilyState {
            status,
            boards,
            todos,
            muted: self.db.family_muted()?,
        })
    }

    /// 展开一段日期内的全部内容。
    pub fn occurrences(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<FamilyOccurrenceRow>, AppError> {
        if to < from || (to - from).num_days() > MAX_RANGE_DAYS {
            return Err(AppError::Invalid("日期范围无效".to_string()));
        }
        let user_id = self.status().user_id;
        let boards: Vec<FamilyBoardData> = self.lock().boards.values().cloned().collect();
        let today = time::now().date();
        Ok(boards
            .iter()
            .flat_map(|board| mirror::occurrence_rows(board, &user_id, from, to, today))
            .collect())
    }

    /// 全部镜像（本地接口用）。
    pub fn boards(&self) -> Vec<FamilyBoardData> {
        self.lock().boards.values().cloned().collect()
    }

    pub fn space_count(&self) -> usize {
        self.lock().boards.len()
    }

    /// 便签集合里的家庭待办。
    pub fn sticky_todos(&self) -> Vec<FamilyTodoCard> {
        let user_id = self.status().user_id;
        mirror::sticky_todos(self.lock().boards.values(), &user_id, time::now())
    }

    /// 全部家庭待办（“便签”页用，由调用方筛选）。
    pub fn todo_cards(&self) -> Vec<FamilyTodoCard> {
        let user_id = self.status().user_id;
        let now = time::now();
        let inner = self.lock();
        inner
            .boards
            .values()
            .flat_map(|board| {
                board
                    .entries
                    .iter()
                    .filter_map(|entry| mirror::todo_card(board, entry, &user_id, now))
            })
            .map(|(_, card)| card)
            .collect()
    }

    /// 一条待办，以及 `occurrence` 那一次是否已完成；内容不存在（已删除或已退出家庭）时为空。
    pub fn todo_card(
        &self,
        entry_id: &str,
        occurrence: Option<&str>,
    ) -> Option<(FamilyTodoCard, bool)> {
        let user_id = self.status().user_id;
        let inner = self.lock();
        inner.boards.values().find_map(|board| {
            let entry = board.entries.iter().find(|entry| entry.id == entry_id)?;
            let (_, card) = mirror::todo_card(board, entry, &user_id, time::now())?;
            let done = occurrence.is_some_and(|key| {
                board.completions.iter().any(|row| {
                    row.entry_id == entry_id && row.occurrence == key && row.done_at.is_some()
                })
            });
            Some((card, done))
        })
    }

    pub fn set_muted(&self, space_id: &str, muted: bool) -> Result<BTreeSet<String>, AppError> {
        let mut all = self.db.family_muted()?;
        let changed = if muted {
            all.insert(space_id.to_string())
        } else {
            all.remove(space_id)
        };
        if changed {
            self.db.save_family_muted(&all)?;
            self.changed(None);
        }
        Ok(all)
    }

    /// 转发一次请求。写操作成功后先更新镜像再返回，界面不必等事件。
    pub async fn api(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.api_from(method, path, body, None).await
    }

    /// 同 [`Self::api`]，另外带上请求来源（本地接口用）。
    pub async fn api_from(
        &self,
        method: &str,
        path: &str,
        body: Option<serde_json::Value>,
        source: Option<&'static str>,
    ) -> Result<InventoryApiResponse, AppError> {
        self.sync_session();
        let generation = self.lock().generation;
        let resp = self.sync.family_request(method, path, body, source).await?;
        if method.eq_ignore_ascii_case("GET") {
            return Ok(resp);
        }
        let Some(space_id) = space_of(path) else {
            return Ok(resp);
        };
        if !resp.ok {
            // 被拒绝多半是本机内容旧了（别人刚改过、已删除或自己被移出），核对一次。
            if matches!(resp.status, 400 | 404 | 409) {
                self.request_refresh(space_id);
            }
            return Ok(resp);
        }
        if let Ok(mutation) = serde_json::from_value::<FamilyMutation>(resp.body.clone()) {
            self.apply_mutation(generation, space_id, mutation);
        }
        Ok(resp)
    }

    // ---------- 供提醒调度使用 ----------

    pub fn alert_signal(&self) -> Arc<Notify> {
        self.alerts.clone()
    }

    /// 还要等多久才能开始提醒；为零表示可以。
    fn alert_wait(inner: &Inner) -> Duration {
        match inner.opened {
            Some(opened) if !inner.attempted => ALERT_WAIT.saturating_sub(opened.elapsed()),
            _ => Duration::ZERO,
        }
    }

    /// 现在该弹出的提醒（含到点的稍后提醒），按时刻排列。已失效或已弹出的稍后提醒顺便清掉。
    pub fn due_alerts(
        &self,
        now: NaiveDateTime,
        recorded: impl Fn(&str) -> bool,
    ) -> Result<Vec<FamilyAlert>, AppError> {
        let muted = self.db.family_muted()?;
        let mut inner = self.lock();
        let Some(user_id) = inner.session.as_ref().map(|s| s.user_id.clone()) else {
            return Ok(Vec::new());
        };
        if !Self::alert_wait(&inner).is_zero() {
            return Ok(Vec::new());
        }
        let Inner {
            boards, reminders, ..
        } = &mut *inner;
        let mut due: Vec<FamilyAlert> = boards
            .values()
            .filter(|board| !muted.contains(&board.space_id))
            .flat_map(|board| {
                let since = reminders
                    .since
                    .get(&board.space_id)
                    .and_then(|value| time::parse_datetime_any(value));
                alerts::due_alerts(board, &user_id, since, now, &recorded)
            })
            .collect();
        let before = reminders.snoozes.len();
        reminders.snoozes.retain(|snooze| {
            let space_id = &snooze.reminder.space_id;
            let board = boards.get(space_id).filter(|_| !muted.contains(space_id));
            let Some(alert) = alerts::snoozed_alert(board, &user_id, snooze, now) else {
                return false;
            };
            if alert.at > now {
                return true;
            }
            let shown = recorded(&alert.record_id);
            if !shown {
                due.push(alert);
            }
            !shown
        });
        if reminders.snoozes.len() != before {
            self.persist_reminders(&inner);
        }
        due.sort_by_key(|alert| alert.at);
        Ok(due)
    }

    /// 离下一次提醒还有多久。
    pub fn next_alert_delay(&self, now: NaiveDateTime) -> Duration {
        let muted = self.db.family_muted().unwrap_or_default();
        let inner = self.lock();
        let Some(session) = &inner.session else {
            return MAX_ALERT_SLEEP;
        };
        let wait = Self::alert_wait(&inner);
        if !wait.is_zero() {
            return wait;
        }
        let points = inner
            .boards
            .values()
            .filter(|board| !muted.contains(&board.space_id))
            .filter_map(|board| alerts::next_point(board, &session.user_id, now));
        let snoozes = inner
            .reminders
            .snoozes
            .iter()
            .filter_map(|snooze| time::parse_datetime_any(&snooze.until))
            .filter(|at| *at > now);
        points
            .chain(snoozes)
            .min()
            .and_then(|at| (at - now).to_std().ok())
            // 略晚一点醒来，避免比提醒时刻早几毫秒。
            .map_or(MAX_ALERT_SLEEP, |delay| {
                (delay + Duration::from_millis(50)).min(MAX_ALERT_SLEEP)
            })
    }

    /// 弹窗里的一条是否仍然有效。
    pub fn alert_state(&self, reminder: &FamilyReminder) -> Result<AlertState, AppError> {
        let muted = self.db.family_muted()?.contains(&reminder.space_id);
        let inner = self.lock();
        let Some(session) = &inner.session else {
            return Ok(AlertState::Gone);
        };
        let board = inner.boards.get(&reminder.space_id).filter(|_| !muted);
        Ok(alerts::alert_state(board, &session.user_id, reminder))
    }

    /// 稍后提醒：只存本机，替换同一次之前的那个。
    pub fn snooze(&self, reminder: &FamilyReminder, until: &str) {
        {
            let mut inner = self.lock();
            let snoozes = &mut inner.reminders.snoozes;
            snoozes.retain(|snooze| {
                snooze.reminder.entry_id != reminder.entry_id
                    || snooze.reminder.occurrence != reminder.occurrence
            });
            snoozes.push(Snooze {
                until: until.to_string(),
                reminder: reminder.clone(),
            });
            self.persist_reminders(&inner);
        }
        self.alerts.notify_one();
    }

    /// 在弹窗里完成；连不上服务端或被拒绝时返回错误，由弹窗提示。
    pub async fn complete(&self, reminder: &FamilyReminder) -> Result<(), AppError> {
        let path = format!(
            "family/spaces/{}/entries/{}/complete",
            reminder.space_id, reminder.entry_id
        );
        let body = serde_json::json!({ "occurrence": reminder.occurrence, "done": true });
        let resp = match self.api("POST", &path, Some(body)).await {
            Ok(resp) => resp,
            Err(err) => {
                eprintln!("[family] 在弹窗里完成失败: {}", err);
                return Err(AppError::Sync("连不上服务器，联网后再点“完成”".to_string()));
            }
        };
        if resp.ok {
            Ok(())
        } else {
            Err(response_error(&resp))
        }
    }

    fn apply_mutation(&self, generation: u64, space_id: &str, mutation: FamilyMutation) {
        let (board, dir, behind) = {
            let mut inner = self.lock();
            if inner.generation != generation {
                return;
            }
            let Some(board) = inner.boards.get_mut(space_id) else {
                drop(inner);
                self.request_refresh(space_id);
                return;
            };
            let behind = mirror::apply_mutation(board, mutation);
            (board.clone(), self.dir_of(&inner), behind)
        };
        self.persist(dir.as_deref(), &board);
        self.changed(Some(space_id));
        if behind {
            self.request_refresh(space_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn space_id_comes_from_the_path() {
        assert_eq!(
            space_of("/family/spaces/abc/entries/x/complete"),
            Some("abc")
        );
        assert_eq!(space_of("family/spaces/abc?x=1"), Some("abc"));
        assert_eq!(space_of("family/spaces/"), None);
        assert_eq!(space_of("inventory/spaces/abc"), None);
    }
}
