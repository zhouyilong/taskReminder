//! 日程与待办：快照与增量、展开、增改删、只改这一次、完成、最近删除与动态。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Datelike, Duration, NaiveDateTime, Utc};
use serde::Deserialize;
use sqlx::{MySqlConnection, Row};
use task_reminder_core::family::{
    apply_patch, default_reminders, format_date, normalize_entry, parse_date, schedule_changed,
    FamilyActivity, FamilyActivityPage, FamilyBoardData, FamilyCompleteRequest, FamilyCompletion,
    FamilyDeleteRequest, FamilyDeleteScope, FamilyEntry, FamilyEntryInput, FamilyEntryPatch,
    FamilyMutation, FamilyOccurrences, FamilyPerson, FamilyRestoreRequest, FamilySplitRequest,
    FamilyTrash, ACTIVITY_PAGE_SIZE, MAX_ENTRIES_PER_SPACE, OCCURRENCE_ONCE,
    SNAPSHOT_COMPLETION_DAYS, TRASH_DAYS,
};
use task_reminder_core::family_rules::{self, DoneIndex, MAX_RANGE_DAYS};
use task_reminder_core::inventory::validate_id;
use task_reminder_core::presence::Presence;

use super::{
    bad, completion_from_row, ensure_people, entry_from_row, fetch_completion, fetch_entry,
    format_time, load_people, now_utc, owner_space, require_family, FamilyUser, Write,
    COMPLETION_COLUMNS, ENTRY_COLUMNS,
};
use crate::error::{ServerError, ServerResult};
use crate::routes::inventory::{family_todo_changed, notify_family_todo, FamilyTodoChange};
use crate::state::AppState;

/// 相关的人最多几位（成员与没有账号的家人合计的上限）。
const MAX_PEOPLE: usize = 30;
/// 同一个人连续修改同一条备注时，这段时间内的动态合并成一条（便签每 5 秒自动保存一次）。
const NOTE_ACTIVITY_MERGE_MINUTES: i64 = 10;

// ---------- 读取 ----------

/// 读取快照（`after` 为空）或增量。同一事务内读取，保证一致。
async fn load_board(
    state: &AppState,
    user_id: &str,
    space_id: &str,
    after: Option<i64>,
) -> ServerResult<FamilyBoardData> {
    let space_name = require_family(&state.pool, user_id, space_id).await?;
    ensure_people(state, space_id).await?;
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query("SELECT seq, min_seq FROM family_boards WHERE space_id = ?")
        .bind(space_id)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| ServerError::NotFound("家庭不存在".to_string()))?;
    let seq: i64 = row.try_get("seq")?;
    if let Some(after) = after {
        if after < row.try_get::<i64, _>("min_seq")? || after > seq {
            return Err(ServerError::Gone("本机数据已过期，请重新加载".to_string()));
        }
    }
    let everyone = load_people(&mut tx, space_id, -1).await?;
    let me = everyone
        .iter()
        .find(|p| p.active_user() == Some(user_id))
        .map(|p| p.id.clone())
        .ok_or_else(|| ServerError::NotFound("你已不是这个家庭的成员".to_string()))?;
    let (entries, completions, people) = match after {
        None => {
            let entries = load_entries(&mut tx, space_id).await?;
            let cutoff =
                format_date((Utc::now() - Duration::days(SNAPSHOT_COMPLETION_DAYS)).date_naive());
            // 不重复的内容不限时间：否则很早以前完成的会重新变成没完成。
            let completions = sqlx::query(
                "SELECT c.entry_id, c.occurrence, c.done_by, c.done_at, c.seq
                 FROM family_completions c
                 INNER JOIN family_entries e ON e.id = c.entry_id AND e.deleted_at IS NULL
                 WHERE c.space_id = ? AND c.done_at IS NOT NULL
                   AND (c.occurrence = ? OR c.occurrence >= ?)",
            )
            .bind(space_id)
            .bind(OCCURRENCE_ONCE)
            .bind(cutoff)
            .fetch_all(&mut *tx)
            .await?;
            (entries, completions, everyone)
        }
        Some(after) => {
            let entries = sqlx::query(&format!(
                "SELECT {ENTRY_COLUMNS} FROM family_entries WHERE space_id = ? AND seq > ?"
            ))
            .bind(space_id)
            .bind(after)
            .fetch_all(&mut *tx)
            .await?
            .iter()
            .map(entry_from_row)
            .collect::<ServerResult<Vec<_>>>()?;
            let completions = sqlx::query(&format!(
                "SELECT {COMPLETION_COLUMNS} FROM family_completions WHERE space_id = ? AND seq > ?"
            ))
            .bind(space_id)
            .bind(after)
            .fetch_all(&mut *tx)
            .await?;
            let people = everyone.into_iter().filter(|p| p.seq > after).collect();
            (entries, completions, people)
        }
    };
    let completions = completions
        .iter()
        .map(completion_from_row)
        .collect::<ServerResult<Vec<_>>>()?;
    tx.commit().await?;
    Ok(FamilyBoardData {
        space_id: space_id.to_string(),
        space_name,
        me,
        seq,
        people,
        entries,
        completions,
    })
}

