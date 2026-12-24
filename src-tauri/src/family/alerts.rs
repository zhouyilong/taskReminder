//! 家庭提醒的判断（纯函数）：什么时候提醒、提醒哪一次、已弹出的还要不要留着。
//!
//! 写记录、弹窗与计时在 `ReminderScheduler`；这里只由镜像与本机状态算结果。

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDateTime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use task_reminder_core::family::{FamilyBoardData, FamilyEntry, KIND_TODO};
use task_reminder_core::family_rules::{self, DoneIndex, Occurrence};
use uuid::Uuid;

use super::mirror::is_mine;
use crate::time;

/// 提醒记录 ID 的命名空间。**不得修改**：改了以后已经提醒过的会再弹一次。
const RECORD_ID_NAMESPACE: &str = "task-reminder/family-reminder/v1";
/// 错过的提醒最多补发几天内的。
const LOOKBACK_DAYS: i64 = 7;
/// 计算下一次计时时往后看多久；更晚的到时再算。
const HORIZON_DAYS: i64 = 1;

/// 弹窗里的家庭提醒：是哪一条的哪一次，以及显示用的内容。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyReminder {
    pub space_id: String,
    pub space_name: String,
    /// `event` / `todo`
    pub kind: String,
    pub entry_id: String,
    pub occurrence: String,
    /// 这一次的开始时刻：`YYYY-MM-DDTHH:mm`，全天为 `YYYY-MM-DD`。改期后与当时的不同，据此撤下。
    pub starts_at: String,
    pub location: String,
}

impl FamilyReminder {
    pub fn is_todo(&self) -> bool {
        self.kind == KIND_TODO
    }
}

/// 到点了、应当弹出的一条。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FamilyAlert {
    pub record_id: String,
    pub title: String,
    /// 提醒时刻（推迟过的为推迟到的时间）。
    pub at: NaiveDateTime,
    pub reminder: FamilyReminder,
}

/// “稍后提醒”：只在本机，同一条的同一次最多一个。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snooze {
    pub until: String,
    pub reminder: FamilyReminder,
}

/// 与镜像一起存放的本机提醒状态。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LocalReminders {
    pub snoozes: Vec<Snooze>,
    /// 本机第一次下载每个家庭的时间：更早的提醒不补，否则刚加入家庭会弹出一串旧提醒。
    pub since: BTreeMap<String, String>,
}

/// 已弹出（或推迟）的提醒现在的状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlertState {
    Pending,
    /// 有人完成了。
    Done,
    /// 已删除、改期、不再与本人相关，或本机关闭了这个家庭的提醒。
    Gone,
}

/// 由“账号 + 内容 + 哪一次 + 提醒时刻”确定的记录 ID（SHA-256 前 16 字节标成 v8 UUID）：
/// 同一账号的多台电脑算出同一个，在一台上处理后另一台也撤下。
pub fn record_id(user_id: &str, entry_id: &str, occurrence: &str, at: NaiveDateTime) -> String {
    let mut hasher = Sha256::new();
    let at = time::format_datetime(&at);
    for part in [RECORD_ID_NAMESPACE, user_id, entry_id, occurrence, &at] {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes).to_string()
}

fn starts_text(entry: &FamilyEntry, occurrence: &Occurrence) -> String {
    let start = family_rules::starts_at(entry, occurrence);
    if entry.is_all_day() {
        time::format_date(&start.date())
    } else {
        start.format("%Y-%m-%dT%H:%M").to_string()
    }
}

fn reminder_of(
    board: &FamilyBoardData,
    entry: &FamilyEntry,
    occurrence: &Occurrence,
) -> FamilyReminder {
    FamilyReminder {
        space_id: board.space_id.clone(),
        space_name: board.space_name.clone(),
        kind: entry.kind.clone(),
        entry_id: entry.id.clone(),
        occurrence: occurrence.key.clone(),
        starts_at: starts_text(entry, occurrence),
        location: entry.location.clone(),
    }
}

/// 早于这个时刻的提醒不补：7 天前、内容最近一次改时间 / 提醒 / 相关的人、本机第一次看到这个家庭。
fn earliest(
    entry: &FamilyEntry,
    since: Option<NaiveDateTime>,
    now: NaiveDateTime,
) -> NaiveDateTime {
    [time::from_utc(&entry.schedule_changed_at), since]
        .into_iter()
        .flatten()
        .fold(now - Duration::days(LOOKBACK_DAYS), NaiveDateTime::max)
}

