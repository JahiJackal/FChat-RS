use crate::safe_path_component;
use fchat_protocol::ChannelMode;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeKind {
    #[default]
    DefaultNavy,
    Dark,
    TruePureDark,
    Light,
    Dracula,
    Latte,
    Frappe,
    Macchiato,
    Mocha,
}

impl ThemeKind {
    pub const ALL: [ThemeKind; 9] = [
        ThemeKind::DefaultNavy,
        ThemeKind::Dark,
        ThemeKind::TruePureDark,
        ThemeKind::Light,
        ThemeKind::Dracula,
        ThemeKind::Latte,
        ThemeKind::Frappe,
        ThemeKind::Macchiato,
        ThemeKind::Mocha,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            ThemeKind::DefaultNavy => "Horizon Default (Navy)",
            ThemeKind::Dark => "Pure Dark",
            ThemeKind::TruePureDark => "True Pure Dark",
            ThemeKind::Light => "Light",
            ThemeKind::Dracula => "Dracula",
            ThemeKind::Latte => "Catppuccin Latte",
            ThemeKind::Frappe => "Catppuccin Frappé",
            ThemeKind::Macchiato => "Catppuccin Macchiato",
            ThemeKind::Mocha => "Catppuccin Mocha",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum EmojiStyle {
    #[default]
    FluentFlat,
    Fluent3d,
    Twemoji,
    NotoColor,
    OpenMojiColor,
    OpenMojiBlack,
    NotoMono,
}

impl EmojiStyle {
    pub const ALL: [EmojiStyle; 7] = [
        EmojiStyle::FluentFlat,
        EmojiStyle::Fluent3d,
        EmojiStyle::Twemoji,
        EmojiStyle::NotoColor,
        EmojiStyle::OpenMojiColor,
        EmojiStyle::OpenMojiBlack,
        EmojiStyle::NotoMono,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::FluentFlat => "Microsoft Fluent (Flat)",
            Self::Fluent3d => "Microsoft Fluent (3D)",
            Self::Twemoji => "Twemoji (Discord / Twitter)",
            Self::NotoColor => "Google Noto Color",
            Self::OpenMojiColor => "OpenMoji Color",
            Self::OpenMojiBlack => "OpenMoji Black (Tinted)",
            Self::NotoMono => "Noto Emoji (Monochrome)",
        }
    }

    pub fn cache_key(&self) -> &'static str {
        match self {
            Self::FluentFlat => "fluent_flat",
            Self::Fluent3d => "fluent_3d",
            Self::Twemoji => "twemoji",
            Self::NotoColor => "noto_color",
            Self::OpenMojiColor => "openmoji_color",
            Self::OpenMojiBlack => "openmoji_black",
            Self::NotoMono => "noto_mono",
        }
    }

    pub fn is_tinted_mono(&self) -> bool {
        matches!(self, Self::OpenMojiBlack)
    }