async fn load_entries(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<Vec<FamilyEntry>> {
    sqlx::query(&format!(
        "SELECT {ENTRY_COLUMNS} FROM family_entries WHERE space_id = ? AND deleted_at IS NULL"
    ))
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .map(entry_from_row)
    .collect()
}

/// `GET /family/spaces/{id}/snapshot`
pub async fn snapshot(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<FamilyBoardData>> {
    Ok(Json(
        load_board(&state, &auth.user_id, &space_id, None).await?,
    ))
}

#[derive(Debug, Deserialize)]
pub struct ChangesQuery {
    after: i64,
}

/// `GET /family/spaces/{id}/changes?after=`：序号大于游标的行（含墓碑）。游标过期返回 410。
pub async fn changes(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
    Query(query): Query<ChangesQuery>,
) -> ServerResult<Json<FamilyBoardData>> {
    Ok(Json(
        load_board(&state, &auth.user_id, &space_id, Some(query.after)).await?,
    ))
}

#[derive(Debug, Deserialize)]
pub struct OccurrencesQuery {
    from: String,
    to: String,
}

/// `GET /family/spaces/{id}/occurrences?from=&to=`：展开重复后的每一次，带完成情况与提醒时刻。
pub async fn occurrences(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
    Query(query): Query<OccurrencesQuery>,
) -> ServerResult<Json<FamilyOccurrences>> {
    let (Some(from), Some(to)) = (parse_date(&query.from), parse_date(&query.to)) else {
        return Err(bad("日期须为 YYYY-MM-DD"));
    };
    if to < from || (to - from).num_days() > MAX_RANGE_DAYS {
        return Err(bad(format!("日期范围最多 {MAX_RANGE_DAYS} 天")));
    }
    let board = load_board(&state, &auth.user_id, &space_id, None).await?;
    let today = Utc::now()
        .with_timezone(&state.config.business_timezone)
        .date_naive();
    let done = DoneIndex::new(&board.completions);
    let rows = family_rules::expand(&board.entries, &done, from, to, today);
    let entries = board
        .entries
        .iter()
        .filter(|entry| rows.iter().any(|row| row.entry_id == entry.id))
        .cloned()
        .collect();
    Ok(Json(FamilyOccurrences {
        seq: board.seq,
        entries,
        occurrences: rows,
    }))
}

// ---------- 文案 ----------

const WEEKDAYS: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];

fn date_text(value: &str) -> String {
    match parse_date(value) {
        Some(date) => format!(
            "{}月{}日 {}",
            date.month(),
            date.day(),
            WEEKDAYS[date.weekday().num_days_from_monday() as usize]
        ),
        None => value.to_string(),
    }
}

/// 如“1月9日 周六 15:00–16:00”；没有日期时为“没有日期”。
pub(super) fn when_text(entry: &FamilyEntry) -> String {
    let Some(start) = entry.start_date.as_deref() else {
        return "没有日期".to_string();
    };
    let mut text = date_text(start);
    if let Some(time) = &entry.start_time {
        text.push_str(&format!(" {time}"));
    }
    match (&entry.end_date, &entry.end_time) {
        (Some(date), Some(time)) => text.push_str(&format!(" – {} {time}", date_text(date))),
        (Some(date), None) => text.push_str(&format!(" – {}", date_text(date))),
        (None, Some(time)) => text.push_str(&format!("–{time}")),
        (None, None) => {}
    }
    text
}

fn kind_text(kind: &str) -> &'static str {
    if kind == task_reminder_core::family::KIND_TODO {
        "待办"
    } else {
        "日程"
    }
}

