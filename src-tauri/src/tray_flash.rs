//! 托盘图标闪动（v3.2.17 起独立成模块，样式同 QQ）：有未查看的聊天新消息时闪动发送人或群的头像，
//! 没有新消息但有待处理的提醒（不在勿扰时段）时闪动带红点的应用图标；处理后立即恢复。
//!
//! 要闪什么由托盘刷新（`tray::refresh`）算好后交给 [`update`]；画面只在内容变化时生成一次，
//! 闪动线程只负责在“图标”与“空白”之间切换。

use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use tauri::image::Image;
use tauri::{AppHandle, Manager};

use crate::state::AppState;
use crate::tray;

/// 图标与空白各停留的时间。
const INTERVAL: Duration = Duration::from_millis(450);
/// 头像底色（没有上传头像时），与界面主色一致。
const LETTER_BACKGROUND: [u8; 3] = [0x34, 0x61, 0xeb];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlashSource {
    /// 最新一条聊天消息的发送人（私聊）或群。
    Chat {
        /// 没有头像时画名称的第一个字。
        letter: String,
        avatar: Option<String>,
    },
    /// 待处理的提醒。
    Reminder,
}

/// 决定闪什么：聊天优先；勿扰时段内不因提醒而闪。
pub fn choose(chat: Option<FlashSource>, pending: usize, quiet: bool) -> Option<FlashSource> {
    chat.or_else(|| (pending > 0 && !quiet).then_some(FlashSource::Reminder))
}

#[derive(Default)]
struct State {
    desired: Option<FlashSource>,
    running: bool,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    STATE
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// 是否正在闪动（此时图标由闪动线程设置，托盘刷新不改图标）。
pub fn active() -> bool {
    let state = state();
    state.desired.is_some() || state.running
}

/// 更新要闪动的内容；`None` 停止并恢复正常图标。
pub fn update(app: &AppHandle, desired: Option<FlashSource>) {
    let mut state = state();
    state.desired = desired;
    if state.desired.is_none() || state.running {
        return;
    }
    state.running = true;
    let app = app.clone();
    // 托盘接口会等主线程执行完，放在独立线程里，不占用异步运行时。
    std::thread::spawn(move || run(&app));
}

fn run(app: &AppHandle) {
    let mut current: Option<(FlashSource, Image<'static>, Image<'static>)> = None;
    let mut visible = true;
    loop {
        let desired = {
            let mut state = state();
            match state.desired.clone() {
                Some(desired) => desired,
                None => {
                    state.running = false;
                    break;
                }
            }
        };
        // 换了人（或从提醒变成聊天）：重新生成画面并立即显示。
        if current
            .as_ref()
            .is_none_or(|(source, ..)| *source != desired)
        {
            let Some(icon) = render(app, &desired) else {
                state().running = false;
                break;
            };
            let blank = Image::new_owned(vec![0; icon.rgba().len()], icon.width(), icon.height());
            current = Some((desired, icon, blank));
            visible = true;
        }
        if let Some((_, icon, blank)) = &current {
            tray::set_flash_frame(app, if visible { icon } else { blank }.clone());
        }
        visible = !visible;
        std::thread::sleep(INTERVAL);
    }
    tray::restore_icon(app);
}

fn render(app: &AppHandle, source: &FlashSource) -> Option<Image<'static>> {
    match source {
        FlashSource::Reminder => tray::app_icon(app, true),
        FlashSource::Chat { letter, avatar } => {
            let size = tray_icon_size();
            avatar
                .as_deref()
                .and_then(|sha256| avatar_icon(app, sha256, size))
                .or_else(|| letter_icon(letter, size))
                .or_else(|| tray::app_icon(app, false))
        }
    }
}

/// 头像取自本机缓存，没有时从服务端下载；失败时由调用方退回首字图标。
fn avatar_icon(app: &AppHandle, sha256: &str, size: u32) -> Option<Image<'static>> {
    let sync = app.try_state::<AppState>()?.sync.clone();
    let bytes = tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(5), sync.chat_avatar_bytes(sha256)).await
    })
    .ok()?
    .ok()?;
    let picture = image::load_from_memory(&bytes)
        .ok()?
        .resize_to_fill(size, size, image::imageops::FilterType::Lanczos3)
        .into_rgba8();
    let mut pixels = picture.into_raw();
    mask_circle(&mut pixels, size);
    Some(Image::new_owned(pixels, size, size))
}

