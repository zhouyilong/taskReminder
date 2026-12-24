//! 进程内 SSE 事件广播中心，按 `user_id` 严格隔离；订阅情况同时用于判定在线状态。

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use task_reminder_core::chat::ChatEventPayload;
use task_reminder_core::drive::DriveEventPayload;
use task_reminder_core::family::FamilyEventPayload;
use task_reminder_core::inventory::InventoryEventPayload;
use task_reminder_core::protocol::SyncEventPayload;
use task_reminder_core::reading::ReadingEventPayload;
use task_reminder_core::workbench::WorkbenchEventPayload;
use tokio::sync::broadcast;

const CHANNEL_CAPACITY: usize = 256;
/// 最后一条连接断开后，等这么久仍没有重连才认定离线，避免瞬断时在线状态闪烁。
pub const OFFLINE_DEBOUNCE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub enum ServerEvent {
    /// 业务数据增量同步通知（SSE event 名 `sync`）。
    Sync(SyncEventPayload),
    /// 在线聊天实时事件（SSE event 名 `chat`）。
    Chat(ChatEventPayload),
    /// 工作台目录有改动（SSE event 名 `workbench`，v3.2.8），发给全部在线账号。
    Workbench(WorkbenchEventPayload),
    /// 物品管理空间有改动（SSE event 名 `inventory`，v3.2.9），只发给该空间成员。
    Inventory(InventoryEventPayload),
    /// 阅读成长读者有改动（SSE event 名 `reading`，v3.2.14），只发给该读者的管理人。
    Reading(ReadingEventPayload),
    /// 微盘有改动（SSE event 名 `drive`，v3.2.18），只发给本人或该会话的成员。
    Drive(DriveEventPayload),
    /// 家庭日历有改动（SSE event 名 `family`，v3.2.27），只发给该家庭成员。
    Family(FamilyEventPayload),
}

type Channels = HashMap<String, broadcast::Sender<ServerEvent>>;

/// 账号的广播通道从首次订阅保留到确认离线；`receiver_count() > 0` 即在线。
#[derive(Clone, Default)]
pub struct EventHub {
    channels: Arc<RwLock<Channels>>,
}

/// 一条订阅。丢弃时释放连接，并在防抖期后按需广播离线。
pub struct Subscription {
    receiver: Option<broadcast::Receiver<ServerEvent>>,
    hub: EventHub,
    user_id: String,
    announce_presence: bool,
}

impl Subscription {
    pub async fn recv(&mut self) -> Result<ServerEvent, broadcast::error::RecvError> {
        match self.receiver.as_mut() {
            Some(receiver) => receiver.recv().await,
            None => Err(broadcast::error::RecvError::Closed),
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        // 先释放接收端，之后的订阅计数才准确。
        self.receiver = None;
        let hub = self.hub.clone();
        let user_id = std::mem::take(&mut self.user_id);
        let announce = self.announce_presence;
        // 运行时正在关闭时没有可用的 handle，直接清理即可。
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    tokio::time::sleep(OFFLINE_DEBOUNCE).await;
                    hub.confirm_offline(&user_id, announce);
                });
            }
            Err(_) => {
                hub.confirm_offline(&user_id, false);
            }
        }
    }
}

impl EventHub {
    pub fn new() -> Self {
        Self::default()
    }

