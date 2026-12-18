//! 微盘（v3.2.18）：“我的微盘”与每个会话的共享微盘。
//!
//! - 权限完全跟着会话走：每个接口都先经 `require_access` 校验成员身份，微盘自己不存成员。
//! - 文件只引用 `chat_files`，存入与发送都不复制内容；存入后与原消息无关。
//! - 写操作在事务里锁住微盘行并把 `version` 加一，读出整棵树后在内存里校验层级、重名与容量；
//!   提交后经 SSE `event: drive` 通知，客户端重新拉取该微盘。

use std::collections::{HashMap, HashSet};

use axum::{
    extract::{FromRequestParts, Path, Query, State},
    http::request::Parts,
    response::Response,
    Json,
};
use chrono::{Duration, NaiveDateTime};
use serde::Deserialize;
use sqlx::{mysql::MySqlRow, MySql, MySqlConnection, MySqlPool, QueryBuilder, Row, Transaction};
use task_reminder_core::chat::{
    like_pattern, normalize_search_terms, ChatAttachment, ChatConversationKind, ChatSearchPage,
};
use task_reminder_core::drive::{
    name_key, normalize_node_file_name, unique_name, validate_node_name, AddDriveFilesRequest,
    CreateDriveFolderRequest, DriveEventPayload, DriveImportSource, DriveMutation, DriveNode,
    DriveNodeIds, DriveSnapshot, DriveSource, DriveSpace, ImportDriveFilesRequest,
    MoveDriveNodesRequest, RenameDriveNodeRequest, DEFAULT_CHAT_FILE_PAGE, KIND_FILE, KIND_FOLDER,
    MAX_BATCH, MAX_CHAT_FILE_PAGE, MAX_DEPTH, MAX_NODES, PERSONAL_KEY,
};
use task_reminder_core::permissions;
use uuid::Uuid;

use super::conversations::load_summaries;
use super::files::{serve_attachment, DownloadQuery};
use super::messages::{attach_files, fetch_rows, visible_messages};
use super::{
    format_time, now_utc, recipient_ids, require_access, user_display_name, Access, ChatUser,
};
use crate::auth::AuthUser;
use crate::error::{ServerError, ServerResult};
use crate::events::ServerEvent;
use crate::state::AppState;

mod share;
pub use share::{
    cancel_shares, create_share, list_shares, open_shared, public_download, public_info,
    public_nodes, public_unlock, purge_expired_shares, save_shared, update_share,
};

/// 已登录且聊天与微盘都开启时的请求上下文。
pub struct DriveUser(pub AuthUser);

impl FromRequestParts<AppState> for DriveUser {
    type Rejection = ServerError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> ServerResult<Self> {
        let ChatUser(user) = ChatUser::from_request_parts(parts, state).await?;
        if !state.config.drive_enabled {
            return Err(ServerError::Forbidden("服务端已关闭微盘功能".to_string()));
        }
        Ok(Self(user))
    }
}

fn bad(message: impl Into<String>) -> ServerError {
    ServerError::BadRequest(message.into())
}

fn missing() -> ServerError {
    ServerError::NotFound("文件不存在或已被删除".to_string())
}

/// 当前账号对一个微盘的访问权。
struct Drive {
    key: String,
    space_id: String,
    /// 会话微盘对应的会话；“我的微盘”为空。
    conversation: Option<Access>,
    user_id: String,
    /// 能管理别人添加的内容：我的微盘、私聊双方、群主、有“聊天文件”权限的管理员（公共大厅）。
    manage_all: bool,
}

impl Drive {
    fn can_manage(&self, created_by: Option<&str>) -> bool {
        self.manage_all || created_by == Some(self.user_id.as_str())
    }

    /// 来源消息只在看得到那个会话的微盘里记录：我的微盘，或同一个会话的微盘。
    fn keep_source(&self, source: Option<DriveSource>) -> Option<DriveSource> {
        source.filter(|source| match &self.conversation {
            None => true,
            Some(conversation) => conversation.id == source.conversation_id,
        })
    }
}

async fn find_space(
    pool: &MySqlPool,
    owner_id: Option<&str>,
    conversation_id: Option<&str>,
) -> ServerResult<Option<String>> {
    Ok(
        sqlx::query_scalar("SELECT id FROM drive_spaces WHERE owner_id = ? OR conversation_id = ?")
            .bind(owner_id)
            .bind(conversation_id)
            .fetch_optional(pool)
            .await?,
    )
}

