//! On-demand async CDN fetcher + persistent disk cache + GPU texture cache for emojis.

use super::{emoji_candidate_urls, emoji_to_hex};
use egui::{ColorImage, TextureHandle, TextureOptions};
use fchat_storage::EmojiStyle;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const EMOJI_RASTER_PX: u32 = 64;

enum EmojiState {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct EmojiCache {
    cache_dir: PathBuf,
    rt: tokio::runtime::Handle,
    client: reqwest::Client,
    entries: Mutex<HashMap<(EmojiStyle, String), EmojiState>>,
    pending_decoded: Mutex<Vec<((EmojiStyle, String), Option<ColorImage>)>>,
}

impl EmojiCache {
    pub fn new(data_dir: PathBuf, rt: tokio::runtime::Handle) -> Self {
        let client = reqwest::Client::builder()
            .user_agent(format!("Feather/{}", fchat_protocol::CLIENT_VERSION))
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            cache_dir: data_dir.join("cache").join("emoji"),
            rt,
            client,
            entries: Mutex::new(HashMap::new()),
            pending_decoded: Mutex::new(Vec::new()),
        }
    }

    /// Upload any newly fetched & decoded emoji images to GPU textures (call once per frame).
    pub fn poll_uploads(&self, ctx: &egui::Context) {
        let drained: Vec<_> = {
            let Ok(mut pending) = self.pending_decoded.lock() else {
                return;
            };
            if pending.is_empty() {
                return;
            }
            std::mem::take(&mut *pending)
        };

        let Ok(mut map) = self.entries.lock() else {
            return;
        };
        for ((style, hex), img_opt) in drained {
            match img_opt {
                Some(img) => {
                    let tex_name = format!("emoji:{}:{}", style.cache_key(), hex);
                    let handle = ctx.load_texture(tex_name, img, TextureOptions::LINEAR);
                    map.insert((style, hex), EmojiState::Ready(handle));
                }
                None => {
                    map.insert((style, hex), EmojiState::Failed);
                }
            }
        }
    }

    /// Look up (or trigger background loading for) an emoji texture in the requested style.
    pub fn get_or_load(
        self: &Arc<Self>,
        ctx: &egui::Context,
        style: EmojiStyle,
        emoji: &str,
    ) -> Option<TextureHandle> {
        if style.uses_font_only() {
            return None;
        }
        let hex = emoji_to_hex(emoji, "-", false);
        if hex.is_empty() {
            return None;
        }
        let key = (style, hex.clone());

        {
            let mut map = self.entries.lock().ok()?;
            match map.get(&key) {
                Some(EmojiState::Ready(tex)) => return Some(tex.clone()),
                Some(EmojiState::Loading) | Some(EmojiState::Failed) => return None,
                None => {
                    map.insert(key.clone(), EmojiState::Loading);
                }
            }
        }

        let candidates = emoji_candidate_urls(style, emoji);
        if candidates.is_empty() {
            if let Ok(mut map) = self.entries.lock() {
                map.insert(key, EmojiState::Failed);
            }
            return None;
        }

        let cache = Arc::clone(self);
        let ctx_clone = ctx.clone();
        let disk_stem = self.cache_dir.join(style.cache_key()).join(&hex);
        let tint_mono = style.is_tinted_mono();

        self.rt.spawn(async move {
            let decoded = fetch_or_load_emoji(&cache.client, &disk_stem, &candidates, tint_mono).await;
            if let Ok(mut pending) = cache.pending_decoded.lock() {
                pending.push((key, decoded));
            }
            ctx_clone.request_repaint();
        });

        None
    }
}

