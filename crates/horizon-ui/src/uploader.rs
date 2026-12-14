use fchat_storage::{ImageUploaderSettings, ShareXUploaderConfig};
use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, ImageFormat};
use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

const ALPHA_THRESHOLD: u8 = 30;
const CHUNK_SIZE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UploadPhase {
    Optimizing,
    Uploading,
    WaitingResponse,
    Error(String),
}

#[derive(Debug)]
pub struct ActiveUpload {
    pub id: u64,
    pub target_conv_key: String,
    pub is_test: bool,
    pub filename: String,
    pub provider_label: String,
    pub phase: UploadPhase,
    pub bytes_sent: Arc<AtomicU64>,
    pub total_bytes: Arc<AtomicU64>,
}

impl ActiveUpload {
    pub fn progress_fraction(&self) -> f32 {
        match self.phase {
            UploadPhase::Optimizing => 0.05,
            UploadPhase::Uploading => {
                let total = self.total_bytes.load(Ordering::Relaxed);
                let sent = self.bytes_sent.load(Ordering::Relaxed);
                if total == 0 {
                    0.1
                } else {
                    (sent as f32 / total as f32).clamp(0.05, 0.95)
                }
            }
            UploadPhase::WaitingResponse => 0.96,
            UploadPhase::Error(_) => 0.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompletedUpload {
    pub target_conv_key: String,
    pub url: String,
    pub wrap_in_url_tag: bool,
}

#[derive(Debug)]
enum UploadEvent {
    Phase {
        id: u64,
        phase: UploadPhase,
    },
    Finished {
        id: u64,
        result: Result<String, String>,
        wrap_in_url_tag: bool,
    },
}

pub struct ImageUploadManager {
    next_id: u64,
    pub uploads: Vec<ActiveUpload>,
    tx: mpsc::Sender<UploadEvent>,
    rx: mpsc::Receiver<UploadEvent>,
    pub last_test_result: Option<Result<String, String>>,
}

impl ImageUploadManager {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            next_id: 1,
            uploads: Vec::new(),
            tx,
            rx,
            last_test_result: None,
        }
    }

    pub fn active_provider_label(settings: &ImageUploaderSettings) -> String {
        match settings.active_provider.as_str() {
            "catbox" => "Catbox".into(),
            "imgchest" => "ImgChest".into(),
            other => other
                .strip_prefix("sharex:")
                .map(|s| s.to_string())
                .unwrap_or_else(|| other.to_string()),
        }
    }

    pub fn start_upload(
        &mut self,
        rt: &tokio::runtime::Handle,
        ctx: egui::Context,
        target_conv_key: String,
        filename: String,
        raw_bytes: Vec<u8>,
        settings: ImageUploaderSettings,
    ) -> u64 {
        self.spawn_upload_inner(rt, ctx, target_conv_key, false, filename, raw_bytes, settings)
    }

    pub fn start_test_upload(
        &mut self,
        rt: &tokio::runtime::Handle,
        ctx: egui::Context,
        mut settings: ImageUploaderSettings,
        provider_override: Option<String>,
    ) -> u64 {
        if let Some(p) = provider_override {
            settings.active_provider = p;
        }
        settings.optimize_images = false;
        self.last_test_result = None;
        let png = generate_test_png();
        self.spawn_upload_inner(
            rt,
            ctx,
            String::new(),
            true,
            "fchat-rs-test.png".into(),
            png,
            settings,
        )
    }

    fn spawn_upload_inner(
        &mut self,
        rt: &tokio::runtime::Handle,
        ctx: egui::Context,
        target_conv_key: String,
        is_test: bool,
        filename: String,
        raw_bytes: Vec<u8>,
        settings: ImageUploaderSettings,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;

        let provider_label = Self::active_provider_label(&settings);
        let bytes_sent = Arc::new(AtomicU64::new(0));
        let total_bytes = Arc::new(AtomicU64::new(raw_bytes.len() as u64));

        self.uploads.push(ActiveUpload {
            id,
            target_conv_key,
            is_test,
            filename: filename.clone(),
            provider_label,
            phase: UploadPhase::Optimizing,
            bytes_sent: Arc::clone(&bytes_sent),
            total_bytes: Arc::clone(&total_bytes),
        });

        let tx = self.tx.clone();
        let wrap_in_url_tag = settings.wrap_in_url_tag;
        rt.spawn(async move {
            let result = execute_upload(
                id,
                filename,
                raw_bytes,
                settings,
                bytes_sent,
                total_bytes,
                tx.clone(),
                ctx.clone(),
            )
            .await;
            let _ = tx.send(UploadEvent::Finished {
                id,
                result,
                wrap_in_url_tag,
            });
            ctx.request_repaint();
        });

        id
    }

    /// Poll background upload progress & return newly completed conversation uploads.
    pub fn poll(&mut self) -> Vec<CompletedUpload> {
        let mut completed = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                UploadEvent::Phase { id, phase } => {
                    if let Some(u) = self.uploads.iter_mut().find(|u| u.id == id) {
                        u.phase = phase;
                    }
                }
                UploadEvent::Finished {
                    id,
                    result,
                    wrap_in_url_tag,
                } => {
                    if let Some(idx) = self.uploads.iter().position(|u| u.id == id) {
                        let is_test = self.uploads[idx].is_test;
                        match result {
                            Ok(url) => {
                                if is_test {
                                    self.last_test_result = Some(Ok(url));
                                    self.uploads.remove(idx);
                                } else {
                                    let done = self.uploads.remove(idx);
                                    completed.push(CompletedUpload {
                                        target_conv_key: done.target_conv_key,
                                        url,
                                        wrap_in_url_tag,
                                    });
                                }
                            }
                            Err(err) => {
                                if is_test {
                                    self.last_test_result = Some(Err(err));
                                    self.uploads.remove(idx);
                                } else {
                                    self.uploads[idx].phase = UploadPhase::Error(err);
                                }
                            }
                        }
                    }
                }
            }
        }
        completed
    }

    pub fn dismiss(&mut self, id: u64) {
        self.uploads.retain(|u| u.id != id);
    }

    pub fn has_active_test(&self) -> bool {
        self.uploads.iter().any(|u| u.is_test)
    }
}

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

