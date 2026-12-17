//! 聊天新消息提醒（v3.2.4）：复用提醒弹窗窗口显示合并后的“新消息”卡片，托盘图标闪动。
//!
//! - 按会话合并未查看的新消息（[`ChatDigest`]），弹窗只原位更新、不抢焦点；
//! - 用户关掉卡片后冷却 [`POPUP_COOLDOWN`]，期间只累计、闪动；
//! - 提示音全局 [`SOUND_THROTTLE`]、系统通知全局 [`NATIVE_THROTTLE`] 最多一次；
//! - 不播全屏效果、不写提醒记录、不参与“再次提醒”。

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use task_reminder_core::chat::{ChatAttachment, ChatConversationKind};

use crate::tray_flash::FlashSource;

/// 推送给提醒弹窗与主窗口的合并摘要。
pub const CHAT_DIGEST_EVENT: &str = "chat-digest";
/// 请主窗口切到聊天页并打开某个会话。
pub const CHAT_OPEN_EVENT: &str = "chat-open-conversation";
/// 打开会话并定位到某条消息（v3.2.18）。
pub const CHAT_LOCATE_EVENT: &str = "chat-locate-message";

/// 关掉“新消息”卡片后，这段时间内的新消息不再弹出。
pub const POPUP_COOLDOWN: Duration = Duration::from_secs(120);
/// 提示音全局最短间隔。
pub const SOUND_THROTTLE: Duration = Duration::from_secs(10);
/// 系统通知全局最短间隔。
pub const NATIVE_THROTTLE: Duration = Duration::from_secs(60);
/// 卡片里最多列出的会话数。
pub const DIGEST_VISIBLE_ITEMS: usize = 3;
/// 最后一条消息被撤回后卡片上显示的文字。
const RECALLED_PREVIEW: &str = "撤回了一条消息";

/// 设置为不显示消息内容时的摘要（v3.2.19）。
pub const HIDDEN_PREVIEW: &str = "发来新消息";

/// 一个会话里未查看的新消息。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDigestItem {
    pub conversation_id: String,
    /// 群名 / 频道名；私聊为对方昵称。
    pub name: String,
    pub kind: ChatConversationKind,
    pub count: u32,
    /// 最后一条的摘要（群聊带发送人）。
    pub preview: String,
    /// 最后一条消息的 ID。
    pub message_id: i64,
    /// v3.2.16：最后一条是图片时的附件，卡片据此显示缩略图。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<ChatAttachment>,
    /// v3.2.17：私聊发送人或群的头像，托盘闪动时显示；没有时画名称首字。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avatar: Option<String>,
}

/// 发给前端的摘要视图。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatDigestView {
    /// 最近有消息的在前，最多 [`DIGEST_VISIBLE_ITEMS`] 个。
    pub items: Vec<ChatDigestItem>,
    pub total_messages: u32,
    pub total_conversations: u32,
    /// 是否显示“新消息”卡片（关掉或打开后为 false，摘要可能仍在、托盘继续闪动）。
    pub popup: bool,
}

impl ChatDigestView {
    /// 卡片只有一个会话、最后一条又是图片时用加高的布局显示大一些的缩略图（v3.2.16）。
    pub fn wants_tall_card(&self) -> bool {
        matches!(self.items.as_slice(), [only] if only.image.is_some())
    }
}

/// 按会话合并的未查看新消息，最近的在前。
#[derive(Clone, Debug, Default)]
pub struct ChatDigest {
    items: Vec<ChatDigestItem>,
}

impl ChatDigest {
    /// 记一条新消息：同一会话累加条数并移到最前。
    pub fn add(&mut self, alert: &IncomingAlert<'_>) {
        let count = match self
            .items
            .iter()
            .position(|item| item.conversation_id == alert.conversation_id)
        {
            Some(index) => self.items.remove(index).count.saturating_add(1),
            None => 1,
        };
        self.items.insert(
            0,
            ChatDigestItem {
                conversation_id: alert.conversation_id.to_string(),
                name: alert.name.to_string(),
                kind: alert.kind,
                count,
                preview: alert.preview.to_string(),
                message_id: alert.message_id,
                image: alert.image.cloned(),
                avatar: alert.avatar.map(str::to_string),
            },
        );
    }

