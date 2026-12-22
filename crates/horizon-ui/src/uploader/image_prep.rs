use fchat_storage::ImageUploaderSettings;
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::io::Cursor;
use std::path::Path;

const ALPHA_THRESHOLD: u8 = 30;

pub fn is_supported_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    )
}

pub fn mime_for_filename(filename: &str) -> &'static str {
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        _ => "application/octet-stream",
    }
}

pub fn generate_test_png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(16, 16, |x, y| {
        if (x + y) % 2 == 0 {
            image::Rgba([0x3b, 0x82, 0xf6, 0xff])
        } else {
            image::Rgba([0x10, 0xb9, 0x81, 0xff])
        }
    });
    let mut out = Cursor::new(Vec::new());
    let _ = DynamicImage::ImageRgba8(img).write_to(&mut out, ImageFormat::Png);
    out.into_inner()
}

fn is_gif_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a")
}

/// Optimize image following AutoUploader's strategy:
/// - Keep animated GIFs untouched.
/// - Downscale images larger than `max_dimension` using Lanczos3.
/// - Preserve PNG when alpha channel has pixels below `ALPHA_THRESHOLD`, otherwise encode as JPEG.
pub fn optimize_image_bytes(
    filename: &str,
    raw_bytes: Vec<u8>,
    settings: &ImageUploaderSettings,
) -> (String, String, Vec<u8>) {
    if !settings.optimize_images || is_gif_bytes(&raw_bytes) {
        let mime = mime_for_filename(filename).to_string();
        return (filename.to_string(), mime, raw_bytes);
    }

    let Ok(mut img) = image::load_from_memory(&raw_bytes) else {
        let mime = mime_for_filename(filename).to_string();
        return (filename.to_string(), mime, raw_bytes);
    };

    let max_dim = settings.max_dimension.max(256);
    let (w, h) = img.dimensions();
    if w > max_dim || h > max_dim {
        img = img.resize(max_dim, max_dim, FilterType::Lanczos3);
    }

    let is_transparent = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        rgba.pixels().any(|p| p.0[3] < ALPHA_THRESHOLD)
    } else {
        false
    };

    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("image");

    if is_transparent {
        let mut buf = Cursor::new(Vec::new());
        if img.write_to(&mut buf, ImageFormat::Png).is_ok() {
            return (format!("{stem}.png"), "image/png".into(), buf.into_inner());
        }
    } else {
        let rgb = img.to_rgb8();
        let mut buf = Cursor::new(Vec::new());
        let quality = settings.jpeg_quality.clamp(50, 100);
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, quality);
        if enc.encode_image(&rgb).is_ok() {
            return (format!("{stem}.jpg"), "image/jpeg".into(), buf.into_inner());
        }
    }

    let mime = mime_for_filename(filename).to_string();
    (filename.to_string(), mime, raw_bytes)
}

fn unique_clipboard_filename(ext: &str) -> String {
    let short_id = &uuid::Uuid::new_v4().simple().to_string()[..8];
    format!("clipboard-{short_id}.{ext}")
}

/// Read an image from the OS clipboard (supports Wayland `wl-paste` + cross-platform `arboard`).
pub fn read_clipboard_image() -> Option<(String, Vec<u8>)> {
    #[cfg(target_os = "linux")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Some(img) = read_wayland_clipboard_image() {
            return Some(img);
        }
    }

    let mut cb = arboard::Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    let rgba = image::RgbaImage::from_raw(
        img.width as u32,
        img.height as u32,
        img.bytes.into_owned(),
    )?;
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut out, ImageFormat::Png)
        .ok()?;
    Some((unique_clipboard_filename("png"), out.into_inner()))
}

#[cfg(target_os = "linux")]
fn read_wayland_clipboard_image() -> Option<(String, Vec<u8>)> {
    let list = std::process::Command::new("wl-paste")
        .arg("--list-types")
        .output()
        .ok()?;
    if !list.status.success() {
        return None;
    }
    let types = String::from_utf8_lossy(&list.stdout);
    let preferred = [
        ("image/gif", "gif"),
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/webp", "webp"),
    ];
    for (mime, ext) in preferred {
        if types.lines().any(|l| l.trim() == mime) {
            let out = std::process::Command::new("wl-paste")
                .args(["--type", mime])
                .output()
                .ok()?;
            if out.status.success() && !out.stdout.is_empty() {
                return Some((unique_clipboard_filename(ext), out.stdout));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_test_png() {
        let png = generate_test_png();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
    }
}
