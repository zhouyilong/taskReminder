//! 截图（v3.2.16）：先截下每块屏幕的画面，再在每块屏幕上开一个置顶窗口显示这张静止画面，
//! 在上面框选与标注（`src/ScreenshotApp.vue`）。完成后复制到剪贴板，从聊天发起的同时放进输入框草稿。
//!
//! 滚动截图（v3.2.17）见 `scroll.rs`（过程）与 `stitch.rs`（拼接）。
//!
//! 画面只在内存里，截图结束立即丢弃；只有用户点“保存”才写文件。
//!
//! 某块屏幕截取、建窗口或页面出错时只放弃这一块，全部失败才结束并提示用户；
//! 每一步写一行到 `<数据目录>/logs/screenshot.log`（只记状态与错误，不含画面）。

mod capture;
mod scroll;
mod stitch;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::attention::PhysRect;
use crate::errors::AppError;
use crate::state::AppState;

use scroll::{ScrollCapture, MIN_REGION, PANEL_HEIGHT, PANEL_WIDTH};

/// 截图窗口标签前缀：`screenshot-<会话>-<屏幕序号>`。
pub const LABEL_PREFIX: &str = "screenshot-";
/// 完成后通知发起截图的聊天窗口来取图。
pub const FINISHED_EVENT: &str = "screenshot-finished";
/// 滚动截图时焦点在被截的窗口上，临时占用这个全局快捷键来取消。
const CANCEL_KEY: &str = "Escape";
/// 隐藏自己的窗口后等系统的淡出动画播完再截屏。
const HIDE_SETTLE: Duration = Duration::from_millis(260);
/// 截图页面这么久还没准备好就放弃那块屏幕，避免隐藏了的窗口回不来。
const READY_TIMEOUT: Duration = Duration::from_secs(10);
const LOG_FILE: &str = "screenshot.log";

pub fn supported() -> bool {
    cfg!(target_os = "windows")
}

/// 屏幕画面内的矩形（物理像素，相对这块屏幕左上角）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// 滚动截图面板的窗口标签。
fn panel_label(id: u64) -> String {
    format!("{LABEL_PREFIX}scroll-{id}")
}

/// 窗口在某块屏幕内的部分；完全不在这块屏幕上时为空。
fn clip_to(bounds: &PhysRect, rect: &PhysRect) -> Option<LocalRect> {
    let left = rect.x.max(bounds.x);
    let top = rect.y.max(bounds.y);
    let right = (rect.x + rect.width as i32).min(bounds.x + bounds.width as i32);
    let bottom = (rect.y + rect.height as i32).min(bounds.y + bounds.height as i32);
    (right > left && bottom > top).then(|| LocalRect {
        x: left - bounds.x,
        y: top - bounds.y,
        width: right - left,
        height: bottom - top,
    })
}

fn contains(bounds: &PhysRect, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && y >= f64::from(bounds.y)
        && x < f64::from(bounds.x) + f64::from(bounds.width)
        && y < f64::from(bounds.y) + f64::from(bounds.height)
}

/// 注入截图页面的内容；画面字节另由 `screenshot_frame` 取。
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShotInfo<'a> {
    index: usize,
    width: u32,
    height: u32,
    /// 从最上层到最下层。
    windows: &'a [LocalRect],
    /// 完成后是否放进聊天输入框（决定按钮提示文字）。
    insert: bool,
}

struct Shot {
    label: String,
    bounds: PhysRect,
    frame: capture::Frame,
    windows: Vec<LocalRect>,
}

struct Session {
    id: u64,
    /// 发起截图的聊天窗口；为空时（全局快捷键）只复制到剪贴板。
    target: Option<String>,
    /// 为截图而隐藏的窗口，结束时恢复。
    hidden: Option<String>,
    /// 还有效的屏幕：出错的会去掉。正在截屏、还没有画面时为空。
    shots: Vec<Arc<Shot>>,
    /// 鼠标所在屏幕的截图窗口，准备好后取得焦点。
    primary: Option<String>,
    /// 已经显示出来的截图窗口。
    ready: Vec<String>,
    started: Instant,
    /// 正在进行的滚动截图。
    scroll: Option<ScrollCapture>,
}

/// 放弃一块屏幕之后的情况。
#[derive(Debug, PartialEq, Eq)]
enum Dropped {
    /// 不是当前会话的屏幕，或已经放弃过。
    Unknown,
    /// 还有其他屏幕；带标签时由这个已显示的窗口接手焦点。
    Remaining(Option<String>),
    /// 没有可用的屏幕了。
    Last,
}

