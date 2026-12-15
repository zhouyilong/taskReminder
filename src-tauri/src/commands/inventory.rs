//! 物品收纳（v3.2.9）：只给工作台子应用经 `src/workbench/sdk.ts` 使用。

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use super::{into_api, ApiResult};
use crate::cloud::{inventory_todo_id, InventoryApiResponse, InventoryStatus};
use crate::recurrence::recurring_todo_due;
use crate::state::AppState;
use crate::time;

/// 拖入的图片读入内存的上限（之后在前端压缩）。
const MAX_DROPPED_IMAGE_BYTES: u64 = 40 * 1024 * 1024;
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "heic"];
const TODO_KINDS: &[&str] = &["expire", "warranty", "lent", "lowstock", "shopping"];
/// 生成待办统一打上的标签。
const TODO_TAG: &str = "收纳";

#[tauri::command]
pub async fn inventory_status(state: State<'_, AppState>) -> ApiResult<InventoryStatus> {
    into_api(state.sync.inventory_status().await)
}

#[tauri::command]
pub async fn inventory_api(
    state: State<'_, AppState>,
    method: String,
    path: String,
    body: Option<serde_json::Value>,
) -> ApiResult<InventoryApiResponse> {
    into_api(state.sync.inventory_api(&method, &path, body).await)
}

/// 上传一张已压缩的照片（请求体为原始字节）。
#[tauri::command]
pub async fn inventory_upload_photo(
    state: State<'_, AppState>,
    request: tauri::ipc::Request<'_>,
) -> ApiResult<task_reminder_core::inventory::InventoryUploadedFile> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("照片内容格式无效".to_string());
    };
    into_api(state.sync.inventory_upload_photo(bytes.clone()).await)
}

#[tauri::command]
pub async fn inventory_photo(
    state: State<'_, AppState>,
    space_id: String,
    sha256: String,
) -> ApiResult<tauri::ipc::Response> {
    let bytes = into_api(state.sync.inventory_photo(&space_id, &sha256).await)?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// 把物品照片复制到系统剪贴板（v3.2.16，图片查看器）。
#[tauri::command]
pub async fn inventory_copy_photo(
    state: State<'_, AppState>,
    space_id: String,
    sha256: String,
) -> ApiResult<()> {
    let bytes = into_api(state.sync.inventory_photo(&space_id, &sha256).await)?;
    super::copy_image(bytes).await
}

/// 把物品照片另存到用户选择的位置，取消时返回 `None`（v3.2.16）。
#[tauri::command]
pub async fn inventory_save_photo(
    window: tauri::WebviewWindow,
    state: State<'_, AppState>,
    space_id: String,
    sha256: String,
    name: String,
) -> ApiResult<Option<String>> {
    let bytes = into_api(state.sync.inventory_photo(&space_id, &sha256).await)?;
    let extension = match task_reminder_core::chat::detect_image_mime(&bytes) {
        Some("image/png") => "png",
        Some("image/webp") => "webp",
        _ => "jpg",
    };
    let name = task_reminder_core::chat::normalize_file_name(&format!("{name}.{extension}"));
    let Some(target) = super::chat::window_dialog(&window)
        .set_title("保存照片")
        .set_file_name(&name)
        .add_filter("图片", &[extension])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let target = target.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(&target, bytes)
        .await
        .map_err(|e| format!("保存照片失败：{e}"))?;
    Ok(Some(target.to_string_lossy().to_string()))
}

/// 读取拖入窗口的图片文件（Windows WebView 会拦截 HTML 拖放，只能拿到路径）。
#[tauri::command]
pub async fn inventory_read_image(path: String) -> ApiResult<tauri::ipc::Response> {
    super::read_local_image(path, IMAGE_EXTENSIONS, MAX_DROPPED_IMAGE_BYTES).await
}

#[tauri::command]
pub fn inventory_cache_load(state: State<'_, AppState>, key: String) -> ApiResult<Option<String>> {
    into_api(state.sync.inventory_cache_load(&key))
}

#[tauri::command]
pub fn inventory_cache_save(
    state: State<'_, AppState>,
    key: String,
    json: String,
) -> ApiResult<()> {
    into_api(state.sync.inventory_cache_save(&key, &json))
}

#[tauri::command]
pub fn inventory_cache_remove(state: State<'_, AppState>, key: String) -> ApiResult<()> {
    into_api(state.sync.inventory_cache_remove(&key))
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryTodoResult {
    pub task_id: String,
    /// 这次新建了；`false` 表示之前已经生成过（含已完成或已删除）。
    pub created: bool,
    pub due_at: String,
}

/// 截止时间：那一天 17:30；那一天已过（或没有日期，如购物清单）时为今天 17:30，晚于 17:30 则为明天。
fn todo_due(date: Option<&str>) -> String {
    let now = time::now();
    let fallback = recurring_todo_due(now);
    let due = date
        .and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .and_then(|d| d.and_hms_opt(17, 30, 0))
        .filter(|due| *due > now)
        .unwrap_or(fallback);
    time::format_datetime(&due)
}

/// “加入待办”：在本人的待办里生成一条（ID 由物品、类型与日期确定，不会重复）。
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn inventory_create_todo(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
    kind: String,
    date: Option<String>,
    title: String,
    content: Option<String>,
) -> ApiResult<InventoryTodoResult> {
    if !TODO_KINDS.contains(&kind.as_str()) {
        return Err("待办类型无效".to_string());
    }
    let title: String = title.trim().chars().take(200).collect();
    if title.is_empty() {
        return Err("待办标题不能为空".to_string());
    }
    let date_key = date.clone().unwrap_or_else(time::now_string);
    let id = inventory_todo_id(&item_id, &kind, &date_key);
    let due_at = todo_due(if kind == "shopping" {
        None
    } else {
        date.as_deref()
    });
    let content = content.unwrap_or_default();
    let created = into_api(state.db.create_generated_todo(
        &id,
        &title,
        content.trim(),
        &[TODO_TAG.to_string()],
        &due_at,
    ))?;
    if created.is_some() {
        let _ = app.emit("data-updated", ());
        into_api(state.sync.notify_local_change())?;
    }
    let due_at = into_api(state.db.get_task(&id))?
        .and_then(|task| task.due_at)
        .unwrap_or(due_at);
    Ok(InventoryTodoResult {
        task_id: id,
        created: created.is_some(),
        due_at,
    })
}

/// 导出 CSV：后端弹保存对话框（不接受前端路径），取消时返回 `None`。
#[tauri::command]
pub async fn inventory_save_text(
    window: tauri::WebviewWindow,
    default_name: String,
    content: String,
) -> ApiResult<Option<String>> {
    let name = task_reminder_core::chat::normalize_file_name(&default_name);
    let Some(target) = super::chat::window_dialog(&window)
        .set_title("导出")
        .set_file_name(&name)
        .add_filter("CSV", &["csv"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let target = target.into_path().map_err(|e| e.to_string())?;
    tokio::fs::write(&target, content.as_bytes())
        .await
        .map_err(|e| format!("保存失败：{e}"))?;
    Ok(Some(target.to_string_lossy().to_string()))
}
