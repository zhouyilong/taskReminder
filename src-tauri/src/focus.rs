//! 专注计时（v3.2.2）：番茄钟（专注 → 短休息 / 长休息循环）与正计时（按任务计时）。
//!
//! 计时器放在后端：主窗口关闭或隐藏时照常计时，到点由这里提示“该休息了”（复用全屏提醒效果，
//! 不进入提醒队列、不写提醒记录）。已结束的专注段写入同步表 `time_sessions`；进行中的状态只存
//! 本机设置 `settings.focus_state`。状态推进都是纯函数，便于测试；`FocusService` 只负责保存、
//! 广播与按墙上时间唤醒。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::attention::{self, AttentionPayload};
use crate::cloud::CloudSyncService;
use crate::db::{DbManager, NewTimeSession};
use crate::errors::AppError;
use crate::kinds::TimeSessionKind;
use crate::time::{self, format_datetime, parse_datetime_any};

/// 前端监听的状态事件。
pub const FOCUS_STATUS_EVENT: &str = "focus-status";
/// 到点提示事件：主窗口据此播放提示音。
pub const FOCUS_ALERT_EVENT: &str = "focus-alert";

/// 专注不足这么多秒就停止时不记录。
pub const MIN_SESSION_SECONDS: i64 = 60;
/// 计时中的心跳间隔；重启时距上次心跳超过 `STALE_HEARTBEAT_SECONDS` 视为在心跳时暂停。
const HEARTBEAT_SECONDS: i64 = 60;
const STALE_HEARTBEAT_SECONDS: i64 = 120;

/// 正计时“连续计时提醒休息”的可选分钟数（0 为关闭），与前端 `REST_REMINDER_OPTIONS` 一致。
pub const REST_REMINDER_OPTIONS: [i64; 6] = [0, 30, 45, 60, 90, 120];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FocusPrefs {
    pub focus_minutes: i64,
    pub short_break_minutes: i64,
    pub long_break_minutes: i64,
    /// 每完成几个番茄后长休息。
    pub long_break_every: i64,
    pub auto_start_break: bool,
    pub auto_start_focus: bool,
    /// 正计时连续多少分钟提醒休息，0 为关闭。
    pub rest_reminder_minutes: i64,
    /// 到点时播放全屏提醒效果（仍受设置中“全屏提醒效果”的总开关约束）。
    pub break_effect: bool,
    /// 到点时发送系统通知并播放提示音。
    pub notify: bool,
}

impl Default for FocusPrefs {
    fn default() -> Self {
        Self {
            focus_minutes: 25,
            short_break_minutes: 5,
            long_break_minutes: 15,
            long_break_every: 4,
            auto_start_break: true,
            auto_start_focus: false,
            rest_reminder_minutes: 60,
            break_effect: true,
            notify: true,
        }
    }
}

impl FocusPrefs {
    pub fn parse(raw: &str) -> Self {
        serde_json::from_str::<Self>(raw)
            .unwrap_or_default()
            .normalized()
    }

    /// 超出范围的值收回到范围内，不认识的提醒间隔按默认处理。
    pub fn normalized(mut self) -> Self {
        let defaults = Self::default();
        self.focus_minutes = self.focus_minutes.clamp(1, 180);
        self.short_break_minutes = self.short_break_minutes.clamp(1, 60);
        self.long_break_minutes = self.long_break_minutes.clamp(1, 120);
        self.long_break_every = self.long_break_every.clamp(2, 12);
        if !REST_REMINDER_OPTIONS.contains(&self.rest_reminder_minutes) {
            self.rest_reminder_minutes = defaults.rest_reminder_minutes;
        }
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusPhase {
    #[default]
    Idle,
    Focus,
    ShortBreak,
    LongBreak,
    Stopwatch,
}

impl FocusPhase {
    fn is_break(self) -> bool {
        matches!(self, Self::ShortBreak | Self::LongBreak)
    }
}

/// 开始计时的方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusMode {
    Pomodoro,
    Stopwatch,
}

/// 进行中的计时（本机设置 `focus_state`）。
///
/// - 计时中：`running_since` 有值；
/// - 暂停：`running_since` 为空、`started_at` 有值；
/// - 等待开始（番茄钟的休息或下一个番茄没有自动开始）：两者都为空。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FocusState {
    pub phase: FocusPhase,
    pub task_id: Option<String>,
    pub description: String,
    /// 当前阶段第一次开始的时间（计时记录的开始时间）。
    pub started_at: Option<String>,
    pub running_since: Option<String>,
    /// `running_since` 之前累计的秒数。
    pub elapsed_before: i64,
    /// 倒计时的目标秒数；正计时为 0。
    pub target_seconds: i64,
    /// 本轮已完成的番茄数（决定何时长休息）。
    pub cycle_count: i64,
    /// 正计时已提示休息的次数。
    pub rest_nudges: i64,
    pub heartbeat: Option<String>,
}

