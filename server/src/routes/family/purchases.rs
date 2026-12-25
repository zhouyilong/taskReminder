//! 采购清单与家庭待办的联动（v3.2.28）。
//!
//! 一条家庭待办对应一批采购项：备注是勾选清单，待办勾完成 = 东西已买到、待入库；
//! 采购页的入库、修改与删除反过来更新清单，全部入库后待办自动完成。
//!
//! **加锁顺序固定为先 `family_boards`、后 `inventory_spaces`**：写 `family_entries` 时外键会锁住空间行，
//! 反过来会死锁。凡是可能改动已关联采购项的写操作都经 [`begin_linked`] 开始事务。

use std::collections::HashMap;

use sqlx::{MySql, Transaction};
use task_reminder_core::family::{
    normalize_entry, FamilyEntry, FamilyEntryInput, FamilyMutation, KIND_TODO, MAX_NOTE_CHARS,
    OCCURRENCE_ONCE,
};
use task_reminder_core::inventory::{format_quantity, InventoryPurchase, PURCHASE_RECEIVED};

use super::entries::{check_entry_limit, new_entry, save_completion, save_entry, when_text};
use super::{
    bad, ensure_people, fetch_completion, fetch_entry, format_time, notify_family, owner_space,
    save_seq, Write,
};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 标题里名称合计最多几个字（标题上限 60 字，留出“采购：”与“等 100 项”）。
const TITLE_NAME_CHARS: usize = 44;
const TITLE_NAMES: usize = 3;
/// 清单每行附带的采购备注最多几个字。
const LINE_NOTE_CHARS: usize = 40;
const NOTE_HINT: &str = "勾完成后，在“物品管理 · 采购”里入库。";

// ---------- 清单文字 ----------

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 清单里的一行（不含勾选框），如“牛奶 ×2盒（盒马，低脂）”。
fn line_text(purchase: &InventoryPurchase) -> String {
    let remark = one_line(&purchase.note);
    let mut short: String = remark.chars().take(LINE_NOTE_CHARS).collect();
    if short.chars().count() < remark.chars().count() {
        short.push('…');
    }
    let extras: Vec<String> = [one_line(&purchase.channel), short]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect();
    let mut line = format!(
        "{} ×{}{}",
        one_line(&purchase.name),
        format_quantity(purchase.quantity),
        purchase.unit
    );
    if !extras.is_empty() {
        line.push_str(&format!("（{}）", extras.join("，")));
    }
    line
}

/// 待办标题，如“采购：牛奶、鸡蛋 等 5 项”。
fn todo_title(purchases: &[InventoryPurchase]) -> String {
    let mut names: Vec<String> = Vec::new();
    let mut used = 0;
    for purchase in purchases.iter().take(TITLE_NAMES) {
        let name = one_line(&purchase.name);
        let length = name.chars().count();
        if !names.is_empty() && used + length > TITLE_NAME_CHARS {
            break;
        }
        used += length;
        names.push(name);
    }
    let mut title = format!("采购：{}", names.join("、"));
    if names.len() < purchases.len() {
        title.push_str(&format!(" 等 {} 项", purchases.len()));
    }
    title
}

/// 待办备注：按分类分组的勾选清单。`category` 返回分类的（排序, 名称），未分类为 `None`。
fn todo_note(
    purchases: &[InventoryPurchase],
    category: impl Fn(Option<&str>) -> Option<(i64, String)>,
) -> String {
    let mut groups: Vec<(i64, String, Vec<String>)> = Vec::new();
    for purchase in purchases {
        let (order, name) = category(purchase.category_id.as_deref())
            .unwrap_or_else(|| (i64::MAX, "未分类".to_string()));
        let line = format!("- [ ] {}", line_text(purchase));
        match groups.iter_mut().find(|(_, label, _)| *label == name) {
            Some((_, _, lines)) => lines.push(line),
            None => groups.push((order, name, vec![line])),
        }
    }
    groups.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let single = groups.len() == 1;
    let mut parts: Vec<String> = groups
        .into_iter()
        .map(|(_, name, lines)| {
            if single {
                lines.join("\n")
            } else {
                format!("**{name}**\n\n{}", lines.join("\n"))
            }
        })
        .collect();
    parts.push(NOTE_HINT.to_string());
    parts.join("\n\n")
}

