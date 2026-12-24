//! 每个家庭的本机镜像：合并增量与写操作结果（纯函数）、展开、待办状态、落盘。

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveDateTime};
use serde::Serialize;
use task_reminder_core::family::{
    FamilyBoardData, FamilyCompletion, FamilyEntry, FamilyMutation, FamilyOccurrence, FamilyPerson,
};
use task_reminder_core::family_rules::{self, DoneIndex};

use super::alerts::LocalReminders;
use crate::errors::AppError;
use crate::time;

/// 某个家庭里的一次（日历用）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyOccurrenceRow {
    pub space_id: String,
    #[serde(flatten)]
    pub occurrence: FamilyOccurrence,
    /// 提醒对象包含本人。
    pub mine: bool,
}

/// 还没完成的待办当前要做的那一次。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyTodoRow {
    pub space_id: String,
    pub entry_id: String,
    pub occurrence: String,
    /// 没有日期的待办为空。
    pub date: Option<String>,
    /// 已过截止时间（全天的过了当天才算）。
    pub overdue: bool,
    pub mine: bool,
}

/// 合并增量：`after` 为请求时的游标。期间镜像已经走到增量之后时丢弃（返回 false），由调用方重新补拉。
pub fn apply_changes(board: &mut FamilyBoardData, delta: FamilyBoardData) -> bool {
    if delta.space_id != board.space_id || delta.seq < board.seq {
        return false;
    }
    board.space_name = delta.space_name;
    board.me = delta.me;
    merge_rows(board, delta.people, delta.entries, delta.completions);
    board.seq = delta.seq;
    true
}

/// 合并一次写操作的结果。返回 true 表示中间还有别人的改动，需要再补拉一次。
pub fn apply_mutation(board: &mut FamilyBoardData, mutation: FamilyMutation) -> bool {
    let FamilyMutation {
        seq,
        people,
        entries,
        completions,
    } = mutation;
    merge_rows(board, people, entries, completions);
    if seq == board.seq + 1 {
        board.seq = seq;
    }
    seq > board.seq
}

fn merge_rows(
    board: &mut FamilyBoardData,
    people: Vec<FamilyPerson>,
    entries: Vec<FamilyEntry>,
    completions: Vec<FamilyCompletion>,
) {
    for person in people {
        match board.people.iter_mut().find(|p| p.id == person.id) {
            Some(existing) if existing.seq <= person.seq => *existing = person,
            Some(_) => {}
            None => board.people.push(person),
        }
    }
    for entry in entries {
        let position = board.entries.iter().position(|e| e.id == entry.id);
        if position.is_some_and(|index| board.entries[index].seq > entry.seq) {
            continue;
        }
        if entry.deleted_at.is_some() {
            if let Some(index) = position {
                board.entries.swap_remove(index);
            }
            board.completions.retain(|row| row.entry_id != entry.id);
        } else if let Some(index) = position {
            board.entries[index] = entry;
        } else {
            board.entries.push(entry);
        }
    }
    for completion in completions {
        let same = |row: &FamilyCompletion| {
            row.entry_id == completion.entry_id && row.occurrence == completion.occurrence
        };
        let position = board.completions.iter().position(same);
        if position.is_some_and(|index| board.completions[index].seq > completion.seq) {
            continue;
        }
        match (position, completion.done_at.is_some()) {
            (Some(index), true) => board.completions[index] = completion,
            (Some(index), false) => {
                board.completions.swap_remove(index);
            }
            (None, true) => board.completions.push(completion),
            (None, false) => {}
        }
    }
}

/// 这条内容会不会提醒这个账号。
pub fn is_mine(board: &FamilyBoardData, entry: &FamilyEntry, user_id: &str) -> bool {
    family_rules::reminder_targets(entry, &board.people)
        .iter()
        .any(|id| id == user_id)
}