impl Session {
    fn has(&self, label: &str) -> bool {
        self.shots.iter().any(|shot| shot.label == label)
    }

    fn drop_shot(&mut self, label: &str) -> Dropped {
        if !self.has(label) {
            return Dropped::Unknown;
        }
        self.shots.retain(|shot| shot.label != label);
        self.ready.retain(|ready| ready != label);
        if self.shots.is_empty() {
            return Dropped::Last;
        }
        if self.primary.as_deref() != Some(label) {
            return Dropped::Remaining(None);
        }
        // 优先交给已经显示的；都还没显示时，由第一块在准备好时取得焦点。
        let shown = self.ready.first().cloned();
        self.primary = shown
            .clone()
            .or_else(|| self.shots.first().map(|shot| shot.label.clone()));
        Dropped::Remaining(shown)
    }
}

/// 已完成、等发起窗口取走的 PNG。
struct Finished {
    target: String,
    png: Vec<u8>,
}

/// 截图会话：同一时间只有一个。
#[derive(Clone)]
pub struct ScreenshotService {
    app: AppHandle,
    session: Arc<Mutex<Option<Session>>>,
    result: Arc<Mutex<Option<Finished>>>,
    next_id: Arc<AtomicU64>,
}

impl ScreenshotService {
    pub fn new(app: AppHandle) -> Self {
        Self {
            app,
            session: Arc::default(),
            result: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Option<Session>> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 开始截图。会等待隐藏动画、截屏与创建窗口，须在后台线程调用。
    /// 已经在截图时不重复开始。
    pub fn start(&self, target: Option<String>, hide_target: bool) -> Result<(), AppError> {
        if !supported() {
            return Err(AppError::Invalid("当前系统不支持截图".to_string()));
        }
        let hidden = target.clone().filter(|_| hide_target);
        let id = {
            let mut session = self.lock();
            if let Some(current) = session.as_ref() {
                let id = current.id;
                drop(session);
                self.log(&format!("#{id} 还在进行，忽略这次截图"));
                return Ok(());
            }
            let id = self.next_id.fetch_add(1, Ordering::SeqCst);
            *session = Some(Session {
                id,
                target: target.clone(),
                hidden: hidden.clone(),
                shots: Vec::new(),
                primary: None,
                ready: Vec::new(),
                started: Instant::now(),
                scroll: None,
            });
            id
        };
        self.log(&format!(
            "#{id} 开始：v{} WebView2 {} 来源={} 隐藏窗口={}",
            env!("CARGO_PKG_VERSION"),
            tauri::webview_version().unwrap_or_else(|e| format!("未知（{e}）")),
            target.as_deref().unwrap_or("快捷键"),
            hidden.is_some(),
        ));
        let opened = self.capture_and_open(id, target.is_some(), hidden.as_deref());
        if let Err(err) = &opened {
            self.close(&format!("失败：{err}"));
        }
        opened
    }

    fn log(&self, message: &str) {
        crate::diagnostics::append(&self.app, LOG_FILE, message);
    }

    /// 截图窗口页面写的诊断信息。
    pub fn log_page(&self, label: &str, message: &str) {
        // 页面内容不可信：限制长度、去掉换行。
        let message: String = message
            .chars()
            .filter(|c| !c.is_control())
            .take(500)
            .collect();
        self.log(&format!("{label} 页面：{message}"));
    }

    fn capture_and_open(
        &self,
        id: u64,
        insert: bool,
        hidden: Option<&str>,
    ) -> Result<(), AppError> {
        if let Some(window) = hidden.and_then(|label| self.app.get_webview_window(label)) {
            let _ = window.hide();
            std::thread::sleep(HIDE_SETTLE);
        }
        let monitors = self
            .app
            .available_monitors()
            .map_err(|e| AppError::System(e.to_string()))?;
        let windows = capture::visible_windows();
        let mut shots: Vec<Arc<Shot>> = Vec::new();
        let mut last_error = None;
        for (index, monitor) in monitors.iter().enumerate() {
            let (position, size) = (monitor.position(), monitor.size());
            let bounds = PhysRect::new(position.x, position.y, size.width, size.height);
            let label = format!("{}{}-{}", LABEL_PREFIX, id, index);
            let screen = format!(
                "{label} 屏幕 {},{} {}x{} 缩放 {}",
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                monitor.scale_factor()
            );
            // 远程控制软件的镜像显示器与真实屏幕完全重合，不重复开窗口。
            if shots.iter().any(|shot| shot.bounds == bounds) {
                self.log(&format!("{screen}：与其他屏幕重合，跳过"));
                continue;
            }
            let began = Instant::now();
            let frame = match capture::capture(bounds) {
                Ok(frame) => frame,
                Err(err) => {
                    self.log(&format!("{screen}：{err}"));
                    last_error = Some(err);
                    continue;
                }
            };
            self.log(&format!(
                "{screen}：已截取 {} ms{}",
                began.elapsed().as_millis(),
                if frame.is_black() {
                    "，画面全黑"
                } else {
                    ""
                }
            ));
            shots.push(Arc::new(Shot {
                label,
                bounds,
                frame,
                windows: windows
                    .iter()
                    .filter_map(|rect| clip_to(&bounds, rect))
                    .collect(),
            }));
        }
        let cursor = self.app.cursor_position().ok();
        let primary = cursor
            .and_then(|cursor| {
                shots
                    .iter()
                    .find(|shot| contains(&shot.bounds, cursor.x, cursor.y))
            })
            .or_else(|| shots.first())
            .map(|shot| shot.label.clone());
        let Some(primary) = primary else {
            return Err(last_error.unwrap_or_else(|| AppError::System("没有找到屏幕".to_string())));
        };
        {
            let mut session = self.lock();
            let Some(session) = session.as_mut().filter(|s| s.id == id) else {
                return Ok(());
            };
            session.shots = shots.clone();
            session.primary = Some(primary);
        }
        for (index, shot) in shots.iter().enumerate() {
            let began = Instant::now();
            let opened = self.open_window(index, shot, insert);
            // 创建窗口期间已经取消：关掉刚创建的这个，不再继续。
            if self.lock().as_ref().is_none_or(|s| s.id != id) {
                if let Some(window) = self.app.get_webview_window(&shot.label) {
                    let _ = window.destroy();
                }
                return Ok(());
            }
            let elapsed = began.elapsed().as_millis();
            let Err(err) = opened else {
                self.log(&format!("{} 已创建窗口 {elapsed} ms", shot.label));
                continue;
            };
            self.log(&format!("{} 创建窗口失败 {elapsed} ms：{err}", shot.label));
            // 这次失败由调用方提示，不经 `fail`，避免提示两次。
            if self.drop_shot(&shot.label) == Dropped::Last {
                return Err(err);
            }
        }
        self.watch_ready(id);
        Ok(())
    }

    fn open_window(&self, index: usize, shot: &Shot, insert: bool) -> Result<(), AppError> {
        let info = serde_json::to_string(&ShotInfo {
            index,
            width: shot.frame.width,
            height: shot.frame.height,
            windows: &shot.windows,
            insert,
        })
        .map_err(|e| AppError::System(e.to_string()))?;
        // 透明窗口：页面画出画面之前露出的是真实桌面，不会闪白。
        let window = tauri::WebviewWindowBuilder::new(
            &self.app,
            &shot.label,
            WebviewUrl::App("screenshot.html".into()),
        )
        .title("截图")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .visible(false)
        .initialization_script(format!("window.__SCREENSHOT__ = {info};"))
        .build()
        .map_err(|e| AppError::System(e.to_string()))?;
        // 与全屏提醒效果相同：先移到目标屏幕再设尺寸，跨缩放比例时系统会调整窗口大小。
        let position = PhysicalPosition::new(shot.bounds.x, shot.bounds.y);
        let _ = window.set_position(position);
        let _ = window.set_size(PhysicalSize::new(shot.bounds.width, shot.bounds.height));
        let _ = window.set_position(position);
        Ok(())
    }

    fn watch_ready(&self, id: u64) {
        let service = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(READY_TIMEOUT);
            let stuck: Vec<String> = service
                .lock()
                .as_ref()
                .filter(|s| s.id == id)
                .map(|s| {
                    s.shots
                        .iter()
                        .map(|shot| shot.label.clone())
                        .filter(|label| !s.ready.contains(label))
                        .collect()
                })
                .unwrap_or_default();
            for label in stuck {
                service.fail(&label, "截图页面没有响应");
            }
        });
    }

