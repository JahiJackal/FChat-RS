use egui::{ColorImage, TextureHandle, TextureOptions};
use fchat_protocol::CharacterColor;
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageReader};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{mpsc, Semaphore};

const MAX_MEDIA_BYTES: usize = 25 * 1024 * 1024; // 25 MB safety cap
const MAX_VIDEO_FRAMES: usize = 60;
const MAX_EMBED_DIM: u32 = 2048;
const MAX_EMBED_ANIM_DIM: u32 = 720;
const MAX_GALLERY_DIM: u32 = 2048;

const MAX_RAM_TEXTURES: usize = 2400;
const MAX_CONCURRENT_FETCHES: usize = 8;
/// Default fetch priority for non-feed UI (tabs, sidebar, profiles, hover cards).
/// Visible chat messages use `100_000 + group_idx` (newest visible first),
/// while off-screen chat messages use `group_idx` (newest to oldest).
const DEFAULT_FETCH_PRIORITY: u32 = 50_000;

/// Revalidate cached F-List avatars in the background after 12 hours (using ETag / Last-Modified).
const AVATAR_REVALIDATE_AGE: Duration = Duration::from_secs(12 * 60 * 60);
/// Revalidate cached F-List eicons after 7 days.
const EICON_REVALIDATE_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// Retry failed avatar/eicon fetches after 60s instead of blacklisting for the whole session.
const STATIC_RETRY_COOLDOWN: Duration = Duration::from_secs(60);
/// Cooldown before retrying arbitrary external URLs that weren't valid media.
const EXTERNAL_RETRY_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// Maximum cached files retained on disk per category (oldest pruned on startup).
const MAX_DISK_AVATARS: usize = 2500;
const MAX_DISK_EICONS: usize = 1500;

pub struct DecodedFrame {
    pub image: ColorImage,
    pub delay: Duration,
}

enum LoadResult {
    Ok {
        url: String,
        frames: Vec<DecodedFrame>,
        size: [u32; 2],
        is_video: bool,
        still_revalidating: bool,
    },
    RevalidateDone {
        url: String,
    },
    NotMedia {
        url: String,
        retry_after: Duration,
    },
}

struct CachedTexture {
    frames: Vec<(TextureHandle, Duration)>,
    total_duration: Duration,
    started_at: Instant,
    size: [u32; 2],
    bytes: usize,
    is_video: bool,
    last_used_frame: u64,
    last_used_at: Instant,
}

#[derive(Clone)]
pub enum MediaStatus {
    Loading,
    Ready {
        texture: TextureHandle,
        size: [u32; 2],
        is_video: bool,
    },
    NotMedia,
}

impl CachedTexture {
    fn current_texture(&self) -> (&TextureHandle, Option<Duration>) {
        if self.frames.len() <= 1 || self.total_duration.is_zero() {
            return (&self.frames[0].0, None);
        }
        let elapsed_ms = (self.started_at.elapsed().as_millis() as u64)
            % (self.total_duration.as_millis().max(1) as u64);
        let mut acc = 0u64;
        for (tex, delay) in &self.frames {
            let d_ms = delay.as_millis().max(25) as u64;
            if elapsed_ms < acc + d_ms {
                let remaining = (acc + d_ms) - elapsed_ms;
                return (tex, Some(Duration::from_millis(remaining.min(100))));
            }
            acc += d_ms;
        }
        (&self.frames[0].0, Some(Duration::from_millis(50)))
    }
}

/// Fast heuristic for whether a URL likely resolves to an image or video.
pub fn looks_like_media_url(url: &str) -> bool {
    let low = url.to_ascii_lowercase();
    let path_part = low.split('?').next().unwrap_or(&low);
    let path_part = path_part.split('#').next().unwrap_or(path_part);

    let media_exts = [
        ".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp", ".mp4", ".webm", ".mov", ".m4v", ".gifv",
    ];
    if media_exts.iter().any(|ext| path_part.ends_with(ext)) {
        return true;
    }

    low.contains("youtube.com/watch")
        || low.contains("youtu.be/")
        || low.contains("redgifs.com/watch/")
        || low.contains("redgifs.com/ifr/")
        || ((low.contains("twitter.com/")
            || low.contains("x.com/")
            || low.contains("fxtwitter.com/")
            || low.contains("fixupx.com/")
            || low.contains("vxtwitter.com/"))
            && low.contains("/status/"))
        || low.contains("static.f-list.net/images/")
        || low.contains("i.imgur.com/")
}

/// Compute scaled display size preserving aspect ratio within `(max_w, max_h)`.
pub fn fit_media_size(orig: [u32; 2], max_w: f32, max_h: f32) -> egui::Vec2 {
    let w = (orig[0].max(1)) as f32;
    let h = (orig[1].max(1)) as f32;
    let scale = (max_w / w).min(max_h / h).min(1.0);
    egui::Vec2::new((w * scale).max(24.0), (h * scale).max(24.0))
}

/// Render a character avatar fitted cleanly inside a square `display_size x display_size` slot
/// using `object-fit: contain` so non-square Horizon Portraits show the entire image without
/// cropping or distortion while keeping UI layout slots uniform.
pub fn add_avatar_image(
    ui: &mut egui::Ui,
    tex: &TextureHandle,
    tex_size: [u32; 2],
    display_size: f32,
    corner_radius: f32,
    sense: egui::Sense,
) -> egui::Response {
    let w = (tex_size[0].max(1)) as f32;
    let h = (tex_size[1].max(1)) as f32;
    let scale = display_size / w.max(h);
    let draw_size = egui::Vec2::new((w * scale).max(1.0), (h * scale).max(1.0));

    let (slot_rect, resp) = ui.allocate_exact_size(egui::Vec2::splat(display_size), sense);
    let img_rect = egui::Rect::from_center_size(slot_rect.center(), draw_size);
    egui::Image::new((tex.id(), draw_size))
        .corner_radius(corner_radius)
        .paint_at(ui, img_rect);
    resp
}