pub fn occurrence_rows(
    board: &FamilyBoardData,
    user_id: &str,
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> Vec<FamilyOccurrenceRow> {
    let done = DoneIndex::new(&board.completions);
    let mine: std::collections::HashSet<&str> = board
        .entries
        .iter()
        .filter(|entry| is_mine(board, entry, user_id))
        .map(|entry| entry.id.as_str())
        .collect();
    family_rules::expand(&board.entries, &done, from, to, today)
        .into_iter()
        .map(|occurrence| FamilyOccurrenceRow {
            space_id: board.space_id.clone(),
            mine: mine.contains(occurrence.entry_id.as_str()),
            occurrence,
        })
        .collect()
}

/// 全部没完成的待办，按截止时刻排列，没有日期的在最后。
pub fn todo_rows(board: &FamilyBoardData, user_id: &str, now: NaiveDateTime) -> Vec<FamilyTodoRow> {
    let done = DoneIndex::new(&board.completions);
    let mut rows: Vec<(Option<NaiveDateTime>, FamilyTodoRow)> = board
        .entries
        .iter()
        .filter(|entry| entry.is_todo())
        .filter_map(|entry| {
            let state =
                family_rules::current_todo(entry, |key| done.is_done(&entry.id, key), now.date())?;
            let ends = family_rules::occurrence_of(entry, &state.key)
                .map(|occurrence| family_rules::ends_at(entry, &occurrence));
            Some((
                ends,
                FamilyTodoRow {
                    space_id: board.space_id.clone(),
                    entry_id: entry.id.clone(),
                    occurrence: state.key,
                    date: state.date.map(|date| time::format_date(&date)),
                    overdue: ends.is_some_and(|ends| ends <= now),
                    mine: is_mine(board, entry, user_id),
                },
            ))
        })
        .collect();
    rows.sort_by(|a, b| {
        (a.0.is_none(), a.0, &a.1.entry_id).cmp(&(b.0.is_none(), b.0, &b.1.entry_id))
    });
    rows.into_iter().map(|(_, row)| row).collect()
}

// ---------- 便签 ----------

/// 便签集合、“便签”页与家庭便签窗口里的一条待办。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyTodoCard {
    pub space_id: String,
    pub space_name: String,
    pub entry_id: String,
    pub title: String,
    pub note: String,
    pub note_rev: i64,
    /// 当前要做的那一次；已经全部做完时为空。
    pub occurrence: Option<String>,
    pub date: Option<String>,
    pub time: Option<String>,
    pub overdue: bool,
    pub repeating: bool,
    pub mine: bool,
    /// 谁来做：“全家”或“我、小明”。
    pub who: String,
    /// 第一位相关的人的颜色，没选人时为 `slate`。
    pub color: String,
    pub created_at: String,
    pub updated_at: String,
    /// 最近改过内容的人。
    pub updated_by: String,
}

/// 家人的显示名称；不在家里的注明。
pub fn person_label(person: &FamilyPerson) -> String {
    match (&person.deleted_at, &person.left_at) {
        (Some(_), _) => format!("{}（已移除）", person.name),
        (None, Some(_)) => format!("{}（已退出）", person.name),
        (None, None) => person.name.clone(),
    }
}

/// 相关的人：“我、小明”，没有选人时为“全家”。
pub fn who_text(board: &FamilyBoardData, entry: &FamilyEntry) -> String {
    let names: Vec<String> = entry
        .people
        .iter()
        .filter_map(|id| board.people.iter().find(|person| &person.id == id))
        .map(|person| {
            if person.id == board.me {
                "我".to_string()
            } else {
                person_label(person)
            }
        })
        .collect();
    if names.is_empty() {
        "全家".to_string()
    } else {
        names.join("、")
    }
}

fn person_name(board: &FamilyBoardData, id: Option<&str>) -> String {
    id.and_then(|id| board.people.iter().find(|person| person.id == id))
        .map(|person| person.name.clone())
        .unwrap_or_default()
}

/// 一条待办的卡片，以及用来排序的截止时刻。不是待办时返回空。
pub fn todo_card(
    board: &FamilyBoardData,
    entry: &FamilyEntry,
    user_id: &str,
    now: NaiveDateTime,
) -> Option<(Option<NaiveDateTime>, FamilyTodoCard)> {
    if !entry.is_todo() {
        return None;
    }
    let done = DoneIndex::new(&board.completions);
    let state = family_rules::current_todo(entry, |key| done.is_done(&entry.id, key), now.date());
    let ends = state
        .as_ref()
        .and_then(|state| family_rules::occurrence_of(entry, &state.key))
        .map(|occurrence| family_rules::ends_at(entry, &occurrence));
    let color = entry
        .people
        .iter()
        .find_map(|id| board.people.iter().find(|person| &person.id == id))
        .map_or("slate", |person| person.color.as_str());
    let card = FamilyTodoCard {
        space_id: board.space_id.clone(),
        space_name: board.space_name.clone(),
        entry_id: entry.id.clone(),
        title: entry.title.clone(),
        note: entry.note.clone(),
        note_rev: entry.note_rev,
        date: state
            .as_ref()
            .and_then(|state| state.date)
            .map(|date| time::format_date(&date)),
        occurrence: state.map(|state| state.key),
        time: entry.start_time.clone(),
        overdue: ends.is_some_and(|ends| ends <= now),
        repeating: entry.is_repeating(),
        mine: is_mine(board, entry, user_id),
        who: who_text(board, entry),
        color: color.to_string(),
        created_at: entry.created_at.clone(),
        updated_at: entry.updated_at.clone(),
        updated_by: person_name(board, entry.updated_by.as_deref()),
    };
    Some((ends, card))
}