pub fn parse_sxcu(json_str: &str) -> Result<ShareXUploaderConfig, String> {
    let cfg: ShareXUploaderConfig =
        serde_json::from_str(json_str).map_err(|e| format!("Invalid .sxcu JSON: {e}"))?;
    if cfg.request_url.trim().is_empty() {
        return Err("Missing 'RequestURL' in .sxcu configuration.".into());
    }
    Ok(cfg)
}

fn generate_test_png() -> Vec<u8> {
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

pub fn build_multipart_body(
    boundary: &str,
    fields: &[(String, String)],
    file_field: &str,
    filename: &str,
    mime: &str,
    file_bytes: &[u8],
) -> Vec<u8> {
    let mut body = Vec::with_capacity(file_bytes.len() + 512);
    let safe_filename = filename.replace('"', "_").replace(['\r', '\n'], "");

    for (k, v) in fields {
        let safe_k = k.replace('"', "_").replace(['\r', '\n'], "");
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!("Content-Disposition: form-data; name=\"{safe_k}\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(v.as_bytes());
        body.extend_from_slice(b"\r\n");
    }

    let safe_file_field = file_field.replace('"', "_").replace(['\r', '\n'], "");
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"{safe_file_field}\"; filename=\"{safe_filename}\"\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(format!("Content-Type: {mime}\r\n\r\n").as_bytes());
    body.extend_from_slice(file_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}

struct ResolvedRequest {
    method: reqwest::Method,
    url: String,
    headers: BTreeMap<String, String>,
    fields: Vec<(String, String)>,
    file_form_name: String,
    url_pattern: String,
}

fn resolve_provider_request(settings: &ImageUploaderSettings) -> Result<ResolvedRequest, String> {
    match settings.active_provider.as_str() {
        "catbox" => {
            let mut fields = vec![("reqtype".to_string(), "fileupload".to_string())];
            if !settings.catbox_userhash.trim().is_empty() {
                fields.push((
                    "userhash".to_string(),
                    settings.catbox_userhash.trim().to_string(),
                ));
            }
            Ok(ResolvedRequest {
                method: reqwest::Method::POST,
                url: "https://catbox.moe/user/api.php".into(),
                headers: BTreeMap::new(),
                fields,
                file_form_name: "fileToUpload".into(),
                url_pattern: String::new(),
            })
        }
        "imgchest" => {
            let key = settings.imgchest_api_key.trim();
            if key.is_empty() {
                return Err("ImgChest API key is not configured in Settings -> Image Uploader.".into());
            }
            let mut headers = BTreeMap::new();
            headers.insert("Authorization".into(), format!("Bearer {key}"));
            Ok(ResolvedRequest {
                method: reqwest::Method::POST,
                url: "https://api.imgchest.com/v1/post".into(),
                headers,
                fields: Vec::new(),
                file_form_name: "images[]".into(),
                url_pattern: "$json:data.images[0].link$".into(),
            })
        }
        other => {
            let name = other.strip_prefix("sharex:").unwrap_or(other);
            let cfg = settings
                .sharex_uploaders
                .iter()
                .find(|u| u.display_name().eq_ignore_ascii_case(name) || u.request_url == name)
                .ok_or_else(|| format!("Custom ShareX uploader '{name}' not found."))?;
            if cfg.request_url.trim().is_empty() {
                return Err(format!("Uploader '{}' has an empty RequestURL.", cfg.display_name()));
            }
            let method = reqwest::Method::from_bytes(cfg.request_method.trim().to_uppercase().as_bytes())
                .unwrap_or(reqwest::Method::POST);
            let fields = cfg
                .arguments
                .iter()
                .map(|(k, v)| {
                    let s = match v {
                        serde_json::Value::Null => String::new(),
                        serde_json::Value::String(s) => s.clone(),
                        other => other.to_string(),
                    };
                    (k.clone(), s)
                })
                .collect();
            let file_form_name = if cfg.file_form_name.trim().is_empty() {
                "fileToUpload".to_string()
            } else {
                cfg.file_form_name.clone()
            };
            Ok(ResolvedRequest {
                method,
                url: cfg.request_url.trim().to_string(),
                headers: cfg.headers.clone(),
                fields,
                file_form_name,
                url_pattern: cfg.url_pattern.clone(),
            })
        }
    }
}

async fn execute_upload(
    id: u64,
    filename: String,
    raw_bytes: Vec<u8>,
    settings: ImageUploaderSettings,
    bytes_sent: Arc<AtomicU64>,
    total_bytes: Arc<AtomicU64>,
    tx: mpsc::Sender<UploadEvent>,
    ctx: egui::Context,
) -> Result<String, String> {
    let req_spec = resolve_provider_request(&settings)?;

    // 1. Optimize image off the async executor
    let opt_settings = settings.clone();
    let (final_name, mime, payload_bytes) = tokio::task::spawn_blocking(move || {
        optimize_image_bytes(&filename, raw_bytes, &opt_settings)
    })
    .await
    .map_err(|e| format!("Image optimization failed: {e}"))?;

    // 2. Build multipart/form-data payload
    let boundary = format!("----FChatRSUpload{}", uuid::Uuid::new_v4().simple());
    let multipart = build_multipart_body(
        &boundary,
        &req_spec.fields,
        &req_spec.file_form_name,
        &final_name,
        &mime,
        &payload_bytes,
    );
    let total_len = multipart.len() as u64;
    total_bytes.store(total_len, Ordering::Relaxed);
    bytes_sent.store(0, Ordering::Relaxed);

    let _ = tx.send(UploadEvent::Phase {
        id,
        phase: UploadPhase::Uploading,
    });
    ctx.request_repaint();

    // 3. Stream in 16 KiB chunks so the progress bar updates smoothly
    let chunks: Vec<Vec<u8>> = multipart.chunks(CHUNK_SIZE).map(|c| c.to_vec()).collect();
    let sent_counter = Arc::clone(&bytes_sent);
    let ctx_stream = ctx.clone();
    let tx_stream = tx.clone();
    let total_chunks = chunks.len();
    let stream = futures_util::stream::iter(chunks.into_iter().enumerate().map(
        move |(idx, chunk)| {
            sent_counter.fetch_add(chunk.len() as u64, Ordering::Relaxed);
            if idx + 1 >= total_chunks {
                let _ = tx_stream.send(UploadEvent::Phase {
                    id,
                    phase: UploadPhase::WaitingResponse,
                });
            }
            ctx_stream.request_repaint();
            Ok::<Vec<u8>, std::io::Error>(chunk)
        },
    ));

    let client = reqwest::Client::builder()
        .user_agent(format!("F-Chat-RS/{}", fchat_protocol::CLIENT_VERSION))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let mut req = client
        .request(req_spec.method, &req_spec.url)
        .header(
            reqwest::header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .header(reqwest::header::CONTENT_LENGTH, total_len)
        .body(reqwest::Body::wrap_stream(stream));

    for (k, v) in &req_spec.headers {
        req = req.header(k.as_str(), v.as_str());
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Upload request failed: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read server response: {e}"))?;

    if !status.is_success() {
        let preview: String = text.trim().chars().take(180).collect();
        return Err(format!("HTTP {}: {}", status.as_u16(), preview));
    }

    extract_sharex_url(&req_spec.url_pattern, &text)
}

fn lookup_json_path<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let normalized = path.replace('[', ".").replace(']', "");
    let mut cur = root;
    for part in normalized.split('.').filter(|p| !p.is_empty()) {
        match cur {
            serde_json::Value::Object(map) => {
                cur = map.get(part)?;
            }
            serde_json::Value::Array(arr) => {
                let idx: usize = part.parse().ok()?;
                cur = arr.get(idx)?;
            }
            _ => return None,
        }
    }
    Some(cur)
}

fn json_value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Extract the final URL from a host response using ShareX `$json:...$` / `{json:...}`
/// / `$response$` patterns, or falling back to a plain-text HTTP(S) response.
pub fn extract_sharex_url(url_pattern: &str, response_text: &str) -> Result<String, String> {
    let trimmed = response_text.trim();
    let pattern = url_pattern.trim();

    if !pattern.is_empty() {
        let mut result = pattern
            .replace("$response$", trimmed)
            .replace("{response}", trimmed);

        if result.contains("$json:") || result.contains("{json:") {
            let parsed: serde_json::Value = serde_json::from_str(trimmed)
                .map_err(|e| format!("Expected JSON response for URL pattern '{pattern}': {e}"))?;

            // Replace $json:...$ tokens
            while let Some(start) = result.find("$json:") {
                let rest = &result[start + 6..];
                let Some(end_rel) = rest.find('$') else {
                    break;
                };
                let path = &rest[..end_rel];
                let val = lookup_json_path(&parsed, path)
                    .ok_or_else(|| format!("JSON path '{path}' not found in response"))?;
                let replacement = json_value_to_string(val);
                result.replace_range(start..start + 6 + end_rel + 1, &replacement);
            }

            // Replace {json:...} tokens
            while let Some(start) = result.find("{json:") {
                let rest = &result[start + 6..];
                let Some(end_rel) = rest.find('}') else {
                    break;
                };
                let path = &rest[..end_rel];
                let val = lookup_json_path(&parsed, path)
                    .ok_or_else(|| format!("JSON path '{path}' not found in response"))?;
                let replacement = json_value_to_string(val);
                result.replace_range(start..start + 6 + end_rel + 1, &replacement);
            }
        }

        let final_url = result.trim();
        if final_url.starts_with("http://") || final_url.starts_with("https://") {
            return Ok(final_url.to_string());
        }
        return Err(format!("Resolved URL '{final_url}' does not start with http(s)://"));
    }

    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }

    Err(format!(
        "Uploader returned unexpected response: {}",
        trimmed.chars().take(160).collect::<String>()
    ))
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
    Some(("clipboard.png".into(), out.into_inner()))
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
        ("image/gif", "clipboard.gif"),
        ("image/png", "clipboard.png"),
        ("image/jpeg", "clipboard.jpg"),
        ("image/webp", "clipboard.webp"),
    ];
    for (mime, fname) in preferred {
        if types.lines().any(|l| l.trim() == mime) {
            let out = std::process::Command::new("wl-paste")
                .args(["--type", mime])
                .output()
                .ok()?;
            if out.status.success() && !out.stdout.is_empty() {
                return Some((fname.into(), out.stdout));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sxcu_and_extract_json_patterns() {
        let sxcu = r#"{
            "Version": "15.0.0",
            "Name": "ImgChest Custom",
            "DestinationType": "ImageUploader",
            "RequestMethod": "POST",
            "RequestURL": "https://api.imgchest.com/v1/post",
            "Headers": { "Authorization": "Bearer secret" },
            "Arguments": { "privacy": "hidden", "empty_arg": null },
            "FileFormName": "images[]",
            "URL": "$json:data.images[0].link$"
        }"#;
        let cfg = parse_sxcu(sxcu).expect("parse sxcu");
        assert_eq!(cfg.display_name(), "ImgChest Custom");
        assert_eq!(cfg.file_form_name, "images[]");

        let resp = r#"{"data":{"images":[{"link":"https://cdn.imgchest.com/files/abc123.png"}]}}"#;
        let url = extract_sharex_url(&cfg.url_pattern, resp).expect("extract $json");
        assert_eq!(url, "https://cdn.imgchest.com/files/abc123.png");

        let brace = extract_sharex_url("{json:data.images[0].link}", resp).expect("extract {json}");
        assert_eq!(brace, "https://cdn.imgchest.com/files/abc123.png");

        let plain = extract_sharex_url("", "https://files.catbox.moe/xyz987.jpg\n").expect("plain");
        assert_eq!(plain, "https://files.catbox.moe/xyz987.jpg");
    }

    #[test]
    fn test_multipart_and_test_png() {
        let png = generate_test_png();
        assert!(png.starts_with(&[0x89, b'P', b'N', b'G']));
        let body = build_multipart_body(
            "BOUND",
            &[("reqtype".into(), "fileupload".into())],
            "fileToUpload",
            "test.png",
            "image/png",
            &png,
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("--BOUND\r\n"));
        assert!(text.contains("name=\"reqtype\""));
        assert!(text.contains("filename=\"test.png\""));
        assert!(text.contains("--BOUND--\r\n"));
    }
}
