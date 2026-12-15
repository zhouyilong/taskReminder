//! 一对一语音通话的窗口与会话（v3.2.17）。
//!
//! 音频走 WebRTC，全部在通话窗口（`src/CallApp.vue`，标签 `call`）里完成；服务端只转发信令。
//! 这里负责开关窗口、把 `call_*` 事件交给窗口，以及保证窗口无论怎么关掉都会挂断。
//! 同一时间只有一通。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde::{Deserialize, Serialize};
use task_reminder_core::chat::{
    ChatCall, ChatCallSession, ChatCallSignalRequest, ChatEventPayload,
};
use tauri::webview::{PermissionKind, PermissionResponse};
use tauri::{AppHandle, Emitter, Manager, UserAttentionType, WebviewUrl, WebviewWindowBuilder};

use crate::attention;
use crate::errors::AppError;
use crate::state::AppState;

pub const CALL_LABEL: &str = "call";
/// 转给通话窗口的事件（载荷即 `ChatEventPayload` 中的 `call_*`）。
pub const CALL_EVENT: &str = "call-event";
const WIDTH: f64 = 320.0;
const HEIGHT: f64 = 420.0;
const MARGIN: f64 = 16.0;

/// 通话目前只在 Windows 上提供：WebView2 自带 WebRTC 与回声消除。
pub fn supported() -> bool {
    cfg!(target_os = "windows")
}

pub fn is_call_event(payload: &ChatEventPayload) -> bool {
    matches!(
        payload,
        ChatEventPayload::CallIncoming { .. }
            | ChatEventPayload::CallAccepted { .. }
            | ChatEventPayload::CallSignal { .. }
            | ChatEventPayload::CallEnded { .. }
    )
}

/// 对方的名称与头像。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallPeer {
    pub name: String,
    pub avatar: Option<String>,
}

/// 注入通话窗口的初始内容。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CallInfo<'a> {
    incoming: bool,
    peer: &'a CallPeer,
    /// 来电时的通话；去电要等窗口取得麦克风后才呼叫。
    call: Option<&'a ChatCall>,
    /// 来电是否响铃（免打扰、勿扰时段或关闭提示音时只显示窗口）。
    ring: bool,
}

struct Session {
    id: u64,
    incoming: bool,
    conversation_id: String,
    call_id: Option<String>,
    /// 来电已在本机按下接听。
    accepted: bool,
    /// 服务端已经结束，关闭窗口时不必再挂断。
    ended: bool,
    /// 窗口就绪前收到的事件。
    backlog: Option<Vec<ChatEventPayload>>,
}

/// 收到事件后的处理。
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Ignore,
    Forward,
    /// 已在其他设备上接听：关掉本机的来电窗口。
    Dismiss,
}

impl Session {
    fn new(id: u64, incoming: bool, conversation_id: String, call_id: Option<String>) -> Self {
        Self {
            id,
            incoming,
            conversation_id,
            call_id,
            accepted: false,
            ended: false,
            backlog: Some(Vec::new()),
        }
    }

    /// 呼叫请求返回后记下编号；请求期间已经取消时返回 `false`，须补一次挂断。
    fn dialed(&mut self, id: u64, call_id: &str) -> bool {
        if self.id != id || self.ended {
            return false;
        }
        self.call_id = Some(call_id.to_string());
        true
    }

    fn route(&mut self, payload: &ChatEventPayload) -> Route {
        let call_id = match payload {
            ChatEventPayload::CallAccepted { call_id }
            | ChatEventPayload::CallSignal { call_id, .. }
            | ChatEventPayload::CallEnded { call_id, .. } => call_id,
            _ => return Route::Ignore,
        };
        // 去电的请求还没返回时不知道编号，先交给窗口，由页面按编号过滤。
        if self.call_id.as_ref().is_some_and(|id| id != call_id) {
            return Route::Ignore;
        }
        match payload {
            ChatEventPayload::CallAccepted { .. } if self.incoming => {
                if self.accepted {
                    Route::Ignore
                } else {
                    self.ended = true;
                    Route::Dismiss
                }
            }
            ChatEventPayload::CallEnded { .. } => {
                if self.call_id.is_some() {
                    self.ended = true;
                }
                Route::Forward
            }
            _ => Route::Forward,
        }
    }
}