/// Compute the display dimensions for a profile sidebar avatar: keeps the exact normal width
/// `base_width` and scales height proportionally so tall custom portraits grow vertically and
/// push the sidebar down. If an extreme portrait exceeds `max_h`, scales both width and height
/// together so the aspect ratio is never distorted.
pub fn profile_avatar_display_size(tex_size: [u32; 2], base_width: f32) -> egui::Vec2 {
    let w = (tex_size[0].max(1)) as f32;
    let h = (tex_size[1].max(1)) as f32;
    let max_h = base_width * 4.5;
    let mut disp_w = base_width;
    let mut disp_h = base_width * (h / w);
    if disp_h > max_h {
        let scale = max_h / disp_h;
        disp_w *= scale;
        disp_h = max_h;
    }
    egui::Vec2::new(disp_w.max(1.0), disp_h.max(1.0))
}

/// Asynchronous two-tier (LRU RAM + persistent disk) image & video cache.
/// - F-List avatars & eicons are cached on disk with stale-while-revalidate (`ETag` / `Last-Modified`),
///   so restarts and room switches load profile pics instantaneously while still picking up avatar updates.
/// - Horizon/Rising custom portraits (`[url=...]Horizon Portrait[/url]`, including animated GIFs & videos)
///   are mapped via `portrait_overrides` and fall back seamlessly to the standard F-List avatar while loading or on error.
/// - External chat link previews (images, animated GIFs, MP4/WebM/MOV via `ffmpeg`) stay RAM-only.
pub struct ImageCache {
    http: reqwest::Client,
    rt: tokio::runtime::Handle,
    cache_dir: PathBuf,
    fetch_sem: Arc<Semaphore>,
    tx: mpsc::UnboundedSender<LoadResult>,
    rx: mpsc::UnboundedReceiver<LoadResult>,
    loaded: HashMap<String, CachedTexture>,
    in_flight: HashSet<String>,
    pending_fetches: HashMap<String, u32>,
    current_fetch_priority: u32,
    failed_until: HashMap<String, Instant>,
    portrait_overrides: HashMap<String, String>,
    name_color_overrides: HashMap<String, CharacterColor>,
    show_horizon_portraits: bool,
    show_horizon_name_colors: bool,
    current_frame: u64,
    last_sweep_at: Instant,
}

impl ImageCache {
    pub fn new(http: reqwest::Client, rt: tokio::runtime::Handle, cache_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        // Load persisted Horizon/Rising portrait URL overrides from disk for instant startup
        let overrides_path = cache_dir.join("portrait_overrides.json");
        let portrait_overrides: HashMap<String, String> = std::fs::read_to_string(&overrides_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let color_overrides_path = cache_dir.join("name_color_overrides.json");
        let name_color_overrides: HashMap<String, CharacterColor> =
            std::fs::read_to_string(&color_overrides_path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();

        // Prune oldest cached avatar/eicon files on startup in the background
        let avatars_dir = cache_dir.join("avatars");
        let eicons_dir = cache_dir.join("eicons");
        rt.spawn_blocking(move || {
            prune_cache_dir(&avatars_dir, MAX_DISK_AVATARS);
            prune_cache_dir(&eicons_dir, MAX_DISK_EICONS);
        });
        Self {
            http,
            rt,
            cache_dir,
            fetch_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_FETCHES)),
            tx,
            rx,
            loaded: HashMap::new(),
            in_flight: HashSet::new(),
            pending_fetches: HashMap::new(),
            current_fetch_priority: DEFAULT_FETCH_PRIORITY,
            failed_until: HashMap::new(),
            portrait_overrides,
            name_color_overrides,
            show_horizon_portraits: true,
            show_horizon_name_colors: true,
            current_frame: 1,
            last_sweep_at: Instant::now(),
        }
    }

    pub fn set_show_horizon_portraits(&mut self, enabled: bool) {
        self.show_horizon_portraits = enabled;
    }

    pub fn set_show_horizon_name_colors(&mut self, enabled: bool) {
        self.show_horizon_name_colors = enabled;
    }

    /// Set the fetch priority for subsequent `get_or_load*` calls during this frame.
    /// Higher values are dispatched before lower values.
    pub fn set_fetch_priority(&mut self, priority: u32) {
        self.current_fetch_priority = priority;
    }

    /// Reset fetch priority back to the default used for non-feed UI elements.
    pub fn reset_fetch_priority(&mut self) {
        self.current_fetch_priority = DEFAULT_FETCH_PRIORITY;
    }

    /// Update (or clear) a character's Horizon/Rising custom portrait URL and persist to disk.
    pub fn set_portrait_override(&mut self, character_name: &str, url: Option<String>) {
        let key = character_name.to_lowercase();
        let changed = match url {
            Some(u) => self.portrait_overrides.insert(key, u.clone()).as_deref() != Some(u.as_str()),
            None => self.portrait_overrides.remove(&key).is_some(),
        };
        if changed {
            let path = self.cache_dir.join("portrait_overrides.json");
            if let Ok(json) = serde_json::to_string(&self.portrait_overrides) {
                self.rt.spawn_blocking(move || {
                    write_atomic_bytes(&path, json.as_bytes());
                });
            }
        }
    }

    /// Update (or clear) a character's Horizon custom name color and persist to disk.
    pub fn set_name_color_override(&mut self, character_name: &str, color: Option<CharacterColor>) {
        let key = character_name.to_lowercase();
        let changed = match color.filter(|&c| c != CharacterColor::None) {
            Some(c) => self.name_color_overrides.insert(key, c) != Some(c),
            None => self.name_color_overrides.remove(&key).is_some(),
        };
        if changed {
            let path = self.cache_dir.join("name_color_overrides.json");
            if let Ok(json) = serde_json::to_string(&self.name_color_overrides) {
                self.rt.spawn_blocking(move || {
                    write_atomic_bytes(&path, json.as_bytes());
                });
            }
        }
    }