/// 一个家庭里现在该弹出的提醒。同一条内容错过多个提醒时刻时只看最晚的那个；
/// 那个时刻对应的任何一次已经有记录，就算提醒过了。
pub fn due_alerts(
    board: &FamilyBoardData,
    user_id: &str,
    since: Option<NaiveDateTime>,
    now: NaiveDateTime,
    recorded: impl Fn(&str) -> bool,
) -> Vec<FamilyAlert> {
    let done = DoneIndex::new(&board.completions);
    board
        .entries
        .iter()
        .filter(|entry| !entry.reminders.is_empty() && is_mine(board, entry, user_id))
        .filter_map(|entry| {
            let points = family_rules::reminder_points(entry, earliest(entry, since, now), now);
            let at = points.last()?.at;
            let group: Vec<_> = points.iter().filter(|point| point.at == at).collect();
            let id = |occurrence: &Occurrence| record_id(user_id, &entry.id, &occurrence.key, at);
            if group.iter().any(|point| recorded(&id(&point.occurrence))) {
                return None;
            }
            let occurrence = &group
                .into_iter()
                .find(|point| {
                    !done.is_done(&entry.id, &point.occurrence.key)
                        && (entry.is_todo()
                            || now < family_rules::ends_at(entry, &point.occurrence))
                })?
                .occurrence;
            Some(FamilyAlert {
                record_id: id(occurrence),
                title: entry.title.clone(),
                at,
                reminder: reminder_of(board, entry, occurrence),
            })
        })
        .collect()
}

/// 一天之内的下一个提醒时刻（不含现在）。
pub fn next_point(
    board: &FamilyBoardData,
    user_id: &str,
    now: NaiveDateTime,
) -> Option<NaiveDateTime> {
    let to = now + Duration::days(HORIZON_DAYS);
    board
        .entries
        .iter()
        .filter(|entry| !entry.reminders.is_empty() && is_mine(board, entry, user_id))
        .flat_map(|entry| family_rules::reminder_points(entry, now, to))
        .map(|point| point.at)
        .filter(|at| *at > now)
        .min()
}

/// 已弹出或推迟的提醒是否仍然有效。`board` 为空表示已不在这个家庭。
pub fn alert_state(
    board: Option<&FamilyBoardData>,
    user_id: &str,
    reminder: &FamilyReminder,
) -> AlertState {
    let Some((board, entry)) = board.and_then(|board| {
        let entry = board.entries.iter().find(|e| e.id == reminder.entry_id)?;
        Some((board, entry))
    }) else {
        return AlertState::Gone;
    };
    if DoneIndex::new(&board.completions).is_done(&entry.id, &reminder.occurrence) {
        return AlertState::Done;
    }
    let same_time = family_rules::occurrence_of(entry, &reminder.occurrence)
        .is_some_and(|occurrence| starts_text(entry, &occurrence) == reminder.starts_at);
    if entry.kind == reminder.kind && same_time && is_mine(board, entry, user_id) {
        AlertState::Pending
    } else {
        AlertState::Gone
    }
}

/// 推迟的提醒到点后要弹出的内容（标题等取现在的）；已失效或过期太久时为空。
pub fn snoozed_alert(
    board: Option<&FamilyBoardData>,
    user_id: &str,
    snooze: &Snooze,
    now: NaiveDateTime,
) -> Option<FamilyAlert> {
    let at = time::parse_datetime_any(&snooze.until)?;
    let board = board?;
    if at < now - Duration::days(LOOKBACK_DAYS)
        || alert_state(Some(board), user_id, &snooze.reminder) != AlertState::Pending
    {
        return None;
    }
    let entry = board
        .entries
        .iter()
        .find(|e| e.id == snooze.reminder.entry_id)?;
    let occurrence = family_rules::occurrence_of(entry, &snooze.reminder.occurrence)?;
    Some(FamilyAlert {
        record_id: record_id(user_id, &entry.id, &occurrence.key, at),
        title: entry.title.clone(),
        at,
        reminder: reminder_of(board, entry, &occurrence),
    })
}

