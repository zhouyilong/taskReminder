use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use chrono::{Duration, NaiveDateTime};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::time::sleep;

use crate::attention::{self, AttentionPayload, Screen};
use crate::cloud::CloudSyncService;
use crate::db::DbManager;
use crate::errors::AppError;
use crate::family::{AlertState, FamilyReminder, FamilyService};
use crate::kinds::{ReminderAction, ReminderKind, TaskStatus};
use crate::models::{
    normalize_notification_scale, AppSettings, GeneratedTodo, NotificationPayload,
    NotificationPrefs, RecurringTask, Task, NOTIFICATION_SCALE_DEFAULT,
};
use crate::notification_queue::NotificationQueue;
use crate::quiet_hours;
use crate::recurrence::{
    advance_after_trigger, advance_alert_time, advance_avoids_holidays, anniversary,
    apply_end_condition, compute_next_trigger, consume_replaced_occurrence, has_ended,
    is_todo_on_trigger, next_is_replaced, recurring_todo_due, recurring_todo_id,
    refreshed_workday_trigger, sanitize_recurring_task, should_trigger_now,
};
use crate::reminder_points;
use crate::state::AppState;
use crate::time::{self, parse_datetime_any};
use crate::tray;
use crate::windows::sticky::emit_sticky_note_reminder;

/// 校准巡检间隔：兜底系统休眠/唤醒、修改系统时间、云同步带来的新提醒等
/// 单次 sleep 计时器覆盖不到的情况。
const WATCHDOG_INTERVAL_SECONDS: u64 = 30;
/// 启动后首次巡检的延迟，等主窗口与状态初始化完成后再补发错过的提醒。
const WATCHDOG_STARTUP_DELAY_SECONDS: u64 = 5;
/// 一次性提醒的补发回溯窗口：超过该天数仍未触发的提醒不再补发，
/// 避免长期未使用后一次性弹出大量陈旧提醒。
const MISSED_REMINDER_LOOKBACK_DAYS: i64 = 7;
/// 弹窗队列更新事件。
pub const NOTIFICATION_QUEUE_EVENT: &str = "notification-queue";
/// 提醒未处理、到了再次提醒的时间：弹窗轻摇一下并按设置再响一次。
pub const NOTIFICATION_NUDGE_EVENT: &str = "notification-nudge";
/// 队列变化时更新已打开的全屏效果（“直到处理”时展示队首与数量）。
pub const ATTENTION_QUEUE_EVENT: &str = "attention-queue";
/// 设置中预览弹窗大小（v3.2.19）：载荷为是否显示示例卡片。
pub const NOTIFICATION_PREVIEW_EVENT: &str = "notification-preview";
const NOTIFICATION_PREVIEW_DURATION: std::time::Duration = std::time::Duration::from_secs(4);
/// 提醒弹窗在 100% 大小时的逻辑尺寸与距工作区边缘的距离（v3.2.12 起为紧凑卡片，原为 392 × 248）。
/// 实际大小再乘以设置中的弹窗大小（v3.2.19），页面用网页缩放同比放大，布局不变。
const NOTIFICATION_WIDTH: f64 = 340.0;
const NOTIFICATION_HEIGHT: f64 = 154.0;
/// 聊天“新消息”卡片带图片缩略图时的高度（v3.2.16）。
const CHAT_IMAGE_HEIGHT: f64 = 244.0;
const NOTIFICATION_MARGIN: f64 = 16.0;

#[derive(Clone)]
pub struct ReminderScheduler {
    app: AppHandle,
    db: DbManager,
    sync: CloudSyncService,
    family: FamilyService,
    recurring_jobs: Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>,
    task_jobs: Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>,
    /// 循环提醒的临时提醒（v2.2.4）计时器，与常规触发分开，暂停时照常提醒。
    temp_jobs: Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>,
    /// 循环提醒的提前提醒（v3.2.0）计时器。
    advance_jobs: Arc<Mutex<HashMap<String, tauri::async_runtime::JoinHandle<()>>>>,
    queue: NotificationQueue,
    /// 串行化“判断是否到点 + 写记录 + 推进下次时间”，
    /// 防止计时器与巡检同时命中同一条提醒而重复触发。
    fire_lock: Arc<Mutex<()>>,
    /// 勿扰时段内有提醒进入队列但没有弹窗；勿扰结束后由巡检弹出。
    quiet_held: Arc<AtomicBool>,
    /// 上一次提醒（弹出、勿扰结束弹出、再次提醒）的时间，用于“未处理时再次提醒”。
    last_alert: Arc<Mutex<Option<NaiveDateTime>>>,
    /// 当前这批提醒已再次提醒的次数（v3.2.0）：有新提醒入队或队列清空时归零。
    nudge_count: Arc<AtomicU32>,
    /// 正在预览的弹窗大小（v3.2.19）：序号与百分比。
    popup_preview: Arc<Mutex<PopupPreview>>,
}

#[derive(Default)]
struct PopupPreview {
    sequence: u64,
    scale: Option<i64>,
}

impl ReminderScheduler {
    pub fn new(
        app: AppHandle,
        db: DbManager,
        sync: CloudSyncService,
        family: FamilyService,
        queue: NotificationQueue,
    ) -> Self {
        Self {
            app,
            db,
            sync,
            family,
            recurring_jobs: Arc::new(Mutex::new(HashMap::new())),
            task_jobs: Arc::new(Mutex::new(HashMap::new())),
            temp_jobs: Arc::new(Mutex::new(HashMap::new())),
            advance_jobs: Arc::new(Mutex::new(HashMap::new())),
            queue,
            fire_lock: Arc::new(Mutex::new(())),
            quiet_held: Arc::new(AtomicBool::new(false)),
            last_alert: Arc::new(Mutex::new(None)),
            nudge_count: Arc::new(AtomicU32::new(0)),
            popup_preview: Arc::default(),
        }
    }

    /// 启动校准巡检：首次巡检会补发应用未运行期间错过的一次性提醒，
    /// 之后每隔一段时间检查一次已到点但未触发的提醒。
    pub fn start_watchdog(&self) {
        let scheduler = self.clone();
        tauri::async_runtime::spawn(async move {
            sleep(std::time::Duration::from_secs(
                WATCHDOG_STARTUP_DELAY_SECONDS,
            ))
            .await;
            loop {
                if let Err(err) = scheduler.fire_due() {
                    eprintln!("[scheduler] 巡检提醒失败: {}", err);
                }
                if let Err(err) = scheduler.release_quiet_hold() {
                    eprintln!("[scheduler] 勿扰结束弹出提醒失败: {}", err);
                }
                if let Err(err) = scheduler.nudge_pending() {
                    eprintln!("[scheduler] 再次提醒失败: {}", err);
                }
                sleep(std::time::Duration::from_secs(WATCHDOG_INTERVAL_SECONDS)).await;
            }
        });
    }