fn names_text(ids: &[String], people: &[FamilyPerson]) -> String {
    let names: Vec<&str> = ids
        .iter()
        .filter_map(|id| people.iter().find(|p| &p.id == id))
        .map(|p| p.name.as_str())
        .collect();
    if names.is_empty() {
        "全家".to_string()
    } else {
        names.join("、")
    }
}

/// 改了什么，如“时间改为 1月9日 周六 15:00；相关的人改为 妈妈”。只改备注时返回 None。
fn describe_changes(
    before: &FamilyEntry,
    after: &FamilyEntry,
    people: &[FamilyPerson],
) -> Option<String> {
    let mut parts = Vec::new();
    if before.title != after.title {
        parts.push(format!("标题 {} → {}", before.title, after.title));
    }
    if before.kind != after.kind {
        parts.push(format!("改为{}", kind_text(&after.kind)));
    }
    if when_text(before) != when_text(after) {
        parts.push(format!("时间改为 {}", when_text(after)));
    }
    if before.rule != after.rule {
        parts.push(match (&before.rule, &after.rule) {
            (_, None) => "取消了重复".to_string(),
            (None, Some(_)) => "设为重复".to_string(),
            _ => "修改了重复方式".to_string(),
        });
    }
    if before.people != after.people {
        parts.push(format!(
            "相关的人改为 {}",
            names_text(&after.people, people)
        ));
    }
    if before.location != after.location {
        parts.push("修改了地点".to_string());
    }
    if before.reminders != after.reminders {
        parts.push("修改了提醒".to_string());
    }
    if !parts.is_empty() && before.note != after.note {
        parts.push("修改了备注".to_string());
    }
    (!parts.is_empty()).then(|| parts.join("；"))
}

// ---------- 写入 ----------

fn json_text<T: serde::Serialize>(value: &T) -> ServerResult<String> {
    serde_json::to_string(value).map_err(|err| ServerError::Internal(err.to_string()))
}

fn utc_column(value: Option<&String>) -> Option<NaiveDateTime> {
    value
        .and_then(|text| chrono::DateTime::parse_from_rfc3339(text).ok())
        .map(|time| time.naive_utc())
}

/// 整行写入（不存在则新建，存在则覆盖可变字段）。
pub(super) async fn save_entry(write: &mut Write, entry: &FamilyEntry) -> ServerResult<()> {
    let rule = entry.rule.as_ref().map(json_text).transpose()?;
    sqlx::query(
        "INSERT INTO family_entries
           (id, space_id, kind, title, location, note, note_rev, start_date, start_time, end_date, end_time,
            rule, skipped_dates, people, people_changed_at, people_changed_by, reminders,
            schedule_changed_at, seq, created_by, updated_by, created_at, updated_at, deleted_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) AS n
         ON DUPLICATE KEY UPDATE
            kind = n.kind, title = n.title, location = n.location, note = n.note, note_rev = n.note_rev,
            start_date = n.start_date, start_time = n.start_time, end_date = n.end_date, end_time = n.end_time,
            rule = n.rule, skipped_dates = n.skipped_dates, people = n.people,
            people_changed_at = n.people_changed_at, people_changed_by = n.people_changed_by,
            reminders = n.reminders, schedule_changed_at = n.schedule_changed_at, seq = n.seq,
            updated_by = n.updated_by, updated_at = n.updated_at, deleted_at = n.deleted_at",
    )
    .bind(&entry.id)
    .bind(&write.space_id)
    .bind(&entry.kind)
    .bind(&entry.title)
    .bind(&entry.location)
    .bind(&entry.note)
    .bind(entry.note_rev)
    .bind(&entry.start_date)
    .bind(&entry.start_time)
    .bind(&entry.end_date)
    .bind(&entry.end_time)
    .bind(rule)
    .bind(json_text(&entry.skipped_dates)?)
    .bind(json_text(&entry.people)?)
    .bind(utc_column(entry.people_changed_at.as_ref()))
    .bind(&entry.people_changed_by)
    .bind(json_text(&entry.reminders)?)
    .bind(utc_column(Some(&entry.schedule_changed_at)).unwrap_or(write.now))
    .bind(write.seq)
    .bind(&entry.created_by)
    .bind(&entry.updated_by)
    .bind(utc_column(Some(&entry.created_at)).unwrap_or(write.now))
    .bind(write.now)
    .bind(utc_column(entry.deleted_at.as_ref()))
    .execute(&mut *write.tx)
    .await?;
    Ok(())
}

