//! 家人：没有账号的可以添加、改名、移除；有账号的只能改颜色（名称跟随账号昵称）。

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use task_reminder_core::family::{
    normalize_person_name, pick_color, validate_color, FamilyMutation, FamilyPerson,
    FamilyPersonInput, FamilyPersonPatch, MAX_GUESTS_PER_SPACE,
};
use task_reminder_core::inventory::validate_id;

use super::{bad, load_people, owner_space, FamilyUser, Write};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

fn one(people: Vec<FamilyPerson>, id: &str) -> FamilyMutation {
    FamilyMutation {
        people: people.into_iter().filter(|p| p.id == id).collect(),
        ..Default::default()
    }
}

fn check_name(people: &[FamilyPerson], id: &str, name: &str) -> ServerResult<()> {
    if people
        .iter()
        .any(|p| p.is_active() && p.id != id && p.name == name)
    {
        return Err(bad(format!("已经有叫“{name}”的家人")));
    }
    Ok(())
}

/// `POST /family/spaces/{id}/people`
pub async fn create_person(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path(space_id): Path<String>,
    Json(body): Json<FamilyPersonInput>,
) -> ServerResult<(StatusCode, Json<FamilyMutation>)> {
    let id = validate_id(&body.id).map_err(bad)?;
    let name = normalize_person_name(&body.name).map_err(bad)?;
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    match owner_space(&mut write.tx, "family_people", &id).await? {
        Some(owner) if owner == space_id => {
            let mutation = one(write.people.clone(), &id);
            return Ok((StatusCode::OK, Json(write.unchanged(mutation).await?)));
        }
        Some(_) => return Err(ServerError::Conflict("家人 ID 冲突".to_string())),
        None => {}
    }
    check_name(&write.people, &id, &name)?;
    let active = || write.people.iter().filter(|p| p.is_active());
    if active().filter(|p| p.user_id.is_none()).count() as i64 >= MAX_GUESTS_PER_SPACE {
        return Err(bad(format!("没有账号的家人最多 {MAX_GUESTS_PER_SPACE} 位")));
    }
    let color = match body.color.as_deref() {
        Some(color) => validate_color(color).map_err(bad)?,
        None => pick_color(active().map(|p| p.color.as_str())),
    };
    sqlx::query(
        "INSERT INTO family_people (id, space_id, user_id, name, color, seq, created_at)
         VALUES (?, ?, NULL, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&space_id)
    .bind(&name)
    .bind(&color)
    .bind(write.seq)
    .bind(write.now)
    .execute(&mut *write.tx)
    .await?;
    write
        .activity("person.create", &id, &name, "添加了家人".to_string())
        .await?;
    let mutation = one(load_people(&mut write.tx, &space_id, -1).await?, &id);
    Ok((
        StatusCode::CREATED,
        Json(write.finish(&state, mutation).await?),
    ))
}

/// `PATCH /family/spaces/{id}/people/{pid}`
pub async fn update_person(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, person_id)): Path<(String, String)>,
    Json(patch): Json<FamilyPersonPatch>,
) -> ServerResult<Json<FamilyMutation>> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let current = write
        .people
        .iter()
        .find(|p| p.id == person_id && p.is_active())
        .cloned()
        .ok_or_else(|| ServerError::NotFound("家人不存在或已移除".to_string()))?;
    let mut next = current.clone();
    if let Some(name) = patch.name.as_deref() {
        next.name = normalize_person_name(name).map_err(bad)?;
        if next.name != current.name {
            if current.user_id.is_some() {
                return Err(bad("有账号的家人名称跟随账号昵称，不能在这里修改"));
            }
            check_name(&write.people, &person_id, &next.name)?;
        }
    }
    if let Some(color) = patch.color.as_deref() {
        next.color = validate_color(color).map_err(bad)?;
    }
    if next == current {
        let mutation = one(vec![current], &person_id);
        return Ok(Json(write.unchanged(mutation).await?));
    }
    sqlx::query("UPDATE family_people SET name = ?, color = ?, seq = ? WHERE id = ?")
        .bind(&next.name)
        .bind(&next.color)
        .bind(write.seq)
        .bind(&person_id)
        .execute(&mut *write.tx)
        .await?;
    if next.name != current.name {
        let summary = format!("名称 {} → {}", current.name, next.name);
        write
            .activity("person.update", &person_id, &next.name, summary)
            .await?;
    }
    let mutation = one(load_people(&mut write.tx, &space_id, -1).await?, &person_id);
    Ok(Json(write.finish(&state, mutation).await?))
}

/// `DELETE /family/spaces/{id}/people/{pid}`：只能移除没有账号的；以前的内容仍显示他们的名字。
pub async fn delete_person(
    State(state): State<AppState>,
    FamilyUser(auth): FamilyUser,
    Path((space_id, person_id)): Path<(String, String)>,
) -> ServerResult<Json<FamilyMutation>> {
    let mut write = Write::begin(&state, &auth.user_id, &space_id).await?;
    let person = write
        .people
        .iter()
        .find(|p| p.id == person_id)
        .cloned()
        .ok_or_else(|| ServerError::NotFound("家人不存在".to_string()))?;
    if person.user_id.is_some() || person.left_at.is_some() {
        return Err(bad("有账号的家人请在“家庭成员”里移出"));
    }
    if person.deleted_at.is_some() {
        let mutation = one(vec![person], &person_id);
        return Ok(Json(write.unchanged(mutation).await?));
    }
    sqlx::query("UPDATE family_people SET deleted_at = ?, seq = ? WHERE id = ?")
        .bind(write.now)
        .bind(write.seq)
        .bind(&person_id)
        .execute(&mut *write.tx)
        .await?;
    write
        .activity(
            "person.delete",
            &person_id,
            &person.name,
            "移除了家人".to_string(),
        )
        .await?;
    let mutation = one(load_people(&mut write.tx, &space_id, -1).await?, &person_id);
    Ok(Json(write.finish(&state, mutation).await?))
}
