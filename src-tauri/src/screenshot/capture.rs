//! 截取屏幕像素与枚举可见窗口。只有 Windows 有实现，其他平台返回错误（界面上不显示入口）。

/// 一块屏幕的画面，RGBA、自上而下。
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Frame {
    /// 整个画面都是黑色：多半是被安全软件拦截了截屏。
    pub fn is_black(&self) -> bool {
        self.pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[..3] == [0, 0, 0])
    }
}

/// GDI 返回 BGRX（第四个字节没有意义），换成不透明的 RGBA。
#[cfg_attr(not(windows), allow(dead_code))]
fn bgrx_to_rgba(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
}

#[cfg(not(windows))]
pub use other::{capture, visible_windows};
#[cfg(windows)]
pub use win::{capture, visible_windows};

#[cfg(not(windows))]
mod other {
    use super::Frame;
    use crate::attention::PhysRect;
    use crate::errors::AppError;

    pub fn capture(_bounds: PhysRect) -> Result<Frame, AppError> {
        Err(AppError::Invalid("当前系统不支持截图".to_string()))
    }

    pub fn visible_windows() -> Vec<PhysRect> {
        Vec::new()
    }
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    use windows::Win32::Foundation::{BOOL, HANDLE, HWND, LPARAM, RECT, TRUE};
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
        ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
        ROP_CODE, SRCCOPY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
        GWL_EXSTYLE, WS_EX_TRANSPARENT,
    };

    use super::{bgrx_to_rgba, Frame};
    use crate::attention::PhysRect;
    use crate::errors::AppError;

    fn failed(step: &str) -> AppError {
        AppError::System(format!("截取屏幕失败：{step}"))
    }

    /// 截取虚拟桌面中的一块区域（物理像素坐标），含半透明的分层窗口，不含鼠标指针。
    pub fn capture(bounds: PhysRect) -> Result<Frame, AppError> {
        let (width, height) = (bounds.width as i32, bounds.height as i32);
        if width <= 0 || height <= 0 {
            return Err(failed("屏幕尺寸无效"));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // 负数表示自上而下。
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // 句柄都在返回前释放；`bits` 归位图所有，删除位图之前先复制出来。
        unsafe {
            let screen = GetDC(HWND::default());
            if screen.is_invalid() {
                return Err(failed("无法访问屏幕"));
            }
            let memory = CreateCompatibleDC(screen);
            let mut bits: *mut c_void = std::ptr::null_mut();
            let result = match CreateDIBSection(
                screen,
                &info,
                DIB_RGB_COLORS,
                &mut bits,
                HANDLE::default(),
                0,
            ) {
                Ok(bitmap) if !bits.is_null() => {
                    let previous = SelectObject(memory, bitmap);
                    let copied = BitBlt(
                        memory,
                        0,
                        0,
                        width,
                        height,
                        screen,
                        bounds.x,
                        bounds.y,
                        ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0),
                    );
                    let _ = GdiFlush();
                    let result = copied
                        .map(|_| {
                            let size = width as usize * height as usize * 4;
                            std::slice::from_raw_parts(bits as *const u8, size).to_vec()
                        })
                        .map_err(|err| failed(&err.to_string()));
                    SelectObject(memory, previous);
                    let _ = DeleteObject(bitmap);
                    result
                }
                Ok(bitmap) => {
                    let _ = DeleteObject(bitmap);
                    Err(failed("无法创建位图"))
                }
                Err(err) => Err(failed(&err.to_string())),
            };
            let _ = DeleteDC(memory);
            ReleaseDC(HWND::default(), screen);
            let mut pixels = result?;
            bgrx_to_rgba(&mut pixels);
            Ok(Frame {
                width: bounds.width,
                height: bounds.height,
                pixels,
            })
        }
    }

    /// 可见的顶层窗口，从最上层到最下层（鼠标悬停时取第一个包含它的）。
    pub fn visible_windows() -> Vec<PhysRect> {
        let mut windows: Vec<PhysRect> = Vec::new();
        unsafe {
            let _ = EnumWindows(
                Some(collect),
                LPARAM(std::ptr::addr_of_mut!(windows) as isize),
            );
        }
        windows
    }

    unsafe extern "system" fn collect(hwnd: HWND, param: LPARAM) -> BOOL {
        let windows = &mut *(param.0 as *mut Vec<PhysRect>);
        if let Some(rect) = selectable_rect(hwnd) {
            windows.push(rect);
        }
        TRUE
    }

    /// 可以被选中的窗口的可见边框：跳过最小化、被系统隐藏（其他虚拟桌面、挂起的应用）、
    /// 鼠标穿透的覆盖层与桌面本身。
    unsafe fn selectable_rect(hwnd: HWND) -> Option<PhysRect> {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut cloaked = 0u32;
        let known = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            std::ptr::addr_of_mut!(cloaked).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if known.is_ok() && cloaked != 0 {
            return None;
        }
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
            return None;
        }
        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&class[..len]).as_str(),
            "Progman" | "WorkerW"
        ) {
            return None;
        }
        // 优先取不含阴影的边框。
        let mut rect = RECT::default();
        let framed = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            std::ptr::addr_of_mut!(rect).cast(),
            std::mem::size_of::<RECT>() as u32,
        );
        if framed.is_err() && GetWindowRect(hwnd, &mut rect).is_err() {
            return None;
        }
        let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
        (width > 0 && height > 0)
            .then(|| PhysRect::new(rect.left, rect.top, width as u32, height as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gdi_pixels_become_opaque_rgba() {
        let mut pixels = vec![1, 2, 3, 0, 10, 20, 30, 7];
        bgrx_to_rgba(&mut pixels);
        assert_eq!(pixels, vec![3, 2, 1, 255, 30, 20, 10, 255]);
    }

    #[test]
    fn black_frames_are_recognized() {
        let mut frame = Frame {
            width: 2,
            height: 1,
            pixels: vec![0, 0, 0, 255, 0, 0, 0, 255],
        };
        assert!(frame.is_black());
        frame.pixels[5] = 1;
        assert!(!frame.is_black());
    }

    /// 真机检查：截取主屏左上角一块，只看尺寸与是否全黑，不保存画面。
    #[cfg(windows)]
    #[test]
    #[ignore = "需要交互式桌面"]
    fn captures_the_real_screen() {
        use crate::attention::PhysRect;
        let frame = capture(PhysRect::new(0, 0, 640, 480)).unwrap();
        assert_eq!(frame.pixels.len(), 640 * 480 * 4);
        assert!(frame.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        assert!(frame
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[..3] != [0, 0, 0]));
        assert!(!visible_windows().is_empty());
    }
}