pub(super) async fn save_completion(
    write: &mut Write,
    entry_id: &str,
    occurrence: &str,
    done: Option<(Option<&str>, NaiveDateTime)>,
) -> ServerResult<()> {
    sqlx::query(
        "INSERT INTO family_completions (entry_id, occurrence, space_id, done_by, done_at, seq)
         VALUES (?, ?, ?, ?, ?, ?) AS n
         ON DUPLICATE KEY UPDATE done_by = n.done_by, done_at = n.done_at, seq = n.seq",
    )
    .bind(entry_id)
    .bind(occurrence)
    .bind(&write.space_id)
    .bind(done.and_then(|(by, _)| by))
    .bind(done.map(|(_, at)| at))
    .bind(write.seq)
    .execute(&mut *write.tx)
    .await?;
    Ok(())
}

/// 去重并校验相关的人：新选的须还在家里，原来就有的（已退出）可以保留。
fn normalize_people(
    entry: &mut FamilyEntry,
    kept: &[String],
    people: &[FamilyPerson],
) -> ServerResult<()> {
    let mut out: Vec<String> = Vec::new();
    for id in &entry.people {
        if out.contains(id) {
            continue;
        }
        let known = people.iter().find(|p| &p.id == id);
        if !known.is_some_and(|p| p.is_active() || kept.contains(id)) {
            return Err(bad("相关的人不在这个家庭里，请刷新后重试"));
        }
        out.push(id.clone());
    }
    if out.len() > MAX_PEOPLE {
        return Err(bad(format!("相关的人最多 {MAX_PEOPLE} 位")));
    }
    entry.people = out;
    Ok(())
}

pub(super) async fn check_entry_limit(write: &mut Write) -> ServerResult<()> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM family_entries WHERE space_id = ? AND deleted_at IS NULL",
    )
    .bind(&write.space_id)
    .fetch_one(&mut *write.tx)
    .await?;
    if count >= MAX_ENTRIES_PER_SPACE {
        return Err(bad(format!(
            "每个家庭最多 {MAX_ENTRIES_PER_SPACE} 条日程与待办"
        )));
    }
    Ok(())
}

async fn mutation_of(write: &mut Write, ids: &[&str]) -> ServerResult<FamilyMutation> {
    let mut entries = Vec::new();
    for id in ids {
        entries.extend(fetch_entry(&mut write.tx, &write.space_id, id).await?);
    }
    Ok(FamilyMutation {
        entries,
        ..Default::default()
    })
}

/// 同一个 ID 已经建过（重复提交）时返回现有的行。
async fn existing_entry(write: &mut Write, id: &str) -> ServerResult<Option<FamilyMutation>> {
    match owner_space(&mut write.tx, "family_entries", id).await? {
        Some(owner) if owner == write.space_id => Ok(Some(mutation_of(write, &[id]).await?)),
        Some(_) => Err(ServerError::Conflict("内容 ID 冲突".to_string())),
        None => Ok(None),
    }
}

/// 由输入得到一条校验过的新内容（还没写入）。
pub(super) fn new_entry(
    write: &Write,
    id: String,
    body: FamilyEntryInput,
) -> ServerResult<FamilyEntry> {
    let now = format_time(write.now);
    let me = write.me.id.clone();
    let mut entry = FamilyEntry {
        id,
        kind: body.kind,
        title: body.title,
        location: body.location,
        note: body.note,
        note_rev: 0,
        start_date: body.start_date.filter(|text| !text.trim().is_empty()),
        start_time: body.start_time.filter(|text| !text.trim().is_empty()),
        end_date: body.end_date,
        end_time: body.end_time,
        rule: body.rule,
        skipped_dates: Vec::new(),
        people: body.people,
        people_changed_at: None,
        people_changed_by: None,
        reminders: Vec::new(),
        schedule_changed_at: now.clone(),
        seq: write.seq,
        created_by: Some(me.clone()),
        updated_by: Some(me.clone()),
        created_at: now.clone(),
        updated_at: now.clone(),
        deleted_at: None,
    };
    entry.reminders = body.reminders.unwrap_or_else(|| default_reminders(&entry));
    normalize_people(&mut entry, &[], &write.people)?;
    normalize_entry(&mut entry).map_err(bad)?;
    if !entry.people.is_empty() {
        entry.people_changed_at = Some(now);
        entry.people_changed_by = Some(me);
    }
    Ok(entry)
}