    /// Look up a cached Horizon custom name color for a character (returns `None` if disabled).
    pub fn effective_name_color_override(&self, character_name: &str) -> Option<CharacterColor> {
        if !self.show_horizon_name_colors {
            return None;
        }
        self.name_color_overrides
            .get(&character_name.to_lowercase())
            .copied()
            .filter(|&c| c != CharacterColor::None)
    }

    /// Get or load a character's avatar, automatically honoring their Horizon/Rising custom portrait
    /// (images, GIFs, or looping videos) when enabled, and seamlessly falling back to their standard
    /// F-List avatar while the custom portrait loads or if the external link fails.
    pub fn get_or_load_avatar(
        &mut self,
        ctx: &egui::Context,
        character_name: &str,
    ) -> Option<(TextureHandle, [u32; 2])> {
        if self.show_horizon_portraits {
            let custom_url = self
                .portrait_overrides
                .get(&character_name.to_lowercase())
                .cloned();
            if let Some(url) = custom_url {
                if let MediaStatus::Ready { texture, size, .. } = self.get_or_load_media(ctx, &url)
                {
                    return Some((texture, size));
                }
            }
        }
        let fallback = fchat_protocol::avatar_url(character_name);
        match self.get_or_load_media(ctx, &fallback) {
            MediaStatus::Ready { texture, size, .. } => Some((texture, size)),
            _ => None,
        }
    }

    /// Poll finished media loads/revalidations and upload them as egui textures.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.current_frame = self.current_frame.wrapping_add(1);
        // Refresh pending fetch priorities each frame so scrolled/closed channels never hog slots.
        self.pending_fetches.clear();
        self.current_fetch_priority = DEFAULT_FETCH_PRIORITY;
        let frame = self.current_frame;
        let mut uploaded = false;
        let mut slot_freed = false;
        while let Ok(res) = self.rx.try_recv() {
            match res {
                LoadResult::Ok {
                    url,
                    frames,
                    size,
                    is_video,
                    still_revalidating,
                } => {
                    if !still_revalidating {
                        slot_freed |= self.in_flight.remove(&url);
                    }
                    self.failed_until.remove(&url);
                    if frames.is_empty() {
                        slot_freed |= self.in_flight.remove(&url);
                        self.failed_until
                            .insert(url, Instant::now() + STATIC_RETRY_COOLDOWN);
                        continue;
                    }
                    let mut tex_frames = Vec::with_capacity(frames.len());
                    let mut total = Duration::ZERO;
                    for (idx, f) in frames.into_iter().enumerate() {
                        let name = format!("{url}#{idx}");
                        let handle = ctx.load_texture(name, f.image, TextureOptions::LINEAR);
                        let delay = f.delay.max(Duration::from_millis(40));
                        total += delay;
                        tex_frames.push((handle, delay));
                    }
                    let now = Instant::now();
                    let bytes = crate::cache::evict::estimate_texture_bytes(size, tex_frames.len());
                    self.loaded.insert(
                        url,
                        CachedTexture {
                            frames: tex_frames,
                            total_duration: total,
                            started_at: now,
                            size,
                            bytes,
                            is_video,
                            last_used_frame: frame,
                            last_used_at: now,
                        },
                    );
                    uploaded = true;
                }
                LoadResult::RevalidateDone { url } => {
                    slot_freed |= self.in_flight.remove(&url);
                }
                LoadResult::NotMedia { url, retry_after } => {
                    slot_freed |= self.in_flight.remove(&url);
                    self.failed_until.insert(url, Instant::now() + retry_after);
                }
            }
        }
        let due_periodic_sweep =
            self.last_sweep_at.elapsed() >= crate::cache::evict::PERIODIC_SWEEP_INTERVAL;
        if uploaded || due_periodic_sweep {
            self.evict_lru_if_needed(due_periodic_sweep);
        }
        if uploaded || slot_freed {
            ctx.request_repaint();
        }
    }

    fn evict_lru_if_needed(&mut self, run_ttl_sweep: bool) {
        let now = Instant::now();
        if run_ttl_sweep {
            self.last_sweep_at = now;
        }
        if self.loaded.is_empty() {
            return;
        }
        let candidates: Vec<crate::cache::evict::EvictCandidate<'_>> = self
            .loaded
            .iter()
            .map(|(k, v)| crate::cache::evict::EvictCandidate {
                key: k.as_str(),
                bytes: v.bytes,
                last_used_frame: v.last_used_frame,
                last_used_at: v.last_used_at,
            })
            .collect();
        let to_evict = crate::cache::evict::select_evictions(
            &candidates,
            self.current_frame,
            now,
            crate::cache::evict::MAX_RAM_TEXTURE_BYTES,
            MAX_RAM_TEXTURES,
            run_ttl_sweep,
        );
        for key in to_evict {
            self.loaded.remove(&key);
        }
    }

    /// Get a cached texture by direct image URL (used for avatars & eicons).
    pub fn get_or_load(&mut self, ctx: &egui::Context, url: &str) -> Option<TextureHandle> {
        match self.get_or_load_media(ctx, url) {
            MediaStatus::Ready { texture, .. } => Some(texture),
            _ => None,
        }
    }

    /// Get or asynchronously fetch/decode an image or video link (resolves YouTube/X/Redgifs/Imgur/direct media).
    pub fn get_or_load_media(&mut self, ctx: &egui::Context, url: &str) -> MediaStatus {
        let frame = self.current_frame;
        if let Some(entry) = self.loaded.get_mut(url) {
            entry.last_used_frame = frame;
            entry.last_used_at = Instant::now();
            let (tex, next_frame) = entry.current_texture();
            if let Some(wait) = next_frame {
                ctx.request_repaint_after(wait);
            }
            return MediaStatus::Ready {
                texture: tex.clone(),
                size: entry.size,
                is_video: entry.is_video,
            };
        }
        if let Some(&until) = self.failed_until.get(url) {
            if Instant::now() < until {
                return MediaStatus::NotMedia;
            }
            self.failed_until.remove(url);
        }
        if self.in_flight.contains(url) {
            return MediaStatus::Loading;
        }

        // Queue with the highest priority requested this frame; dispatched at end of frame
        // so newest visible messages are always fetched before older/off-screen ones.
        let prio = self.current_fetch_priority;
        self.pending_fetches
            .entry(url.to_string())
            .and_modify(|p| {
                if prio > *p {
                    *p = prio;
                }
            })
            .or_insert(prio);
        MediaStatus::Loading
    }

    /// Spawn background fetches for queued URLs in descending priority order up to `MAX_CONCURRENT_FETCHES`.
    pub fn dispatch_pending_fetches(&mut self, ctx: &egui::Context) {
        while self.in_flight.len() < MAX_CONCURRENT_FETCHES {
            let Some(url_owned) = pop_highest_priority_pending(&mut self.pending_fetches) else {
                break;
            };
            if self.loaded.contains_key(&url_owned) || !self.in_flight.insert(url_owned.clone()) {
                continue;
            }
            let http = self.http.clone();
            let sem = self.fetch_sem.clone();
            let tx = self.tx.clone();
            let ctx_clone = ctx.clone();
            let disk_target = disk_cache_target(&self.cache_dir, &url_owned);

            self.rt.spawn(async move {
                if let Some(target) = disk_target {
                    load_with_disk_cache(&http, &sem, &url_owned, target, &tx, &ctx_clone).await;
                } else {
                    let _permit = sem.acquire_owned().await;
                    match fetch_and_decode_media(&http, &url_owned).await {
                        Ok((frames, size, is_video)) if !frames.is_empty() => {
                            let _ = tx.send(LoadResult::Ok {
                                url: url_owned,
                                frames,
                                size,
                                is_video,
                                still_revalidating: false,
                            });
                        }
                        _ => {
                            let _ = tx.send(LoadResult::NotMedia {
                                url: url_owned,
                                retry_after: EXTERNAL_RETRY_COOLDOWN,
                            });
                        }
                    }
                    ctx_clone.request_repaint();
                }
            });
        }
    }
}