    /// 移除某个会话，返回是否有变化。
    pub fn remove(&mut self, conversation_id: &str) -> bool {
        let before = self.items.len();
        self.items
            .retain(|item| item.conversation_id != conversation_id);
        self.items.len() != before
    }

    /// 最后一条消息被撤回：不再显示它的内容与缩略图（v3.2.16），返回是否有变化。
    pub fn retract(&mut self, conversation_id: &str, message_id: i64) -> bool {
        let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.conversation_id == conversation_id && item.message_id == message_id)
        else {
            return false;
        };
        item.preview = RECALLED_PREVIEW.to_string();
        item.image = None;
        true
    }

    /// 消息被删除：最后一条在其中时去掉它的内容，没有其他未看消息时连同会话一起移除。返回是否有变化。
    pub fn forget(&mut self, conversation_id: &str, message_ids: &[i64]) -> bool {
        let Some(index) = self.items.iter().position(|item| {
            item.conversation_id == conversation_id && message_ids.contains(&item.message_id)
        }) else {
            return false;
        };
        let item = &mut self.items[index];
        if item.count <= 1 {
            self.items.remove(index);
            return true;
        }
        item.count -= 1;
        // 前一条的内容没有保留，只提示“发来新消息”；清掉 ID，重复的事件不会再减一次。
        item.message_id = 0;
        item.preview = HIDDEN_PREVIEW.to_string();
        item.image = None;
        true
    }

    /// 去掉全部会话的消息内容与缩略图，只保留“发来新消息”（v3.2.19），返回是否有变化。
    pub fn hide_content(&mut self) -> bool {
        let mut changed = false;
        for item in &mut self.items {
            changed |= item.image.take().is_some() || item.preview != HIDDEN_PREVIEW;
            item.preview = HIDDEN_PREVIEW.to_string();
        }
        changed
    }

    pub fn clear(&mut self) -> bool {
        let changed = !self.items.is_empty();
        self.items.clear();
        changed
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn latest_conversation(&self) -> Option<String> {
        self.items.first().map(|item| item.conversation_id.clone())
    }

    pub fn total_messages(&self) -> u32 {
        self.items
            .iter()
            .fold(0u32, |sum, item| sum.saturating_add(item.count))
    }

    pub fn view(&self, popup: bool) -> ChatDigestView {
        ChatDigestView {
            items: self
                .items
                .iter()
                .take(DIGEST_VISIBLE_ITEMS)
                .cloned()
                .collect(),
            total_messages: self.total_messages(),
            total_conversations: self.items.len() as u32,
            popup: popup && !self.items.is_empty(),
        }
    }

    /// 合并后的系统通知文字：只有一个会话时显示它的最后一条，否则汇总。
    pub fn native_text(&self) -> Option<(String, String)> {
        match self.items.as_slice() {
            [] => None,
            [only] => {
                let body = if only.count > 1 {
                    format!("[{} 条] {}", only.count, only.preview)
                } else {
                    only.preview.clone()
                };
                Some((only.name.clone(), body))
            }
            items => Some((
                "新消息".to_string(),
                format!(
                    "{} 个会话有 {} 条新消息",
                    items.len(),
                    self.total_messages()
                ),
            )),
        }
    }
}

/// 一条需要提醒的新消息带来的动作。
#[derive(Debug, Default, PartialEq, Eq)]
pub struct AlertPlan {
    /// 记入摘要并闪动托盘。
    pub record: bool,
    /// 显示“新消息”卡片（窗口没在显示时弹出）。
    pub show_popup: bool,
    pub sound: bool,
    pub native: bool,
}