    /// 家庭日历的提醒（v3.2.27）：只为最近的一个时刻计时，镜像或本机设置变化时重新核对；
    /// 休眠、改系统时间由巡检兜底。
    pub fn start_family_alerts(&self) {
        let scheduler = self.clone();
        tauri::async_runtime::spawn(async move {
            let signal = scheduler.family.alert_signal();
            loop {
                if let Err(err) = scheduler.refresh_family() {
                    eprintln!("[scheduler] 家庭提醒失败: {}", err);
                }
                let delay = scheduler.family.next_alert_delay(time::now());
                tokio::select! {
                    _ = sleep(delay) => {}
                    _ = signal.notified() => {}
                }
            }
        });
    }

    /// 撤下已经完成或失效的家庭提醒，再弹出到点的。
    fn refresh_family(&self) -> Result<(), AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.withdraw_family()?;
        let recorded = |id: &str| match self.db.get_reminder_record(id) {
            Ok(record) => record.is_some(),
            Err(err) => {
                // 读不出来时先不弹，下次巡检再试。
                eprintln!("[scheduler] 读取家庭提醒记录失败: {}", err);
                true
            }
        };
        for alert in self.family.due_alerts(time::now(), recorded)? {
            let entry_id = alert.reminder.entry_id.clone();
            if !self
                .db
                .create_family_reminder_record(&alert.record_id, &entry_id, &alert.title)?
            {
                continue;
            }
            self.sync.notify_local_change()?;
            let settings = self.db.load_settings()?;
            let payload = NotificationPayload {
                record_id: alert.record_id,
                reminder_id: entry_id,
                reminder_type: ReminderKind::Family,
                description: alert.title,
                snooze_minutes: settings.snooze_minutes,
                scheduled_time: Some(time::format_datetime(&alert.at)),
                sound: false,
                advance_of: None,
                anniversary: None,
                point_index: None,
                point_count: None,
                generated_todo: None,
                family: Some(alert.reminder),
            };
            self.present(payload, &settings)?;
        }
        Ok(())
    }

    /// 有人完成了、已删除、改期或不再与本人相关的家庭提醒：从弹窗撤下并写进记录。
    fn withdraw_family(&self) -> Result<(), AppError> {
        let mut removed = false;
        for item in self.queue.snapshot() {
            let Some(reminder) = &item.family else {
                continue;
            };
            let action = match self.family.alert_state(reminder)? {
                AlertState::Pending => continue,
                AlertState::Done => ReminderAction::Completed,
                AlertState::Gone => ReminderAction::Dismissed,
            };
            let pending = self
                .db
                .get_reminder_record(&item.record_id)?
                .is_some_and(|record| record.action == ReminderAction::Pending);
            if pending {
                self.db
                    .update_reminder_record_action(&item.record_id, action)?;
                self.sync.notify_local_change()?;
            }
            self.queue.remove_record(&item.record_id);
            removed = true;
        }
        if removed {
            publish_queue(&self.app, &self.queue.snapshot());
        }
        Ok(())
    }

    /// 触发所有已到点但尚未触发的提醒。`handle_*` 自身是幂等的，
    /// 与计时器重复命中时不会产生重复提醒。
    pub fn fire_due(&self) -> Result<(), AppError> {
        let now = time::now();
        let lookback = now - Duration::days(MISSED_REMINDER_LOOKBACK_DAYS);
        for task in self.db.list_active_tasks()? {
            let Some(reminder) = task.reminder_time.as_deref().and_then(parse_datetime_any) else {
                continue;
            };
            if reminder <= now && reminder >= lookback {
                if let Err(err) = self.handle_task(task.id) {
                    eprintln!("[scheduler] 补发待办提醒失败: {}", err);
                }
            }
        }
        for task in self.db.list_recurring_tasks()? {
            let temp_due = task
                .temp_trigger
                .as_deref()
                .and_then(parse_datetime_any)
                .is_some_and(|temp| temp <= now);
            if temp_due {
                if let Err(err) = self.handle_recurring_temp(task.id.clone()) {
                    eprintln!("[scheduler] 补发临时提醒失败: {}", err);
                }
            }
            if task.is_paused {
                continue;
            }
            if advance_alert_time(&task).is_some_and(|at| at <= now) {
                if let Err(err) = self.handle_recurring_advance(task.id.clone()) {
                    eprintln!("[scheduler] 补发提前提醒失败: {}", err);
                }
            }
            let due = parse_datetime_any(&task.next_trigger).is_some_and(|next| next <= now);
            if due {
                if let Err(err) = self.handle_recurring(task.id) {
                    eprintln!("[scheduler] 补发循环提醒失败: {}", err);
                }
            }
        }
        self.refresh_family()
    }

    pub fn queue(&self) -> &NotificationQueue {
        &self.queue
    }

    /// 切换活动业务库（本地 ↔ 云端、登录、退出登录）后彻底重置计时器与待处理队列，
    /// 再按当前库重新调度。同账号的增量同步用 `reschedule_after_sync`。
    pub fn reset_and_reschedule(&self) -> Result<(), AppError> {
        self.abort_all_jobs();
        let _ = self.queue.drain();
        publish_queue(&self.app, &[]);
        self.schedule_existing()
    }

    /// 同账号增量同步之后：重排计时器，并对待处理队列逐条对账。
    /// 只撤下已在其他设备处理掉的提醒，队列没有变化时不触碰弹窗与全屏效果。
    pub fn reschedule_after_sync(&self) -> Result<(), AppError> {
        self.abort_all_jobs();
        let changed = {
            // 与 `handle_*` 串行，避免对账时恰好有提醒正在写记录、入队。
            let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
            reconcile_queue(&self.db, &self.queue)
        };
        if let Some(remaining) = changed {
            publish_queue(&self.app, &remaining);
        }
        self.schedule_existing()
    }

    fn abort_all_jobs(&self) {
        {
            let mut jobs = self.task_jobs.lock().unwrap_or_else(|e| e.into_inner());
            for (_, handle) in jobs.drain() {
                handle.abort();
            }
        }
        {
            let mut jobs = self
                .recurring_jobs
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for (_, handle) in jobs.drain() {
                handle.abort();
            }
        }
        {
            let mut jobs = self.temp_jobs.lock().unwrap_or_else(|e| e.into_inner());
            for (_, handle) in jobs.drain() {
                handle.abort();
            }
        }
        {
            let mut jobs = self.advance_jobs.lock().unwrap_or_else(|e| e.into_inner());
            for (_, handle) in jobs.drain() {
                handle.abort();
            }
        }
    }

    /// 勿扰时段已结束（或被关闭）时，弹出勿扰期间积压的提醒。
    pub fn release_quiet_hold(&self) -> Result<(), AppError> {
        if !self.quiet_held.load(Ordering::SeqCst) {
            return Ok(());
        }
        let settings = self.db.load_settings()?;
        if quiet_hours::is_quiet_now(&settings) {
            return Ok(());
        }
        self.quiet_held.store(false, Ordering::SeqCst);
        let queue = self.queue.snapshot();
        if !queue.is_empty() {
            self.alert(&queue, &NotificationPrefs::from(&settings), false)?;
            if settings.native_notification_enabled {
                send_native_notification(
                    &self.app,
                    "勿扰已结束",
                    &format!("勿扰期间有 {} 条提醒待处理", queue.len()),
                );
            }
        }
        Ok(())
    }

    /// 提醒入队后展示：勿扰时段内只更新已打开的弹窗（不主动弹出），否则弹窗，
    /// 并按设置同时发送系统原生通知。
    fn present(
        &self,
        mut payload: NotificationPayload,
        settings: &AppSettings,
    ) -> Result<(), AppError> {
        let title = native_notification_title(&payload, time::now());
        let body = native_notification_body(&payload, time::now());
        let quiet = quiet_hours::is_quiet_now(settings);
        payload.sound = settings.sound_enabled && !quiet;
        let queue = self.queue.push(payload);
        self.nudge_count.store(0, Ordering::SeqCst);
        if quiet {
            self.quiet_held.store(true, Ordering::SeqCst);
            publish_queue(&self.app, &queue);
            return Ok(());
        }
        self.alert(&queue, &NotificationPrefs::from(settings), false)?;
        if settings.native_notification_enabled {
            send_native_notification(&self.app, &title, &body);
        }
        Ok(())
    }

    /// 弹出（或再次弹出）提醒弹窗并在各屏幕播放全屏效果，记下提醒时间供“再次提醒”判断。
    /// 再次提醒时不抢焦点（用户可能正在打字）。
    fn alert(
        &self,
        queue: &[NotificationPayload],
        prefs: &NotificationPrefs,
        repeat: bool,
    ) -> Result<(), AppError> {
        let popup = emit_notification(&self.app, queue, &prefs.notification_screen, !repeat)?;
        if let Some(payload) = AttentionPayload::for_queue(queue, &prefs.effect_options(), repeat) {
            attention::play(&self.app, payload, popup);
        }
        *self.last_alert.lock().unwrap_or_else(|e| e.into_inner()) = Some(time::now());
        tray::request_refresh(&self.app);
        Ok(())
    }

    /// 提醒未处理且到了再次提醒的时间（设置中的间隔，勿扰时段内不提醒）：
    /// 把弹窗移到当前所在屏幕并置前、重播全屏效果，弹窗轻摇并按设置再响一次。
    pub fn nudge_pending(&self) -> Result<(), AppError> {
        let queue = self.queue.snapshot();
        if queue.is_empty() {
            self.nudge_count.store(0, Ordering::SeqCst);
            return Ok(());
        }
        if self.quiet_held.load(Ordering::SeqCst) {
            return Ok(());
        }
        let prefs = self.db.notification_prefs()?;
        if prefs.is_quiet_now() {
            return Ok(());
        }
        // 达到“最多再提醒”的次数后不再打扰，弹窗留在原处。
        if !attention::nudge_within_limit(
            self.nudge_count.load(Ordering::SeqCst),
            prefs.attention_repeat_limit,
        ) {
            return Ok(());
        }
        let last = *self.last_alert.lock().unwrap_or_else(|e| e.into_inner());
        if !attention::nudge_due(last, time::now(), prefs.attention_repeat_minutes) {
            return Ok(());
        }
        self.alert(&queue, &prefs, true)?;
        self.nudge_count.fetch_add(1, Ordering::SeqCst);
        if let Some(window) = self.app.get_webview_window("notification") {
            window
                .emit(
                    NOTIFICATION_NUDGE_EVENT,
                    serde_json::json!({ "sound": prefs.sound_enabled }),
                )
                .ok();
        }
        Ok(())
    }

    /// 托盘“查看待处理提醒”：把弹窗移到当前所在屏幕并置前（不播放全屏效果）。
    pub fn reveal_pending(&self) -> Result<(), AppError> {
        let queue = self.queue.snapshot();
        if queue.is_empty() {
            return Ok(());
        }
        let prefs = self.db.notification_prefs()?;
        emit_notification(&self.app, &queue, &prefs.notification_screen, true)?;
        Ok(())
    }

    /// 设置中的“预览”（v3.2.19）：按所选大小显示几秒示例卡片；正在显示提醒时只临时改变它的大小。
    /// 须在后台线程调用。
    pub fn preview_popup(&self, scale: i64, screen_setting: &str) -> Result<(), AppError> {
        let sequence = {
            let mut preview = self.lock_preview();
            preview.sequence += 1;
            preview.scale = Some(normalize_notification_scale(scale));
            preview.sequence
        };
        let window = match popup_window(&self.app, screen_setting) {
            Ok((window, _)) => window,
            Err(err) => {
                self.lock_preview().scale = None;
                return Err(err);
            }
        };
        window.emit(NOTIFICATION_PREVIEW_EVENT, true).ok();
        present_popup(&window, false);
        let scheduler = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(NOTIFICATION_PREVIEW_DURATION);
            scheduler.end_preview(Some(sequence));
        });
        Ok(())
    }

    /// 结束预览；带序号时只结束那一次（之后又点了预览时不提前结束）。
    pub fn end_preview(&self, sequence: Option<u64>) {
        {
            let mut preview = self.lock_preview();
            if preview.scale.is_none() || sequence.is_some_and(|value| value != preview.sequence) {
                return;
            }
            preview.scale = None;
        }
        let Some(window) = self.app.get_webview_window("notification") else {
            return;
        };
        let chat_popup = self.sync.chat_alerts().popup_active();
        if self.queue.snapshot().is_empty() && !chat_popup {
            window.hide().ok();
        } else {
            fit_popup(&self.app);
        }
        window.emit(NOTIFICATION_PREVIEW_EVENT, false).ok();
    }

    pub fn previewing(&self) -> bool {
        self.lock_preview().scale.is_some()
    }

    fn lock_preview(&self) -> std::sync::MutexGuard<'_, PopupPreview> {
        self.popup_preview.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 从弹窗队列中撤下某个任务的提醒（例如在主窗口中完成或删除了该任务），
    /// 并把对应的提醒记录标记为 `action`。
    pub fn withdraw_notifications(
        &self,
        reminder_id: &str,
        action: ReminderAction,
    ) -> Result<(), AppError> {
        let removed = self.queue.remove_reminder(reminder_id);
        if removed.is_empty() {
            return Ok(());
        }
        for item in &removed {
            self.db
                .update_reminder_record_action(&item.record_id, action.clone())?;
        }
        publish_queue(&self.app, &self.queue.snapshot());
        Ok(())
    }

    pub fn schedule_existing(&self) -> Result<(), AppError> {
        let recurring = self.db.list_recurring_tasks()?;
        for task in recurring {
            // 暂停的也要排上临时提醒（`schedule_recurring` 内部跳过常规触发）。
            self.schedule_recurring(task)?;
        }
        let tasks = self.db.list_active_tasks()?;
        for task in tasks {
            if let Some(reminder) = &task.reminder_time {
                if is_future(reminder)? {
                    self.schedule_task(task)?;
                }
            }
        }
        Ok(())
    }

    /// 节假日数据更新后，重新计算运行中“法定工作日”提醒的下次触发并重新计时。
    /// 只写入时间确实变化的提醒，返回更新的数量。
    pub fn reschedule_workday_tasks(&self) -> Result<usize, AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = time::now();
        let mut updated = 0;
        for mut task in self.db.list_recurring_tasks()? {
            let Some(next) = refreshed_workday_trigger(&task, now)? else {
                // 提前提醒避开非工作日（v3.2.22）：下次触发不变，提前的那天也可能变了。
                if advance_avoids_holidays(&task) {
                    self.schedule_advance(&task)?;
                }
                continue;
            };
            task.next_trigger = next;
            apply_end_condition(&mut task);
            self.db.update_recurring_task(&task)?;
            self.schedule_recurring(task)?;
            updated += 1;
        }
        if updated > 0 {
            self.sync.notify_local_change()?;
        }
        Ok(updated)
    }

    pub fn schedule_recurring(&self, task: RecurringTask) -> Result<(), AppError> {
        self.schedule_temp(&task)?;
        self.cancel_recurring(&task.id);
        self.schedule_advance(&task)?;
        // 不认识的循环模式（来自更新版本的设备）本机不触发，交给认识它的设备。
        if task.is_paused || !task.repeat_mode.is_known() {
            return Ok(());
        }
        let delay = seconds_until(&task.next_trigger)?;
        let scheduler = self.clone();
        let task_id = task.id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            sleep(std::time::Duration::from_secs(delay)).await;
            let _ = scheduler.handle_recurring(task_id);
        });
        self.recurring_jobs.lock().unwrap().insert(task.id, handle);
        Ok(())
    }

    /// 按任务当前的临时提醒重新计时（没有临时提醒时只取消）。临时提醒不受暂停影响。
    pub fn schedule_temp(&self, task: &RecurringTask) -> Result<(), AppError> {
        self.cancel_temp(&task.id);
        if task.deleted_at.is_some() || !task.repeat_mode.is_known() {
            return Ok(());
        }
        let Some(temp) = task.temp_trigger.clone() else {
            return Ok(());
        };
        let delay = seconds_until(&temp)?;
        let scheduler = self.clone();
        let task_id = task.id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            sleep(std::time::Duration::from_secs(delay)).await;
            let _ = scheduler.handle_recurring_temp(task_id);
        });
        self.temp_jobs
            .lock()
            .unwrap()
            .insert(task.id.clone(), handle);
        Ok(())
    }

    /// 按任务当前的提前提醒（v3.2.0）重新计时；没有提前提醒时只取消。
    fn schedule_advance(&self, task: &RecurringTask) -> Result<(), AppError> {
        self.cancel_advance(&task.id);
        let Some(at) = advance_alert_time(task) else {
            return Ok(());
        };
        let delay = seconds_until(&time::format_datetime(&at))?;
        let scheduler = self.clone();
        let task_id = task.id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            sleep(std::time::Duration::from_secs(delay)).await;
            let _ = scheduler.handle_recurring_advance(task_id);
        });
        self.advance_jobs
            .lock()
            .unwrap()
            .insert(task.id.clone(), handle);
        Ok(())
    }

    fn cancel_advance(&self, task_id: &str) {
        if let Some(handle) = self.advance_jobs.lock().unwrap().remove(task_id) {
            handle.abort();
        }
    }

    pub fn cancel_temp(&self, task_id: &str) {
        if let Some(handle) = self.temp_jobs.lock().unwrap().remove(task_id) {
            handle.abort();
        }
    }

    pub fn schedule_task(&self, task: Task) -> Result<(), AppError> {
        self.cancel_task(&task.id);
        let Some(reminder_time) = task.reminder_time.clone() else {
            return Ok(());
        };
        let delay = seconds_until(&reminder_time)?;
        let scheduler = self.clone();
        let task_id = task.id.clone();
        let handle = tauri::async_runtime::spawn(async move {
            sleep(std::time::Duration::from_secs(delay)).await;
            let _ = scheduler.handle_task(task_id);
        });
        self.task_jobs.lock().unwrap().insert(task.id, handle);
        Ok(())
    }

    pub fn cancel_recurring(&self, task_id: &str) {
        if let Some(handle) = self.recurring_jobs.lock().unwrap().remove(task_id) {
            handle.abort();
        }
        self.cancel_advance(task_id);
    }

    pub fn cancel_task(&self, task_id: &str) {
        if let Some(handle) = self.task_jobs.lock().unwrap().remove(task_id) {
            handle.abort();
        }
    }

    fn handle_recurring(&self, task_id: String) -> Result<(), AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut task) = self.db.get_recurring_task(&task_id)? else {
            return Ok(());
        };
        if task.deleted_at.is_some() || task.is_paused || !task.repeat_mode.is_known() {
            return Ok(());
        }
        // 已到结束条件却仍在运行（例如不认识结束条件的旧版本设备恢复了它）：改回暂停，不弹出。
        if has_ended(&task) {
            task.is_paused = true;
            self.db.update_recurring_task(&task)?;
            self.sync.notify_local_change()?;
            self.cancel_recurring(&task.id);
            return Ok(());
        }
        let now = time::now();
        // 计时器可能因精度或系统休眠/唤醒而提前触发；若尚未到达本次计划触发时间，
        // 则仅重新排程而不触发提醒，避免在同一秒内反复触发产生大量重复记录。
        if let Ok(scheduled) = parse_datetime(&task.next_trigger) {
            if now < scheduled {
                self.schedule_recurring(task)?;
                return Ok(());
            }
        }
        // 这一次已由临时提醒替代（例如推迟到 9:30 的晨会）：不弹出，推进到下一次。
        if next_is_replaced(&task) {
            consume_replaced_occurrence(&mut task, now)?;
            self.db.update_recurring_task(&task)?;
            self.sync.notify_local_change()?;
            self.schedule_recurring(task)?;
            return Ok(());
        }
        if !should_trigger_now(&task, now)? {
            task.next_trigger = compute_next_trigger(&task, Some(now))?;
            apply_end_condition(&mut task);
            self.db.update_recurring_task(&task)?;
            self.sync.notify_local_change()?;
            self.schedule_recurring(task)?;
            return Ok(());
        }
        sanitize_recurring_task(&mut task)?;
        let scheduled_time = task.next_trigger.clone();
        advance_after_trigger(&mut task, now)?;
        self.db.update_recurring_task(&task)?;
        let generated_todo = self.generate_todo(&task, &scheduled_time)?;

        let record =
            self.db
                .create_reminder_record(&task.id, &task.description, ReminderKind::Recurring)?;
        self.sync.notify_local_change()?;
        let settings = self.db.load_settings()?;
        let payload = NotificationPayload {
            record_id: record.id.clone(),
            reminder_id: task.id.clone(),
            reminder_type: ReminderKind::Recurring,
            description: task.description.clone(),
            snooze_minutes: settings.snooze_minutes,
            anniversary: parse_datetime_any(&scheduled_time)
                .and_then(|occurrence| anniversary(&task, occurrence)),
            scheduled_time: Some(scheduled_time),
            sound: false,
            advance_of: None,
            point_index: None,
            point_count: None,
            generated_todo,
            family: None,
        };
        self.present(payload, &settings)?;

        self.schedule_recurring(task)?;
        Ok(())
    }

    /// 提前提醒（v3.2.0）到点：在下次触发之前提醒一次，不改下次触发。以下情况不弹出：
    /// 还没到或已过下次触发、下次已被临时提醒替代、在设置或修改提醒之前就已过去（不补发）、
    /// 提前时间点之后已有这条循环提醒的记录（其他设备已提醒，或期间有临时提醒）。
    fn handle_recurring_advance(&self, task_id: String) -> Result<(), AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(task) = self.db.get_recurring_task(&task_id)? else {
            return Ok(());
        };
        let Some(at) = advance_alert_time(&task) else {
            return Ok(());
        };
        let now = time::now();
        if now < at {
            self.schedule_advance(&task)?;
            return Ok(());
        }
        let next = parse_datetime(&task.next_trigger)?;
        if now >= next || next_is_replaced(&task) {
            return Ok(());
        }
        let changed_after = task
            .updated_at
            .as_deref()
            .and_then(parse_datetime_any)
            .is_some_and(|updated| updated > at);
        if changed_after || self.db.has_reminder_record_since(&task.id, &at)? {
            return Ok(());
        }

        let record =
            self.db
                .create_reminder_record(&task.id, &task.description, ReminderKind::Recurring)?;
        self.sync.notify_local_change()?;
        let settings = self.db.load_settings()?;
        let payload = NotificationPayload {
            record_id: record.id.clone(),
            reminder_id: task.id.clone(),
            reminder_type: ReminderKind::Recurring,
            description: task.description.clone(),
            snooze_minutes: settings.snooze_minutes,
            scheduled_time: Some(time::format_datetime(&at)),
            sound: false,
            advance_of: Some(task.next_trigger.clone()),
            anniversary: anniversary(&task, next),
            point_index: None,
            point_count: None,
            generated_todo: None,
            family: None,
        };
        self.present(payload, &settings)
    }

    /// 临时提醒到点：提醒一次并清掉临时提醒；替代的那一次若还没到，推进到之后的一次。
    /// 暂停（含已结束）的循环提醒也会提醒，超过补发回溯窗口的只清除不弹出。
    fn handle_recurring_temp(&self, task_id: String) -> Result<(), AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut task) = self.db.get_recurring_task(&task_id)? else {
            return Ok(());
        };
        if task.deleted_at.is_some() || !task.repeat_mode.is_known() {
            return Ok(());
        }
        let Some(temp_text) = task.temp_trigger.clone() else {
            return Ok(());
        };
        let temp = parse_datetime(&temp_text)?;
        let now = time::now();
        if now < temp {
            self.schedule_temp(&task)?;
            return Ok(());
        }
        if !task.is_paused && next_is_replaced(&task) {
            consume_replaced_occurrence(&mut task, now)?;
            self.db.update_recurring_task(&task)?;
        }
        self.db.set_recurring_temp(&task.id, None, None)?;
        task.temp_trigger = None;
        task.temp_replaces = None;
        self.cancel_temp(&task.id);
        if temp < now - Duration::days(MISSED_REMINDER_LOOKBACK_DAYS) {
            self.sync.notify_local_change()?;
            self.schedule_recurring(task)?;
            return Ok(());
        }

        // 临时提醒替代的就是这一次，同样生成待办（v3.2.8）。
        let generated_todo = self.generate_todo(&task, &temp_text)?;
        let record =
            self.db
                .create_reminder_record(&task.id, &task.description, ReminderKind::Recurring)?;
        self.sync.notify_local_change()?;
        let settings = self.db.load_settings()?;
        let payload = NotificationPayload {
            record_id: record.id.clone(),
            reminder_id: task.id.clone(),
            reminder_type: ReminderKind::Recurring,
            description: task.description.clone(),
            snooze_minutes: settings.snooze_minutes,
            scheduled_time: Some(temp_text),
            sound: false,
            advance_of: None,
            anniversary: None,
            point_index: None,
            point_count: None,
            generated_todo,
            family: None,
        };
        self.present(payload, &settings)?;
        self.schedule_recurring(task)?;
        Ok(())
    }

    /// 到点生成便签待办（v3.2.8）：勾选了且这一天还没生成过时新建，返回弹窗中显示的待办；
    /// 已有同 ID 的行（其他设备已生成并同步过来）且仍待办时也返回，已完成或删除的不显示。
    fn generate_todo(
        &self,
        task: &RecurringTask,
        occurrence: &str,
    ) -> Result<Option<GeneratedTodo>, AppError> {
        if !is_todo_on_trigger(task) {
            return Ok(None);
        }
        let Some(at) = parse_datetime_any(occurrence) else {
            return Ok(None);
        };
        let id = recurring_todo_id(&task.id, at.date());
        let due_at = time::format_datetime(&recurring_todo_due(at));
        let created = self
            .db
            .create_recurring_todo(&id, &task.description, &task.tags, &due_at)?;
        if created.is_some() {
            self.sync.notify_local_change()?;
            let _ = self.app.emit("data-updated", ());
        }
        let Some(todo) = self.db.get_task(&id)? else {
            return Ok(None);
        };
        if todo.deleted_at.is_some() || todo.status == TaskStatus::Completed {
            return Ok(None);
        }
        Ok(Some(GeneratedTodo {
            task_id: id,
            due_at: todo.due_at.unwrap_or(due_at),
        }))
    }

    fn handle_task(&self, task_id: String) -> Result<(), AppError> {
        let _guard = self.fire_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(task) = self.db.get_task(&task_id)? else {
            return Ok(());
        };
        if task.deleted_at.is_some() || task.status == TaskStatus::Completed {
            return Ok(());
        }
        let Some(reminder_time) = task.reminder_time.clone() else {
            return Ok(());
        };
        // 与循环提醒一致：计时器若提前醒来，只重新排程。
        // 等待时间向上取整后，到点或略过目标时间才会真正弹出。
        if is_future(&reminder_time)? {
            self.schedule_task(task)?;
            return Ok(());
        }
        // 本次提醒时间之后已有提醒记录，说明已经触发过（计时器与巡检重复命中、
        // 或其他设备已触发并同步过来），不再重复弹出；多次提醒时推进到下一个提醒点。
        let scheduled = parse_datetime(&reminder_time)?;
        if self.db.has_reminder_record_since(&task.id, &scheduled)? {
            self.advance_task_cursor(&task)?;
            return Ok(());
        }

        let record =
            self.db
                .create_reminder_record(&task.id, &task.description, ReminderKind::Task)?;
        self.sync.notify_local_change()?;
        let settings = self.db.load_settings()?;
        // 多次提醒（v3.2.0）：标出这是第几个提醒点（推迟后的提醒不在提醒点上，不标）。
        let points = reminder_points::points(&task);
        let point_index = points
            .iter()
            .position(|point| *point == scheduled)
            .map(|index| index as u32 + 1);
        let payload = NotificationPayload {
            record_id: record.id.clone(),
            reminder_id: task.id.clone(),
            reminder_type: ReminderKind::Task,
            description: task.description.clone(),
            snooze_minutes: settings.snooze_minutes,
            scheduled_time: Some(reminder_time),
            sound: false,
            advance_of: None,
            anniversary: None,
            point_index,
            point_count: point_index.map(|_| points.len() as u32),
            generated_todo: None,
            family: None,
        };
        self.present(payload, &settings)?;
        self.advance_task_cursor(&task)?;
        Ok(())
    }

    /// 多次提醒（v3.2.0）：当前提醒点已处理后，把提醒时间推进到下一个还没到的提醒点并重新计时。
    /// 离线错过的提醒点不逐个补发。不是多次提醒或已是最后一个提醒点时不变。
    fn advance_task_cursor(&self, task: &Task) -> Result<(), AppError> {
        let Some(next) = reminder_points::next_point_after(task, time::now()) else {
            return Ok(());
        };
        let next = time::format_datetime(&next);
        if task.reminder_time.as_deref() == Some(next.as_str()) {
            return Ok(());
        }
        self.db.set_task_reminder_time(&task.id, Some(&next))?;
        if let Some(updated) = self.db.get_task(&task.id)? {
            self.schedule_task(updated)?;
        }
        emit_sticky_note_reminder(&self.app, &task.id, Some(next));
        self.sync.notify_local_change()?;
        let _ = self.app.emit("data-updated", ());
        Ok(())
    }
}

