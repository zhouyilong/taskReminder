//! 本地接口给物品添加照片（v3.2.12）：读取本机图片文件或 base64 数据，按界面同样的规格重新编码
//! （大图长边 ≤ 1280 px、尽量不超过 200 KB，仍过大时缩到 1024 px；缩略图长边 240 px），
//! 统一输出 JPEG（Rust 端没有有损 WebP 编码器），并按 EXIF 方向摆正、去掉元数据、透明处垫白底。

use std::io::Cursor;

use base64::Engine;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits, RgbImage};
use serde_json::Value;

use super::tools::{ToolError, ToolResult};

/// 读取的原图上限（手机原图一般 3–12 MB）。
pub const MAX_SOURCE_BYTES: u64 = 30 * 1024 * 1024;
/// 解码时最多分配的内存，防止超大尺寸图片撑爆内存。
const MAX_DECODE_ALLOC: u64 = 512 * 1024 * 1024;
const FULL_EDGE: u32 = 1280;
const FALLBACK_EDGE: u32 = 1024;
const THUMB_EDGE: u32 = 240;
const TARGET_BYTES: usize = 200 * 1024;
const QUALITIES: [u8; 5] = [82, 74, 66, 58, 50];
const THUMB_QUALITY: u8 = 72;
/// 按扩展名过滤本机文件（只读图片，不读其他文件）。
const EXTENSIONS: [&str; 7] = ["jpg", "jpeg", "jfif", "png", "webp", "gif", "bmp"];

/// 一张照片的来源。
#[derive(Clone, Debug, PartialEq)]
pub enum PhotoSource {
    /// 本机图片文件的路径（MCP 客户端与应用在同一台电脑上）。
    Path(String),
    /// base64 编码的图片，可带 `data:image/...;base64,` 前缀。
    Data(String),
}

/// 重新编码后的照片：大图、缩略图与大图尺寸。
#[derive(Clone, Debug)]
pub struct EncodedPhoto {
    pub full: Vec<u8>,
    pub thumb: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn invalid(message: impl Into<String>) -> ToolError {
    ToolError::Invalid(message.into())
}

fn source_of(value: &Value) -> ToolResult<PhotoSource> {
    match value {
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() {
                return Err(invalid("照片不能为空"));
            }
            if text.starts_with("data:") {
                Ok(PhotoSource::Data(text.to_string()))
            } else {
                Ok(PhotoSource::Path(text.to_string()))
            }
        }
        Value::Object(map) => {
            let pick = |key: &str| {
                map.get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            };
            if let Some(path) = pick("path") {
                Ok(PhotoSource::Path(path.to_string()))
            } else if let Some(data) = pick("data").or_else(|| pick("base64")) {
                Ok(PhotoSource::Data(data.to_string()))
            } else {
                Err(invalid(
                    "每张照片要提供 path（本机图片路径）或 data（base64）",
                ))
            }
        }
        _ => Err(invalid(
            "photos 的每一项必须是图片路径字符串，或 { path } / { data } 对象",
        )),
    }
}

/// 解析 `photos` 参数：一个或多个来源。省略或 `null` 返回空列表。
pub fn parse_sources(value: Option<&Value>, max: usize) -> ToolResult<Vec<PhotoSource>> {
    let sources = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(source_of)
            .collect::<ToolResult<Vec<_>>>()?,
        Some(other) => vec![source_of(other)?],
    };
    if sources.len() > max {
        return Err(invalid(format!("一次最多添加 {max} 张照片")));
    }
    Ok(sources)
}

/// 去掉 `file://` 前缀与两端引号（从资源管理器复制的路径常带引号）。
fn clean_path(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'');
    let without_scheme = trimmed
        .strip_prefix("file:///")
        .map(|rest| {
            // file:///C:/a.jpg → C:/a.jpg；file:///home/a.jpg → /home/a.jpg
            if rest.as_bytes().get(1) == Some(&b':') {
                rest.to_string()
            } else {
                format!("/{rest}")
            }
        })
        .or_else(|| trimmed.strip_prefix("file://").map(str::to_string))
        .unwrap_or_else(|| trimmed.to_string());
    without_scheme
}