/// 决定动作所需的状态（纯数据，便于测试）。卡片、冷却与节流字段由 [`ChatAlertCenter::record`] 填写。
#[derive(Debug, Clone, Copy)]
pub struct PlanInput {
    /// 主窗口在前台：用户正在用应用，只响提示音，不弹卡片、不闪动。
    pub window_focused: bool,
    /// 聊天页“新消息弹窗提醒”开关。
    pub popup_enabled: bool,
    pub sound_enabled: bool,
    /// 提醒设置中的“同时发送系统通知”。
    pub native_enabled: bool,
    pub popup_visible: bool,
    pub in_cooldown: bool,
    pub since_sound: Option<Duration>,
    pub since_native: Option<Duration>,
}

pub fn plan_alert(input: PlanInput) -> AlertPlan {
    let sound = input.sound_enabled && input.since_sound.is_none_or(|d| d >= SOUND_THROTTLE);
    if input.window_focused {
        return AlertPlan {
            sound,
            ..AlertPlan::default()
        };
    }
    AlertPlan {
        record: true,
        show_popup: input.popup_enabled && (input.popup_visible || !input.in_cooldown),
        sound,
        native: input.native_enabled
            && input.popup_enabled
            && input.since_native.is_none_or(|d| d >= NATIVE_THROTTLE),
    }
}

#[derive(Default)]
struct Inner {
    digest: ChatDigest,
    popup: bool,
    cooldown_until: Option<Instant>,
    last_sound: Option<Instant>,
    last_native: Option<Instant>,
}

/// 聊天新消息提醒中心：摘要、卡片显示状态、节流与托盘闪动。
#[derive(Clone, Default)]
pub struct ChatAlertCenter {
    inner: Arc<Mutex<Inner>>,
}

/// 一条新消息的展示信息。
pub struct IncomingAlert<'a> {
    pub conversation_id: &'a str,
    pub name: &'a str,
    pub kind: ChatConversationKind,
    pub preview: &'a str,
    pub message_id: i64,
    pub image: Option<&'a ChatAttachment>,
    pub avatar: Option<&'a str>,
}

impl ChatAlertCenter {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 记下一条新消息并返回要执行的动作；系统通知的文字一并返回。
    /// `prefs` 只需填开关与窗口焦点，卡片状态、冷却与节流由这里补上。
    pub fn record(
        &self,
        alert: &IncomingAlert<'_>,
        prefs: PlanInput,
    ) -> (AlertPlan, Option<(String, String)>) {
        let mut inner = self.lock();
        let now = Instant::now();
        let plan = plan_alert(PlanInput {
            popup_visible: inner.popup && !inner.digest.is_empty(),
            in_cooldown: inner.cooldown_until.is_some_and(|until| now < until),
            since_sound: inner.last_sound.map(|at| now.duration_since(at)),
            since_native: inner.last_native.map(|at| now.duration_since(at)),
            ..prefs
        });
        if plan.sound {
            inner.last_sound = Some(now);
        }
        if !plan.record {
            return (plan, None);
        }
        inner.digest.add(alert);
        if plan.show_popup {
            inner.popup = true;
        }
        let native = if plan.native {
            inner.last_native = Some(now);
            inner.digest.native_text()
        } else {
            None
        };
        (plan, native)
    }

    pub fn view(&self) -> ChatDigestView {
        let inner = self.lock();
        inner.digest.view(inner.popup)
    }

    /// 卡片是否在显示（提醒队列清空时据此决定是否隐藏弹窗）。
    pub fn popup_active(&self) -> bool {
        let inner = self.lock();
        inner.popup && !inner.digest.is_empty()
    }

    pub fn total_unseen(&self) -> u32 {
        self.lock().digest.total_messages()
    }

    /// 托盘要闪动的头像：最近一条新消息的发送人或群（v3.2.17）。
    pub fn flash_source(&self) -> Option<FlashSource> {
        self.lock()
            .digest
            .items
            .first()
            .map(|item| FlashSource::Chat {
                letter: match item.kind {
                    ChatConversationKind::Channel => "#".to_string(),
                    _ => item
                        .name
                        .trim()
                        .chars()
                        .next()
                        .map_or_else(|| "?".to_string(), |c| c.to_uppercase().to_string()),
                },
                avatar: item.avatar.clone(),
            })
    }

