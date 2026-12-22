pub mod image_prep;
pub mod sxcu;

pub use image_prep::{is_supported_image_path, read_clipboard_image};
pub use sxcu::{build_multipart_body, parse_sxcu};

use fchat_storage::ImageUploaderSettings;
use image_prep::{generate_test_png, optimize_image_bytes};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use sxcu::{
    build_form_urlencoded_body, build_request_url, expand_request_template, expand_response_url,
    json_value_to_string, ShareXBodyType, SxcuTemplateContext,
};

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
            "feather-test.png".into(),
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

struct ResolvedRequest {
    method: reqwest::Method,
    url: String,
    headers: BTreeMap<String, String>,
    body_type: ShareXBodyType,
    fields: Vec<(String, String)>,
    file_form_name: String,
    raw_data: String,
    url_pattern: String,
}

fn resolve_provider_request(
    settings: &ImageUploaderSettings,
    tpl_ctx: &SxcuTemplateContext,
) -> Result<ResolvedRequest, String> {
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
                body_type: ShareXBodyType::MultipartFormData,
                fields,
                file_form_name: "fileToUpload".into(),
                raw_data: String::new(),
                url_pattern: String::new(),
            })
        }
        "imgchest" => {
            let key = settings.imgchest_api_key.trim();
            if key.is_empty() {
                return Err(
                    "ImgChest API key is not configured in Settings -> Image Uploader.".into(),
                );
            }
            let mut headers = BTreeMap::new();
            headers.insert("Authorization".into(), format!("Bearer {key}"));
            Ok(ResolvedRequest {
                method: reqwest::Method::POST,
                url: "https://api.imgchest.com/v1/post".into(),
                headers,
                body_type: ShareXBodyType::MultipartFormData,
                fields: Vec::new(),
                file_form_name: "images[]".into(),
                raw_data: String::new(),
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
                return Err(format!(
                    "Uploader '{}' has an empty RequestURL.",
                    cfg.display_name()
                ));
            }
            let method =
                reqwest::Method::from_bytes(cfg.request_method.trim().to_uppercase().as_bytes())
                    .unwrap_or(reqwest::Method::POST);
            let body_type = ShareXBodyType::from_config(&cfg.body, &method, &cfg.headers);
            let url = build_request_url(&cfg.request_url, &cfg.parameters, tpl_ctx);
            let headers = cfg
                .headers
                .iter()
                .map(|(k, v)| (k.clone(), expand_request_template(v, tpl_ctx, false)))
                .collect();
            let fields = cfg
                .arguments
                .iter()
                .map(|(k, v)| {
                    let s = json_value_to_string(v);
                    (k.clone(), expand_request_template(&s, tpl_ctx, false))
                })
                .collect();
            let file_form_name = if cfg.file_form_name.trim().is_empty() {
                "fileToUpload".to_string()
            } else {
                cfg.file_form_name.clone()
            };
            let raw_data = if cfg.data.is_empty() {
                String::new()
            } else {
                expand_request_template(&cfg.data, tpl_ctx, false)
            };
            Ok(ResolvedRequest {
                method,
                url,
                headers,
                body_type,
                fields,
                file_form_name,
                raw_data,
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
    // 1. Optimize image off the async executor
    let opt_settings = settings.clone();
    let (final_name, mime, payload_bytes) = tokio::task::spawn_blocking(move || {
        optimize_image_bytes(&filename, raw_bytes, &opt_settings)
    })
    .await
    .map_err(|e| format!("Image optimization failed: {e}"))?;

    // 2. Resolve provider request & expand ShareX templates using the final filename
    let tpl_ctx = SxcuTemplateContext::new(&final_name, &mime);
    let req_spec = resolve_provider_request(&settings, &tpl_ctx)?;

    // 3. Build request body according to ShareX Body mode
    let (body_bytes, default_content_type): (Vec<u8>, Option<String>) = match req_spec.body_type {
        ShareXBodyType::MultipartFormData => {
            let boundary = format!("----FeatherUpload{}", uuid::Uuid::new_v4().simple());
            let multipart = build_multipart_body(
                &boundary,
                &req_spec.fields,
                &req_spec.file_form_name,
                &final_name,
                &mime,
                &payload_bytes,
            );
            (
                multipart,
                Some(format!("multipart/form-data; boundary={boundary}")),
            )
        }
        ShareXBodyType::Binary => (payload_bytes, Some(mime.clone())),
        ShareXBodyType::FormURLEncoded => (
            build_form_urlencoded_body(&req_spec.fields),
            Some("application/x-www-form-urlencoded".into()),
        ),
        ShareXBodyType::Json => {
            let bytes = if !req_spec.raw_data.is_empty() {
                req_spec.raw_data.into_bytes()
            } else {
                let map: serde_json::Map<String, serde_json::Value> = req_spec
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), serde_json::Value::String(v.clone())))
                    .collect();
                serde_json::to_vec(&map).unwrap_or_default()
            };
            (bytes, Some("application/json".into()))
        }
        ShareXBodyType::None => (Vec::new(), None),
    };

    let total_len = body_bytes.len() as u64;
    total_bytes.store(total_len, Ordering::Relaxed);
    bytes_sent.store(0, Ordering::Relaxed);

    let _ = tx.send(UploadEvent::Phase {
        id,
        phase: UploadPhase::Uploading,
    });
    ctx.request_repaint();

    // 4. Stream in 16 KiB chunks so the progress bar updates smoothly
    let chunks: Vec<Vec<u8>> = if body_bytes.is_empty() {
        Vec::new()
    } else {
        body_bytes.chunks(CHUNK_SIZE).map(|c| c.to_vec()).collect()
    };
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
        .user_agent(format!("Feather/{}", fchat_protocol::CLIENT_VERSION))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let has_custom_content_type = req_spec
        .headers
        .keys()
        .any(|k| k.eq_ignore_ascii_case("content-type"));

    let mut req = client
        .request(req_spec.method, &req_spec.url)
        .header(reqwest::header::CONTENT_LENGTH, total_len);

    if !has_custom_content_type {
        if let Some(ct) = default_content_type {
            req = req.header(reqwest::header::CONTENT_TYPE, ct);
        }
    }

    for (k, v) in &req_spec.headers {
        req = req.header(k.as_str(), v.as_str());
    }

    let req = req.body(reqwest::Body::wrap_stream(stream));

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Upload request failed: {e}"))?;
    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Failed to read server response: {e}"))?;

    if !status.is_success() {
        let preview: String = text.trim().chars().take(180).collect();
        return Err(format!("HTTP {}: {}", status.as_u16(), preview));
    }

    expand_response_url(&req_spec.url_pattern, &text, &resp_headers, &tpl_ctx)
}