#[cfg(any(debug_assertions, feature = "dev-tools"))]
#[derive(Debug, Clone)]
pub struct HeavyTextureEntry {
    pub key: String,
    pub bytes: usize,
    pub size: [u32; 2],
    pub frames: usize,
}

#[cfg(any(debug_assertions, feature = "dev-tools"))]
#[derive(Debug, Clone, Default)]
pub struct ImageCacheStats {
    pub total_count: usize,
    pub total_bytes: usize,
    pub avatar_count: usize,
    pub avatar_bytes: usize,
    pub eicon_count: usize,
    pub eicon_bytes: usize,
    pub external_count: usize,
    pub external_bytes: usize,
    pub animated_count: usize,
    pub animated_frames: usize,
    pub animated_bytes: usize,
    pub in_flight: usize,
    pub pending_fetches: usize,
    pub failed_count: usize,
    pub top_heaviest: Vec<HeavyTextureEntry>,
}

#[cfg(any(debug_assertions, feature = "dev-tools"))]
impl ImageCache {
    pub fn memory_stats(&self) -> ImageCacheStats {
        let mut st = ImageCacheStats {
            in_flight: self.in_flight.len(),
            pending_fetches: self.pending_fetches.len(),
            failed_count: self.failed_until.len(),
            ..Default::default()
        };
        let mut entries = Vec::with_capacity(self.loaded.len());
        for (key, tex) in &self.loaded {
            st.total_count += 1;
            st.total_bytes += tex.bytes;
            if key.contains("/images/avatar/") {
                st.avatar_count += 1;
                st.avatar_bytes += tex.bytes;
            } else if key.contains("/images/eicon/") {
                st.eicon_count += 1;
                st.eicon_bytes += tex.bytes;
            } else {
                st.external_count += 1;
                st.external_bytes += tex.bytes;
            }
            if tex.frames.len() > 1 {
                st.animated_count += 1;
                st.animated_frames += tex.frames.len();
                st.animated_bytes += tex.bytes;
            }
            entries.push(HeavyTextureEntry {
                key: key.clone(),
                bytes: tex.bytes,
                size: tex.size,
                frames: tex.frames.len(),
            });
        }
        entries.sort_by(|a, b| b.bytes.cmp(&a.bytes));
        entries.truncate(10);
        st.top_heaviest = entries;
        st
    }

    pub fn clear_all_textures(&mut self) {
        self.loaded.clear();
        self.failed_until.clear();
    }
}

/// Remove and return the URL with the highest fetch priority (breaking ties deterministically).
fn pop_highest_priority_pending(pending: &mut HashMap<String, u32>) -> Option<String> {
    let best_key = pending
        .iter()
        .max_by(|(ka, pa), (kb, pb)| pa.cmp(pb).then_with(|| ka.cmp(kb)))
        .map(|(k, _)| k.clone())?;
    pending.remove(&best_key);
    Some(best_key)
}