/// 校验访问权并取得微盘（首次访问时创建）。
async fn open_drive(state: &AppState, auth: &AuthUser, key: &str) -> ServerResult<Drive> {
    let conversation = if key == PERSONAL_KEY {
        None
    } else {
        Some(require_access(state, &auth.user_id, key).await?)
    };
    let manage_all = match &conversation {
        None => true,
        Some(access) => match access.kind {
            // 文件传输助手（v3.2.22 起有自己的微盘）只有本人。
            ChatConversationKind::Direct | ChatConversationKind::Transfer => true,
            ChatConversationKind::Channel => auth.has(permissions::CHAT_FILES_MANAGE),
            _ => access.owner_id.as_deref() == Some(auth.user_id.as_str()),
        },
    };
    let owner_id = conversation.is_none().then_some(auth.user_id.as_str());
    let conversation_id = conversation.as_ref().map(|access| access.id.as_str());
    let space_id = match find_space(&state.pool, owner_id, conversation_id).await? {
        Some(id) => id,
        None => {
            // 并发首次访问时由唯一键保证只有一行。
            sqlx::query(
                "INSERT IGNORE INTO drive_spaces (id, owner_id, conversation_id, version, created_at)
                 VALUES (?, ?, ?, 0, ?)",
            )
            .bind(Uuid::new_v4().to_string())
            .bind(owner_id)
            .bind(conversation_id)
            .bind(now_utc())
            .execute(&state.pool)
            .await?;
            find_space(&state.pool, owner_id, conversation_id)
                .await?
                .ok_or_else(|| ServerError::Internal("创建微盘失败".to_string()))?
        }
    };
    Ok(Drive {
        key: key.to_string(),
        space_id,
        conversation,
        user_id: auth.user_id.clone(),
        manage_all,
    })
}

// ---------- 微盘列表与快照 ----------

#[derive(Clone, Copy, Default)]
struct Usage {
    files: i64,
    bytes: i64,
    version: i64,
}

/// 各微盘的用量，键为 `personal` 或会话 ID。
async fn load_usage(
    pool: &MySqlPool,
    user_id: &str,
    conversation_ids: &[&str],
) -> ServerResult<HashMap<String, Usage>> {
    let mut qb = QueryBuilder::new(
        "SELECT s.conversation_id, s.version,
                CAST(COALESCE(SUM(n.kind = 'file' AND n.deleted_at IS NULL), 0) AS SIGNED) AS files,
                CAST(COALESCE(SUM(n.size), 0) AS SIGNED) AS bytes
         FROM drive_spaces s LEFT JOIN drive_nodes n ON n.space_id = s.id
         WHERE s.owner_id = ",
    );
    qb.push_bind(user_id);
    if !conversation_ids.is_empty() {
        qb.push(" OR s.conversation_id IN (");
        let mut ids = qb.separated(", ");
        for id in conversation_ids {
            ids.push_bind(*id);
        }
        qb.push(")");
    }
    qb.push(" GROUP BY s.id, s.conversation_id, s.version");
    qb.build()
        .fetch_all(pool)
        .await?
        .iter()
        .map(|row| {
            let key: Option<String> = row.try_get("conversation_id")?;
            Ok((
                key.unwrap_or_else(|| PERSONAL_KEY.to_string()),
                Usage {
                    files: row.try_get("files")?,
                    bytes: row.try_get("bytes")?,
                    version: row.try_get("version")?,
                },
            ))
        })
        .collect()
}

/// `only` 为空时列出我的微盘与全部会话的微盘，否则只取这一个。
async fn load_spaces(
    state: &AppState,
    user_id: &str,
    only: Option<&str>,
) -> ServerResult<Vec<DriveSpace>> {
    let summaries = if only == Some(PERSONAL_KEY) {
        Vec::new()
    } else {
        // 文件传输助手（v3.2.22）排在会话微盘的最前面，其余按会话列表的顺序。
        let mut summaries = load_summaries(state, user_id, only).await?;
        summaries.sort_by_key(|item| item.kind != ChatConversationKind::Transfer);
        summaries
    };
    let ids: Vec<&str> = summaries.iter().map(|item| item.id.as_str()).collect();
    let usage = load_usage(&state.pool, user_id, &ids).await?;
    let quota_bytes = state.config.drive_quota_bytes;
    let space = |key: String, name: String, kind, avatar| {
        let used = usage.get(&key).copied().unwrap_or_default();
        DriveSpace {
            key,
            name,
            conversation_kind: kind,
            avatar,
            file_count: used.files,
            used_bytes: used.bytes,
            quota_bytes,
            version: used.version,
        }
    };
    let mut spaces = Vec::with_capacity(summaries.len() + 1);
    if only.is_none_or(|key| key == PERSONAL_KEY) {
        spaces.push(space(
            PERSONAL_KEY.to_string(),
            "我的微盘".to_string(),
            None,
            None,
        ));
    }
    spaces.extend(summaries.into_iter().map(|item| {
        let avatar = match item.peer {
            Some(peer) => peer.avatar,
            None => item.avatar,
        };
        space(item.id, item.name, Some(item.kind), avatar)
    }));
    Ok(spaces)
}

pub async fn list_spaces(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
) -> ServerResult<Json<Vec<DriveSpace>>> {
    Ok(Json(load_spaces(&state, &auth.user_id, None).await?))
}

const NODE_SELECT: &str = "SELECT n.id, n.parent_id, n.kind, n.name, n.size, n.file_id, n.created_by,
        n.created_by_name, n.source_conversation_id, n.source_message_id, n.created_at, n.updated_at,
        n.deleted_at, n.deleted_by, n.deleted_by_name,
        f.mime, f.sha256, f.thumbnail_sha256
     FROM drive_nodes n LEFT JOIN chat_files f ON f.id = n.file_id
     WHERE n.space_id = ?";

fn source_from_row(row: &MySqlRow) -> Result<Option<DriveSource>, sqlx::Error> {
    let conversation_id: Option<String> = row.try_get("source_conversation_id")?;
    let message_id: Option<i64> = row.try_get("source_message_id")?;
    Ok(conversation_id
        .zip(message_id)
        .map(|(conversation_id, message_id)| DriveSource {
            conversation_id,
            message_id,
        }))
}