fn parse(value: &Option<String>) -> Option<NaiveDateTime> {
    value.as_deref().and_then(parse_datetime_any)
}

fn stamp(value: NaiveDateTime) -> Option<String> {
    Some(format_datetime(&value))
}

impl FocusState {
    pub fn parse(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_default()
    }

    pub fn is_running(&self) -> bool {
        self.phase != FocusPhase::Idle && self.running_since.is_some()
    }

    /// 截至 `now` 的计时秒数（不含暂停）。
    pub fn elapsed_at(&self, now: NaiveDateTime) -> i64 {
        let running = parse(&self.running_since)
            .map(|since| (now - since).num_seconds().max(0))
            .unwrap_or(0);
        self.elapsed_before.max(0) + running
    }

    /// 倒计时结束的时刻（只在计时中且有目标时有值）。
    pub fn phase_end(&self) -> Option<NaiveDateTime> {
        if self.target_seconds <= 0 {
            return None;
        }
        let since = parse(&self.running_since)?;
        Some(since + Duration::seconds((self.target_seconds - self.elapsed_before).max(0)))
    }

    /// 正计时下一次提醒休息的时刻。
    pub fn next_rest_nudge(&self, prefs: &FocusPrefs) -> Option<NaiveDateTime> {
        if self.phase != FocusPhase::Stopwatch || prefs.rest_reminder_minutes <= 0 {
            return None;
        }
        let since = parse(&self.running_since)?;
        let threshold = (self.rest_nudges + 1) * prefs.rest_reminder_minutes * 60;
        Some(since + Duration::seconds((threshold - self.elapsed_before).max(0)))
    }

    fn running_from(mut self, at: NaiveDateTime) -> Self {
        self.started_at = stamp(at);
        self.running_since = stamp(at);
        self.elapsed_before = 0;
        self.heartbeat = stamp(at);
        self
    }

    fn waiting(mut self) -> Self {
        self.started_at = None;
        self.running_since = None;
        self.elapsed_before = 0;
        self.heartbeat = None;
        self
    }
}

/// 开始一个新的番茄或正计时；正在进行的计时由调用方先 `stop`。
pub fn start(
    current: &FocusState,
    prefs: &FocusPrefs,
    mode: FocusMode,
    task_id: Option<String>,
    description: String,
    now: NaiveDateTime,
) -> FocusState {
    let (phase, target) = match mode {
        FocusMode::Pomodoro => (FocusPhase::Focus, prefs.focus_minutes * 60),
        FocusMode::Stopwatch => (FocusPhase::Stopwatch, 0),
    };
    // 番茄钟循环中（休息或等待下一个番茄）再开始时保留本轮计数，决定何时长休息。
    let cycle_count = if mode == FocusMode::Pomodoro && current.phase != FocusPhase::Stopwatch {
        current.cycle_count
    } else {
        0
    };
    FocusState {
        phase,
        task_id,
        description: description.trim().to_string(),
        target_seconds: target,
        cycle_count,
        ..FocusState::default()
    }
    .running_from(now)
}

pub fn pause(state: &FocusState, now: NaiveDateTime) -> FocusState {
    if !state.is_running() {
        return state.clone();
    }
    let mut next = state.clone();
    next.elapsed_before = state.elapsed_at(now);
    next.running_since = None;
    next.heartbeat = None;
    next
}

