//! Mac 更新安装器。Windows 仍走 `installer.rs`，这里只在 Apple 芯片的 Mac 上编译。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::errors::AppError;

pub const SUPPORTED: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

const HELPER_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const BUNDLE_ID: &str = "ylfty.top";

/// 当前进程所在的 `.app`。开发模式直接运行二进制时返回 `None`。
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let macos = exe.parent()?;
    if macos.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let bundle = contents.parent()?;
    bundle
        .extension()
        .is_some_and(|ext| ext == "app")
        .then(|| bundle.to_path_buf())
}

/// 从磁盘映像、系统挪到的只读副本，或不在“应用程序”里时不能自动替换。
pub fn install_blocker(bundle: &Path) -> Option<&'static str> {
    let text = bundle.to_string_lossy();
    if text.contains("/AppTranslocation/") || text.starts_with("/Volumes/") {
        return Some("请先把应用拖到“应用程序”，再检查更新");
    }
    let parent = bundle.parent()?;
    let home_apps = dirs_next::home_dir().map(|home| home.join("Applications"));
    let installed = parent == Path::new("/Applications") || home_apps.as_deref() == Some(parent);
    if !installed {
        return Some("请先把应用拖到“应用程序”，再检查更新");
    }
    let probe = parent.join(".taskreminder-write-test");
    if std::fs::write(&probe, b"").is_err() {
        return Some("“应用程序”文件夹不能写入，无法自动更新");
    }
    let _ = std::fs::remove_file(probe);
    None
}