/// 一行清单拆成（勾选框之前含勾选框, 文字）；不是清单行返回 `None`。
fn split_task_line(line: &str) -> Option<(&str, &str)> {
    let body = line.trim_start();
    let rest = body.strip_prefix(['-', '*', '+'])?.trim_start();
    let rest = ["[ ]", "[x]", "[X]"]
        .iter()
        .find_map(|mark| rest.strip_prefix(mark))?;
    Some(line.split_at(line.len() - rest.len()))
}

/// 便签编辑器保存后会加转义或删除线，比较前去掉。
fn plain_text(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek().is_some_and(char::is_ascii_punctuation) => {
                out.extend(chars.next());
            }
            _ => out.push(c),
        }
    }
    one_line(out.trim_start_matches("~~").trim_end_matches("~~"))
}

/// 一项采购在清单里要做的改动。
#[derive(Clone, Debug, PartialEq, Eq)]
enum LineChange {
    Check,
    Replace(String),
    Remove,
}

/// 改动清单里文字为 `text` 的第一行（优先没打勾的）。没有这一行（用户改写过）时返回 `None`。
fn rewrite_line(note: &str, text: &str, change: &LineChange) -> Option<String> {
    let mut lines: Vec<String> = note.split('\n').map(str::to_string).collect();
    let wanted = plain_text(text);
    let found: Vec<(usize, bool)> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            let (mark, body) = split_task_line(line)?;
            (plain_text(body) == wanted).then(|| (index, mark.ends_with("[ ]")))
        })
        .collect();
    let (index, unchecked) = *found
        .iter()
        .find(|(_, unchecked)| *unchecked)
        .or_else(|| found.first())?;
    match change {
        LineChange::Check if !unchecked => return None,
        LineChange::Check => lines[index] = lines[index].replacen("[ ]", "[x]", 1),
        LineChange::Replace(next) => {
            let mark = split_task_line(&lines[index])?.0.to_string();
            lines[index] = format!("{mark} {next}");
        }
        LineChange::Remove => {
            lines.remove(index);
        }
    }
    Some(lines.join("\n"))
}

/// 一批采购项改动前后，清单要怎么改：（原来的文字, 改动）。
fn line_changes(
    before: &[InventoryPurchase],
    after: &[InventoryPurchase],
) -> Vec<(String, LineChange)> {
    let mut out = Vec::new();
    for old in before {
        let text = line_text(old);
        match after.iter().find(|p| p.id == old.id) {
            None => out.push((text, LineChange::Remove)),
            Some(new) => {
                let received = new.status == PURCHASE_RECEIVED && old.status != PURCHASE_RECEIVED;
                // 已入库的只改渠道、备注等记录，清单保持当时的样子。
                if old.status != PURCHASE_RECEIVED && line_text(new) != text {
                    out.push((text.clone(), LineChange::Replace(line_text(new))));
                }
                if received {
                    out.push((line_text(new), LineChange::Check));
                }
            }
        }
    }
    out
}

// ---------- 写入 ----------

/// 开始一次可能改动已关联采购项的事务：空间有日历行时先锁住它。返回日历当前的序号。
pub(crate) async fn begin_linked(
    state: &AppState,
    space_id: &str,
) -> ServerResult<(Transaction<'static, MySql>, Option<i64>)> {
    let exists: Option<i64> =
        sqlx::query_scalar("SELECT seq FROM family_boards WHERE space_id = ?")
            .bind(space_id)
            .fetch_optional(&state.pool)
            .await?;
    if exists.is_none() {
        // 没有打开过家庭日历，也就没有发送过采购。
        return Ok((state.pool.begin().await?, None));
    }
    ensure_people(state, space_id).await?;
    let mut tx = state.pool.begin().await?;
    let seq = super::lock_board(&mut tx, space_id).await?;
    Ok((tx, Some(seq)))
}