fn read_path(raw: &str) -> ToolResult<Vec<u8>> {
    let path = std::path::PathBuf::from(clean_path(raw));
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !EXTENSIONS.contains(&ext.as_str()) {
        return Err(invalid(format!(
            "只能添加图片文件（{}）：{}",
            EXTENSIONS.join("、"),
            path.display()
        )));
    }
    let meta = std::fs::metadata(&path)
        .map_err(|e| invalid(format!("读取图片失败（{}）：{e}", path.display())))?;
    if !meta.is_file() {
        return Err(invalid(format!("不是文件：{}", path.display())));
    }
    if meta.len() > MAX_SOURCE_BYTES {
        return Err(invalid(format!(
            "图片过大（超过 {} MB）：{}",
            MAX_SOURCE_BYTES / 1024 / 1024,
            path.display()
        )));
    }
    std::fs::read(&path).map_err(|e| invalid(format!("读取图片失败（{}）：{e}", path.display())))
}

fn decode_base64(raw: &str) -> ToolResult<Vec<u8>> {
    let body = match raw.split_once(',') {
        Some((head, body)) if head.starts_with("data:") => {
            if !head.ends_with(";base64") {
                return Err(invalid("data 地址必须是 base64 编码"));
            }
            body
        }
        _ => raw,
    };
    let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.len() as u64 > MAX_SOURCE_BYTES / 3 * 4 + 4 {
        return Err(invalid(format!(
            "图片过大（超过 {} MB）",
            MAX_SOURCE_BYTES / 1024 / 1024
        )));
    }
    base64::engine::general_purpose::STANDARD
        .decode(compact.as_bytes())
        .or_else(|_| base64::engine::general_purpose::URL_SAFE.decode(compact.as_bytes()))
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(compact.as_bytes()))
        .map_err(|_| invalid("照片的 base64 数据无效"))
}

/// 读出原图字节。
pub fn read_source(source: &PhotoSource) -> ToolResult<Vec<u8>> {
    let bytes = match source {
        PhotoSource::Path(path) => read_path(path)?,
        PhotoSource::Data(data) => decode_base64(data)?,
    };
    if bytes.is_empty() {
        return Err(invalid("图片是空的"));
    }
    Ok(bytes)
}

/// 透明像素垫白底后转为 RGB。
fn flatten(image: DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let rgba = image.to_rgba8();
    let mut out = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let [r, g, b, a] = pixel.0;
        let alpha = a as u32;
        let blend = |c: u8| ((c as u32 * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([blend(r), blend(g), blend(b)]));
    }
    out
}

/// 长边不超过 `edge`（只缩小不放大）。
pub fn fit_within(width: u32, height: u32, edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= edge || longest == 0 {
        return (width.max(1), height.max(1));
    }
    let scale = edge as f64 / longest as f64;
    (
        ((width as f64 * scale).round() as u32).max(1),
        ((height as f64 * scale).round() as u32).max(1),
    )
}

fn resized(image: &RgbImage, edge: u32) -> RgbImage {
    let (width, height) = fit_within(image.width(), image.height(), edge);
    if (width, height) == image.dimensions() {
        return image.clone();
    }
    image::imageops::resize(image, width, height, FilterType::Lanczos3)
}

fn jpeg(image: &RgbImage, quality: u8) -> ToolResult<Vec<u8>> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(image)
        .map_err(|e| ToolError::Internal(format!("图片编码失败：{e}")))?;
    Ok(out)
}