#[derive(Debug, Clone)]
struct DiskCacheTarget {
    file_path: PathBuf,
    meta_path: PathBuf,
    revalidate_after: Duration,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct CacheMeta {
    etag: Option<String>,
    last_modified: Option<String>,
}

fn sanitize_cache_filename(raw: &str) -> String {
    let clean = raw
        .split('?')
        .next()
        .unwrap_or(raw)
        .split('#')
        .next()
        .unwrap_or(raw)
        .to_ascii_lowercase();

    let mut out = String::with_capacity(clean.len().min(180));
    for b in clean.bytes() {
        if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.' {
            out.push(b as char);
        } else {
            out.push_str(&format!("_{b:02x}"));
        }
    }
    // Prevent hidden dotfiles or path traversal segments
    let out = out.replace("..", "__");
    let trimmed = out.trim_start_matches('.');
    let safe = if trimmed.is_empty() { "item" } else { trimmed };

    if safe.len() <= 160 {
        safe.to_string()
    } else {
        // Stable FNV-1a 64-bit hash suffix for unusually long names
        let mut h: u64 = 0xcbf29ce484222325;
        for b in clean.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        format!("{}_{h:016x}", &safe[..120])
    }
}

fn disk_cache_target(cache_root: &Path, url: &str) -> Option<DiskCacheTarget> {
    let (subdir, rest, revalidate_after) =
        if let Some(rest) = url.strip_prefix("https://static.f-list.net/images/avatar/") {
            ("avatars", rest, AVATAR_REVALIDATE_AGE)
        } else if let Some(rest) = url.strip_prefix("https://static.f-list.net/images/eicon/") {
            ("eicons", rest, EICON_REVALIDATE_AGE)
        } else {
            return None;
        };

    let filename = sanitize_cache_filename(rest);
    let dir = cache_root.join(subdir);
    let file_path = dir.join(&filename);
    let meta_path = dir.join(format!("{filename}.meta"));
    Some(DiskCacheTarget {
        file_path,
        meta_path,
        revalidate_after,
    })
}

fn read_cache_meta(meta_path: &Path) -> CacheMeta {
    let Ok(text) = std::fs::read_to_string(meta_path) else {
        return CacheMeta::default();
    };
    let mut meta = CacheMeta::default();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("etag:") {
            let v = v.trim();
            if !v.is_empty() {
                meta.etag = Some(v.to_string());
            }
        } else if let Some(v) = line.strip_prefix("last-modified:") {
            let v = v.trim();
            if !v.is_empty() {
                meta.last_modified = Some(v.to_string());
            }
        }
    }
    meta
}

fn write_cache_meta(meta_path: &Path, meta: &CacheMeta) {
    if let Some(parent) = meta_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut buf = String::new();
    if let Some(e) = &meta.etag {
        buf.push_str("etag: ");
        buf.push_str(e);
        buf.push('\n');
    }
    if let Some(lm) = &meta.last_modified {
        buf.push_str("last-modified: ");
        buf.push_str(lm);
        buf.push('\n');
    }
    let _ = std::fs::write(meta_path, buf);
}

fn write_atomic_bytes(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn cache_entry_is_stale(target: &DiskCacheTarget) -> bool {
    let mtime = std::fs::metadata(&target.meta_path)
        .and_then(|m| m.modified())
        .or_else(|_| std::fs::metadata(&target.file_path).and_then(|m| m.modified()));
    match mtime {
        Ok(t) => SystemTime::now()
            .duration_since(t)
            .map(|age| age >= target.revalidate_after)
            .unwrap_or(true),
        Err(_) => true,
    }
}

fn prune_cache_dir(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.ends_with(".meta") || name.ends_with(".tmp") {
            continue;
        }
        if let Ok(md) = entry.metadata() {
            if md.is_file() {
                let mtime = md.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                files.push((path, mtime));
            }
        }
    }
    if files.len() <= max_files {
        return;
    }
    // Sort oldest first and remove excess along with paired .meta files
    files.sort_unstable_by_key(|(_, mtime)| *mtime);
    let excess = files.len() - max_files;
    for (path, _) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(&path);
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            let meta = path.with_file_name(format!("{name}.meta"));
            let _ = std::fs::remove_file(meta);
        }
    }
}

