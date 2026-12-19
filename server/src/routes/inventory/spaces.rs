//! 收纳空间：个人空间自动创建、创建 / 改名 / 解散 / 转让家庭、成员与邀请、搜索可邀请的用户。

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Duration;
use serde::Deserialize;
use serde_json::json;
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, QueryBuilder, Row};
use task_reminder_core::chat::like_pattern;
use task_reminder_core::inventory::{
    normalize_location_name, normalize_space_name, validate_id, CreateFamilyRequest,
    DissolveSpaceRequest, InventoryInvite, InventoryMember, InventorySpace, InventorySpaceList,
    InventoryUser as UserHit, InviteRequest, RenameSpaceRequest, TransferOwnerRequest,
    INVITE_ACCEPTED, INVITE_CANCELLED, INVITE_DECLINED, INVITE_EXPIRE_DAYS, INVITE_PENDING,
    MAX_FAMILY_MEMBERS, MAX_FAMILY_SPACES, MAX_INVITES_PER_HOUR, MAX_USER_RESULTS,
    MIN_USER_QUERY_CHARS, PRESET_ROOMS, ROLE_MEMBER, ROLE_OWNER, SPACE_FAMILY, SPACE_PERSONAL,
};
use uuid::Uuid;

use super::data::move_items_to_space;
use super::{
    bad, bump_seq, format_time, insert_preset_categories, load_members, load_space, member_ids,
    notify_space, notify_users, now_utc, record_activity, require_member, space_from_row,
    user_display_name, Activity, InventoryUser,
};
use crate::audit::{self, AuditEvent};
use crate::auth::ClientMeta;
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

pub(crate) const PERSONAL_SPACE_NAME: &str = "我的物品";

const SPACE_LIST_SQL: &str = "SELECT s.id, s.kind, s.name, s.owner_id, s.seq, s.created_at, m.role,
        (SELECT COUNT(*) FROM inventory_members x WHERE x.space_id = s.id) AS member_count,
        (SELECT COUNT(*) FROM inventory_items i WHERE i.space_id = s.id AND i.deleted_at IS NULL) AS item_count
     FROM inventory_members m
     INNER JOIN inventory_spaces s ON s.id = m.space_id
     WHERE m.user_id = ? AND s.deleted_at IS NULL
     ORDER BY (s.kind = 'personal') DESC, m.joined_at, s.id";

const INVITE_SQL: &str = "SELECT i.id, i.space_id, s.name AS space_name,
        (SELECT COUNT(*) FROM inventory_members x WHERE x.space_id = s.id) AS member_count,
        i.inviter_id, COALESCE(NULLIF(TRIM(a.nickname), ''), a.username, '已删除账号') AS inviter_name,
        i.invitee_id, COALESCE(NULLIF(TRIM(b.nickname), ''), b.username) AS invitee_name,
        b.username AS invitee_username, i.status, i.created_at, i.expires_at
     FROM inventory_invites i
     INNER JOIN inventory_spaces s ON s.id = i.space_id AND s.deleted_at IS NULL
     LEFT JOIN users a ON a.id = i.inviter_id
     INNER JOIN users b ON b.id = i.invitee_id";

fn invite_from_row(row: &MySqlRow) -> ServerResult<InventoryInvite> {
    Ok(InventoryInvite {
        id: row.try_get("id")?,
        space_id: row.try_get("space_id")?,
        space_name: row.try_get("space_name")?,
        member_count: row.try_get("member_count")?,
        inviter_id: row.try_get("inviter_id")?,
        inviter_name: row.try_get("inviter_name")?,
        invitee_id: row.try_get("invitee_id")?,
        invitee_name: row.try_get("invitee_name")?,
        invitee_username: row.try_get("invitee_username")?,
        status: row.try_get("status")?,
        created_at: format_time(row.try_get("created_at")?),
        expires_at: format_time(row.try_get("expires_at")?),
    })
}

