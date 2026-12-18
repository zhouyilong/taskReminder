//! 微盘分享（v3.2.23）：分享链接 + 提取码 + 有效期。
//!
//! - 能看到微盘的人都能分享其中的文件与文件夹；每次打开链接都重新判断：未过期、文件还在、
//!   分享人仍能访问这个微盘（退群、群解散、账号禁用后链接失效）。
//! - 公开接口（`/api/v1/shares/{code}`）不需要登录：有提取码时先 `unlock` 换取访问令牌
//!   （`HMAC(JWT_SECRET, 分享 ID + 提取码)`，改提取码即失效），文件列表与下载都要带上。
//! - 提取码输错按“来源 + 分享”与按分享计数，查不存在的分享码按来源计数，超过上限返回 429。
//! - 文件夹是“活的”：按当前的树展开，分享后放进去的文件也能看到。

use std::collections::{HashMap, HashSet};

use axum::{
    extract::{Path, Query, State},
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDateTime};
use hmac::{Hmac, Mac};
use rand::{distributions::Alphanumeric, Rng};
use serde::Deserialize;
use sha2::Sha256;
use sqlx::{mysql::MySqlRow, MySqlPool, QueryBuilder, Row};
use subtle::ConstantTimeEq;
use task_reminder_core::drive::{unique_name, DriveMutation, KIND_FILE, KIND_FOLDER, MAX_DEPTH};
use task_reminder_core::drive_share::{
    is_valid_code, normalize_password, share_title, validate_expires_days, CreateDriveShareRequest,
    DriveShare, DriveShareIds, SaveDriveShareRequest, ShareUnlockRequest, ShareUnlockResponse,
    SharedContent, SharedInfo, SharedNode, UpdateDriveShareRequest, CODE_LEN, EXPIRED_KEEP_DAYS,
    MAX_SHARES_PER_USER, STATUS_ACTIVE, STATUS_EXPIRED, STATUS_INVALID,
};
use task_reminder_core::presence::Presence;
use uuid::Uuid;

use super::super::files::serve_attachment;
use super::super::{format_time, now_utc, require_access, user_display_name};
use super::{bad, begin, finish, load_spaces, normalize_ids, open_drive, DriveUser, Tree};
use crate::auth::{AuthUser, ClientMeta};
use crate::error::{ServerError, ServerResult};
use crate::state::AppState;

/// 同一来源对同一分享 10 分钟内最多输错几次。
const FAILURES_PER_SOURCE: usize = 10;
/// 同一分享 1 小时内（不论来源）最多输错几次。
const FAILURES_PER_SHARE: usize = 100;
/// 同一来源 10 分钟内最多查几次不存在的分享码。
const LOOKUPS_PER_SOURCE: usize = 60;
/// 同一账号每分钟最多新建几个分享。
const CREATES_PER_MINUTE: usize = 20;

fn ensure_enabled(state: &AppState) -> ServerResult<()> {
    let config = &state.config;
    if config.chat_enabled && config.drive_enabled && config.drive_share_enabled {
        Ok(())
    } else {
        Err(ServerError::NotFound("服务端已关闭微盘分享".to_string()))
    }
}

fn gone(status: &str) -> ServerError {
    ServerError::Gone(if status == STATUS_EXPIRED {
        "分享已过期".to_string()
    } else {
        "分享已失效：文件已被删除，或分享人已不能访问".to_string()
    })
}

fn not_found() -> ServerError {
    ServerError::NotFound("分享不存在或已被取消".to_string())
}

// ---------- 读取分享 ----------

struct ShareRow {
    id: String,
    code: String,
    space_id: String,
    user_id: String,
    title: String,
    item_count: i64,
    password: Option<String>,
    expires_at: Option<NaiveDateTime>,
    created_at: NaiveDateTime,
    view_count: i64,
    download_count: i64,
    save_count: i64,
    /// 会话微盘对应的会话；“我的微盘”为空。
    conversation_id: Option<String>,
}

const SHARE_SELECT: &str =
    "SELECT s.id, s.code, s.space_id, s.user_id, s.title, s.item_count, s.password,
        s.expires_at, s.created_at, s.view_count, s.download_count, s.save_count, sp.conversation_id
     FROM drive_shares s JOIN drive_spaces sp ON sp.id = s.space_id";