async fn load_with_disk_cache(
    http: &reqwest::Client,
    sem: &Arc<Semaphore>,
    url: &str,
    target: DiskCacheTarget,
    tx: &mpsc::UnboundedSender<LoadResult>,
    ctx: &egui::Context,
) {
    let is_gif_hint = url
        .split('?')
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase()
        .ends_with(".gif");

    // 1. Try instant hit from local disk cache first
    let file_path = target.file_path.clone();
    let disk_bytes = tokio::task::spawn_blocking(move || std::fs::read(&file_path))
        .await
        .ok()
        .and_then(|r| r.ok());

    let mut served_from_disk = false;
    if let Some(bytes) = disk_bytes {
        if !bytes.is_empty() {
            if let Ok((frames, size)) =
                decode_image_bytes(bytes, is_gif_hint, MAX_EMBED_DIM).await
            {
                let stale = {
                    let t = target.clone();
                    tokio::task::spawn_blocking(move || cache_entry_is_stale(&t))
                        .await
                        .unwrap_or(false)
                };
                served_from_disk = true;
                let _ = tx.send(LoadResult::Ok {
                    url: url.to_string(),
                    frames,
                    size,
                    is_video: false,
                    still_revalidating: stale,
                });
                ctx.request_repaint();
                if !stale {
                    return;
                }
            }
        }
    }

    // 2. Network fetch (either initial miss, or background conditional revalidation if stale)
    let _permit = sem.acquire().await;
    let meta = if served_from_disk {
        let mp = target.meta_path.clone();
        tokio::task::spawn_blocking(move || read_cache_meta(&mp))
            .await
            .unwrap_or_default()
    } else {
        CacheMeta::default()
    };

    let mut req = http.get(url);
    if let Some(etag) = &meta.etag {
        req = req.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    if let Some(lm) = &meta.last_modified {
        req = req.header(reqwest::header::IF_MODIFIED_SINCE, lm);
    }

    match req.send().await {
        Ok(resp) if resp.status() == reqwest::StatusCode::NOT_MODIFIED => {
            // Avatar/eicon unchanged on server — refresh local .meta mtime without downloading bytes
            let mp = target.meta_path.clone();
            let _ = tokio::task::spawn_blocking(move || write_cache_meta(&mp, &meta)).await;
            let _ = tx.send(LoadResult::RevalidateDone {
                url: url.to_string(),
            });
        }
        Ok(resp) if resp.status().is_success() => {
            let new_meta = CacheMeta {
                etag: resp
                    .headers()
                    .get(reqwest::header::ETAG)
                    .and_then(|v| v.to_str().ok())
                    .map(String::from),
                last_modified: resp
                    .headers()
                    .get(reqwest::header::LAST_MODIFIED)
                    .and_then(|v| v.to_str().ok())
                    .map(String::from),
            };
            let ct_is_gif = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_ascii_lowercase().contains("gif"))
                .unwrap_or(false);

            match resp.bytes().await {
                Ok(raw) if !raw.is_empty() && raw.len() <= MAX_MEDIA_BYTES => {
                    let bytes = raw.to_vec();
                    let bytes_for_disk = bytes.clone();
                    let fp = target.file_path.clone();
                    let mp = target.meta_path.clone();
                    let _ = tokio::task::spawn_blocking(move || {
                        write_atomic_bytes(&fp, &bytes_for_disk);
                        write_cache_meta(&mp, &new_meta);
                    })
                    .await;

                    if let Ok((frames, size)) =
                        decode_image_bytes(bytes, is_gif_hint || ct_is_gif, MAX_EMBED_DIM).await
                    {
                        let _ = tx.send(LoadResult::Ok {
                            url: url.to_string(),
                            frames,
                            size,
                            is_video: false,
                            still_revalidating: false,
                        });
                        ctx.request_repaint();
                        return;
                    }
                }
                _ => {}
            }
            if served_from_disk {
                let _ = tx.send(LoadResult::RevalidateDone {
                    url: url.to_string(),
                });
            } else {
                let _ = tx.send(LoadResult::NotMedia {
                    url: url.to_string(),
                    retry_after: STATIC_RETRY_COOLDOWN,
                });
            }
        }
        _ => {
            if served_from_disk {
                let _ = tx.send(LoadResult::RevalidateDone {
                    url: url.to_string(),
                });
            } else {
                let _ = tx.send(LoadResult::NotMedia {
                    url: url.to_string(),
                    retry_after: STATIC_RETRY_COOLDOWN,
                });
            }
        }
    }
    ctx.request_repaint();
}

/// Resolve common media wrapper URLs (Imgur gifv, YouTube, Twitter/X via fxtwitter, Redgifs) to direct media URLs.
async fn resolve_media_url(http: &reqwest::Client, url: &str) -> (String, bool) {
    let low = url.to_ascii_lowercase();

    // Imgur .gifv -> .mp4
    if low.contains("imgur.com/") && low.split('?').next().unwrap_or("").ends_with(".gifv") {
        let base = url.split('?').next().unwrap_or(url);
        let mp4 = format!("{}.mp4", &base[..base.len() - 5]);
        return (mp4, true);
    }

    // YouTube thumbnail
    if let Some(vid) = extract_youtube_id(url) {
        return (format!("https://i3.ytimg.com/vi/{vid}/hqdefault.jpg"), true);
    }

    // Twitter / X / FixupX / FxTwitter via api.fxtwitter.com
    if let Some(status_path) = extract_twitter_status_path(url) {
        let api_url = format!("https://api.fxtwitter.com/{status_path}");
        if let Ok(resp) = http.get(&api_url).send().await {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(photo) = val.pointer("/tweet/media/photos/0/url").and_then(Value::as_str) {
                    return (photo.to_string(), false);
                }
                if let Some(video) = val.pointer("/tweet/media/videos/0/url").and_then(Value::as_str) {
                    return (video.to_string(), true);
                }
                if let Some(thumb) = val
                    .pointer("/tweet/media/videos/0/thumbnail_url")
                    .and_then(Value::as_str)
                {
                    return (thumb.to_string(), true);
                }
            }
        }
    }

    // Redgifs watch/ifr -> direct mp4 via public temporary token
    if let Some(rg_id) = extract_redgifs_id(url) {
        if let Ok(tok_resp) = http
            .get("https://api.redgifs.com/v2/auth/temporary")
            .send()
            .await
        {
            if let Ok(tok_val) = tok_resp.json::<Value>().await {
                if let Some(token) = tok_val.get("token").and_then(Value::as_str) {
                    let meta_url = format!("https://api.redgifs.com/v2/gifs/{rg_id}");
                    if let Ok(meta_resp) = http
                        .get(&meta_url)
                        .bearer_auth(token)
                        .send()
                        .await
                    {
                        if let Ok(meta) = meta_resp.json::<Value>().await {
                            if let Some(sd) = meta.pointer("/gif/urls/sd").and_then(Value::as_str) {
                                return (sd.to_string(), true);
                            }
                            if let Some(hd) = meta.pointer("/gif/urls/hd").and_then(Value::as_str) {
                                return (hd.to_string(), true);
                            }
                            if let Some(poster) =
                                meta.pointer("/gif/urls/poster").and_then(Value::as_str)
                            {
                                return (poster.to_string(), true);
                            }
                        }
                    }
                }
            }
        }
    }

    // e621 post page -> direct image/webm file URL
    if let Some(post_id) = extract_e621_post_id(url) {
        let api_url = format!("https://e621.net/posts/{post_id}.json");
        if let Ok(resp) = http.get(&api_url).send().await {
            if let Ok(val) = resp.json::<Value>().await {
                if let Some(file_url) = val.pointer("/post/file/url").and_then(Value::as_str) {
                    let is_vid = file_url.ends_with(".webm") || file_url.ends_with(".mp4");
                    return (file_url.to_string(), is_vid);
                }
            }
        }
    }

    (url.to_string(), false)
}

