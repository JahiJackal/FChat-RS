//! Cross-tab shared F-Chat server state (`characters` & `user_ads`).
//!
//! All character tabs connected to the same F-Chat host share a single online character
//! table (~25k-35k users) and a single bounded `user_ads` cache instead of duplicating
//! them per tab. Per-character relationship state (`character_friend_list`, `friend_sources`)
//! remains on each `ChatSession`.

use crate::session::UserAdEntry;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use fchat_protocol::{Character, Status};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// Maximum number of distinct ad senders retained in the shared `user_ads` cache.
pub const MAX_AD_SENDERS: usize = 600;
/// Maximum number of distinct recent ads retained per sender.
pub const MAX_ADS_PER_SENDER: usize = 4;
/// Maximum age of cached ads before pruning when the sender table exceeds `MAX_AD_SENDERS`.
pub const USER_AD_TTL_HOURS: i64 = 4;

#[derive(Clone, Default)]
pub struct SharedServerState {
    characters: Arc<RwLock<HashMap<String, Character>>>,
    user_ads: Arc<RwLock<HashMap<String, Vec<UserAdEntry>>>>,
    connected_tabs: Arc<RwLock<HashSet<String>>>,
}

impl SharedServerState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn characters_read(&self) -> RwLockReadGuard<'_, HashMap<String, Character>> {
        self.characters
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn characters_write(&self) -> RwLockWriteGuard<'_, HashMap<String, Character>> {
        self.characters
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn with_character<R>(&self, name: &str, f: impl FnOnce(&Character) -> R) -> Option<R> {
        let guard = self.characters_read();
        guard.get(&name.to_lowercase()).map(f)
    }

    pub fn get_character_cloned(&self, name: &str) -> Option<Character> {
        let guard = self.characters_read();
        guard.get(&name.to_lowercase()).cloned()
    }

    pub fn with_character_mut<R>(&self, name: &str, f: impl FnOnce(&mut Character) -> R) -> R {
        let mut guard = self.characters_write();
        let key = name.to_lowercase();
        let entry = guard.entry(key).or_insert_with(|| Character::new(name));
        f(entry)
    }

    pub fn mark_tab_connected(&self, own_character: &str) {
        let mut tabs = self
            .connected_tabs
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        tabs.insert(own_character.to_lowercase());
    }

    /// Unregister `own_character` as connected. Returns `true` if no other tabs remain
    /// connected on this server (and marks all cached characters `Status::Offline`).
    pub fn mark_tab_disconnected(&self, own_character: &str) -> bool {
        let is_last = {
            let mut tabs = self
                .connected_tabs
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            tabs.remove(&own_character.to_lowercase());
            tabs.is_empty()
        };
        if is_last {
            let mut chars = self.characters_write();
            for ch in chars.values_mut() {
                ch.status = Status::Offline;
            }
        }
        is_last
    }

    /// Record an RP ad posted by `character` in `channel_id`.
    /// Deduplicates by ad `text` across all channels—if the same ad is posted to multiple
    /// channels, the text is stored once and all channels are recorded on the entry.
    pub fn record_user_ad(
        &self,
        character: &str,
        channel_id: &str,
        channel_name: &str,
        time: DateTime<Utc>,
        text: &str,
    ) {
        let mut ads = self
            .user_ads
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let key = character.to_lowercase();
        let entries = ads.entry(key).or_default();

        if let Some(pos) = entries.iter().position(|e| e.text == text) {
            let mut existing = entries.remove(pos);
            if time > existing.time {
                existing.time = time;
            }
            if let Some(ch_pos) = existing
                .channels
                .iter()
                .position(|(cid, _)| cid.eq_ignore_ascii_case(channel_id))
            {
                let item = existing.channels.remove(ch_pos);
                existing.channels.insert(0, item);
            } else {
                existing
                    .channels
                    .insert(0, (channel_id.to_string(), channel_name.to_string()));
            }
            entries.insert(0, existing);
        } else {
            entries.insert(
                0,
                UserAdEntry {
                    channels: vec![(channel_id.to_string(), channel_name.to_string())],
                    time,
                    text: text.to_string(),
                },
            );
            entries.truncate(MAX_ADS_PER_SENDER);
        }

        if ads.len() > MAX_AD_SENDERS {
            prune_user_ads(&mut ads, time, MAX_AD_SENDERS, USER_AD_TTL_HOURS);
        }
    }

    /// Return all recent RP ads seen from `character` across all tabs (newest first).
    pub fn ads_by_character(&self, character: &str) -> Vec<UserAdEntry> {
        let ads = self
            .user_ads
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ads.get(&character.to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    /// Return the count of cached RP ads for `character` without cloning.
    pub fn ad_count_by_character(&self, character: &str) -> usize {
        let ads = self
            .user_ads
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        ads.get(&character.to_lowercase())
            .map(Vec::len)
            .unwrap_or(0)
    }

    /// Return the number of distinct senders currently cached in `user_ads`.
    pub fn user_ad_sender_count(&self) -> usize {
        self.user_ads
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }
}

fn prune_user_ads(
    ads: &mut HashMap<String, Vec<UserAdEntry>>,
    now: DateTime<Utc>,
    max_senders: usize,
    ttl_hours: i64,
) {
    let cutoff = now - ChronoDuration::hours(ttl_hours);
    ads.retain(|_, list| {
        list.retain(|e| e.time >= cutoff);
        !list.is_empty()
    });
    if ads.len() <= max_senders {
        return;
    }
    // Trim down to 90% of `max_senders` by evicting senders whose newest ad is oldest.
    let target = (max_senders * 9) / 10;
    let mut by_newest: Vec<(String, DateTime<Utc>)> = ads
        .iter()
        .map(|(k, v)| {
            let newest = v.first().map(|e| e.time).unwrap_or(DateTime::<Utc>::MIN_UTC);
            (k.clone(), newest)
        })
        .collect();
    by_newest.sort_unstable_by_key(|(_, ts)| *ts);
    let to_drop = ads.len().saturating_sub(target);
    for (k, _) in by_newest.into_iter().take(to_drop) {
        ads.remove(&k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disconnect_keeps_online_status_while_other_tab_connected() {
        let shared = SharedServerState::new();
        shared.mark_tab_connected("Alice");
        shared.mark_tab_connected("Bob");
        shared.with_character_mut("Charlie", |c| c.status = Status::Looking);

        // Alice disconnects while Bob is still connected -> Charlie stays Looking
        assert!(!shared.mark_tab_disconnected("Alice"));
        assert_eq!(
            shared.with_character("Charlie", |c| c.status),
            Some(Status::Looking)
        );

        // Bob disconnects (last tab) -> Charlie marked Offline
        assert!(shared.mark_tab_disconnected("Bob"));
        assert_eq!(
            shared.with_character("Charlie", |c| c.status),
            Some(Status::Offline)
        );
    }

    #[test]
    fn test_user_ads_shared_dedup_across_channels_and_pruned_at_cap() {
        let shared = SharedServerState::new();
        let now = Utc::now();
        shared.record_user_ad("Alice", "Frontpage", "Frontpage", now, "LF RP!");
        shared.record_user_ad("Alice", "Fantasy", "Fantasy", now, "LF RP!");
        assert_eq!(shared.ad_count_by_character("alice"), 1);
        let alice_ads = shared.ads_by_character("ALICE");
        assert_eq!(alice_ads[0].text, "LF RP!");
        assert_eq!(alice_ads[0].channels.len(), 2);
        assert_eq!(alice_ads[0].channels[0].0, "Fantasy");
        assert_eq!(alice_ads[0].channels[1].0, "Frontpage");

        // Cap at MAX_ADS_PER_SENDER (4) distinct ads per character
        for i in 0..6 {
            shared.record_user_ad("Bob", "Frontpage", "Frontpage", now, &format!("Ad {i}"));
        }
        assert_eq!(shared.ad_count_by_character("bob"), MAX_ADS_PER_SENDER);

        // Verify pruning drops expired and oldest senders beyond cap
        let mut map = HashMap::new();
        for i in 0..20 {
            let ts = now - ChronoDuration::minutes(i);
            map.insert(
                format!("user_{i}"),
                vec![UserAdEntry {
                    channels: vec![("c".into(), "C".into())],
                    time: ts,
                    text: "ad".into(),
                }],
            );
        }
        prune_user_ads(&mut map, now, 10, 4);
        assert!(map.len() <= 10);
        assert!(map.contains_key("user_0"));
        assert!(!map.contains_key("user_19"));
    }
}