fn share_from_row(row: &MySqlRow) -> Result<ShareRow, sqlx::Error> {
    Ok(ShareRow {
        id: row.try_get("id")?,
        code: row.try_get("code")?,
        space_id: row.try_get("space_id")?,
        user_id: row.try_get("user_id")?,
        title: row.try_get("title")?,
        item_count: i64::from(row.try_get::<i32, _>("item_count")?),
        password: row.try_get("password")?,
        expires_at: row.try_get("expires_at")?,
        created_at: row.try_get("created_at")?,
        view_count: row.try_get("view_count")?,
        download_count: row.try_get("download_count")?,
        save_count: row.try_get("save_count")?,
        conversation_id: row.try_get("conversation_id")?,
    })
}

impl ShareRow {
    fn space_key(&self) -> String {
        self.conversation_id
            .clone()
            .unwrap_or_else(|| task_reminder_core::drive::PERSONAL_KEY.to_string())
    }

    fn expired(&self, now: NaiveDateTime) -> bool {
        self.expires_at.is_some_and(|at| at <= now)
    }

    /// 访问令牌：与分享 ID、提取码绑定，改提取码后旧令牌失效。
    fn token(&self, secret: &str) -> String {
        let mut mac =
            Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC 接受任意长度的密钥");
        mac.update(b"drive-share:");
        mac.update(self.id.as_bytes());
        mac.update(b":");
        mac.update(self.password.as_deref().unwrap_or_default().as_bytes());
        hex::encode(&mac.finalize().into_bytes()[..16])
    }

    fn token_ok(&self, secret: &str, token: Option<&str>) -> bool {
        self.password.is_none()
            || token.is_some_and(|token| {
                bool::from(token.as_bytes().ct_eq(self.token(secret).as_bytes()))
            })
    }
}

async fn find_share(pool: &MySqlPool, code: &str) -> ServerResult<Option<ShareRow>> {
    if !is_valid_code(code) {
        return Ok(None);
    }
    // 分享码区分大小写：库的排序规则不区分，取出后再精确比较。
    Ok(sqlx::query(&format!("{SHARE_SELECT} WHERE s.code = ?"))
        .bind(code)
        .fetch_optional(pool)
        .await?
        .map(|row| share_from_row(&row))
        .transpose()?
        .filter(|share| share.code == code))
}

/// 分享人是否仍能访问这个微盘：账号启用，会话微盘还须是会话成员（群未解散）。
async fn sharer_has_access(state: &AppState, share: &ShareRow) -> ServerResult<bool> {
    let status: Option<i8> = sqlx::query_scalar("SELECT status FROM users WHERE id = ?")
        .bind(&share.user_id)
        .fetch_optional(&state.pool)
        .await?;
    if status != Some(1) {
        return Ok(false);
    }
    let Some(conversation_id) = share.conversation_id.as_deref() else {
        return Ok(true);
    };
    match require_access(state, &share.user_id, conversation_id).await {
        Ok(_) => Ok(true),
        Err(ServerError::NotFound(_) | ServerError::Forbidden(_)) => Ok(false),
        Err(err) => Err(err),
    }
}

/// 分享里的一项及它引用的文件。
struct Entry {
    node: SharedNode,
    file_id: Option<String>,
}

