//! Hybrid RAM texture eviction policy for `ImageCache`:
//! 1. **Tiered periodic idle-TTL sweep**: evicts heavy textures (`>= 512 KB`, such as full-res
//!    gallery photos and multi-frame GIFs/videos) after 10 minutes without being rendered, and
//!    small textures (avatars, static eicons) after 60 minutes without being rendered.
//! 2. **Byte-budget LRU ceiling** (`180 MB` default, plus safety count cap): prevents browsing
//!    bursts from spiking RAM/VRAM while always protecting textures rendered in the last 2 frames
//!    so visible avatars and eicons never blink or thrash.

use std::time::{Duration, Instant};

/// Soft decoded RGBA texture memory ceiling in RAM/VRAM (~180 MB).
pub const MAX_RAM_TEXTURE_BYTES: usize = 180 * 1024 * 1024;
/// Textures at or above this decoded RGBA size (512 KB) use the shorter heavy-media idle TTL.
pub const HEAVY_TEXTURE_THRESHOLD_BYTES: usize = 512 * 1024;
/// Idle TTL for small textures (avatars, static eicons).
pub const SMALL_TEXTURE_IDLE_TTL: Duration = Duration::from_secs(60 * 60);
/// Idle TTL for heavy textures (gallery images, animated GIFs/eicons, video embeds).
pub const HEAVY_TEXTURE_IDLE_TTL: Duration = Duration::from_secs(10 * 60);
/// How often to run the periodic idle-TTL sweep even when no new textures were uploaded.
pub const PERIODIC_SWEEP_INTERVAL: Duration = Duration::from_secs(60);

/// Estimate the uncompressed RGBA memory footprint of a decoded texture entry (in bytes).
pub fn estimate_texture_bytes(size: [u32; 2], frame_count: usize) -> usize {
    let w = (size[0] as usize).max(1);
    let h = (size[1] as usize).max(1);
    let frames = frame_count.max(1);
    w.saturating_mul(h)
        .saturating_mul(4)
        .saturating_mul(frames)
}

pub struct EvictCandidate<'a> {
    pub key: &'a str,
    pub bytes: usize,
    pub last_used_frame: u64,
    pub last_used_at: Instant,
}

/// Select cache keys to evict using tiered idle-TTL expiry followed by a byte-budget & count LRU pass.
/// Never evicts any entry rendered within the last 2 frames (`last_used_frame >= current_frame - 2`).
pub fn select_evictions(
    entries: &[EvictCandidate<'_>],
    current_frame: u64,
    now: Instant,
    max_bytes: usize,
    max_count: usize,
    run_ttl_sweep: bool,
) -> Vec<String> {
    let min_protected_frame = current_frame.saturating_sub(2);
    let mut to_evict: Vec<String> = Vec::new();
    let mut remaining_bytes: usize = 0;
    let mut remaining_count: usize = 0;
    let mut lru_pool: Vec<&EvictCandidate<'_>> = Vec::new();

    for entry in entries {
        let protected = entry.last_used_frame >= min_protected_frame;
        if !protected && run_ttl_sweep {
            let idle = now.saturating_duration_since(entry.last_used_at);
            let ttl = if entry.bytes >= HEAVY_TEXTURE_THRESHOLD_BYTES {
                HEAVY_TEXTURE_IDLE_TTL
            } else {
                SMALL_TEXTURE_IDLE_TTL
            };
            if idle >= ttl {
                to_evict.push(entry.key.to_string());
                continue;
            }
        }
        remaining_bytes = remaining_bytes.saturating_add(entry.bytes);
        remaining_count += 1;
        if !protected {
            lru_pool.push(entry);
        }
    }

    if remaining_bytes <= max_bytes && remaining_count <= max_count {
        return to_evict;
    }

    // Trim with ~10% headroom when over the byte/count ceiling so we don't re-sort every upload.
    let target_bytes = (max_bytes * 9) / 10;
    let target_count = (max_count * 9) / 10;

    lru_pool.sort_unstable_by_key(|e| (e.last_used_frame, e.last_used_at));
    for entry in lru_pool {
        if remaining_bytes <= target_bytes && remaining_count <= target_count {
            break;
        }
        to_evict.push(entry.key.to_string());
        remaining_bytes = remaining_bytes.saturating_sub(entry.bytes);
        remaining_count = remaining_count.saturating_sub(1);
    }

    to_evict
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tiered_ttl_evicts_heavy_after_10m_and_keeps_small_until_60m() {
        let now = Instant::now();
        let entries = vec![
            // Heavy (16 MB gallery image), idle 12 minutes -> should be evicted
            EvictCandidate {
                key: "gallery_old",
                bytes: 16 * 1024 * 1024,
                last_used_frame: 10,
                last_used_at: now - Duration::from_secs(12 * 60),
            },
            // Small (40 KB avatar), idle 12 minutes -> should stay
            EvictCandidate {
                key: "avatar_recent",
                bytes: 40 * 1024,
                last_used_frame: 10,
                last_used_at: now - Duration::from_secs(12 * 60),
            },
            // Small (40 KB avatar), idle 65 minutes -> should be evicted
            EvictCandidate {
                key: "avatar_old",
                bytes: 40 * 1024,
                last_used_frame: 5,
                last_used_at: now - Duration::from_secs(65 * 60),
            },
            // Heavy but rendered on current frame -> must be protected!
            EvictCandidate {
                key: "gallery_active",
                bytes: 16 * 1024 * 1024,
                last_used_frame: 99,
                last_used_at: now - Duration::from_secs(30 * 60),
            },
        ];

        let evicted = select_evictions(&entries, 100, now, MAX_RAM_TEXTURE_BYTES, 2400, true);
        assert!(evicted.contains(&"gallery_old".to_string()));
        assert!(evicted.contains(&"avatar_old".to_string()));
        assert!(!evicted.contains(&"avatar_recent".to_string()));
        assert!(!evicted.contains(&"gallery_active".to_string()));
    }

    #[test]
    fn test_byte_budget_lru_evicts_oldest_heavy_entries_first() {
        let now = Instant::now();
        let mb = 1024 * 1024;
        let entries = vec![
            EvictCandidate {
                key: "old_gif",
                bytes: 60 * mb,
                last_used_frame: 10,
                last_used_at: now - Duration::from_secs(120),
            },
            EvictCandidate {
                key: "mid_gallery",
                bytes: 60 * mb,
                last_used_frame: 50,
                last_used_at: now - Duration::from_secs(60),
            },
            EvictCandidate {
                key: "newest_avatar",
                bytes: 10 * mb,
                last_used_frame: 90,
                last_used_at: now - Duration::from_secs(5),
            },
        ];

        // Ceiling = 100 MB (target with 10% headroom = 90 MB); total = 130 MB -> evicts old_gif (60 MB)
        let evicted = select_evictions(&entries, 100, now, 100 * mb, 2400, false);
        assert_eq!(evicted, vec!["old_gif".to_string()]);
    }
}
