//! 滚动截图的过程（v3.2.17）：选区窗口变成鼠标穿透的边框，另开一个不抢焦点的小面板显示预览与按钮；
//! 后台线程按固定间隔截取选区并交给 [`Stitcher`] 拼接。用户自己滚动，或由“自动滚动”代为转动滚轮。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::capture;
use super::stitch::{Step, Stitcher};
use crate::attention::PhysRect;
use crate::errors::AppError;

/// 进度事件，发给面板窗口。
pub const PROGRESS_EVENT: &str = "screenshot-scroll";
const INTERVAL: Duration = Duration::from_millis(90);
/// 进度没有变化时多久重发一次。
const RESEND: Duration = Duration::from_secs(1);
/// 自动滚动后画面这么多帧都不动，视为到底。
const BOTTOM_FRAMES: u32 = 9;
/// 面板尺寸（逻辑像素）。
pub const PANEL_WIDTH: f64 = 220.0;
pub const PANEL_HEIGHT: f64 = 400.0;
/// 选区至少这么大才有意义。
pub const MIN_REGION: i32 = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ScrollStatus {
    /// 等待滚动，或正常拼接中。
    Running,
    /// 滚得太快，需要往回滚一点。
    Lost,
    /// 自动滚动已到底。
    Bottom,
    /// 已到最大高度。
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    pub rows: usize,
    pub status: ScrollStatus,
    pub auto: bool,
}

/// 一次滚动截图的共享状态。
#[derive(Clone)]
pub struct ScrollCapture {
    region: PhysRect,
    panel: String,
    stitcher: Arc<Mutex<Option<Stitcher>>>,
    auto: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}

impl ScrollCapture {
    /// 截下第一帧并开始跟踪。
    pub fn start(app: &AppHandle, region: PhysRect, panel: String) -> Result<Self, AppError> {
        let capture = Self {
            region,
            panel,
            stitcher: Arc::new(Mutex::new(Some(Stitcher::new(capture::capture(region)?)))),
            auto: Arc::default(),
            stopped: Arc::default(),
        };
        let (worker, app) = (capture.clone(), app.clone());
        std::thread::spawn(move || worker.run(&app));
        Ok(capture)
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// 打开或关闭自动滚动；打开时把鼠标移到选区中间，滚轮才会作用到它。
    pub fn set_auto(&self, auto: bool) {
        if auto {
            input::move_cursor(
                self.region.x + self.region.width as i32 / 2,
                self.region.y + self.region.height as i32 / 2,
            );
        }
        self.auto.store(auto, Ordering::SeqCst);
    }

    /// 预览：前 8 字节为小端的宽与高，其后是 RGBA。
    pub fn preview(&self, width: u32, max_height: u32) -> Vec<u8> {
        let guard = self.stitcher.lock().unwrap_or_else(|e| e.into_inner());
        let Some(stitcher) = guard.as_ref() else {
            return Vec::new();
        };
        let (width, height, pixels) =
            stitcher.preview(width.clamp(1, 800), max_height.clamp(1, 1600));
        let mut out = Vec::with_capacity(pixels.len() + 8);
        out.extend(width.to_le_bytes());
        out.extend(height.to_le_bytes());
        out.extend(pixels);
        out
    }

    /// 结束并编码成 PNG。
    pub fn finish(&self) -> Result<Vec<u8>, AppError> {
        self.stop();
        let stitcher = self
            .stitcher
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| AppError::Invalid("截图已结束".to_string()))?;
        encode_png(&stitcher.finish())
    }

    fn run(&self, app: &AppHandle) {
        let mut shown: Option<(Progress, Instant)> = None;
        // 画面连续不动的帧数，以及自动滚动转过滚轮后还没看到变化的帧数。
        let mut still = 0u32;
        let mut waiting = 0u32;
        let mut status = ScrollStatus::Running;
        while !self.stopped.load(Ordering::SeqCst) {
            std::thread::sleep(INTERVAL);
            let Ok(frame) = capture::capture(self.region) else {
                continue;
            };
            let (step, rows) = {
                let mut guard = self.stitcher.lock().unwrap_or_else(|e| e.into_inner());
                let Some(stitcher) = guard.as_mut() else {
                    return;
                };
                let step = stitcher.push(frame);
                (step, stitcher.rows())
            };
            match step {
                Step::Still => still += 1,
                Step::Moved => {
                    (still, waiting) = (0, 0);
                    status = ScrollStatus::Running;
                }
                Step::Lost => {
                    still = 0;
                    status = ScrollStatus::Lost;
                    self.auto.store(false, Ordering::SeqCst);
                }
                Step::Full => {
                    status = ScrollStatus::Full;
                    self.auto.store(false, Ordering::SeqCst);
                }
            }
            if self.auto.load(Ordering::SeqCst) {
                if !input::cursor_in(&self.region) {
                    // 用户把鼠标移走：停下来，避免滚动别的窗口。
                    self.auto.store(false, Ordering::SeqCst);
                } else if still >= 1 {
                    if waiting == 0 || waiting == 4 {
                        input::scroll_down(notches(self.region.height));
                        status = ScrollStatus::Running;
                    }
                    waiting += 1;
                    if waiting > BOTTOM_FRAMES {
                        waiting = 0;
                        status = ScrollStatus::Bottom;
                        self.auto.store(false, Ordering::SeqCst);
                    }
                }
            } else {
                waiting = 0;
            }
            let progress = Progress {
                rows,
                status,
                auto: self.auto.load(Ordering::SeqCst),
            };
            // 没有变化时也每秒重发一次：面板可能还没准备好，漏掉前面的。
            if !shown.is_some_and(|(last, at)| last == progress && at.elapsed() < RESEND) {
                shown = Some((progress, Instant::now()));
                let _ = app.emit_to(self.panel.as_str(), PROGRESS_EVENT, progress);
            }
            if step == Step::Full {
                return;
            }
        }
    }
}