/// 便签集合里的家庭待办：与自己有关、没完成的；重复的到了那一天才显示。按时间排列，没有时间的在后。
pub fn sticky_todos<'a>(
    boards: impl IntoIterator<Item = &'a FamilyBoardData>,
    user_id: &str,
    now: NaiveDateTime,
) -> Vec<FamilyTodoCard> {
    let today = time::format_date(&now.date());
    let mut cards: Vec<_> = boards
        .into_iter()
        .flat_map(|board| {
            board
                .entries
                .iter()
                .filter_map(|entry| todo_card(board, entry, user_id, now))
        })
        .filter(|(_, card)| card.mine && card.occurrence.is_some())
        .filter(|(_, card)| {
            !card.repeating || card.date.as_deref().is_some_and(|date| date <= &*today)
        })
        .collect();
    cards.sort_by(|(a, x), (b, y)| {
        (a.is_none(), a, &x.created_at, &x.entry_id).cmp(&(
            b.is_none(),
            b,
            &y.created_at,
            &y.entry_id,
        ))
    });
    cards.into_iter().map(|(_, card)| card).collect()
}

// ---------- 落盘 ----------

/// 本机的提醒状态（见 [`super::alerts::LocalReminders`]），与各家庭的镜像放在同一目录。
const REMINDER_FILE: &str = "reminders.json";

