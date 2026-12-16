//! 微盘（v3.2.18）：协议 DTO、名称校验与重名处理。
//!
//! 每个账号一个“我的微盘”，每个聊天会话一个共享微盘；文件内容与聊天共用 `chat_files`，
//! 因此存入微盘、从微盘发送都不需要重新上传。

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::chat::{normalize_file_name, ChatAttachment, ChatConversationKind};

/// 服务端支持微盘（经健康接口 `chatFeatures` 声明，关闭时不声明）。
pub const CHAT_FEATURE_DRIVE: &str = "chat.drive";
/// “我的微盘”在接口路径里的键；会话微盘的键是会话 ID。
pub const PERSONAL_KEY: &str = "personal";
pub const KIND_FOLDER: &str = "folder";
pub const KIND_FILE: &str = "file";

/// 一个微盘最多多少项（含回收站）。客户端整体拉取，数量须有上限。
pub const MAX_NODES: usize = 5000;
/// 文件夹最多嵌套几层。
pub const MAX_DEPTH: usize = 8;
/// 一次最多操作多少项。
pub const MAX_BATCH: usize = 100;
pub const MAX_NAME_CHARS: usize = 120;
pub const DEFAULT_QUOTA_MB: u64 = 2048;
pub const DEFAULT_TRASH_DAYS: i64 = 30;
/// “聊天文件”每页条数。
pub const DEFAULT_CHAT_FILE_PAGE: i64 = 50;
pub const MAX_CHAT_FILE_PAGE: i64 = 100;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveSpace {
    /// `personal` 或会话 ID。
    pub key: String,
    pub name: String,
    /// 会话类型；“我的微盘”为空。
    #[serde(default)]
    pub conversation_kind: Option<ChatConversationKind>,
    #[serde(default)]
    pub avatar: Option<String>,
    pub file_count: i64,
    /// 已用字节数（含回收站）。
    pub used_bytes: i64,
    /// 容量上限，0 为不限。
    pub quota_bytes: i64,
    /// 每次改动加一。
    pub version: i64,
}