/// 按当前的树展开分享的内容：分享的那几项为根（`parent_id` 为空），下级保持层级。
/// 已删除（含回收站）的项不出现；根之间有包含关系时只保留上层。
async fn shared_entries(pool: &MySqlPool, share: &ShareRow) -> ServerResult<Vec<Entry>> {
    let roots: Vec<String> = sqlx::query_scalar(
        "SELECT node_id FROM drive_share_items WHERE share_id = ? ORDER BY position",
    )
    .bind(&share.id)
    .fetch_all(pool)
    .await?;
    let rows = sqlx::query(
        "SELECT n.id, n.parent_id, n.kind, n.name, n.size, n.file_id, n.updated_at,
                f.mime, f.sha256, f.thumbnail_sha256
         FROM drive_nodes n LEFT JOIN chat_files f ON f.id = n.file_id
         WHERE n.space_id = ? AND n.deleted_at IS NULL",
    )
    .bind(&share.space_id)
    .fetch_all(pool)
    .await?;
    let mut nodes: HashMap<String, Entry> = HashMap::with_capacity(rows.len());
    let mut children: HashMap<String, Vec<String>> = HashMap::new();
    for row in &rows {
        let id: String = row.try_get("id")?;
        let parent_id: Option<String> = row.try_get("parent_id")?;
        if let Some(parent) = &parent_id {
            children.entry(parent.clone()).or_default().push(id.clone());
        }
        let sha256: Option<String> = row.try_get("sha256")?;
        nodes.insert(
            id.clone(),
            Entry {
                node: SharedNode {
                    id,
                    parent_id,
                    kind: row.try_get("kind")?,
                    name: row.try_get("name")?,
                    size: row.try_get("size")?,
                    mime: row
                        .try_get::<Option<String>, _>("mime")?
                        .unwrap_or_default(),
                    sha256: sha256.unwrap_or_default(),
                    thumbnail_sha256: row.try_get("thumbnail_sha256")?,
                    updated_at: format_time(row.try_get("updated_at")?),
                },
                file_id: row.try_get("file_id")?,
            },
        );
    }
    // 先找出全部可见的 ID，再按顺序取出（根在前）。
    let mut order: Vec<(String, bool)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let root_set: HashSet<&str> = roots.iter().map(String::as_str).collect();
    for root in &roots {
        if !nodes.contains_key(root) || seen.contains(root) {
            continue;
        }
        // 上层也被分享了时，由上层带出它。
        let mut parent = nodes[root].node.parent_id.clone();
        let mut nested = false;
        let mut guard = 0;
        while let Some(id) = parent {
            if root_set.contains(id.as_str()) && nodes.contains_key(&id) {
                nested = true;
                break;
            }
            guard += 1;
            if guard > MAX_DEPTH * 2 {
                break;
            }
            parent = nodes
                .get(&id)
                .and_then(|entry| entry.node.parent_id.clone());
        }
        if nested {
            continue;
        }
        seen.insert(root.clone());
        order.push((root.clone(), true));
        let mut index = order.len() - 1;
        while index < order.len() {
            let current = order[index].0.clone();
            if let Some(items) = children.get(&current) {
                for child in items {
                    if seen.insert(child.clone()) {
                        order.push((child.clone(), false));
                    }
                }
            }
            index += 1;
        }
    }
    Ok(order
        .into_iter()
        .filter_map(|(id, root)| {
            nodes.remove(&id).map(|mut entry| {
                if root {
                    entry.node.parent_id = None;
                }
                entry
            })
        })
        .collect())
}

/// 分享的状态：过期优先，其次文件都没了或分享人已不能访问。
async fn share_status(
    state: &AppState,
    share: &ShareRow,
    entries: Option<&[Entry]>,
) -> ServerResult<&'static str> {
    if share.expired(now_utc()) {
        return Ok(STATUS_EXPIRED);
    }
    let empty = match entries {
        Some(entries) => entries.is_empty(),
        None => live_count(&state.pool, &share.id).await? == 0,
    };
    if empty || !sharer_has_access(state, share).await? {
        return Ok(STATUS_INVALID);
    }
    Ok(STATUS_ACTIVE)
}

async fn live_count(pool: &MySqlPool, share_id: &str) -> ServerResult<i64> {
    Ok(sqlx::query_scalar(
        "SELECT COUNT(*) FROM drive_share_items i JOIN drive_nodes n ON n.id = i.node_id
         WHERE i.share_id = ? AND n.deleted_at IS NULL",
    )
    .bind(share_id)
    .fetch_one(pool)
    .await?)
}

async fn shared_info(state: &AppState, share: &ShareRow, status: &str) -> ServerResult<SharedInfo> {
    Ok(SharedInfo {
        code: share.code.clone(),
        title: share.title.clone(),
        sharer_name: user_display_name(&state.pool, &share.user_id).await?,
        created_at: format_time(share.created_at),
        expires_at: share.expires_at.map(format_time),
        needs_password: share.password.is_some(),
        status: status.to_string(),
    })
}

async fn bump(pool: &MySqlPool, share_id: &str, column: &str) -> ServerResult<()> {
    // 列名只来自本文件里的常量。
    sqlx::query(&format!(
        "UPDATE drive_shares SET {column} = {column} + 1 WHERE id = ?"
    ))
    .bind(share_id)
    .execute(pool)
    .await?;
    Ok(())
}

/// 校验提取码并计数：`source` 为来源 IP 或账号。
fn check_password(
    state: &AppState,
    share: &ShareRow,
    source: &str,
    password: Option<&str>,
) -> ServerResult<()> {
    let Some(expected) = share.password.as_deref() else {
        return Ok(());
    };
    let source_key = format!("{source}|{}", share.id);
    if state
        .share_failure_limiter
        .exceeded(&source_key, FAILURES_PER_SOURCE)
        || state
            .share_total_failure_limiter
            .exceeded(&share.id, FAILURES_PER_SHARE)
    {
        return Err(ServerError::TooManyRequests(
            "提取码输错次数过多，请稍后再试".to_string(),
        ));
    }
    // 格式不对的输入也按输错计数。
    let given = normalize_password(password)
        .ok()
        .flatten()
        .unwrap_or_default();
    if bool::from(given.as_bytes().ct_eq(expected.as_bytes())) {
        return Ok(());
    }
    state
        .share_failure_limiter
        .try_acquire(&source_key, usize::MAX);
    state
        .share_total_failure_limiter
        .try_acquire(&share.id, usize::MAX);
    Err(ServerError::Forbidden(if given.is_empty() {
        "请输入提取码".to_string()
    } else {
        "提取码错误".to_string()
    }))
}

