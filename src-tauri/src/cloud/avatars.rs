//! 个人头像与群头像（v3.2.16）：上传、移除，以及按哈希缓存到 `<数据目录>/cache/avatars`。

use reqwest::Method;
use serde::de::DeserializeOwned;
use task_reminder_core::chat::{AvatarState, ChatConversationSummary, AVATAR_MAX_BYTES};

use super::{parse_response, CloudSyncService};
use crate::errors::AppError;
use crate::paths;

/// 本机头像缓存的总大小上限。
const CACHE_LIMIT_BYTES: u64 = 20 * 1024 * 1024;

fn group_path(conversation_id: &str) -> Result<String, AppError> {
    Ok(format!(
        "/api/v1/chat/conversations/{}/avatar",
        super::chat::path_id(conversation_id)?
    ))
}

impl CloudSyncService {
    /// 头像接口：`bytes` 为 `Some` 时上传（请求体为图片原始字节），否则按 `method` 请求。
    async fn avatar_request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        bytes: Option<Vec<u8>>,
    ) -> Result<T, AppError> {
        self.ensure_chat_session()?;
        if bytes
            .as_ref()
            .is_some_and(|b| b.is_empty() || b.len() > AVATAR_MAX_BYTES)
        {
            return Err(AppError::Invalid("头像图片为空或过大".to_string()));
        }
        let resp = self
            .authed_send(|client, base, token| {
                let builder = client
                    .request(method.clone(), format!("{}{}", base, path))
                    .bearer_auth(token);
                match &bytes {
                    Some(bytes) => builder
                        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
                        .body(bytes.clone()),
                    None => builder,
                }
            })
            .await?;
        parse_response(resp).await
    }

    pub async fn chat_my_avatar(&self) -> Result<AvatarState, AppError> {
        self.avatar_request(Method::GET, "/api/v1/chat/avatar", None)
            .await
    }

    /// 设置（`Some`）或移除（`None`）本人头像。
    pub async fn chat_save_my_avatar(
        &self,
        bytes: Option<Vec<u8>>,
    ) -> Result<AvatarState, AppError> {
        let method = if bytes.is_some() {
            Method::PUT
        } else {
            Method::DELETE
        };
        self.avatar_request(method, "/api/v1/chat/avatar", bytes)
            .await
    }

    /// 设置或移除群头像，仅群主可用。
    pub async fn chat_save_group_avatar(
        &self,
        conversation_id: &str,
        bytes: Option<Vec<u8>>,
    ) -> Result<ChatConversationSummary, AppError> {
        let method = if bytes.is_some() {
            Method::PUT
        } else {
            Method::DELETE
        };
        self.avatar_request(method, &group_path(conversation_id)?, bytes)
            .await
    }

    /// 头像字节：先查本机缓存，没有再下载并校验哈希。
    pub async fn chat_avatar_bytes(&self, sha256: &str) -> Result<Vec<u8>, AppError> {
        let dir = paths::resolve_data_dir(&self.app)?
            .join("cache")
            .join("avatars");
        self.cached_image(
            &format!("chat/avatars/{}", sha256),
            &dir,
            CACHE_LIMIT_BYTES,
            sha256,
            || self.ensure_chat_session(),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_paths_reject_unsafe_ids() {
        assert_eq!(
            group_path("abc-1").unwrap(),
            "/api/v1/chat/conversations/abc-1/avatar"
        );
        assert!(group_path("../me").is_err());
    }
}