/// 发到家庭待办的参数（采购项已由调用方筛选、排序）。
pub(crate) struct NewTodo<'a> {
    pub id: String,
    pub purchases: &'a [InventoryPurchase],
    /// 分类 ID →（排序, 名称）。
    pub categories: &'a HashMap<String, (i64, String)>,
    pub start_date: Option<String>,
    pub start_time: Option<String>,
    pub user_ids: &'a [String],
}

/// 这个 ID 的待办是否已经建过（重复提交）。
pub(crate) async fn todo_exists(write: &mut Write, id: &str) -> ServerResult<bool> {
    match owner_space(&mut write.tx, "family_entries", id).await? {
        Some(owner) if owner == write.space_id => Ok(true),
        Some(_) => Err(ServerError::Conflict("待办 ID 冲突".to_string())),
        None => Ok(false),
    }
}

/// 由一批采购项建一条家庭待办，返回标题。
pub(crate) async fn create_todo(write: &mut Write, todo: NewTodo<'_>) -> ServerResult<String> {
    check_entry_limit(write).await?;
    let people = todo
        .user_ids
        .iter()
        .map(|user_id| {
            write
                .people
                .iter()
                .find(|p| p.active_user() == Some(user_id))
                .map(|p| p.id.clone())
                .ok_or_else(|| bad("负责采购的人不在这个家庭里"))
        })
        .collect::<ServerResult<Vec<_>>>()?;
    let note = todo_note(todo.purchases, |id| {
        id.and_then(|id| todo.categories.get(id).cloned())
    });
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(bad("要买的东西太多，请分几次发送"));
    }
    let entry = new_entry(
        write,
        todo.id.clone(),
        FamilyEntryInput {
            id: todo.id.clone(),
            kind: KIND_TODO.to_string(),
            title: todo_title(todo.purchases),
            note,
            start_date: todo.start_date,
            start_time: todo.start_time,
            people,
            ..Default::default()
        },
    )?;
    save_entry(write, &entry).await?;
    let summary = format!(
        "从采购清单添加了待办（{} 项） · {}",
        todo.purchases.len(),
        when_text(&entry)
    );
    write
        .activity("entry.create", &todo.id, &entry.title, summary)
        .await?;
    Ok(entry.title)
}

/// 采购项改动后更新它们所在的待办。`before` / `after` 为这些待办改动前后的全部采购项（不含已删除的）。
/// 返回原来的事务与日历的新序号（没有改动待办时为空），由调用方提交并通知。
pub(crate) async fn sync_todos(
    tx: Transaction<'static, MySql>,
    board_seq: i64,
    user_id: &str,
    space_id: &str,
    before: &HashMap<String, Vec<InventoryPurchase>>,
    after: &HashMap<String, Vec<InventoryPurchase>>,
) -> ServerResult<(Transaction<'static, MySql>, Option<i64>)> {
    let mut write = Write::in_tx(tx, board_seq + 1, user_id, space_id).await?;
    let mut changed = false;
    let mut entry_ids: Vec<&String> = before.keys().collect();
    entry_ids.sort();
    for entry_id in entry_ids {
        let old = &before[entry_id];
        let new = after.get(entry_id).map(Vec::as_slice).unwrap_or_default();
        changed |= sync_todo(&mut write, entry_id, old, new).await?;
    }
    if !changed {
        return Ok((write.tx, None));
    }
    let seq = write.seq;
    save_seq(&mut write.tx, space_id, seq).await?;
    Ok((write.tx, Some(seq)))
}