/// 按分享码取出分享；不存在时按来源计数，超过上限返回 429。
async fn lookup(state: &AppState, source: &str, code: &str) -> ServerResult<ShareRow> {
    ensure_enabled(state)?;
    if state
        .share_lookup_limiter
        .exceeded(source, LOOKUPS_PER_SOURCE)
    {
        return Err(ServerError::TooManyRequests(
            "访问太频繁，请稍后再试".to_string(),
        ));
    }
    match find_share(&state.pool, code).await? {
        Some(share) => Ok(share),
        None => {
            state.share_lookup_limiter.try_acquire(source, usize::MAX);
            Err(not_found())
        }
    }
}

fn ip_source(client: &ClientMeta) -> String {
    format!("ip:{}", client.ip)
}

// ---------- 公开接口（不需要登录） ----------

/// 打开链接时的分享信息：不需要提取码。
pub async fn public_info(
    State(state): State<AppState>,
    client: ClientMeta,
    Path(code): Path<String>,
) -> ServerResult<Json<SharedInfo>> {
    let share = lookup(&state, &ip_source(&client), &code).await?;
    let status = share_status(&state, &share, None).await?;
    Ok(Json(shared_info(&state, &share, status).await?))
}

/// 校验提取码，换取访问令牌。
pub async fn public_unlock(
    State(state): State<AppState>,
    client: ClientMeta,
    Path(code): Path<String>,
    Json(payload): Json<ShareUnlockRequest>,
) -> ServerResult<Json<ShareUnlockResponse>> {
    let share = lookup(&state, &ip_source(&client), &code).await?;
    let status = share_status(&state, &share, None).await?;
    if status != STATUS_ACTIVE {
        return Err(gone(status));
    }
    check_password(
        &state,
        &share,
        &ip_source(&client),
        payload.password.as_deref(),
    )?;
    Ok(Json(ShareUnlockResponse {
        token: share.token(&state.config.jwt_secret),
    }))
}

#[derive(Deserialize)]
pub struct TokenQuery {
    #[serde(default)]
    t: Option<String>,
    #[serde(default)]
    thumbnail: bool,
}

/// 取出分享、校验令牌并确认仍然有效，返回分享与展开的内容。
async fn open_with_token(
    state: &AppState,
    source: &str,
    code: &str,
    token: Option<&str>,
) -> ServerResult<(ShareRow, Vec<Entry>)> {
    let share = lookup(state, source, code).await?;
    if !share.token_ok(&state.config.jwt_secret, token) {
        return Err(ServerError::Forbidden(
            "请输入提取码（提取码可能已修改）".to_string(),
        ));
    }
    let entries = shared_entries(&state.pool, &share).await?;
    let status = share_status(state, &share, Some(&entries)).await?;
    if status != STATUS_ACTIVE {
        return Err(gone(status));
    }
    Ok((share, entries))
}

/// 分享的文件列表（记一次浏览）。
pub async fn public_nodes(
    State(state): State<AppState>,
    client: ClientMeta,
    Path(code): Path<String>,
    Query(query): Query<TokenQuery>,
) -> ServerResult<Json<SharedContent>> {
    let (share, entries) =
        open_with_token(&state, &ip_source(&client), &code, query.t.as_deref()).await?;
    bump(&state.pool, &share.id, "view_count").await?;
    Ok(Json(SharedContent {
        info: shared_info(&state, &share, STATUS_ACTIVE).await?,
        nodes: entries.into_iter().map(|entry| entry.node).collect(),
        token: share.token(&state.config.jwt_secret),
        own: false,
    }))
}