/// 继续暂停的计时，或开始等待中的休息 / 番茄。
pub fn resume(state: &FocusState, now: NaiveDateTime) -> FocusState {
    if state.phase == FocusPhase::Idle || state.is_running() {
        return state.clone();
    }
    let mut next = state.clone();
    if next.started_at.is_none() {
        next.started_at = stamp(now);
    }
    next.running_since = stamp(now);
    next.heartbeat = stamp(now);
    next
}

/// 结束一个计时段要写入的记录：专注或正计时满 1 分钟才记录，休息不记录。
fn session_for(state: &FocusState, end: NaiveDateTime, completed: bool) -> Option<NewTimeSession> {
    let kind = match state.phase {
        FocusPhase::Focus => TimeSessionKind::Pomodoro,
        FocusPhase::Stopwatch => TimeSessionKind::Stopwatch,
        _ => return None,
    };
    let duration = state.elapsed_at(end);
    if duration < MIN_SESSION_SECONDS {
        return None;
    }
    let started_at = parse(&state.started_at).unwrap_or(end - Duration::seconds(duration));
    Some(NewTimeSession {
        task_id: state.task_id.clone(),
        description: state.description.clone(),
        kind,
        started_at,
        ended_at: end,
        duration_seconds: duration,
        planned_seconds: (state.target_seconds > 0).then_some(state.target_seconds),
        completed,
    })
}

/// 停止计时：返回要写入的记录（专注不足 1 分钟、休息时不记录）与新状态（空闲）。
/// 番茄钟中途停止记为未完成的番茄；正计时总是完整的一段。
pub fn stop(state: &FocusState, now: NaiveDateTime) -> (Option<NewTimeSession>, FocusState) {
    let completed = state.phase == FocusPhase::Stopwatch;
    (session_for(state, now, completed), FocusState::default())
}

/// 跳过休息：立即开始下一个番茄。
pub fn skip_break(state: &FocusState, prefs: &FocusPrefs, now: NaiveDateTime) -> FocusState {
    if !state.phase.is_break() {
        return state.clone();
    }
    FocusState {
        phase: FocusPhase::Focus,
        task_id: state.task_id.clone(),
        description: state.description.clone(),
        target_seconds: prefs.focus_minutes * 60,
        cycle_count: state.cycle_count,
        ..FocusState::default()
    }
    .running_from(now)
}

/// 到点推进时发生的事。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusEvent {
    /// 专注结束，开始（或等待）休息。
    FocusDone {
        long_break: bool,
        break_minutes: i64,
    },
    /// 休息结束。
    BreakDone,
    /// 正计时连续计时满设定时长。
    RestNudge { minutes: i64 },
}

/// 一个阶段的倒计时到点：专注结束写记录并进入休息，休息结束进入下一个番茄。
fn finish_phase(
    state: &FocusState,
    prefs: &FocusPrefs,
    end: NaiveDateTime,
) -> (Option<NewTimeSession>, FocusState, FocusEvent) {
    if state.phase == FocusPhase::Focus {
        let session = session_for(state, end, true);
        let cycle_count = state.cycle_count + 1;
        let long_break = cycle_count % prefs.long_break_every.max(1) == 0;
        let (phase, minutes) = if long_break {
            (FocusPhase::LongBreak, prefs.long_break_minutes)
        } else {
            (FocusPhase::ShortBreak, prefs.short_break_minutes)
        };
        let next = FocusState {
            phase,
            task_id: state.task_id.clone(),
            description: state.description.clone(),
            target_seconds: minutes * 60,
            cycle_count,
            ..FocusState::default()
        };
        let next = if prefs.auto_start_break {
            next.running_from(end)
        } else {
            next.waiting()
        };
        let event = FocusEvent::FocusDone {
            long_break,
            break_minutes: minutes,
        };
        return (session, next, event);
    }
    let next = FocusState {
        phase: FocusPhase::Focus,
        task_id: state.task_id.clone(),
        description: state.description.clone(),
        target_seconds: prefs.focus_minutes * 60,
        // 长休息后开始新的一轮。
        cycle_count: if state.phase == FocusPhase::LongBreak {
            0
        } else {
            state.cycle_count
        },
        ..FocusState::default()
    };
    let next = if prefs.auto_start_focus {
        next.running_from(end)
    } else {
        next.waiting()
    };
    (None, next, FocusEvent::BreakDone)
}