fn node_from_row(drive: &Drive, row: &MySqlRow) -> Result<DriveNode, sqlx::Error> {
    let name: String = row.try_get("name")?;
    let size: i64 = row.try_get("size")?;
    let created_by: Option<String> = row.try_get("created_by")?;
    let deleted_by: Option<String> = row.try_get("deleted_by")?;
    let sha256: Option<String> = row.try_get("sha256")?;
    let file = match row.try_get::<Option<String>, _>("file_id")? {
        Some(id) => Some(ChatAttachment {
            id,
            name: name.clone(),
            size,
            mime: row
                .try_get::<Option<String>, _>("mime")?
                .unwrap_or_default(),
            available: sha256.is_some(),
            sha256: sha256.unwrap_or_default(),
            thumbnail_sha256: row.try_get("thumbnail_sha256")?,
        }),
        None => None,
    };
    Ok(DriveNode {
        id: row.try_get("id")?,
        parent_id: row.try_get("parent_id")?,
        kind: row.try_get("kind")?,
        can_manage: drive.can_manage(created_by.as_deref())
            || deleted_by.as_deref() == Some(drive.user_id.as_str()),
        name,
        size,
        file,
        created_by,
        created_by_name: row.try_get("created_by_name")?,
        created_at: format_time(row.try_get("created_at")?),
        updated_at: format_time(row.try_get("updated_at")?),
        source: source_from_row(row)?,
        deleted_at: row
            .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
            .map(format_time),
        deleted_by_name: row.try_get("deleted_by_name")?,
    })
}

pub async fn snapshot(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
) -> ServerResult<Json<DriveSnapshot>> {
    let drive = open_drive(&state, &auth, &key).await?;
    // 先读版本号再读内容：期间有改动时客户端拿到的版本偏旧，收到事件后会再拉一次。
    let space = load_spaces(&state, &auth.user_id, Some(&drive.key))
        .await?
        .pop()
        .ok_or_else(|| ServerError::NotFound("会话不存在".to_string()))?;
    let nodes = sqlx::query(&format!("{NODE_SELECT} AND n.deleted_at IS NULL"))
        .bind(&drive.space_id)
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|row| node_from_row(&drive, row))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(DriveSnapshot { space, nodes }))
}

// ---------- 写操作：在事务里读出整棵树 ----------

#[derive(Clone)]
struct TreeNode {
    parent_id: Option<String>,
    folder: bool,
    name: String,
    size: i64,
    created_by: Option<String>,
    deleted_by: Option<String>,
    deleted: bool,
    trash_root_id: Option<String>,
}

struct Tree {
    nodes: HashMap<String, TreeNode>,
}

impl Tree {
    async fn load(conn: &mut MySqlConnection, space_id: &str) -> ServerResult<Self> {
        let nodes = sqlx::query(
            "SELECT id, parent_id, kind, name, size, created_by, deleted_by, deleted_at, trash_root_id
             FROM drive_nodes WHERE space_id = ?",
        )
        .bind(space_id)
        .fetch_all(&mut *conn)
        .await?
        .iter()
        .map(|row| {
            Ok((
                row.try_get("id")?,
                TreeNode {
                    parent_id: row.try_get("parent_id")?,
                    folder: row.try_get::<String, _>("kind")? == KIND_FOLDER,
                    name: row.try_get("name")?,
                    size: row.try_get("size")?,
                    created_by: row.try_get("created_by")?,
                    deleted_by: row.try_get("deleted_by")?,
                    deleted: row
                        .try_get::<Option<NaiveDateTime>, _>("deleted_at")?
                        .is_some(),
                    trash_root_id: row.try_get("trash_root_id")?,
                },
            ))
        })
        .collect::<Result<_, sqlx::Error>>()?;
        Ok(Self { nodes })
    }

    fn live(&self, id: &str) -> ServerResult<&TreeNode> {
        self.nodes
            .get(id)
            .filter(|node| !node.deleted)
            .ok_or_else(missing)
    }

    /// 目标文件夹须存在；返回它的层数（根目录为 0）。
    fn folder_depth(&self, parent_id: Option<&str>) -> ServerResult<usize> {
        let mut depth = 0;
        let mut current = parent_id;
        while let Some(id) = current {
            let node = self
                .nodes
                .get(id)
                .filter(|node| node.folder && !node.deleted)
                .ok_or_else(|| ServerError::NotFound("目标文件夹不存在".to_string()))?;
            depth += 1;
            // 正常数据不会成环，这里只防脏数据死循环。
            if depth > MAX_DEPTH * 2 {
                return Err(bad("文件夹层级异常"));
            }
            current = node.parent_id.as_deref();
        }
        Ok(depth)
    }

    /// 某一项连同下级（满足 `include`）的全部 ID，自己在最前。
    fn subtree(&self, id: &str, include: impl Fn(&TreeNode) -> bool) -> Vec<String> {
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for (child, node) in &self.nodes {
            if let Some(parent) = node.parent_id.as_deref().filter(|_| include(node)) {
                children.entry(parent).or_default().push(child);
            }
        }
        let mut found = vec![id.to_string()];
        let mut seen = HashSet::from([id]);
        let mut index = 0;
        while index < found.len() {
            let next: Vec<&str> = children
                .get(found[index].as_str())
                .map(|items| {
                    items
                        .iter()
                        .copied()
                        .filter(|child| seen.insert(child))
                        .collect()
                })
                .unwrap_or_default();
            found.extend(next.into_iter().map(str::to_string));
            index += 1;
        }
        found
    }