/// 下载分享里的一个文件（缩略图不计下载次数）。
pub async fn public_download(
    State(state): State<AppState>,
    client: ClientMeta,
    Path((code, node_id)): Path<(String, String)>,
    Query(query): Query<TokenQuery>,
) -> ServerResult<Response> {
    let (share, entries) =
        open_with_token(&state, &ip_source(&client), &code, query.t.as_deref()).await?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.node.id == node_id && entry.node.kind == KIND_FILE)
        .ok_or_else(|| ServerError::NotFound("文件不存在或已被删除".to_string()))?;
    let file_id = entry
        .file_id
        .filter(|_| !entry.node.sha256.is_empty())
        .ok_or_else(|| ServerError::NotFound("文件已被清理".to_string()))?;
    let response = serve_attachment(&state, &file_id, &entry.node.name, query.thumbnail).await?;
    if !query.thumbnail {
        bump(&state.pool, &share.id, "download_count").await?;
    }
    Ok(response)
}

// ---------- 应用内打开与保存 ----------

fn user_source(auth: &AuthUser) -> String {
    format!("user:{}", auth.user_id)
}

/// 应用内打开别人的分享：校验提取码，返回内容与访问令牌（自己的分享不计浏览）。
pub async fn open_shared(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(code): Path<String>,
    Json(payload): Json<ShareUnlockRequest>,
) -> ServerResult<Json<SharedContent>> {
    let source = user_source(&auth);
    let share = lookup(&state, &source, &code).await?;
    let own = share.user_id == auth.user_id;
    let entries = shared_entries(&state.pool, &share).await?;
    let status = share_status(&state, &share, Some(&entries)).await?;
    if status != STATUS_ACTIVE {
        return Err(gone(status));
    }
    if !own {
        check_password(&state, &share, &source, payload.password.as_deref())?;
        bump(&state.pool, &share.id, "view_count").await?;
    }
    Ok(Json(SharedContent {
        info: shared_info(&state, &share, status).await?,
        nodes: entries.into_iter().map(|entry| entry.node).collect(),
        token: share.token(&state.config.jwt_secret),
        own,
    }))
}

