//! Tauri 命令模块，按业务域拆分。

pub mod call;
pub mod chat;
pub mod cloud;
pub mod data;
pub mod drive;
pub mod family;
pub mod focus;
pub mod inventory;
pub mod local_api;
pub mod notification;
pub mod reading;
pub mod recurring;
pub mod review;
pub mod screenshot;
pub mod settings;
pub mod sticky;
pub mod system;
pub mod tasks;
pub mod trash;
pub mod updater;
pub mod workbench;

use crate::errors::AppError;

pub type ApiResult<T> = Result<T, String>;

pub(crate) fn into_api<T>(result: Result<T, AppError>) -> ApiResult<T> {
    result.map_err(|err| err.to_string())
}

/// 把图片写入系统剪贴板（解码与剪贴板接口是同步的，放到阻塞线程）。
async fn copy_image(bytes: Vec<u8>) -> ApiResult<()> {
    let copied = tauri::async_runtime::spawn_blocking(move || crate::clipboard::copy_image(&bytes))
        .await
        .map_err(|e| format!("复制图片失败：{}", e))?;
    into_api(copied)
}

/// 仅供本地预览与压缩，校验文件类型和大小后返回原始字节。
async fn read_local_image(
    path: String,
    extensions: &[&str],
    limit: u64,
) -> ApiResult<tauri::ipc::Response> {
    let path = std::path::PathBuf::from(path);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !extensions.contains(&ext.as_str()) {
        return Err("只能添加图片文件".to_string());
    }
    let meta = tokio::fs::metadata(&path)
        .await
        .map_err(|e| format!("读取图片失败：{e}"))?;
    if !meta.is_file() || meta.len() > limit {
        return Err("图片过大或不是文件".to_string());
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| format!("读取图片失败：{e}"))?;
    Ok(tauri::ipc::Response::new(bytes))
}