/// 按当前库状态对账待处理队列：移除记录已被处理或删除、待办已完成或删除、
/// 循环提醒已删除的条目，其余原样保留。有条目被移除时返回剩余队列。
fn reconcile_queue(db: &DbManager, queue: &NotificationQueue) -> Option<Vec<NotificationPayload>> {
    queue.retain_pending(|item| match is_still_pending(db, item) {
        Ok(pending) => pending,
        Err(err) => {
            // 读库失败时宁可保留，不能让未处理的提醒悄悄消失。
            eprintln!("[scheduler] 提醒队列对账失败: {}", err);
            true
        }
    })
}

fn is_still_pending(db: &DbManager, item: &NotificationPayload) -> Result<bool, AppError> {
    let Some(record) = db.get_reminder_record(&item.record_id)? else {
        return Ok(false);
    };
    if record.deleted_at.is_some() || record.action != ReminderAction::Pending {
        return Ok(false);
    }
    Ok(match item.reminder_type {
        ReminderKind::Task => db
            .get_task(&item.reminder_id)?
            .is_some_and(|task| task.deleted_at.is_none() && task.status != TaskStatus::Completed),
        ReminderKind::Recurring => db
            .get_recurring_task(&item.reminder_id)?
            .is_some_and(|task| task.deleted_at.is_none()),
        // 家庭提醒的内容不在本机业务库，由 `withdraw_family` 按镜像核对。
        ReminderKind::Family | ReminderKind::Unknown(_) => true,
    })
}

