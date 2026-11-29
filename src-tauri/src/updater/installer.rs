use std::path::Path;

use crate::errors::AppError;

pub const SUPPORTED: bool = cfg!(all(windows, target_arch = "x86_64"));

#[cfg(all(windows, target_arch = "x86_64"))]
pub fn launch(package: &Path) -> Result<(), AppError> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    // 路径经进程环境传递，脚本只读取参数，不解释路径内容。
    const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$old = Get-Process -Id ([int]$env:TASKREMINDER_OLD_PID) -ErrorAction SilentlyContinue
if ($null -ne $old -and -not $old.WaitForExit(15000)) { exit 1 }
$msi = $env:TASKREMINDER_UPDATE_PACKAGE
$exe = $env:TASKREMINDER_RESTART_EXE
Remove-Item Env:TASKREMINDER_OLD_PID, Env:TASKREMINDER_UPDATE_PACKAGE, Env:TASKREMINDER_RESTART_EXE
try {
    $msiexec = Join-Path $env:SystemRoot 'System32\msiexec.exe'
    $result = Start-Process -FilePath $msiexec -ArgumentList @('/i', ('"' + $msi + '"'), '/passive', '/norestart') -Wait -PassThru
    if ($result.ExitCode -ne 0 -and $result.ExitCode -ne 3010) { exit $result.ExitCode }
} finally {
    Start-Process -FilePath $exe -WorkingDirectory (Split-Path -LiteralPath $exe)
}
"#;

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .ok_or_else(|| AppError::System("无法定位 Windows 系统目录".into()))?;
    let powershell = system_root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let utf16: Vec<_> = SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let encoded = STANDARD.encode(utf16);
    Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-EncodedCommand", &encoded])
        .env("TASKREMINDER_OLD_PID", std::process::id().to_string())
        .env("TASKREMINDER_UPDATE_PACKAGE", std::path::absolute(package)?)
        .env("TASKREMINDER_RESTART_EXE", std::env::current_exe()?)
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
pub fn launch(_package: &Path) -> Result<(), AppError> {
    Err(AppError::Invalid("当前平台仅支持查看版本信息".into()))
}
