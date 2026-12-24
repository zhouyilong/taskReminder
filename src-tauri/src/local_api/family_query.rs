//! 家庭日历工具的查找、筛选与输出（纯函数，v3.2.27）。数据来自桌面端镜像 [`FamilyBoardData`]。

use std::collections::HashSet;

use chrono::{NaiveDate, NaiveDateTime};
use serde_json::{json, Value};
use task_reminder_core::family::{
    format_date, FamilyBoardData, FamilyEntry, FamilyPerson, FamilyRule, FREQ_DAILY, FREQ_MONTHLY,
    FREQ_WEEKLY, FREQ_YEARLY,
};
use task_reminder_core::family_rules::{self, DoneIndex};
use task_reminder_core::lunar;

use crate::family::mirror;

/// 查找时最多往后看多久来确定“下一次”。
const NEXT_DAYS: i64 = 400;

/// 名称匹配不上（没有，或有多个同名）时的说明。
pub type Unmatched = String;

fn listed<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let names: Vec<&str> = names.collect();
    if names.is_empty() {
        "无".to_string()
    } else {
        names.join("、")
    }
}

/// 按 ID 或名称找家庭。
pub fn find_family<'a>(
    boards: &'a [FamilyBoardData],
    wanted: &str,
) -> Result<&'a FamilyBoardData, Unmatched> {
    if let Some(board) = boards.iter().find(|board| board.space_id == wanted) {
        return Ok(board);
    }
    let named: Vec<_> = boards
        .iter()
        .filter(|board| board.space_name == wanted)
        .collect();
    match named.as_slice() {
        [board] => Ok(board),
        [] => Err(format!(
            "没有叫“{wanted}”的家庭，你的家庭：{}",
            listed(boards.iter().map(|board| board.space_name.as_str()))
        )),
        _ => Err(format!(
            "有 {} 个家庭都叫“{wanted}”，请改用家庭 ID（见 family_list_families）",
            named.len()
        )),
    }
}

/// 按 ID、名称或“我”找还在家里的人。
pub fn find_person<'a>(
    board: &'a FamilyBoardData,
    wanted: &str,
) -> Result<&'a FamilyPerson, Unmatched> {
    let mut active = board.people.iter().filter(|person| person.is_active());
    if wanted == "我" || wanted == "me" {
        return active
            .find(|person| person.id == board.me)
            .ok_or_else(|| "你已不在这个家庭里".to_string());
    }
    let active: Vec<_> = active.collect();
    if let Some(person) = active.iter().find(|person| person.id == wanted) {
        return Ok(person);
    }
    let named: Vec<_> = active.iter().filter(|p| p.name == wanted).collect();
    match named.as_slice() {
        [person] => Ok(person),
        [] => Err(format!(
            "“{}”里没有叫“{wanted}”的家人，现有：{}。不会自动添加家人，请让用户在家庭日历里添加",
            board.space_name,
            listed(active.iter().map(|person| person.name.as_str()))
        )),
        _ => Err(format!(
            "“{}”里有 {} 位家人都叫“{wanted}”，请改用家人 ID（见 family_list_families）",
            board.space_name,
            named.len()
        )),
    }
}

pub fn family_json(board: &FamilyBoardData) -> Value {
    json!({
        "id": board.space_id,
        "name": board.space_name,
        "people": board.people.iter().filter(|person| person.is_active()).map(|person| json!({
            "id": person.id,
            "name": person.name,
            "hasAccount": person.user_id.is_some(),
            "isMe": person.id == board.me,
        })).collect::<Vec<_>>(),
    })
}

fn weekday_name(day: u32) -> &'static str {
    ["一", "二", "三", "四", "五", "六", "日"]
        .get(day.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("")
}