/// 把分享里选中的文件与文件夹（连同里面的内容）保存到自己的微盘，不复制文件内容。
pub async fn save_shared(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<SaveDriveShareRequest>,
) -> ServerResult<Json<DriveMutation>> {
    let source = user_source(&auth);
    let share = lookup(&state, &source, &payload.code).await?;
    let entries = shared_entries(&state.pool, &share).await?;
    let status = share_status(&state, &share, Some(&entries)).await?;
    if status != STATUS_ACTIVE {
        return Err(gone(status));
    }
    let own = share.user_id == auth.user_id;
    if !own {
        check_password(&state, &share, &source, payload.password.as_deref())?;
    }
    let drive = open_drive(&state, &auth, &key).await?;

    // 选中的项：为空时为全部根；上层也选中时由上层带出。
    let by_id: HashMap<&str, &Entry> = entries.iter().map(|e| (e.node.id.as_str(), e)).collect();
    let selected: Vec<&str> = if payload.ids.is_empty() {
        entries
            .iter()
            .filter(|e| e.node.parent_id.is_none())
            .map(|e| e.node.id.as_str())
            .collect()
    } else {
        let ids = normalize_ids(&payload.ids)?;
        let mut picked = Vec::with_capacity(ids.len());
        for id in &ids {
            let entry = by_id
                .get(id.as_str())
                .ok_or_else(|| ServerError::NotFound("要保存的文件已不在分享里".to_string()))?;
            picked.push(entry.node.id.as_str());
        }
        let chosen: HashSet<&str> = picked.iter().copied().collect();
        picked
            .into_iter()
            .filter(|id| {
                let mut parent = by_id[id].node.parent_id.as_deref();
                while let Some(current) = parent {
                    if chosen.contains(current) {
                        return false;
                    }
                    parent = by_id.get(current).and_then(|e| e.node.parent_id.as_deref());
                }
                true
            })
            .collect()
    };
    let mut children: HashMap<&str, Vec<&Entry>> = HashMap::new();
    for entry in &entries {
        if let Some(parent) = entry.node.parent_id.as_deref() {
            children.entry(parent).or_default().push(entry);
        }
    }
    // 每个选中项连同下级：(条目, 在新树里的层数，选中项为 1)；已被清理的文件跳过。
    let mut plans: Vec<Vec<(&Entry, usize)>> = Vec::with_capacity(selected.len());
    for id in &selected {
        let mut list = vec![(by_id[id], 1)];
        let mut index = 0;
        while index < list.len() {
            let (entry, level) = list[index];
            if entry.node.kind == KIND_FOLDER {
                for child in children.get(entry.node.id.as_str()).into_iter().flatten() {
                    list.push((child, level + 1));
                }
            }
            index += 1;
        }
        list.retain(|(entry, _)| entry.node.kind == KIND_FOLDER || !entry.node.sha256.is_empty());
        if !list.is_empty() {
            plans.push(list);
        }
    }
    if plans.is_empty() {
        return Err(bad("没有可以保存的文件"));
    }

    let parent_id = payload.parent_id.as_deref();
    let creator = user_display_name(&state.pool, &auth.user_id).await?;
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    let depth = tree.folder_depth(parent_id)?;
    let added: usize = plans.iter().map(Vec::len).sum();
    let added_bytes: i64 = plans.iter().flatten().map(|(e, _)| e.node.size).sum();
    tree.ensure_capacity(added, added_bytes, state.config.drive_quota_bytes)?;
    for plan in &plans {
        // 文件夹本身占一层，文件不占。
        let height = plan
            .iter()
            .filter(|(entry, _)| entry.node.kind == KIND_FOLDER)
            .map(|(_, level)| *level)
            .max()
            .unwrap_or(0);
        if depth + height > MAX_DEPTH {
            return Err(bad(format!(
                "「{}」的文件夹层级太深，放到这里会超过 {MAX_DEPTH} 层",
                plan[0].0.node.name
            )));
        }
    }
    let mut taken = tree.names_in(parent_id, &HashSet::new());
    let now = now_utc();
    let mut roots = Vec::with_capacity(plans.len());
    for plan in &plans {
        // 原 ID → 新 ID；下级按展开顺序（上级在前）插入。
        let mut mapped: HashMap<&str, String> = HashMap::with_capacity(plan.len());
        let mut rows = Vec::with_capacity(plan.len());
        for (index, (entry, _)) in plan.iter().enumerate() {
            let id = Uuid::new_v4().to_string();
            let (parent, name) = if index == 0 {
                (
                    parent_id.map(str::to_string),
                    unique_name(&entry.node.name, &mut taken),
                )
            } else {
                let parent = entry
                    .node
                    .parent_id
                    .as_deref()
                    .and_then(|p| mapped.get(p))
                    .cloned();
                (parent, entry.node.name.clone())
            };
            mapped.insert(entry.node.id.as_str(), id.clone());
            rows.push((id, parent, name, *entry));
        }
        roots.push(rows[0].0.clone());
        for chunk in rows.chunks(500) {
            let mut qb = QueryBuilder::new(
                "INSERT INTO drive_nodes (id, space_id, parent_id, kind, name, file_id, size,
                    created_by, created_by_name, created_at, updated_at) ",
            );
            qb.push_values(chunk, |mut row, (id, parent, name, entry)| {
                let file = entry.node.kind == KIND_FILE;
                row.push_bind(id)
                    .push_bind(&drive.space_id)
                    .push_bind(parent)
                    .push_bind(&entry.node.kind)
                    .push_bind(name)
                    .push_bind(entry.file_id.as_deref().filter(|_| file))
                    .push_bind(if file { entry.node.size } else { 0 })
                    .push_bind(&auth.user_id)
                    .push_bind(&creator)
                    .push_bind(now)
                    .push_bind(now);
            });
            qb.build().execute(&mut *tx).await?;
        }
    }
    if !own {
        sqlx::query("UPDATE drive_shares SET save_count = save_count + 1 WHERE id = ?")
            .bind(&share.id)
            .execute(&mut *tx)
            .await?;
    }
    finish(&state, &drive, tx, version, roots).await
}

// ---------- 分享人：新建、列表、修改、取消 ----------

fn share_user(state: &AppState) -> ServerResult<()> {
    ensure_enabled(state).map_err(|_| ServerError::Forbidden("服务端已关闭微盘分享".to_string()))
}

fn random_code() -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(CODE_LEN)
        .map(char::from)
        .collect()
}

