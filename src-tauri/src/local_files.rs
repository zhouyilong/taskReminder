//! 聊天与微盘文件在本机的位置（v3.2.18，“打开文件夹”）。
//!
//! 发送过的原文件、另存过的文件按 SHA-256 记在 `<数据目录>/chat-file-paths.json`；
//! 没有记录或文件已不在时，保存到系统“下载”目录的 `任务提醒` 文件夹。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::cloud::sha256_hex;

const INDEX_FILE: &str = "chat-file-paths.json";
const DOWNLOAD_FOLDER: &str = "任务提醒";
/// 最多记住多少个文件，超出时忘掉最早的。
const MAX_ENTRIES: usize = 1000;

static INDEX_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Entry {
    sha256: String,
    path: PathBuf,
}

fn load(data_dir: &Path) -> Vec<Entry> {
    std::fs::read(data_dir.join(INDEX_FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// 记住一个文件在本机的位置。只是方便下次打开，失败不影响发送与保存。
pub fn remember(data_dir: &Path, sha256: &str, path: &Path) {
    let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut entries = load(data_dir);
    entries.retain(|entry| entry.sha256 != sha256);
    entries.push(Entry {
        sha256: sha256.to_string(),
        path: path.to_path_buf(),
    });
    let extra = entries.len().saturating_sub(MAX_ENTRIES);
    entries.drain(..extra);
    let tmp = data_dir.join(format!("{INDEX_FILE}.part"));
    let saved = serde_json::to_vec(&entries)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&tmp, bytes))
        .and_then(|_| std::fs::rename(&tmp, data_dir.join(INDEX_FILE)));
    if let Err(err) = saved {
        eprintln!("[chat] 记录文件位置失败: {}", err);
    }
}

/// 记得位置且文件还在时返回路径。文件被用户改过也算：他要找的就是这一个。
pub fn locate(data_dir: &Path, sha256: &str) -> Option<PathBuf> {
    let _guard = INDEX_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    load(data_dir)
        .into_iter()
        .find(|entry| entry.sha256 == sha256)
        .map(|entry| entry.path)
        .filter(|path| path.is_file())
}

/// 系统“下载”目录下的 `任务提醒` 文件夹。
pub fn download_dir() -> Option<PathBuf> {
    dirs_next::download_dir()
        .or_else(|| dirs_next::home_dir().map(|home| home.join("Downloads")))
        .map(|dir| dir.join(DOWNLOAD_FOLDER))
}

/// 去掉 Windows 文件名里不允许的字符与保留名，其他系统也用同一规则。
fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_end_matches(['.', ' ']);
    if cleaned.is_empty() {
        return "未命名文件".to_string();
    }
    let stem = cleaned
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit())
    };
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
    {
        return format!("_{cleaned}");
    }
    cleaned.to_string()
}

/// 把内容存进 `dir`：同名且内容相同时直接用原来的文件，否则加序号，绝不覆盖已有文件。
pub fn store(dir: &Path, name: &str, sha256: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;

    std::fs::create_dir_all(dir)?;
    let name = safe_file_name(name);
    let (stem, extension) = match name.rfind('.') {
        Some(index) if index > 0 => name.split_at(index),
        _ => (name.as_str(), ""),
    };
    for index in 0..10_000 {
        let path = if index == 0 {
            dir.join(&name)
        } else {
            dir.join(format!("{stem} ({index}){extension}"))
        };
        match std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(err);
                }
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let same = std::fs::metadata(&path)
                    .is_ok_and(|meta| meta.is_file() && meta.len() == bytes.len() as u64)
                    && std::fs::read(&path).is_ok_and(|found| sha256_hex(&found) == sha256);
                if same {
                    return Ok(path);
                }
            }
            // Windows 上同名的是文件夹时报“拒绝访问”，同样换下一个序号。
            Err(_) if path.is_dir() => {}
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::other("同名文件过多"))
}

/// 在系统文件管理器中选中一个文件。
pub fn reveal(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("文件不存在".to_string());
    }
    #[cfg(target_os = "windows")]
    let result = {
        use std::os::windows::process::CommandExt;
        // explorer 自己解析命令行：只有路径部分带引号时才能正确处理空格与逗号。
        let mut arg = std::ffi::OsString::from("/select,\"");
        arg.push(path.as_os_str());
        arg.push("\"");
        std::process::Command::new("explorer.exe")
            .raw_arg(arg)
            .spawn()
    };
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let result = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn();
    result.map_err(|e| format!("打开文件夹失败：{}", e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_where_files_are_until_they_disappear() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.txt");
        std::fs::write(&file, b"a").unwrap();
        assert_eq!(locate(dir.path(), "sha-a"), None);
        remember(dir.path(), "sha-a", &dir.path().join("old.txt"));
        remember(dir.path(), "sha-a", &file);
        assert_eq!(locate(dir.path(), "sha-a"), Some(file.clone()));
        assert_eq!(load(dir.path()).len(), 1);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(locate(dir.path(), "sha-a"), None);
    }

    #[test]
    fn stores_without_overwriting_and_reuses_same_content() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("下载");
        let save = |bytes: &[u8]| {
            store(&target, "报告.pdf", &sha256_hex(bytes), bytes)
                .unwrap()
                .file_name()
                .unwrap()
                .to_string_lossy()
                .to_string()
        };
        assert_eq!(save(b"one"), "报告.pdf");
        assert_eq!(save(b"two"), "报告 (1).pdf");
        assert_eq!(save(b"two"), "报告 (1).pdf");
        assert_eq!(save(b"one"), "报告.pdf");
        std::fs::create_dir_all(target.join("目录.zip")).unwrap();
        let path = store(&target, "目录.zip", &sha256_hex(b"z"), b"z").unwrap();
        assert!(path.ends_with("目录 (1).zip"));
    }

    #[test]
    fn file_names_are_safe_on_windows() {
        assert_eq!(safe_file_name("a:b?.txt"), "a_b_.txt");
        assert_eq!(safe_file_name("..\\x"), ".._x");
        assert_eq!(safe_file_name("con.txt"), "_con.txt");
        assert_eq!(safe_file_name("COM1"), "_COM1");
        assert_eq!(safe_file_name("company.txt"), "company.txt");
        assert_eq!(safe_file_name("名字. . "), "名字");
        assert_eq!(safe_file_name("  "), "未命名文件");
    }
}