#[cfg(test)]
mod tests {
    use super::super::mirror::tests::{board, daily, done, entry};
    use super::*;
    use task_reminder_core::family::KIND_EVENT;

    fn at(text: &str) -> NaiveDateTime {
        time::parse_datetime_any(text).unwrap()
    }

    fn none(_: &str) -> bool {
        false
    }

    /// 周二 15:00–16:00 看牙，提前 60、30 分钟提醒。
    fn dentist() -> FamilyEntry {
        let mut dentist = entry("dentist", KIND_EVENT, Some("2027-01-05"), Some("15:00"));
        dentist.end_time = Some("16:00".into());
        dentist.reminders = vec![60, 30];
        dentist
    }

    fn due(board: &FamilyBoardData, now: &str) -> Vec<(String, String)> {
        due_alerts(board, "u-dad", None, at(now), none)
            .into_iter()
            .map(|a| (a.reminder.occurrence, time::format_datetime(&a.at)))
            .collect()
    }

    #[test]
    fn missed_points_of_one_entry_fire_once() {
        let home = board(vec![dentist()]);
        assert!(due(&home, "2027-01-05T13:59").is_empty());
        assert_eq!(
            due(&home, "2027-01-05T14:00"),
            vec![("once".into(), "2027-01-05T14:00:00".into())]
        );
        // 两个提醒时刻都错过：只补最晚的一个；日程结束后不再补。
        assert_eq!(
            due(&home, "2027-01-05T15:59"),
            vec![("once".into(), "2027-01-05T14:30:00".into())]
        );
        assert!(due(&home, "2027-01-05T16:00").is_empty());
        // 最晚的已经提醒过，不回头补更早的。
        let last = record_id("u-dad", "dentist", "once", at("2027-01-05T14:30"));
        let now = at("2027-01-05T14:40");
        assert!(due_alerts(&home, "u-dad", None, now, |id| id == last).is_empty());
    }

    #[test]
    fn todos_are_made_up_within_a_week_unless_done() {
        let mut home = board(vec![entry(
            "bill",
            KIND_TODO,
            Some("2027-01-05"),
            Some("09:00"),
        )]);
        assert_eq!(due(&home, "2027-01-12T08:00").len(), 1);
        assert!(due(&home, "2027-01-12T09:01").is_empty());
        home.completions = vec![done("bill", "once", 6)];
        assert!(due(&home, "2027-01-05T09:00").is_empty());
    }

    #[test]
    fn points_before_the_last_schedule_change_or_first_download_are_skipped() {
        let mut changed = dentist();
        let instant = at("2027-01-05T14:50")
            .and_local_timezone(chrono::Local)
            .unwrap();
        changed.schedule_changed_at = instant.to_rfc3339();
        assert!(due(&board(vec![changed]), "2027-01-05T14:51").is_empty());

        let home = board(vec![dentist()]);
        let since = Some(at("2027-01-05T14:45"));
        let now = at("2027-01-05T14:51");
        assert!(due_alerts(&home, "u-dad", since, now, none).is_empty());
        assert_eq!(due_alerts(&home, "u-dad", None, now, none).len(), 1);
    }

    #[test]
    fn only_related_people_are_reminded_or_everyone_when_nobody_can_be() {
        let mut home = board(vec![dentist()]);
        let count = |home: &FamilyBoardData, user: &str| {
            due_alerts(home, user, None, at("2027-01-05T14:30"), none).len()
        };
        home.entries[0].people = vec!["mom".into(), "kid".into()];
        assert_eq!((count(&home, "u-mom"), count(&home, "u-dad")), (1, 0));
        home.entries[0].people = vec!["kid".into()];
        assert_eq!((count(&home, "u-mom"), count(&home, "u-dad")), (1, 1));
        assert_eq!(count(&home, "u-stranger"), 0);
    }