    /// 去掉一块出错的屏幕并关掉它的窗口，必要时把焦点交给另一块。
    fn drop_shot(&self, label: &str) -> Dropped {
        let dropped = self
            .lock()
            .as_mut()
            .map_or(Dropped::Unknown, |session| session.drop_shot(label));
        if let Dropped::Remaining(focus) = &dropped {
            if let Some(window) = self.app.get_webview_window(label) {
                let _ = window.destroy();
            }
            if let Some(window) = focus
                .as_deref()
                .and_then(|label| self.app.get_webview_window(label))
            {
                let _ = window.set_focus();
            }
        }
        dropped
    }

    /// 截图页面出错或没有响应：放弃这块屏幕；没有可用的屏幕（或出错的是滚动截图面板）时
    /// 结束截图并提示用户。
    pub fn fail(&self, label: &str, reason: &str) {
        self.log(&format!("{label} 失败：{reason}"));
        let panel = self
            .lock()
            .as_ref()
            .is_some_and(|s| s.scroll.is_some() && label == panel_label(s.id));
        if panel || self.drop_shot(label) == Dropped::Last {
            self.close("没有可用的截图窗口");
            self.notify_failure(reason);
        }
    }

    /// 用户主动发起的操作失败了，用系统对话框说明（此时不一定有能显示提示的窗口）。
    fn notify_failure(&self, reason: &str) {
        use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
        self.app
            .dialog()
            .message(format!(
                "{reason}\n\n详细记录在数据目录的 logs\\{LOG_FILE}，反馈问题时请附上。"
            ))
            .title("截图失败")
            .kind(MessageDialogKind::Warning)
            .show(|_| {});
    }

