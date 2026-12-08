//! 今日回顾 / 每周回顾（v3.2.2）：偏好与“已看过”记录存本机设置；设置了下班时间时，
//! 到点显示主窗口并发出 `review-due`，由主窗口决定弹出哪一张回顾卡片（见前端 `review.ts`）。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use chrono::{Duration, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::db::DbManager;
use crate::holidays;
use crate::time::{self, format_date, parse_clock};

pub const REVIEW_DUE_EVENT: &str = "review-due";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewPrefs {
    /// 每天第一次打开主窗口时弹出昨日回顾。
    pub on_first_open: bool,
    /// 每周第一次打开时弹出上周回顾。
    pub weekly: bool,
    /// 下班时间 `HH:MM`，到点弹出今日回顾；空为不设置。
    pub offwork_time: String,
    /// 下班回顾只在法定工作日弹出。
    pub workdays_only: bool,
}

impl Default for ReviewPrefs {
    fn default() -> Self {
        Self {
            on_first_open: true,
            weekly: true,
            offwork_time: String::new(),
            workdays_only: true,
        }
    }
}

impl ReviewPrefs {
    pub fn parse(raw: &str) -> Self {
        serde_json::from_str::<Self>(raw)
            .unwrap_or_default()
            .normalized()
    }

    /// 下班时间统一为 `HH:MM`，无效时视为不设置。
    pub fn normalized(mut self) -> Self {
        self.offwork_time = parse_clock(self.offwork_time.trim())
            .map(|clock| time::format_clock(&clock))
            .unwrap_or_default();
        self
    }
}

/// 已看过的回顾：`daily` 为看过的那一天，`weekly` 为看过的那一周的周一（`YYYY-MM-DD`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewState {
    pub daily: String,
    pub weekly: String,
}

impl ReviewState {
    pub fn parse(raw: &str) -> Self {
        serde_json::from_str(raw).unwrap_or_default()
    }

    /// 记下看过的回顾（只前进不后退，避免补看更早的回顾后又弹出昨天的）。
    pub fn mark(&mut self, scope: &str, key: &str) {
        let target = match scope {
            "week" => &mut self.weekly,
            _ => &mut self.daily,
        };
        if parse_day(key).is_some() && key > target.as_str() {
            *target = key.to_string();
        }
    }
}

fn parse_day(value: &str) -> Option<NaiveDate> {
    time::parse_date(value)
}

/// 下一次下班回顾的时刻（晚于 `now`），没有设置下班时间时为空。
pub fn next_offwork(
    prefs: &ReviewPrefs,
    now: NaiveDateTime,
    is_workday: impl Fn(NaiveDate) -> bool,
) -> Option<NaiveDateTime> {
    let clock = parse_clock(&prefs.offwork_time)?;
    (0..14).find_map(|offset| {
        let date = now.date() + Duration::days(offset);
        let at = date.and_time(clock);
        let allowed = !prefs.workdays_only || is_workday(date);
        (at > now && allowed).then_some(at)
    })
}

/// 主窗口判断是否弹出回顾所需的信息。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStatus {
    pub prefs: ReviewPrefs,
    pub state: ReviewState,
    /// 今天是否为法定工作日（按节假日数据）。
    pub today_is_workday: bool,
    pub today: String,
}

pub fn status(db: &DbManager) -> ReviewStatus {
    let today = time::now().date();
    ReviewStatus {
        prefs: db.review_prefs().unwrap_or_default(),
        state: db.review_state().unwrap_or_default(),
        today_is_workday: holidays::is_workday(today),
        today: format_date(&today),
    }
}

/// 下班时间到点时显示主窗口并通知它弹出今日回顾。修改偏好后调用 `reschedule`。
#[derive(Clone)]
pub struct ReviewService {
    app: AppHandle,
    db: DbManager,
    generation: Arc<AtomicU64>,
}

impl ReviewService {
    pub fn new(app: AppHandle, db: DbManager) -> Self {
        let service = Self {
            app,
            db,
            generation: Arc::new(AtomicU64::new(0)),
        };
        service.reschedule();
        service
    }

    pub fn reschedule(&self) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let prefs = service.db.review_prefs().unwrap_or_default();
                let now = time::now();
                let Some(at) = next_offwork(&prefs, now, holidays::is_workday) else {
                    return;
                };
                // 最多睡一小时再按墙上时间重新判断（系统休眠、改时间）。
                let wait = (at - now).num_milliseconds().clamp(0, 3_600_000) as u64;
                tokio::time::sleep(std::time::Duration::from_millis(wait + 200)).await;
                if service.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                if time::now() >= at {
                    service.fire(at.date());
                }
            }
        });
    }

    fn fire(&self, date: NaiveDate) {
        let state = self.db.review_state().unwrap_or_default();
        if state.daily.as_str() >= format_date(&date).as_str() {
            return;
        }
        if let Ok(prefs) = self.db.notification_prefs() {
            if prefs.is_quiet_now() {
                return;
            }
        }
        crate::tray::show_main(&self.app);
        let _ = self.app.emit(
            REVIEW_DUE_EVENT,
            serde_json::json!({ "scope": "day", "date": format_date(&date) }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse_datetime_any;
    use chrono::Datelike;

    fn at(value: &str) -> NaiveDateTime {
        parse_datetime_any(value).unwrap()
    }

    #[test]
    fn prefs_normalize_the_offwork_time() {
        assert_eq!(
            ReviewPrefs::parse(r#"{"offworkTime":" 9:05 "}"#).offwork_time,
            "09:05"
        );
        assert_eq!(
            ReviewPrefs::parse(r#"{"offworkTime":"25:00"}"#).offwork_time,
            ""
        );
        let defaults = ReviewPrefs::parse("");
        assert!(defaults.on_first_open && defaults.weekly && defaults.workdays_only);
    }

    #[test]
    fn next_offwork_skips_rest_days_when_asked() {
        let prefs = ReviewPrefs {
            offwork_time: "18:00".into(),
            ..ReviewPrefs::default()
        };
        let weekdays = |date: NaiveDate| date.weekday().num_days_from_monday() < 5;
        // 2026-12-04 是周五。
        assert_eq!(
            next_offwork(&prefs, at("2026-12-04T17:00:00"), weekdays),
            Some(at("2026-12-04T18:00:00"))
        );
        assert_eq!(
            next_offwork(&prefs, at("2026-12-04T18:00:00"), weekdays),
            Some(at("2026-12-07T18:00:00"))
        );
        let every_day = ReviewPrefs {
            workdays_only: false,
            ..prefs.clone()
        };
        assert_eq!(
            next_offwork(&every_day, at("2026-12-04T18:30:00"), weekdays),
            Some(at("2026-12-05T18:00:00"))
        );
        assert_eq!(
            next_offwork(&ReviewPrefs::default(), at("2026-12-04T17:00:00"), weekdays),
            None
        );
    }

    #[test]
    fn marking_only_moves_forward() {
        let mut state = ReviewState::default();
        state.mark("day", "2026-12-06");
        state.mark("day", "2026-12-05");
        state.mark("day", "不是日期");
        state.mark("week", "2026-11-30");
        assert_eq!(state.daily, "2026-12-06");
        assert_eq!(state.weekly, "2026-11-30");
    }
}
