//! 家庭日历与共同待办（v3.2.27）：家人、日程与待办、完成情况、动态。
//!
//! - 家庭、成员与邀请沿用物品管理的家庭空间；每个接口先校验成员身份，非成员与个人空间一律 404。
//! - 写操作在事务里先锁住 `family_boards` 行、序号加一并写到改动的每一行，同时写动态；
//!   提交后经 SSE `event: family` 通知全体成员，客户端按 `changes?after=` 补拉。
//! - 有账号的家人由 [`ensure_people`] 在每次读写前按成员表核对，不需要在邀请流程里维护。

mod entries;
mod maintenance;
mod people;
pub(crate) mod purchases;

use axum::{extract::FromRequestParts, http::request::Parts};
use chrono::NaiveDateTime;
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, Row, Transaction};
use task_reminder_core::family::{
    pick_color, FamilyCompletion, FamilyEntry, FamilyEventPayload, FamilyMutation, FamilyPerson,
    MAX_PERSON_NAME_CHARS,
};
use task_reminder_core::inventory::SPACE_FAMILY;

use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::routes::inventory::{
    display_name, format_time, load_members, member_ids, now_utc, require_member, source_suffix,
};
use crate::state::AppState;

pub use entries::{
    activities, changes, complete_entry, create_entry, delete_entry, occurrences, restore_entry,
    snapshot, split_entry, trash, update_entry,
};
pub use maintenance::{handle_user_deleted, run_cleanup, spawn_cleanup_task};
pub use people::{create_person, delete_person, update_person};

/// 已登录且家庭日历开启时的请求上下文（依赖物品管理的成员接口，两个开关都要打开）。
pub struct FamilyUser(pub AuthUser);

impl FromRequestParts<AppState> for FamilyUser {
    type Rejection = ServerError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ServerResult<Self> {
        let user = AuthUser::from_request_parts(parts, state).await?;
        if !state.config.family_available() {
            return Err(ServerError::Forbidden(
                "服务端已关闭家庭日历功能".to_string(),
            ));
        }
        Ok(Self(user))
    }
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::BadRequest(message.into())
}

/// 校验是这个家庭的成员，返回家庭名称。
async fn require_family<'e, E>(executor: E, user_id: &str, space_id: &str) -> ServerResult<String>
where
    E: sqlx::Executor<'e, Database = MySql>,
{
    let access = require_member(executor, user_id, space_id).await?;
    if access.kind != SPACE_FAMILY {
        return Err(ServerError::NotFound("家庭不存在".to_string()));
    }
    Ok(access.name)
}

// ---------- 行读取 ----------

const PERSON_COLUMNS: &str = "id, user_id, name, color, left_at, seq, deleted_at";
const ENTRY_COLUMNS: &str =
    "id, kind, title, location, note, note_rev, start_date, start_time, end_date, end_time,
     CAST(rule AS CHAR) AS rule, CAST(skipped_dates AS CHAR) AS skipped_dates,
     CAST(people AS CHAR) AS people, people_changed_at, people_changed_by,
     CAST(reminders AS CHAR) AS reminders, schedule_changed_at, seq, created_by, updated_by,
     created_at, updated_at, deleted_at";
const COMPLETION_COLUMNS: &str = "entry_id, occurrence, done_by, done_at, seq";

fn time_column(row: &MySqlRow, column: &str) -> ServerResult<Option<String>> {
    Ok(row
        .try_get::<Option<NaiveDateTime>, _>(column)?
        .map(format_time))
}

fn json_column<T: serde::de::DeserializeOwned + Default>(
    row: &MySqlRow,
    column: &str,
) -> ServerResult<T> {
    let text: Option<String> = row.try_get(column)?;
    Ok(text
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default())
}

fn person_from_row(row: &MySqlRow) -> ServerResult<FamilyPerson> {
    Ok(FamilyPerson {
        id: row.try_get("id")?,
        user_id: row.try_get("user_id")?,
        name: row.try_get("name")?,
        color: row.try_get("color")?,
        left_at: time_column(row, "left_at")?,
        seq: row.try_get("seq")?,
        deleted_at: time_column(row, "deleted_at")?,
    })
}

