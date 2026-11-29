use std::path::Path;

use crate::errors::AppError;

pub const SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));

#[cfg(windows)]
const HELPER_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn launch(package: &Path, log_dir: &Path) -> Result<(), AppError> {
    use std::ffi::OsString;

    // 路径经进程环境传递，脚本只读取参数，不解释路径内容。
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$log = $env:TASKREMINDER_UPDATE_LOG
function Write-Log([string]$message) {
    Add-Content -LiteralPath $log -Value ('{0:yyyy-MM-dd HH:mm:ss} {1}' -f (Get-Date), $message) -Encoding UTF8 -ErrorAction SilentlyContinue
}
$oldPid = [int]$env:TASKREMINDER_OLD_PID
$msi = $env:TASKREMINDER_UPDATE_PACKAGE
$msiLog = $env:TASKREMINDER_MSI_LOG
$exe = $env:TASKREMINDER_RESTART_EXE
[IO.File]::WriteAllText($env:TASKREMINDER_HELPER_STARTED, '')
Remove-Item Env:TASKREMINDER_OLD_PID, Env:TASKREMINDER_UPDATE_PACKAGE, Env:TASKREMINDER_MSI_LOG, Env:TASKREMINDER_RESTART_EXE, Env:TASKREMINDER_HELPER_STARTED
Write-Log "等待旧进程 $oldPid 退出"
$old = Get-Process -Id $oldPid -ErrorAction SilentlyContinue
if ($null -ne $old -and -not $old.WaitForExit(30000)) {
    Write-Log '旧进程 30 秒内未退出，取消安装'
    exit 1
}
try {
    Write-Log "开始安装 $msi"
    $msiexec = Join-Path $env:SystemRoot 'System32\msiexec.exe'
    $arguments = @('/i', ('"' + $msi + '"'), '/passive', '/norestart', '/l*v', ('"' + $msiLog + '"'))
    $result = Start-Process -FilePath $msiexec -ArgumentList $arguments -Wait -PassThru
    Write-Log "msiexec 退出码 $($result.ExitCode)"
} catch {
    Write-Log "安装失败: $_"
} finally {
    Write-Log "重新启动 $exe"
    Start-Process -FilePath $exe -WorkingDirectory (Split-Path -LiteralPath $exe)
}
"#;

    std::fs::create_dir_all(log_dir)?;
    let install_log = log_dir.join("update-install.log");
    let _ = std::fs::remove_file(&install_log);
    let envs: [(&str, OsString); 5] = [
        (
            "TASKREMINDER_OLD_PID",
            std::process::id().to_string().into(),
        ),
        (
            "TASKREMINDER_UPDATE_PACKAGE",
            std::path::absolute(package)?.into(),
        ),
        (
            "TASKREMINDER_MSI_LOG",
            log_dir.join("update-msiexec.log").into(),
        ),
        ("TASKREMINDER_RESTART_EXE", std::env::current_exe()?.into()),
        ("TASKREMINDER_UPDATE_LOG", install_log.into()),
    ];
    spawn_helper(SCRIPT, &envs, &log_dir.join("update-helper.started"))
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn launch(_package: &Path, _log_dir: &Path) -> Result<(), AppError> {
    Err(AppError::Invalid("当前平台仅支持查看版本信息".into()))
}

/// 以隐藏控制台启动 PowerShell 辅助脚本，并等脚本写出启动标记后才返回，
/// 确认辅助进程确实在运行，调用方才能安全退出。
#[cfg(windows)]
fn spawn_helper(
    script: &str,
    envs: &[(&str, std::ffi::OsString)],
    started: &Path,
) -> Result<(), AppError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    // 不能加 DETACHED_PROCESS：powershell.exe 没有控制台时会直接以 0 退出而不执行脚本。
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| AppError::System("无法定位 Windows 系统目录".into()))?;
    let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let utf16: Vec<_> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = STANDARD.encode(utf16);
    let _ = std::fs::remove_file(started);
    let mut child = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
        .envs(envs.iter().map(|(key, value)| (key, value)))
        .env("TASKREMINDER_HELPER_STARTED", started)
        .creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let deadline = Instant::now() + HELPER_START_TIMEOUT;
    loop {
        if started.exists() {
            let _ = std::fs::remove_file(started);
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

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn helper_reports_started_only_after_script_runs() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("ran.txt");
        let script = r#"
[IO.File]::WriteAllText($env:TASKREMINDER_HELPER_STARTED, '')
[IO.File]::WriteAllText($env:TEST_MARKER, 'ok')
"#;
        let envs = [("TEST_MARKER", marker.clone().into_os_string())];
        spawn_helper(script, &envs, &dir.path().join("started")).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(marker.exists());
    }

    #[test]
    fn helper_exiting_before_start_marker_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let err = spawn_helper("exit 3", &[], &dir.path().join("started")).unwrap_err();
        assert!(err.to_string().contains("未能启动"), "{err}");
    }
}