/// 我的分享；`only` 不为空时只取这一个。
async fn load_my_shares(
    state: &AppState,
    user_id: &str,
    only: Option<&str>,
) -> ServerResult<Vec<DriveShare>> {
    let mut qb = QueryBuilder::new(format!(
        "SELECT q.*,
            (SELECT COUNT(*) FROM drive_share_items i JOIN drive_nodes n ON n.id = i.node_id
              WHERE i.share_id = q.id AND n.deleted_at IS NULL) AS live_count,
            (SELECT n.kind FROM drive_share_items i JOIN drive_nodes n ON n.id = i.node_id
              WHERE i.share_id = q.id ORDER BY i.position LIMIT 1) AS first_kind
         FROM ({SHARE_SELECT} WHERE s.user_id = "
    ));
    qb.push_bind(user_id);
    if let Some(id) = only {
        qb.push(" AND s.id = ").push_bind(id);
    }
    qb.push(") q ORDER BY q.created_at DESC, q.id");
    let rows = qb.build().fetch_all(&state.pool).await?;
    // 还能访问的微盘（名称也从这里取）；不在其中的会话微盘已退出或已解散。
    let names: HashMap<String, String> = load_spaces(state, user_id, None)
        .await?
        .into_iter()
        .map(|space| (space.key, space.name))
        .collect();
    let now = now_utc();
    rows.iter()
        .map(|row| {
            let share = share_from_row(row)?;
            let live: i64 = row.try_get("live_count")?;
            let first_kind: Option<String> = row.try_get("first_kind")?;
            let key = share.space_key();
            let space_name = names.get(&key).cloned();
            let status = if share.expired(now) {
                STATUS_EXPIRED
            } else if live == 0 || space_name.is_none() {
                STATUS_INVALID
            } else {
                STATUS_ACTIVE
            };
            Ok(DriveShare {
                url: state
                    .config
                    .drive_share_base_url
                    .as_ref()
                    .map(|base| format!("{base}/s/{}", share.code)),
                space_name: space_name.unwrap_or_else(|| "已退出的会话".to_string()),
                space_key: key,
                folder: share.item_count == 1 && first_kind.as_deref() == Some(KIND_FOLDER),
                live_count: live,
                status: status.to_string(),
                expires_at: share.expires_at.map(format_time),
                created_at: format_time(share.created_at),
                id: share.id,
                code: share.code,
                title: share.title,
                item_count: share.item_count,
                password: share.password,
                view_count: share.view_count,
                download_count: share.download_count,
                save_count: share.save_count,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(Into::into)
}

async fn load_my_share(state: &AppState, user_id: &str, id: &str) -> ServerResult<DriveShare> {
    load_my_shares(state, user_id, Some(id))
        .await?
        .pop()
        .ok_or_else(not_found)
}

fn expires_at(days: Option<i64>) -> Option<NaiveDateTime> {
    days.map(|days| now_utc() + Duration::days(days))
}

/// 分享一个微盘里的文件与文件夹。
pub async fn create_share(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<CreateDriveShareRequest>,
) -> ServerResult<Json<DriveShare>> {
    share_user(&state)?;
    let password =
        normalize_password(payload.password.as_deref()).map_err(ServerError::BadRequest)?;
    let days = validate_expires_days(payload.expires_in_days).map_err(ServerError::BadRequest)?;
    let ids = normalize_ids(&payload.ids)?;
    if !state
        .share_create_limiter
        .try_acquire(&auth.user_id, CREATES_PER_MINUTE)
    {
        return Err(ServerError::TooManyRequests(
            "分享太频繁，请稍后再试".to_string(),
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM drive_shares WHERE user_id = ?")
        .bind(&auth.user_id)
        .fetch_one(&state.pool)
        .await?;
    if count >= MAX_SHARES_PER_USER {
        return Err(ServerError::Conflict(format!(
            "最多保留 {MAX_SHARES_PER_USER} 个分享，请先在“我的分享”里取消一些"
        )));
    }
    let drive = open_drive(&state, &auth, &key).await?;
    let tree = {
        let mut conn = state.pool.acquire().await?;
        Tree::load(&mut conn, &drive.space_id).await?
    };
    for id in &ids {
        tree.live(id)?;
    }
    // 上层文件夹也选中时，只记上层。
    let chosen: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let items: Vec<&String> = ids
        .iter()
        .filter(|id| {
            let mut parent = tree.nodes[id.as_str()].parent_id.as_deref();
            while let Some(current) = parent {
                if chosen.contains(current) {
                    return false;
                }
                parent = tree.nodes.get(current).and_then(|n| n.parent_id.as_deref());
            }
            true
        })
        .collect();
    let title = share_title(&tree.nodes[items[0].as_str()].name, items.len());
    let share_id = Uuid::new_v4().to_string();
    let now = now_utc();
    let mut attempts = 0;
    loop {
        let mut tx = state.pool.begin().await?;
        let inserted = sqlx::query(
            "INSERT INTO drive_shares (id, code, space_id, user_id, title, item_count, password,
                expires_at, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&share_id)
        .bind(random_code())
        .bind(&drive.space_id)
        .bind(&auth.user_id)
        .bind(&title)
        .bind(items.len() as i32)
        .bind(&password)
        .bind(expires_at(days))
        .bind(now)
        .bind(now)
        .execute(&mut *tx)
        .await;
        match inserted {
            Ok(_) => {}
            // 分享码撞上了（库里不区分大小写比较），换一个重试。
            Err(sqlx::Error::Database(err)) if err.is_unique_violation() && attempts < 5 => {
                attempts += 1;
                continue;
            }
            Err(err) => return Err(err.into()),
        }
        let mut qb =
            QueryBuilder::new("INSERT INTO drive_share_items (share_id, node_id, position) ");
        qb.push_values(items.iter().enumerate(), |mut row, (index, id)| {
            row.push_bind(&share_id)
                .push_bind(*id)
                .push_bind(index as i32);
        });
        qb.build().execute(&mut *tx).await?;
        tx.commit().await?;
        break;
    }
    Ok(Json(load_my_share(&state, &auth.user_id, &share_id).await?))
}

pub async fn list_shares(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
) -> ServerResult<Json<Vec<DriveShare>>> {
    share_user(&state)?;
    Ok(Json(load_my_shares(&state, &auth.user_id, None).await?))
}

/// 修改提取码或有效期（有效期从现在重新起算）；省略的字段不变。
pub async fn update_share(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(id): Path<String>,
    Json(payload): Json<UpdateDriveShareRequest>,
) -> ServerResult<Json<DriveShare>> {
    share_user(&state)?;
    let mut qb = QueryBuilder::new("UPDATE drive_shares SET updated_at = ");
    qb.push_bind(now_utc());
    match &payload.password {
        Presence::Absent => {}
        value => {
            let password = normalize_password(value.as_option().map(String::as_str))
                .map_err(ServerError::BadRequest)?;
            qb.push(", password = ").push_bind(password);
        }
    }
    if !payload.expires_in_days.is_absent() {
        let days = validate_expires_days(payload.expires_in_days.to_option())
            .map_err(ServerError::BadRequest)?;
        qb.push(", expires_at = ").push_bind(expires_at(days));
    }
    qb.push(" WHERE id = ").push_bind(&id);
    qb.push(" AND user_id = ").push_bind(&auth.user_id);
    if qb.build().execute(&state.pool).await?.rows_affected() == 0 {
        return Err(not_found());
    }
    Ok(Json(load_my_share(&state, &auth.user_id, &id).await?))
}

/// 取消分享：链接立即失效。
pub async fn cancel_shares(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Json(payload): Json<DriveShareIds>,
) -> ServerResult<Json<DriveShareIds>> {
    share_user(&state)?;
    let ids = normalize_ids(&payload.ids)?;
    let mut qb = QueryBuilder::new("DELETE FROM drive_shares WHERE user_id = ");
    qb.push_bind(&auth.user_id);
    qb.push(" AND id IN (");
    let mut list = qb.separated(", ");
    for id in &ids {
        list.push_bind(id);
    }
    qb.push(")");
    qb.build().execute(&state.pool).await?;
    Ok(Json(DriveShareIds { ids }))
}

/// 清理过期超过 [`EXPIRED_KEEP_DAYS`] 天的分享。
pub async fn purge_expired_shares(pool: &MySqlPool) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM drive_shares WHERE expires_at < ?")
        .bind(now_utc() - Duration::days(EXPIRED_KEEP_DAYS))
        .execute(pool)
        .await?
        .rows_affected())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn share(password: Option<&str>) -> ShareRow {
        let now = now_utc();
        ShareRow {
            id: "s1".to_string(),
            code: "Ab12Cd34Ef".to_string(),
            space_id: "sp".to_string(),
            user_id: "u".to_string(),
            title: "t".to_string(),
            item_count: 1,
            password: password.map(str::to_string),
            expires_at: None,
            created_at: now,
            view_count: 0,
            download_count: 0,
            save_count: 0,
            conversation_id: None,
        }
    }

    #[test]
    fn tokens_follow_the_password() {
        let open = share(None);
        assert!(open.token_ok("secret", None), "没有提取码时不要令牌");
        let locked = share(Some("abcd"));
        let token = locked.token("secret");
        assert_eq!(token.len(), 32);
        assert!(locked.token_ok("secret", Some(&token)));
        assert!(!locked.token_ok("secret", None));
        assert!(!locked.token_ok("other", Some(&token)));
        assert!(
            !share(Some("abce")).token_ok("secret", Some(&token)),
            "改提取码后失效"
        );
    }

    #[test]
    fn codes_are_alphanumeric() {
        let code = random_code();
        assert!(is_valid_code(&code), "{code}");
        let mut expired = share(None);
        let now = now_utc();
        assert!(!expired.expired(now));
        expired.expires_at = Some(now);
        assert!(expired.expired(now));
    }
}
