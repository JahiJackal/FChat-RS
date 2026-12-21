//! Custom Visualiser presets (PNG & SVG import, caching, Settings UI)
//! and Share-to-Clipboard stage image capture.

use crate::fonts::bold_font_family;
use crate::modals::{ModalAction, ModalStates};
use crate::svg_silhouettes::rasterize_svg_document;
use crate::theme::ThemePalette;
use crate::visualiser::preset_cache::{
    get_or_load_local_preview, get_or_load_preset, invalidate_preset_texture, PresetTexLookup,
};
use egui::{Color32, ColorImage, Pos2, Rect, RichText, Stroke, Vec2};
use fchat_storage::{default_data_dir, CustomVisualiserPreset, GeneralSettings};
use image::{DynamicImage, RgbaImage};
use std::borrow::Cow;
use std::collections::HashMap;
#[cfg(target_os = "linux")]
use std::io::Cursor;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetHeightUnit {
    Cm,
    Meters,
    Inches,
    Feet,
}

impl PresetHeightUnit {
    pub const ALL: [Self; 4] = [Self::Cm, Self::Meters, Self::Inches, Self::Feet];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cm => "cm",
            Self::Meters => "m",
            Self::Inches => "in",
            Self::Feet => "ft",
        }
    }

    pub fn to_cm(self, value: f64) -> f64 {
        match self {
            Self::Cm => value,
            Self::Meters => value * 100.0,
            Self::Inches => value * 2.54,
            Self::Feet => value * 30.48,
        }
    }
}

pub struct VisualiserPresetDraft {
    pub name: String,
    pub height_str: String,
    pub unit: PresetHeightUnit,
    pub picked_path: Option<PathBuf>,
    pub source_url_input: String,
    /// Per-preset inline URL edit buffers in Settings → Visualiser (keyed by preset ID).
    pub editing_urls: HashMap<String, String>,
    pub status: Option<(String, bool)>,
}

impl Default for VisualiserPresetDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            height_str: "170".to_string(),
            unit: PresetHeightUnit::Cm,
            picked_path: None,
            source_url_input: String::new(),
            editing_urls: HashMap::new(),
            status: None,
        }
    }
}

/// Format a shareable `[url=...]Visualiser: <size>[/url]` BBCode tag for a real image URL
/// and height in cm. Returns `None` if `url` is not a valid `http://` or `https://` URL.
pub fn format_visualiser_bbcode(url: &str, height_cm: f64) -> Option<String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }
    let clean_size = if height_cm >= 100.0 {
        let m = (height_cm / 100.0).floor() as u64;
        let rem_cm = (height_cm - (m as f64) * 100.0).round() as u64;
        if rem_cm == 0 {
            format!("{m}m")
        } else if rem_cm >= 100 {
            format!("{}m", m + 1)
        } else {
            format!("{m}m{rem_cm:02}cm")
        }
    } else if (height_cm - height_cm.round()).abs() < 0.05 {
        format!("{}cm", height_cm.round() as u64)
    } else {
        format!("{height_cm:.1}cm")
    };
    Some(format!("[url={trimmed}]Visualiser: {clean_size}[/url]"))
}

/// Format a shareable `[url=...]Visualiser: <size>[/url]` BBCode tag for a custom preset.
/// Returns `None` if the preset has no saved `source_url`.
pub fn format_preset_bbcode(preset: &CustomVisualiserPreset) -> Option<String> {
    let url = preset.source_url.as_deref()?;
    format_visualiser_bbcode(url, preset.height_cm)
}

pub fn presets_storage_dir() -> PathBuf {
    default_data_dir().join("visualiser_presets")
}