fn entry_from_row(row: &MySqlRow) -> ServerResult<FamilyEntry> {
    Ok(FamilyEntry {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        title: row.try_get("title")?,
        location: row.try_get("location")?,
        note: row.try_get("note")?,
        note_rev: row.try_get("note_rev")?,
        start_date: row.try_get("start_date")?,
        start_time: row.try_get("start_time")?,
        end_date: row.try_get("end_date")?,
        end_time: row.try_get("end_time")?,
        rule: json_column(row, "rule")?,
        skipped_dates: json_column(row, "skipped_dates")?,
        people: json_column(row, "people")?,
        people_changed_at: time_column(row, "people_changed_at")?,
        people_changed_by: row.try_get("people_changed_by")?,
        reminders: json_column(row, "reminders")?,
        schedule_changed_at: format_time(row.try_get("schedule_changed_at")?),
        seq: row.try_get("seq")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
        deleted_at: time_column(row, "deleted_at")?,
    })
}

fn completion_from_row(row: &MySqlRow) -> ServerResult<FamilyCompletion> {
    Ok(FamilyCompletion {
        entry_id: row.try_get("entry_id")?,
        occurrence: row.try_get("occurrence")?,
        done_by: row.try_get("done_by")?,
        done_at: time_column(row, "done_at")?,
        seq: row.try_get("seq")?,
    })
}

async fn load_people(
    conn: &mut MySqlConnection,
    space_id: &str,
    after: i64,
) -> ServerResult<Vec<FamilyPerson>> {
    sqlx::query(&format!(
        "SELECT {PERSON_COLUMNS} FROM family_people
         WHERE space_id = ? AND seq > ? ORDER BY user_id IS NULL, created_at, id"
    ))
    .bind(space_id)
    .bind(after)
    .fetch_all(&mut *conn)
    .await?
    .iter()
    .map(person_from_row)
    .collect()
}

async fn fetch_entry(
    conn: &mut MySqlConnection,
    space_id: &str,
    entry_id: &str,
) -> ServerResult<Option<FamilyEntry>> {
    sqlx::query(&format!(
        "SELECT {ENTRY_COLUMNS} FROM family_entries WHERE id = ? AND space_id = ?"
    ))
    .bind(entry_id)
    .bind(space_id)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(entry_from_row)
    .transpose()
}

async fn fetch_completion(
    conn: &mut MySqlConnection,
    entry_id: &str,
    occurrence: &str,
) -> ServerResult<Option<FamilyCompletion>> {
    sqlx::query(&format!(
        "SELECT {COMPLETION_COLUMNS} FROM family_completions WHERE entry_id = ? AND occurrence = ?"
    ))
    .bind(entry_id)
    .bind(occurrence)
    .fetch_optional(&mut *conn)
    .await?
    .as_ref()
    .map(completion_from_row)
    .transpose()
}

// ---------- 家人与成员表核对 ----------

/// 家人表与成员表的差异。
#[derive(Debug, PartialEq, Eq)]
enum PersonFix {
    Add { user_id: String, name: String },
    Update { id: String, name: String },
    Leave { id: String },
}

fn member_name(nickname: &str, username: &str) -> String {
    display_name(nickname, username)
        .chars()
        .take(MAX_PERSON_NAME_CHARS)
        .collect()
}

/// `members` 为（账号 ID，显示名称）。退出的写 `left_at`，重新加入的清空，改过昵称的更新。
fn people_fixes(members: &[(String, String)], people: &[FamilyPerson]) -> Vec<PersonFix> {
    let mut fixes = Vec::new();
    for (user_id, name) in members {
        match people.iter().find(|p| p.user_id.as_ref() == Some(user_id)) {
            None => fixes.push(PersonFix::Add {
                user_id: user_id.clone(),
                name: name.clone(),
            }),
            Some(person) if person.left_at.is_some() || &person.name != name => {
                fixes.push(PersonFix::Update {
                    id: person.id.clone(),
                    name: name.clone(),
                });
            }
            Some(_) => {}
        }
    }
    for person in people {
        let is_member = person
            .user_id
            .as_ref()
            .is_some_and(|id| members.iter().any(|(user_id, _)| user_id == id));
        if person.user_id.is_some() && person.left_at.is_none() && !is_member {
            fixes.push(PersonFix::Leave {
                id: person.id.clone(),
            });
        }
    }
    fixes
}

async fn pending_fixes(
    conn: &mut MySqlConnection,
    space_id: &str,
) -> ServerResult<(Vec<PersonFix>, Vec<FamilyPerson>)> {
    let members: Vec<(String, String)> = load_members(conn, space_id)
        .await?
        .into_iter()
        .map(|m| {
            let name = member_name(&m.nickname, &m.username);
            (m.user_id, name)
        })
        .collect();
    let people = load_people(conn, space_id, -1).await?;
    Ok((people_fixes(&members, &people), people))
}