    /// 子树里文件夹的层数：单个文件为 0，空文件夹为 1。
    fn folder_height(&self, root: &str, ids: &[String]) -> usize {
        let members: HashSet<&str> = ids.iter().map(String::as_str).collect();
        ids.iter()
            .filter(|id| self.nodes[*id].folder)
            .map(|id| {
                let mut height = 1;
                let mut current = id.as_str();
                while current != root && height <= MAX_DEPTH * 2 {
                    match self.nodes[current].parent_id.as_deref() {
                        Some(parent) if members.contains(parent) => {
                            height += 1;
                            current = parent;
                        }
                        _ => break,
                    }
                }
                height
            })
            .max()
            .unwrap_or(0)
    }

    /// 某个文件夹里已占用的名称（不含 `except`）。
    fn names_in(&self, parent_id: Option<&str>, except: &HashSet<&str>) -> HashSet<String> {
        self.nodes
            .iter()
            .filter(|(id, node)| {
                !node.deleted
                    && node.parent_id.as_deref() == parent_id
                    && !except.contains(id.as_str())
            })
            .map(|(_, node)| name_key(&node.name))
            .collect()
    }

    fn ensure_capacity(
        &self,
        added: usize,
        added_bytes: i64,
        quota_bytes: i64,
    ) -> ServerResult<()> {
        if self.nodes.len() + added > MAX_NODES {
            return Err(ServerError::Conflict(format!(
                "一个微盘最多 {MAX_NODES} 项（含回收站），请先清理"
            )));
        }
        let used: i64 = self.nodes.values().map(|node| node.size).sum();
        if quota_bytes > 0 && used + added_bytes > quota_bytes {
            return Err(ServerError::Conflict(
                "微盘空间不足（回收站也占用空间），请先清理".to_string(),
            ));
        }
        Ok(())
    }
}

/// 开始一次写操作：锁住微盘行、版本号加一，并读出整棵树。
async fn begin(
    state: &AppState,
    drive: &Drive,
) -> ServerResult<(Transaction<'static, MySql>, i64, Tree)> {
    let mut tx = state.pool.begin().await?;
    let version: i64 =
        sqlx::query_scalar("SELECT version FROM drive_spaces WHERE id = ? FOR UPDATE")
            .bind(&drive.space_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| ServerError::NotFound("微盘不存在".to_string()))?;
    let version = version + 1;
    sqlx::query("UPDATE drive_spaces SET version = ? WHERE id = ?")
        .bind(version)
        .bind(&drive.space_id)
        .execute(&mut *tx)
        .await?;
    let tree = Tree::load(&mut tx, &drive.space_id).await?;
    Ok((tx, version, tree))
}

/// 提交并通知能看到这个微盘的账号。
async fn finish(
    state: &AppState,
    drive: &Drive,
    tx: Transaction<'static, MySql>,
    version: i64,
    ids: Vec<String>,
) -> ServerResult<Json<DriveMutation>> {
    tx.commit().await?;
    let recipients = match &drive.conversation {
        None => Ok(vec![drive.user_id.clone()]),
        Some(access) => recipient_ids(state, &access.id, access.kind).await,
    };
    // 已经提交，通知失败不能让客户端以为没写成。
    match recipients {
        Ok(user_ids) => state.events.publish_to_users(
            &user_ids,
            ServerEvent::Drive(DriveEventPayload {
                key: drive.key.clone(),
                version,
            }),
        ),
        Err(err) => tracing::warn!(error = %err, "读取微盘成员失败"),
    }
    Ok(Json(DriveMutation { version, ids }))
}

fn normalize_ids(ids: &[String]) -> ServerResult<Vec<String>> {
    let mut seen = HashSet::new();
    let ids: Vec<String> = ids
        .iter()
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .collect();
    ensure_batch(ids.len())?;
    Ok(ids)
}

fn ensure_batch(count: usize) -> ServerResult<()> {
    if count == 0 {
        return Err(bad("没有选择任何文件"));
    }
    if count > MAX_BATCH {
        return Err(bad(format!("一次最多操作 {MAX_BATCH} 项")));
    }
    Ok(())
}

struct NewFile {
    file_id: String,
    name: String,
    source: Option<DriveSource>,
}