/// `POST /family/spaces/{id}/entries`
pub async fn create_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
    Json(body): Json<FamilyEntryInput>,
) -> ServerResult<(StatusCode, Json<FamilyMutation>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    if let Some(existing) = existing_entry(&mut write, &id).await? {
        return Ok((StatusCode::OK, Json(write.unchanged(existing).await?)));
    }
    check_entry_limit(&mut write).await?;
    let entry = new_entry(&write, id.clone(), body)?;
    save_entry(&mut write, &entry).await?;
    let summary = format!("添加了{} · {}", kind_text(&entry.kind), when_text(&entry));
    write
        .activity("entry.create", &id, &entry.title, summary)
        .await?;
    let mutation = mutation_of(&mut write, &[&id]).await?;
    Ok((
        StatusCode::CREATED,
        Json(write.finish(&state, mutation).await?),
    ))
}

/// 备注已被别人改过：返回 409 与当前内容，由客户端让用户选择用哪一份。
fn note_conflict(entry: FamilyEntry) -> Response {
    (
        StatusCode::CONFLICT,
        Json(serde_json::json!({
            "code": "NOTE_CONFLICT",
            "message": "备注刚被别人改过",
            "entry": entry,
        })),
    )
        .into_response()
}

/// 把修改写到内容上并校验；备注版本不一致时返回 `Ok(None)`。
fn patched(
    write: &Write,
    current: &FamilyEntry,
    patch: &FamilyEntryPatch,
) -> ServerResult<Option<FamilyEntry>> {
    let mut next = current.clone();
    apply_patch(&mut next, patch);
    normalize_people(&mut next, &current.people, &write.people)?;
    normalize_entry(&mut next).map_err(bad)?;
    if next.note != current.note {
        if patch.note_rev != Some(current.note_rev) {
            return Ok(None);
        }
        next.note_rev = current.note_rev + 1;
    }
    let now = format_time(write.now);
    if next.people != current.people {
        next.people_changed_at = Some(now.clone());
        next.people_changed_by = Some(write.me.id.clone());
    }
    if schedule_changed(current, &next) {
        next.schedule_changed_at = now;
    }
    next.updated_by = Some(write.me.id.clone());
    Ok(Some(next))
}

/// 只改了备注：同一个人短时间内连续修改时合并成一条动态。
async fn note_activity(write: &mut Write, entry: &FamilyEntry) -> ServerResult<()> {
    let last = sqlx::query(
        "SELECT id, actor_id, action, target_id, created_at FROM family_activities
         WHERE space_id = ? ORDER BY id DESC LIMIT 1",
    )
    .bind(&write.space_id)
    .fetch_optional(&mut *write.tx)
    .await?;
    if let Some(row) = last {
        let same = row.try_get::<Option<String>, _>("actor_id")?.as_deref() == Some(&write.me.id)
            && row.try_get::<String, _>("action")? == "entry.note"
            && row.try_get::<Option<String>, _>("target_id")?.as_deref() == Some(&entry.id)
            && write.now - row.try_get::<NaiveDateTime, _>("created_at")?
                < Duration::minutes(NOTE_ACTIVITY_MERGE_MINUTES);
        if same {
            return Ok(());
        }
    }
    write
        .activity(
            "entry.note",
            &entry.id,
            &entry.title,
            "修改了备注".to_string(),
        )
        .await
}

/// `PATCH /family/spaces/{id}/entries/{eid}`：只改传了的字段，后写为准；备注须带 `noteRev`。
pub async fn update_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, entry_id)): Path<(String, String)>,
    Json(patch): Json<FamilyEntryPatch>,
) -> ServerResult<Response> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let current = write.entry(&entry_id).await?;
    let Some(next) = patched(&write, &current, &patch)? else {
        write.tx.rollback().await?;
        return Ok(note_conflict(current));
    };
    let same = FamilyEntry {
        updated_by: current.updated_by.clone(),
        ..next.clone()
    } == current;
    if same {
        let mutation = mutation_of(&mut write, &[&entry_id]).await?;
        return Ok(Json(write.unchanged(mutation).await?).into_response());
    }
    save_entry(&mut write, &next).await?;
    match describe_changes(&current, &next, &write.people) {
        Some(summary) => {
            write
                .activity("entry.update", &entry_id, &next.title, summary)
                .await?
        }
        None => note_activity(&mut write, &next).await?,
    }
    let mutation = mutation_of(&mut write, &[&entry_id]).await?;
    Ok(Json(write.finish(&state, mutation).await?).into_response())
}