/// 建好家庭的日历行，并让家人与成员表一致。没有差异时不加锁、不写入。
async fn ensure_people(state: &AppState, space_id: &str) -> ServerResult<()> {
    let board: Option<i64> = sqlx::query_scalar("SELECT seq FROM family_boards WHERE space_id = ?")
        .bind(space_id)
        .fetch_optional(&state.pool)
        .await?;
    if board.is_none() {
        sqlx::query(
            "INSERT IGNORE INTO family_boards (space_id, seq, min_seq, created_at) VALUES (?, 0, 0, ?)",
        )
        .bind(space_id)
        .bind(now_utc())
        .execute(&state.pool)
        .await?;
    }
    let mut conn = state.pool.acquire().await?;
    let (fixes, _) = pending_fixes(&mut conn, space_id).await?;
    drop(conn);
    if fixes.is_empty() {
        return Ok(());
    }
    let mut tx = state.pool.begin().await?;
    let seq = lock_board(&mut tx, space_id).await? + 1;
    let (fixes, people) = pending_fixes(&mut tx, space_id).await?;
    if fixes.is_empty() {
        tx.rollback().await?;
        return Ok(());
    }
    let now = now_utc();
    let mut colors: Vec<String> = people
        .iter()
        .filter(|p| p.is_active())
        .map(|p| p.color.clone())
        .collect();
    for fix in fixes {
        match fix {
            PersonFix::Add { user_id, name } => {
                let color = pick_color(colors.iter().map(String::as_str));
                sqlx::query(
                    "INSERT INTO family_people (id, space_id, user_id, name, color, seq, created_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                )
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(space_id)
                .bind(user_id)
                .bind(name)
                .bind(&color)
                .bind(seq)
                .bind(now)
                .execute(&mut *tx)
                .await?;
                colors.push(color);
            }
            PersonFix::Update { id, name } => {
                sqlx::query(
                    "UPDATE family_people SET name = ?, left_at = NULL, seq = ? WHERE id = ?",
                )
                .bind(name)
                .bind(seq)
                .bind(id)
                .execute(&mut *tx)
                .await?;
            }
            PersonFix::Leave { id } => {
                sqlx::query("UPDATE family_people SET left_at = ?, seq = ? WHERE id = ?")
                    .bind(now)
                    .bind(seq)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
    }
    save_seq(&mut tx, space_id, seq).await?;
    tx.commit().await?;
    notify_family(state, space_id, seq).await;
    Ok(())
}

// ---------- 写操作 ----------

/// 锁住日历行并返回当前序号。须是事务里的第一条语句：之后的普通读取才能看到加锁前别人刚提交的内容。
async fn lock_board(conn: &mut MySqlConnection, space_id: &str) -> ServerResult<i64> {
    sqlx::query_scalar("SELECT seq FROM family_boards WHERE space_id = ? FOR UPDATE")
        .bind(space_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ServerError::NotFound("家庭不存在".to_string()))
}

async fn save_seq(conn: &mut MySqlConnection, space_id: &str, seq: i64) -> ServerResult<()> {
    sqlx::query("UPDATE family_boards SET seq = ? WHERE space_id = ?")
        .bind(seq)
        .bind(space_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// 通知家庭的全体成员（提交事务之后调用）。
async fn notify_family(state: &AppState, space_id: &str, seq: i64) {
    match member_ids(&state.pool, space_id).await {
        Ok(ids) => state.events.publish_to_users(
            &ids,
            ServerEvent::Family(FamilyEventPayload {
                space_id: space_id.to_string(),
                seq,
            }),
        ),
        Err(err) => tracing::warn!(error = %err, "读取家庭成员失败"),
    }
}

/// 一次写操作：已锁住日历行，`seq` 是这次改动要写的序号。
pub(crate) struct Write {
    pub(crate) tx: Transaction<'static, MySql>,
    space_id: String,
    seq: i64,
    me: FamilyPerson,
    people: Vec<FamilyPerson>,
    now: NaiveDateTime,
}

impl Write {
    pub(crate) async fn begin(
        state: &AppState,
        user_id: &str,
        space_id: &str,
    ) -> ServerResult<Self> {
        require_family(&state.pool, user_id, space_id).await?;
        ensure_people(state, space_id).await?;
        let mut tx = state.pool.begin().await?;
        let seq = lock_board(&mut tx, space_id).await? + 1;
        Self::in_tx(tx, seq, user_id, space_id).await
    }

    /// 在已经锁住日历行的事务里继续写，`seq` 是这次改动要写的序号。
    async fn in_tx(
        mut tx: Transaction<'static, MySql>,
        seq: i64,
        user_id: &str,
        space_id: &str,
    ) -> ServerResult<Self> {
        require_family(&mut *tx, user_id, space_id).await?;
        let people = load_people(&mut tx, space_id, -1).await?;
        let me = people
            .iter()
            .find(|p| p.active_user() == Some(user_id))
            .cloned()
            .ok_or_else(|| ServerError::NotFound("你已不是这个家庭的成员".to_string()))?;
        Ok(Self {
            tx,
            space_id: space_id.to_string(),
            seq,
            me,
            people,
            now: now_utc(),
        })
    }

    async fn entry(&mut self, entry_id: &str) -> ServerResult<FamilyEntry> {
        fetch_entry(&mut self.tx, &self.space_id, entry_id)
            .await?
            .filter(|entry| entry.deleted_at.is_none())
            .ok_or_else(|| ServerError::NotFound("内容不存在或已删除".to_string()))
    }

    async fn activity(
        &mut self,
        action: &str,
        target_id: &str,
        target_name: &str,
        summary: String,
    ) -> ServerResult<()> {
        let mut summary: String = summary.chars().take(470).collect();
        summary.push_str(source_suffix());
        sqlx::query(
            "INSERT INTO family_activities
               (space_id, actor_id, actor_name, action, target_id, target_name, summary, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&self.space_id)
        .bind(&self.me.id)
        .bind(&self.me.name)
        .bind(action)
        .bind(target_id)
        .bind(target_name)
        .bind(summary)
        .bind(self.now)
        .execute(&mut *self.tx)
        .await?;
        Ok(())
    }

    /// 没有任何改动：回滚并返回现有的行。
    async fn unchanged(self, mut mutation: FamilyMutation) -> ServerResult<FamilyMutation> {
        self.tx.rollback().await?;
        mutation.seq = self.seq - 1;
        Ok(mutation)
    }

    /// 写回序号、提交并通知全体成员。
    async fn finish(
        mut self,
        state: &AppState,
        mut mutation: FamilyMutation,
    ) -> ServerResult<FamilyMutation> {
        save_seq(&mut self.tx, &self.space_id, self.seq).await?;
        self.tx.commit().await?;
        notify_family(state, &self.space_id, self.seq).await;
        mutation.seq = self.seq;
        Ok(mutation)
    }
}

/// 表里是否已有这个 ID，返回它属于哪个家庭。
async fn owner_space(
    conn: &mut MySqlConnection,
    table: &str,
    id: &str,
) -> ServerResult<Option<String>> {
    Ok(
        sqlx::query_scalar(&format!("SELECT space_id FROM {table} WHERE id = ?"))
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// 账号所在的各个家庭（删除账号时用，按固定顺序加锁避免死锁）。
async fn boards_of(conn: &mut MySqlConnection, user_id: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT space_id FROM family_people WHERE user_id = ? ORDER BY space_id")
        .bind(user_id)
        .fetch_all(&mut *conn)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, user: Option<&str>, name: &str, left: bool) -> FamilyPerson {
        FamilyPerson {
            id: id.into(),
            user_id: user.map(Into::into),
            name: name.into(),
            color: "blue".into(),
            left_at: left.then(|| "2026-12-01T00:00:00.000Z".into()),
            seq: 1,
            deleted_at: None,
        }
    }

    #[test]
    fn people_follow_the_member_list() {
        let members = vec![
            ("u1".to_string(), "爸爸".to_string()),
            ("u2".to_string(), "妈妈".to_string()),
            ("u3".to_string(), "奶奶".to_string()),
        ];
        let people = vec![
            person("p1", Some("u1"), "爸爸", false),
            person("p2", Some("u2"), "旧昵称", false),
            person("p4", Some("u4"), "已退出的人", false),
            person("p5", Some("u5"), "早就退出", true),
            person("kid", None, "小明", false),
        ];
        assert_eq!(
            people_fixes(&members, &people),
            vec![
                PersonFix::Update {
                    id: "p2".into(),
                    name: "妈妈".into()
                },
                PersonFix::Add {
                    user_id: "u3".into(),
                    name: "奶奶".into()
                },
                PersonFix::Leave { id: "p4".into() },
            ]
        );
        // 重新加入：清空退出时间。
        let back = vec![person("p1", Some("u1"), "爸爸", true)];
        assert_eq!(people_fixes(&members[..1], &back).len(), 1);
        let settled = vec![person("p1", Some("u1"), "爸爸", false)];
        assert!(people_fixes(&members[..1], &settled).is_empty());
    }
}