    fn shot(&self, label: &str) -> Option<Arc<Shot>> {
        self.lock()
            .as_ref()?
            .shots
            .iter()
            .find(|shot| shot.label == label)
            .cloned()
    }

    /// 某块屏幕的画面（RGBA）。
    pub fn frame(&self, label: &str) -> Result<Vec<u8>, AppError> {
        self.shot(label)
            .map(|shot| shot.frame.pixels.clone())
            .ok_or_else(|| AppError::Invalid("截图已结束".to_string()))
    }

    /// 截图页面画好了画面：显示窗口，鼠标所在的屏幕取得焦点。
    pub fn window_ready(&self, label: &str) {
        let (focus, elapsed) = {
            let mut session = self.lock();
            let Some(session) = session.as_mut().filter(|s| s.has(label)) else {
                return;
            };
            if !session.ready.iter().any(|ready| ready == label) {
                session.ready.push(label.to_string());
            }
            (
                session.primary.as_deref() == Some(label),
                session.started.elapsed().as_millis(),
            )
        };
        let Some(window) = self.app.get_webview_window(label) else {
            return;
        };
        let shown = window.show();
        if focus {
            let _ = window.set_focus();
        }
        self.log(&format!(
            "{label} 显示窗口：{} 距开始 {elapsed} ms visible={} pos={:?} size={:?} 焦点={focus}",
            shown.map_or_else(|e| format!("失败（{e}）"), |_| "成功".to_string()),
            window.is_visible().unwrap_or(false),
            window.outer_position().map(|p| (p.x, p.y)).ok(),
            window.outer_size().map(|s| (s.width, s.height)).ok(),
        ));
    }

