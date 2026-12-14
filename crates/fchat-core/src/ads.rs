use rand::seq::SliceRandom;
use rand::Rng;
use regex::Regex;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Horizon `AdManager` timing constants.
pub const DEFAULT_CAMPAIGN_DURATION: Duration = Duration::from_secs(3 * 3600);
pub const START_VARIANCE_SECS: u64 = 180; // 3m
pub const POST_VARIANCE_SECS: u64 = 480; // 8m
pub const MIN_POST_DELAY_SECS: u64 = 90; // 1.5m

/// Parse channel description overrides like `[ads: 30m]` or `[ads: 1h]` (Horizon's `determineNextAdDelayMs`).
pub fn parse_description_ad_delay(description: &str) -> Duration {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)\[\s*ads:\s*([0-9.]+)\s*(m|mins?|minutes?|h|hrs?|hours?|s|secs?|seconds?)\.?\s*]")
            .expect("valid ad delay regex")
    });
    if let Some(caps) = re.captures(description) {
        if let Ok(num) = caps[1].parse::<f64>() {
            let unit = caps[2].to_ascii_lowercase();
            let secs = if unit.starts_with('h') {
                num * 3600.0
            } else if unit.starts_with('m') {
                num * 60.0
            } else {
                num
            };
            let clamped = (secs.round() as u64).max(MIN_POST_DELAY_SECS);
            return Duration::from_secs(clamped);
        }
    }
    Duration::from_secs(MIN_POST_DELAY_SECS)
}

#[derive(Debug, Clone)]
pub struct ChannelAdRunner {
    pub active: bool,
    pub ads: Vec<String>,
    pub random_order: bool,
    pub index: usize,
    pub next_post_due: Option<Instant>,
    pub expire_due: Option<Instant>,
    pub min_post_delay_secs: u64,
    pub manual_cooldown_until: Option<Instant>,
}

impl Default for ChannelAdRunner {
    fn default() -> Self {
        Self {
            active: false,
            ads: Vec::new(),
            random_order: false,
            index: 0,
            next_post_due: None,
            expire_due: None,
            min_post_delay_secs: 600,
            manual_cooldown_until: None,
        }
    }
}

impl ChannelAdRunner {
    pub fn start(
        &mut self,
        mut ads: Vec<String>,
        random_order: bool,
        timeout: Duration,
        min_post_delay_secs: u64,
        lfrp_flood_secs: u64,
    ) {
        ads.retain(|a| !a.trim().is_empty());
        if ads.is_empty() {
            self.stop();
            return;
        }
        let mut rng = rand::thread_rng();
        if random_order {
            ads.shuffle(&mut rng);
        }
        let now = Instant::now();
        let start_jitter = rng.gen_range(2..=START_VARIANCE_SECS.min(30));
        let floor_due = self
            .manual_cooldown_until
            .unwrap_or(now)
            .max(now + Duration::from_secs(start_jitter));

        self.active = true;
        self.ads = ads;
        self.random_order = random_order;
        self.index = 0;
        self.min_post_delay_secs = min_post_delay_secs.max(lfrp_flood_secs);
        self.next_post_due = Some(floor_due);
        self.expire_due = Some(now + timeout);
    }

    pub fn stop(&mut self) {
        self.active = false;
        self.next_post_due = None;
        self.expire_due = None;
    }

    pub fn renew(&mut self) {
        if self.active {
            self.expire_due = Some(Instant::now() + DEFAULT_CAMPAIGN_DURATION);
        }
    }

    pub fn skip_current(&mut self) {
        if !self.ads.is_empty() {
            self.index = (self.index + 1) % self.ads.len();
        }
    }

    pub fn current_ad(&self) -> Option<&str> {
        self.ads.get(self.index).map(String::as_str)
    }

    pub fn is_due(&self) -> bool {
        if !self.active || self.ads.is_empty() {
            return false;
        }
        let now = Instant::now();
        if let Some(exp) = self.expire_due {
            if now >= exp {
                return false;
            }
        }
        self.next_post_due.map(|d| now >= d).unwrap_or(false)
    }

    pub fn check_expired(&mut self) -> bool {
        if self.active {
            if let Some(exp) = self.expire_due {
                if Instant::now() >= exp {
                    self.stop();
                    return true;
                }
            }
        }
        false
    }

    /// Advance index and compute next post time after an ad was successfully sent.
    pub fn record_sent(&mut self, channel_description: &str, lfrp_flood_secs: u64) {
        let now = Instant::now();
        self.manual_cooldown_until = Some(now + Duration::from_secs(lfrp_flood_secs));
        if !self.active || self.ads.is_empty() {
            return;
        }
        self.index = (self.index + 1) % self.ads.len();
        if self.index == 0 && self.random_order {
            let mut rng = rand::thread_rng();
            self.ads.shuffle(&mut rng);
        }
        let mut rng = rand::thread_rng();
        let variance = rng.gen_range(0..=POST_VARIANCE_SECS);
        let desc_delay = parse_description_ad_delay(channel_description).as_secs();
        let base_delay = self.min_post_delay_secs.max(lfrp_flood_secs).max(desc_delay);
        self.next_post_due = Some(now + Duration::from_secs(base_delay + variance));
    }

    pub fn remaining_manual_cooldown_secs(&self) -> u64 {
        self.manual_cooldown_until
            .and_then(|t| t.checked_duration_since(Instant::now()))
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub fn remaining_next_auto_secs(&self) -> Option<u64> {
        if !self.active {
            return None;
        }
        Some(
            self.next_post_due
                .and_then(|t| t.checked_duration_since(Instant::now()))
                .map(|d| d.as_secs())
                .unwrap_or(0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_description_ad_delay() {
        assert_eq!(
            parse_description_ad_delay("Welcome! [ads: 30m] please respect."),
            Duration::from_secs(1800)
        );
        assert_eq!(
            parse_description_ad_delay("Rule: [ads: 1.5 hours]"),
            Duration::from_secs(5400)
        );
        assert_eq!(
            parse_description_ad_delay("No tag here"),
            Duration::from_secs(MIN_POST_DELAY_SECS)
        );
    }
}