pub fn load_reminders(dir: &Path) -> LocalReminders {
    std::fs::read(dir.join(REMINDER_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub fn save_reminders(dir: &Path, reminders: &LocalReminders) -> Result<(), AppError> {
    write_json(dir, REMINDER_FILE, reminders)
}

fn write_json(dir: &Path, name: &str, value: &impl Serialize) -> Result<(), AppError> {
    std::fs::create_dir_all(dir)?;
    let json = serde_json::to_vec(value)
        .map_err(|e| AppError::System(format!("保存家庭日历缓存失败: {}", e)))?;
    let path = dir.join(name);
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, &path)?;
    Ok(())
}

fn board_file(dir: &Path, space_id: &str) -> PathBuf {
    dir.join(format!("{space_id}.json"))
}

/// 读出一个账号缓存的全部家庭；读不懂的文件跳过（之后会重新下载）。
pub fn load_boards(dir: &Path) -> Vec<FamilyBoardData> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    files
        .flatten()
        .filter(|file| file.path().extension().is_some_and(|ext| ext == "json"))
        .filter(|file| file.file_name() != REMINDER_FILE)
        .filter_map(|file| std::fs::read(file.path()).ok())
        .filter_map(|bytes| serde_json::from_slice(&bytes).ok())
        .collect()
}

pub fn save_board(dir: &Path, board: &FamilyBoardData) -> Result<(), AppError> {
    write_json(dir, &format!("{}.json", board.space_id), board)
}

pub fn remove_board(dir: &Path, space_id: &str) {
    let _ = std::fs::remove_file(board_file(dir, space_id));
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use task_reminder_core::family::{FamilyRule, FREQ_DAILY, KIND_EVENT, KIND_TODO};

    pub fn person(id: &str, user: Option<&str>) -> FamilyPerson {
        FamilyPerson {
            id: id.into(),
            user_id: user.map(Into::into),
            name: id.into(),
            color: "blue".into(),
            left_at: None,
            seq: 1,
            deleted_at: None,
        }
    }

    pub fn entry(id: &str, kind: &str, date: Option<&str>, time: Option<&str>) -> FamilyEntry {
        FamilyEntry {
            id: id.into(),
            kind: kind.into(),
            title: id.into(),
            location: String::new(),
            note: String::new(),
            note_rev: 0,
            start_date: date.map(Into::into),
            start_time: time.map(Into::into),
            end_date: None,
            end_time: None,
            rule: None,
            skipped_dates: Vec::new(),
            people: Vec::new(),
            people_changed_at: None,
            people_changed_by: None,
            reminders: if date.is_some() { vec![0] } else { Vec::new() },
            schedule_changed_at: "2026-12-01T00:00:00.000Z".into(),
            seq: 1,
            created_by: None,
            updated_by: None,
            created_at: "2026-12-01T00:00:00.000Z".into(),
            updated_at: "2026-12-01T00:00:00.000Z".into(),
            deleted_at: None,
        }
    }

    pub fn done(entry_id: &str, occurrence: &str, seq: i64) -> FamilyCompletion {
        FamilyCompletion {
            entry_id: entry_id.into(),
            occurrence: occurrence.into(),
            done_by: Some("mom".into()),
            done_at: Some("2027-01-05T10:00:00.000Z".into()),
            seq,
        }
    }

    pub fn board(entries: Vec<FamilyEntry>) -> FamilyBoardData {
        FamilyBoardData {
            space_id: "home".into(),
            space_name: "我家".into(),
            me: "dad".into(),
            seq: 5,
            people: vec![
                person("dad", Some("u-dad")),
                person("mom", Some("u-mom")),
                person("kid", None),
            ],
            entries,
            completions: Vec::new(),
        }
    }

    pub fn daily(mut entry: FamilyEntry) -> FamilyEntry {
        entry.rule = Some(FamilyRule {
            freq: FREQ_DAILY.into(),
            interval: 1,
            weekdays: Vec::new(),
            until: None,
        });
        entry
    }

    fn with_seq(mut entry: FamilyEntry, seq: i64) -> FamilyEntry {
        entry.seq = seq;
        entry
    }

    #[test]
    fn changes_update_remove_and_ignore_older_rows() {
        let mut home = board(vec![
            with_seq(entry("a", KIND_TODO, None, None), 3),
            with_seq(entry("b", KIND_TODO, None, None), 4),
        ]);
        home.completions = vec![done("a", "once", 3), done("b", "once", 4)];
        let mut removed = with_seq(entry("a", KIND_TODO, None, None), 6);
        removed.deleted_at = Some("2027-01-05T10:00:00.000Z".into());
        let mut stale = with_seq(entry("b", KIND_TODO, None, None), 2);
        stale.title = "旧标题".into();
        let mut reopened = done("b", "once", 7);
        reopened.done_at = None;
        let mut delta = board(vec![
            removed,
            stale,
            with_seq(entry("c", KIND_EVENT, Some("2027-01-09"), None), 7),
        ]);
        delta.seq = 7;
        delta.people.clear();
        delta.completions = vec![reopened];
        assert!(apply_changes(&mut home, delta));
        assert_eq!(home.seq, 7);
        assert_eq!(home.people.len(), 3);
        let mut ids: Vec<_> = home.entries.iter().map(|e| e.title.as_str()).collect();
        ids.sort_unstable();
        assert_eq!(ids, vec!["b", "c"]);
        assert!(home.completions.is_empty());

        // 请求发出后镜像已经更新得更靠后：整份丢弃。
        let mut late = board(vec![with_seq(entry("a", KIND_TODO, None, None), 6)]);
        late.seq = 6;
        assert!(!apply_changes(&mut home, late));
        assert_eq!(home.entries.len(), 2);
    }

    #[test]
    fn mutation_advances_only_when_nothing_was_missed() {
        let mut home = board(Vec::new());
        let next = |seq| FamilyMutation {
            seq,
            entries: vec![with_seq(entry("a", KIND_TODO, None, None), seq)],
            ..Default::default()
        };
        assert!(!apply_mutation(&mut home, next(6)));
        assert_eq!(home.seq, 6);
        // 中间有别人的改动：内容先显示，序号不动，等补拉。
        assert!(apply_mutation(&mut home, next(9)));
        assert_eq!(home.seq, 6);
        assert_eq!(home.entries[0].seq, 9);
        // 没有变化的写操作（序号不变）不需要补拉。
        assert!(!apply_mutation(
            &mut home,
            FamilyMutation {
                seq: 6,
                ..Default::default()
            }
        ));
    }

    #[test]
    fn sticky_todos_are_mine_unfinished_and_due() {
        let now = time::parse_datetime_any("2027-01-05T12:00:00").unwrap();
        let mut for_mom = entry("moms", KIND_TODO, None, None);
        for_mom.people = vec!["mom".into()];
        let mut shared = entry("shared", KIND_TODO, Some("2027-01-05"), Some("20:00"));
        shared.people = vec!["dad".into(), "kid".into()];
        let mut home = board(vec![
            entry("someday", KIND_TODO, None, None),
            shared,
            entry("late", KIND_TODO, Some("2027-01-03"), None),
            // 不重复的还没到日期也显示，重复的到了那一天才显示。
            entry("future", KIND_TODO, Some("2027-02-01"), None),
            daily(entry("trash", KIND_TODO, Some("2027-01-01"), Some("21:00"))),
            daily(entry("trash-done", KIND_TODO, Some("2027-01-01"), None)),
            daily(entry("not-yet", KIND_TODO, Some("2027-01-06"), None)),
            entry("finished", KIND_TODO, None, None),
            entry("meeting", KIND_EVENT, Some("2027-01-05"), None),
            for_mom,
        ]);
        home.completions = vec![
            done("finished", "once", 5),
            done("trash-done", "2027-01-05", 5),
        ];
        let mut other = board(vec![entry("early", KIND_TODO, Some("2027-01-02"), None)]);
        other.space_id = "grandma".into();
        let cards = sticky_todos([&home, &other], "u-dad", now);
        let ids: Vec<_> = cards.iter().map(|card| card.entry_id.as_str()).collect();
        assert_eq!(
            ids,
            ["early", "late", "shared", "trash", "future", "someday"]
        );
        assert!(cards[1].overdue && !cards[2].overdue);
        assert_eq!(
            (cards[2].who.as_str(), cards[2].color.as_str()),
            ("我、kid", "blue")
        );
        assert_eq!(
            (cards[3].who.as_str(), cards[3].color.as_str()),
            ("全家", "slate")
        );
        assert_eq!(cards[3].occurrence.as_deref(), Some("2027-01-05"));
        // 做完的待办仍有卡片（便签窗口据此知道已完成），但没有要做的那一次。
        let finished = home.entries.iter().find(|e| e.id == "finished").unwrap();
        assert!(todo_card(&home, finished, "u-dad", now)
            .unwrap()
            .1
            .occurrence
            .is_none());
    }

    #[test]
    fn todo_rows_show_current_occurrence_and_overdue() {
        let mut home = board(vec![
            entry("someday", KIND_TODO, None, None),
            entry("today", KIND_TODO, Some("2027-01-05"), None),
            entry("noon", KIND_TODO, Some("2027-01-05"), Some("12:00")),
            daily(entry("trash", KIND_TODO, Some("2027-01-01"), Some("20:00"))),
            entry("event", KIND_EVENT, Some("2027-01-05"), None),
        ]);
        home.entries[1].people = vec!["mom".into()];
        let now = time::parse_datetime_any("2027-01-05T13:00").unwrap();
        let rows = todo_rows(&home, "u-dad", now);
        let view: Vec<_> = rows
            .iter()
            .map(|r| {
                (
                    r.entry_id.as_str(),
                    r.occurrence.as_str(),
                    r.overdue,
                    r.mine,
                )
            })
            .collect();
        assert_eq!(
            view,
            vec![
                ("noon", "once", true, true),
                ("trash", "2027-01-05", false, true),
                ("today", "once", false, false),
                ("someday", "once", false, true),
            ]
        );
        home.completions = vec![done("trash", "2027-01-05", 6), done("noon", "once", 6)];
        let rows = todo_rows(&home, "u-dad", now);
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .any(|r| r.entry_id == "trash" && r.date.as_deref() == Some("2027-01-06")));
    }

    #[test]
    fn boards_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let home = board(vec![entry("a", KIND_TODO, None, None)]);
        save_board(dir.path(), &home).unwrap();
        std::fs::write(dir.path().join("broken.json"), b"{").unwrap();
        assert_eq!(load_boards(dir.path()), vec![home]);
        remove_board(dir.path(), "home");
        assert!(load_boards(dir.path()).is_empty());
    }
}
