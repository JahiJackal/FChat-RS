//! On-demand texture cache for custom Visualiser presets (local files & remote URLs).
//!
//! Textures are loaded lazily ONLY while the Visualiser modal or Settings → Visualiser tab
//! is open, and purged immediately on close so presets consume 0 bytes of RAM/VRAM when idle.

use crate::visualize_presets::{
    load_preset_color_image, spawn_remote_preset_fetch, DownloadedRemotePreset,
};
use egui::{TextureHandle, TextureOptions};
use fchat_storage::CustomVisualiserPreset;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

const CACHE_ID_SALT: &str = "visualiser_on_demand_preset_cache_v2";

enum PresetTexSlot {
    Ready(TextureHandle, f32),
    Loading(std::sync::mpsc::Receiver<Result<DownloadedRemotePreset, String>>),
    Failed,
}

#[derive(Default)]
struct PresetTexStore {
    /// Keyed by preset ID (or `"path:<path>"` for Settings file-picker previews).
    slots: HashMap<String, PresetTexSlot>,
}

fn cache_id() -> egui::Id {
    egui::Id::new(CACHE_ID_SALT)
}

fn get_or_init_store(ctx: &egui::Context) -> Arc<Mutex<PresetTexStore>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(cache_id(), || Arc::new(Mutex::new(PresetTexStore::default())))
            .clone()
    })
}

/// Immediately unload all cached custom preset textures (and drop any in-flight fetches)
/// from RAM and GPU memory. Safe and cheap to call whenever the Visualiser is closed.
pub fn clear_visualiser_preset_cache(ctx: &egui::Context) {
    let existing: Option<Arc<Mutex<PresetTexStore>>> = ctx.data(|d| d.get_temp(cache_id()));
    if let Some(store) = existing {
        if let Ok(mut guard) = store.lock() {
            if !guard.slots.is_empty() {
                guard.slots.clear();
            }
        }
        ctx.data_mut(|d| {
            d.remove_temp::<Arc<Mutex<PresetTexStore>>>(cache_id());
        });
    }
}

/// Seed the active session cache with an already-decoded texture for `preset_id`
/// (e.g., right after saving a linked remote image as a preset so it appears without re-fetching).
pub fn seed_preset_texture(
    ctx: &egui::Context,
    preset_id: &str,
    texture: TextureHandle,
    aspect: f32,
) {
    let store = get_or_init_store(ctx);
    if let Ok(mut guard) = store.lock() {
        guard
            .slots
            .insert(preset_id.to_string(), PresetTexSlot::Ready(texture, aspect));
    };
}

/// Remove a single preset's cached entry (e.g. after editing its URL or deleting it).
pub fn invalidate_preset_texture(ctx: &egui::Context, preset_id: &str) {
    let existing: Option<Arc<Mutex<PresetTexStore>>> = ctx.data(|d| d.get_temp(cache_id()));
    if let Some(store) = existing {
        if let Ok(mut guard) = store.lock() {
            guard.slots.remove(preset_id);
        }
    }
}

/// Current load status for a custom preset texture.
pub enum PresetTexLookup {
    Ready(TextureHandle, f32),
    Loading,
    Unavailable,
}

