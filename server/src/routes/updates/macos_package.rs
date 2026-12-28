//! Mac 更新包（`.app.tar.gz`）校验。只检查结构，不代替客户端安装前的签名核对。

use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;
use plist::Value;
use tar::Archive;

use crate::error::{ServerError, ServerResult};

/// 与桌面端 `identifier` 一致。
const BUNDLE_ID: &str = "ylfty.top";
/// 解压后总大小上限，防止很小的压缩包展开成巨大内容。
const MAX_UNPACKED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;
const MAX_INFO_PLIST_BYTES: u64 = 1024 * 1024;

pub fn validate(path: &Path, version: &str) -> ServerResult<()> {
    let bytes = std::fs::read(path).map_err(read_error)?;
    if bytes.len() < 2 || bytes[0] != 0x1f || bytes[1] != 0x8b {
        return Err(bad("文件不是有效的 Mac 更新包"));
    }
    let decoder = GzDecoder::new(Cursor::new(bytes));
    let mut archive = Archive::new(decoder);
    let mut unpacked = 0u64;
    let mut count = 0usize;
    let mut roots = HashSet::new();
    let mut info_plist = None;

    let entries = archive
        .entries()
        .map_err(|_| bad("文件不是有效的 Mac 更新包"))?;
    for entry in entries {
        let mut entry = entry.map_err(|_| bad("Mac 更新包已损坏"))?;
        count += 1;
        if count > MAX_ENTRIES {
            return Err(bad("Mac 更新包内容过多"));
        }
        let path = entry.path().map_err(|_| bad("Mac 更新包路径无效"))?;
        let relative = safe_relative(&path)?;
        let Some(root) = relative.components().next() else {
            return Err(bad("Mac 更新包路径无效"));
        };
        let Component::Normal(root) = root else {
            return Err(bad("Mac 更新包路径无效"));
        };
        let root = root.to_string_lossy().into_owned();
        if !root.ends_with(".app") || root == ".app" {
            return Err(bad("Mac 更新包顶层必须是一个 .app"));
        }
        roots.insert(root.clone());
        if roots.len() > 1 {
            return Err(bad("Mac 更新包顶层只能有一个 .app"));
        }

        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            let target = entry
                .link_name()
                .map_err(|_| bad("Mac 更新包链接无效"))?
                .ok_or_else(|| bad("Mac 更新包链接无效"))?;
            if target.is_absolute() || link_escapes(&relative, &target) {
                return Err(bad("Mac 更新包包含指向包外的链接"));
            }
        } else if !(kind.is_file() || kind.is_dir()) {
            return Err(bad("Mac 更新包包含不支持的文件类型"));
        }

        let size = entry.size();
        unpacked = unpacked.saturating_add(size);
        if unpacked > MAX_UNPACKED_BYTES {
            return Err(bad("Mac 更新包解压后过大"));
        }

        if relative == Path::new(&format!("{root}/Contents/Info.plist")) {
            if size == 0 || size > MAX_INFO_PLIST_BYTES {
                return Err(bad("Mac 更新包的 Info.plist 无效"));
            }
            let mut buf = Vec::with_capacity(size as usize);
            entry
                .read_to_end(&mut buf)
                .map_err(|_| bad("Mac 更新包已损坏"))?;
            info_plist = Some(buf);
        }
    }

    if roots.len() != 1 {
        return Err(bad("Mac 更新包顶层必须是一个 .app"));
    }
    let info = info_plist.ok_or_else(|| bad("Mac 更新包缺少 Info.plist"))?;
    let value =
        Value::from_reader(Cursor::new(info)).map_err(|_| bad("Mac 更新包的 Info.plist 无效"))?;
    let dict = value
        .as_dictionary()
        .ok_or_else(|| bad("Mac 更新包的 Info.plist 无效"))?;
    let identifier = dict
        .get("CFBundleIdentifier")
        .and_then(Value::as_string)
        .unwrap_or_default();
    let short = dict
        .get("CFBundleShortVersionString")
        .and_then(Value::as_string)
        .unwrap_or_default();
    if identifier != BUNDLE_ID {
        return Err(bad("Mac 更新包不是任务提醒"));
    }
    if short != version {
        return Err(bad("Mac 更新包的版本号与填写的版本不一致"));
    }
    Ok(())
}