fn extract_e621_post_id(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "e621.net" && !host.ends_with(".e621.net") {
        return None;
    }
    let segs: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    if segs.len() >= 2 && segs[0] == "posts" && segs[1].chars().all(|c| c.is_ascii_digit()) {
        return Some(segs[1].to_string());
    }
    None
}

fn extract_youtube_id(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "youtu.be" {
        let seg = parsed.path().trim_start_matches('/').split('/').next()?;
        if !seg.is_empty() {
            return Some(seg.to_string());
        }
    } else if host.ends_with("youtube.com") {
        if parsed.path() == "/watch" {
            for (k, v) in parsed.query_pairs() {
                if k == "v" && !v.is_empty() {
                    return Some(v.into_owned());
                }
            }
        } else if let Some(rest) = parsed.path().strip_prefix("/shorts/") {
            let seg = rest.split('/').next()?;
            if !seg.is_empty() {
                return Some(seg.to_string());
            }
        }
    }
    None
}

fn extract_twitter_status_path(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    let is_tw = matches!(
        host.trim_start_matches("www."),
        "twitter.com" | "x.com" | "fxtwitter.com" | "fixupx.com" | "vxtwitter.com" | "fixvx.com"
    );
    if !is_tw {
        return None;
    }
    let segs: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    if segs.len() >= 3 && segs[1] == "status" && segs[2].chars().all(|c| c.is_ascii_digit()) {
        return Some(format!("{}/status/{}", segs[0], segs[2]));
    }
    None
}

fn extract_redgifs_id(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if !host.ends_with("redgifs.com") {
        return None;
    }
    let segs: Vec<&str> = parsed.path().trim_matches('/').split('/').collect();
    if segs.len() >= 2 && matches!(segs[0], "watch" | "ifr") && !segs[1].is_empty() {
        return Some(segs[1].to_ascii_lowercase());
    }
    None
}

async fn fetch_and_decode_media(
    http: &reqwest::Client,
    original_url: &str,
) -> Result<(Vec<DecodedFrame>, [u32; 2], bool), Box<dyn std::error::Error + Send + Sync>> {
    let (resolved_url, hinted_video) = resolve_media_url(http, original_url).await;

    let resp = http.get(&resolved_url).send().await?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()).into());
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if let Some(cl) = resp.content_length() {
        if cl as usize > MAX_MEDIA_BYTES {
            return Err("Media exceeds 25 MB preview limit".into());
        }
    }

    let clean_path = resolved_url
        .split('?')
        .next()
        .unwrap_or(&resolved_url)
        .to_ascii_lowercase();

    let is_video_stream = content_type.starts_with("video/")
        || clean_path.ends_with(".mp4")
        || clean_path.ends_with(".webm")
        || clean_path.ends_with(".mov")
        || clean_path.ends_with(".m4v");

    let is_image_stream = content_type.starts_with("image/")
        || clean_path.ends_with(".png")
        || clean_path.ends_with(".jpg")
        || clean_path.ends_with(".jpeg")
        || clean_path.ends_with(".gif")
        || clean_path.ends_with(".webp")
        || clean_path.ends_with(".bmp");

    if !is_video_stream && !is_image_stream {
        return Err(format!("Not media content-type: {content_type}").into());
    }

    let bytes = resp.bytes().await?;
    if bytes.len() > MAX_MEDIA_BYTES {
        return Err("Media exceeds 25 MB preview limit".into());
    }

    if is_video_stream {
        let (frames, size) = decode_video_with_ffmpeg(&bytes).await?;
        return Ok((frames, size, true));
    }

    let is_gif = content_type.contains("gif")
        || clean_path.ends_with(".gif")
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a");

    let max_dim = if clean_path.contains("static.f-list.net/images/charimage/")
        || clean_path.contains("static.f-list.net/images/charinline/")
    {
        MAX_GALLERY_DIM
    } else {
        MAX_EMBED_DIM
    };

    let (frames, size) = decode_image_bytes(bytes.to_vec(), is_gif, max_dim).await?;
    Ok((frames, size, hinted_video))
}