async fn sync_todo(
    write: &mut Write,
    entry_id: &str,
    before: &[InventoryPurchase],
    after: &[InventoryPurchase],
) -> ServerResult<bool> {
    let space_id = write.space_id.clone();
    let Some(entry) = fetch_entry(&mut write.tx, &space_id, entry_id)
        .await?
        .filter(|entry| entry.deleted_at.is_none())
    else {
        return Ok(false);
    };
    let done = fetch_completion(&mut write.tx, entry_id, OCCURRENCE_ONCE)
        .await?
        .is_some_and(|row| row.done_at.is_some());
    if done {
        return Ok(false);
    }
    let mut next = entry.clone();
    for (text, change) in line_changes(before, after) {
        if let Some(note) = rewrite_line(&next.note, &text, &change) {
            next.note = note;
        }
    }
    if !after.is_empty() && next.title == todo_title(before) {
        next.title = todo_title(after);
    }
    let emptied = after.is_empty();
    if emptied {
        next.deleted_at = Some(format_time(write.now));
    }
    normalize_note_change(&entry, &mut next)?;
    let edited = next != entry;
    if edited {
        next.updated_by = Some(write.me.id.clone());
        save_entry(write, &next).await?;
    }
    // 只在最后一项入库的那一次完成：之后更正入库记录时，不会把用户重新打开的待办又勾掉。
    let received = |list: &[InventoryPurchase]| list.iter().all(|p| p.status == PURCHASE_RECEIVED);
    let complete =
        !emptied && received(after) && !received(before) && next.is_todo() && !next.is_repeating();
    if complete {
        let (me, now) = (write.me.id.clone(), write.now);
        save_completion(write, entry_id, OCCURRENCE_ONCE, Some((Some(&me), now))).await?;
    }
    let activity = if emptied {
        Some(("entry.delete", "采购项都已删除，删除了待办"))
    } else if complete {
        Some(("entry.complete", "全部入库，完成了"))
    } else if edited {
        Some(("entry.purchase", "采购清单有变化，更新了备注"))
    } else {
        None
    };
    if let Some((action, summary)) = activity {
        write
            .activity(action, entry_id, &next.title, summary.to_string())
            .await?;
    }
    Ok(edited || complete)
}

/// 备注改过时版本加一；清单变长超出上限时放弃这次备注改动，不影响采购本身。
fn normalize_note_change(entry: &FamilyEntry, next: &mut FamilyEntry) -> ServerResult<()> {
    if next.note.chars().count() > MAX_NOTE_CHARS {
        next.note = entry.note.clone();
    }
    normalize_entry(next).map_err(bad)?;
    if next.note != entry.note {
        next.note_rev = entry.note_rev + 1;
    }
    Ok(())
}

/// 提交后通知全体成员家庭日历有改动。
pub(crate) async fn notify_todos(state: &AppState, space_id: &str, seq: Option<i64>) {
    if let Some(seq) = seq {
        notify_family(state, space_id, seq).await;
    }
}