/// 系统通知标题：晚于原定时间 2 分钟以上的（错过的提醒）标注原定时间。
fn native_notification_title(payload: &NotificationPayload, now: NaiveDateTime) -> String {
    let scheduled = payload
        .scheduled_time
        .as_deref()
        .and_then(parse_datetime_any);
    match scheduled {
        Some(time) if now - time > Duration::minutes(2) => {
            format!("错过的提醒 · 原定 {}", time::format_clock(&time.time()))
        }
        _ => match &payload.family {
            Some(family) if family.is_todo() => "家庭待办",
            Some(_) => "家庭日程",
            None => "任务提醒",
        }
        .to_string(),
    }
}

/// 系统通知正文：家庭提醒补上时间、地点与家庭名。
fn native_notification_body(payload: &NotificationPayload, now: NaiveDateTime) -> String {
    let Some(family) = &payload.family else {
        return payload.description.clone();
    };
    let when = family_when(family, now);
    [
        payload.description.as_str(),
        &when,
        &family.location,
        &family.space_name,
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
}

/// 这一次是什么时候：“今天 15:00”“1月9日”。
fn family_when(family: &FamilyReminder, now: NaiveDateTime) -> String {
    let (date, clock) = family
        .starts_at
        .split_once('T')
        .unwrap_or((&family.starts_at, ""));
    let day = match time::parse_date(date) {
        Some(date) if date == now.date() => "今天".to_string(),
        Some(date) if date == now.date() + Duration::days(1) => "明天".to_string(),
        Some(date) => date.format("%-m月%-d日").to_string(),
        None => return String::new(),
    };
    format!("{day} {clock}").trim_end().to_string()
}

/// 发送系统原生通知（全屏程序中也能看到）；失败只记日志，不影响应用内弹窗。
pub(crate) fn send_native_notification(app: &AppHandle, title: &str, body: &str) {
    use tauri_plugin_notification::NotificationExt;
    if let Err(err) = app.notification().builder().title(title).body(body).show() {
        eprintln!("[scheduler] 发送系统通知失败: {}", err);
    }
}

/// 把当前队列推送给提醒弹窗与全屏效果。队列为空时隐藏弹窗、关闭全屏效果。
pub fn publish_queue(app: &AppHandle, queue: &[NotificationPayload]) {
    tray::request_refresh(app);
    if queue.is_empty() {
        attention::dismiss(app);
    } else {
        let update = serde_json::json!({
            "reminderType": queue[0].reminder_type.as_str(),
            "description": queue[0].description,
            "scheduledTime": queue[0].scheduled_time,
            "count": queue.len(),
        });
        for (label, window) in app.webview_windows() {
            if label.starts_with(attention::LABEL_PREFIX) {
                window.emit(ATTENTION_QUEUE_EVENT, &update).ok();
            }
        }
    }
    let Some(window) = app.get_webview_window("notification") else {
        return;
    };
    window.emit(NOTIFICATION_QUEUE_EVENT, queue).ok();
    // 聊天“新消息”卡片（v3.2.4）也用这个窗口：提醒处理完但卡片还在时不隐藏。
    let chat_popup = app
        .try_state::<AppState>()
        .is_some_and(|state| state.sync.chat_alerts().popup_active());
    if queue.is_empty() && !chat_popup {
        window.hide().ok();
    } else {
        fit_popup(app);
    }
}

/// 弹窗现在应有的高度：有提醒时用提醒卡片的高度，只有聊天卡片且带大缩略图时加高。
fn popup_height(reminders_pending: bool, chat: &crate::chat_alert::ChatDigestView) -> f64 {
    if !reminders_pending && chat.popup && chat.wants_tall_card() {
        CHAT_IMAGE_HEIGHT
    } else {
        NOTIFICATION_HEIGHT
    }
}

fn current_popup_height(app: &AppHandle) -> f64 {
    app.try_state::<AppState>()
        .map(|state| {
            popup_height(
                !state.scheduler.queue().snapshot().is_empty(),
                &state.sync.chat_alerts().view(),
            )
        })
        .unwrap_or(NOTIFICATION_HEIGHT)
}

/// 弹窗现在应有的缩放（v3.2.19）：预览时用预览的大小，否则用设置。
fn current_popup_scale(app: &AppHandle) -> f64 {
    let percent = app
        .try_state::<AppState>()
        .and_then(|state| {
            let preview = state.scheduler.lock_preview().scale;
            preview.or_else(|| {
                let prefs = state.db.notification_prefs().ok()?;
                Some(prefs.notification_scale)
            })
        })
        .unwrap_or(NOTIFICATION_SCALE_DEFAULT);
    normalize_notification_scale(percent) as f64 / 100.0
}

/// 弹窗现在应有的逻辑尺寸与缩放。
fn current_popup_size(app: &AppHandle) -> (f64, f64, f64) {
    let scale = current_popup_scale(app);
    (
        NOTIFICATION_WIDTH * scale,
        current_popup_height(app) * scale,
        scale,
    )
}

/// 已显示的弹窗在提醒卡片与聊天卡片之间切换（v3.2.16）或改了弹窗大小（v3.2.19）时调整尺寸：
/// 右下角不动，不换屏幕、不抢焦点。
/// 读取窗口尺寸要等主线程，放在独立线程里。
pub fn fit_popup(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let Some(window) = app.get_webview_window("notification") else {
            return;
        };
        if !window.is_visible().unwrap_or(false) {
            return;
        }
        let (Ok(size), Ok(position), Ok(scale)) = (
            window.inner_size(),
            window.outer_position(),
            window.scale_factor(),
        ) else {
            return;
        };
        let (width, height, zoom) = current_popup_size(&app);
        let width = (width * scale).round() as i32;
        let height = (height * scale).round() as i32;
        let (dx, dy) = (width - size.width as i32, height - size.height as i32);
        // 缩放取整可能差 1 像素，不必调整。
        if dx.abs() <= 1 && dy.abs() <= 1 {
            return;
        }
        let _ = window.set_zoom(zoom);
        let target = tauri::PhysicalPosition::new(position.x - dx, position.y - dy);
        let resized = tauri::PhysicalSize::new(width as u32, height as u32);
        let _ = window.set_position(target);
        let _ = window.set_size(resized);
    });
}