/// 推进到 `now`：处理所有已到点的阶段（系统休眠后可能一次跨过多个）与正计时的休息提醒。
/// 返回要写入的记录、新状态与发生的事（按时间先后）。
pub fn advance(
    state: &FocusState,
    prefs: &FocusPrefs,
    now: NaiveDateTime,
) -> (Vec<NewTimeSession>, FocusState, Vec<FocusEvent>) {
    let mut sessions = Vec::new();
    let mut events = Vec::new();
    let mut current = state.clone();
    // 每次推进都会进入下一个阶段，设上限防止配置异常时死循环。
    for _ in 0..64 {
        match current.phase_end() {
            Some(end) if end <= now => {
                let (session, next, event) = finish_phase(&current, prefs, end);
                sessions.extend(session);
                events.push(event);
                current = next;
            }
            _ => break,
        }
    }
    if let Some(at) = current.next_rest_nudge(prefs) {
        if at <= now {
            let minutes = prefs.rest_reminder_minutes;
            current.rest_nudges = current.elapsed_at(now) / (minutes * 60);
            events.push(FocusEvent::RestNudge {
                minutes: current.rest_nudges * minutes,
            });
        }
    }
    if current.is_running() {
        current.heartbeat = stamp(now);
    }
    (sessions, current, events)
}

/// 应用重新启动时恢复：距上次心跳超过 2 分钟（关机、退出）视为在心跳时暂停，
/// 在那之前已到点的阶段照常结束并记录，但不补发提示。
pub fn restore(
    state: &FocusState,
    prefs: &FocusPrefs,
    now: NaiveDateTime,
) -> (Vec<NewTimeSession>, FocusState) {
    if !state.is_running() {
        return (Vec::new(), state.clone());
    }
    let heartbeat = parse(&state.heartbeat)
        .or_else(|| parse(&state.running_since))
        .unwrap_or(now);
    let stale = (now - heartbeat).num_seconds() > STALE_HEARTBEAT_SECONDS;
    let until = if stale { heartbeat } else { now };
    let (sessions, mut next, _) = advance(state, prefs, until);
    if stale && next.is_running() {
        next = pause(&next, heartbeat);
    }
    (sessions, next)
}

/// 发给前端的计时快照。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FocusSnapshot {
    pub state: FocusState,
    pub prefs: FocusPrefs,
    /// `running` / `paused` / `waiting` / `idle`。
    pub status: &'static str,
    pub elapsed_seconds: i64,
    /// 倒计时剩余秒数；正计时为空。
    pub remaining_seconds: Option<i64>,
}

pub fn snapshot(state: &FocusState, prefs: &FocusPrefs, now: NaiveDateTime) -> FocusSnapshot {
    let elapsed = state.elapsed_at(now);
    let status = if state.phase == FocusPhase::Idle {
        "idle"
    } else if state.is_running() {
        "running"
    } else if state.started_at.is_some() {
        "paused"
    } else {
        "waiting"
    };
    FocusSnapshot {
        state: state.clone(),
        prefs: prefs.clone(),
        status,
        elapsed_seconds: elapsed,
        remaining_seconds: (state.target_seconds > 0)
            .then(|| (state.target_seconds - elapsed).max(0)),
    }
}

/// 提示的标题与正文。
pub fn alert_text(event: &FocusEvent, description: &str) -> (String, String) {
    let task = if description.trim().is_empty() {
        String::new()
    } else {
        format!("「{}」", description.trim())
    };
    match event {
        FocusEvent::FocusDone {
            long_break,
            break_minutes,
        } => (
            "该休息了".to_string(),
            format!(
                "完成一个番茄{}，{}休息 {} 分钟",
                task,
                if *long_break { "长" } else { "" },
                break_minutes
            ),
        ),
        FocusEvent::BreakDone => ("休息结束".to_string(), "准备开始下一个番茄".to_string()),
        FocusEvent::RestNudge { minutes } => (
            "该休息了".to_string(),
            format!("已连续计时 {} 分钟{}，起来活动一下", minutes, task),
        ),
    }
}