/// 解码、摆正并重新编码为大图与缩略图。
pub fn encode(bytes: &[u8]) -> ToolResult<EncodedPhoto> {
    let unreadable = || invalid("无法识别这张图片，请换成 JPEG、PNG、WebP、GIF 或 BMP");
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| unreadable())?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODE_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| unreadable())?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(|e| match e {
        image::ImageError::Limits(_) => invalid("图片尺寸过大，无法处理"),
        _ => unreadable(),
    })?;
    image.apply_orientation(orientation);
    let source = flatten(image);

    let mut full = Vec::new();
    let mut size = (0, 0);
    'outer: for edge in [FULL_EDGE, FALLBACK_EDGE] {
        let canvas = resized(&source, edge);
        size = canvas.dimensions();
        for quality in QUALITIES {
            full = jpeg(&canvas, quality)?;
            if full.len() <= TARGET_BYTES {
                break 'outer;
            }
        }
    }
    let thumb = jpeg(&resized(&source, THUMB_EDGE), THUMB_QUALITY)?;
    Ok(EncodedPhoto {
        full,
        thumb,
        width: size.0,
        height: size.1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut image = image::RgbaImage::new(width, height);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = image::Rgba([
                (x % 256) as u8,
                (y % 256) as u8,
                128,
                if x < 4 { 0 } else { 255 },
            ]);
        }
        let mut out = Vec::new();
        DynamicImage::ImageRgba8(image)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn sources_accept_paths_data_and_objects() {
        let sources = parse_sources(
            Some(&json!([
                "C:/照片/a.jpg",
                "data:image/png;base64,AAAA",
                { "path": "/tmp/b.png" },
                { "data": "AAAA" }
            ])),
            6,
        )
        .unwrap();
        assert_eq!(
            sources,
            vec![
                PhotoSource::Path("C:/照片/a.jpg".into()),
                PhotoSource::Data("data:image/png;base64,AAAA".into()),
                PhotoSource::Path("/tmp/b.png".into()),
                PhotoSource::Data("AAAA".into()),
            ]
        );
        assert_eq!(parse_sources(Some(&json!("/a.png")), 6).unwrap().len(), 1);
        assert!(parse_sources(None, 6).unwrap().is_empty());
        assert!(parse_sources(Some(&json!([1])), 6).is_err());
        assert!(parse_sources(Some(&json!(["a.png", "b.png"])), 1).is_err());
    }

    #[test]
    fn paths_are_cleaned_and_only_images_are_read() {
        assert_eq!(clean_path("\"C:/a b/c.jpg\""), "C:/a b/c.jpg");
        assert_eq!(clean_path("file:///C:/x.png"), "C:/x.png");
        assert_eq!(clean_path("file:///home/u/x.png"), "/home/u/x.png");
        let dir = tempfile::tempdir().unwrap();
        let text = dir.path().join("secret.txt");
        std::fs::write(&text, "hello").unwrap();
        assert!(read_source(&PhotoSource::Path(text.display().to_string())).is_err());
        let image = dir.path().join("a.PNG");
        std::fs::write(&image, png(8, 8)).unwrap();
        assert!(read_source(&PhotoSource::Path(image.display().to_string())).is_ok());
    }

    #[test]
    fn base64_with_or_without_prefix() {
        let raw = png(4, 4);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&raw);
        let with_prefix = format!("data:image/png;base64,{encoded}");
        assert_eq!(read_source(&PhotoSource::Data(with_prefix)).unwrap(), raw);
        assert_eq!(read_source(&PhotoSource::Data(encoded)).unwrap(), raw);
        assert!(read_source(&PhotoSource::Data("不是 base64".into())).is_err());
    }

    #[test]
    fn large_images_are_resized_to_jpeg() {
        let photo = encode(&png(2000, 1000)).unwrap();
        assert_eq!((photo.width, photo.height), (1280, 640));
        assert_eq!(&photo.full[..2], &[0xFF, 0xD8]);
        assert_eq!(&photo.thumb[..2], &[0xFF, 0xD8]);
        let thumb = image::load_from_memory(&photo.thumb).unwrap();
        assert_eq!((thumb.width(), thumb.height()), (240, 120));
        // 小图不放大。
        let small = encode(&png(100, 50)).unwrap();
        assert_eq!((small.width, small.height), (100, 50));
        assert!(encode(b"not an image").is_err());
    }

    #[test]
    fn fit_keeps_aspect_ratio() {
        assert_eq!(fit_within(4000, 3000, 1280), (1280, 960));
        assert_eq!(fit_within(300, 4000, 240), (18, 240));
        assert_eq!(fit_within(100, 100, 240), (100, 100));
    }
}