async fn fetch_or_load_emoji(
    client: &reqwest::Client,
    disk_stem: &PathBuf,
    candidates: &[(String, &'static str)],
    tint_mono: bool,
) -> Option<ColorImage> {
    // 1. Check persistent disk cache first
    let exts: Vec<&'static str> = {
        let mut v: Vec<&'static str> = candidates.iter().map(|(_, e)| *e).collect();
        v.dedup();
        v
    };
    for ext in &exts {
        let path = disk_stem.with_extension(ext);
        if let Ok(bytes) = fs::read(&path) {
            if let Some(img) = decode_emoji_bytes(&bytes, ext, tint_mono) {
                return Some(img);
            }
        }
    }

    // 2. Fetch from CDN candidate URLs
    for (url, ext) in candidates {
        let Ok(resp) = client.get(url).send().await else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(bytes) = resp.bytes().await else {
            continue;
        };
        if bytes.is_empty() {
            continue;
        }
        if let Some(img) = decode_emoji_bytes(&bytes, ext, tint_mono) {
            if let Some(parent) = disk_stem.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(disk_stem.with_extension(ext), &bytes);
            return Some(img);
        }
    }

    None
}

fn decode_emoji_bytes(bytes: &[u8], ext: &str, tint_mono: bool) -> Option<ColorImage> {
    let mut img = if ext == "svg" {
        rasterize_svg_emoji(bytes, EMOJI_RASTER_PX)?
    } else {
        let dyn_img = image::load_from_memory(bytes).ok()?;
        let rgba = dyn_img.to_rgba8();
        let (w, h) = rgba.dimensions();
        ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw())
    };

    if tint_mono {
        // Convert dark monochrome ink (e.g. OpenMoji Black) into white with alpha = ink darkness
        // so egui's `.tint(text_color)` recolors it cleanly to any theme or character name color.
        for px in &mut img.pixels {
            let a = px.a();
            if a == 0 {
                continue;
            }
            let lum = ((px.r() as u16 * 77 + px.g() as u16 * 150 + px.b() as u16 * 29) >> 8) as u8;
            let ink = 255u8.saturating_sub(lum);
            let out_a = ((a as u16 * ink as u16) / 255) as u8;
            *px = egui::Color32::from_rgba_unmultiplied(255, 255, 255, out_a);
        }
    }

    Some(img)
}

fn rasterize_svg_emoji(svg_bytes: &[u8], target_px: u32) -> Option<ColorImage> {
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_bytes, &opts).ok()?;
    let size = tree.size();
    let w = size.width().max(1.0);
    let h = size.height().max(1.0);
    let scale = (target_px as f32 / w.max(h)).max(0.01);
    let out_w = (w * scale).round().max(1.0) as u32;
    let out_h = (h * scale).round().max(1.0) as u32;

    let mut pixmap = resvg::tiny_skia::Pixmap::new(out_w, out_h)?;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // tiny_skia stores premultiplied RGBA; convert to unmultiplied Color32 for ColorImage
    let mut pixels = Vec::with_capacity((out_w * out_h) as usize);
    for chunk in pixmap.data().chunks_exact(4) {
        pixels.push(egui::Color32::from_rgba_premultiplied(
            chunk[0], chunk[1], chunk[2], chunk[3],
        ));
    }
    Some(ColorImage {
        size: [out_w as usize, out_h as usize],
        pixels,
    })
}

const CTX_CACHE_ID: &str = "feather_global_emoji_cache";
const CTX_STYLE_ID: &str = "feather_global_emoji_style";

/// Register the shared `EmojiCache` and active `EmojiStyle` on `egui::Context` each frame.
pub fn install_emoji_context(ctx: &egui::Context, cache: &Arc<EmojiCache>, style: EmojiStyle) {
    cache.poll_uploads(ctx);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new(CTX_CACHE_ID), Arc::clone(cache));
        d.insert_temp(egui::Id::new(CTX_STYLE_ID), style);
    });
}

pub fn current_emoji_style(ctx: &egui::Context) -> EmojiStyle {
    ctx.data(|d| d.get_temp::<EmojiStyle>(egui::Id::new(CTX_STYLE_ID)).unwrap_or_default())
}

/// Look up an emoji texture using the active `EmojiStyle` stored in `egui::Context`.
/// Returns `(TextureHandle, is_tinted_mono)`.
pub fn lookup_emoji_texture(ctx: &egui::Context, emoji: &str) -> Option<(TextureHandle, bool)> {
    let style = current_emoji_style(ctx);
    if style.uses_font_only() {
        return None;
    }
    let cache = ctx.data(|d| d.get_temp::<Arc<EmojiCache>>(egui::Id::new(CTX_CACHE_ID)))?;
    let tex = cache.get_or_load(ctx, style, emoji)?;
    Some((tex, style.is_tinted_mono()))
}

/// Look up an emoji texture for an explicit `EmojiStyle` (e.g. live preview in Settings).
pub fn lookup_emoji_texture_for_style(
    ctx: &egui::Context,
    style: EmojiStyle,
    emoji: &str,
) -> Option<(TextureHandle, bool)> {
    if style.uses_font_only() {
        return None;
    }
    let cache = ctx.data(|d| d.get_temp::<Arc<EmojiCache>>(egui::Id::new(CTX_CACHE_ID)))?;
    let tex = cache.get_or_load(ctx, style, emoji)?;
    Some((tex, style.is_tinted_mono()))
}