#[derive(Clone)]
pub struct FocusService {
    app: AppHandle,
    db: DbManager,
    sync: CloudSyncService,
    state: Arc<Mutex<FocusState>>,
    generation: Arc<AtomicU64>,
}

impl FocusService {
    /// 读取本机保存的计时状态并恢复（见 [`restore`]），计时中时启动唤醒循环。
    pub fn new(app: AppHandle, db: DbManager, sync: CloudSyncService) -> Self {
        let prefs = db.focus_prefs().unwrap_or_default();
        let saved = db.focus_state().unwrap_or_default();
        let (sessions, state) = restore(&saved, &prefs, time::now());
        let service = Self {
            app,
            db,
            sync,
            state: Arc::new(Mutex::new(state)),
            generation: Arc::new(AtomicU64::new(0)),
        };
        service.record_sessions(&sessions);
        service.persist();
        service.schedule();
        service
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FocusState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn prefs(&self) -> FocusPrefs {
        self.db.focus_prefs().unwrap_or_default()
    }

    pub fn snapshot(&self) -> FocusSnapshot {
        snapshot(&self.lock(), &self.prefs(), time::now())
    }

    pub fn save_prefs(&self, prefs: FocusPrefs) -> Result<FocusSnapshot, AppError> {
        self.db.save_focus_prefs(&prefs.normalized())?;
        self.changed();
        Ok(self.snapshot())
    }

    /// 修改状态：先停止正在进行的计时（记下已有的专注），再交给 `change` 计算新状态。
    fn update(
        &self,
        change: impl FnOnce(&FocusState, &FocusPrefs, NaiveDateTime) -> FocusState,
    ) -> FocusSnapshot {
        let prefs = self.prefs();
        let now = time::now();
        {
            let mut state = self.lock();
            *state = change(&state, &prefs, now);
        }
        self.changed();
        self.snapshot()
    }

    pub fn start(
        &self,
        mode: FocusMode,
        task_id: Option<String>,
        description: String,
    ) -> Result<FocusSnapshot, AppError> {
        let prefs = self.prefs();
        let now = time::now();
        let session = {
            let mut state = self.lock();
            let session = stop(&state, now).0;
            *state = start(&state, &prefs, mode, task_id, description, now);
            session
        };
        self.record_sessions(&session.into_iter().collect::<Vec<_>>());
        self.changed();
        Ok(self.snapshot())
    }

    pub fn pause(&self) -> FocusSnapshot {
        self.update(|state, _, now| pause(state, now))
    }

    pub fn resume(&self) -> FocusSnapshot {
        self.update(|state, _, now| resume(state, now))
    }

    pub fn skip_break(&self) -> FocusSnapshot {
        self.update(skip_break)
    }

    pub fn stop(&self) -> FocusSnapshot {
        let now = time::now();
        let session = {
            let mut state = self.lock();
            let (session, next) = stop(&state, now);
            *state = next;
            session
        };
        self.record_sessions(&session.into_iter().collect::<Vec<_>>());
        self.changed();
        self.snapshot()
    }

    /// 写入已结束的计时段并通知同步与界面刷新。
    fn record_sessions(&self, sessions: &[NewTimeSession]) {
        if sessions.is_empty() {
            return;
        }
        for session in sessions {
            if let Err(err) = self.db.create_time_session(session) {
                eprintln!("[focus] 保存计时记录失败: {}", err);
            }
        }
        let _ = self.sync.notify_local_change();
        let _ = self.app.emit("data-updated", ());
    }

    fn persist(&self) {
        let state = self.lock().clone();
        if let Err(err) = self.db.save_focus_state(&state) {
            eprintln!("[focus] 保存计时状态失败: {}", err);
        }
    }

    fn emit(&self) {
        let _ = self.app.emit(FOCUS_STATUS_EVENT, self.snapshot());
        crate::tray::request_refresh(&self.app);
    }

    /// 状态变化后：保存、广播并重新安排唤醒。
    fn changed(&self) {
        self.persist();
        self.emit();
        self.schedule();
    }

    /// 下一次需要醒来的时间：阶段结束、正计时的休息提醒或心跳，取最早的。
    fn next_wake(&self) -> Option<std::time::Duration> {
        let state = self.lock().clone();
        if !state.is_running() {
            return None;
        }
        let now = time::now();
        let prefs = self.prefs();
        let mut wake = now + Duration::seconds(HEARTBEAT_SECONDS);
        for at in [state.phase_end(), state.next_rest_nudge(&prefs)]
            .into_iter()
            .flatten()
        {
            wake = wake.min(at);
        }
        let millis = (wake - now).num_milliseconds().max(0) as u64;
        // 多等一点点，保证醒来时已经到点。
        Some(std::time::Duration::from_millis(millis + 50))
    }

    fn schedule(&self) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                if service.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let Some(wait) = service.next_wake() else {
                    return;
                };
                tokio::time::sleep(wait).await;
                if service.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                service.tick(time::now());
            }
        });
    }

    /// 按墙上时间推进，写入到点的记录并提示（系统休眠后醒来只提示最后一件事）。
    fn tick(&self, now: NaiveDateTime) {
        let prefs = self.prefs();
        let (sessions, events, description, changed) = {
            let mut state = self.lock();
            let (sessions, next, events) = advance(&state, &prefs, now);
            let changed = next != *state;
            let description = next.description.clone();
            *state = next;
            (sessions, events, description, changed)
        };
        self.record_sessions(&sessions);
        if changed {
            self.persist();
        }
        if let Some(event) = events.last() {
            self.emit();
            self.alert(event, &description, &prefs);
        }
    }

    /// 到点提示：勿扰时段内只更新界面；否则按设置播放全屏效果、发系统通知并让主窗口播放提示音。
    fn alert(&self, event: &FocusEvent, description: &str, prefs: &FocusPrefs) {
        let Ok(notification) = self.db.notification_prefs() else {
            return;
        };
        if notification.is_quiet_now() {
            return;
        }
        let (title, body) = alert_text(event, description);
        if prefs.break_effect {
            let mut options = notification.effect_options();
            // 休息提示只闪一次，不需要“直到处理”。
            options.until_handled = false;
            let payload = AttentionPayload::for_focus(&options, &title, &body);
            let popup = attention::target_screen(&self.app, &notification.notification_screen);
            attention::play(&self.app, payload, popup);
        }
        if prefs.notify {
            crate::scheduler::send_native_notification(&self.app, &title, &body);
            let _ = self.app.emit(
                FOCUS_ALERT_EVENT,
                serde_json::json!({
                    "title": title,
                    "body": body,
                    "sound": notification.sound_enabled,
                }),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str) -> NaiveDateTime {
        parse_datetime_any(value).unwrap()
    }

    fn prefs() -> FocusPrefs {
        FocusPrefs::default()
    }

    fn pomodoro(now: &str) -> FocusState {
        start(
            &FocusState::default(),
            &prefs(),
            FocusMode::Pomodoro,
            Some("t-1".into()),
            " 写周报 ".into(),
            at(now),
        )
    }

    #[test]
    fn prefs_are_normalized() {
        let parsed =
            FocusPrefs::parse(r#"{"focusMinutes":0,"longBreakEvery":99,"restReminderMinutes":7}"#);
        assert_eq!(parsed.focus_minutes, 1);
        assert_eq!(parsed.long_break_every, 12);
        assert_eq!(parsed.rest_reminder_minutes, 60);
        assert_eq!(parsed.short_break_minutes, 5);
        assert_eq!(FocusPrefs::parse("不是 JSON"), FocusPrefs::default());
    }

    #[test]
    fn pause_and_resume_accumulate_elapsed_time() {
        let state = pomodoro("2026-12-07T09:00:00");
        assert_eq!(state.description, "写周报");
        assert_eq!(state.phase_end(), Some(at("2026-12-07T09:25:00")));
        let paused = pause(&state, at("2026-12-07T09:10:00"));
        assert_eq!(paused.elapsed_at(at("2026-12-07T10:00:00")), 600);
        assert_eq!(paused.phase_end(), None);
        assert_eq!(
            snapshot(&paused, &prefs(), at("2026-12-07T10:00:00")).status,
            "paused"
        );
        let resumed = resume(&paused, at("2026-12-07T10:00:00"));
        assert_eq!(resumed.phase_end(), Some(at("2026-12-07T10:15:00")));
        assert_eq!(resumed.started_at.as_deref(), Some("2026-12-07T09:00:00"));
    }

    #[test]
    fn finishing_focus_records_a_session_and_starts_a_break() {
        let state = pomodoro("2026-12-07T09:00:00");
        let (sessions, next, events) = advance(&state, &prefs(), at("2026-12-07T09:25:01"));
        assert_eq!(sessions.len(), 1);
        let session = &sessions[0];
        assert_eq!(session.kind, TimeSessionKind::Pomodoro);
        assert_eq!(session.duration_seconds, 1500);
        assert_eq!(session.ended_at, at("2026-12-07T09:25:00"));
        assert!(session.completed);
        assert_eq!(
            events,
            vec![FocusEvent::FocusDone {
                long_break: false,
                break_minutes: 5
            }]
        );
        assert_eq!(next.phase, FocusPhase::ShortBreak);
        assert_eq!(next.cycle_count, 1);
        assert_eq!(next.phase_end(), Some(at("2026-12-07T09:30:00")));
    }

    #[test]
    fn every_fourth_pomodoro_gets_a_long_break_and_breaks_wait_when_not_automatic() {
        let mut state = pomodoro("2026-12-07T09:00:00");
        state.cycle_count = 3;
        let manual = FocusPrefs {
            auto_start_break: false,
            ..prefs()
        };
        let (_, next, events) = advance(&state, &manual, at("2026-12-07T09:30:00"));
        assert_eq!(next.phase, FocusPhase::LongBreak);
        assert_eq!(next.target_seconds, 15 * 60);
        assert_eq!(
            snapshot(&next, &manual, at("2026-12-07T09:30:00")).status,
            "waiting"
        );
        assert!(matches!(
            events[0],
            FocusEvent::FocusDone {
                long_break: true,
                ..
            }
        ));

        // 长休息结束后开始新的一轮，下一个番茄等待开始。
        let running = resume(&next, at("2026-12-07T09:40:00"));
        let (_, after, events) = advance(&running, &manual, at("2026-12-07T09:56:00"));
        assert_eq!(events, vec![FocusEvent::BreakDone]);
        assert_eq!(after.phase, FocusPhase::Focus);
        assert_eq!(after.cycle_count, 0);
        assert!(!after.is_running());
    }

    #[test]
    fn sleeping_through_several_phases_processes_them_all() {
        let auto = FocusPrefs {
            auto_start_focus: true,
            ..prefs()
        };
        let state = pomodoro("2026-12-07T09:00:00");
        // 25 专注 + 5 休息 + 25 专注 + 5 休息 → 10:00 进入第三个番茄。
        let (sessions, next, events) = advance(&state, &auto, at("2026-12-07T10:01:00"));
        assert_eq!(sessions.len(), 2);
        assert_eq!(events.len(), 4);
        assert_eq!(next.phase, FocusPhase::Focus);
        assert_eq!(next.cycle_count, 2);
        assert_eq!(next.phase_end(), Some(at("2026-12-07T10:25:00")));
    }

    #[test]
    fn stopping_records_only_meaningful_focus() {
        let state = pomodoro("2026-12-07T09:00:00");
        let (none, idle) = stop(&state, at("2026-12-07T09:00:59"));
        assert!(none.is_none());
        assert_eq!(idle, FocusState::default());

        let (session, _) = stop(&state, at("2026-12-07T09:10:00"));
        let session = session.unwrap();
        assert!(!session.completed, "番茄中途停止记为未完成");
        assert_eq!(session.duration_seconds, 600);
        assert_eq!(session.planned_seconds, Some(1500));

        let watch = start(
            &FocusState::default(),
            &prefs(),
            FocusMode::Stopwatch,
            None,
            String::new(),
            at("2026-12-07T09:00:00"),
        );
        let (session, _) = stop(&watch, at("2026-12-07T10:30:00"));
        let session = session.unwrap();
        assert_eq!(session.kind, TimeSessionKind::Stopwatch);
        assert!(session.completed);
        assert_eq!(session.planned_seconds, None);

        // 休息中停止不记录。
        let (_, resting, _) = advance(&state, &prefs(), at("2026-12-07T09:26:00"));
        assert!(stop(&resting, at("2026-12-07T09:28:00")).0.is_none());
    }

    #[test]
    fn stopwatch_reminds_to_rest_at_each_threshold() {
        let watch = start(
            &FocusState::default(),
            &prefs(),
            FocusMode::Stopwatch,
            None,
            String::new(),
            at("2026-12-07T09:00:00"),
        );
        assert_eq!(
            watch.next_rest_nudge(&prefs()),
            Some(at("2026-12-07T10:00:00"))
        );
        let (_, next, events) = advance(&watch, &prefs(), at("2026-12-07T10:00:00"));
        assert_eq!(events, vec![FocusEvent::RestNudge { minutes: 60 }]);
        assert_eq!(
            next.next_rest_nudge(&prefs()),
            Some(at("2026-12-07T11:00:00"))
        );
        let (_, _, events) = advance(&next, &prefs(), at("2026-12-07T10:30:00"));
        assert!(events.is_empty());

        let off = FocusPrefs {
            rest_reminder_minutes: 0,
            ..prefs()
        };
        assert_eq!(watch.next_rest_nudge(&off), None);
    }

    #[test]
    fn skipping_a_break_starts_the_next_pomodoro() {
        let state = pomodoro("2026-12-07T09:00:00");
        let (_, resting, _) = advance(&state, &prefs(), at("2026-12-07T09:25:00"));
        let next = skip_break(&resting, &prefs(), at("2026-12-07T09:26:00"));
        assert_eq!(next.phase, FocusPhase::Focus);
        assert_eq!(next.cycle_count, 1);
        assert_eq!(next.phase_end(), Some(at("2026-12-07T09:51:00")));
        // 不在休息时不变。
        assert_eq!(skip_break(&next, &prefs(), at("2026-12-07T09:27:00")), next);
    }

    #[test]
    fn restore_after_a_long_shutdown_pauses_at_the_last_heartbeat() {
        let mut state = start(
            &FocusState::default(),
            &prefs(),
            FocusMode::Stopwatch,
            None,
            String::new(),
            at("2026-12-07T09:00:00"),
        );
        state.heartbeat = Some("2026-12-07T09:40:00".into());
        let (sessions, restored) = restore(&state, &prefs(), at("2026-12-08T08:00:00"));
        assert!(sessions.is_empty());
        assert!(!restored.is_running());
        assert_eq!(restored.elapsed_at(at("2026-12-08T08:00:00")), 40 * 60);

        // 心跳之前已到点的番茄按到点结束并记录，随后的休息在心跳时暂停。
        let mut focus = pomodoro("2026-12-07T09:00:00");
        focus.heartbeat = Some("2026-12-07T09:26:00".into());
        let (sessions, restored) = restore(&focus, &prefs(), at("2026-12-07T12:00:00"));
        assert_eq!(sessions.len(), 1);
        assert_eq!(restored.phase, FocusPhase::ShortBreak);
        assert!(!restored.is_running());
        assert_eq!(restored.elapsed_at(at("2026-12-07T12:00:00")), 60);

        // 刚刚重启（心跳还新）时照常计时。
        let mut fresh = pomodoro("2026-12-07T09:00:00");
        fresh.heartbeat = Some("2026-12-07T09:10:00".into());
        let (_, restored) = restore(&fresh, &prefs(), at("2026-12-07T09:11:00"));
        assert!(restored.is_running());
    }

    #[test]
    fn alert_text_mentions_the_task_and_break_length() {
        let (title, body) = alert_text(
            &FocusEvent::FocusDone {
                long_break: true,
                break_minutes: 15,
            },
            "写周报",
        );
        assert_eq!(title, "该休息了");
        assert_eq!(body, "完成一个番茄「写周报」，长休息 15 分钟");
        let (_, body) = alert_text(&FocusEvent::RestNudge { minutes: 90 }, "");
        assert_eq!(body, "已连续计时 90 分钟，起来活动一下");
    }
}