/// 重复规则的说明，与应用里的写法一致（`logic.ts::ruleText`）。
pub fn rule_text(rule: &FamilyRule, start: Option<NaiveDate>) -> String {
    let on = |format: &str| {
        start
            .map(|date| format!(" {}", date.format(format)))
            .unwrap_or_default()
    };
    let base = match rule.freq.as_str() {
        FREQ_DAILY => "每天".to_string(),
        FREQ_WEEKLY => {
            let mut days = rule.weekdays.clone();
            days.sort_unstable();
            let contiguous = days.len() > 2 && days.windows(2).all(|pair| pair[1] == pair[0] + 1);
            let text = match (days.first(), days.last()) {
                _ if days.len() == 7 => "每天".to_string(),
                (Some(first), Some(last)) if contiguous => {
                    format!("周{}至周{}", weekday_name(*first), weekday_name(*last))
                }
                _ => {
                    let names: Vec<_> = days.iter().map(|day| weekday_name(*day)).collect();
                    format!("周{}", names.join("、"))
                }
            };
            if rule.interval > 1 {
                format!("每 {} 周 {text}", rule.interval)
            } else if text == "每天" {
                text
            } else {
                format!("每{text}")
            }
        }
        FREQ_MONTHLY if rule.interval > 1 => format!("每 {} 个月{}", rule.interval, on("%-d 日")),
        FREQ_MONTHLY => format!("每月{}", on("%-d 日")),
        FREQ_YEARLY => format!("每年{}", on("%-m月%-d日")),
        _ => {
            let day = start
                .and_then(lunar::solar_to_lunar)
                .map(|date| format!(" {}", date.label()))
                .unwrap_or_default();
            format!("每年农历{day}")
        }
    };
    match &rule.until {
        Some(until) => format!("{base}，到 {until}"),
        None => base,
    }
}

/// 会提醒到谁（有账号、还在家的人），“我”排在前面；没有设置提醒时为空。
pub fn reminds(board: &FamilyBoardData, entry: &FamilyEntry) -> Vec<String> {
    if entry.reminders.is_empty() {
        return Vec::new();
    }
    let targets = family_rules::reminder_targets(entry, &board.people);
    let mut people: Vec<&FamilyPerson> = board
        .people
        .iter()
        .filter(|person| {
            person
                .active_user()
                .is_some_and(|user| targets.iter().any(|id| id == user))
        })
        .collect();
    people.sort_by_key(|person| person.id != board.me);
    people
        .into_iter()
        .map(|person| {
            if person.id == board.me {
                "我".to_string()
            } else {
                person.name.clone()
            }
        })
        .collect()
}

fn person_name(board: &FamilyBoardData, id: Option<&str>) -> Option<String> {
    let person = board
        .people
        .iter()
        .find(|person| Some(person.id.as_str()) == id)?;
    Some(if person.id == board.me {
        "我".to_string()
    } else {
        mirror::person_label(person)
    })
}

/// 共有的简要字段。
fn brief(board: &FamilyBoardData, entry: &FamilyEntry) -> Value {
    let mut value = json!({
        "id": entry.id,
        "family": board.space_name,
        "kind": entry.kind,
        "title": entry.title,
        "startTime": entry.start_time,
        "endTime": entry.end_time,
        "people": mirror::who_text(board, entry),
        "repeating": entry.is_repeating(),
    });
    if !entry.location.is_empty() {
        value["location"] = json!(entry.location);
    }
    if !entry.note.is_empty() {
        value["hasNote"] = json!(true);
    }
    value
}

/// 一条内容的完整字段；`repeat`、`reminders` 与新建、修改时的参数同一种写法。
pub fn entry_json(board: &FamilyBoardData, entry: &FamilyEntry, now: NaiveDateTime) -> Value {
    let mut value = brief(board, entry);
    value["familyId"] = json!(board.space_id);
    value["location"] = json!(entry.location);
    value["note"] = json!(entry.note);
    value["noteRev"] = json!(entry.note_rev);
    value["startDate"] = json!(entry.start_date);
    value["endDate"] = json!(entry.end_date);
    value["reminders"] = json!(entry.reminders);
    value["reminds"] = json!(reminds(board, entry));
    if let Some(rule) = &entry.rule {
        value["repeat"] = json!(rule);
        value["repeatText"] = json!(rule_text(rule, entry.start()));
    }
    value["updatedBy"] = json!(person_name(board, entry.updated_by.as_deref()));
    value["updatedAt"] = json!(entry.updated_at);
    let done = DoneIndex::new(&board.completions);
    if entry.is_todo() {
        let current =
            family_rules::current_todo(entry, |key| done.is_done(&entry.id, key), now.date());
        value["done"] = json!(current.is_none());
        value["next"] = json!(current.map(|state| json!({
            "occurrence": state.key,
            "date": state.date.map(format_date),
        })));
    } else {
        let next = family_rules::occurrences(
            entry,
            now.date(),
            now.date() + chrono::Duration::days(NEXT_DAYS),
        )
        .into_iter()
        .find(|occurrence| family_rules::ends_at(entry, occurrence) > now);
        value["next"] = json!(next.map(|occurrence| json!({
            "occurrence": occurrence.key,
            "date": format_date(occurrence.start),
        })));
    }
    value
}

