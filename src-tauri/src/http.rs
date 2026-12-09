//! HTTP 客户端的统一入口（云端同步 REST/SSE、聊天、更新下载、节假日数据下载）。
//!
//! reqwest 使用 rustls + ring，证书按系统信任库校验。
//!
//! 代理（v3.2.5 起可在设置中选择）：
//! - 不使用代理（默认）：一律直连。
//! - 跟随系统：构建客户端时先读环境变量 `ALL_PROXY` / `HTTPS_PROXY` / `HTTP_PROXY`（`NO_PROXY` 为例外），
//!   没有时读系统设置（Windows 注册表“手动设置代理”、macOS 网络偏好）。不支持 PAC 脚本与自动检测。
//!
//! 代理只在**构建客户端时**读取一次；云端服务的客户端经 [`SharedClient`] 在断线重连、改设置时重建。

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

use serde::Serialize;

fn ensure_rustls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// 网络代理模式（本机设置 `settings.network_proxy_mode`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyMode {
    System,
    None,
}

impl ProxyMode {
    /// 只认 `system`；空值与不认识的值都按默认的“不使用代理”。
    pub fn parse(value: &str) -> Self {
        match value.trim() {
            "system" => Self::System,
            _ => Self::None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::None => "none",
        }
    }
}

/// 0 = 跟随系统、1 = 不使用代理（默认，读取本机设置之前也按直连）。
static PROXY_MODE: AtomicU8 = AtomicU8::new(1);

/// 设置之后构建的客户端使用的代理模式（已构建的客户端不受影响，需要重建）。
pub fn set_proxy_mode(mode: ProxyMode) {
    PROXY_MODE.store(
        match mode {
            ProxyMode::System => 0,
            ProxyMode::None => 1,
        },
        Ordering::SeqCst,
    );
}

pub fn proxy_mode() -> ProxyMode {
    if PROXY_MODE.load(Ordering::SeqCst) == 0 {
        ProxyMode::System
    } else {
        ProxyMode::None
    }
}

/// 访问某个地址时实际使用的代理（不含账号密码）；直连时为 None。与 reqwest 的系统代理规则一致。
pub fn effective_proxy(url: &str) -> Option<String> {
    if proxy_mode() == ProxyMode::None {
        return None;
    }
    let uri = url.parse::<http::Uri>().ok()?;
    let matcher = hyper_util::client::proxy::matcher::Matcher::from_system();
    let intercept = matcher.intercept(&uri)?;
    let proxy = intercept.uri();
    let host = proxy.host()?;
    Some(match proxy.port_u16() {
        Some(port) => format!(
            "{}://{}:{}",
            proxy.scheme_str().unwrap_or("http"),
            host,
            port
        ),
        None => format!("{}://{}", proxy.scheme_str().unwrap_or("http"), host),
    })
}

/// 设置页显示的网络状态。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    /// `system` / `none`。
    pub proxy_mode: String,
    /// 访问云端服务时实际使用的代理，直连为空。
    pub effective_proxy: Option<String>,
    /// 用于判断的云端服务地址。
    pub server_url: String,
}

pub fn network_status(server_url: &str) -> NetworkStatus {
    NetworkStatus {
        proxy_mode: proxy_mode().as_str().to_string(),
        effective_proxy: effective_proxy(server_url),
        server_url: server_url.to_string(),
    }
}

/// 返回阻塞客户端的构建器。必须在 `spawn_blocking` 或普通线程中使用，不要放进 `async` 任务。
pub fn blocking_client_builder() -> reqwest::blocking::ClientBuilder {
    ensure_rustls_provider();
    let builder = reqwest::blocking::Client::builder();
    match proxy_mode() {
        ProxyMode::System => builder,
        ProxyMode::None => builder.no_proxy(),
    }
}

/// 返回异步客户端的构建器（用于云端 REST 与 SSE 长连接）。
pub fn async_client_builder() -> reqwest::ClientBuilder {
    ensure_rustls_provider();
    let builder = reqwest::Client::builder();
    match proxy_mode() {
        ProxyMode::System => builder,
        ProxyMode::None => builder.no_proxy(),
    }
}

type Build = dyn Fn() -> reqwest::Client + Send + Sync;

/// 可重建的异步客户端：克隆共享同一个实例，[`SharedClient::rebuild`] 后所有持有者都换成新客户端
/// （重新读取代理设置、丢弃连接池里可能已失效的连接）。正在进行的请求不受影响。
#[derive(Clone)]
pub struct SharedClient {
    current: Arc<RwLock<reqwest::Client>>,
    build: Arc<Build>,
}

impl SharedClient {
    pub fn new(build: impl Fn() -> reqwest::Client + Send + Sync + 'static) -> Self {
        let client = build();
        Self {
            current: Arc::new(RwLock::new(client)),
            build: Arc::new(build),
        }
    }

    pub fn get(&self) -> reqwest::Client {
        self.current
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn rebuild(&self) {
        let fresh = (self.build)();
        *self.current.write().unwrap_or_else(|e| e.into_inner()) = fresh;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_client_repeatedly() {
        blocking_client_builder().build().unwrap();
        async_client_builder().build().unwrap();
    }

    #[test]
    fn proxy_mode_parses_and_defaults_to_none() {
        assert_eq!(ProxyMode::parse("none"), ProxyMode::None);
        assert_eq!(ProxyMode::parse("system"), ProxyMode::System);
        assert_eq!(ProxyMode::parse(""), ProxyMode::None);
        assert_eq!(ProxyMode::parse("whatever"), ProxyMode::None);
        assert_eq!(ProxyMode::None.as_str(), "none");
    }

    #[test]
    fn shared_client_rebuild_swaps_the_instance() {
        use std::sync::atomic::AtomicUsize;
        let builds = Arc::new(AtomicUsize::new(0));
        let counter = builds.clone();
        let shared = SharedClient::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
            async_client_builder().build().unwrap()
        });
        let clone = shared.clone();
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        clone.rebuild();
        assert_eq!(builds.load(Ordering::SeqCst), 2);
        let _ = shared.get();
    }
}
