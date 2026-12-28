use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use task_reminder_core::{
    protocol::{release_file_name, ReleaseInfo, DARWIN_AARCH64, WINDOWS_X86_64},
    version::{compare_versions, parse_version},
};
use tempfile::TempPath;
use uuid::Uuid;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedRelease {
    pub server_url: String,
    pub release: ReleaseInfo,
}

/// 当前客户端查询与校验所用的平台。Windows 仍是 `windows-x86_64`。
pub fn current_platform() -> &'static str {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        DARWIN_AARCH64
    } else {
        WINDOWS_X86_64
    }
}

pub fn validate_release(release: &ReleaseInfo, current: &str) -> bool {
    validate_release_for(release, current, current_platform())
}

/// 按指定平台校验。Windows 的文件名规则与 3.2.28 客户端写死的一致。
pub fn validate_release_for(release: &ReleaseInfo, current: &str, platform: &str) -> bool {
    let (Ok(version), Ok(current), Ok(id)) = (
        parse_version(&release.version),
        parse_version(current),
        Uuid::parse_str(&release.id),
    ) else {
        return false;
    };
    let Some(file_name) = release_file_name(platform, &release.version) else {
        return false;
    };
    version.build.is_empty()
        && release.version.len() <= 32
        && compare_versions(&version, &current).is_gt()
        && id.to_string() == release.id
        && release.platform == platform
        && release.file_name == file_name
        && release.download_url == format!("/api/v1/updates/download/{}", release.id)
        && release.file_size > 0
        && release.sha256.len() == 64
        && release.sha256.bytes().all(|c| c.is_ascii_hexdigit())
}

pub fn package_path(root: &Path, release: &ReleaseInfo) -> PathBuf {
    root.join(&release.version)
        .join(&release.id)
        .join(&release.file_name)
}

pub fn verify(path: &Path, release: &ReleaseInfo) -> io::Result<()> {
    let mut file = File::open(path)?;
    if file.metadata()?.len() != release.file_size {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "安装包大小不匹配",
        ));
    }
    let mut hash = Sha256::new();
    let size = io::copy(&mut file, &mut hash)?;
    if size != release.file_size
        || !format!("{:x}", hash.finalize()).eq_ignore_ascii_case(&release.sha256)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "安装包 SHA-256 校验失败",
        ));
    }
    Ok(())
}

pub fn same_package(cache: &CachedRelease, server: &str, release: &ReleaseInfo) -> bool {
    cache.server_url == server
        && cache.release.id == release.id
        && cache.release.version == release.version
        && cache.release.file_size == release.file_size
        && cache.release.sha256 == release.sha256
}

pub fn read(root: &Path) -> Option<CachedRelease> {
    let data = fs::read(root.join("ready.json")).ok()?;
    serde_json::from_slice(&data).ok()
}

fn write_manifest(root: &Path, cache: &CachedRelease) -> io::Result<()> {
    let mut manifest = tempfile::NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut manifest, cache)?;
    manifest.flush()?;
    manifest.as_file().sync_all()?;
    manifest.persist(root.join("ready.json"))?;
    Ok(())
}

pub fn promote(root: &Path, part: TempPath, cache: &CachedRelease) -> io::Result<()> {
    let path = package_path(root, &cache.release);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    part.persist(&path)?;
    write_manifest(root, cache)?;
    prune(root, Some(cache));
    Ok(())
}

pub fn refresh_metadata(root: &Path, cache: &CachedRelease) -> io::Result<()> {
    write_manifest(root, cache)
}

pub fn restore(root: &Path, server: &str, current: &str) -> Option<CachedRelease> {
    let cache = read(root).filter(|entry| {
        entry.server_url == server
            && validate_release(&entry.release, current)
            && verify(&package_path(root, &entry.release), &entry.release).is_ok()
    });
    prune(root, cache.as_ref());
    cache
}

/// 更新目录独立于其它应用数据。仅保留就绪包及其元数据。
pub fn prune(root: &Path, keep: Option<&CachedRelease>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(keep) = keep {
            if name == "ready.json" {
                continue;
            }
            if name == keep.release.version.as_str() {
                if let Ok(versions) = fs::read_dir(entry.path()) {
                    for version in versions.flatten() {
                        if version.file_name() != keep.release.id.as_str() {
                            remove(&version);
                        }
                    }
                }
                continue;
            }
        }
        remove(&entry);
    }
}

fn remove(entry: &fs::DirEntry) {
    let result = if entry.file_type().is_ok_and(|ty| ty.is_dir()) {
        fs::remove_dir_all(entry.path())
    } else {
        fs::remove_file(entry.path())
    };
    if let Err(err) = result {
        eprintln!("[updater] 清理缓存失败: {err}");
    }
}
