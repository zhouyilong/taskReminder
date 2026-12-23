//! 在线聊天命令：仅云端登录态可用，请求与事件处理见 `cloud/chat.rs`。

use serde::Serialize;
use task_reminder_core::chat::{
    AddChatFavoriteRequest, AddChatMembersRequest, AvatarState, ChatContact,
    ChatConversationDetail, ChatConversationSummary, ChatFavorite, ChatFavoritePage, ChatMessage,
    ChatMessagePage, ChatPinnedMessage, ChatSearchPage, ChatUploadedFile, ClearChatResponse,
    CreateGroupChatRequest, HideChatMessagesRequest, HideChatMessagesResponse, MarkChatReadRequest,
    MarkChatReadResponse, OpenDirectChatRequest, SendChatMessageRequest,
    UpdateChatConversationRequest,
};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::chat_alert::ChatDigestView;
use crate::cloud::downloads::DownloadHandle;
use crate::cloud::{ChatFileSource, ChatPreferences, ChatServerInfo, FavoriteQuery, MessageCursor};
use crate::commands::{into_api, ApiResult};
use crate::local_files;
use crate::state::AppState;

#[tauri::command]
pub async fn chat_check_availability(state: State<'_, AppState>) -> ApiResult<ChatServerInfo> {
    into_api(state.sync.chat_available().await)
}

#[tauri::command]
pub async fn chat_list_contacts(state: State<'_, AppState>) -> ApiResult<Vec<ChatContact>> {
    into_api(state.sync.chat_contacts().await)
}

#[tauri::command]
pub async fn chat_list_conversations(
    state: State<'_, AppState>,
) -> ApiResult<Vec<ChatConversationSummary>> {
    into_api(state.sync.chat_conversations().await)
}

#[tauri::command]
pub async fn chat_get_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<ChatConversationDetail> {
    into_api(state.sync.chat_conversation(&conversation_id).await)
}

#[tauri::command]
pub async fn chat_open_direct(
    state: State<'_, AppState>,
    payload: OpenDirectChatRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(state.sync.chat_open_direct(&payload).await)
}

#[tauri::command]
pub async fn chat_create_group(
    state: State<'_, AppState>,
    payload: CreateGroupChatRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(state.sync.chat_create_group(&payload).await)
}

#[tauri::command]
pub async fn chat_update_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: UpdateChatConversationRequest,
) -> ApiResult<ChatConversationSummary> {
    into_api(
        state
            .sync
            .chat_update_conversation(&conversation_id, &payload)
            .await,
    )
}

#[tauri::command]
pub async fn chat_add_members(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: AddChatMembersRequest,
) -> ApiResult<ChatConversationDetail> {
    into_api(
        state
            .sync
            .chat_add_members(&conversation_id, &payload)
            .await,
    )
}

#[tauri::command]
pub async fn chat_remove_member(
    state: State<'_, AppState>,
    conversation_id: String,
    user_id: String,
) -> ApiResult<()> {
    into_api(
        state
            .sync
            .chat_remove_member(&conversation_id, &user_id)
            .await,
    )
}

#[tauri::command]
pub async fn chat_dissolve_group(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<()> {
    into_api(state.sync.chat_dissolve_group(&conversation_id).await)
}

#[tauri::command]
pub async fn chat_list_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    before_id: Option<i64>,
    after_id: Option<i64>,
    around_id: Option<i64>,
    limit: Option<i64>,
) -> ApiResult<ChatMessagePage> {
    let cursor = MessageCursor {
        before_id,
        after_id,
        around_id,
        limit,
    };
    into_api(state.sync.chat_messages(&conversation_id, cursor).await)
}

/// 历史消息搜索（v3.2.4），最新的在前。
#[tauri::command]
pub async fn chat_search_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    keyword: String,
    before_id: Option<i64>,
    limit: Option<i64>,
) -> ApiResult<ChatSearchPage> {
    into_api(
        state
            .sync
            .chat_search(&conversation_id, &keyword, before_id, limit)
            .await,
    )
}