pub fn launch(package: &Path, log_dir: &Path) -> Result<(), AppError> {
    let bundle = bundle_path()
        .ok_or_else(|| AppError::Invalid("请先把应用拖到“应用程序”，再检查更新".into()))?;
    if let Some(reason) = install_blocker(&bundle) {
        return Err(AppError::Invalid(reason.into()));
    }
    let requirement = designated_requirement(&bundle)?;
    std::fs::create_dir_all(log_dir)?;
    let install_log = log_dir.join("update-install.log");
    let _ = std::fs::remove_file(&install_log);
    let started = log_dir.join("update-helper.started");
    let _ = std::fs::remove_file(&started);
    let script = log_dir.join("update-helper.sh");
    std::fs::write(&script, HELPER)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o700))?;
    }
    let mut child = Command::new("/bin/bash")
        .arg(&script)
        .env("TASKREMINDER_OLD_PID", std::process::id().to_string())
        .env("TASKREMINDER_UPDATE_PACKAGE", std::path::absolute(package)?)
        .env("TASKREMINDER_APP_PATH", &bundle)
        .env("TASKREMINDER_CODE_REQUIREMENT", requirement)
        .env("TASKREMINDER_UPDATE_LOG", &install_log)
        .env("TASKREMINDER_HELPER_STARTED", &started)
        .env("TASKREMINDER_BUNDLE_ID", BUNDLE_ID)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + HELPER_START_TIMEOUT;
    loop {
        if started.exists() {
            let _ = std::fs::remove_file(&started);
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            return Err(AppError::System(format!(
                "更新安装程序未能启动（{status}）"
            )));
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            return Err(AppError::System("更新安装程序启动超时".into()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// 新版本启动后删掉上次替换留下的备份。
pub fn cleanup_backup() {
    let Some(bundle) = bundle_path() else {
        return;
    };
    let backup = backup_path(&bundle);
    if backup.exists() {
        let _ = std::fs::remove_dir_all(backup);
    }
}

fn backup_path(bundle: &Path) -> PathBuf {
    let name = bundle
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("任务提醒.app");
    bundle.with_file_name(format!("{name}.update-backup"))
}

fn designated_requirement(bundle: &Path) -> Result<String, AppError> {
    let output = Command::new("/usr/bin/codesign")
        .args(["-d", "-r-", "--"])
        .arg(bundle)
        .output()
        .map_err(|err| AppError::System(format!("无法读取应用签名: {err}")))?;
    if !output.status.success() {
        return Err(AppError::Invalid("当前应用没有可用于校验更新的签名".into()));
    }
    parse_designated_requirement(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| AppError::Invalid("当前应用没有可用于校验更新的签名".into()))
}

fn parse_designated_requirement(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("designated => "))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

const HELPER: &str = r#"#!/bin/bash
set -u
log() { printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" >> "$TASKREMINDER_UPDATE_LOG"; }
: > "$TASKREMINDER_HELPER_STARTED"
log "等待旧进程 $TASKREMINDER_OLD_PID 退出"
for _ in $(seq 1 60); do
  if ! kill -0 "$TASKREMINDER_OLD_PID" 2>/dev/null; then
    break
  fi
  sleep 0.5
done
if kill -0 "$TASKREMINDER_OLD_PID" 2>/dev/null; then
  log "旧进程 30 秒内未退出，取消安装"
  exit 1
fi
app="$TASKREMINDER_APP_PATH"
parent="$(dirname "$app")"
work="$(mktemp -d "$parent/.taskreminder-update.XXXXXX")"
backup="${app}.update-backup"
reopen() { /usr/bin/open "$app" || true; }
fail() {
  log "$1"
  if [ -d "$backup" ] && [ ! -d "$app" ]; then
    mv "$backup" "$app" || true
  fi
  reopen
  rm -rf "$work"
  exit 1
}
log "解压更新包"
if ! /usr/bin/tar -xzf "$TASKREMINDER_UPDATE_PACKAGE" -C "$work"; then
  fail "更新包无法解压"
fi
new="$(find "$work" -maxdepth 1 -name '*.app' -print -quit)"
if [ -z "$new" ]; then
  fail "更新包里没有应用"
fi
if ! /usr/bin/codesign --verify --deep --strict -R="$TASKREMINDER_CODE_REQUIREMENT" "$new" >> "$TASKREMINDER_UPDATE_LOG" 2>&1; then
  fail "新版本的签名与当前应用不一致"
fi
bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$new/Contents/Info.plist" 2>/dev/null || true)"
if [ "$bundle_id" != "$TASKREMINDER_BUNDLE_ID" ]; then
  fail "新版本不是任务提醒"
fi
rm -rf "$backup"
if ! mv "$app" "$backup"; then
  fail "无法备份当前应用"
fi
if ! mv "$new" "$app"; then
  mv "$backup" "$app" || true
  fail "无法放入新版本"
fi
if ! /usr/bin/open "$app"; then
  rm -rf "$app"
  mv "$backup" "$app" || true
  fail "新版本未能打开，已恢复旧版本"
fi
log "已替换并重新打开"
rm -rf "$work"
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_disk_image_and_translocated_paths() {
        assert!(install_blocker(Path::new("/Volumes/任务提醒/任务提醒.app")).is_some());
        assert!(install_blocker(Path::new(
            "/private/var/folders/xx/AppTranslocation/ABC/d/任务提醒.app"
        ))
        .is_some());
        assert!(install_blocker(Path::new("/tmp/任务提醒.app")).is_some());
    }

    #[test]
    fn parses_designated_requirement_from_codesign_stdout() {
        let valid =
            "designated => identifier \"ylfty.top\" and certificate leaf = H\"0123456789abcdef\"\n";
        assert_eq!(
            parse_designated_requirement(valid).as_deref(),
            Some("identifier \"ylfty.top\" and certificate leaf = H\"0123456789abcdef\"")
        );

        let adhoc = "# designated => cdhash H\"6097fc7d13eea1a2fc5f350f9f033a2ca2e4843a\"\n";
        assert_eq!(parse_designated_requirement(adhoc), None);
        assert_eq!(parse_designated_requirement("designated =>   \n"), None);
        assert_eq!(parse_designated_requirement(""), None);
    }

    #[test]
    fn reads_designated_requirement_from_signed_macos_system_app() {
        let system_app = Path::new("/System/Applications/Calculator.app");
        if !system_app.exists() {
            return;
        }
        let requirement = designated_requirement(system_app).expect("应从 stdout 读取系统应用签名");
        assert!(requirement.contains("identifier"));
    }
}