#[derive(Clone)]
pub struct CallService {
    app: AppHandle,
    session: Arc<Mutex<Option<Session>>>,
    next_id: Arc<AtomicU64>,
    /// 最近一次在本机关掉的通话：拒绝请求还没送达时，补查来电不再弹出同一通。
    last_closed: Arc<Mutex<Option<String>>>,
}

impl CallService {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            session: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
            last_closed: Arc::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 呼叫对方：打开通话窗口，由它取得麦克风后再发起。须在后台线程调用。
    pub fn start(&self, conversation_id: String, peer: CallPeer) -> Result<(), AppError> {
        if !supported() {
            return Err(AppError::Invalid("当前系统不支持语音通话".to_string()));
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        if !self.claim(Session::new(id, false, conversation_id, None)) {
            if let Some(window) = self.app.get_webview_window(CALL_LABEL) {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
            return Err(AppError::Invalid("正在通话中".to_string()));
        }
        self.open(
            id,
            &CallInfo {
                incoming: false,
                peer: &peer,
                call: None,
                ring: false,
            },
        )
    }

    /// 登记新的一通；还有没结束的通话时返回 `false`。
    fn claim(&self, next: Session) -> bool {
        let previous = {
            let mut session = self.lock();
            if session.as_ref().is_some_and(|s| !s.ended) {
                return false;
            }
            session.replace(next)
        };
        // 上一通已结束、窗口还停留在“通话已结束”：先关掉，标签才能复用。
        if previous.is_some() {
            self.destroy_window();
        }
        true
    }

    fn destroy_window(&self) {
        if let Some(window) = self.app.get_webview_window(CALL_LABEL) {
            let _ = window.destroy();
        }
    }

    fn open(&self, id: u64, info: &CallInfo<'_>) -> Result<(), AppError> {
        let opened = self.build_window(info);
        if opened.is_err() {
            let mut session = self.lock();
            if session.as_ref().is_some_and(|s| s.id == id) {
                *session = None;
            }
        }
        opened
    }

    fn build_window(&self, info: &CallInfo<'_>) -> Result<(), AppError> {
        let system = |e: tauri::Error| AppError::System(e.to_string());
        // 上一个同名窗口的销毁要等主线程处理完。
        for _ in 0..20 {
            if self.app.get_webview_window(CALL_LABEL).is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let json = serde_json::to_string(info).map_err(|e| AppError::System(e.to_string()))?;
        let window =
            WebviewWindowBuilder::new(&self.app, CALL_LABEL, WebviewUrl::App("call.html".into()))
                .title(format!("与 {} 的语音通话", info.peer.name))
                .inner_size(WIDTH, HEIGHT)
                .resizable(false)
                .maximizable(false)
                .decorations(false)
                .always_on_top(true)
                .visible(false)
                // 来电不抢走正在输入的焦点。
                .focused(!info.incoming)
                .initialization_script(format!("window.__CALL__ = {json};"))
                // 页面只加载应用自带的内容，直接放行麦克风，不再弹 WebView 的询问。
                .on_permission_request(|_, kind| match kind {
                    PermissionKind::Microphone => PermissionResponse::Allow,
                    _ => PermissionResponse::Default,
                })
                .build()
                .map_err(system)?;
        crate::windows::set_taskbar_icon(&window);
        if info.incoming {
            let setting = self
                .app
                .try_state::<AppState>()
                .and_then(|state| state.db.notification_prefs().ok())
                .map(|prefs| prefs.notification_screen)
                .unwrap_or_default();
            if let Some(screen) = attention::target_screen(&self.app, &setting) {
                let (x, y) = attention::popup_position(&screen, WIDTH, HEIGHT, MARGIN);
                let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
                let _ = window.set_size(tauri::LogicalSize::new(WIDTH, HEIGHT));
                let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
            }
        } else {
            let _ = window.center();
        }
        window.show().map_err(system)?;
        if info.incoming {
            let _ = window.request_user_attention(Some(UserAttentionType::Critical));
        } else {
            let _ = window.set_focus();
        }
        Ok(())
    }

    /// 处理服务端推送的通话事件。
    pub fn handle_event(&self, payload: ChatEventPayload) {
        if let ChatEventPayload::CallIncoming { call, muted } = payload {
            self.incoming(*call, muted);
            return;
        }
        let route = {
            let mut guard = self.lock();
            let Some(session) = guard.as_mut() else {
                return;
            };
            let route = session.route(&payload);
            if route == Route::Forward {
                if let Some(backlog) = &mut session.backlog {
                    backlog.push(payload);
                    return;
                }
            }
            route
        };
        match route {
            Route::Ignore => {}
            Route::Forward => {
                let _ = self.app.emit_to(CALL_LABEL, CALL_EVENT, &payload);
            }
            Route::Dismiss => self.close(),
        }
    }

    fn incoming(&self, call: ChatCall, muted: bool) {
        let closed = self
            .last_closed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|id| id == &call.id);
        if !supported() || closed {
            return;
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let session = Session::new(
            id,
            true,
            call.conversation_id.clone(),
            Some(call.id.clone()),
        );
        // 正在通话（或已经显示这通来电）时不再弹。
        if !self.claim(session) {
            return;
        }
        let ring = !muted
            && self.app.try_state::<AppState>().is_some_and(|state| {
                state
                    .sync
                    .chat_preferences()
                    .is_ok_and(|prefs| prefs.sound_enabled)
                    && state
                        .db
                        .load_settings()
                        .is_ok_and(|settings| !crate::quiet_hours::is_quiet_now(&settings))
            });
        let service = self.clone();
        // 创建窗口要等主线程，不占用读取事件流的任务。
        std::thread::spawn(move || {
            let peer = CallPeer {
                name: call.caller_name.clone(),
                avatar: call.caller_avatar.clone(),
            };
            let info = CallInfo {
                incoming: true,
                peer: &peer,
                call: Some(&call),
                ring,
            };
            if let Err(err) = service.open(id, &info) {
                eprintln!("[call] 打开来电窗口失败: {}", err);
            }
        });
    }

    /// 查一次是否有正在响铃的来电（连接恢复后、上一通结束后）。
    pub fn check_ringing(&self) {
        if !supported() || self.lock().as_ref().is_some_and(|s| !s.ended) {
            return;
        }
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            let Some(sync) = service.sync() else {
                return;
            };
            // 旧服务端没有这个接口，按没有来电处理。
            if let Ok(Some(call)) = sync.chat_ringing_call().await {
                service.incoming(call, false);
            }
        });
    }

    fn sync(&self) -> Option<crate::cloud::CloudSyncService> {
        self.app
            .try_state::<AppState>()
            .map(|state| state.sync.clone())
    }

    fn require_sync(&self) -> Result<crate::cloud::CloudSyncService, AppError> {
        self.sync()
            .ok_or_else(|| AppError::System("应用还没有准备好".to_string()))
    }

    /// 页面已经开始监听事件：取走之前积压的。
    pub fn ready(&self) -> Vec<ChatEventPayload> {
        self.lock()
            .as_mut()
            .and_then(|session| session.backlog.take())
            .unwrap_or_default()
    }

    fn call_id(&self) -> Result<String, AppError> {
        self.lock()
            .as_ref()
            .and_then(|session| session.call_id.clone())
            .ok_or_else(|| AppError::Invalid("通话已结束".to_string()))
    }

    /// 发起呼叫（页面取得麦克风后调用）。
    pub async fn dial(&self) -> Result<ChatCallSession, AppError> {
        let (id, conversation_id) = self
            .lock()
            .as_ref()
            .filter(|session| !session.incoming && session.call_id.is_none())
            .map(|session| (session.id, session.conversation_id.clone()))
            .ok_or_else(|| AppError::Invalid("通话已结束".to_string()))?;
        let sync = self.require_sync()?;
        let started = sync.chat_start_call(&conversation_id).await?;
        let kept = self
            .lock()
            .as_mut()
            .is_some_and(|session| session.dialed(id, &started.call.id));
        // 请求期间已经取消或关掉窗口：补一次挂断，别让对方继续响铃。
        if !kept {
            let _ = sync.chat_hang_up(&started.call.id).await;
            return Err(AppError::Invalid("通话已取消".to_string()));
        }
        Ok(started)
    }

    pub async fn accept(&self) -> Result<ChatCallSession, AppError> {
        let call_id = self.call_id()?;
        let mark = |accepted: bool| {
            if let Some(session) = self.lock().as_mut() {
                session.accepted = accepted;
            }
        };
        // 接听事件可能先于请求结果到达，提前标记。
        mark(true);
        let result = self.require_sync()?.chat_accept_call(&call_id).await;
        if result.is_err() {
            mark(false);
        }
        result
    }

    pub async fn signal(&self, request: &ChatCallSignalRequest) -> Result<(), AppError> {
        let call_id = self.call_id()?;
        self.require_sync()?
            .chat_signal_call(&call_id, request)
            .await
    }

    /// 心跳；返回 `false` 表示服务端已结束这通电话。
    pub async fn ping(&self) -> Result<bool, AppError> {
        let call_id = self.call_id()?;
        let alive = self.require_sync()?.chat_ping_call(&call_id).await?;
        if !alive {
            if let Some(session) = self.lock().as_mut() {
                session.ended = true;
            }
        }
        Ok(alive)
    }

    /// 挂断、拒绝或取消，窗口留着显示结果。
    pub async fn hang_up(&self) -> Result<(), AppError> {
        let call_id = {
            let mut session = self.lock();
            let Some(session) = session.as_mut() else {
                return Ok(());
            };
            session.ended = true;
            session.call_id.clone()
        };
        match call_id {
            Some(call_id) => self.require_sync()?.chat_hang_up(&call_id).await,
            None => Ok(()),
        }
    }

    /// 结束会话并关掉窗口；还没挂断的在后台挂断。
    pub fn close(&self) {
        let session = self.lock().take();
        self.destroy_window();
        let Some(session) = session else {
            return;
        };
        *self.last_closed.lock().unwrap_or_else(|e| e.into_inner()) = session.call_id.clone();
        let service = self.clone();
        tauri::async_runtime::spawn(async move {
            if let (false, Some(call_id), Some(sync)) =
                (session.ended, session.call_id, service.sync())
            {
                if let Err(err) = sync.chat_hang_up(&call_id).await {
                    eprintln!("[call] 挂断失败: {}", err);
                }
            }
            // 通话期间可能有别的来电没有显示。
            service.check_ringing();
        });
    }

    /// 账号或运行模式变化：原账号的通话无法继续，直接关掉（服务端按心跳超时结束）。
    pub fn reset(&self) {
        if self.lock().take().is_some() {
            self.destroy_window();
        }
    }
}

/// 窗口被系统关闭（Alt+F4、任务栏“关闭窗口”）时按挂断处理。
pub fn handle_close_requested(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.call.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use task_reminder_core::chat::ChatCallResult;

    fn accepted(id: &str) -> ChatEventPayload {
        ChatEventPayload::CallAccepted {
            call_id: id.to_string(),
        }
    }

    fn ended(id: &str) -> ChatEventPayload {
        ChatEventPayload::CallEnded {
            call_id: id.to_string(),
            result: ChatCallResult::Completed,
            duration_seconds: 3,
        }
    }

    fn incoming() -> Session {
        Session::new(1, true, "c1".to_string(), Some("k1".to_string()))
    }

    #[test]
    fn answering_elsewhere_dismisses_the_local_window() {
        let mut session = incoming();
        assert_eq!(session.route(&accepted("k2")), Route::Ignore);
        assert_eq!(session.route(&accepted("k1")), Route::Dismiss);
        assert!(session.ended, "不能把其他设备上的通话挂断");

        let mut here = incoming();
        here.accepted = true;
        assert_eq!(here.route(&accepted("k1")), Route::Ignore);
        assert!(!here.ended);
    }

    #[test]
    fn the_caller_gets_accept_and_end_events() {
        let mut session = Session::new(1, false, "c1".to_string(), Some("k1".to_string()));
        assert_eq!(session.route(&accepted("k1")), Route::Forward);
        assert!(!session.ended);
        assert_eq!(session.route(&ended("k1")), Route::Forward);
        assert!(session.ended);
    }

    #[test]
    fn cancelling_while_dialing_is_not_lost() {
        let mut session = Session::new(1, false, "c1".to_string(), None);
        assert!(!session.dialed(2, "k1"), "窗口已换成另一通");
        session.ended = true;
        assert!(!session.dialed(1, "k1"));
        let mut session = Session::new(1, false, "c1".to_string(), None);
        assert!(session.dialed(1, "k1"));
        assert_eq!(session.call_id.as_deref(), Some("k1"));
    }

    #[test]
    fn only_call_events_are_taken_over() {
        assert!(is_call_event(&ended("k1")));
        assert!(!is_call_event(&ChatEventPayload::PinsChanged {
            conversation_id: "c1".to_string()
        }));
    }
}