    #[test]
    fn repeating_entries_remind_the_latest_open_occurrence() {
        let mut trash = daily(entry("trash", KIND_TODO, Some("2027-01-01"), Some("20:00")));
        // 准时与提前一天：每天 20:00 同时轮到今天和明天的那一次。
        trash.reminders = vec![0, 1440];
        let mut home = board(vec![trash]);
        assert_eq!(due(&home, "2027-01-05T20:00")[0].0, "2027-01-05");
        home.completions = vec![done("trash", "2027-01-05", 6)];
        assert_eq!(due(&home, "2027-01-05T20:00")[0].0, "2027-01-06");
        // 今天的提醒过了，明天那一次不在同一时刻再弹一遍。
        let today = record_id("u-dad", "trash", "2027-01-05", at("2027-01-05T20:00"));
        let now = at("2027-01-05T20:01");
        assert!(due_alerts(&home, "u-dad", None, now, |id| id == today).is_empty());
    }

    #[test]
    fn all_day_entries_use_minutes_from_midnight() {
        let mut trip = entry("trip", KIND_EVENT, Some("2027-01-05"), None);
        trip.end_date = Some("2027-01-07".into());
        trip.reminders = vec![-540];
        let home = board(vec![trip]);
        let alerts = due_alerts(&home, "u-dad", None, at("2027-01-07T23:00"), none);
        assert_eq!(alerts[0].at, at("2027-01-05T09:00"));
        assert_eq!(alerts[0].reminder.starts_at, "2027-01-05");
        assert!(due(&home, "2027-01-08T00:00").is_empty());
    }

    #[test]
    fn next_point_looks_one_day_ahead() {
        let home = board(vec![dentist()]);
        let next = |now: &str| next_point(&home, "u-dad", at(now));
        assert_eq!(next("2027-01-05T14:00"), Some(at("2027-01-05T14:30")));
        assert_eq!(next("2027-01-05T14:30"), None);
        assert_eq!(next("2027-01-03T10:00"), None);
    }

    #[test]
    fn shown_alerts_end_when_done_moved_deleted_or_unrelated() {
        let mut home = board(vec![dentist()]);
        let shown = due_alerts(&home, "u-dad", None, at("2027-01-05T14:30"), none)
            .remove(0)
            .reminder;
        let state = |home: &FamilyBoardData| alert_state(Some(home), "u-dad", &shown);
        assert_eq!(state(&home), AlertState::Pending);
        // 只改标题或备注不影响。
        home.entries[0].title = "洗牙".into();
        assert_eq!(state(&home), AlertState::Pending);

        let mut moved = home.clone();
        moved.entries[0].start_time = Some("17:00".into());
        assert_eq!(state(&moved), AlertState::Gone);
        let mut unrelated = home.clone();
        unrelated.entries[0].people = vec!["mom".into()];
        assert_eq!(state(&unrelated), AlertState::Gone);
        home.completions = vec![done("dentist", "once", 6)];
        assert_eq!(state(&home), AlertState::Done);
        home.entries.clear();
        assert_eq!(state(&home), AlertState::Gone);
        assert_eq!(alert_state(None, "u-dad", &shown), AlertState::Gone);
    }

    #[test]
    fn snoozed_alerts_get_their_own_record_and_stop_when_done() {
        let mut home = board(vec![dentist()]);
        let first = due_alerts(&home, "u-dad", None, at("2027-01-05T14:30"), none).remove(0);
        let snooze = Snooze {
            until: "2027-01-05T14:45:00".into(),
            reminder: first.reminder.clone(),
        };
        let now = at("2027-01-05T14:45");
        let again = snoozed_alert(Some(&home), "u-dad", &snooze, now).unwrap();
        assert_eq!(again.at, now);
        assert_ne!(again.record_id, first.record_id);
        assert_eq!(again.reminder, first.reminder);
        let late = at("2027-01-13T14:45");
        assert!(snoozed_alert(Some(&home), "u-dad", &snooze, late).is_none());
        home.completions = vec![done("dentist", "once", 6)];
        assert!(snoozed_alert(Some(&home), "u-dad", &snooze, now).is_none());
    }

    #[test]
    fn record_id_is_stable_across_computers() {
        // 固定值：改了命名空间或算法会让已提醒过的再弹一次。
        let id = record_id("u-dad", "dentist", "once", at("2027-01-05T14:30"));
        assert_eq!(id, "1aa39f43-ba0b-81d7-9e74-21a72284c9b9");
        assert_ne!(
            id,
            record_id("u-mom", "dentist", "once", at("2027-01-05T14:30"))
        );
    }
}