/// 展示提醒弹窗。Mac 上直接通过非激活面板置前，不调用 `show()` / `set_always_on_top()`，
/// 避免 `makeKeyAndOrderFront` 在后台不浮起或把层级降回普通浮动窗口。
fn present_popup(window: &tauri::WebviewWindow, focus: bool) {
    #[cfg(target_os = "macos")]
    {
        let _ = focus;
        crate::notification_panel::present(window);
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.show().ok();
        // 重新置顶：弹窗已在显示、又被其他置顶窗口盖住时提到最上层。
        window.set_always_on_top(true).ok();
        if focus {
            window.set_focus().ok();
        }
    }
}

/// 显示聊天“新消息”卡片（v3.2.4）：复用提醒弹窗窗口。窗口已在显示（有提醒或卡片）时只推送内容，
/// 不移动、不抢焦点；否则按提醒弹窗的位置弹出（同样不抢焦点）。须在后台线程调用。
pub fn show_chat_popup(app: &AppHandle) -> Result<(), AppError> {
    let view = app
        .try_state::<AppState>()
        .map(|state| state.sync.chat_alerts().view())
        .unwrap_or_default();
    if let Some(window) = app.get_webview_window("notification") {
        if window.is_visible().unwrap_or(false) {
            window
                .emit(crate::chat_alert::CHAT_DIGEST_EVENT, &view)
                .ok();
            fit_popup(app);
            crate::notification_panel::present(&window);
            return Ok(());
        }
    }
    let screen_setting = app
        .try_state::<AppState>()
        .and_then(|state| state.db.notification_prefs().ok())
        .map(|prefs| prefs.notification_screen)
        .unwrap_or_default();
    let (window, _) = popup_window(app, &screen_setting)?;
    window
        .emit(crate::chat_alert::CHAT_DIGEST_EVENT, &view)
        .ok();
    present_popup(&window, false);
    Ok(())
}