fn require_occurrence(entry: &FamilyEntry, occurrence: &str) -> ServerResult<()> {
    if !entry.is_repeating() {
        return Err(bad("这条内容不重复"));
    }
    if !family_rules::is_occurrence(entry, occurrence) {
        return Err(bad("这一次已被改动或删除，请刷新后重试"));
    }
    Ok(())
}

/// `POST …/entries/{eid}/split`：只改这一次。原来那次记为跳过，另建一条不重复的内容。
pub async fn split_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, entry_id)): Path<(String, String)>,
    Json(body): Json<FamilySplitRequest>,
) -> ServerResult<Response> {
    let id = validate_id(&body.id).map_err(bad)?;
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    if existing_entry(&mut write, &id).await?.is_some() {
        let mutation = mutation_of(&mut write, &[&entry_id, &id]).await?;
        return Ok(Json(write.unchanged(mutation).await?).into_response());
    }
    let mut series = write.entry(&entry_id).await?;
    require_occurrence(&series, &body.occurrence)?;
    check_entry_limit(&mut write).await?;

    let now = format_time(write.now);
    let occurrence = family_rules::occurrence_of(&series, &body.occurrence)
        .ok_or_else(|| bad("这一次的日期无效"))?;
    let base = FamilyEntry {
        id: id.clone(),
        start_date: Some(format_date(occurrence.start)),
        end_date: series
            .end_date
            .as_ref()
            .map(|_| format_date(occurrence.end)),
        rule: None,
        skipped_dates: Vec::new(),
        created_by: Some(write.me.id.clone()),
        created_at: now,
        seq: write.seq,
        ..series.clone()
    };
    let patch = FamilyEntryPatch {
        rule: Presence::Absent,
        ..body.patch
    };
    let Some(single) = patched(&write, &base, &patch)? else {
        write.tx.rollback().await?;
        return Ok(note_conflict(series));
    };
    series.skipped_dates.push(body.occurrence.clone());
    normalize_entry(&mut series).map_err(bad)?;
    series.updated_by = Some(write.me.id.clone());
    save_entry(&mut write, &series).await?;
    save_entry(&mut write, &single).await?;

    // 已经做完的那一次，拿出来后仍是完成的。
    let done = fetch_completion(&mut write.tx, &entry_id, &body.occurrence)
        .await?
        .filter(|row| row.done_at.is_some());
    if let Some(row) = &done {
        let at = utc_column(row.done_at.as_ref()).unwrap_or(write.now);
        save_completion(
            &mut write,
            &id,
            OCCURRENCE_ONCE,
            Some((row.done_by.as_deref(), at)),
        )
        .await?;
    }
    let changes =
        describe_changes(&base, &single, &write.people).unwrap_or_else(|| "修改了备注".to_string());
    let summary = format!("只改 {} 这次：{changes}", date_text(&body.occurrence));
    write
        .activity("entry.split", &id, &single.title, summary)
        .await?;
    let mut mutation = mutation_of(&mut write, &[&entry_id, &id]).await?;
    mutation.completions = fetch_completion(&mut write.tx, &id, OCCURRENCE_ONCE)
        .await?
        .into_iter()
        .collect();
    Ok(Json(write.finish(&state, mutation).await?).into_response())
}