    /// 补上会话头像（收到消息时还不知道），返回该会话是否仍有未查看的消息。
    pub fn set_avatar(&self, conversation_id: &str, avatar: Option<String>) -> bool {
        let mut inner = self.lock();
        let Some(item) = inner
            .digest
            .items
            .iter_mut()
            .find(|item| item.conversation_id == conversation_id)
        else {
            return false;
        };
        item.avatar = avatar;
        true
    }

    pub fn latest_conversation(&self) -> Option<String> {
        self.lock().digest.latest_conversation()
    }

    /// 某个会话已经看过（打开了它、上报了已读，或在其他设备上读过）。
    pub fn mark_seen(&self, conversation_id: &str) -> bool {
        let mut inner = self.lock();
        let changed = inner.digest.remove(conversation_id);
        if inner.digest.is_empty() {
            inner.popup = false;
        }
        changed
    }

    /// 消息被撤回，返回是否有变化（v3.2.16）。
    pub fn retract(&self, conversation_id: &str, message_id: i64) -> bool {
        self.lock().digest.retract(conversation_id, message_id)
    }

    /// 消息被删除，返回是否有变化。
    pub fn forget(&self, conversation_id: &str, message_ids: &[i64]) -> bool {
        let mut inner = self.lock();
        let changed = inner.digest.forget(conversation_id, message_ids);
        if inner.digest.is_empty() {
            inner.popup = false;
        }
        changed
    }

    /// 用户关掉了“显示消息内容”，返回是否有变化（v3.2.19）。
    pub fn hide_content(&self) -> bool {
        self.lock().digest.hide_content()
    }

    /// 全部看过 / 打开了聊天：清空摘要并收起卡片。
    pub fn clear(&self) {
        let mut inner = self.lock();
        inner.digest.clear();
        inner.popup = false;
    }

    /// 用户点“忽略”：清空并进入冷却期。
    pub fn dismiss(&self) {
        let mut inner = self.lock();
        inner.digest.clear();
        inner.popup = false;
        inner.cooldown_until = Some(Instant::now() + POPUP_COOLDOWN);
    }

    /// 账号或运行模式变化：全部丢弃。
    pub fn reset(&self) {
        *self.lock() = Inner::default();
    }

    /// 把最新摘要推给提醒弹窗与主窗口；没有提醒也没有卡片时隐藏弹窗。
    pub fn publish(&self, app: &AppHandle) {
        let view = self.view();
        let _ = app.emit(CHAT_DIGEST_EVENT, &view);
        if !view.popup {
            let reminders_pending = app
                .try_state::<crate::state::AppState>()
                .is_some_and(|state| !state.scheduler.queue().snapshot().is_empty());
            if !reminders_pending {
                if let Some(window) = app.get_webview_window("notification") {
                    window.hide().ok();
                }
            }
        }
        crate::scheduler::fit_popup(app);
        // 托盘刷新时按最新摘要开始或停止闪动（`tray_flash`）。
        crate::tray::request_refresh(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> PlanInput {
        PlanInput {
            window_focused: false,
            popup_enabled: true,
            sound_enabled: true,
            native_enabled: true,
            popup_visible: false,
            in_cooldown: false,
            since_sound: None,
            since_native: None,
        }
    }

    fn incoming<'a>(
        id: &'a str,
        name: &'a str,
        kind: ChatConversationKind,
        preview: &'a str,
    ) -> IncomingAlert<'a> {
        IncomingAlert {
            conversation_id: id,
            name,
            kind,
            preview,
            message_id: 1,
            image: None,
            avatar: None,
        }
    }