/// Lazily load (from local file if present, otherwise asynchronously from `source_url`)
/// and return the texture + aspect ratio (`w / h`) for a `CustomVisualiserPreset`.
pub fn get_or_load_preset(
    ctx: &egui::Context,
    preset: &CustomVisualiserPreset,
) -> PresetTexLookup {
    let store = get_or_init_store(ctx);
    let mut guard = match store.lock() {
        Ok(g) => g,
        Err(_) => return PresetTexLookup::Unavailable,
    };

    // 1. Check existing slot (and poll any in-flight remote fetch).
    if let Some(slot) = guard.slots.get_mut(&preset.id) {
        match slot {
            PresetTexSlot::Ready(tex, aspect) => {
                return PresetTexLookup::Ready(tex.clone(), *aspect);
            }
            PresetTexSlot::Failed => return PresetTexLookup::Unavailable,
            PresetTexSlot::Loading(rx) => match rx.try_recv() {
                Ok(Ok(dl)) => {
                    let aspect =
                        (dl.image.size[0].max(1) as f32) / (dl.image.size[1].max(1) as f32);
                    let tex = ctx.load_texture(
                        format!("vis_preset_{}", preset.id),
                        dl.image,
                        TextureOptions::LINEAR,
                    );
                    *slot = PresetTexSlot::Ready(tex.clone(), aspect);
                    return PresetTexLookup::Ready(tex, aspect);
                }
                Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    *slot = PresetTexSlot::Failed;
                    return PresetTexLookup::Unavailable;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    return PresetTexLookup::Loading;
                }
            },
        }
    }

    // 2. Not cached yet: try local file first if configured and present on disk.
    if !preset.image_path.as_os_str().is_empty() && preset.image_path.exists() {
        if let Ok(img) = load_preset_color_image(&preset.image_path) {
            let aspect = (img.size[0].max(1) as f32) / (img.size[1].max(1) as f32);
            let tex = ctx.load_texture(
                format!("vis_preset_{}", preset.id),
                img,
                TextureOptions::LINEAR,
            );
            guard
                .slots
                .insert(preset.id.clone(), PresetTexSlot::Ready(tex.clone(), aspect));
            return PresetTexLookup::Ready(tex, aspect);
        }
    }

    // 3. Fall back to fetching from `source_url` asynchronously on demand.
    if let Some(url) = preset
        .source_url
        .as_deref()
        .map(str::trim)
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
    {
        let rx = spawn_remote_preset_fetch(url.to_string(), ctx.clone());
        guard
            .slots
            .insert(preset.id.clone(), PresetTexSlot::Loading(rx));
        ctx.request_repaint();
        return PresetTexLookup::Loading;
    }

    guard.slots.insert(preset.id.clone(), PresetTexSlot::Failed);
    PresetTexLookup::Unavailable
}

/// Lazily load a local file preview (used in Settings → Visualiser file picker),
/// stored in the same on-demand cache so it is also freed when leaving Settings.
pub fn get_or_load_local_preview(
    ctx: &egui::Context,
    path: &Path,
) -> Option<(TextureHandle, f32)> {
    let key = format!("path:{}", path.to_string_lossy());
    let store = get_or_init_store(ctx);
    let mut guard = store.lock().ok()?;

    if let Some(slot) = guard.slots.get(&key) {
        return match slot {
            PresetTexSlot::Ready(tex, aspect) => Some((tex.clone(), *aspect)),
            _ => None,
        };
    }

    let loaded = load_preset_color_image(path).ok().map(|img| {
        let aspect = (img.size[0].max(1) as f32) / (img.size[1].max(1) as f32);
        let tex = ctx.load_texture(format!("vis_preview_{key}"), img, TextureOptions::LINEAR);
        (tex, aspect)
    });

    match &loaded {
        Some((tex, aspect)) => {
            guard
                .slots
                .insert(key, PresetTexSlot::Ready(tex.clone(), *aspect));
        }
        None => {
            guard.slots.insert(key, PresetTexSlot::Failed);
        }
    }

    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_preset_cache_clears_completely_on_close() {
        let ctx = egui::Context::default();
        let img = egui::ColorImage::new([8, 8], egui::Color32::BLACK);
        let tex = ctx.load_texture("test_vis_preset", img, TextureOptions::LINEAR);
        seed_preset_texture(&ctx, "preset-1", tex, 1.0);

        let dummy = CustomVisualiserPreset {
            id: "preset-1".into(),
            name: "Test".into(),
            height_cm: 180.0,
            image_path: std::path::PathBuf::new(),
            source_url: None,
        };
        assert!(matches!(
            get_or_load_preset(&ctx, &dummy),
            PresetTexLookup::Ready(_, _)
        ));

        clear_visualiser_preset_cache(&ctx);

        // After clearing, no texture remains in ctx.data
        let existing: Option<Arc<Mutex<PresetTexStore>>> = ctx.data(|d| d.get_temp(cache_id()));
        assert!(existing.is_none());
    }
}