/// 查日程的筛选条件；`people` 为各家庭里匹配到的家人 ID。
#[derive(Default)]
pub struct AgendaFilter {
    pub kind: Option<&'static str>,
    pub people: Option<HashSet<String>>,
    pub done: Option<bool>,
}

impl AgendaFilter {
    fn keeps(&self, entry: &FamilyEntry) -> bool {
        self.kind.is_none_or(|kind| entry.kind == kind)
            && self
                .people
                .as_ref()
                .is_none_or(|people| entry.people.iter().any(|id| people.contains(id)))
    }
}

#[derive(Default)]
pub struct Agenda {
    /// 落在范围内的每一次。
    pub items: Vec<Value>,
    /// 范围之前到期、还没完成的待办。
    pub overdue: Vec<Value>,
    /// 没有日期、还没完成的待办。
    pub undated: Vec<Value>,
}

/// 一段日期内的日程与待办（重复的已展开）。`done` 为 `true` 时只看完成了的待办，为 `false` 时不含完成了的。
pub fn agenda(
    boards: &[&FamilyBoardData],
    user_id: &str,
    from: NaiveDate,
    to: NaiveDate,
    filter: &AgendaFilter,
    now: NaiveDateTime,
) -> Agenda {
    let mut out = Agenda::default();
    let mut items: Vec<((String, bool, String), Value)> = Vec::new();
    let mut overdue: Vec<(String, Value)> = Vec::new();
    for board in boards {
        let find = |id: &str| {
            board
                .entries
                .iter()
                .find(|entry| entry.id == id)
                .filter(|entry| filter.keeps(entry))
        };
        let late: HashSet<(String, String)> = mirror::todo_rows(board, user_id, now)
            .into_iter()
            .filter(|row| row.overdue)
            .map(|row| (row.entry_id, row.occurrence))
            .collect();
        for row in mirror::occurrence_rows(board, user_id, from, to, now.date()) {
            let occurrence = row.occurrence;
            let Some(entry) = find(&occurrence.entry_id) else {
                continue;
            };
            let done = occurrence.done_at.is_some();
            match filter.done {
                Some(true) if !done => continue,
                Some(false) if done => continue,
                _ => {}
            }
            let key = (
                occurrence.start_date.clone(),
                entry.start_time.is_some(),
                entry.start_time.clone().unwrap_or_default(),
            );
            let mut value = brief(board, entry);
            value["mine"] = json!(row.mine);
            value["startDate"] = json!(occurrence.start_date);
            if occurrence.end_date != occurrence.start_date {
                value["endDate"] = json!(occurrence.end_date);
            }
            if entry.is_todo() {
                value["done"] = json!(done);
                if done {
                    value["doneBy"] = json!(person_name(board, occurrence.done_by.as_deref()));
                } else if occurrence.missed {
                    // 重复的待办已经到了更新的一次：算没有做，不用补。
                    value["missed"] = json!(true);
                } else if late.contains(&(entry.id.clone(), occurrence.occurrence.clone())) {
                    value["overdue"] = json!(true);
                }
            }
            value["occurrence"] = json!(occurrence.occurrence);
            items.push((key, value));
        }
        if filter.done == Some(true) {
            continue;
        }
        let first = format_date(from);
        for row in mirror::todo_rows(board, user_id, now) {
            let Some(entry) = find(&row.entry_id) else {
                continue;
            };
            let mut value = brief(board, entry);
            value["mine"] = json!(row.mine);
            value["done"] = json!(false);
            value["occurrence"] = json!(row.occurrence);
            match row.date {
                None => out.undated.push(value),
                Some(date) if row.overdue && date < first => {
                    value["startDate"] = json!(date);
                    value["overdue"] = json!(true);
                    overdue.push((date, value));
                }
                Some(_) => {}
            }
        }
    }
    items.sort_by(|a, b| a.0.cmp(&b.0));
    overdue.sort_by(|a, b| a.0.cmp(&b.0));
    out.items = items.into_iter().map(|(_, value)| value).collect();
    out.overdue = overdue.into_iter().map(|(_, value)| value).collect();
    out
}