/// 显示提醒弹窗：按设置放在鼠标所在屏幕或主屏幕工作区的右下角，返回所在屏幕。
fn emit_notification(
    app: &AppHandle,
    queue: &[NotificationPayload],
    screen_setting: &str,
    focus: bool,
) -> Result<Option<Screen>, AppError> {
    let (window, screen) = popup_window(app, screen_setting)?;
    window.emit(NOTIFICATION_QUEUE_EVENT, queue).ok();
    present_popup(&window, focus);
    Ok(screen)
}

/// 取得（必要时创建）提醒弹窗窗口，并按设置放到目标屏幕工作区的右下角。
fn popup_window(
    app: &AppHandle,
    screen_setting: &str,
) -> Result<(tauri::WebviewWindow, Option<Screen>), AppError> {
    let (width, height, zoom) = current_popup_size(app);
    let window = if let Some(existing) = app.get_webview_window("notification") {
        existing
    } else {
        let builder = WebviewWindowBuilder::new(
            app,
            "notification",
            WebviewUrl::App("notification.html".into()),
        );
        // 隐藏较久的页面会被系统挂起，到点弹出时内容与提示音会迟到（v3.2.31）。
        #[cfg(target_os = "macos")]
        let builder = builder
            .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled);
        let window = builder
            .title("提醒通知")
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .resizable(false)
            .accept_first_mouse(true)
            .visible(false)
            .inner_size(width, height)
            .build()
            .map_err(|e| AppError::System(e.to_string()))?;
        crate::notification_panel::install(&window);
        window
    };
    let _ = window.set_shadow(false);
    let _ = window.set_zoom(zoom);

    let screen = attention::target_screen(app, screen_setting);
    if let Some(screen) = screen {
        // 先移到目标屏幕再按逻辑尺寸设大小（跨缩放比例的屏幕时系统会调整窗口大小），
        // 最后按目标屏幕的缩放把右下角对齐工作区。
        let (x, y) = attention::popup_position(&screen, width, height, NOTIFICATION_MARGIN);
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        let _ = window.set_size(tauri::LogicalSize::new(width, height));
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    } else {
        let _ = window.set_size(tauri::LogicalSize::new(width, height));
    }
    Ok((window, screen))
}