/// 自动滚动每次转几格：一格通常滚 100 像素左右，选区越高一次可以滚得越多，同时保证有重叠。
fn notches(height: u32) -> i32 {
    (height / 300).clamp(1, 4) as i32
}

fn encode_png(frame: &capture::Frame) -> Result<Vec<u8>, AppError> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut out = Vec::new();
    // 长图像素多，用较快的压缩级别。
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(
            &frame.pixels,
            frame.width,
            frame.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| AppError::System(format!("生成图片失败：{e}")))?;
    Ok(out)
}

/// 面板的位置（物理像素）：选区右边，放不下放左边，再放不下放屏幕右下角（会盖住选区，
/// 但面板不会被截进画面）。
pub fn panel_position(
    screen: &PhysRect,
    region: &PhysRect,
    size: (i32, i32),
    gap: i32,
) -> (i32, i32) {
    let (width, height) = size;
    let right = screen.x + screen.width as i32;
    let bottom = screen.y + screen.height as i32;
    let y = region.y.min(bottom - height - gap).max(screen.y + gap);
    let after = region.x + region.width as i32 + gap;
    if after + width + gap <= right {
        return (after, y);
    }
    let before = region.x - gap - width;
    if before >= screen.x + gap {
        return (before, y);
    }
    (right - width - gap, bottom - height - gap)
}

#[cfg(windows)]
pub mod input {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetAncestor, GetCursorPos, SetCursorPos, SetForegroundWindow, WindowFromPoint, GA_ROOT,
        WHEEL_DELTA,
    };

    use crate::attention::PhysRect;

    pub fn move_cursor(x: i32, y: i32) {
        unsafe {
            let _ = SetCursorPos(x, y);
        }
    }

    pub fn cursor_in(region: &PhysRect) -> bool {
        let mut point = POINT::default();
        unsafe { GetCursorPos(&mut point) }.is_ok()
            && super::super::contains(region, point.x.into(), point.y.into())
    }

    /// 在鼠标所在位置往下转动滚轮。
    pub fn scroll_down(notches: i32) {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    mouseData: (-(WHEEL_DELTA as i32) * notches) as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    ..Default::default()
                },
            },
        };
        unsafe {
            SendInput(&[input], std::mem::size_of::<INPUT>() as i32);
        }
    }

    /// 激活某个位置下的窗口，让滚轮与键盘作用到它。
    pub fn activate_at(x: i32, y: i32) {
        unsafe {
            let root = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
            if root.0 != 0 {
                let _ = SetForegroundWindow(root);
            }
        }
    }
}

#[cfg(not(windows))]
pub mod input {
    use crate::attention::PhysRect;

    pub fn move_cursor(_x: i32, _y: i32) {}
    pub fn cursor_in(_region: &PhysRect) -> bool {
        false
    }
    pub fn scroll_down(_notches: i32) {}
    pub fn activate_at(_x: i32, _y: i32) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_stays_beside_the_region_when_it_fits() {
        let screen = PhysRect::new(1920, 0, 1920, 1080);
        let size = (220, 400);
        let region = PhysRect::new(2000, 100, 800, 700);
        assert_eq!(panel_position(&screen, &region, size, 10), (2810, 100));
        // 右边放不下放左边，底部不超出屏幕。
        let region = PhysRect::new(2400, 800, 1430, 250);
        assert_eq!(panel_position(&screen, &region, size, 10), (2170, 670));
        // 选区占满屏幕。
        assert_eq!(panel_position(&screen, &screen, size, 10), (3610, 670));
    }

    #[test]
    fn taller_regions_scroll_further_at_once() {
        assert_eq!((notches(120), notches(700), notches(3000)), (1, 2, 4));
    }

    #[test]
    fn long_images_are_encoded_as_png() {
        let png = encode_png(&capture::Frame {
            width: 2,
            height: 3,
            pixels: vec![200; 24],
        })
        .unwrap();
        let decoded = crate::clipboard::decode_rgba(&png).unwrap();
        assert_eq!((decoded.width, decoded.height), (2, 3));
    }
}