/// 从哪条聊天消息存入的（只在能看到那个会话的微盘里记录）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveSource {
    pub conversation_id: String,
    pub message_id: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveNode {
    pub id: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    /// `folder` / `file`。
    pub kind: String,
    pub name: String,
    pub size: i64,
    /// 文件内容；文件夹为空。`available = false` 表示已被管理员清理。
    #[serde(default)]
    pub file: Option<ChatAttachment>,
    #[serde(default)]
    pub created_by: Option<String>,
    pub created_by_name: String,
    pub created_at: String,
    pub updated_at: String,
    /// 当前账号能否重命名、移动和删除。
    pub can_manage: bool,
    #[serde(default)]
    pub source: Option<DriveSource>,
    /// 以下两项只在回收站中有值。
    #[serde(default)]
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub deleted_by_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveSnapshot {
    pub space: DriveSpace,
    pub nodes: Vec<DriveNode>,
}

/// 写操作的结果：涉及的项与新的版本号。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveMutation {
    pub version: i64,
    pub ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateDriveFolderRequest {
    #[serde(default)]
    pub parent_id: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveUploadedFile {
    /// `chat_files.id`（`POST /chat/files` 或秒传返回）。
    pub file_id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddDriveFilesRequest {
    #[serde(default)]
    pub parent_id: Option<String>,
    pub files: Vec<DriveUploadedFile>,
}

/// 存入微盘的来源：聊天消息、本人的收藏，或另一个微盘里的文件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DriveImportSource {
    Message {
        conversation_id: String,
        message_id: i64,
    },
    Favorite {
        favorite_id: i64,
    },
    Node {
        space_key: String,
        node_id: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDriveFilesRequest {
    #[serde(default)]
    pub parent_id: Option<String>,
    pub sources: Vec<DriveImportSource>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameDriveNodeRequest {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoveDriveNodesRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub parent_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveNodeIds {
    pub ids: Vec<String>,
}

/// SSE `event: drive`：某个微盘有改动。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveEventPayload {
    pub key: String,
    pub version: i64,
}

fn clip(value: &str, max: usize) -> String {
    value.chars().take(max).collect()
}

/// 把文件名拆成主名与扩展名（含点）；没有扩展名或以点开头时扩展名为空。
fn split_name(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(index) if index > 0 && name[index..].chars().count() <= 17 => name.split_at(index),
        _ => (name, ""),
    }
}

/// 文件名：去掉路径与控制字符，过长时保留扩展名截断。
pub fn normalize_node_file_name(raw: &str) -> String {
    let name = normalize_file_name(raw);
    if name.chars().count() <= MAX_NAME_CHARS {
        return name;
    }
    let (stem, extension) = split_name(&name);
    format!(
        "{}{}",
        clip(stem, MAX_NAME_CHARS - extension.chars().count()),
        extension
    )
}

/// 用户输入的名称（新建文件夹、重命名）：不合法时报错，而不是悄悄改掉。
pub fn validate_node_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().all(|c| c == '.') {
        return Err("名称不能为空".to_string());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(format!("名称不能超过 {MAX_NAME_CHARS} 个字"));
    }
    if name.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    }) {
        return Err("名称不能包含 / \\ : * ? \" < > |".to_string());
    }
    Ok(name.to_string())
}

/// 判断重名用的键：不区分大小写（与 Windows 一致）。
pub fn name_key(name: &str) -> String {
    name.to_lowercase()
}

/// 同一文件夹内不重名的名称：已被占用时加“ (1)”“ (2)”，并登记到 `taken`（存 [`name_key`]）。
pub fn unique_name(name: &str, taken: &mut HashSet<String>) -> String {
    if taken.insert(name_key(name)) {
        return name.to_string();
    }
    let (stem, extension) = split_name(name);
    let mut index = 1;
    loop {
        let suffix = format!(" ({index}){extension}");
        let keep = MAX_NAME_CHARS.saturating_sub(suffix.chars().count());
        let candidate = format!("{}{}", clip(stem, keep), suffix);
        if taken.insert(name_key(&candidate)) {
            return candidate;
        }
        index += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_get_a_number_when_taken() {
        let mut taken = HashSet::from([name_key("报告.PDF")]);
        assert_eq!(unique_name("报告.pdf", &mut taken), "报告 (1).pdf");
        assert_eq!(unique_name("报告.pdf", &mut taken), "报告 (2).pdf");
        assert_eq!(unique_name("资料", &mut taken), "资料");
        assert_eq!(unique_name("资料", &mut taken), "资料 (1)");
        let long = "长".repeat(MAX_NAME_CHARS);
        assert_eq!(unique_name(&long, &mut taken), long);
        let renamed = unique_name(&long, &mut taken);
        assert_eq!(renamed.chars().count(), MAX_NAME_CHARS);
        assert!(renamed.ends_with(" (1)"));
    }

    #[test]
    fn typed_names_are_validated_and_file_names_are_clipped() {
        assert_eq!(validate_node_name("  合同 ").unwrap(), "合同");
        for bad in ["", "  ", "..", "a/b", "a\\b", "a:b", "a\nb"] {
            assert!(validate_node_name(bad).is_err(), "{bad:?}");
        }
        let long = format!("{}.docx", "长".repeat(200));
        let name = normalize_node_file_name(&long);
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
        assert!(name.ends_with(".docx"));
        assert_eq!(normalize_node_file_name("C:\\a\\b.txt"), "b.txt");
    }

    #[test]
    fn import_sources_use_tagged_camel_case() {
        let source: DriveImportSource = serde_json::from_value(serde_json::json!({
            "type": "message", "conversationId": "c1", "messageId": 7
        }))
        .unwrap();
        assert_eq!(
            source,
            DriveImportSource::Message {
                conversation_id: "c1".to_string(),
                message_id: 7
            }
        );
        assert_eq!(
            serde_json::to_value(DriveImportSource::Node {
                space_key: PERSONAL_KEY.to_string(),
                node_id: "n".to_string()
            })
            .unwrap(),
            serde_json::json!({ "type": "node", "spaceKey": "personal", "nodeId": "n" })
        );
    }
}