    #[test]
    fn deleted_messages_leave_no_content_in_the_digest() {
        let mut digest = ChatDigest::default();
        for (message_id, preview) in [(7, "第一条"), (8, "第二条")] {
            digest.add(&IncomingAlert {
                message_id,
                ..incoming("a", "张三", ChatConversationKind::Direct, preview)
            });
        }
        assert!(!digest.forget("b", &[8]), "其他会话不受影响");
        assert!(!digest.forget("a", &[7]), "卡片上没有显示这一条");
        assert!(digest.forget("a", &[8]));
        let view = digest.view(true);
        assert_eq!(
            (view.items[0].count, view.items[0].preview.as_str()),
            (1, HIDDEN_PREVIEW)
        );
        assert!(!digest.forget("a", &[8]), "重复的事件不再扣减");

        digest.add(&IncomingAlert {
            message_id: 9,
            ..incoming("b", "李四", ChatConversationKind::Direct, "只有一条")
        });
        assert!(digest.forget("b", &[9]));
        assert_eq!(digest.view(true).items.len(), 1);
    }

    #[test]
    fn digest_keeps_the_latest_image_until_text_or_recall() {
        let image = ChatAttachment {
            id: "f".to_string(),
            name: "截图.png".to_string(),
            size: 10,
            mime: "image/png".to_string(),
            sha256: "a".repeat(64),
            thumbnail_sha256: Some("b".repeat(64)),
            available: true,
        };
        let mut digest = ChatDigest::default();
        let picture = IncomingAlert {
            message_id: 7,
            image: Some(&image),
            ..incoming("a", "张三", ChatConversationKind::Direct, "[图片]")
        };
        digest.add(&picture);
        let view = digest.view(true);
        assert_eq!(view.items[0].image.as_ref(), Some(&image));
        assert!(view.wants_tall_card());

        assert!(!digest.retract("a", 6), "只处理最后一条");
        assert!(digest.retract("a", 7));
        let view = digest.view(true);
        assert_eq!(view.items[0].preview, RECALLED_PREVIEW);
        assert!(view.items[0].image.is_none() && !view.wants_tall_card());

        digest.add(&picture);
        digest.add(&incoming(
            "b",
            "项目组",
            ChatConversationKind::Group,
            "收到",
        ));
        assert!(!digest.view(true).wants_tall_card(), "多个会话用紧凑布局");
        digest.add(&incoming(
            "a",
            "张三",
            ChatConversationKind::Direct,
            "看到了吗",
        ));
        assert!(digest.view(true).items[0].image.is_none(), "只看最后一条");
    }

    #[test]
    fn hiding_content_drops_text_and_image_but_keeps_names_and_counts() {
        let mut digest = ChatDigest::default();
        digest.add(&incoming("a", "张三", ChatConversationKind::Direct, "在吗"));
        digest.add(&incoming("a", "张三", ChatConversationKind::Direct, "密码"));
        assert!(digest.hide_content());
        assert!(!digest.hide_content(), "已经隐藏时没有变化");
        let view = digest.view(true);
        assert_eq!(
            (
                view.items[0].name.as_str(),
                view.items[0].count,
                view.items[0].preview.as_str()
            ),
            ("张三", 2, HIDDEN_PREVIEW)
        );
        assert_eq!(
            digest.native_text().unwrap().1,
            format!("[2 条] {}", HIDDEN_PREVIEW)
        );
    }

    #[test]
    fn digest_merges_by_conversation_and_keeps_recent_first() {
        let mut digest = ChatDigest::default();
        digest.add(&incoming("a", "张三", ChatConversationKind::Direct, "在吗"));
        digest.add(&incoming(
            "b",
            "项目组",
            ChatConversationKind::Group,
            "李四：收到",
        ));
        digest.add(&incoming(
            "a",
            "张三",
            ChatConversationKind::Direct,
            "看下这个",
        ));
        let view = digest.view(true);
        assert_eq!(view.total_messages, 3);
        assert_eq!(view.total_conversations, 2);
        assert_eq!(view.items[0].conversation_id, "a");
        assert_eq!(view.items[0].count, 2);
        assert_eq!(view.items[0].preview, "看下这个");
        assert_eq!(
            digest.native_text().unwrap(),
            ("新消息".to_string(), "2 个会话有 3 条新消息".to_string())
        );
        assert!(digest.remove("b"));
        assert!(!digest.remove("b"));
        assert_eq!(
            digest.native_text().unwrap(),
            ("张三".to_string(), "[2 条] 看下这个".to_string())
        );
        assert!(digest.clear());
        assert!(!digest.view(true).popup, "没有内容时不显示卡片");
    }