/// Validate and decode a user-supplied `.png` or `.svg` file into an `egui::ColorImage`.
/// PNGs have fully-transparent border margins auto-trimmed so their visual height matches
/// the configured measurement accurately.
pub fn load_preset_color_image(path: &Path) -> Result<ColorImage, String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "svg" {
        let svg_text =
            std::fs::read_to_string(path).map_err(|e| format!("Failed to read SVG: {e}"))?;
        let ink = Color32::from_rgb(18, 20, 26);
        return rasterize_svg_document(&svg_text, 384, ink);
    }

    let raw = std::fs::read(path).map_err(|e| format!("Failed to read image: {e}"))?;
    decode_preset_bytes(&raw, &ext)
}

/// Decode raw image bytes (PNG/WebP/JPEG/GIF/SVG) into an `egui::ColorImage`
/// with transparent margins auto-trimmed for accurate height scaling.
pub fn decode_preset_bytes(raw: &[u8], ext_hint: &str) -> Result<ColorImage, String> {
    let looks_svg = ext_hint.eq_ignore_ascii_case("svg")
        || std::str::from_utf8(&raw[..raw.len().min(512)])
            .ok()
            .is_some_and(|s| s.to_ascii_lowercase().contains("<svg"));

    if looks_svg {
        let svg_text = std::str::from_utf8(raw)
            .map_err(|e| format!("Invalid UTF-8 in SVG: {e}"))?;
        let ink = Color32::from_rgb(18, 20, 26);
        return rasterize_svg_document(svg_text, 384, ink);
    }

    let decoded =
        image::load_from_memory(raw).map_err(|e| format!("Invalid image file: {e}"))?;
    let rgba = decoded.to_rgba8();
    let trimmed = trim_transparent_borders(&rgba);
    // Downscale very large images so GPU texture uploads stay fast and crisp
    let final_rgba = if trimmed.height() > 768 || trimmed.width() > 768 {
        DynamicImage::ImageRgba8(trimmed)
            .resize(768, 768, image::imageops::FilterType::Lanczos3)
            .to_rgba8()
    } else {
        trimmed
    };
    let size = [final_rgba.width() as usize, final_rgba.height() as usize];
    Ok(ColorImage::from_rgba_unmultiplied(
        size,
        final_rgba.as_raw(),
    ))
}

pub struct DownloadedRemotePreset {
    pub image: ColorImage,
}

/// Fetch a remote image URL (PNG/WebP/JPG/GIF/SVG) on a background thread and decode it
/// for on-demand display in the Visualiser.
pub fn spawn_remote_preset_fetch(
    url: String,
    ctx: egui::Context,
) -> std::sync::mpsc::Receiver<Result<DownloadedRemotePreset, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let res = (|| -> Result<DownloadedRemotePreset, String> {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| format!("Runtime init failed: {e}"))?;
            rt.block_on(async move {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(20))
                    .user_agent("Feather")
                    .build()
                    .map_err(|e| format!("HTTP client error: {e}"))?;
                let resp = client
                    .get(&url)
                    .send()
                    .await
                    .map_err(|e| format!("Download failed: {e}"))?;
                if !resp.status().is_success() {
                    return Err(format!("Server returned HTTP {}", resp.status()));
                }
                let content_type = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let bytes = resp
                    .bytes()
                    .await
                    .map_err(|e| format!("Failed reading image body: {e}"))?;
                if bytes.len() > 20 * 1024 * 1024 {
                    return Err("Image is too large (> 20 MB).".into());
                }
                let url_path = url.split('?').next().unwrap_or(&url);
                let url_ext = Path::new(url_path)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let ext = if content_type.contains("svg") || url_ext == "svg" {
                    "svg".to_string()
                } else if content_type.contains("webp") || url_ext == "webp" {
                    "webp".to_string()
                } else if content_type.contains("jpeg") || content_type.contains("jpg") || url_ext == "jpg" || url_ext == "jpeg" {
                    "jpg".to_string()
                } else {
                    "png".to_string()
                };
                let image = decode_preset_bytes(&bytes, &ext)?;
                Ok(DownloadedRemotePreset { image })
            })
        })();
        let _ = tx.send(res);
        ctx.request_repaint();
    });
    rx
}