/// `POST …/entries/{eid}/delete`：只删这一次、这次及以后，或整条。
pub async fn delete_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, entry_id)): Path<(String, String)>,
    Json(body): Json<FamilyDeleteRequest>,
) -> ServerResult<Json<FamilyMutation>> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let found = fetch_entry(&mut write.tx, &space_id, &entry_id)
        .await?
        .ok_or_else(|| ServerError::NotFound("内容不存在".to_string()))?;
    if found.deleted_at.is_some() {
        let mutation = mutation_of(&mut write, &[&entry_id]).await?;
        return Ok(Json(write.unchanged(mutation).await?));
    }
    let mut entry = found;
    let mut scope = body.scope;
    let occurrence = body.occurrence.unwrap_or_default();
    if scope != FamilyDeleteScope::All {
        require_occurrence(&entry, &occurrence)?;
        // 从第一次开始都不要了，就是删除整条。
        if scope == FamilyDeleteScope::After && entry.start_date.as_ref() == Some(&occurrence) {
            scope = FamilyDeleteScope::All;
        }
    }
    let summary = match scope {
        FamilyDeleteScope::One => {
            entry.skipped_dates.push(occurrence.clone());
            format!("删除了 {} 这次", date_text(&occurrence))
        }
        FamilyDeleteScope::After => {
            let last = parse_date(&occurrence).and_then(|date| date.pred_opt());
            if let Some(rule) = entry.rule.as_mut() {
                rule.until = last.map(format_date);
            }
            format!("删除了 {} 及以后", date_text(&occurrence))
        }
        FamilyDeleteScope::All => {
            entry.deleted_at = Some(format_time(write.now));
            format!("删除了{}", kind_text(&entry.kind))
        }
    };
    normalize_entry(&mut entry).map_err(bad)?;
    entry.updated_by = Some(write.me.id.clone());
    save_entry(&mut write, &entry).await?;
    write
        .activity("entry.delete", &entry_id, &entry.title, summary)
        .await?;
    // 整条删除后，清单里的采购项回到待购买，可以重新发送。
    let linked = if entry.deleted_at.is_some() {
        let change = FamilyTodoChange::Visibility;
        family_todo_changed(&mut write.tx, &auth.user_id, &space_id, &entry, change).await?
    } else {
        None
    };
    let mutation = mutation_of(&mut write, &[&entry_id]).await?;
    let mutation = write.finish(&state, mutation).await?;
    notify_family_todo(&state, &space_id, linked).await;
    Ok(Json(mutation))
}

/// `POST …/entries/{eid}/restore`：恢复整条，或（带 `occurrence`）恢复单独删掉的那一次。
pub async fn restore_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, entry_id)): Path<(String, String)>,
    Json(body): Json<FamilyRestoreRequest>,
) -> ServerResult<Json<FamilyMutation>> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let mut entry = fetch_entry(&mut write.tx, &space_id, &entry_id)
        .await?
        .ok_or_else(|| ServerError::NotFound("内容已被彻底删除".to_string()))?;
    let summary = match &body.occurrence {
        Some(occurrence) if entry.deleted_at.is_none() => {
            let before = entry.skipped_dates.len();
            entry.skipped_dates.retain(|date| date != occurrence);
            (entry.skipped_dates.len() != before)
                .then(|| format!("恢复了 {} 这次", date_text(occurrence)))
        }
        Some(_) => return Err(bad("这条内容已删除，请先恢复整条")),
        None if entry.deleted_at.is_some() => {
            check_entry_limit(&mut write).await?;
            entry.deleted_at = None;
            Some(format!("恢复了{}", kind_text(&entry.kind)))
        }
        None => None,
    };
    let Some(summary) = summary else {
        let mutation = mutation_of(&mut write, &[&entry_id]).await?;
        return Ok(Json(write.unchanged(mutation).await?));
    };
    entry.updated_by = Some(write.me.id.clone());
    save_entry(&mut write, &entry).await?;
    // 恢复的内容要带上原来的完成情况：客户端收到删除时已经丢掉了。
    sqlx::query("UPDATE family_completions SET seq = ? WHERE entry_id = ?")
        .bind(write.seq)
        .bind(&entry_id)
        .execute(&mut *write.tx)
        .await?;
    write
        .activity("entry.restore", &entry_id, &entry.title, summary)
        .await?;
    let mut mutation = mutation_of(&mut write, &[&entry_id]).await?;
    mutation.completions = sqlx::query(&format!(
        "SELECT {COMPLETION_COLUMNS} FROM family_completions WHERE entry_id = ?"
    ))
    .bind(&entry_id)
    .fetch_all(&mut *write.tx)
    .await?
    .iter()
    .map(completion_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    let linked = if body.occurrence.is_none() {
        let change = FamilyTodoChange::Visibility;
        family_todo_changed(&mut write.tx, &auth.user_id, &space_id, &entry, change).await?
    } else {
        None
    };
    let mutation = write.finish(&state, mutation).await?;
    notify_family_todo(&state, &space_id, linked).await;
    Ok(Json(mutation))
}

