use std::fs::OpenOptions;
use std::path::Path;

use fs2::FileExt;

use crate::errors::AppError;

pub struct InstanceLock {
    _file: std::fs::File,
}

impl InstanceLock {
    pub fn try_lock(path: &Path) -> Result<Option<Self>, AppError> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            // 锁文件没有内容，只用来加独占锁；不截断，避免抢锁前改动另一实例的文件。
            .truncate(false)
            .open(path)?;
        match file.try_lock_exclusive() {
            Ok(_) => Ok(Some(Self { _file: file })),
            Err(_) => Ok(None),
        }
    }
}

/// 二次启动时唤起已运行的实例（v3.2.12）：已运行的实例在本机回环地址上监听，把端口和一次性口令写进
/// 数据目录里的文件；再次双击图标启动的进程拿不到锁时连过去发口令，已运行的实例随即显示主窗口。
/// 数据目录在用户自己的目录下，其他账号读不到口令。
pub mod activation {
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    const FILE_NAME: &str = ".taskreminder.activate";
    const CONNECT_TIMEOUT: Duration = Duration::from_millis(800);
    const READ_TIMEOUT: Duration = Duration::from_secs(2);

    fn file_path(data_dir: &Path) -> PathBuf {
        data_dir.join(FILE_NAME)
    }

    /// 解析口令文件：`<端口> <口令>`。
    pub fn parse(content: &str) -> Option<(u16, String)> {
        let mut parts = content.split_whitespace();
        let port = parts.next()?.parse().ok().filter(|p| *p > 0)?;
        let token = parts.next()?.to_string();
        (token.len() >= 16 && parts.next().is_none()).then_some((port, token))
    }

    /// 开始监听；收到正确口令时调用 `on_activate`。失败只记日志，不影响启动。
    pub fn listen(data_dir: &Path, on_activate: impl Fn() + Send + 'static) {
        let listener = match TcpListener::bind((Ipv4Addr::LOCALHOST, 0)) {
            Ok(listener) => listener,
            Err(err) => {
                eprintln!("[instance] 监听唤起请求失败: {}", err);
                return;
            }
        };
        let Ok(port) = listener.local_addr().map(|addr| addr.port()) else {
            return;
        };
        let token = uuid::Uuid::new_v4().simple().to_string();
        if let Err(err) = std::fs::write(file_path(data_dir), format!("{port} {token}")) {
            eprintln!("[instance] 写入唤起口令失败: {}", err);
            return;
        }
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    continue;
                };
                let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
                let mut buf = [0u8; 64];
                let mut read = 0;
                while read < buf.len() {
                    match stream.read(&mut buf[read..]) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => read += n,
                    }
                }
                if std::str::from_utf8(&buf[..read]).map(str::trim) == Ok(token.as_str()) {
                    on_activate();
                }
            }
        });
    }

    /// 请求已运行的实例显示主窗口；成功发出返回 true。
    pub fn request(data_dir: &Path) -> bool {
        let Some((port, token)) = std::fs::read_to_string(file_path(data_dir))
            .ok()
            .and_then(|content| parse(&content))
        else {
            return false;
        };
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        match TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT) {
            Ok(mut stream) => stream.write_all(token.as_bytes()).is_ok(),
            Err(_) => false,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc;

        #[test]
        fn parse_requires_port_and_token() {
            assert_eq!(
                parse("4567 0123456789abcdef0123"),
                Some((4567, "0123456789abcdef0123".into()))
            );
            assert_eq!(parse(""), None);
            assert_eq!(parse("0 0123456789abcdef"), None);
            assert_eq!(parse("80 short"), None);
            assert_eq!(parse("80 0123456789abcdef extra"), None);
        }

        #[test]
        fn second_launch_activates_the_running_instance() {
            let dir = tempfile::tempdir().unwrap();
            assert!(!request(dir.path()));
            let (tx, rx) = mpsc::channel();
            listen(dir.path(), move || {
                let _ = tx.send(());
            });
            assert!(request(dir.path()));
            rx.recv_timeout(Duration::from_secs(5)).unwrap();
            // 口令不对时不唤起。
            let (port, _) =
                parse(&std::fs::read_to_string(file_path(dir.path())).unwrap()).unwrap();
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.write_all(b"wrong-token-0000000000").unwrap();
            drop(stream);
            assert!(rx.recv_timeout(Duration::from_millis(500)).is_err());
        }
    }
}