/// Trim fully-transparent (alpha <= 8) margins from an RGBA image so silhouettes sit cleanly
/// on the ground line and span their exact configured height.
pub fn trim_transparent_borders(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;
    for y in 0..h {
        for x in 0..w {
            if img.get_pixel(x, y)[3] > 8 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return img.clone();
    }
    let cw = (max_x - min_x + 1).max(1);
    let ch = (max_y - min_y + 1).max(1);
    if cw == w && ch == h {
        return img.clone();
    }
    image::imageops::crop_imm(img, min_x, min_y, cw, ch).to_image()
}

/// Copy a validated PNG or SVG file into `<data_dir>/visualiser_presets/<id>.<ext>`.
pub fn import_preset_image(source: &Path) -> Result<(String, PathBuf), String> {
    // Validate that we can actually decode/rasterize it before copying
    let _ = load_preset_color_image(source)?;

    let ext = source
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "png" | "svg" | "webp" | "jpg" | "jpeg"))
        .unwrap_or_else(|| "png".to_string());

    let dir = presets_storage_dir();
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Failed to create presets directory: {e}"))?;
    let id = Uuid::new_v4().to_string();
    let dest = dir.join(format!("{id}.{ext}"));
    std::fs::copy(source, &dest).map_err(|e| format!("Failed to copy preset file: {e}"))?;
    Ok((id, dest))
}

pub fn delete_preset_file_if_managed(path: &Path) {
    if path.as_os_str().is_empty() {
        return;
    }
    let dir = presets_storage_dir();
    if path.starts_with(&dir) {
        let _ = std::fs::remove_file(path);
    }
}

/// Crop a full-window screenshot `ColorImage` to a logical `egui::Rect`.
pub fn crop_color_image(
    full: &ColorImage,
    rect: Rect,
    pixels_per_point: f32,
) -> Option<ColorImage> {
    let fw = full.size[0];
    let fh = full.size[1];
    if fw == 0 || fh == 0 || pixels_per_point <= 0.0 {
        return None;
    }
    let x0 = ((rect.min.x * pixels_per_point).round().max(0.0) as usize).min(fw.saturating_sub(1));
    let y0 = ((rect.min.y * pixels_per_point).round().max(0.0) as usize).min(fh.saturating_sub(1));
    let x1 = ((rect.max.x * pixels_per_point).round().max(0.0) as usize).min(fw);
    let y1 = ((rect.max.y * pixels_per_point).round().max(0.0) as usize).min(fh);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let cw = x1 - x0;
    let ch = y1 - y0;
    let mut pixels = Vec::with_capacity(cw * ch);
    for y in y0..y1 {
        let row = y * fw;
        pixels.extend_from_slice(&full.pixels[row + x0..row + x1]);
    }
    Some(ColorImage {
        size: [cw, ch],
        pixels,
    })
}

/// Save an `egui::ColorImage` to the OS clipboard as an image.
/// Uses `wl-copy` on Wayland and `xclip` on X11 when available so the image persists in the
/// clipboard even after the modal/window loses focus, falling back to `arboard` cross-platform.
pub fn copy_color_image_to_clipboard(img: &ColorImage) -> Result<(), String> {
    let w = img.size[0];
    let h = img.size[1];
    if w == 0 || h == 0 {
        return Err("Captured image is empty.".into());
    }
    let mut rgba_bytes = Vec::with_capacity(w * h * 4);
    for c in &img.pixels {
        rgba_bytes.extend_from_slice(&c.to_srgba_unmultiplied());
    }

    #[cfg(target_os = "linux")]
    {
        if let Ok(png_bytes) = encode_rgba_png(w as u32, h as u32, &rgba_bytes) {
            if std::env::var_os("WAYLAND_DISPLAY").is_some()
                && write_stdin_to_cmd("wl-copy", &["--type", "image/png"], &png_bytes).is_ok()
            {
                return Ok(());
            }
            if write_stdin_to_cmd(
                "xclip",
                &["-selection", "clipboard", "-t", "image/png", "-i"],
                &png_bytes,
            )
            .is_ok()
            {
                return Ok(());
            }
        }
    }

    let mut cb = arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    cb.set_image(arboard::ImageData {
        width: w,
        height: h,
        bytes: Cow::Borrowed(&rgba_bytes),
    })
    .map_err(|e| format!("Failed to copy image to clipboard: {e}"))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let buf = RgbaImage::from_raw(w, h, rgba.to_vec())
        .ok_or_else(|| "Invalid RGBA buffer size".to_string())?;
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(buf)
        .write_to(&mut out, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out.into_inner())
}