    fn read(&self) -> RwLockReadGuard<'_, Channels> {
        self.channels.read().unwrap_or_else(|e| e.into_inner())
    }

    fn write(&self) -> RwLockWriteGuard<'_, Channels> {
        self.channels.write().unwrap_or_else(|e| e.into_inner())
    }

    /// 建立一条订阅。`announce_presence` 为真时向其他在线账号广播上线 / 离线。
    pub fn subscribe(&self, user_id: &str, announce_presence: bool) -> Subscription {
        let (receiver, came_online) = {
            let mut map = self.write();
            let came_online = !map.contains_key(user_id);
            let sender = map
                .entry(user_id.to_string())
                .or_insert_with(|| broadcast::channel(CHANNEL_CAPACITY).0);
            (sender.subscribe(), came_online)
        };
        if came_online && announce_presence {
            self.announce(user_id, true);
        }
        Subscription {
            receiver: Some(receiver),
            hub: self.clone(),
            user_id: user_id.to_string(),
            announce_presence,
        }
    }

    /// 账号已没有任何连接时移除通道并（按需）广播离线，返回是否已离线。
    fn confirm_offline(&self, user_id: &str, announce: bool) -> bool {
        {
            let mut map = self.write();
            match map.get(user_id) {
                Some(sender) if sender.receiver_count() == 0 => {
                    map.remove(user_id);
                }
                _ => return false,
            }
        }
        if announce {
            self.announce(user_id, false);
        }
        true
    }

    fn announce(&self, user_id: &str, online: bool) {
        let event = ServerEvent::Chat(ChatEventPayload::PresenceChanged {
            user_id: user_id.to_string(),
            online,
        });
        for (id, sender) in self.read().iter() {
            if id != user_id {
                let _ = sender.send(event.clone());
            }
        }
    }

    fn send(&self, user_id: &str, event: ServerEvent) {
        if let Some(sender) = self.read().get(user_id) {
            let _ = sender.send(event);
        }
    }

    pub fn publish(&self, user_id: &str, payload: SyncEventPayload) {
        self.send(user_id, ServerEvent::Sync(payload));
    }

    pub fn publish_chat(&self, user_id: &str, payload: ChatEventPayload) {
        self.send(user_id, ServerEvent::Chat(payload));
    }

    pub fn publish_chat_to_users(&self, user_ids: &[String], payload: ChatEventPayload) {
        let map = self.read();
        for user_id in user_ids {
            if let Some(sender) = map.get(user_id) {
                let _ = sender.send(ServerEvent::Chat(payload.clone()));
            }
        }
    }

    /// 发给指定账号（收纳空间成员）。
    pub fn publish_to_users(&self, user_ids: &[String], event: ServerEvent) {
        let map = self.read();
        for user_id in user_ids {
            if let Some(sender) = map.get(user_id) {
                let _ = sender.send(event.clone());
            }
        }
    }

    /// 发给全部在线账号（工作台目录改动）。
    pub fn publish_all(&self, event: ServerEvent) {
        for sender in self.read().values() {
            let _ = sender.send(event.clone());
        }
    }

    pub fn is_online(&self, user_id: &str) -> bool {
        self.read()
            .get(user_id)
            .is_some_and(|sender| sender.receiver_count() > 0)
    }

    pub fn online_user_ids(&self) -> HashSet<String> {
        self.read()
            .iter()
            .filter(|(_, sender)| sender.receiver_count() > 0)
            .map(|(id, _)| id.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sync_event(seq: i64) -> SyncEventPayload {
        SyncEventPayload {
            server_seq: seq,
            device_id: "d".to_string(),
        }
    }

    fn presence(event: ServerEvent) -> Option<(String, bool)> {
        match event {
            ServerEvent::Chat(ChatEventPayload::PresenceChanged { user_id, online }) => {
                Some((user_id, online))
            }
            _ => None,
        }
    }

    #[tokio::test]
    async fn events_are_isolated_per_user() {
        let hub = EventHub::new();
        let mut alice = hub.subscribe("alice", false);
        let mut bob = hub.subscribe("bob", false);
        hub.publish("alice", sync_event(1));
        hub.publish("bob", sync_event(2));
        assert!(matches!(
            alice.recv().await.unwrap(),
            ServerEvent::Sync(p) if p.server_seq == 1
        ));
        assert!(matches!(
            bob.recv().await.unwrap(),
            ServerEvent::Sync(p) if p.server_seq == 2
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn presence_is_debounced_across_quick_reconnects() {
        let hub = EventHub::new();
        let mut watcher = hub.subscribe("watcher", true);
        let first = hub.subscribe("alice", true);
        assert_eq!(
            presence(watcher.recv().await.unwrap()),
            Some(("alice".to_string(), true))
        );

        // 防抖期内重连：不广播离线，也不重复广播上线。
        drop(first);
        assert!(!hub.is_online("alice"));
        let second = hub.subscribe("alice", true);
        tokio::time::sleep(OFFLINE_DEBOUNCE * 2).await;
        assert!(hub.is_online("alice"));

        drop(second);
        tokio::time::sleep(OFFLINE_DEBOUNCE * 2).await;
        // 中间没有任何事件，下一条就是离线。
        assert_eq!(
            presence(watcher.recv().await.unwrap()),
            Some(("alice".to_string(), false))
        );
        assert!(!hub.online_user_ids().contains("alice"));
    }
}