/// 删除消息，默认只对自己（v3.2.4）。
#[tauri::command]
pub async fn chat_hide_messages(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: HideChatMessagesRequest,
) -> ApiResult<HideChatMessagesResponse> {
    into_api(state.sync.chat_hide(&conversation_id, &payload).await)
}

/// 清空聊天记录，只对自己（v3.2.4）。
#[tauri::command]
pub async fn chat_clear_conversation(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<ClearChatResponse> {
    into_api(state.sync.chat_clear(&conversation_id).await)
}

/// 新消息卡片的当前内容（v3.2.4，提醒弹窗加载时读取）。
#[tauri::command]
pub fn chat_alert_snapshot(state: State<AppState>) -> ApiResult<ChatDigestView> {
    Ok(state.sync.chat_alerts().view())
}

/// 从新消息卡片打开会话（不传则打开最新的会话）。
#[tauri::command]
pub fn chat_alert_open(app: AppHandle, conversation_id: Option<String>) -> ApiResult<()> {
    crate::cloud::open_chat_from_alert(&app, conversation_id);
    Ok(())
}

/// 新消息卡片上的“忽略”。
#[tauri::command]
pub fn chat_alert_dismiss(state: State<AppState>) -> ApiResult<()> {
    state.sync.chat_alert_dismiss();
    Ok(())
}

/// 主窗口打开了某个会话：它的新消息不再提醒。
#[tauri::command]
pub fn chat_alert_mark_seen(state: State<AppState>, conversation_id: String) -> ApiResult<()> {
    state.sync.chat_alert_mark_seen(&conversation_id);
    Ok(())
}

#[tauri::command]
pub async fn chat_send_message(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: SendChatMessageRequest,
) -> ApiResult<ChatMessage> {
    into_api(state.sync.chat_send(&conversation_id, &payload).await)
}

#[tauri::command]
pub async fn chat_recall_message(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: i64,
) -> ApiResult<ChatMessage> {
    into_api(state.sync.chat_recall(&conversation_id, message_id).await)
}

/// 会话内置顶的消息（v3.2.17）。
#[tauri::command]
pub async fn chat_list_pins(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<Vec<ChatPinnedMessage>> {
    into_api(state.sync.chat_pins(&conversation_id).await)
}

/// 置顶或取消置顶一条消息，会话成员都能看到（v3.2.17）。
#[tauri::command]
pub async fn chat_set_pin(
    state: State<'_, AppState>,
    conversation_id: String,
    message_id: i64,
    pinned: bool,
) -> ApiResult<()> {
    into_api(
        state
            .sync
            .chat_set_pin(&conversation_id, message_id, pinned)
            .await,
    )
}

/// 我的收藏（v3.2.17），最近收藏的在前。
#[tauri::command]
pub async fn chat_list_favorites(
    state: State<'_, AppState>,
    query: FavoriteQuery,
) -> ApiResult<ChatFavoritePage> {
    into_api(state.sync.chat_favorites(&query).await)
}

#[tauri::command]
pub async fn chat_add_favorite(
    state: State<'_, AppState>,
    payload: AddChatFavoriteRequest,
) -> ApiResult<ChatFavorite> {
    into_api(state.sync.chat_add_favorite(&payload).await)
}

#[tauri::command]
pub async fn chat_remove_favorite(state: State<'_, AppState>, favorite_id: i64) -> ApiResult<()> {
    into_api(state.sync.chat_remove_favorite(favorite_id).await)
}

#[tauri::command]
pub async fn chat_mark_read(
    state: State<'_, AppState>,
    conversation_id: String,
    payload: MarkChatReadRequest,
) -> ApiResult<MarkChatReadResponse> {
    into_api(state.sync.chat_mark_read(&conversation_id, &payload).await)
}

#[tauri::command]
pub fn chat_get_preferences(state: State<AppState>) -> ApiResult<ChatPreferences> {
    into_api(state.sync.chat_preferences())
}

#[tauri::command]
pub fn chat_set_preferences(state: State<AppState>, preferences: ChatPreferences) -> ApiResult<()> {
    into_api(state.sync.set_chat_preferences(preferences))
}

/// 前端告知当前打开的会话（离开聊天页传空），用于决定新消息是否需要提醒。
#[tauri::command]
pub fn chat_set_active_conversation(
    window: tauri::WebviewWindow,
    state: State<AppState>,
    conversation_id: Option<String>,
) -> ApiResult<()> {
    state
        .sync
        .set_active_chat_conversation(window.label(), conversation_id);
    Ok(())
}

/// 选择要发送的文件（v3.2.6）。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedChatFile {
    pub path: String,
    pub name: String,
    pub size: u64,
}

const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub(crate) fn window_dialog(
    window: &tauri::WebviewWindow,
) -> tauri_plugin_dialog::FileDialogBuilder<tauri::Wry> {
    use tauri_plugin_dialog::DialogExt;
    window.dialog().file().set_parent(window)
}

/// 文件路径与大小（拖入或选择的文件），目录与读不到的跳过。
async fn picked(paths: Vec<std::path::PathBuf>) -> Vec<PickedChatFile> {
    let mut files = Vec::new();
    for path in paths {
        let Ok(meta) = tokio::fs::metadata(&path).await else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        files.push(PickedChatFile {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default(),
            path: path.to_string_lossy().to_string(),
            size: meta.len(),
        });
    }
    files
}

/// 仅为本地缩略图读取图片，超出预览限制时仍可按文件名发送。
#[tauri::command]
pub async fn chat_preview_image(path: String) -> ApiResult<tauri::ipc::Response> {
    super::read_local_image(path, IMAGE_EXTENSIONS, 40 * 1024 * 1024).await
}

/// 选择要发送的图片或文件（可多选），取消时返回空列表。
#[tauri::command]
pub async fn chat_pick_files(
    window: tauri::WebviewWindow,
    images_only: bool,
) -> ApiResult<Vec<PickedChatFile>> {
    let mut dialog = window_dialog(&window).set_title(if images_only {
        "选择图片"
    } else {
        "选择文件"
    });
    if images_only {
        dialog = dialog.add_filter("图片", IMAGE_EXTENSIONS);
    }
    let Some(selected) = dialog.blocking_pick_files() else {
        return Ok(Vec::new());
    };
    let paths = selected
        .into_iter()
        .filter_map(|file| file.into_path().ok())
        .collect();
    Ok(picked(paths).await)
}

/// 拖进聊天窗口的文件：补上大小，过滤掉目录。
#[tauri::command]
pub async fn chat_inspect_files(paths: Vec<String>) -> ApiResult<Vec<PickedChatFile>> {
    Ok(picked(paths.into_iter().map(Into::into).collect()).await)
}

#[tauri::command]
pub async fn chat_upload_path(
    state: State<'_, AppState>,
    path: String,
    upload_id: String,
) -> ApiResult<ChatUploadedFile> {
    into_api(state.sync.chat_upload_path(path.into(), &upload_id).await)
}

/// 解码十六进制（文件名经请求头传入时使用，避免非 ASCII 字符）。
fn decode_hex(value: &str) -> Option<Vec<u8>> {
    if !value.len().is_multiple_of(2) {
        return None;
    }
    (0..value.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(value.get(i..i + 2)?, 16).ok())
        .collect()
}

/// 上传粘贴的图片：请求体为原始字节，文件名经 `x-file-name` 头以 UTF-8 的十六进制传入。
#[tauri::command]
pub async fn chat_upload_bytes(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<ChatUploadedFile> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("文件内容格式无效".to_string());
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|value| value.to_str().ok())
        .and_then(decode_hex)
        .and_then(|value| String::from_utf8(value).ok())
        .unwrap_or_else(|| "图片.png".to_string());
    let upload_id = request
        .headers()
        .get("x-upload-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    into_api(
        state
            .sync
            .chat_upload(&name, bytes.clone(), upload_id)
            .await,
    )
}