async fn insert_files(
    state: &AppState,
    drive: &Drive,
    parent_id: Option<&str>,
    files: Vec<NewFile>,
) -> ServerResult<Json<DriveMutation>> {
    let mut qb = QueryBuilder::new("SELECT id, size FROM chat_files WHERE id IN (");
    let mut list = qb.separated(", ");
    for file in &files {
        list.push_bind(file.file_id.clone());
    }
    qb.push(")");
    let sizes: HashMap<String, i64> = qb
        .build()
        .fetch_all(&state.pool)
        .await?
        .iter()
        .map(|row| Ok((row.try_get("id")?, row.try_get("size")?)))
        .collect::<Result<_, sqlx::Error>>()?;
    if files.iter().any(|file| !sizes.contains_key(&file.file_id)) {
        return Err(bad("文件不存在或已被清理，请重新上传"));
    }
    let creator = user_display_name(&state.pool, &drive.user_id).await?;

    let (mut tx, version, tree) = begin(state, drive).await?;
    tree.folder_depth(parent_id)?;
    let added_bytes = files.iter().map(|file| sizes[&file.file_id]).sum();
    tree.ensure_capacity(files.len(), added_bytes, state.config.drive_quota_bytes)?;
    let mut taken = tree.names_in(parent_id, &HashSet::new());
    let now = now_utc();
    let rows: Vec<(String, String, NewFile)> = files
        .into_iter()
        .map(|file| {
            let name = unique_name(&normalize_node_file_name(&file.name), &mut taken);
            (Uuid::new_v4().to_string(), name, file)
        })
        .collect();
    let mut qb = QueryBuilder::new(
        "INSERT INTO drive_nodes (id, space_id, parent_id, kind, name, file_id, size, created_by,
            created_by_name, source_conversation_id, source_message_id, created_at, updated_at) ",
    );
    qb.push_values(&rows, |mut row, (id, name, file)| {
        row.push_bind(id)
            .push_bind(&drive.space_id)
            .push_bind(parent_id)
            .push_bind(KIND_FILE)
            .push_bind(name)
            .push_bind(&file.file_id)
            .push_bind(sizes[&file.file_id])
            .push_bind(&drive.user_id)
            .push_bind(&creator)
            .push_bind(file.source.as_ref().map(|s| s.conversation_id.as_str()))
            .push_bind(file.source.as_ref().map(|s| s.message_id))
            .push_bind(now)
            .push_bind(now);
    });
    qb.build().execute(&mut *tx).await?;
    let ids = rows.iter().map(|(id, ..)| id.clone()).collect();
    finish(state, drive, tx, version, ids).await
}

