use crate::safe_path_component;
use fchat_protocol::ChannelMode;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    #[default]
    DefaultNavy,
    Dark,
    Light,
    Dracula,
    Mocha,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 5] = [
        ThemeKind::DefaultNavy,
        ThemeKind::Dark,
        ThemeKind::Light,
        ThemeKind::Dracula,
        ThemeKind::Mocha,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ThemeKind::DefaultNavy => "Horizon Default (Navy)",
            ThemeKind::Dark => "Pure Dark",
            ThemeKind::Light => "Light",
            ThemeKind::Dracula => "Dracula",
            ThemeKind::Mocha => "Catppuccin Mocha",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ColorblindMode {
    #[default]
    None,
    Protanopia,
    Deuteranopia,
    Tritanopia,
}

impl ColorblindMode {
    pub const ALL: [ColorblindMode; 4] = [
        ColorblindMode::None,
        ColorblindMode::Protanopia,
        ColorblindMode::Deuteranopia,
        ColorblindMode::Tritanopia,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Protanopia => "Protanopia / Red-Green",
            Self::Deuteranopia => "Deuteranopia / Red-Green",
            Self::Tritanopia => "Tritanopia / Blue-Yellow",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ChatLayoutMode {
    Classic,
    #[default]
    Modern,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum GalleryMode {
    /// Clean aspect-preserving thumbnail grid with full-resolution hover preview (default).
    #[default]
    HoverGrid,
    /// Compact grid with captions & click-to-lightbox (plus hover preview).
    Thumbnails,
    /// Full-width high-resolution vertical feed with full descriptions.
    FullView,
}

impl GalleryMode {
    pub fn label(&self) -> &'static str {
        match self {
            Self::HoverGrid => "Hover Grid",
            Self::Thumbnails => "Cards",
            Self::FullView => "Full Size",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TriState {
    #[default]
    Default,
    True,
    False,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub account: String,
    pub host: String,
    pub save_login: bool,
    pub auto_login: bool,
    pub theme: ThemeKind,
    pub colorblind_mode: ColorblindMode,
    pub layout_mode: ChatLayoutMode,
    pub message_grouping: bool,
    pub show_avatars: bool,
    pub show_horizon_portraits: bool,
    pub animated_eicons: bool,
    pub use_12_hour_time: bool,
    pub show_seconds: bool,
    pub enter_send: bool,
    pub play_sound: bool,
    pub sound_volume: f32,
    pub desktop_notifications: bool,
    pub always_notify: bool,
    pub highlight_self: bool,
    pub highlight_words: Vec<String>,
    pub highlight_users: Vec<String>,
    pub disallowed_tags: Vec<String>,
    pub log_messages: bool,
    pub log_channels: bool,
    pub log_ads: bool,
    pub event_messages_in_active_tab: bool,
    pub show_signin_notifications: bool,
    pub show_join_messages: bool,
    pub show_gender_markers: bool,
    pub idle_timer_minutes: u32,
    pub font_size: f32,
    pub custom_font_path: Option<PathBuf>,
    pub pinned_characters: Vec<String>,
    pub custom_log_dir: Option<PathBuf>,
    pub gallery_mode: GalleryMode,
    pub gallery_thumb_size: f32,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            account: String::new(),
            host: fchat_protocol::DEFAULT_WS_URL.to_string(),
            save_login: true,
            auto_login: false,
            theme: ThemeKind::DefaultNavy,
            colorblind_mode: ColorblindMode::None,
            layout_mode: ChatLayoutMode::Modern,
            message_grouping: true,
            show_avatars: true,
            show_horizon_portraits: true,
            animated_eicons: true,
            use_12_hour_time: false,
            show_seconds: false,
            enter_send: true,
            play_sound: true,
            sound_volume: 0.7,
            desktop_notifications: true,
            always_notify: false,
            highlight_self: true,
            highlight_words: Vec::new(),
            highlight_users: Vec::new(),
            disallowed_tags: Vec::new(),
            log_messages: true,
            log_channels: true,
            log_ads: false,
            event_messages_in_active_tab: true,
            show_signin_notifications: true,
            show_join_messages: false,
            show_gender_markers: false,
            idle_timer_minutes: 0,
            font_size: 14.0,
            custom_font_path: None,
            pinned_characters: Vec::new(),
            custom_log_dir: None,
            gallery_mode: GalleryMode::HoverGrid,
            gallery_thumb_size: 160.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelGroup {
    pub id: String,
    pub name: String,
    pub collapsed: bool,
    pub channels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AdEntry {
    pub id: String,
    pub disabled: bool,
    pub tags: Vec<String>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChannelAdSettings {
    pub ads: Vec<String>,
    pub random_order: bool,
    pub last_ad_timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationSettings {
    pub notify: TriState,
    pub highlight: TriState,
    pub join_messages: TriState,
    pub log_messages: TriState,
    pub default_highlights: bool,
    pub highlight_words: Vec<String>,
    pub highlight_users: Vec<String>,
    pub muted: bool,
    pub ad_settings: ChannelAdSettings,
}

impl Default for ConversationSettings {
    fn default() -> Self {
        Self {
            notify: TriState::Default,
            highlight: TriState::Default,
            join_messages: TriState::Default,
            log_messages: TriState::Default,
            default_highlights: true,
            highlight_words: Vec::new(),
            highlight_users: Vec::new(),
            muted: false,
            ad_settings: ChannelAdSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CharacterSettings {
    pub pinned_channels: Vec<String>,
    pub pinned_private: Vec<String>,
    pub channel_groups: Vec<ChannelGroup>,
    pub channel_modes: HashMap<String, ChannelMode>,
    pub conversation_settings: HashMap<String, ConversationSettings>,
    pub recent_private: Vec<String>,
    pub recent_channels: Vec<(String, String)>,
    pub hidden_users: Vec<String>,
    pub ads: Vec<AdEntry>,
    pub status_history: Vec<String>,
    pub status_pins: Vec<String>,
    pub favorite_eicons: Vec<String>,
    pub recent_eicons: Vec<String>,
    pub highlight_words: Vec<String>,
    pub highlight_users: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SettingsStore {
    data_dir: PathBuf,
}

impl SettingsStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn load_general(&self) -> GeneralSettings {
        let path = self.data_dir.join("general_settings.json");
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_general(&self, settings: &GeneralSettings) {
        let _ = fs::create_dir_all(&self.data_dir);
        let path = self.data_dir.join("general_settings.json");
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = fs::write(path, json);
        }
    }

    fn char_settings_path(&self, character: &str) -> PathBuf {
        self.data_dir
            .join(safe_path_component(character))
            .join("character_settings.json")
    }

    pub fn load_character(&self, character: &str) -> CharacterSettings {
        let path = self.char_settings_path(character);
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_character(&self, character: &str, settings: &CharacterSettings) {
        let path = self.char_settings_path(character);
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(settings) {
            let _ = fs::write(path, json);
        }
    }

    /// Store password in OS keyring if available, falling back to an obfuscated file in data_dir.
    pub fn save_password(&self, account: &str, password: &str) {
        if let Ok(entry) = keyring::Entry::new("fchat-rs-flist", account) {
            if entry.set_password(password).is_ok() {
                return;
            }
        }
        // Fallback when OS keyring daemon is unavailable
        let _ = fs::create_dir_all(&self.data_dir);
        let path = self
            .data_dir
            .join(format!(".cred_{}", safe_path_component(account)));
        let obfuscated: Vec<u8> = password
            .as_bytes()
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ (0xA5u8.wrapping_add((i as u8).wrapping_mul(17))))
            .collect();
        let _ = fs::write(&path, obfuscated);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    }

    pub fn load_password(&self, account: &str) -> Option<String> {
        if account.is_empty() {
            return None;
        }
        for service in ["fchat-rs-flist", "horizon-rs-flist"] {
            if let Ok(entry) = keyring::Entry::new(service, account) {
                if let Ok(pw) = entry.get_password() {
                    if !pw.is_empty() {
                        return Some(pw);
                    }
                }
            }
        }
        let path = self
            .data_dir
            .join(format!(".cred_{}", safe_path_component(account)));
        let bytes = fs::read(&path).ok()?;
        let decoded: Vec<u8> = bytes
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ (0xA5u8.wrapping_add((i as u8).wrapping_mul(17))))
            .collect();
        String::from_utf8(decoded).ok()
    }

    pub fn clear_password(&self, account: &str) {
        for service in ["fchat-rs-flist", "horizon-rs-flist"] {
            if let Ok(entry) = keyring::Entry::new(service, account) {
                let _ = entry.delete_credential();
            }
        }
        let path = self
            .data_dir
            .join(format!(".cred_{}", safe_path_component(account)));
        let _ = fs::remove_file(path);
    }

    fn eicon_cache_path(&self) -> PathBuf {
        self.data_dir.join("eicon_index.cache")
    }

    /// Load the locally cached eicon index (`(as_of_unix_secs, names)`).
    pub fn load_eicon_cache(&self) -> Option<(i64, Vec<String>)> {
        let text = fs::read_to_string(self.eicon_cache_path()).ok()?;
        let mut lines = text.lines();
        let first = lines.next()?.trim();
        let as_of = first.strip_prefix("# As Of:")?.trim().parse::<i64>().ok()?;
        let names: Vec<String> = lines
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(String::from)
            .collect();
        if names.is_empty() || as_of <= 0 {
            return None;
        }
        Some((as_of, names))
    }

    /// Persist the eicon index and its `# As Of:` server timestamp to disk.
    pub fn save_eicon_cache(&self, as_of: i64, names: &[String]) {
        if names.is_empty() || as_of <= 0 {
            return;
        }
        let _ = fs::create_dir_all(&self.data_dir);
        let path = self.eicon_cache_path();
        let tmp_path = self.data_dir.join("eicon_index.cache.tmp");
        let mut buf = String::with_capacity(32 + names.len() * 14);
        buf.push_str("# As Of: ");
        buf.push_str(&as_of.to_string());
        buf.push('\n');
        for name in names {
            buf.push_str(name);
            buf.push('\n');
        }
        if fs::write(&tmp_path, buf).is_ok() {
            let _ = fs::rename(&tmp_path, &path);
        }
    }
}