fn seconds_until(value: &str) -> Result<u64, AppError> {
    let target = parse_datetime(value)?;
    let now = time::now();
    let millis = target.signed_duration_since(now).num_milliseconds();
    if millis <= 0 {
        return Ok(0);
    }
    // 向上取整到整秒，避免毫秒被截断导致计时器在目标时间前被唤醒，
    // 进而在同一秒内反复触发、产生大量重复记录。
    Ok(((millis + 999) / 1000) as u64)
}

fn parse_datetime(value: &str) -> Result<NaiveDateTime, AppError> {
    parse_datetime_any(value).ok_or_else(|| AppError::Invalid(format!("无法解析时间: {}", value)))
}

pub fn is_future(value: &str) -> Result<bool, AppError> {
    let target = parse_datetime(value)?;
    Ok(target > time::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn future_checks_and_timer_delays_use_the_injected_clock() {
        let _now = time::fix_now("2026-09-30T10:00:00");
        assert!(is_future("2026-09-30T10:00:01").unwrap());
        assert!(!is_future("2026-09-30T10:00:00").unwrap());
        assert!(is_future("not a time").is_err());
        assert_eq!(seconds_until("2026-09-30T10:05").unwrap(), 300);
        // 已过的时间立即触发；不足一秒的向上取整，避免提前醒来。
        assert_eq!(seconds_until("2026-09-30T09:00").unwrap(), 0);
        assert_eq!(seconds_until("2026-09-30T10:00:00.200").unwrap(), 1);
    }

    fn payload(scheduled: Option<&str>) -> NotificationPayload {
        NotificationPayload {
            record_id: "r".to_string(),
            reminder_id: "t".to_string(),
            reminder_type: ReminderKind::Task,
            description: "开会".to_string(),
            snooze_minutes: 5,
            scheduled_time: scheduled.map(str::to_string),
            sound: false,
            advance_of: None,
            anniversary: None,
            point_index: None,
            point_count: None,
            generated_todo: None,
            family: None,
        }
    }

    /// 临时库里放两条未处理的待办提醒，返回库、队列与两条提醒。
    fn queued_reminders() -> (
        DbManager,
        NotificationQueue,
        Vec<NotificationPayload>,
        std::path::PathBuf,
    ) {
        let dir = std::env::temp_dir().join(format!("taskreminder-queue-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let db = DbManager::new(dir.join("taskreminder.db")).unwrap();
        let queue = NotificationQueue::new();
        let items = ["开会", "交周报"]
            .iter()
            .map(|description| {
                let task = db.create_task(description, None).unwrap();
                let record = db
                    .create_reminder_record(&task.id, description, ReminderKind::Task)
                    .unwrap();
                let item = NotificationPayload {
                    record_id: record.id,
                    reminder_id: task.id,
                    description: description.to_string(),
                    ..payload(None)
                };
                queue.push(item.clone());
                item
            })
            .collect();
        (db, queue, items, dir)
    }

    fn queued_ids(queue: &NotificationQueue) -> Vec<String> {
        queue
            .snapshot()
            .into_iter()
            .map(|item| item.record_id)
            .collect()
    }

    #[test]
    fn unrelated_sync_changes_keep_the_whole_queue() {
        let (db, queue, items, dir) = queued_reminders();
        db.create_task("另一台设备新建的待办", None).unwrap();
        assert!(reconcile_queue(&db, &queue).is_none());
        assert_eq!(
            queued_ids(&queue),
            vec![items[0].record_id.clone(), items[1].record_id.clone()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reminders_handled_elsewhere_are_withdrawn_one_by_one() {
        let (db, queue, items, dir) = queued_reminders();
        db.update_reminder_record_action(&items[0].record_id, ReminderAction::Dismissed)
            .unwrap();
        let remaining = reconcile_queue(&db, &queue).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].record_id, items[1].record_id);

        db.complete_task(&items[1].reminder_id).unwrap();
        assert!(reconcile_queue(&db, &queue).unwrap().is_empty());
        assert!(queued_ids(&queue).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deleted_records_and_reminders_are_withdrawn() {
        let (db, queue, items, dir) = queued_reminders();
        db.delete_reminder_record(&items[0].record_id).unwrap();
        db.delete_task(&items[1].reminder_id).unwrap();
        assert!(reconcile_queue(&db, &queue).unwrap().is_empty());

        // 记录已不存在、循环提醒已不存在的条目同样撤下。
        queue.push(NotificationPayload {
            record_id: "missing".to_string(),
            ..payload(None)
        });
        let record = db
            .create_reminder_record("gone", "循环", ReminderKind::Recurring)
            .unwrap();
        queue.push(NotificationPayload {
            record_id: record.id,
            reminder_id: "gone".to_string(),
            reminder_type: ReminderKind::Recurring,
            ..payload(None)
        });
        assert!(reconcile_queue(&db, &queue).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_title_marks_missed_reminders() {
        let now = parse_datetime("2026-09-27T10:00:00").unwrap();
        assert_eq!(
            native_notification_title(&payload(Some("2026-09-27T10:00:00")), now),
            "任务提醒"
        );
        assert_eq!(
            native_notification_title(&payload(Some("2026-09-27T09:59:00")), now),
            "任务提醒"
        );
        assert_eq!(
            native_notification_title(&payload(Some("2026-09-27T08:30:00")), now),
            "错过的提醒 · 原定 08:30"
        );
        assert_eq!(native_notification_title(&payload(None), now), "任务提醒");
    }

    #[test]
    fn family_reminders_say_when_and_where() {
        let now = parse_datetime("2027-01-05T14:30:00").unwrap();
        let reminder = |kind: &str, starts_at: &str, location: &str| NotificationPayload {
            description: "看牙".to_string(),
            family: Some(FamilyReminder {
                space_id: "home".to_string(),
                space_name: "我家".to_string(),
                kind: kind.to_string(),
                entry_id: "e".to_string(),
                occurrence: "once".to_string(),
                starts_at: starts_at.to_string(),
                location: location.to_string(),
            }),
            ..payload(Some("2027-01-05T14:30:00"))
        };
        let event = reminder("event", "2027-01-05T15:00", "口腔医院");
        assert_eq!(native_notification_title(&event, now), "家庭日程");
        assert_eq!(
            native_notification_body(&event, now),
            "看牙 · 今天 15:00 · 口腔医院 · 我家"
        );
        let todo = reminder("todo", "2027-01-09", "");
        assert_eq!(native_notification_title(&todo, now), "家庭待办");
        assert_eq!(native_notification_body(&todo, now), "看牙 · 1月9日 · 我家");
    }
}