/// 没有头像时：主色圆形底上的白色首字。
fn letter_icon(letter: &str, size: u32) -> Option<Image<'static>> {
    let coverage = glyph_coverage(letter, size)?;
    let mut pixels = Vec::with_capacity(coverage.len() * 4);
    for value in coverage {
        let mix = |background: u8| {
            let (value, background) = (u32::from(value), u32::from(background));
            ((255 * value + background * (255 - value)) / 255) as u8
        };
        pixels.extend(LETTER_BACKGROUND.map(mix));
        pixels.push(255);
    }
    mask_circle(&mut pixels, size);
    Some(Image::new_owned(pixels, size, size))
}

/// 圆形遮罩，边缘抗锯齿。
fn mask_circle(pixels: &mut [u8], size: u32) {
    let radius = f64::from(size) / 2.0;
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let dx = f64::from(index as u32 % size) + 0.5 - radius;
        let dy = f64::from(index as u32 / size) + 0.5 - radius;
        let coverage = (radius + 0.5 - dx.hypot(dy)).clamp(0.0, 1.0);
        pixel[3] = (f64::from(pixel[3]) * coverage).round() as u8;
    }
}

/// 托盘图标的实际像素尺寸（随系统缩放变化），按它绘制避免系统再缩放变糊。
#[cfg(windows)]
fn tray_icon_size() -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    (unsafe { GetSystemMetrics(SM_CXSMICON) }).clamp(16, 64) as u32
}

#[cfg(not(windows))]
fn tray_icon_size() -> u32 {
    32
}

/// 用系统字体画一个字，返回每个像素的覆盖度（0–255）。
#[cfg(windows)]
fn glyph_coverage(letter: &str, size: u32) -> Option<Vec<u8>> {
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HANDLE, RECT};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GdiFlush, SelectObject, SetBkMode, SetTextColor, ANTIALIASED_QUALITY, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DIB_RGB_COLORS, DT_CENTER,
        DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FW_BOLD, OUT_DEFAULT_PRECIS, TRANSPARENT,
    };

    let side = size as i32;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            // 负高度：自上而下。
            biHeight: -side,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let mut bits = std::ptr::null_mut();
        let bitmap =
            match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, HANDLE::default(), 0) {
                Ok(bitmap) if !bits.is_null() => bitmap,
                _ => {
                    let _ = DeleteDC(dc);
                    return None;
                }
            };
        let font = CreateFontW(
            -(side * 62 / 100),
            0,
            0,
            0,
            FW_BOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0.into(),
            OUT_DEFAULT_PRECIS.0.into(),
            CLIP_DEFAULT_PRECIS.0.into(),
            ANTIALIASED_QUALITY.0.into(),
            0,
            w!("Microsoft YaHei UI"),
        );
        let old_bitmap = SelectObject(dc, bitmap);
        let old_font = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00ff_ffff));
        let mut text: Vec<u16> = letter.encode_utf16().collect();
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: side,
            bottom: side,
        };
        DrawTextW(
            dc,
            &mut text,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        let _ = GdiFlush();
        let bytes = std::slice::from_raw_parts(bits as *const u8, (size * size * 4) as usize);
        // 白字黑底：任一通道都是覆盖度，取绿色。
        let coverage = bytes.as_chunks::<4>().0.iter().map(|p| p[1]).collect();
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(font);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        Some(coverage)
    }
}

#[cfg(not(windows))]
fn glyph_coverage(_letter: &str, _size: u32) -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat() -> FlashSource {
        FlashSource::Chat {
            letter: "张".to_string(),
            avatar: None,
        }
    }

    #[test]
    fn chat_comes_first_and_reminders_respect_quiet_hours() {
        assert_eq!(choose(Some(chat()), 2, true), Some(chat()));
        assert_eq!(choose(None, 1, false), Some(FlashSource::Reminder));
        assert_eq!(choose(None, 1, true), None);
        assert_eq!(choose(None, 0, false), None);
    }

    #[test]
    fn avatars_are_masked_to_a_circle() {
        let mut pixels = vec![255u8; 32 * 32 * 4];
        mask_circle(&mut pixels, 32);
        let alpha = |x: usize, y: usize| pixels[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0);
        assert_eq!(alpha(16, 16), 255);
        assert_eq!(alpha(16, 1), 255);
        assert!(alpha(4, 5) > 0 && alpha(4, 5) < 255, "边缘抗锯齿");
    }

    #[cfg(windows)]
    #[test]
    fn letters_are_drawn_near_the_center() {
        let coverage = glyph_coverage("张", 32).expect("系统字体可用");
        assert_eq!(coverage.len(), 32 * 32);
        assert!(coverage.iter().filter(|v| **v > 128).count() > 40);
        assert!(coverage[..32].iter().all(|v| *v == 0), "不贴边");
        let icon = letter_icon("张", 24).unwrap();
        assert_eq!((icon.width(), icon.height()), (24, 24));
    }
}