/// 首次使用时创建个人空间（每人唯一，由 `personal_owner` 唯一键保证并发安全）。
pub(crate) async fn ensure_personal_space(state: &AppState, user_id: &str) -> ServerResult<String> {
    if let Some(id) = personal_space_id(&mut *state.pool.acquire().await?, user_id).await? {
        return Ok(id);
    }
    let mut tx = state.pool.begin().await?;
    let id = Uuid::new_v4().to_string();
    let now = now_utc();
    let inserted = sqlx::query(
        "INSERT IGNORE INTO inventory_spaces (id, kind, name, owner_id, seq, min_seq, created_at, updated_at)
         VALUES (?, ?, ?, ?, 1, 0, ?, ?)",
    )
    .bind(&id)
    .bind(SPACE_PERSONAL)
    .bind(PERSONAL_SPACE_NAME)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        tx.rollback().await?;
        return personal_space_id(&mut *state.pool.acquire().await?, user_id)
            .await?
            .ok_or_else(|| ServerError::Internal("创建个人空间失败".to_string()));
    }
    sqlx::query(
        "INSERT INTO inventory_members (space_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(user_id)
    .bind(ROLE_OWNER)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    insert_preset_categories(&mut tx, &id, 1).await?;
    tx.commit().await?;
    Ok(id)
}

pub(crate) async fn personal_space_id(
    conn: &mut MySqlConnection,
    user_id: &str,
) -> ServerResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM inventory_spaces WHERE personal_owner = ?")
            .bind(user_id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

async fn family_count(conn: &mut MySqlConnection, user_id: &str) -> ServerResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM inventory_members m
         INNER JOIN inventory_spaces s ON s.id = m.space_id
         WHERE m.user_id = ? AND s.kind = 'family' AND s.deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await?)
}

async fn received_invites(
    conn: &mut MySqlConnection,
    user_id: &str,
) -> ServerResult<Vec<InventoryInvite>> {
    let rows = sqlx::query(&format!(
        "{INVITE_SQL} WHERE i.invitee_id = ? AND i.status = 'pending' AND i.expires_at > ?
         ORDER BY i.created_at DESC"
    ))
    .bind(user_id)
    .bind(now_utc())
    .fetch_all(&mut *conn)
    .await?;
    rows.iter().map(invite_from_row).collect()
}

/// `GET /inventory/spaces`：我的空间（个人空间在前）与收到的待处理邀请。
pub async fn list_spaces(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
) -> ServerResult<Json<InventorySpaceList>> {
    ensure_personal_space(&state, &auth.user_id).await?;
    let mut conn = state.pool.acquire().await?;
    let rows = sqlx::query(SPACE_LIST_SQL)
        .bind(&auth.user_id)
        .fetch_all(&mut *conn)
        .await?;
    let spaces = rows
        .iter()
        .map(space_from_row)
        .collect::<ServerResult<Vec<_>>>()?;
    let invites = received_invites(&mut conn, &auth.user_id).await?;
    Ok(Json(InventorySpaceList { spaces, invites }))
}

/// 在根上创建房间（同名已存在则跳过），返回新建数量。
async fn insert_rooms(
    conn: &mut MySqlConnection,
    space_id: &str,
    rooms: &[String],
    seq: i64,
    user_id: &str,
) -> ServerResult<usize> {
    let existing: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM inventory_locations WHERE space_id = ? AND parent_id IS NULL AND deleted_at IS NULL",
    )
    .bind(space_id)
    .fetch_all(&mut *conn)
    .await?;
    let mut names: Vec<String> = Vec::new();
    for raw in rooms.iter().take(PRESET_ROOMS.len() + 8) {
        let name = normalize_location_name(raw).map_err(bad)?;
        if !existing.contains(&name) && !names.contains(&name) {
            names.push(name);
        }
    }
    let now = now_utc();
    for (index, name) in names.iter().enumerate() {
        sqlx::query(
            "INSERT INTO inventory_locations
               (id, space_id, parent_id, name, kind, note, sort_order, seq, created_by, updated_by, created_at, updated_at)
             VALUES (?, ?, NULL, ?, 'room', '', ?, ?, ?, ?, ?, ?)",
        )
        .bind(Uuid::new_v4().to_string())
        .bind(space_id)
        .bind(name)
        .bind((index as i32 + 1) * 10)
        .bind(seq)
        .bind(user_id)
        .bind(user_id)
        .bind(now)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    }
    Ok(names.len())
}

