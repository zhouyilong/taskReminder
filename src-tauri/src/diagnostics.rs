//! 诊断日志：正式版没有控制台，偶发问题写到 `<数据目录>/logs/` 下的文件里，便于事后排查。
//! 只记状态与错误，不记用户内容。

use std::io::Write;
use std::sync::Mutex;

use tauri::AppHandle;

use crate::paths;

/// 超过这么大就清空重写。
const LIMIT_BYTES: u64 = 256 * 1024;

static WRITING: Mutex<()> = Mutex::new(());

/// 追加一行；写不进去时忽略，不影响业务。
pub fn append(app: &AppHandle, file: &str, message: &str) {
    eprintln!("[{file}] {message}");
    let Ok(dir) = paths::resolve_data_dir(app).map(|dir| dir.join("logs")) else {
        return;
    };
    let _guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(file);
    let too_big = std::fs::metadata(&path)
        .map(|m| m.len() > LIMIT_BYTES)
        .unwrap_or(false);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(!too_big)
        .write(true)
        .truncate(too_big)
        .open(&path);
    if let Ok(mut file) = file {
        let _ = writeln!(file, "{} {}", crate::time::now_string(), message);
    }
}
