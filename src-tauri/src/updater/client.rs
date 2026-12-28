use std::{path::Path, time::Duration};

use futures_util::StreamExt;
use reqwest::{redirect, Client, Url};
use task_reminder_core::protocol::{LatestReleaseResponse, ReleaseInfo};
use tempfile::TempPath;
use tokio::{fs, io::AsyncWriteExt};
use tokio_util::sync::CancellationToken;

use crate::{errors::AppError, http};

pub fn client() -> Result<Client, reqwest::Error> {
    http::async_client_builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .redirect(redirect::Policy::none())
        .build()
}

pub fn require_update_server(server: &str) -> Result<(), AppError> {
    let url = Url::parse(server).map_err(|_| AppError::Invalid("更新服务地址无效".into()))?;
    if matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none()
    {
        Ok(())
    } else {
        Err(AppError::Invalid(
            "更新服务地址必须是不含账号、查询参数的 http:// 或 https:// 地址".into(),
        ))
    }
}

/// 公网 HTTP 无法防止安装包与校验值在传输中被一并篡改，界面据此提示风险。
pub fn is_secure_transport(server: &str) -> bool {
    Url::parse(server).is_ok_and(|url| {
        url.scheme() == "https"
            || (url.scheme() == "http"
                && url.host_str().is_some_and(|host| {
                    host == "localhost"
                        || host
                            .trim_matches(['[', ']'])
                            .parse::<std::net::IpAddr>()
                            .is_ok_and(|ip| ip.is_loopback())
                }))
    })
}

fn network_error(err: reqwest::Error) -> AppError {
    AppError::Sync(format!("更新服务请求失败: {}", err.without_url()))
}

async fn success(response: reqwest::Response) -> Result<reqwest::Response, AppError> {
    if !response.status().is_success() {
        return Err(AppError::Sync(format!(
            "更新服务返回 HTTP {}",
            response.status().as_u16()
        )));
    }
    Ok(response)
}

pub async fn latest(
    client: &Client,
    server: &str,
    version: &str,
) -> Result<LatestReleaseResponse, AppError> {
    let mut endpoint = Url::parse(&format!("{server}/api/v1/updates/latest"))
        .map_err(|_| AppError::Invalid("更新服务地址无效".into()))?;
    endpoint
        .query_pairs_mut()
        .append_pair("platform", super::cache::current_platform())
        .append_pair("current_version", version);
    let response = client
        .get(endpoint)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(network_error)?;
    // 旧服务端不认识 Mac 平台时返回 400。这不是网络故障，不要按断线反复重试。
    if response.status() == reqwest::StatusCode::BAD_REQUEST
        && super::cache::current_platform() != task_reminder_core::protocol::WINDOWS_X86_64
    {
        return Err(AppError::Invalid("服务端还不支持 Mac 更新".into()));
    }
    success(response).await?.json().await.map_err(network_error)
}

pub async fn download(
    client: &Client,
    server: &str,
    root: &Path,
    release: &ReleaseInfo,
    cancellation: &CancellationToken,
    mut progress: impl FnMut(u64),
) -> Result<Option<TempPath>, AppError> {
    require_update_server(server)?;
    let response = tokio::select! {
        biased;
        _ = cancellation.cancelled() => return Ok(None),
        result = client.get(format!("{server}{}", release.download_url)).send() => {
            success(result.map_err(network_error)?).await?
        }
    };
    if response.content_length() != Some(release.file_size)
        || response
            .headers()
            .get("x-content-sha256")
            .and_then(|v| v.to_str().ok())
            != Some(&release.sha256)
    {
        return Err(AppError::Invalid(
            "下载响应与更新包元数据不匹配，请重新检查".into(),
        ));
    }

    fs::create_dir_all(root).await?;
    let (file, part) = tempfile::NamedTempFile::with_suffix_in(".part", root)?.into_parts();
    let mut file = fs::File::from_std(file);
    let mut stream = response.bytes_stream();
    let mut bytes = 0;
    loop {
        let chunk = tokio::select! {
            biased;
            _ = cancellation.cancelled() => return Ok(None),
            chunk = stream.next() => chunk,
        };
        let Some(chunk) = chunk else { break };
        let chunk = chunk.map_err(network_error)?;
        bytes += chunk.len() as u64;
        if bytes > release.file_size {
            return Err(AppError::Invalid("下载内容超过声明的安装包大小".into()));
        }
        file.write_all(&chunk).await?;
        progress(bytes);
    }
    file.sync_all().await?;
    Ok((!cancellation.is_cancelled()).then_some(part))
}
