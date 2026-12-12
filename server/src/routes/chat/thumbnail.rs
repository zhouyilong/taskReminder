//! 聊天缩略图只供消息列表使用。解码失败或没有节省空间时仍可发送、查看和保存原件。

use std::io::{Cursor, Write};
use std::path::PathBuf;

use image::{
    codecs::jpeg::JpegEncoder, metadata::Orientation, DynamicImage, ImageDecoder, ImageReader,
    Limits,
};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

const EDGE: u32 = 640;
// 在阻塞线程中串行解码，避免多人同时发送手机照片时内存峰值叠加。
static DECODER: Semaphore = Semaphore::const_new(1);

fn encode(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > 24_000_000 || decoder.total_bytes() > 96 * 1024 * 1024
    {
        return None;
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if width.max(height) > EDGE {
        image = image.thumbnail(EDGE, EDGE);
    }
    image.apply_orientation(orientation);
    // 透明截图在 JPEG 中垫白底。
    let mut rgb = image::RgbImage::from_pixel(image.width(), image.height(), image::Rgb([255; 3]));
    for (target, pixel) in rgb.pixels_mut().zip(image.to_rgba8().pixels()) {
        let alpha = u32::from(pixel[3]);
        for (out, &channel) in target.0.iter_mut().zip(&pixel.0) {
            *out = ((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        }
    }
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 80)
        .encode_image(&rgb)
        .ok()?;
    (jpeg.len() < bytes.len()).then_some(jpeg)
}

pub(super) async fn create(original: PathBuf) -> Option<(String, i64)> {
    let permit = DECODER.acquire().await.ok()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let bytes = std::fs::read(&original).ok()?;
        let jpeg = encode(&bytes)?;
        let mut temp = tempfile::NamedTempFile::new_in(original.parent()?).ok()?;
        temp.write_all(&jpeg).ok()?;
        temp.persist(original.with_extension("preview.jpg")).ok()?;
        Some((hex::encode(Sha256::digest(&jpeg)), jpeg.len() as i64))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_unreadable_and_already_compact_images() {
        assert!(encode(b"not an image").is_none());
        let mut bytes = Cursor::new(Vec::new());
        DynamicImage::new_rgba8(2, 2)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        assert!(encode(bytes.get_ref()).is_none());
    }
}