/// `POST /inventory/spaces`：创建家庭（可一键创建常见房间、可把个人空间整体移入）。
pub async fn create_family(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    client: ClientMeta,
    Json(body): Json<CreateFamilyRequest>,
) -> ServerResult<(StatusCode, Json<InventorySpace>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let name = normalize_space_name(&body.name).map_err(bad)?;
    let personal_id = ensure_personal_space(&state, &auth.user_id).await?;
    let mut tx = state.pool.begin().await?;
    if family_count(&mut tx, &auth.user_id).await? >= MAX_FAMILY_SPACES as i64 {
        return Err(bad(format!("每人最多加入 {MAX_FAMILY_SPACES} 个家庭")));
    }
    let exists: Option<String> = sqlx::query_scalar("SELECT id FROM inventory_spaces WHERE id = ?")
        .bind(&id)
        .fetch_optional(&mut *tx)
        .await?;
    if exists.is_some() {
        // 重复提交：本人已是成员时直接返回。
        let space = load_space(&mut tx, &id, &auth.user_id).await?;
        return Ok((StatusCode::OK, Json(space)));
    }
    let now = now_utc();
    sqlx::query(
        "INSERT INTO inventory_spaces (id, kind, name, owner_id, seq, min_seq, created_at, updated_at)
         VALUES (?, ?, ?, ?, 1, 0, ?, ?)",
    )
    .bind(&id)
    .bind(SPACE_FAMILY)
    .bind(&name)
    .bind(&auth.user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO inventory_members (space_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&auth.user_id)
    .bind(ROLE_OWNER)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    let mut imported = 0_i64;
    if body.import_personal {
        // 个人空间的序号推进，并把 min_seq 推到同一值：该空间的旧游标会收到 410 并重新加载快照。
        let personal_seq = bump_seq(&mut tx, &personal_id).await?;
        for table in [
            "inventory_locations",
            "inventory_categories",
            "inventory_purchases",
        ] {
            sqlx::query(&format!(
                "UPDATE {table} SET space_id = ?, seq = 1 WHERE space_id = ?"
            ))
            .bind(&id)
            .bind(&personal_id)
            .execute(&mut *tx)
            .await?;
        }
        imported = sqlx::query(
            "UPDATE inventory_items SET space_id = ?, seq = 1, owner_user_id = ? WHERE space_id = ?",
        )
        .bind(&id)
        .bind(&auth.user_id)
        .bind(&personal_id)
        .execute(&mut *tx)
        .await?
        .rows_affected() as i64;
        sqlx::query("UPDATE inventory_item_files SET space_id = ? WHERE space_id = ?")
            .bind(&id)
            .bind(&personal_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE inventory_spaces SET min_seq = ? WHERE id = ?")
            .bind(personal_seq)
            .bind(&personal_id)
            .execute(&mut *tx)
            .await?;
        // 个人空间保留一套空的预置分类，之后照常可用。
        insert_preset_categories(&mut tx, &personal_id, personal_seq).await?;
    } else {
        insert_preset_categories(&mut tx, &id, 1).await?;
    }
    insert_rooms(&mut tx, &id, &body.rooms, 1, &auth.user_id).await?;
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    record_activity(
        &mut tx,
        Activity {
            space_id: &id,
            actor_id: &auth.user_id,
            actor_name: &actor_name,
            action: "space.create",
            target_type: "space",
            target_id: Some(&id),
            target_name: &name,
            summary: if imported > 0 {
                format!("创建了家庭，并移入 {imported} 件个人物品")
            } else {
                "创建了家庭".to_string()
            },
        },
    )
    .await?;
    let space = load_space(&mut tx, &id, &auth.user_id).await?;
    tx.commit().await?;

    if body.import_personal {
        notify_users(
            &state,
            std::slice::from_ref(&auth.user_id),
            Some(&personal_id),
            0,
            "data",
        );
    }
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "inventory.space_create")
            .target("inventory_space", Some(&id))
            .summary(json!({ "name": name, "imported": imported })),
    )
    .await;
    Ok((StatusCode::CREATED, Json(space)))
}