/// 按标题、地点、备注查找（空格分开的词都要出现，不分大小写）；没有词时全部返回。
/// 标题匹配的在前，其次还没结束的在前，再按日期。
pub fn find<'a>(
    boards: &[&'a FamilyBoardData],
    query: &str,
    kind: Option<&str>,
    now: NaiveDateTime,
) -> Vec<(&'a FamilyBoardData, &'a FamilyEntry, Value)> {
    let terms: Vec<String> = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let has = |text: &str| {
        let text = text.to_lowercase();
        terms.iter().all(|term| text.contains(term.as_str()))
    };
    let mut found: Vec<_> = boards
        .iter()
        .flat_map(|board| board.entries.iter().map(move |entry| (*board, entry)))
        .filter(|(_, entry)| entry.deleted_at.is_none() && kind.is_none_or(|k| entry.kind == k))
        .filter(|(_, entry)| {
            has(&format!(
                "{} {} {}",
                entry.title, entry.location, entry.note
            ))
        })
        .map(|(board, entry)| {
            let value = entry_json(board, entry, now);
            let next = value["next"]["date"].as_str().map(str::to_string);
            let key = (
                !has(&entry.title),
                value["next"].is_null(),
                next.is_none(),
                next,
                entry.title.clone(),
            );
            (key, (board, entry, value))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.into_iter().map(|(_, row)| row).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use task_reminder_core::family::{FREQ_LUNAR_YEARLY, KIND_EVENT, KIND_TODO};

    fn rule(freq: &str, interval: u32, weekdays: &[u32], until: Option<&str>) -> FamilyRule {
        FamilyRule {
            freq: freq.into(),
            interval,
            weekdays: weekdays.to_vec(),
            until: until.map(Into::into),
        }
    }

    #[test]
    fn rules_read_like_the_app() {
        let start = task_reminder_core::family::parse_date("2027-01-31");
        for (value, expected) in [
            (rule(FREQ_DAILY, 1, &[], None), "每天"),
            (
                rule(FREQ_DAILY, 1, &[], Some("2027-03-01")),
                "每天，到 2027-03-01",
            ),
            (rule(FREQ_WEEKLY, 1, &[1, 3], None), "每周一、三"),
            (rule(FREQ_WEEKLY, 1, &[1, 2, 3, 4, 5], None), "每周一至周五"),
            (rule(FREQ_WEEKLY, 2, &[6], None), "每 2 周 周六"),
            (rule(FREQ_MONTHLY, 1, &[], None), "每月 31 日"),
            (rule(FREQ_MONTHLY, 3, &[], None), "每 3 个月 31 日"),
            (rule(FREQ_YEARLY, 1, &[], None), "每年 1月31日"),
            (rule(FREQ_LUNAR_YEARLY, 1, &[], None), "每年农历 腊月廿四"),
        ] {
            assert_eq!(rule_text(&value, start), expected);
        }
    }

    #[test]
    fn people_and_families_must_match_exactly_one() {
        use crate::family::mirror::tests::{board, person};
        let mut home = board(Vec::new());
        assert_eq!(find_person(&home, "我").unwrap().id, "dad");
        assert_eq!(find_person(&home, "mom").unwrap().id, "mom");
        assert!(find_person(&home, "外婆").unwrap_err().contains("mom"));
        let mut twin = person("kid2", None);
        twin.name = "kid".into();
        home.people.push(twin);
        assert!(find_person(&home, "kid2").is_ok(), "重名时用 ID");
        home.people[2].id = "kid1".into();
        assert!(find_person(&home, "kid").unwrap_err().contains("家人 ID"));
        // 已退出的不再匹配。
        home.people[1].left_at = Some("2027-01-01T00:00:00.000Z".into());
        assert!(find_person(&home, "mom").is_err());

        let mut other = board(Vec::new());
        other.space_id = "grandma".into();
        let boards = [home, other];
        assert!(find_family(&boards, "我家").unwrap_err().contains("ID"));
        assert_eq!(find_family(&boards, "grandma").unwrap().space_id, "grandma");
        assert!(find_family(&boards, "老宅").unwrap_err().contains("我家"));
    }

    #[test]
    fn agenda_expands_and_separates_overdue_and_undated() {
        use crate::family::mirror::tests::{board, daily, done, entry};
        let now = crate::time::parse_datetime_any("2027-01-05T12:00:00").unwrap();
        let mut dentist = entry("dentist", KIND_EVENT, Some("2027-01-05"), Some("15:00"));
        dentist.people = vec!["mom".into(), "kid".into()];
        let mut home = board(vec![
            daily(entry("trash", KIND_TODO, Some("2027-01-01"), Some("20:00"))),
            entry("bill", KIND_TODO, Some("2027-01-03"), None),
            entry("shelf", KIND_TODO, None, None),
            entry("milk", KIND_TODO, Some("2027-01-05"), None),
            dentist,
        ]);
        home.completions = vec![done("milk", "once", 5)];
        let day = |text: &str| task_reminder_core::family::parse_date(text).unwrap();
        let run = |filter: &AgendaFilter| {
            agenda(
                &[&home],
                "u-dad",
                day("2027-01-05"),
                day("2027-01-06"),
                filter,
                now,
            )
        };
        let ids = |rows: &[Value]| -> Vec<String> {
            rows.iter()
                .map(|row| row["id"].as_str().unwrap().to_string())
                .collect()
        };
        let all = run(&AgendaFilter::default());
        assert_eq!(ids(&all.items), ["milk", "dentist", "trash", "trash"]);
        assert_eq!(all.items[0]["doneBy"], "mom");
        assert_eq!(all.items[1]["people"], "mom、kid");
        assert_eq!(all.items[1]["mine"], false, "没选到我");
        assert_eq!(all.items[2]["occurrence"], "2027-01-05");
        assert_eq!(ids(&all.overdue), ["bill"]);
        assert_eq!(ids(&all.undated), ["shelf"]);

        let open = run(&AgendaFilter {
            done: Some(false),
            ..Default::default()
        });
        assert_eq!(ids(&open.items), ["dentist", "trash", "trash"]);
        let finished = run(&AgendaFilter {
            done: Some(true),
            ..Default::default()
        });
        assert_eq!(ids(&finished.items), ["milk"]);
        assert!(finished.overdue.is_empty() && finished.undated.is_empty());
        let kids = run(&AgendaFilter {
            people: Some(HashSet::from(["kid".to_string()])),
            ..Default::default()
        });
        assert_eq!(ids(&kids.items), ["dentist"]);
        assert!(kids.overdue.is_empty());
    }

    #[test]
    fn find_ranks_titles_and_upcoming_first_and_shows_the_next_time() {
        use crate::family::mirror::tests::{board, daily, entry};
        let now = crate::time::parse_datetime_any("2027-01-05T21:00:00").unwrap();
        let mut noted = entry("a", KIND_TODO, None, None);
        noted.note = "记得带垃圾袋".into();
        let mut past = entry("b", KIND_EVENT, Some("2027-01-02"), None);
        past.title = "垃圾分类讲座".into();
        let mut trash = daily(entry("c", KIND_EVENT, Some("2027-01-01"), Some("20:00")));
        trash.title = "倒垃圾".into();
        let home = board(vec![noted, past, trash]);
        let found = find(&[&home], "垃圾", None, now);
        let ids: Vec<_> = found
            .iter()
            .map(|(_, entry, _)| entry.id.as_str())
            .collect();
        assert_eq!(ids, ["c", "b", "a"]);
        // 今天 20:00 开始、按 1 小时算已经结束，下一次是明天。
        assert_eq!(found[0].2["next"]["occurrence"], "2027-01-06");
        assert_eq!(found[0].2["repeatText"], "每天");
        assert!(found[1].2["next"].is_null());
        assert_eq!(found[2].2["next"]["occurrence"], "once");
        assert_eq!(found[2].2["noteRev"], 0);
        assert!(find(&[&home], "垃圾 讲座", Some(KIND_TODO), now).is_empty());
    }
}