async fn decode_image_bytes(
    bytes: Vec<u8>,
    is_gif_hint: bool,
    max_dim: u32,
) -> Result<(Vec<DecodedFrame>, [u32; 2]), String> {
    let is_gif = is_gif_hint || bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a");
    tokio::task::spawn_blocking(move || -> Result<(Vec<DecodedFrame>, [u32; 2]), String> {
        if is_gif {
            if let Ok(decoder) = GifDecoder::new(Cursor::new(&bytes)) {
                if let Ok(raw_frames) = decoder.into_frames().collect_frames() {
                    let frame_max_dim = if raw_frames.len() > 1 {
                        max_dim.min(MAX_EMBED_ANIM_DIM)
                    } else {
                        max_dim
                    };
                    let mut out = Vec::with_capacity(raw_frames.len().min(60));
                    let mut dims = [0u32; 2];
                    for frame in raw_frames.into_iter().take(60) {
                        let (num, den) = frame.delay().numer_denom_ms();
                        let ms = if den == 0 { 100 } else { (num / den).max(40) };
                        let buf = frame.into_buffer();
                        let mut dyn_img = image::DynamicImage::ImageRgba8(buf);
                        if dyn_img.width() > frame_max_dim || dyn_img.height() > frame_max_dim {
                            dyn_img = dyn_img.thumbnail(frame_max_dim, frame_max_dim);
                        }
                        let rgba = dyn_img.to_rgba8();
                        dims = [rgba.width(), rgba.height()];
                        let img = ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        );
                        out.push(DecodedFrame {
                            image: img,
                            delay: Duration::from_millis(ms as u64),
                        });
                    }
                    if !out.is_empty() {
                        return Ok((out, dims));
                    }
                }
            }
        }
        let mut dyn_img = ImageReader::new(Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| e.to_string())?;
        if dyn_img.width() > max_dim || dyn_img.height() > max_dim {
            dyn_img = dyn_img.resize(max_dim, max_dim, image::imageops::FilterType::Lanczos3);
        }
        let rgba = dyn_img.to_rgba8();
        let dims = [rgba.width(), rgba.height()];
        let img = ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        );
        Ok((
            vec![DecodedFrame {
                image: img,
                delay: Duration::from_millis(100),
            }],
            dims,
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Decode a looping preview clip from video bytes (MP4/WebM/MOV) via system `ffmpeg`.
async fn decode_video_with_ffmpeg(
    video_bytes: &[u8],
) -> Result<(Vec<DecodedFrame>, [u32; 2]), Box<dyn std::error::Error + Send + Sync>> {
    // Write to a temp file because MP4 moov atoms often live at EOF and require seeking
    let tmp_path = std::env::temp_dir().join(format!("horizon_rs_vid_{}.bin", uuid::Uuid::new_v4()));
    {
        let mut f = tokio::fs::File::create(&tmp_path).await?;
        f.write_all(video_bytes).await?;
        f.flush().await?;
    }

    let output = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-i",
            tmp_path.to_str().unwrap_or(""),
            "-t",
            "6",
            "-vf",
            "fps=10,scale='min(420,iw)':-2",
            "-frames:v",
            &MAX_VIDEO_FRAMES.to_string(),
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;

    let _ = tokio::fs::remove_file(&tmp_path).await;
    let out = output?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("ffmpeg failed to decode video preview".into());
    }

    let png_stream = out.stdout;
    let decoded =
        tokio::task::spawn_blocking(move || -> Result<(Vec<DecodedFrame>, [u32; 2]), String> {
            // Split concatenated PNG stream by PNG signature (`\x89PNG\r\n\x1a\n`)
            const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
            let mut offsets = Vec::new();
            let mut i = 0;
            while i + SIG.len() <= png_stream.len() {
                if &png_stream[i..i + SIG.len()] == SIG {
                    offsets.push(i);
                    i += SIG.len();
                } else {
                    i += 1;
                }
            }
            let mut frames = Vec::with_capacity(offsets.len());
            let mut dims = [0u32; 2];
            for idx in 0..offsets.len() {
                let start = offsets[idx];
                let end = offsets.get(idx + 1).copied().unwrap_or(png_stream.len());
                if let Ok(img) = image::load_from_memory_with_format(
                    &png_stream[start..end],
                    image::ImageFormat::Png,
                ) {
                    let rgba = img.to_rgba8();
                    dims = [rgba.width(), rgba.height()];
                    frames.push(DecodedFrame {
                        image: ColorImage::from_rgba_unmultiplied(
                            [rgba.width() as usize, rgba.height() as usize],
                            rgba.as_raw(),
                        ),
                        delay: Duration::from_millis(100), // 10 fps
                    });
                }
            }
            if frames.is_empty() {
                return Err("No video frames decoded".into());
            }
            Ok((frames, dims))
        })
        .await
        .map_err(|e| e.to_string())??;

    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disk_cache_routing_and_sanitization() {
        let root = Path::new("/tmp/horizon_cache_test");
        let av = disk_cache_target(root, "https://static.f-list.net/images/avatar/test%20user.png")
            .expect("avatar cached");
        assert!(av.file_path.starts_with(root.join("avatars")));
        assert!(!av.file_path.to_string_lossy().contains(".."));

        let ei = disk_cache_target(root, "https://static.f-list.net/images/eicon/my_icon.gif")
            .expect("eicon cached");
        assert!(ei.file_path.starts_with(root.join("eicons")));

        assert!(disk_cache_target(root, "https://example.com/random.png").is_none());

        let trav = sanitize_cache_filename("../../etc/passwd?x=1");
        assert!(!trav.contains(".."));
        assert!(!trav.contains('/'));
    }

    #[test]
    fn test_cache_meta_roundtrip_and_prune() {
        let dir = std::env::temp_dir().join(format!("horizon_rs_cache_ut_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let meta_path = dir.join("a.png.meta");
        let m = CacheMeta {
            etag: Some("\"v1\"".into()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
        };
        write_cache_meta(&meta_path, &m);
        assert_eq!(read_cache_meta(&meta_path), m);

        for name in ["a.png", "b.png", "c.png"] {
            std::fs::write(dir.join(name), b"png").unwrap();
            std::fs::write(dir.join(format!("{name}.meta")), b"etag: 1\n").unwrap();
        }
        prune_cache_dir(&dir, 2);
        let remaining: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".png"))
            .collect();
        assert_eq!(remaining.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_fetch_priority_orders_newest_visible_first() {
        let mut pending = HashMap::new();
        pending.insert("oldest_offscreen".to_string(), 0);
        pending.insert("newer_offscreen".to_string(), 42);
        pending.insert("sidebar_avatar".to_string(), DEFAULT_FETCH_PRIORITY);
        pending.insert("older_visible".to_string(), 100_090);
        pending.insert("newest_visible".to_string(), 100_099);

        let mut order = Vec::new();
        while let Some(url) = pop_highest_priority_pending(&mut pending) {
            order.push(url);
        }
        assert_eq!(
            order,
            vec![
                "newest_visible",
                "older_visible",
                "sidebar_avatar",
                "newer_offscreen",
                "oldest_offscreen",
            ]
        );
    }
}
