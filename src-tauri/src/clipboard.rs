//! 把图片写入系统剪贴板（v3.2.14 聊天右键“复制图片”）。
//!
//! 解码成 RGBA 后交给 `arboard`：Windows 上同时写入 `CF_DIBV5` 与 `PNG` 两种格式，
//! 粘贴到聊天输入框、浏览器里的 AI 对话框、Office 或画图都能识别。动图只复制第一帧。

use std::borrow::Cow;

use crate::errors::AppError;

/// 剪贴板里图片的最大像素数（约 1 亿像素，RGBA 约 400 MB）：超过时拒绝，避免占满内存。
const MAX_PIXELS: u64 = 100_000_000;

/// 解码后的 RGBA 图像。
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
}

/// 按文件内容判断格式并解码为 RGBA（与文件扩展名无关）。
pub fn decode_rgba(bytes: &[u8]) -> Result<RgbaImage, AppError> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| AppError::Invalid(format!("无法识别图片格式：{}", e)))?;
    let (width, height) = reader
        .into_dimensions()
        .map_err(|e| AppError::Invalid(format!("无法读取图片尺寸：{}", e)))?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(AppError::Invalid("图片太大，无法复制到剪贴板".to_string()));
    }
    let decoded = image::load_from_memory(bytes)
        .map_err(|e| AppError::Invalid(format!("图片解码失败：{}", e)))?
        .into_rgba8();
    Ok(RgbaImage {
        width: decoded.width() as usize,
        height: decoded.height() as usize,
        pixels: decoded.into_raw(),
    })
}

/// 解码图片并写入系统剪贴板。须在阻塞线程里调用（解码大图与 Windows 剪贴板 API 都是同步的）。
pub fn copy_image(bytes: &[u8]) -> Result<(), AppError> {
    let image = decode_rgba(bytes)?;
    let mut clipboard = arboard::Clipboard::new()
        .map_err(|e| AppError::System(format!("打开剪贴板失败：{}", e)))?;
    clipboard
        .set_image(arboard::ImageData {
            width: image.width,
            height: image.height,
            bytes: Cow::Owned(image.pixels),
        })
        .map_err(|e| AppError::System(format!("写入剪贴板失败：{}", e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::DynamicImage::new_rgba8(width, height)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn decodes_png_to_rgba() {
        let decoded = decode_rgba(&png(3, 2)).unwrap();
        assert_eq!((decoded.width, decoded.height), (3, 2));
        assert_eq!(decoded.pixels.len(), 3 * 2 * 4);
    }

    #[test]
    fn rejects_non_images() {
        assert!(decode_rgba(b"not an image").is_err());
    }
}
