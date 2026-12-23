//! 下载进度与取消（v3.2.26）：保存聊天、收藏与微盘文件时逐块读取响应，按节奏报告已收字节，随时可以取消。
//!
//! 只负责把内容收进内存；目标文件与本机缓存都在收完并校验之后才写，取消不会留下半个文件。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Bytes;
use futures_util::{Stream, StreamExt};
use tokio_util::sync::CancellationToken;

/// 两次进度报告的最小间隔（开始与结束必报）。
const REPORT_INTERVAL: Duration = Duration::from_millis(100);

/// 进行中的下载：下载 ID → 取消令牌。
#[derive(Clone, Default)]
pub struct DownloadRegistry {
    running: Arc<Mutex<HashMap<String, CancellationToken>>>,
}

impl DownloadRegistry {
    /// 登记一个下载；返回值丢弃时自动移除登记（成功、失败、取消都一样）。
    pub fn begin(&self, id: &str, report: impl Fn(u64) + Send + Sync + 'static) -> DownloadHandle {
        let token = CancellationToken::new();
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_string(), token.clone());
        DownloadHandle {
            id: id.to_string(),
            token,
            report: Box::new(report),
            registry: self.clone(),
        }
    }

    /// 取消一个下载；已经结束或不存在时返回 false。
    pub fn cancel(&self, id: &str) -> bool {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        match running.get(id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }
}

pub struct DownloadHandle {
    id: String,
    token: CancellationToken,
    report: Box<dyn Fn(u64) + Send + Sync>,
    registry: DownloadRegistry,
}

impl Drop for DownloadHandle {
    fn drop(&mut self) {
        self.registry
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

impl DownloadHandle {
    /// 告诉界面下载开始了（已收 0 字节）。
    pub fn started(&self) {
        (self.report)(0);
    }

    /// 执行 `task`，期间被取消时返回 `None`。
    pub async fn guard<T>(&self, task: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = self.token.cancelled() => None,
            value = task => Some(value),
        }
    }

    /// 逐块收完整个响应；被取消时返回 `Ok(None)`。
    pub async fn collect<E>(
        &self,
        stream: impl Stream<Item = Result<Bytes, E>>,
    ) -> Result<Option<Vec<u8>>, E> {
        let mut stream = std::pin::pin!(stream);
        let mut bytes = Vec::new();
        let mut last_report = Instant::now();
        loop {
            let Some(next) = self.guard(stream.next()).await else {
                return Ok(None);
            };
            let Some(chunk) = next else { break };
            bytes.extend_from_slice(&chunk?);
            if last_report.elapsed() >= REPORT_INTERVAL {
                (self.report)(bytes.len() as u64);
                last_report = Instant::now();
            }
        }
        (self.report)(bytes.len() as u64);
        Ok(Some(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;

    type Reports = Arc<Mutex<Vec<u64>>>;

    fn handle(registry: &DownloadRegistry) -> (DownloadHandle, Reports) {
        let reports = Reports::default();
        let sink = reports.clone();
        let handle = registry.begin("d1", move |received| sink.lock().unwrap().push(received));
        (handle, reports)
    }

    fn chunk(size: usize) -> Result<Bytes, String> {
        Ok(Bytes::from(vec![7; size]))
    }

    #[tokio::test]
    async fn fast_download_reports_only_start_and_end() {
        let registry = DownloadRegistry::default();
        let (handle, reports) = handle(&registry);
        handle.started();
        let body = stream::iter((0..50).map(|_| chunk(10)));
        assert_eq!(handle.collect(body).await.unwrap().unwrap().len(), 500);
        let reports = reports.lock().unwrap();
        assert_eq!(reports.first(), Some(&0));
        assert_eq!(reports.last(), Some(&500));
        assert!(reports.len() <= 4, "节流后不应逐块报告：{reports:?}");
    }

    #[tokio::test]
    async fn slow_download_reports_received_bytes() {
        let registry = DownloadRegistry::default();
        let (handle, reports) = handle(&registry);
        let body = stream::iter(0..3).then(|_| async {
            tokio::time::sleep(REPORT_INTERVAL + Duration::from_millis(20)).await;
            chunk(10)
        });
        handle.collect(body).await.unwrap();
        assert_eq!(*reports.lock().unwrap(), vec![10, 20, 30, 30]);
    }

    #[tokio::test]
    async fn cancel_stops_a_stalled_download_and_unregisters() {
        let registry = DownloadRegistry::default();
        let (handle, _) = handle(&registry);
        let body = stream::iter([chunk(10)]).chain(stream::pending());
        let canceller = registry.clone();
        let cancel = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            assert!(canceller.cancel("d1"));
        };
        let (result, _) = tokio::join!(handle.collect(body), cancel);
        assert_eq!(result.unwrap(), None);
        drop(handle);
        assert!(!registry.cancel("d1"));
    }

    #[tokio::test]
    async fn network_error_is_passed_through() {
        let registry = DownloadRegistry::default();
        let (handle, _) = handle(&registry);
        let body = stream::iter([chunk(10), Err("断开".to_string())]);
        assert_eq!(handle.collect(body).await.unwrap_err(), "断开");
    }
}