/// 写回序号并提交（发送采购时用）。
pub(crate) async fn finish(write: Write, state: &AppState) -> ServerResult<()> {
    write.finish(state, FamilyMutation::default()).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn purchase(id: &str, name: &str, quantity: f64, unit: &str) -> InventoryPurchase {
        serde_json::from_value(serde_json::json!({
            "id": id, "itemId": null, "name": name, "categoryId": null, "quantity": quantity, "unit": unit,
            "estPrice": null, "channel": "", "link": "", "locationId": null, "assigneeUserId": null,
            "needBy": null, "note": "", "source": "manual", "status": "pending", "receivedQuantity": null,
            "paidAmount": null, "purchaseDate": null, "receivedAt": null, "receivedBy": null,
            "receivedItemId": null, "seq": 1, "createdBy": null, "updatedBy": null, "createdAt": "",
            "updatedAt": "", "deletedAt": null
        }))
        .unwrap()
    }

    #[test]
    fn title_lists_a_few_names() {
        let milk = purchase("1", "牛奶", 2.0, "盒");
        let egg = purchase("2", "鸡蛋", 1.0, "");
        assert_eq!(todo_title(std::slice::from_ref(&milk)), "采购：牛奶");
        assert_eq!(todo_title(&[milk.clone(), egg.clone()]), "采购：牛奶、鸡蛋");
        let many = vec![milk.clone(), egg, milk.clone(), milk];
        assert_eq!(todo_title(&many), "采购：牛奶、鸡蛋、牛奶 等 4 项");
        let long = purchase("3", &"长".repeat(40), 1.0, "");
        let title = todo_title(&vec![long; 100]);
        assert_eq!(title, format!("采购：{} 等 100 项", "长".repeat(40)));
        assert!(title.chars().count() <= task_reminder_core::family::MAX_TITLE_CHARS);
    }

    #[test]
    fn note_groups_by_category() {
        let mut milk = purchase("1", "牛奶", 2.0, "盒");
        milk.category_id = Some("food".into());
        milk.channel = "盒马".into();
        milk.note = "低脂\n第二行".into();
        let soap = purchase("2", "肥皂", 1.5, "");
        let category = |id: Option<&str>| id.map(|_| (1, "食品".to_string()));
        assert_eq!(
            todo_note(std::slice::from_ref(&milk), category),
            format!("- [ ] 牛奶 ×2盒（盒马，低脂 第二行）\n\n{NOTE_HINT}")
        );
        assert_eq!(
            todo_note(&[soap, milk], category),
            format!("**食品**\n\n- [ ] 牛奶 ×2盒（盒马，低脂 第二行）\n\n**未分类**\n\n- [ ] 肥皂 ×1.5\n\n{NOTE_HINT}")
        );
    }

    #[test]
    fn rewrites_only_matching_lines() {
        // 便签编辑器保存后的样子：换了列表符号、加了转义与删除线。
        let note = "**食品**\n\n* [ ] 牛奶 ×2盒\n* [ ] A\\_B ×1\n* [x] ~~鸡蛋 ×1~~\n\n记得带袋子";
        assert_eq!(
            rewrite_line(note, "牛奶 ×2盒", &LineChange::Check).unwrap(),
            note.replace("[ ] 牛奶", "[x] 牛奶")
        );
        assert!(rewrite_line(note, "A_B ×1", &LineChange::Check)
            .unwrap()
            .contains("* [x] A\\_B ×1"));
        // 已经打勾的不再改。
        assert_eq!(rewrite_line(note, "鸡蛋 ×1", &LineChange::Check), None);
        assert!(!rewrite_line(note, "鸡蛋 ×1", &LineChange::Remove)
            .unwrap()
            .contains("鸡蛋"));
        assert!(
            rewrite_line(note, "牛奶 ×2盒", &LineChange::Replace("牛奶 ×3盒".into()))
                .unwrap()
                .contains("* [ ] 牛奶 ×3盒\n")
        );
        // 用户改写过的行、普通文字不动。
        assert_eq!(rewrite_line(note, "牛奶 ×5盒", &LineChange::Remove), None);
        assert_eq!(rewrite_line(note, "记得带袋子", &LineChange::Remove), None);
    }

    #[test]
    fn rewrites_the_unchecked_duplicate_first() {
        let note = "- [x] 牛奶 ×1\n- [ ] 牛奶 ×1";
        assert_eq!(
            rewrite_line(note, "牛奶 ×1", &LineChange::Check).unwrap(),
            "- [x] 牛奶 ×1\n- [x] 牛奶 ×1"
        );
    }

    #[test]
    fn purchase_changes_map_to_lines() {
        let milk = purchase("1", "牛奶", 2.0, "盒");
        let egg = purchase("2", "鸡蛋", 1.0, "");
        let soap = purchase("3", "肥皂", 1.0, "");
        let mut received = milk.clone();
        received.status = PURCHASE_RECEIVED.into();
        let mut more = egg.clone();
        more.quantity = 3.0;
        assert_eq!(
            line_changes(&[milk, egg, soap], &[received.clone(), more]),
            vec![
                ("牛奶 ×2盒".to_string(), LineChange::Check),
                (
                    "鸡蛋 ×1".to_string(),
                    LineChange::Replace("鸡蛋 ×3".to_string())
                ),
                ("肥皂 ×1".to_string(), LineChange::Remove),
            ]
        );
        // 入库后更正记录不影响清单。
        let mut fixed = received.clone();
        fixed.channel = "超市".into();
        assert!(line_changes(&[received], &[fixed]).is_empty());
    }
}