/// `POST …/entries/{eid}/complete`：完成或取消完成。已被别人完成时返回已有结果，不报错。
pub async fn complete_entry(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, entry_id)): Path<(String, String)>,
    Json(body): Json<FamilyCompleteRequest>,
) -> ServerResult<Json<FamilyMutation>> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let entry = write.entry(&entry_id).await?;
    if !entry.is_todo() {
        return Err(bad("只有待办可以标记完成"));
    }
    if !family_rules::is_occurrence(&entry, &body.occurrence) {
        return Err(bad("这一次已被改动或删除，请刷新后重试"));
    }
    let current = fetch_completion(&mut write.tx, &entry_id, &body.occurrence).await?;
    let is_done = current.as_ref().is_some_and(|row| row.done_at.is_some());
    let with = |completion: Option<FamilyCompletion>| FamilyMutation {
        completions: completion.into_iter().collect(),
        ..Default::default()
    };
    if is_done == body.done {
        return Ok(Json(write.unchanged(with(current)).await?));
    }
    let (me, now) = (write.me.id.clone(), write.now);
    let done = body.done.then_some((Some(me.as_str()), now));
    save_completion(&mut write, &entry_id, &body.occurrence, done).await?;
    let mut summary = if body.done {
        "完成了"
    } else {
        "取消了完成"
    }
    .to_string();
    if entry.is_repeating() {
        summary.push_str(&format!(" · {}", date_text(&body.occurrence)));
    }
    let action = if body.done {
        "entry.complete"
    } else {
        "entry.reopen"
    };
    write
        .activity(action, &entry_id, &entry.title, summary)
        .await?;
    // 从采购清单发来的：东西已买到、待入库；取消完成时恢复为待购买（v3.2.28）。
    let change = if body.done {
        FamilyTodoChange::Bought
    } else {
        FamilyTodoChange::Reopened
    };
    let linked =
        family_todo_changed(&mut write.tx, &auth.user_id, &space_id, &entry, change).await?;
    let mutation = with(fetch_completion(&mut write.tx, &entry_id, &body.occurrence).await?);
    let mutation = write.finish(&state, mutation).await?;
    notify_family_todo(&state, &space_id, linked).await;
    Ok(Json(mutation))
}

/// `GET /family/spaces/{id}/trash`：30 天内删除的整条内容。
pub async fn trash(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<FamilyTrash>> {
    require_family(&state.pool, &auth.user_id, &space_id).await?;
    let entries = sqlx::query(&format!(
        "SELECT {ENTRY_COLUMNS} FROM family_entries
         WHERE space_id = ? AND deleted_at >= ? ORDER BY deleted_at DESC LIMIT 500"
    ))
    .bind(&space_id)
    .bind(now_utc() - Duration::days(TRASH_DAYS))
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(entry_from_row)
    .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(FamilyTrash { entries }))
}

#[derive(Debug, Deserialize)]
pub struct ActivityQuery {
    #[serde(default)]
    before: Option<i64>,
}

/// `GET /family/spaces/{id}/activities?before=`
pub async fn activities(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
    Query(query): Query<ActivityQuery>,
) -> ServerResult<Json<FamilyActivityPage>> {
    require_family(&state.pool, &auth.user_id, &space_id).await?;
    let mut activities = sqlx::query(
        "SELECT id, actor_name, action, target_id, target_name, summary, created_at
         FROM family_activities WHERE space_id = ? AND id < ? ORDER BY id DESC LIMIT ?",
    )
    .bind(&space_id)
    .bind(query.before.unwrap_or(i64::MAX))
    .bind(ACTIVITY_PAGE_SIZE + 1)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|row| {
        Ok(FamilyActivity {
            id: row.try_get("id")?,
            actor_name: row.try_get("actor_name")?,
            action: row.try_get("action")?,
            target_id: row.try_get("target_id")?,
            target_name: row.try_get("target_name")?,
            summary: row.try_get("summary")?,
            created_at: format_time(row.try_get("created_at")?),
        })
    })
    .collect::<ServerResult<Vec<_>>>()?;
    let has_more = activities.len() as i64 > ACTIVITY_PAGE_SIZE;
    activities.truncate(ACTIVITY_PAGE_SIZE as usize);
    Ok(Json(FamilyActivityPage {
        activities,
        has_more,
    }))
}