    /// 结束截图：关掉截图窗口、丢弃画面、恢复隐藏的窗口，返回发起窗口的标签。`reason` 只写日志。
    pub fn close(&self, reason: &str) -> Option<String> {
        let session = self.lock().take()?;
        self.log(&format!(
            "#{} 结束：{reason}，历时 {} ms",
            session.id,
            session.started.elapsed().as_millis()
        ));
        if let Some(scroll) = &session.scroll {
            scroll.stop();
            let _ = self.app.global_shortcut().unregister(CANCEL_KEY);
        }
        for (label, window) in self.app.webview_windows() {
            if label.starts_with(LABEL_PREFIX) {
                let _ = window.destroy();
            }
        }
        for label in [session.hidden.as_ref(), session.target.as_ref()]
            .into_iter()
            .flatten()
        {
            if let Some(window) = self.app.get_webview_window(label) {
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
        session.target
    }

    /// 开始滚动截图：`rect` 是选区在这块屏幕画面内的位置。会创建窗口，须在后台线程调用；
    /// 调用前页面已经隐藏了静止画面，只留选区外的遮罩与边框。
    pub fn start_scroll(&self, label: &str, rect: LocalRect) -> Result<(), AppError> {
        if rect.width < MIN_REGION || rect.height < MIN_REGION {
            return Err(AppError::Invalid("选区太小，无法滚动截图".to_string()));
        }
        let shot = self
            .shot(label)
            .ok_or_else(|| AppError::Invalid("截图已结束".to_string()))?;
        let id = {
            let mut session = self.lock();
            let session = session
                .as_mut()
                .filter(|s| s.scroll.is_none())
                .ok_or_else(|| AppError::Invalid("截图已结束".to_string()))?;
            session.shots.retain(|shot| shot.label == label);
            session.id
        };
        // 其他屏幕的截图窗口不再需要；选区窗口改为鼠标穿透，滚轮直接作用到下面的窗口。
        for (other, window) in self.app.webview_windows() {
            if other.starts_with(LABEL_PREFIX) && other != label {
                let _ = window.destroy();
            }
        }
        if let Some(window) = self.app.get_webview_window(label) {
            let _ = window.set_ignore_cursor_events(true);
        }
        // 边框画在选区边缘，缩放比例不是整数时会渗进来一个像素：四周各收进 1 像素。
        let region = PhysRect::new(
            shot.bounds.x + rect.x + 1,
            shot.bounds.y + rect.y + 1,
            (rect.width - 2) as u32,
            (rect.height - 2) as u32,
        );
        scroll::input::activate_at(
            region.x + region.width as i32 / 2,
            region.y + region.height as i32 / 2,
        );
        // 等透明的选区窗口重画完，第一帧里不能有静止画面。
        std::thread::sleep(Duration::from_millis(120));
        let panel = panel_label(id);
        let capture = ScrollCapture::start(&self.app, region, panel.clone())?;
        {
            let mut session = self.lock();
            let Some(session) = session.as_mut().filter(|s| s.id == id) else {
                capture.stop();
                return Ok(());
            };
            session.scroll = Some(capture);
        }
        let service = self.clone();
        let registered = self
            .app
            .global_shortcut()
            .on_shortcut(CANCEL_KEY, move |_, _, event| {
                if event.state == ShortcutState::Pressed {
                    // 快捷键回调在主线程，关窗口放到后台。
                    let service = service.clone();
                    std::thread::spawn(move || service.close("滚动截图按 Esc 取消"));
                }
            });
        if let Err(err) = registered {
            // 被其他程序占用时仍可用面板上的“取消”。
            self.log(&format!("#{id} 注册 Esc 失败：{err}"));
        }
        let opened = self.open_panel(&panel, &shot, &region);
        if let Err(err) = &opened {
            self.close(&format!("打开滚动截图面板失败：{err}"));
        }
        opened
    }

    fn open_panel(&self, label: &str, shot: &Shot, region: &PhysRect) -> Result<(), AppError> {
        let system = |e: tauri::Error| AppError::System(e.to_string());
        let window = tauri::WebviewWindowBuilder::new(
            &self.app,
            label,
            WebviewUrl::App("screenshot.html".into()),
        )
        .title("滚动截图")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        // 点按钮不抢走被截窗口的焦点，也不会被截进画面。
        .focusable(false)
        .content_protected(true)
        .visible(false)
        .inner_size(PANEL_WIDTH, PANEL_HEIGHT)
        .initialization_script("window.__SCREENSHOT_SCROLL__ = true;")
        .build()
        .map_err(system)?;
        let scale = self
            .app
            .monitor_from_point(region.x.into(), region.y.into())
            .ok()
            .flatten()
            .map_or(1.0, |monitor| monitor.scale_factor());
        let size = (
            (PANEL_WIDTH * scale).round() as i32,
            (PANEL_HEIGHT * scale).round() as i32,
        );
        let (x, y) =
            scroll::panel_position(&shot.bounds, region, size, (12.0 * scale).round() as i32);
        let position = PhysicalPosition::new(x, y);
        let _ = window.set_position(position);
        let _ = window.set_size(PhysicalSize::new(size.0 as u32, size.1 as u32));
        let _ = window.set_position(position);
        window.show().map_err(system)
    }

    pub fn scroll(&self) -> Result<ScrollCapture, AppError> {
        self.lock()
            .as_ref()
            .and_then(|session| session.scroll.clone())
            .ok_or_else(|| AppError::Invalid("截图已结束".to_string()))
    }

    /// 完成滚动截图：之后与普通截图相同。
    pub fn finish_scroll(&self) -> Result<(), AppError> {
        let png = self.scroll()?.finish()?;
        self.finish(png)
    }

    /// 完成：把选区交给发起的聊天窗口，并复制到剪贴板。
    pub fn finish(&self, png: Vec<u8>) -> Result<(), AppError> {
        if self.lock().is_none() {
            return Err(AppError::Invalid("截图已结束".to_string()));
        }
        // 先关掉截图窗口再做耗时的解码与剪贴板写入。
        if let Some(target) = self.close("完成") {
            *self.result.lock().unwrap_or_else(|e| e.into_inner()) = Some(Finished {
                target: target.clone(),
                png: png.clone(),
            });
            let _ = self.app.emit_to(target.as_str(), FINISHED_EVENT, ());
        }
        crate::clipboard::copy_image(&png)
    }

    /// 取走完成的截图；只给发起截图的那个窗口，取一次即清除。
    pub fn take_result(&self, label: &str) -> Option<Vec<u8>> {
        let mut result = self.result.lock().unwrap_or_else(|e| e.into_inner());
        if result.as_ref().is_some_and(|done| done.target == label) {
            result.take().map(|done| done.png)
        } else {
            None
        }
    }
}

/// 全局快捷键“截图”：聊天窗口在最前面且打开了会话时放进它的输入框，否则只复制到剪贴板。
pub fn start_from_shortcut(app: &AppHandle) {
    let app = app.clone();
    // 创建窗口要等主线程，不能在快捷键回调（主线程）里做。
    std::thread::spawn(move || {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        let target = state.sync.focused_chat_window().map(str::to_string);
        if let Err(err) = state.screenshot.start(target, false) {
            // 没有界面可以显示原因（从聊天发起的由聊天窗口提示）。
            state.screenshot.notify_failure(&err.to_string());
        }
    });
}

/// 截图窗口被系统关闭（如 Alt+F4）时按取消处理。
pub fn handle_close_requested(app: &AppHandle) {
    if let Some(state) = app.try_state::<AppState>() {
        state.screenshot.close("窗口被关闭");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_clipped_to_each_screen() {
        let right = PhysRect::new(1920, 0, 2560, 1440);
        // 跨两块屏幕的窗口只取这块屏幕里的部分，坐标换成相对它的左上角。
        assert_eq!(
            clip_to(&right, &PhysRect::new(1800, -10, 400, 300)),
            Some(LocalRect {
                x: 0,
                y: 0,
                width: 280,
                height: 290
            })
        );
        assert_eq!(clip_to(&right, &PhysRect::new(0, 0, 1920, 1080)), None);
        // 主屏左侧的屏幕坐标为负。
        let left = PhysRect::new(-1920, 0, 1920, 1080);
        assert_eq!(
            clip_to(&left, &PhysRect::new(-1820, 100, 200, 200)),
            Some(LocalRect {
                x: 100,
                y: 100,
                width: 200,
                height: 200
            })
        );
    }

    fn session(labels: &[&str], primary: &str) -> Session {
        Session {
            id: 1,
            target: None,
            hidden: None,
            shots: labels
                .iter()
                .map(|label| {
                    Arc::new(Shot {
                        label: label.to_string(),
                        bounds: PhysRect::new(0, 0, 1, 1),
                        frame: capture::Frame {
                            width: 1,
                            height: 1,
                            pixels: vec![0, 0, 0, 255],
                        },
                        windows: Vec::new(),
                    })
                })
                .collect(),
            primary: Some(primary.to_string()),
            ready: Vec::new(),
            started: Instant::now(),
            scroll: None,
        }
    }

    #[test]
    fn one_failed_screen_keeps_the_others() {
        let mut current = session(&["a", "b", "c"], "a");
        current.ready.push("c".to_string());
        // 不是焦点所在的屏幕：不动焦点。
        assert_eq!(current.drop_shot("b"), Dropped::Remaining(None));
        assert_eq!(current.drop_shot("b"), Dropped::Unknown);
        // 焦点所在的屏幕失败：已经显示的那块接手。
        assert_eq!(
            current.drop_shot("a"),
            Dropped::Remaining(Some("c".to_string()))
        );
        assert_eq!(current.primary.as_deref(), Some("c"));
        assert_eq!(current.drop_shot("c"), Dropped::Last);
    }

    #[test]
    fn focus_waits_for_a_screen_that_is_not_shown_yet() {
        let mut current = session(&["a", "b"], "a");
        assert_eq!(current.drop_shot("a"), Dropped::Remaining(None));
        assert_eq!(current.primary.as_deref(), Some("b"));
    }

    #[test]
    fn cursor_screen_uses_half_open_bounds() {
        let main = PhysRect::new(0, 0, 1920, 1080);
        assert!(contains(&main, 0.0, 0.0));
        assert!(contains(&main, 1919.5, 1079.0));
        assert!(!contains(&main, 1920.0, 10.0));
        assert!(!contains(&main, -1.0, 10.0));
    }
}