pub async fn create_folder(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<CreateDriveFolderRequest>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let name = validate_node_name(&payload.name).map_err(ServerError::BadRequest)?;
    let creator = user_display_name(&state.pool, &auth.user_id).await?;
    let parent_id = payload.parent_id.as_deref();
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    if tree.folder_depth(parent_id)? >= MAX_DEPTH {
        return Err(bad(format!("文件夹最多 {MAX_DEPTH} 层")));
    }
    tree.ensure_capacity(1, 0, 0)?;
    if tree
        .names_in(parent_id, &HashSet::new())
        .contains(&name_key(&name))
    {
        return Err(ServerError::Conflict(
            "这里已经有同名的文件或文件夹".to_string(),
        ));
    }
    let id = Uuid::new_v4().to_string();
    let now = now_utc();
    sqlx::query(
        "INSERT INTO drive_nodes (id, space_id, parent_id, kind, name, created_by, created_by_name, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&drive.space_id)
    .bind(parent_id)
    .bind(KIND_FOLDER)
    .bind(&name)
    .bind(&auth.user_id)
    .bind(&creator)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    finish(&state, &drive, tx, version, vec![id]).await
}

/// 添加已经上传到聊天文件存储的文件。
pub async fn add_files(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<AddDriveFilesRequest>,
) -> ServerResult<Json<DriveMutation>> {
    ensure_batch(payload.files.len())?;
    let drive = open_drive(&state, &auth, &key).await?;
    let files = payload
        .files
        .into_iter()
        .map(|file| NewFile {
            file_id: file.file_id,
            name: file.name,
            source: None,
        })
        .collect();
    insert_files(&state, &drive, payload.parent_id.as_deref(), files).await
}

/// 从聊天消息、本人的收藏或另一个微盘存入，每个来源都按当前账号重新校验可见性。
pub async fn import_files(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<ImportDriveFilesRequest>,
) -> ServerResult<Json<DriveMutation>> {
    ensure_batch(payload.sources.len())?;
    let drive = open_drive(&state, &auth, &key).await?;
    let mut files = Vec::with_capacity(payload.sources.len());
    for source in &payload.sources {
        let mut file = resolve_source(&state, &auth, source).await?;
        file.source = drive.keep_source(file.source);
        files.push(file);
    }
    insert_files(&state, &drive, payload.parent_id.as_deref(), files).await
}

async fn resolve_source(
    state: &AppState,
    auth: &AuthUser,
    source: &DriveImportSource,
) -> ServerResult<NewFile> {
    match source {
        DriveImportSource::Message {
            conversation_id,
            message_id,
        } => {
            let access = require_access(state, &auth.user_id, conversation_id).await?;
            let mut qb = visible_messages(&access, &auth.user_id);
            qb.push(" AND recalled_at IS NULL AND id = ")
                .push_bind(*message_id);
            let message = fetch_rows(&state.pool, qb)
                .await?
                .pop()
                .ok_or_else(|| ServerError::NotFound("消息不存在或已撤回".to_string()))?;
            let file = message
                .attachment
                .ok_or_else(|| bad("只有图片和文件可以存入微盘"))?;
            Ok(NewFile {
                file_id: file.id,
                name: file.name,
                source: Some(DriveSource {
                    conversation_id: access.id,
                    message_id: *message_id,
                }),
            })
        }
        DriveImportSource::Favorite { favorite_id } => {
            let row = sqlx::query(
                "SELECT file_id, content, conversation_id, message_id FROM chat_favorites
                 WHERE id = ? AND user_id = ?",
            )
            .bind(favorite_id)
            .bind(&auth.user_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or_else(|| ServerError::NotFound("收藏不存在".to_string()))?;
            Ok(NewFile {
                file_id: row
                    .try_get::<Option<String>, _>("file_id")?
                    .ok_or_else(|| bad("只有图片和文件可以存入微盘"))?,
                name: row.try_get("content")?,
                source: Some(DriveSource {
                    conversation_id: row.try_get("conversation_id")?,
                    message_id: row.try_get("message_id")?,
                }),
            })
        }
        DriveImportSource::Node { space_key, node_id } => {
            let from = open_drive(state, auth, space_key).await?;
            let row = live_file(state, &from, node_id).await?;
            Ok(NewFile {
                file_id: row.try_get("file_id")?,
                name: row.try_get("name")?,
                source: source_from_row(&row)?,
            })
        }
    }
}

/// 微盘里的一个文件（不含回收站与文件夹）。
async fn live_file(state: &AppState, drive: &Drive, node_id: &str) -> ServerResult<MySqlRow> {
    sqlx::query(
        "SELECT file_id, name, source_conversation_id, source_message_id FROM drive_nodes
         WHERE id = ? AND space_id = ? AND deleted_at IS NULL AND file_id IS NOT NULL",
    )
    .bind(node_id)
    .bind(&drive.space_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(missing)
}

fn require_manage(drive: &Drive, node: &TreeNode) -> ServerResult<()> {
    if drive.can_manage(node.created_by.as_deref()) {
        Ok(())
    } else {
        Err(ServerError::Forbidden(format!(
            "「{}」不是你添加的，只有添加人或群主可以操作",
            node.name
        )))
    }
}

pub async fn rename_node(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path((key, id)): Path<(String, String)>,
    Json(payload): Json<RenameDriveNodeRequest>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let name = validate_node_name(&payload.name).map_err(ServerError::BadRequest)?;
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    let node = tree.live(&id)?;
    require_manage(&drive, node)?;
    if tree
        .names_in(node.parent_id.as_deref(), &HashSet::from([id.as_str()]))
        .contains(&name_key(&name))
    {
        return Err(ServerError::Conflict(
            "这里已经有同名的文件或文件夹".to_string(),
        ));
    }
    sqlx::query("UPDATE drive_nodes SET name = ?, updated_at = ? WHERE id = ?")
        .bind(&name)
        .bind(now_utc())
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    finish(&state, &drive, tx, version, vec![id]).await
}

pub async fn move_nodes(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<MoveDriveNodesRequest>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let ids = normalize_ids(&payload.ids)?;
    let parent_id = payload.parent_id.as_deref();
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    let depth = tree.folder_depth(parent_id)?;
    let mut taken = tree.names_in(parent_id, &HashSet::new());
    let now = now_utc();
    let mut moved = Vec::new();
    for id in ids {
        let node = tree.live(&id)?;
        require_manage(&drive, node)?;
        if node.parent_id.as_deref() == parent_id {
            continue;
        }
        let subtree = tree.subtree(&id, |node| !node.deleted);
        if parent_id.is_some_and(|target| subtree.iter().any(|item| item == target)) {
            return Err(bad(format!("不能把「{}」移动到它自己里面", node.name)));
        }
        if depth + tree.folder_height(&id, &subtree) > MAX_DEPTH {
            return Err(bad(format!("文件夹最多 {MAX_DEPTH} 层")));
        }
        sqlx::query("UPDATE drive_nodes SET parent_id = ?, name = ?, updated_at = ? WHERE id = ?")
            .bind(parent_id)
            .bind(unique_name(&node.name, &mut taken))
            .bind(now)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        moved.push(id);
    }
    finish(&state, &drive, tx, version, moved).await
}

/// 移到回收站：删除文件夹时连同里面的内容，恢复时一起恢复。
pub async fn delete_nodes(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<DriveNodeIds>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let ids = normalize_ids(&payload.ids)?;
    let deleter = user_display_name(&state.pool, &auth.user_id).await?;
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    let now = now_utc();
    let mut done: HashSet<String> = HashSet::new();
    let mut roots = Vec::new();
    // 先处理上层：同时选中文件夹与它里面的文件时，文件随文件夹一起删除。
    let mut ordered = Vec::with_capacity(ids.len());
    for id in ids {
        let node = tree.live(&id)?;
        ordered.push((tree.folder_depth(node.parent_id.as_deref())?, id));
    }
    ordered.sort();
    for (_, id) in ordered {
        if done.contains(&id) {
            continue;
        }
        let subtree = tree.subtree(&id, |node| !node.deleted);
        for item in &subtree {
            require_manage(&drive, &tree.nodes[item])?;
        }
        let mut qb = QueryBuilder::new("UPDATE drive_nodes SET deleted_at = ");
        qb.push_bind(now);
        qb.push(", deleted_by = ").push_bind(&auth.user_id);
        qb.push(", deleted_by_name = ").push_bind(&deleter);
        qb.push(", trash_root_id = ").push_bind(&id);
        qb.push(" WHERE deleted_at IS NULL AND id IN (");
        let mut list = qb.separated(", ");
        for item in &subtree {
            list.push_bind(item);
        }
        qb.push(")");
        qb.build().execute(&mut *tx).await?;
        done.extend(subtree);
        roots.push(id);
    }
    finish(&state, &drive, tx, version, roots).await
}

// ---------- 回收站 ----------

/// 回收站：删除文件夹时只列出文件夹本身，大小为里面全部文件之和。
pub async fn list_trash(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
) -> ServerResult<Json<Vec<DriveNode>>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let sizes: HashMap<String, i64> = sqlx::query(
        "SELECT trash_root_id, CAST(SUM(size) AS SIGNED) AS size FROM drive_nodes
         WHERE space_id = ? AND trash_root_id IS NOT NULL GROUP BY trash_root_id",
    )
    .bind(&drive.space_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|row| Ok((row.try_get("trash_root_id")?, row.try_get("size")?)))
    .collect::<Result<_, sqlx::Error>>()?;
    let mut nodes = sqlx::query(&format!(
        "{NODE_SELECT} AND n.trash_root_id = n.id ORDER BY n.deleted_at DESC, n.name"
    ))
    .bind(&drive.space_id)
    .fetch_all(&state.pool)
    .await?
    .iter()
    .map(|row| node_from_row(&drive, row))
    .collect::<Result<Vec<_>, _>>()?;
    for node in &mut nodes {
        node.size = sizes.get(&node.id).copied().unwrap_or(node.size);
    }
    Ok(Json(nodes))
}

/// 回收站里的一项；能管理的是添加人、删除人与能管理全部内容的人。
fn trashed<'a>(tree: &'a Tree, drive: &Drive, id: &str) -> ServerResult<&'a TreeNode> {
    let node = tree
        .nodes
        .get(id)
        .filter(|node| node.trash_root_id.as_deref() == Some(id))
        .ok_or_else(missing)?;
    if node.deleted_by.as_deref() != Some(drive.user_id.as_str()) {
        require_manage(drive, node)?;
    }
    Ok(node)
}