/// `PATCH /inventory/spaces/{id}`：改家庭名（管理员）。
pub async fn rename_space(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<RenameSpaceRequest>,
) -> ServerResult<Json<InventorySpace>> {
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    access.require_owner()?;
    let name = normalize_space_name(&body.name).map_err(bad)?;
    let mut tx = state.pool.begin().await?;
    let seq = bump_seq(&mut tx, &space_id).await?;
    sqlx::query("UPDATE inventory_spaces SET name = ? WHERE id = ?")
        .bind(&name)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    record_activity(
        &mut tx,
        Activity {
            space_id: &space_id,
            actor_id: &auth.user_id,
            actor_name: &actor_name,
            action: "space.rename",
            target_type: "space",
            target_id: Some(&space_id),
            target_name: &name,
            summary: format!("{} → {}", access.name, name),
        },
    )
    .await?;
    let space = load_space(&mut tx, &space_id, &auth.user_id).await?;
    tx.commit().await?;
    notify_space(&state, &space_id, seq, "members").await;
    Ok(Json(space))
}

/// `DELETE /inventory/spaces/{id}`：解散家庭（管理员，须输入家庭名确认）。数据保留期后物理删除。
pub async fn dissolve_space(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    client: ClientMeta,
    Path(space_id): Path<String>,
    Json(body): Json<DissolveSpaceRequest>,
) -> ServerResult<StatusCode> {
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    access.require_owner()?;
    if body.confirm_name.trim() != access.name {
        return Err(bad("家庭名称不一致"));
    }
    let members = member_ids(&state.pool, &space_id).await?;
    let mut tx = state.pool.begin().await?;
    let seq = bump_seq(&mut tx, &space_id).await?;
    let now = now_utc();
    sqlx::query("UPDATE inventory_spaces SET deleted_at = ? WHERE id = ?")
        .bind(now)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE inventory_invites SET status = ?, handled_at = ? WHERE space_id = ? AND status = 'pending'",
    )
    .bind(INVITE_CANCELLED)
    .bind(now)
    .bind(&space_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    notify_users(&state, &members, Some(&space_id), seq, "removed");
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "inventory.space_dissolve")
            .target("inventory_space", Some(&space_id))
            .summary(json!({ "name": access.name, "members": members.len() })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /inventory/spaces/{id}/owner`：转让管理员。
pub async fn transfer_owner(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    client: ClientMeta,
    Path(space_id): Path<String>,
    Json(body): Json<TransferOwnerRequest>,
) -> ServerResult<Json<Vec<InventoryMember>>> {
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    access.require_owner()?;
    if body.user_id == auth.user_id {
        return Err(bad("你已经是管理员"));
    }
    let mut tx = state.pool.begin().await?;
    let seq = bump_seq(&mut tx, &space_id).await?;
    let updated =
        sqlx::query("UPDATE inventory_members SET role = ? WHERE space_id = ? AND user_id = ?")
            .bind(ROLE_OWNER)
            .bind(&space_id)
            .bind(&body.user_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if updated == 0 {
        return Err(bad("对方不是该家庭的成员"));
    }
    sqlx::query("UPDATE inventory_members SET role = ? WHERE space_id = ? AND user_id = ?")
        .bind(ROLE_MEMBER)
        .bind(&space_id)
        .bind(&auth.user_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE inventory_spaces SET owner_id = ? WHERE id = ?")
        .bind(&body.user_id)
        .bind(&space_id)
        .execute(&mut *tx)
        .await?;
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    let target_name = user_display_name(&mut tx, &body.user_id).await?;
    record_activity(
        &mut tx,
        Activity {
            space_id: &space_id,
            actor_id: &auth.user_id,
            actor_name: &actor_name,
            action: "owner.transfer",
            target_type: "member",
            target_id: Some(&body.user_id),
            target_name: &target_name,
            summary: "把管理员转让给了 TA".to_string(),
        },
    )
    .await?;
    let members = load_members(&mut tx, &space_id).await?;
    tx.commit().await?;
    notify_space(&state, &space_id, seq, "members").await;
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "inventory.owner_transfer")
            .target("inventory_space", Some(&space_id))
            .target_user(&body.user_id)
            .summary(json!({ "name": access.name })),
    )
    .await;
    Ok(Json(members))
}

/// `GET /inventory/spaces/{id}/members`
pub async fn list_members(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<Vec<InventoryMember>>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load_members(&mut conn, &space_id).await?))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveMemberQuery {
    /// 退出时把归属于自己的物品带到个人空间。
    #[serde(default)]
    take_items: bool,
}

/// `DELETE /inventory/spaces/{id}/members/{uid}`：本人退出，或管理员移出成员。
pub async fn remove_member(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    client: ClientMeta,
    Path((space_id, target_id)): Path<(String, String)>,
    Query(query): Query<RemoveMemberQuery>,
) -> ServerResult<StatusCode> {
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    if access.kind != SPACE_FAMILY {
        return Err(bad("个人空间不支持该操作"));
    }
    let leaving = target_id == auth.user_id;
    if leaving {
        if access.role == ROLE_OWNER {
            return Err(bad("管理员不能直接退出，请先转让管理员或解散家庭"));
        }
    } else {
        access.require_owner()?;
    }
    let personal_id = if leaving && query.take_items {
        Some(ensure_personal_space(&state, &auth.user_id).await?)
    } else {
        None
    };

    let mut tx = state.pool.begin().await?;
    let mut seq = bump_seq(&mut tx, &space_id).await?;
    let removed = sqlx::query("DELETE FROM inventory_members WHERE space_id = ? AND user_id = ?")
        .bind(&space_id)
        .bind(&target_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if removed == 0 {
        return Err(ServerError::NotFound("对方不是该家庭的成员".to_string()));
    }
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    let target_name = user_display_name(&mut tx, &target_id).await?;
    let mut taken = 0usize;
    let mut personal_seq = 0;
    if let Some(personal_id) = personal_id.as_deref() {
        let ids: Vec<String> = sqlx::query_scalar(
            "SELECT id FROM inventory_items
             WHERE space_id = ? AND owner_user_id = ? AND deleted_at IS NULL",
        )
        .bind(&space_id)
        .bind(&target_id)
        .fetch_all(&mut *tx)
        .await?;
        if !ids.is_empty() {
            let moved = move_items_to_space(
                &mut tx,
                &space_id,
                seq,
                personal_id,
                None,
                &ids,
                &auth.user_id,
                &actor_name,
            )
            .await?;
            seq = moved.from_seq;
            personal_seq = moved.to_seq;
            taken = moved.items.len();
        }
    }
    record_activity(
        &mut tx,
        Activity {
            space_id: &space_id,
            actor_id: &auth.user_id,
            actor_name: &actor_name,
            action: if leaving {
                "member.leave"
            } else {
                "member.remove"
            },
            target_type: "member",
            target_id: Some(&target_id),
            target_name: &target_name,
            summary: match (leaving, taken) {
                (true, 0) => "退出了家庭".to_string(),
                (true, n) => format!("退出了家庭，带走 {n} 件归属于自己的物品"),
                (false, _) => "被移出了家庭".to_string(),
            },
        },
    )
    .await?;
    tx.commit().await?;

    notify_space(&state, &space_id, seq, "members").await;
    notify_users(
        &state,
        std::slice::from_ref(&target_id),
        Some(&space_id),
        seq,
        "removed",
    );
    if let Some(personal_id) = personal_id.as_deref().filter(|_| taken > 0) {
        notify_users(
            &state,
            std::slice::from_ref(&target_id),
            Some(personal_id),
            personal_seq,
            "data",
        );
    }
    audit::record(
        &state.pool,
        AuditEvent::new(
            &auth,
            &client,
            if leaving {
                "inventory.member_leave"
            } else {
                "inventory.member_remove"
            },
        )
        .target("inventory_space", Some(&space_id))
        .target_user(&target_id)
        .summary(json!({ "name": access.name, "takenItems": taken })),
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserQuery {
    #[serde(default)]
    q: String,
    #[serde(default)]
    space_id: Option<String>,
}

/// `GET /inventory/users?q=&spaceId=`：按账号或昵称搜索可邀请的用户（启用中、非本人）。
pub async fn search_users(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Query(query): Query<UserQuery>,
) -> ServerResult<Json<Vec<UserHit>>> {
    let keyword = query.q.trim();
    if keyword.chars().count() < MIN_USER_QUERY_CHARS {
        return Ok(Json(Vec::new()));
    }
    let keyword: String = keyword.chars().take(32).collect();
    let pattern = like_pattern(&keyword);
    let rows = sqlx::query(
        "SELECT id, username, nickname FROM users
         WHERE status = 1 AND id <> ? AND (username LIKE ? ESCAPE '!' OR nickname LIKE ? ESCAPE '!')
         ORDER BY (username = ?) DESC, username
         LIMIT ?",
    )
    .bind(&auth.user_id)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&keyword)
    .bind(MAX_USER_RESULTS as i64)
    .fetch_all(&state.pool)
    .await?;
    let (members, invited) = match query.space_id.as_deref() {
        Some(space_id) => {
            require_member(&state.pool, &auth.user_id, space_id).await?;
            let members = member_ids(&state.pool, space_id).await?;
            let invited: Vec<String> = sqlx::query_scalar(
                "SELECT invitee_id FROM inventory_invites
                 WHERE space_id = ? AND status = 'pending' AND expires_at > ?",
            )
            .bind(space_id)
            .bind(now_utc())
            .fetch_all(&state.pool)
            .await?;
            (members, invited)
        }
        None => (Vec::new(), Vec::new()),
    };
    let users = rows
        .iter()
        .map(|row| {
            let id: String = row.try_get("id")?;
            Ok(UserHit {
                member: members.contains(&id),
                invited: invited.contains(&id),
                username: row.try_get("username")?,
                nickname: row.try_get("nickname")?,
                id,
            })
        })
        .collect::<ServerResult<Vec<_>>>()?;
    Ok(Json(users))
}

/// `GET /inventory/spaces/{id}/invites`：该家庭发出的待处理邀请。
pub async fn list_space_invites(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
) -> ServerResult<Json<Vec<InventoryInvite>>> {
    require_member(&state.pool, &auth.user_id, &space_id).await?;
    let rows = sqlx::query(&format!(
        "{INVITE_SQL} WHERE i.space_id = ? AND i.status = 'pending' AND i.expires_at > ?
         ORDER BY i.created_at DESC"
    ))
    .bind(&space_id)
    .bind(now_utc())
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(
        rows.iter()
            .map(invite_from_row)
            .collect::<ServerResult<Vec<_>>>()?,
    ))
}

/// `POST /inventory/spaces/{id}/invites`：邀请成员（管理员）。已是成员或已有待处理邀请的跳过。
pub async fn create_invites(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(space_id): Path<String>,
    Json(body): Json<InviteRequest>,
) -> ServerResult<(StatusCode, Json<Vec<InventoryInvite>>)> {
    let access = require_member(&state.pool, &auth.user_id, &space_id).await?;
    access.require_owner()?;
    let mut targets: Vec<String> = Vec::new();
    for id in &body.user_ids {
        let id = id.trim().to_string();
        if !id.is_empty() && id != auth.user_id && !targets.contains(&id) {
            targets.push(id);
        }
    }
    if targets.is_empty() {
        return Err(bad("请选择要邀请的人"));
    }
    if targets.len() > MAX_FAMILY_MEMBERS {
        return Err(bad("一次邀请的人太多"));
    }
    for _ in &targets {
        if !state
            .inventory_invite_limiter
            .try_acquire(&auth.user_id, MAX_INVITES_PER_HOUR)
        {
            return Err(ServerError::TooManyRequests(
                "邀请过于频繁，请稍后再试".to_string(),
            ));
        }
    }

    let mut tx = state.pool.begin().await?;
    bump_seq(&mut tx, &space_id).await?;
    let now = now_utc();
    let members = member_ids(&mut *tx, &space_id).await?;
    let pending: Vec<String> = sqlx::query_scalar(
        "SELECT invitee_id FROM inventory_invites WHERE space_id = ? AND status = 'pending' AND expires_at > ?",
    )
    .bind(&space_id)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    let mut qb: QueryBuilder<MySql> =
        QueryBuilder::new("SELECT id FROM users WHERE status = 1 AND id IN (");
    let mut list = qb.separated(", ");
    for id in &targets {
        list.push_bind(id.clone());
    }
    qb.push(")");
    let valid: Vec<String> = qb
        .build_query_scalar::<String>()
        .fetch_all(&mut *tx)
        .await?;
    let new_targets: Vec<String> = targets
        .into_iter()
        .filter(|id| valid.contains(id) && !members.contains(id) && !pending.contains(id))
        .collect();
    if members.len() + pending.len() + new_targets.len() > MAX_FAMILY_MEMBERS {
        return Err(bad(format!(
            "每个家庭最多 {MAX_FAMILY_MEMBERS} 人（含待接受的邀请）"
        )));
    }
    let mut ids = Vec::with_capacity(new_targets.len());
    for invitee in &new_targets {
        let id = Uuid::new_v4().to_string();
        sqlx::query(
            "INSERT INTO inventory_invites (id, space_id, inviter_id, invitee_id, status, created_at, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(&space_id)
        .bind(&auth.user_id)
        .bind(invitee)
        .bind(INVITE_PENDING)
        .bind(now)
        .bind(now + Duration::days(INVITE_EXPIRE_DAYS))
        .execute(&mut *tx)
        .await?;
        ids.push(id);
    }
    let invites = fetch_invites(&mut tx, &ids).await?;
    tx.commit().await?;
    notify_users(&state, &new_targets, None, 0, "invite");
    notify_space(&state, &space_id, 0, "members").await;
    Ok((StatusCode::CREATED, Json(invites)))
}

async fn fetch_invites(
    conn: &mut MySqlConnection,
    ids: &[String],
) -> ServerResult<Vec<InventoryInvite>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut qb: QueryBuilder<MySql> = QueryBuilder::new(format!("{INVITE_SQL} WHERE i.id IN ("));
    let mut list = qb.separated(", ");
    for id in ids {
        list.push_bind(id.clone());
    }
    qb.push(") ORDER BY i.created_at DESC");
    let rows = qb.build().fetch_all(&mut *conn).await?;
    rows.iter().map(invite_from_row).collect()
}

struct InviteRow {
    space_id: String,
    inviter_id: String,
    invitee_id: String,
}

async fn lock_pending_invite(
    conn: &mut MySqlConnection,
    invite_id: &str,
) -> ServerResult<InviteRow> {
    let row = sqlx::query(
        "SELECT space_id, inviter_id, invitee_id FROM inventory_invites
         WHERE id = ? AND status = 'pending' AND expires_at > ? FOR UPDATE",
    )
    .bind(invite_id)
    .bind(now_utc())
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ServerError::NotFound("邀请不存在或已失效".to_string()))?;
    Ok(InviteRow {
        space_id: row.try_get("space_id")?,
        inviter_id: row.try_get("inviter_id")?,
        invitee_id: row.try_get("invitee_id")?,
    })
}

async fn set_invite_status(
    conn: &mut MySqlConnection,
    invite_id: &str,
    status: &str,
) -> ServerResult<()> {
    sqlx::query("UPDATE inventory_invites SET status = ?, handled_at = ? WHERE id = ?")
        .bind(status)
        .bind(now_utc())
        .bind(invite_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// `DELETE /inventory/invites/{id}`：管理员撤回邀请。
pub async fn cancel_invite(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(invite_id): Path<String>,
) -> ServerResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    let access = require_member(&mut *tx, &auth.user_id, &invite.space_id).await?;
    access.require_owner()?;
    set_invite_status(&mut tx, &invite_id, INVITE_CANCELLED).await?;
    tx.commit().await?;
    notify_users(
        &state,
        std::slice::from_ref(&invite.invitee_id),
        None,
        0,
        "invite",
    );
    notify_space(&state, &invite.space_id, 0, "members").await;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /inventory/invites/{id}/accept`：同意加入家庭。
pub async fn accept_invite(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    client: ClientMeta,
    Path(invite_id): Path<String>,
) -> ServerResult<Json<InventorySpace>> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    if invite.invitee_id != auth.user_id {
        return Err(ServerError::NotFound("邀请不存在或已失效".to_string()));
    }
    let seq = bump_seq(&mut tx, &invite.space_id).await?;
    if family_count(&mut tx, &auth.user_id).await? >= MAX_FAMILY_SPACES as i64 {
        return Err(bad(format!(
            "每人最多加入 {MAX_FAMILY_SPACES} 个家庭，请先退出一个"
        )));
    }
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM inventory_members WHERE space_id = ?")
            .bind(&invite.space_id)
            .fetch_one(&mut *tx)
            .await?;
    if count >= MAX_FAMILY_MEMBERS as i64 {
        return Err(bad("这个家庭的人数已满"));
    }
    sqlx::query(
        "INSERT IGNORE INTO inventory_members (space_id, user_id, role, joined_at) VALUES (?, ?, ?, ?)",
    )
    .bind(&invite.space_id)
    .bind(&auth.user_id)
    .bind(ROLE_MEMBER)
    .bind(now_utc())
    .execute(&mut *tx)
    .await?;
    set_invite_status(&mut tx, &invite_id, INVITE_ACCEPTED).await?;
    let actor_name = user_display_name(&mut tx, &auth.user_id).await?;
    let inviter_name = user_display_name(&mut tx, &invite.inviter_id).await?;
    record_activity(
        &mut tx,
        Activity {
            space_id: &invite.space_id,
            actor_id: &auth.user_id,
            actor_name: &actor_name,
            action: "member.join",
            target_type: "member",
            target_id: Some(&auth.user_id),
            target_name: &actor_name,
            summary: format!("接受了 {inviter_name} 的邀请，加入了家庭"),
        },
    )
    .await?;
    let space = load_space(&mut tx, &invite.space_id, &auth.user_id).await?;
    tx.commit().await?;
    notify_space(&state, &invite.space_id, seq, "members").await;
    audit::record(
        &state.pool,
        AuditEvent::new(&auth, &client, "inventory.member_join")
            .target("inventory_space", Some(&invite.space_id))
            .summary(json!({ "name": space.name })),
    )
    .await;
    Ok(Json(space))
}

/// `POST /inventory/invites/{id}/decline`
pub async fn decline_invite(
    State(state): State<AppState>,
    InventoryUser(auth): InventoryUser,
    Path(invite_id): Path<String>,
) -> ServerResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let invite = lock_pending_invite(&mut tx, &invite_id).await?;
    if invite.invitee_id != auth.user_id {
        return Err(ServerError::NotFound("邀请不存在或已失效".to_string()));
    }
    set_invite_status(&mut tx, &invite_id, INVITE_DECLINED).await?;
    tx.commit().await?;
    notify_space(&state, &invite.space_id, 0, "members").await;
    Ok(StatusCode::NO_CONTENT)
}