    pub fn uses_font_only(&self) -> bool {
        matches!(self, Self::NotoMono)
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
pub enum MediaEmbedPolicy {
    /// Embed media automatically in DMs with friends and bookmarks (default).
    #[default]
    FriendsAndBookmarks,
    /// Embed media automatically only in DMs with friends.
    FriendsOnly,
    /// Embed media automatically in all DMs and channels.
    Always,
    /// Never embed media automatically (per-conversation overrides still apply).
    Never,
}

impl MediaEmbedPolicy {
    pub const ALL: [MediaEmbedPolicy; 4] = [
        MediaEmbedPolicy::FriendsAndBookmarks,
        MediaEmbedPolicy::FriendsOnly,
        MediaEmbedPolicy::Always,
        MediaEmbedPolicy::Never,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::FriendsAndBookmarks => "Only with friends and bookmarks",
            Self::FriendsOnly => "Only with friends",
            Self::Always => "Always",
            Self::Never => "Never",
        }
    }

    pub fn allows_by_default(
        &self,
        is_dm: bool,
        is_console: bool,
        is_friend: bool,
        is_bookmarked: bool,
    ) -> bool {
        if is_console {
            return false;
        }
        match self {
            Self::FriendsAndBookmarks => is_dm && (is_friend || is_bookmarked),
            Self::FriendsOnly => is_dm && is_friend,
            Self::Always => true,
            Self::Never => false,
        }
    }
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

impl TriState {
    pub fn resolve(self, default_val: bool) -> bool {
        match self {
            TriState::Default => default_val,
            TriState::True => true,
            TriState::False => false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ShareXUploaderConfig {
    #[serde(rename = "Name", alias = "name")]
    pub name: String,
    #[serde(rename = "RequestMethod", alias = "request_method")]
    pub request_method: String,
    #[serde(rename = "RequestURL", alias = "request_url")]
    pub request_url: String,
    #[serde(rename = "Headers", alias = "headers")]
    pub headers: BTreeMap<String, String>,
    #[serde(rename = "Parameters", alias = "parameters")]
    pub parameters: BTreeMap<String, serde_json::Value>,
    #[serde(rename = "Body", alias = "body")]
    pub body: String,
    #[serde(rename = "Arguments", alias = "arguments")]
    pub arguments: BTreeMap<String, serde_json::Value>,
    #[serde(rename = "FileFormName", alias = "file_form_name")]
    pub file_form_name: String,
    #[serde(rename = "Data", alias = "data")]
    pub data: String,
    #[serde(rename = "URL", alias = "url")]
    pub url_pattern: String,
    #[serde(rename = "ErrorMessage", alias = "error_message")]
    pub error_message: String,
}

impl Default for ShareXUploaderConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            request_method: "POST".into(),
            request_url: String::new(),
            headers: BTreeMap::new(),
            parameters: BTreeMap::new(),
            body: String::new(),
            arguments: BTreeMap::new(),
            file_form_name: "fileToUpload".into(),
            data: String::new(),
            url_pattern: String::new(),
            error_message: String::new(),
        }
    }
}

impl ShareXUploaderConfig {
    pub fn display_name(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else if !self.request_url.trim().is_empty() {
            self.request_url.trim().to_string()
        } else {
            "Unnamed Uploader".to_string()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageUploaderSettings {
    pub enabled: bool,
    /// Active provider key: `"catbox"`, `"imgchest"`, or `"sharex:<Name>"`.
    pub active_provider: String,
    pub catbox_userhash: String,
    pub imgchest_api_key: String,
    pub sharex_uploaders: Vec<ShareXUploaderConfig>,
    pub optimize_images: bool,
    pub max_dimension: u32,
    pub jpeg_quality: u8,
    pub wrap_in_url_tag: bool,
}

impl Default for ImageUploaderSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            active_provider: "catbox".into(),
            catbox_userhash: String::new(),
            imgchest_api_key: String::new(),
            sharex_uploaders: Vec::new(),
            optimize_images: true,
            max_dimension: 2000,
            jpeg_quality: 92,
            wrap_in_url_tag: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedSearch {
    pub kinks: Vec<(u64, String)>,
    pub genders: Vec<String>,
    pub orientations: Vec<String>,
    pub languages: Vec<String>,
    pub furryprefs: Vec<String>,
    pub roles: Vec<String>,
    pub positions: Vec<String>,
}

impl SavedSearch {
    pub fn is_empty(&self) -> bool {
        self.kinks.is_empty()
            && self.genders.is_empty()
            && self.orientations.is_empty()
            && self.languages.is_empty()
            && self.furryprefs.is_empty()
            && self.roles.is_empty()
            && self.positions.is_empty()
    }

    pub fn summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (_, name) in &self.kinks {
            parts.push(name.clone());
        }
        parts.extend(self.genders.iter().cloned());
        parts.extend(self.orientations.iter().cloned());
        parts.extend(self.languages.iter().cloned());
        parts.extend(self.furryprefs.iter().cloned());
        parts.extend(self.roles.iter().cloned());
        parts.extend(self.positions.iter().cloned());
        if parts.is_empty() {
            "(Empty search)".to_string()
        } else {
            parts.join(", ")
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AutoBackupFrequency {
    Disabled,
    Every6Hours,
    Daily,
    Every3Days,
    Weekly,
    Monthly,
}

impl AutoBackupFrequency {
    pub const ALL: &'static [Self] = &[
        Self::Disabled,
        Self::Every6Hours,
        Self::Daily,
        Self::Every3Days,
        Self::Weekly,
        Self::Monthly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Disabled => "Off (Manual only)",
            Self::Every6Hours => "Every 6 hours",
            Self::Daily => "Daily",
            Self::Every3Days => "Every 3 days",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
        }
    }

    pub fn interval_secs(self) -> Option<i64> {
        match self {
            Self::Disabled => None,
            Self::Every6Hours => Some(6 * 3600),
            Self::Daily => Some(24 * 3600),
            Self::Every3Days => Some(3 * 24 * 3600),
            Self::Weekly => Some(7 * 24 * 3600),
            Self::Monthly => Some(30 * 24 * 3600),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoBackupSettings {
    pub frequency: AutoBackupFrequency,
    pub backup_dir: Option<PathBuf>,
    pub max_backups_to_keep: usize,
    pub include_general_settings: bool,
    pub include_logs: bool,
    pub include_character_settings: bool,
    pub last_backup_unix: Option<i64>,
}

impl Default for AutoBackupSettings {
    fn default() -> Self {
        Self {
            frequency: AutoBackupFrequency::Disabled,
            backup_dir: None,
            max_backups_to_keep: 5,
            include_general_settings: true,
            include_logs: true,
            include_character_settings: true,
            last_backup_unix: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SpellcheckLanguage {
    pub code: String,
    pub dic_path: PathBuf,
    pub aff_path: PathBuf,
    pub enabled: bool,
}

impl Default for SpellcheckLanguage {
    fn default() -> Self {
        Self {
            code: String::new(),
            dic_path: PathBuf::new(),
            aff_path: PathBuf::new(),
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomVisualiserPreset {
    pub id: String,
    pub name: String,
    pub height_cm: f64,
    pub image_path: PathBuf,
    /// Optional public image URL used when copying `[url=...]Visualiser: <size>[/url]` BBCode.
    pub source_url: Option<String>,
}

impl Default for CustomVisualiserPreset {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            height_cm: 100.0,
            image_path: PathBuf::new(),
            source_url: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    pub account: String,
    pub host: String,
    pub save_login: bool,
    pub auto_login: bool,
    pub theme: ThemeKind,
    pub emoji_style: EmojiStyle,
    pub colorblind_mode: ColorblindMode,
    pub layout_mode: ChatLayoutMode,
    pub message_grouping: bool,
    pub show_user_message_dividers: bool,
    pub show_avatars: bool,
    pub show_horizon_portraits: bool,
    pub show_horizon_name_colors: bool,
    pub animated_eicons: bool,
    pub media_embed_policy: MediaEmbedPolicy,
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
    pub pm_status_messages: bool,
    pub show_join_messages: bool,
    pub show_gender_markers: bool,
    pub idle_timer_minutes: u32,
    pub font_size: f32,
    pub custom_font_path: Option<PathBuf>,
    pub pinned_characters: Vec<String>,
    pub custom_log_dir: Option<PathBuf>,
    pub gallery_mode: GalleryMode,
    pub gallery_thumb_size: f32,
    pub image_uploader: ImageUploaderSettings,
    pub search_history: Vec<SavedSearch>,
    pub pinned_eicons: Vec<String>,
    /// Globally "vanished" users (soft-ignored across all characters: ads, online lists, and
    /// search results hidden, while PMs and public channel chat remain visible with distinct styling).
    pub vanished_users: Vec<String>,
    /// Custom global per-character name prefixes (lowercased character name -> sanitized prefix text).
    /// Rendered in bold before the character's name everywhere across all characters.
    pub character_prefixes: BTreeMap<String, String>,
    pub spellcheck_enabled: bool,
    pub spellcheck_en_us_enabled: bool,
    pub spellcheck_languages: Vec<SpellcheckLanguage>,
    pub custom_dictionary: Vec<String>,
    pub check_for_updates: bool,
    pub dismissed_update_version: Option<String>,
    pub auto_backup: AutoBackupSettings,
    pub custom_visualiser_presets: Vec<CustomVisualiserPreset>,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            account: String::new(),
            host: fchat_protocol::DEFAULT_WS_URL.to_string(),
            save_login: true,
            auto_login: false,
            theme: ThemeKind::DefaultNavy,
            emoji_style: EmojiStyle::default(),
            colorblind_mode: ColorblindMode::None,
            layout_mode: ChatLayoutMode::Modern,
            message_grouping: true,
            show_user_message_dividers: false,
            show_avatars: true,
            show_horizon_portraits: true,
            show_horizon_name_colors: true,
            animated_eicons: true,
            media_embed_policy: MediaEmbedPolicy::default(),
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
            pm_status_messages: true,
            show_join_messages: false,
            show_gender_markers: false,
            idle_timer_minutes: 0,
            font_size: 14.0,
            custom_font_path: None,
            pinned_characters: Vec::new(),
            custom_log_dir: None,
            gallery_mode: GalleryMode::HoverGrid,
            gallery_thumb_size: 160.0,
            image_uploader: ImageUploaderSettings::default(),
            search_history: Vec::new(),
            pinned_eicons: Vec::new(),
            vanished_users: Vec::new(),
            character_prefixes: BTreeMap::new(),
            spellcheck_enabled: true,
            spellcheck_en_us_enabled: true,
            spellcheck_languages: Vec::new(),
            custom_dictionary: Vec::new(),
            check_for_updates: true,
            dismissed_update_version: None,
            auto_backup: AutoBackupSettings::default(),
            custom_visualiser_presets: Vec::new(),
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

impl GeneralSettings {
    pub fn is_vanished(&self, name: &str) -> bool {
        self.vanished_users
            .iter()
            .any(|u| u.eq_ignore_ascii_case(name))
    }

    pub fn vanish_user(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() || self.is_vanished(trimmed) {
            return false;
        }
        self.vanished_users.push(trimmed.to_string());
        true
    }

    pub fn unvanish_user(&mut self, name: &str) -> bool {
        let before = self.vanished_users.len();
        self.vanished_users
            .retain(|u| !u.eq_ignore_ascii_case(name));
        self.vanished_users.len() != before
    }

    pub fn character_prefix(&self, name: &str) -> Option<&str> {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        self.character_prefixes
            .get(&key)
            .map(String::as_str)
            .filter(|p| !p.is_empty())
    }

    pub fn set_character_prefix(&mut self, name: &str, raw_prefix: &str) -> bool {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return false;
        }
        let cleaned = sanitize_character_prefix(raw_prefix);
        if cleaned.is_empty() {
            return self.character_prefixes.remove(&key).is_some();
        }
        if self.character_prefixes.get(&key).map(String::as_str) == Some(cleaned.as_str()) {
            return false;
        }
        self.character_prefixes.insert(key, cleaned);
        true
    }

    pub fn remove_character_prefix(&mut self, name: &str) -> bool {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return false;
        }
        self.character_prefixes.remove(&key).is_some()
    }
}

/// Sanitize a user-entered character name prefix:
/// - Strips `[eicon]...[/eicon]` and `[icon]...[/icon]` blocks (case-insensitive) so eicons are disallowed.
/// - Strips control characters/newlines and collapses repeated whitespace.
/// - Preserves Unicode symbols and emojis, capped to 24 Unicode scalar values.
pub fn sanitize_character_prefix(raw: &str) -> String {
    let stripped = strip_bbcode_block_ci(raw, "eicon");
    let stripped = strip_bbcode_block_ci(&stripped, "icon");
    let mut out = String::new();
    let mut prev_space = false;
    for ch in stripped.chars() {
        if ch.is_control() {
            continue;
        }
        if ch.is_whitespace() {
            if !out.is_empty() && !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    let trimmed = out.trim();
    trimmed.chars().take(24).collect::<String>().trim_end().to_string()
}

fn strip_bbcode_block_ci(input: &str, tag: &str) -> String {
    let open = format!("[{tag}]");
    let close = format!("[/{tag}]");
    let mut cur = input.to_string();
    loop {
        let lower = cur.to_ascii_lowercase();
        if let Some(start) = lower.find(&open) {
            if let Some(end_rel) = lower[start + open.len()..].find(&close) {
                let end = start + open.len() + end_rel + close.len();
                cur.replace_range(start..end, "");
            } else {
                cur.replace_range(start..start + open.len(), "");
            }
        } else if let Some(start) = lower.find(&close) {
            cur.replace_range(start..start + close.len(), "");
        } else {
            break;
        }
    }
    cur
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ConversationSettings {
    pub notify: TriState,
    pub highlight: TriState,
    pub join_messages: TriState,
    pub log_messages: TriState,
    pub status_messages: TriState,
    pub media_embeds: TriState,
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
            status_messages: TriState::Default,
            media_embeds: TriState::Default,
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
    /// User-defined sidebar order for private message conversations (lowercased partner names).
    pub private_order: Vec<String>,
    /// User-defined sidebar order for channels (lowercased channel IDs).
    pub channel_order: Vec<String>,
    pub channel_groups: Vec<ChannelGroup>,
    /// User-defined folders for private message conversations (`channels` stores partner names).
    pub pm_groups: Vec<ChannelGroup>,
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

    /// Store password persistently.
    /// - On Windows/macOS, stores in the persistent OS Credential Manager / Keychain (falling back
    ///   to an owner-only file in `data_dir`).
    /// - On Linux, `keyring`'s `linux-native` backend uses the volatile in-memory kernel `keyutils`
    ///   keyring (cleared on reboot), so we always persist to the `0o600` file in `data_dir` as well.
    pub fn save_password(&self, account: &str, password: &str) {
        if let Ok(entry) = keyring::Entry::new("feather-flist", account) {
            if entry.set_password(password).is_ok() {
                #[cfg(not(target_os = "linux"))]
                return;
            }
        }
        self.write_persistent_password_file(account, password);
    }

    fn write_persistent_password_file(&self, account: &str, password: &str) {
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
        let path = self
            .data_dir
            .join(format!(".cred_{}", safe_path_component(account)));
        for service in ["feather-flist", "fchat-rs-flist", "horizon-rs-flist"] {
            if let Ok(entry) = keyring::Entry::new(service, account) {
                if let Ok(pw) = entry.get_password() {
                    if !pw.is_empty() {
                        // On Linux, backfill volatile keyutils password to persistent 0600 file
                        // so it survives the next reboot without re-entering.
                        #[cfg(target_os = "linux")]
                        if !path.exists() {
                            self.write_persistent_password_file(account, &pw);
                        }
                        return Some(pw);
                    }
                }
            }
        }
        let bytes = fs::read(&path).ok()?;
        let decoded: Vec<u8> = bytes
            .iter()
            .enumerate()
            .map(|(i, b)| b ^ (0xA5u8.wrapping_add((i as u8).wrapping_mul(17))))
            .collect();
        String::from_utf8(decoded).ok()
    }

    pub fn clear_password(&self, account: &str) {
        for service in ["feather-flist", "fchat-rs-flist", "horizon-rs-flist"] {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_character_prefix_allows_emoji_and_strips_eicons() {
        assert_eq!(sanitize_character_prefix("  👑 VIP  "), "👑 VIP");
        assert_eq!(
            sanitize_character_prefix("★ [eicon]cool_icon[/eicon] [EICON]x[/EICON] Friend"),
            "★ Friend"
        );
        assert_eq!(
            sanitize_character_prefix("[icon]Someone[/icon]🔥\n\tRP"),
            "🔥RP"
        );
        assert_eq!(sanitize_character_prefix("[eicon]only_eicon[/eicon]"), "");
    }

    #[test]
    fn test_general_settings_character_prefix_crud() {
        let mut general = GeneralSettings::default();
        assert_eq!(general.character_prefix("Alice"), None);

        assert!(general.set_character_prefix("Alice", "👑 Bestie"));
        assert_eq!(general.character_prefix("alice"), Some("👑 Bestie"));
        assert_eq!(general.character_prefix("ALICE"), Some("👑 Bestie"));

        // Setting the same value is a no-op
        assert!(!general.set_character_prefix("Alice", "  👑 Bestie "));

        // Setting only an eicon clears the prefix
        assert!(general.set_character_prefix("Alice", "[eicon]heart[/eicon]"));
        assert_eq!(general.character_prefix("Alice"), None);

        assert!(general.set_character_prefix("Bob", "★"));
        assert!(general.remove_character_prefix("bob"));
        assert_eq!(general.character_prefix("Bob"), None);
    }

    #[test]
    fn test_media_embed_policy_rules() {
        // Default is FriendsAndBookmarks
        assert_eq!(
            GeneralSettings::default().media_embed_policy,
            MediaEmbedPolicy::FriendsAndBookmarks
        );

        let fb = MediaEmbedPolicy::FriendsAndBookmarks;
        assert!(fb.allows_by_default(true, false, true, false));
        assert!(fb.allows_by_default(true, false, false, true));
        assert!(!fb.allows_by_default(true, false, false, false));
        assert!(!fb.allows_by_default(false, false, true, true)); // channel
        assert!(!fb.allows_by_default(false, true, true, true)); // console

        let fo = MediaEmbedPolicy::FriendsOnly;
        assert!(fo.allows_by_default(true, false, true, false));
        assert!(!fo.allows_by_default(true, false, false, true)); // bookmark only
        assert!(!fo.allows_by_default(false, false, true, false)); // channel

        let always = MediaEmbedPolicy::Always;
        assert!(always.allows_by_default(true, false, false, false));
        assert!(always.allows_by_default(false, false, false, false)); // channel
        assert!(!always.allows_by_default(false, true, false, false)); // console

        let never = MediaEmbedPolicy::Never;
        assert!(!never.allows_by_default(true, false, true, true));
        assert!(!never.allows_by_default(false, false, true, true));
    }
}