/// 恢复到原来的文件夹；原文件夹已经不在（或放不下层级）时恢复到根目录。
pub async fn restore_nodes(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<DriveNodeIds>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let ids = normalize_ids(&payload.ids)?;
    let (mut tx, version, mut tree) = begin(&state, &drive).await?;
    let now = now_utc();
    for id in &ids {
        let node = trashed(&tree, &drive, id)?.clone();
        let subtree = tree.subtree(id, |node| node.trash_root_id.as_deref() == Some(id));
        let height = tree.folder_height(id, &subtree);
        let parent_id = node.parent_id.clone().filter(|parent| {
            tree.folder_depth(Some(parent))
                .is_ok_and(|depth| depth + height <= MAX_DEPTH)
        });
        let mut taken = tree.names_in(parent_id.as_deref(), &HashSet::new());
        let name = unique_name(&node.name, &mut taken);
        sqlx::query(
            "UPDATE drive_nodes SET deleted_at = NULL, deleted_by = NULL, deleted_by_name = NULL, trash_root_id = NULL
             WHERE space_id = ? AND trash_root_id = ?",
        )
        .bind(&drive.space_id)
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE drive_nodes SET parent_id = ?, name = ?, updated_at = ? WHERE id = ?")
            .bind(&parent_id)
            .bind(&name)
            .bind(now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        // 内存里的树同步更新，后面的项才能正确判断重名与上级文件夹。
        for item in subtree {
            if let Some(entry) = tree.nodes.get_mut(&item) {
                entry.deleted = false;
                entry.trash_root_id = None;
            }
        }
        if let Some(entry) = tree.nodes.get_mut(id) {
            entry.parent_id = parent_id;
            entry.name = name;
        }
    }
    finish(&state, &drive, tx, version, ids).await
}

/// 彻底删除：只解除引用，文件内容由后台“清理未引用文件”回收。
pub async fn purge_nodes(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Json(payload): Json<DriveNodeIds>,
) -> ServerResult<Json<DriveMutation>> {
    let drive = open_drive(&state, &auth, &key).await?;
    let ids = normalize_ids(&payload.ids)?;
    let (mut tx, version, tree) = begin(&state, &drive).await?;
    for id in &ids {
        trashed(&tree, &drive, id)?;
        sqlx::query("DELETE FROM drive_nodes WHERE space_id = ? AND trash_root_id = ?")
            .bind(&drive.space_id)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    finish(&state, &drive, tx, version, ids).await
}

// ---------- 下载与聊天文件 ----------

pub async fn download_node(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path((key, id)): Path<(String, String)>,
    Query(query): Query<DownloadQuery>,
) -> ServerResult<Response> {
    let drive = open_drive(&state, &auth, &key).await?;
    let row = live_file(&state, &drive, &id).await?;
    serve_attachment(
        &state,
        &row.try_get::<String, _>("file_id")?,
        &row.try_get::<String, _>("name")?,
        query.thumbnail,
    )
    .await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFileQuery {
    /// 文件名关键字，多个词须同时包含。
    #[serde(default)]
    q: Option<String>,
    /// `image` / `file`，省略时两种都要。
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    before_id: Option<i64>,
    #[serde(default)]
    limit: Option<i64>,
}

/// 本会话发过的图片与文件，最新的在前；本人删除或清空的、已撤回的不列出。
pub async fn list_chat_files(
    State(state): State<AppState>,
    DriveUser(auth): DriveUser,
    Path(key): Path<String>,
    Query(query): Query<ChatFileQuery>,
) -> ServerResult<Json<ChatSearchPage>> {
    if key == PERSONAL_KEY {
        return Err(bad("只有会话微盘有聊天文件"));
    }
    let access = require_access(&state, &auth.user_id, &key).await?;
    let limit = query
        .limit
        .unwrap_or(DEFAULT_CHAT_FILE_PAGE)
        .clamp(1, MAX_CHAT_FILE_PAGE);
    let mut qb = visible_messages(&access, &auth.user_id);
    qb.push(" AND recalled_at IS NULL AND file_id IS NOT NULL");
    match query.kind.as_deref() {
        Some(kind @ ("image" | "file")) => {
            qb.push(" AND msg_type = ").push_bind(kind.to_string());
        }
        _ => {
            qb.push(" AND msg_type IN ('image', 'file')");
        }
    }
    if let Some(keyword) = query.q.as_deref().filter(|q| !q.trim().is_empty()) {
        for term in normalize_search_terms(keyword).map_err(ServerError::BadRequest)? {
            qb.push(" AND content LIKE ")
                .push_bind(like_pattern(&term))
                .push(" ESCAPE '!'");
        }
    }
    if let Some(before) = query.before_id {
        qb.push(" AND id < ").push_bind(before);
    }
    qb.push(" ORDER BY id DESC LIMIT ").push_bind(limit + 1);
    let mut messages = fetch_rows(&state.pool, qb).await?;
    let has_more = messages.len() as i64 > limit;
    messages.truncate(limit as usize);
    attach_files(
        &state.pool,
        messages.iter_mut().filter_map(|m| m.attachment.as_mut()),
    )
    .await?;
    Ok(Json(ChatSearchPage { messages, has_more }))
}

// ---------- 定时清理 ----------

/// 物理删除回收站里超过保留期的内容。
pub async fn purge_drive_trash(pool: &MySqlPool, days: i64) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query("DELETE FROM drive_nodes WHERE deleted_at < ?")
        .bind(now_utc() - Duration::days(days))
        .execute(pool)
        .await?
        .rows_affected())
}

/// 每 6 小时清理一次回收站与过期的分享（服务启动时立即执行一次）。
pub fn spawn_drive_cleanup_task(pool: MySqlPool, days: i64) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            match purge_drive_trash(&pool, days).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "已清理微盘回收站"),
                Err(err) => tracing::error!(error = %err, "清理微盘回收站失败"),
            }
            match purge_expired_shares(&pool).await {
                Ok(0) => {}
                Ok(count) => tracing::info!(count, "已清理过期的微盘分享"),
                Err(err) => tracing::error!(error = %err, "清理过期的微盘分享失败"),
            }
        }
    });
}