    #[test]
    fn digest_view_lists_at_most_three_conversations() {
        let mut digest = ChatDigest::default();
        for id in ["a", "b", "c", "d"] {
            digest.add(&incoming(id, id, ChatConversationKind::Group, "hi"));
        }
        let view = digest.view(true);
        assert_eq!(view.items.len(), DIGEST_VISIBLE_ITEMS);
        assert_eq!(view.total_conversations, 4);
        assert_eq!(view.items[0].conversation_id, "d");
    }

    #[test]
    fn focused_window_only_chimes() {
        let plan = plan_alert(PlanInput {
            window_focused: true,
            ..input()
        });
        assert_eq!(
            plan,
            AlertPlan {
                sound: true,
                ..AlertPlan::default()
            }
        );
    }

    #[test]
    fn cooldown_blocks_new_popups_but_visible_card_keeps_updating() {
        let cooling = plan_alert(PlanInput {
            in_cooldown: true,
            ..input()
        });
        assert!(cooling.record && !cooling.show_popup);
        let visible = plan_alert(PlanInput {
            in_cooldown: true,
            popup_visible: true,
            ..input()
        });
        assert!(visible.show_popup);
        let disabled = plan_alert(PlanInput {
            popup_enabled: false,
            ..input()
        });
        assert!(disabled.record && !disabled.show_popup && !disabled.native);
    }

    #[test]
    fn sound_and_native_notifications_are_throttled_globally() {
        let throttled = plan_alert(PlanInput {
            since_sound: Some(Duration::from_secs(3)),
            since_native: Some(Duration::from_secs(30)),
            ..input()
        });
        assert!(!throttled.sound && !throttled.native);
        let later = plan_alert(PlanInput {
            since_sound: Some(SOUND_THROTTLE),
            since_native: Some(NATIVE_THROTTLE),
            ..input()
        });
        assert!(later.sound && later.native);
        let no_native = plan_alert(PlanInput {
            native_enabled: false,
            ..input()
        });
        assert!(!no_native.native);
    }

    #[test]
    fn center_tracks_popup_cooldown_and_seen_conversations() {
        let center = ChatAlertCenter::default();
        let alert = IncomingAlert {
            conversation_id: "a",
            name: "张三",
            kind: ChatConversationKind::Direct,
            preview: "在吗",
            message_id: 1,
            image: None,
            avatar: Some("a1"),
        };
        let (plan, native) = center.record(&alert, input());
        assert!(plan.show_popup && plan.sound);
        assert_eq!(native.unwrap().0, "张三");
        assert!(center.popup_active());
        assert_eq!(center.latest_conversation().as_deref(), Some("a"));
        assert_eq!(
            center.flash_source(),
            Some(FlashSource::Chat {
                letter: "张".to_string(),
                avatar: Some("a1".to_string())
            })
        );

        assert!(center.mark_seen("a"));
        assert!(!center.popup_active() && center.total_unseen() == 0);

        let (second, _) = center.record(&alert, input());
        assert!(!second.sound, "提示音 10 秒内只响一次");
        center.dismiss();
        let (plan, _) = center.record(&alert, input());
        assert!(plan.record && !plan.show_popup, "忽略后冷却期内不再弹出");
        assert!(center.total_unseen() > 0 && !center.popup_active());
        assert_eq!(center.total_unseen(), 1);
    }
}