#[cfg(target_os = "linux")]
fn write_stdin_to_cmd(program: &str, args: &[&str], bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to spawn {program}: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(bytes)
            .map_err(|e| format!("Failed to write to {program}: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with status {status}"))
    }
}

/// Render the **Visualiser** tab inside Settings (`settings_tab == 5`).
pub fn render_visualiser_settings_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.label(
        RichText::new(
            "Add your own custom silhouettes or sprites (PNG or SVG) with real-world heights \
             to compare against or use as your measurement shape in the Visualiser.",
        )
        .small()
        .color(palette.text_muted),
    );
    ui.add_space(8.0);

    // ─── ADD NEW PRESET CARD ───────────────────────────────────────────────
    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.label(
                RichText::new("Add Custom Preset")
                    .family(bold_font_family())
                    .color(palette.text_primary),
            );
            ui.add_space(6.0);

            let draft = &mut modals.vis_preset_draft;

            ui.horizontal(|ui| {
                ui.label("Name:");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.name)
                        .desired_width(220.0)
                        .hint_text("e.g. My Character, Coffee Mug, Dragon"),
                );
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Height:");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.height_str)
                        .desired_width(90.0)
                        .hint_text("170"),
                );
                egui::ComboBox::from_id_salt("vis_preset_unit_cb")
                    .selected_text(draft.unit.label())
                    .width(64.0)
                    .show_ui(ui, |ui| {
                        for u in PresetHeightUnit::ALL {
                            ui.selectable_value(&mut draft.unit, u, u.label());
                        }
                    });
                if let Ok(v) = draft.height_str.trim().parse::<f64>() {
                    if v > 0.0 && v.is_finite() {
                        let cm = draft.unit.to_cm(v);
                        ui.label(
                            RichText::new(format!("= {:.1} cm", cm))
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Image URL:");
                ui.add(
                    egui::TextEdit::singleline(&mut draft.source_url_input)
                        .desired_width(270.0)
                        .hint_text("https://... (loads on demand & enables Copy BBCode)"),
                );
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.button("Or Choose Local PNG/SVG...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Choose Preset Image (PNG or SVG)")
                        .add_filter("PNG or SVG Images", &["png", "svg"])
                        .pick_file()
                    {
                        if draft.name.trim().is_empty() {
                            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                                draft.name = stem.replace(['_', '-'], " ");
                            }
                        }
                        draft.picked_path = Some(path);
                        draft.status = None;
                    }
                }

                if let Some(ref p) = draft.picked_path {
                    let fname = p
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Selected file");
                    ui.label(RichText::new(fname).small().color(palette.accent_hover));
                    if ui.small_button("×").on_hover_text("Clear local file").clicked() {
                        draft.picked_path = None;
                    }
                } else {
                    ui.label(
                        RichText::new("Optional if Image URL is set")
                            .small()
                            .color(palette.text_muted),
                    );
                }
            });

            // Live preview thumbnail if a local file is chosen
            if let Some(ref p) = draft.picked_path {
                ui.add_space(6.0);
                if let Some((tex, aspect)) = get_or_load_local_preview(ui.ctx(), p) {
                    let prev_h = 64.0_f32;
                    let prev_w = (prev_h * aspect).clamp(16.0, 120.0);
                    egui::Frame::new()
                        .fill(Color32::from_rgb(250, 250, 252))
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(prev_w, prev_h), egui::Sense::hover());
                            ui.painter().image(
                                tex.id(),
                                rect,
                                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                Color32::WHITE,
                            );
                        });
                } else {
                    ui.label(
                        RichText::new("Could not preview this file — make sure it is a valid PNG or SVG.")
                            .small()
                            .color(Color32::from_rgb(235, 95, 95)),
                    );
                }
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ Add Preset").strong().color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    let name = draft.name.trim().to_string();
                    let parsed_h = draft.height_str.trim().parse::<f64>().ok();
                    let url_trimmed = draft.source_url_input.trim();
                    let valid_url = if url_trimmed.is_empty() {
                        None
                    } else if url_trimmed.starts_with("http://")
                        || url_trimmed.starts_with("https://")
                    {
                        Some(url_trimmed.to_string())
                    } else {
                        draft.status = Some((
                            "Image URL must start with http:// or https://.".into(),
                            true,
                        ));
                        return;
                    };

                    if name.is_empty() {
                        draft.status = Some(("Please enter a preset name.".into(), true));
                    } else if parsed_h.map(|v| !v.is_finite() || v <= 0.0).unwrap_or(true) {
                        draft.status =
                            Some(("Please enter a valid positive height.".into(), true));
                    } else if let Some(ref src) = draft.picked_path {
                        let height_cm = draft.unit.to_cm(parsed_h.unwrap()).max(0.1);
                        match import_preset_image(src) {
                            Ok((id, dest)) => {
                                general.custom_visualiser_presets.push(CustomVisualiserPreset {
                                    id,
                                    name: name.clone(),
                                    height_cm,
                                    image_path: dest,
                                    source_url: valid_url,
                                });
                                actions.push(ModalAction::SaveGeneralSettings);
                                draft.name.clear();
                                draft.picked_path = None;
                                draft.source_url_input.clear();
                                draft.status =
                                    Some((format!("Added preset \"{name}\"."), false));
                            }
                            Err(e) => {
                                draft.status = Some((e, true));
                            }
                        }
                    } else if let Some(url) = valid_url {
                        let height_cm = draft.unit.to_cm(parsed_h.unwrap()).max(0.1);
                        general.custom_visualiser_presets.push(CustomVisualiserPreset {
                            id: Uuid::new_v4().to_string(),
                            name: name.clone(),
                            height_cm,
                            image_path: PathBuf::new(),
                            source_url: Some(url),
                        });
                        actions.push(ModalAction::SaveGeneralSettings);
                        draft.name.clear();
                        draft.source_url_input.clear();
                        draft.status = Some((format!("Added URL preset \"{name}\"."), false));
                    } else {
                        draft.status = Some((
                            "Please enter an Image URL or choose a PNG/SVG file.".into(),
                            true,
                        ));
                    }
                }

                if let Some((ref msg, is_err)) = draft.status {
                    let col = if is_err {
                        Color32::from_rgb(235, 95, 95)
                    } else {
                        Color32::from_rgb(90, 210, 130)
                    };
                    ui.label(RichText::new(msg).small().color(col));
                }
            });
        });

    ui.add_space(12.0);
    ui.label(
        RichText::new(format!(
            "Saved Custom Presets ({})",
            general.custom_visualiser_presets.len()
        ))
        .family(bold_font_family())
        .color(palette.text_primary),
    );
    ui.add_space(4.0);

    if general.custom_visualiser_presets.is_empty() {
        ui.label(
            RichText::new("No custom presets added yet.")
                .small()
                .color(palette.text_muted),
        );
    } else {
        let mut remove_idx: Option<usize> = None;
        let mut update_url: Option<(usize, Option<String>)> = None;
        for (idx, preset) in general.custom_visualiser_presets.iter().enumerate() {
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Thumbnail box on white backdrop (loaded on demand)
                        let box_size = Vec2::new(40.0, 40.0);
                        let (thumb_rect, _) =
                            ui.allocate_exact_size(box_size, egui::Sense::hover());
                        ui.painter().rect_filled(
                            thumb_rect,
                            4.0,
                            Color32::from_rgb(250, 250, 252),
                        );
                        match get_or_load_preset(ui.ctx(), preset) {
                            PresetTexLookup::Ready(tex, aspect) => {
                                let inner = thumb_rect.shrink(3.0);
                                let (dw, dh) = if aspect >= 1.0 {
                                    (inner.width(), inner.width() / aspect)
                                } else {
                                    (inner.height() * aspect, inner.height())
                                };
                                let img_rect =
                                    Rect::from_center_size(inner.center(), Vec2::new(dw, dh));
                                ui.painter().image(
                                    tex.id(),
                                    img_rect,
                                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            }
                            PresetTexLookup::Loading => {
                                ui.put(thumb_rect, egui::Spinner::new().size(16.0));
                            }
                            PresetTexLookup::Unavailable => {}
                        }

                        ui.add_space(6.0);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&preset.name)
                                    .family(bold_font_family())
                                    .color(palette.text_primary),
                            );
                            let source_badge = if preset.image_path.as_os_str().is_empty() {
                                "URL".to_string()
                            } else {
                                preset
                                    .image_path
                                    .extension()
                                    .and_then(|e| e.to_str())
                                    .unwrap_or("IMG")
                                    .to_ascii_uppercase()
                            };
                            let inches = preset.height_cm / 2.54;
                            let imp = if inches >= 12.0 {
                                let ft = (inches / 12.0).floor() as u64;
                                let rem = inches - (ft as f64) * 12.0;
                                format!("{ft}'{rem:.1}\"")
                            } else {
                                format!("{inches:.1}\"")
                            };
                            ui.label(
                                RichText::new(format!(
                                    "{:.1} cm ({imp}) • {source_badge}",
                                    preset.height_cm
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Delete")
                                            .small()
                                            .color(Color32::from_rgb(240, 100, 100)),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .clicked()
                            {
                                remove_idx = Some(idx);
                            }
                            let bb_opt = format_preset_bbcode(preset);
                            let has_url = bb_opt.is_some();
                            let tip = match &bb_opt {
                                Some(bb) => format!("Copy BBCode to share: {bb}"),
                                None => "Set an Image URL below to copy shareable BBCode."
                                    .to_string(),
                            };
                            if ui
                                .add_enabled(has_url, egui::Button::new(RichText::new("Copy BBCode").small()))
                                .on_hover_text(tip)
                                .on_disabled_hover_text(
                                    "Set an Image URL below to copy shareable BBCode.",
                                )
                                .clicked()
                            {
                                if let Some(bb) = bb_opt {
                                    ui.ctx().copy_text(bb);
                                    modals.vis_preset_draft.status = Some((
                                        format!("Copied BBCode for \"{}\".", preset.name),
                                        false,
                                    ));
                                }
                            }
                        });
                    });

                    // Inline editable Image URL row so older presets or local presets can save their URL
                    ui.add_space(4.0);
                    let edit_buf = modals
                        .vis_preset_draft
                        .editing_urls
                        .entry(preset.id.clone())
                        .or_insert_with(|| preset.source_url.clone().unwrap_or_default());
                    let saved_url = preset.source_url.as_deref().unwrap_or("");
                    let is_dirty = edit_buf.trim() != saved_url;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("URL:").small().color(palette.text_muted));
                        let resp = ui.add(
                            egui::TextEdit::singleline(edit_buf)
                                .desired_width((ui.available_width() - 78.0).max(120.0))
                                .hint_text("https://... (required for Copy BBCode)"),
                        );
                        let enter_pressed =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (is_dirty && ui.small_button("Save URL").clicked())
                            || (is_dirty && enter_pressed)
                        {
                            let t = edit_buf.trim();
                            if t.is_empty() {
                                update_url = Some((idx, None));
                            } else if t.starts_with("http://") || t.starts_with("https://") {
                                update_url = Some((idx, Some(t.to_string())));
                            } else {
                                modals.vis_preset_draft.status = Some((
                                    "Image URL must start with http:// or https://.".into(),
                                    true,
                                ));
                            }
                        }
                    });
                });
            ui.add_space(4.0);
        }

        if let Some((idx, new_url)) = update_url {
            if let Some(preset) = general.custom_visualiser_presets.get_mut(idx) {
                let id = preset.id.clone();
                let name = preset.name.clone();
                preset.source_url = new_url;
                invalidate_preset_texture(ui.ctx(), &id);
                actions.push(ModalAction::SaveGeneralSettings);
                modals.vis_preset_draft.status =
                    Some((format!("Updated Image URL for \"{name}\"."), false));
            }
        }

        if let Some(idx) = remove_idx {
            let removed = general.custom_visualiser_presets.remove(idx);
            modals.vis_preset_draft.editing_urls.remove(&removed.id);
            invalidate_preset_texture(ui.ctx(), &removed.id);
            delete_preset_file_if_managed(&removed.image_path);
            actions.push(ModalAction::SaveGeneralSettings);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_svg_document_with_shapes_and_arcs_rasterizes() {
        let svg = r##"
            <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
                <circle cx="50" cy="20" r="14" fill="#000"/>
                <rect x="35" y="36" width="30" height="44"/>
                <path d="M 35 80 A 15 15 0 0 0 65 80 Z"/>
            </svg>
        "##;
        let img = rasterize_svg_document(svg, 128, Color32::BLACK).expect("should rasterize");
        assert_eq!(img.size[1], 128);
        assert!(img.size[0] >= 32);
        let filled = img.pixels.iter().filter(|c| c.a() > 128).count();
        assert!(filled > 400, "expected filled pixels, got {filled}");
    }

    #[test]
    fn test_trim_transparent_borders() {
        let mut img = RgbaImage::from_pixel(20, 20, image::Rgba([0, 0, 0, 0]));
        for y in 5..15 {
            for x in 4..12 {
                img.put_pixel(x, y, image::Rgba([10, 20, 30, 255]));
            }
        }
        let trimmed = trim_transparent_borders(&img);
        assert_eq!(trimmed.dimensions(), (8, 10));
    }

    #[test]
    fn test_crop_color_image() {
        let full = ColorImage::new([100, 80], Color32::WHITE);
        let rect = Rect::from_min_max(Pos2::new(10.0, 5.0), Pos2::new(40.0, 25.0));
        let cropped = crop_color_image(&full, rect, 2.0).expect("should crop");
        assert_eq!(cropped.size, [60, 40]);
    }

    #[test]
    fn test_format_preset_bbcode_uses_saved_url_and_rejects_missing_url() {
        let with_url = CustomVisualiserPreset {
            id: "1".into(),
            name: "Tall".into(),
            height_cm: 259.0,
            image_path: PathBuf::new(),
            source_url: Some("https://iili.io/example.webp".into()),
        };
        assert_eq!(
            format_preset_bbcode(&with_url).as_deref(),
            Some("[url=https://iili.io/example.webp]Visualiser: 2m59cm[/url]")
        );

        let without_url = CustomVisualiserPreset {
            id: "2".into(),
            name: "LocalOnly".into(),
            height_cm: 259.0,
            image_path: PathBuf::from("/tmp/local.png"),
            source_url: None,
        };
        assert_eq!(format_preset_bbcode(&without_url), None);
    }
}