/// 群解散：微盘一并删除（软解散不会触发外键级联）。
pub(super) async fn delete_conversation_space(
    conn: &mut MySqlConnection,
    conversation_id: &str,
) -> ServerResult<()> {
    sqlx::query("DELETE FROM drive_spaces WHERE conversation_id = ?")
        .bind(conversation_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(items: &[(&str, Option<&str>, bool)]) -> Tree {
        Tree {
            nodes: items
                .iter()
                .map(|(id, parent, folder)| {
                    (
                        id.to_string(),
                        TreeNode {
                            parent_id: parent.map(str::to_string),
                            folder: *folder,
                            name: id.to_string(),
                            size: if *folder { 0 } else { 10 },
                            created_by: None,
                            deleted_by: None,
                            deleted: false,
                            trash_root_id: None,
                        },
                    )
                })
                .collect(),
        }
    }

    #[test]
    fn tree_measures_depth_height_and_subtrees() {
        let tree = tree(&[
            ("a", None, true),
            ("b", Some("a"), true),
            ("c", Some("b"), true),
            ("f", Some("c"), false),
            ("g", None, false),
        ]);
        assert_eq!(tree.folder_depth(None).unwrap(), 0);
        assert_eq!(tree.folder_depth(Some("c")).unwrap(), 3);
        assert!(tree.folder_depth(Some("f")).is_err(), "文件不能当目标");
        let mut ids = tree.subtree("b", |_| true);
        ids.sort();
        assert_eq!(ids, ["b", "c", "f"]);
        assert_eq!(tree.folder_height("a", &tree.subtree("a", |_| true)), 3);
        assert_eq!(tree.folder_height("b", &tree.subtree("b", |_| true)), 2);
        assert_eq!(tree.folder_height("g", &tree.subtree("g", |_| true)), 0);
    }

    #[test]
    fn capacity_counts_items_and_bytes() {
        let tree = tree(&[("a", None, true), ("f", Some("a"), false)]);
        assert!(tree.ensure_capacity(1, 90, 100).is_ok());
        assert!(tree.ensure_capacity(1, 91, 100).is_err());
        assert!(tree.ensure_capacity(1, i64::MAX / 2, 0).is_ok(), "0 为不限");
        assert!(tree.ensure_capacity(MAX_NODES - 1, 0, 0).is_err());
    }
}