/// 消息、收藏或微盘里图片或文件的原始字节（先查本机缓存）。
#[tauri::command]
pub async fn chat_file_bytes(
    state: State<'_, AppState>,
    source: ChatFileSource,
    sha256: String,
    thumbnail: Option<bool>,
) -> ApiResult<tauri::ipc::Response> {
    let bytes = into_api(
        state
            .sync
            .chat_file_bytes(&source, &sha256, thumbnail.unwrap_or(false))
            .await,
    )?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// 登记一个可取消的下载（v3.2.26），进度以 `chat-download-progress`（ID、已收字节）发给发起的窗口。
fn begin_download(
    window: &tauri::WebviewWindow,
    state: &State<'_, AppState>,
    download_id: Option<String>,
) -> Option<DownloadHandle> {
    let id = download_id?;
    let (target, event_id) = (window.clone(), id.clone());
    Some(state.sync.begin_download(&id, move |received| {
        let _ = target.emit_to(
            target.label(),
            "chat-download-progress",
            (&event_id, received),
        );
    }))
}

/// 取消正在进行的下载；已经下载完时没有作用。
#[tauri::command]
pub fn chat_cancel_download(state: State<'_, AppState>, download_id: String) -> bool {
    state.sync.cancel_download(&download_id)
}

/// 把消息里的文件另存到用户选择的位置；没有选位置，或下载中被取消时返回 None。
#[tauri::command]
pub async fn chat_save_file(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    source: ChatFileSource,
    sha256: String,
    name: String,
    download_id: Option<String>,
) -> ApiResult<Option<String>> {
    let name = task_reminder_core::chat::normalize_file_name(&name);
    let Some(target) = window_dialog(&window)
        .set_title("保存文件")
        .set_file_name(&name)
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let target = target.into_path().map_err(|e| e.to_string())?;
    let download = begin_download(&window, &state, download_id);
    let Some(bytes) = into_api(
        state
            .sync
            .chat_file_download(&source, &sha256, false, download.as_ref())
            .await,
    )?
    else {
        return Ok(None);
    };
    tokio::fs::write(&target, bytes)
        .await
        .map_err(|e| format!("保存文件失败：{}", e))?;
    if let Ok(dir) = crate::paths::resolve_data_dir(window.app_handle()) {
        local_files::remember(&dir, &sha256, &target);
    }
    Ok(Some(target.to_string_lossy().to_string()))
}

/// 把消息里的图片原图复制到系统剪贴板（v3.2.14），可再粘贴到聊天或其他程序。
#[tauri::command]
pub async fn chat_copy_image(
    state: State<'_, AppState>,
    source: ChatFileSource,
    sha256: String,
) -> ApiResult<()> {
    let bytes = into_api(state.sync.chat_file_bytes(&source, &sha256, false).await)?;
    super::copy_image(bytes).await
}

/// 在系统文件管理器中显示已保存的文件。
#[tauri::command]
pub fn chat_reveal_file(path: String) -> ApiResult<()> {
    local_files::reveal(std::path::Path::new(&path))
}

/// “打开文件夹”（v3.2.18）：本机已有这个文件时直接选中它，否则先存到下载目录。
/// 返回文件路径，下载中被取消时为 None。
#[tauri::command]
pub async fn chat_open_folder(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    source: ChatFileSource,
    sha256: String,
    name: String,
    download_id: Option<String>,
) -> ApiResult<Option<String>> {
    let data_dir = into_api(crate::paths::resolve_data_dir(window.app_handle()))?;
    let path = match local_files::locate(&data_dir, &sha256) {
        Some(path) => path,
        None => {
            let dir = local_files::download_dir().ok_or("找不到系统的下载文件夹")?;
            let download = begin_download(&window, &state, download_id);
            let Some(bytes) = into_api(
                state
                    .sync
                    .chat_file_download(&source, &sha256, false, download.as_ref())
                    .await,
            )?
            else {
                return Ok(None);
            };
            let sha = sha256.clone();
            let path = tauri::async_runtime::spawn_blocking(move || {
                local_files::store(&dir, &name, &sha, &bytes)
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("保存文件失败：{}", e))?;
            local_files::remember(&data_dir, &sha256, &path);
            path
        }
    };
    local_files::reveal(&path)?;
    Ok(Some(path.to_string_lossy().to_string()))
}

/// 在聊天里打开会话并定位到某条消息（v3.2.18，微盘“定位到聊天”）。
#[tauri::command]
pub fn chat_locate_message(
    app: AppHandle,
    conversation_id: String,
    message_id: i64,
) -> ApiResult<()> {
    crate::cloud::locate_chat_message(&app, &conversation_id, message_id);
    Ok(())
}

/// 本人头像（v3.2.16）。
#[tauri::command]
pub async fn chat_my_avatar(state: State<'_, AppState>) -> ApiResult<AvatarState> {
    into_api(state.sync.chat_my_avatar().await)
}

/// 上传头像：请求体为裁剪好的图片字节；带 `x-conversation-id` 请求头时设置群头像，否则为本人头像。
#[tauri::command]
pub async fn chat_set_avatar(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<AvatarState> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("头像内容格式无效".to_string());
    };
    let conversation_id = request
        .headers()
        .get("x-conversation-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    save_avatar(&state, conversation_id, Some(bytes.clone())).await
}

/// 移除头像，恢复成名称首字；`conversation_id` 为空时是本人头像。
#[tauri::command]
pub async fn chat_remove_avatar(
    state: State<'_, AppState>,
    conversation_id: Option<String>,
) -> ApiResult<AvatarState> {
    save_avatar(&state, conversation_id, None).await
}

async fn save_avatar(
    state: &State<'_, AppState>,
    conversation_id: Option<String>,
    bytes: Option<Vec<u8>>,
) -> ApiResult<AvatarState> {
    match conversation_id {
        Some(id) => into_api(state.sync.chat_save_group_avatar(&id, bytes).await).map(|summary| {
            AvatarState {
                avatar: summary.avatar,
            }
        }),
        None => into_api(state.sync.chat_save_my_avatar(bytes).await),
    }
}

#[tauri::command]
pub async fn chat_avatar_bytes(
    state: State<'_, AppState>,
    sha256: String,
) -> ApiResult<tauri::ipc::Response> {
    into_api(state.sync.chat_avatar_bytes(&sha256).await).map(tauri::ipc::Response::new)
}

/// 上报“正在输入”（v3.2.6）。
#[tauri::command]
pub async fn chat_send_typing(
    state: State<'_, AppState>,
    conversation_id: String,
) -> ApiResult<()> {
    into_api(state.sync.chat_typing(&conversation_id).await)
}

/// 用系统默认浏览器打开聊天消息里的链接，只放行 `http(s)`。
#[tauri::command]
pub fn chat_open_link(url: String) -> ApiResult<()> {
    let url = web_url(&url)?;
    let mut command = if cfg!(target_os = "windows") {
        // 不经过命令行解释器，链接里的 `&` 等字符按原样传给协议处理程序。
        let mut command = std::process::Command::new("rundll32.exe");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    command
        .arg(url.as_str())
        .spawn()
        .map_err(|e| format!("打开链接失败：{}", e))?;
    Ok(())
}

fn web_url(raw: &str) -> Result<reqwest::Url, String> {
    reqwest::Url::parse(raw.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| "只支持打开 http 或 https 链接".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_are_opened() {
        assert!(web_url("https://example.com/a?b=1&c=2").is_ok());
        for bad in ["file:///etc/passwd", "javascript:alert(1)", "calc.exe", ""] {
            assert!(web_url(bad).is_err(), "{bad}");
        }
    }
}

#[cfg(test)]
mod file_name_tests {
    use super::decode_hex;

    #[test]
    fn hex_file_names_decode_to_utf8() {
        let bytes = decode_hex("e688aa2e706e67").unwrap();
        assert_eq!(String::from_utf8(bytes).unwrap(), "截.png");
        assert_eq!(decode_hex("abc"), None);
        assert_eq!(decode_hex("zz"), None);
    }
}