fn safe_relative(path: &Path) -> ServerResult<PathBuf> {
    if path.is_absolute() {
        return Err(bad("Mac 更新包路径无效"));
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => {
                let text = part.to_string_lossy();
                if text.is_empty() || text.contains('\0') {
                    return Err(bad("Mac 更新包路径无效"));
                }
                out.push(part);
            }
            Component::CurDir => {}
            _ => return Err(bad("Mac 更新包路径无效")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(bad("Mac 更新包路径无效"));
    }
    Ok(out)
}

/// 相对链接按所在目录解析后，必须仍位于同一个 `.app` 内。
fn link_escapes(entry: &Path, target: &Path) -> bool {
    let mut stack: Vec<_> = entry
        .parent()
        .map(|parent| {
            parent
                .components()
                .filter_map(|component| match component {
                    Component::Normal(part) => Some(part.to_os_string()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let root = stack.first().cloned();
    for component in target.components() {
        match component {
            Component::Normal(part) => stack.push(part.to_os_string()),
            Component::CurDir => {}
            Component::ParentDir => {
                if stack.len() <= 1 {
                    return true;
                }
                stack.pop();
            }
            _ => return true,
        }
    }
    stack.first() != root.as_ref()
}

fn bad(message: &str) -> ServerError {
    ServerError::BadRequest(message.to_string())
}

fn read_error(error: std::io::Error) -> ServerError {
    ServerError::Internal(format!("读取上传文件失败: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use tar::{Builder, Header};

    fn pack(entries: &[(&str, Entry<'_>)]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        {
            let mut builder = Builder::new(&mut encoder);
            for (path, entry) in entries {
                match entry {
                    Entry::File(bytes) => {
                        let mut header = Header::new_gnu();
                        header.set_size(bytes.len() as u64);
                        header.set_mode(0o644);
                        header.set_cksum();
                        builder.append_data(&mut header, path, *bytes).unwrap();
                    }
                    Entry::Symlink(target) => {
                        let mut header = Header::new_gnu();
                        header.set_entry_type(tar::EntryType::Symlink);
                        header.set_size(0);
                        header.set_mode(0o777);
                        builder.append_link(&mut header, path, target).unwrap();
                    }
                }
            }
            builder.finish().unwrap();
        }
        encoder.finish().unwrap()
    }

    enum Entry<'a> {
        File(&'a [u8]),
        Symlink(&'a str),
    }

    fn info(version: &str, identifier: &str) -> Vec<u8> {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{identifier}</string>
<key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
        )
        .into_bytes()
    }

    fn write_temp(bytes: &[u8]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        file
    }

    #[test]
    fn accepts_matching_app_bundle() {
        let plist = info("3.2.29", BUNDLE_ID);
        let bytes = pack(&[
            ("任务提醒.app/Contents/Info.plist", Entry::File(&plist)),
            (
                "任务提醒.app/Contents/MacOS/task_reminder_app",
                Entry::File(b"bin"),
            ),
        ]);
        let file = write_temp(&bytes);
        validate(file.path(), "3.2.29").unwrap();
    }

    #[test]
    fn rejects_wrong_version_identity_and_escape() {
        let plist = info("3.2.29", BUNDLE_ID);
        let ok = pack(&[("任务提醒.app/Contents/Info.plist", Entry::File(&plist))]);
        let file = write_temp(&ok);
        assert!(validate(file.path(), "3.2.30").is_err());

        let other = info("3.2.29", "com.example.other");
        let bytes = pack(&[("任务提醒.app/Contents/Info.plist", Entry::File(&other))]);
        let file = write_temp(&bytes);
        assert!(validate(file.path(), "3.2.29").is_err());

        let escape = pack(&[
            ("任务提醒.app/Contents/Info.plist", Entry::File(&plist)),
            (
                "任务提醒.app/Contents/escape",
                Entry::Symlink("../../outside"),
            ),
        ]);
        let file = write_temp(&escape);
        assert!(validate(file.path(), "3.2.29").is_err());

        assert!(safe_relative(Path::new("../任务提醒.app/Contents/Info.plist")).is_err());
        assert!(safe_relative(Path::new("/任务提醒.app/Contents/Info.plist")).is_err());

        let file = write_temp(b"not gzip");
        assert!(validate(file.path(), "3.2.29").is_err());
    }
}
