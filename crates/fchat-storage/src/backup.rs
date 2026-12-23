use crate::logs::{
    parse_binary_log_bytes, read_index_header_name, LogMessageType, LogRecord, LogStore,
};
use crate::settings::{
    AdEntry, ChannelGroup, ChatLayoutMode, GeneralSettings, SettingsStore,
};
use chrono::{TimeZone, Utc};
use fchat_protocol::ChannelMode;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("Failed to open archive: {0}")]
    Io(#[from] std::io::Error),
    #[error("Invalid ZIP archive: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("This ZIP appears to be a Logs Viewer export (plain .txt/.html files), not a Horizon Backup archive. Use Horizon's Settings → Import/Export → Export Data to create a backup ZIP.")]
    LogViewerExportNotSupported,
    #[error("Archive does not contain any Horizon backup data (no manifest, settings, or character folders found).")]
    NotAHorizonBackup,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HorizonManifestIncludes {
    #[serde(rename = "generalSettings", default)]
    pub general_settings: bool,
    #[serde(default)]
    pub logs: bool,
    #[serde(default)]
    pub drafts: bool,
    #[serde(rename = "characterSettings", default)]
    pub character_settings: bool,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub eicons: bool,
    #[serde(default)]
    pub recents: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(rename = "jsonLogs", default)]
    pub json_logs: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HorizonManifest {
    pub version: u32,
    #[serde(rename = "createdAt")]
    pub created_at: String,
    pub app: String,
    #[serde(rename = "expectedFiles", default)]
    pub expected_files: usize,
    #[serde(default)]
    pub characters: Vec<String>,
    #[serde(default)]
    pub includes: HorizonManifestIncludes,
    #[serde(rename = "logDirectory", skip_serializing_if = "Option::is_none")]
    pub log_directory: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BackupCharacterInfo {
    pub name: String,
    pub selected: bool,
    pub has_logs: bool,
    pub log_file_count: usize,
    pub has_settings: bool,
    pub has_pinned: bool,
    pub has_eicons: bool,
    pub has_recents: bool,
    pub has_hidden: bool,
    pub has_ads: bool,
}

#[derive(Debug, Clone)]
pub struct BackupInspection {
    pub zip_path: PathBuf,
    pub manifest: Option<HorizonManifest>,
    pub has_general_settings: bool,
    pub has_global_char_settings: bool,
    pub characters: Vec<BackupCharacterInfo>,
    pub total_entries: usize,
}

#[derive(Debug, Clone)]
pub struct BackupImportOptions {
    pub selected_characters: HashSet<String>,
    pub include_general_settings: bool,
    pub include_logs: bool,
    pub include_character_settings: bool,
    pub include_pinned: bool,
    pub include_eicons: bool,
    pub include_recents: bool,
    pub include_hidden: bool,
    pub include_ads: bool,
    /// When true, merges imported messages with existing logs & deduplicates chronologically.
    /// When false, overwrites existing log files for imported conversations.
    pub merge_logs: bool,
}

impl BackupImportOptions {
    pub fn all_from_inspection(insp: &BackupInspection) -> Self {
        Self {
            selected_characters: insp
                .characters
                .iter()
                .filter(|c| c.selected)
                .map(|c| c.name.clone())
                .collect(),
            include_general_settings: insp.has_general_settings || insp.has_global_char_settings,
            include_logs: insp.characters.iter().any(|c| c.has_logs),
            include_character_settings: insp.characters.iter().any(|c| c.has_settings),
            include_pinned: insp.characters.iter().any(|c| c.has_pinned),
            include_eicons: insp.characters.iter().any(|c| c.has_eicons),
            include_recents: insp.characters.iter().any(|c| c.has_recents),
            include_hidden: insp.characters.iter().any(|c| c.has_hidden),
            include_ads: insp.characters.iter().any(|c| c.has_ads),
            merge_logs: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct BackupImportReport {
    pub characters_imported: usize,
    pub log_conversations_imported: usize,
    pub log_messages_imported: usize,
    pub settings_updated: usize,
    pub general_settings_imported: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct JsonLogMessage {
    time: i64,
    #[serde(rename = "type")]
    msg_type: u8,
    #[serde(default)]
    sender: String,
    #[serde(default)]
    text: String,
}

#[derive(Debug, Deserialize)]
struct JsonLogObject {
    name: Option<String>,
    messages: Vec<JsonLogMessage>,
}

fn is_filesystem_artifact(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low.starts_with('.')
        || low == "thumbs.db"
        || low == "thumbs.db.json"
        || low == "desktop.ini"
        || low == "desktop.ini.json"
}

fn normalize_zip_path(raw: &str) -> Option<String> {
    let norm = raw.replace('\\', "/");
    if norm.starts_with('/') || norm.contains("..") {
        return None;
    }
    Some(norm)
}

fn looks_like_date_export(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    let stem = base
        .strip_suffix(".txt")
        .or_else(|| base.strip_suffix(".html"))
        .or_else(|| base.strip_suffix(".TXT"))
        .or_else(|| base.strip_suffix(".HTML"));
    if let Some(s) = stem {
        let b = s.as_bytes();
        return b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b[0..4].iter().all(u8::is_ascii_digit)
            && b[5..7].iter().all(u8::is_ascii_digit)
            && b[8..10].iter().all(u8::is_ascii_digit);
    }
    false
}

/// Inspect a Horizon Backup `.zip` archive without modifying anything on disk.
pub fn inspect_horizon_backup(zip_path: &Path) -> Result<BackupInspection, BackupError> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;

    let mut manifest: Option<HorizonManifest> = None;
    let mut has_general_settings = false;
    let mut has_global_char_settings = false;
    let mut char_map: BTreeMap<String, BackupCharacterInfo> = BTreeMap::new();
    let mut looks_like_log_viewer = false;
    let total_entries = archive.len();

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(norm) = normalize_zip_path(entry.name()) else {
            continue;
        };

        if norm == "manifest.json" {
            let mut s = String::new();
            if entry.read_to_string(&mut s).is_ok() {
                if let Ok(m) = serde_json::from_str::<HorizonManifest>(&s) {
                    if m.app == "horizon" || m.app == "fchat-rs" || m.app == "feather" {
                        manifest = Some(m);
                    }
                }
            }
            continue;
        }

        if norm == "settings" || norm == "fchat_rs_general_settings.json" {
            has_general_settings = true;
            continue;
        }

        if looks_like_date_export(&norm) {
            looks_like_log_viewer = true;
        }

        if let Some(rest) = norm.strip_prefix("characters/") {
            let mut parts = rest.splitn(3, '/');
            let Some(char_name) = parts.next() else { continue };
            let Some(category) = parts.next() else { continue };
            let sub = parts.next().unwrap_or("");

            if char_name == "_" {
                if category == "settings" {
                    has_global_char_settings = true;
                }
                continue;
            }
            if is_filesystem_artifact(char_name) {
                continue;
            }

            let info = char_map
                .entry(char_name.to_string())
                .or_insert_with(|| BackupCharacterInfo {
                    name: char_name.to_string(),
                    selected: true,
                    has_logs: false,
                    log_file_count: 0,
                    has_settings: false,
                    has_pinned: false,
                    has_eicons: false,
                    has_recents: false,
                    has_hidden: false,
                    has_ads: false,
                });

            match category {
                "logs" => {
                    let fname = sub.rsplit('/').next().unwrap_or(sub);
                    if !fname.is_empty() && !is_filesystem_artifact(fname) && !fname.ends_with(".idx") {
                        info.has_logs = true;
                        info.log_file_count += 1;
                    }
                }
                "settings" => match sub {
                    "pinned" => info.has_pinned = true,
                    "favoriteEIcons" => info.has_eicons = true,
                    "recent" | "recentChannels" => info.has_recents = true,
                    "hiddenUsers" => info.has_hidden = true,
                    "ads" => info.has_ads = true,
                    _ if !sub.is_empty() => info.has_settings = true,
                    _ => {}
                },
                "fchat_rs_settings.json" => {
                    info.has_settings = true;
                    info.has_pinned = true;
                    info.has_eicons = true;
                    info.has_recents = true;
                    info.has_hidden = true;
                    info.has_ads = true;
                }
                _ => {}
            }
        }
    }

    if manifest.is_none() && !has_general_settings && !has_global_char_settings && char_map.is_empty() {
        if looks_like_log_viewer {
            return Err(BackupError::LogViewerExportNotSupported);
        }
        return Err(BackupError::NotAHorizonBackup);
    }

    Ok(BackupInspection {
        zip_path: zip_path.to_path_buf(),
        manifest,
        has_general_settings,
        has_global_char_settings,
        characters: char_map.into_values().collect(),
        total_entries,
    })
}

/// Execute an import of a Horizon Backup `.zip` archive into Horizon-RS's `LogStore` & `SettingsStore`.
/// Supports both Horizon v2 JSON-log backups and v1 raw binary-log backups.
pub fn import_horizon_backup(
    zip_path: &Path,
    options: &BackupImportOptions,
    log_store: &LogStore,
    settings_store: &SettingsStore,
    general: &mut GeneralSettings,
) -> Result<BackupImportReport, BackupError> {
    let file = File::open(zip_path)?;
    let mut archive = ZipArchive::new(file)?;
    let mut report = BackupImportReport::default();

    // First pass: read `conversation-names.json` and `.idx` display names per character
    let mut conv_names: HashMap<String, HashMap<String, String>> = HashMap::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(norm) = normalize_zip_path(entry.name()) else {
            continue;
        };
        if let Some(rest) = norm.strip_prefix("characters/") {
            let mut parts = rest.splitn(3, '/');
            let Some(char_name) = parts.next() else { continue };
            let Some(category) = parts.next() else { continue };
            let sub = parts.next().unwrap_or("");

            if category == "conversation-names.json" {
                let mut s = String::new();
                if entry.read_to_string(&mut s).is_ok() {
                    if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&s) {
                        conv_names
                            .entry(char_name.to_string())
                            .or_default()
                            .extend(map);
                    }
                }
            } else if category == "logs" && sub.ends_with(".idx") {
                let key = sub.trim_end_matches(".idx").to_string();
                let mut bytes = Vec::new();
                if entry.read_to_end(&mut bytes).is_ok() {
                    if let Some(name) = read_index_header_name(&bytes) {
                        conv_names
                            .entry(char_name.to_string())
                            .or_default()
                            .insert(key, name);
                    }
                }
            }
        }
    }

    let mut imported_chars: HashSet<String> = HashSet::new();
    let mut modified_char_settings: HashMap<String, crate::CharacterSettings> = HashMap::new();
    let mut has_native_general = false;
    let mut native_char_settings_present: HashSet<String> = HashSet::new();
    for i in 0..archive.len() {
        if let Ok(entry) = archive.by_index(i) {
            if let Some(norm) = normalize_zip_path(entry.name()) {
                if norm == "fchat_rs_general_settings.json" {
                    has_native_general = true;
                } else if let Some(rest) = norm.strip_prefix("characters/") {
                    let mut parts = rest.splitn(3, '/');
                    if let (Some(ch), Some("fchat_rs_settings.json")) = (parts.next(), parts.next()) {
                        native_char_settings_present.insert(ch.to_string());
                    }
                }
            }
        }
    }

    // Second pass: extract logs and settings
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(norm) = normalize_zip_path(entry.name()) else {
            continue;
        };

        // Root general settings (`fchat_rs_general_settings.json` from F-Chat RS or `settings` from Horizon)
        if norm == "fchat_rs_general_settings.json" && options.include_general_settings {
            let mut s = String::new();
            if entry.read_to_string(&mut s).is_ok() {
                if let Ok(restored) = serde_json::from_str::<GeneralSettings>(&s) {
                    let keep_last_auto = general.auto_backup.last_backup_unix;
                    *general = restored;
                    if general.auto_backup.last_backup_unix.is_none() {
                        general.auto_backup.last_backup_unix = keep_last_auto;
                    }
                    report.general_settings_imported = true;
                }
            }
            continue;
        }

        if norm == "settings" && options.include_general_settings && !has_native_general {
            let mut s = String::new();
            if entry.read_to_string(&mut s).is_ok() {
                if let Ok(val) = serde_json::from_str::<Value>(&s) {
                    apply_horizon_general_settings(&val, general);
                    report.general_settings_imported = true;
                }
            }
            continue;
        }

        let Some(rest) = norm.strip_prefix("characters/") else {
            continue;
        };
        let mut parts = rest.splitn(3, '/');
        let Some(char_name) = parts.next() else { continue };
        let Some(category) = parts.next() else { continue };
        let sub = parts.next().unwrap_or("");

        // Horizon global chat settings live under `characters/_/settings/settings`
        if char_name == "_" {
            if category == "settings" && sub == "settings" && options.include_general_settings {
                let mut s = String::new();
                if entry.read_to_string(&mut s).is_ok() {
                    if let Ok(val) = serde_json::from_str::<Value>(&s) {
                        apply_horizon_global_chat_settings(&val, general);
                        report.general_settings_imported = true;
                    }
                }
            }
            continue;
        }

        if !options.selected_characters.contains(char_name) {
            continue;
        }

        match category {
            "fchat_rs_settings.json" => {
                let mut s = String::new();
                if entry.read_to_string(&mut s).is_ok() {
                    if let Ok(src) = serde_json::from_str::<crate::CharacterSettings>(&s) {
                        let any_selected = options.include_character_settings
                            || options.include_pinned
                            || options.include_ads
                            || options.include_eicons
                            || options.include_recents
                            || options.include_hidden;
                        if any_selected {
                            let cs = modified_char_settings
                                .entry(char_name.to_string())
                                .or_insert_with(|| settings_store.load_character(char_name));
                            if options.include_character_settings {
                                cs.channel_order = src.channel_order;
                                cs.private_order = src.private_order;
                                cs.channel_groups = src.channel_groups;
                                cs.pm_groups = src.pm_groups;
                                cs.channel_modes = src.channel_modes;
                                cs.conversation_settings = src.conversation_settings;
                                cs.status_history = src.status_history;
                                cs.status_pins = src.status_pins;
                                cs.highlight_words = src.highlight_words;
                                cs.highlight_users = src.highlight_users;
                            }
                            if options.include_pinned {
                                cs.pinned_channels = src.pinned_channels;
                                cs.pinned_private = src.pinned_private;
                            }
                            if options.include_ads {
                                cs.ads = src.ads;
                            }
                            if options.include_eicons {
                                cs.favorite_eicons = src.favorite_eicons;
                                cs.recent_eicons = src.recent_eicons;
                            }
                            if options.include_recents {
                                cs.recent_private = src.recent_private;
                                cs.recent_channels = src.recent_channels;
                            }
                            if options.include_hidden {
                                cs.hidden_users = src.hidden_users;
                            }
                            imported_chars.insert(char_name.to_string());
                            report.settings_updated += 1;
                        }
                    }
                }
            }
            "logs" if options.include_logs => {
                if sub.is_empty() || sub.ends_with(".idx") || is_filesystem_artifact(sub) {
                    continue;
                }
                let mut raw = Vec::new();
                if let Err(e) = entry.read_to_end(&mut raw) {
                    report.warnings.push(format!("Could not read {norm}: {e}"));
                    continue;
                }

                let (conv_key, parsed_name, imported_records) = if let Some(stripped) = sub.strip_suffix(".json") {
                    match parse_json_log_bytes(&raw) {
                        Some((name, recs)) => (stripped.to_string(), name, recs),
                        None => {
                            report
                                .warnings
                                .push(format!("Skipped invalid JSON log: {norm}"));
                            continue;
                        }
                    }
                } else {
                    let recs = parse_binary_log_bytes(&raw);
                    (sub.to_string(), None, recs)
                };

                if imported_records.is_empty() {
                    continue;
                }

                let display_name = parsed_name
                    .or_else(|| {
                        conv_names
                            .get(char_name)
                            .and_then(|m| m.get(&conv_key).cloned())
                    })
                    .unwrap_or_else(|| {
                        if conv_key == "_" {
                            "Console".to_string()
                        } else {
                            conv_key.trim_start_matches('#').to_string()
                        }
                    });

                let final_records = if options.merge_logs {
                    let existing = log_store
                        .get_logs_for_day(char_name, &conv_key, None)
                        .unwrap_or_default();
                    merge_log_records(existing, imported_records)
                } else {
                    imported_records
                };

                match log_store.write_records(char_name, &conv_key, &display_name, &final_records) {
                    Ok(()) => {
                        imported_chars.insert(char_name.to_string());
                        report.log_conversations_imported += 1;
                        report.log_messages_imported += final_records.len();
                    }
                    Err(e) => {
                        report
                            .warnings
                            .push(format!("Failed writing log {char_name}/{conv_key}: {e}"));
                    }
                }
            }
            "settings" if !native_char_settings_present.contains(char_name) => {
                let mut s = String::new();
                if entry.read_to_string(&mut s).is_err() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(&s) else {
                    continue;
                };
                let cs = modified_char_settings
                    .entry(char_name.to_string())
                    .or_insert_with(|| settings_store.load_character(char_name));

                let mut applied = false;
                match sub {
                    "pinned" if options.include_pinned => {
                        if let Some(chans) = val.get("channels").and_then(Value::as_array) {
                            for c in chans.iter().filter_map(Value::as_str) {
                                if !cs.pinned_channels.iter().any(|x| x.eq_ignore_ascii_case(c)) {
                                    cs.pinned_channels.push(c.to_string());
                                }
                            }
                            applied = true;
                        }
                        if let Some(privs) = val.get("private").and_then(Value::as_array) {
                            for p in privs.iter().filter_map(Value::as_str) {
                                if !cs.pinned_private.iter().any(|x| x.eq_ignore_ascii_case(p)) {
                                    cs.pinned_private.push(p.to_string());
                                }
                            }
                            applied = true;
                        }
                    }
                    "channelGroups" if options.include_pinned || options.include_character_settings => {
                        if let Some(arr) = val.as_array() {
                            for item in arr {
                                let name = item
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .unwrap_or("Group")
                                    .to_string();
                                let id = item
                                    .get("id")
                                    .and_then(Value::as_str)
                                    .map(String::from)
                                    .unwrap_or_else(|| Uuid::new_v4().to_string());
                                let collapsed = item
                                    .get("collapsed")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                let channels: Vec<String> = item
                                    .get("channels")
                                    .and_then(Value::as_array)
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(Value::as_str)
                                            .map(String::from)
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                if !cs.channel_groups.iter().any(|g| g.id == id || g.name == name) {
                                    cs.channel_groups.push(ChannelGroup {
                                        id,
                                        name,
                                        collapsed,
                                        channels,
                                    });
                                }
                            }
                            applied = true;
                        }
                    }
                    "favoriteEIcons" if options.include_eicons => {
                        if let Some(arr) = val.as_array() {
                            for e in arr.iter().filter_map(Value::as_str) {
                                if !cs.favorite_eicons.iter().any(|x| x.eq_ignore_ascii_case(e)) {
                                    cs.favorite_eicons.push(e.to_string());
                                }
                            }
                            applied = true;
                        }
                    }
                    "recent" if options.include_recents => {
                        if let Some(arr) = val.as_array() {
                            for r in arr.iter().filter_map(Value::as_str) {
                                if !cs.recent_private.iter().any(|x| x.eq_ignore_ascii_case(r)) {
                                    cs.recent_private.push(r.to_string());
                                }
                            }
                            cs.recent_private.truncate(50);
                            applied = true;
                        }
                    }
                    "recentChannels" if options.include_recents => {
                        if let Some(arr) = val.as_array() {
                            for item in arr {
                                let pair = if let Some(s) = item.as_str() {
                                    Some((s.to_string(), s.to_string()))
                                } else {
                                    item.get("channel")
                                        .or_else(|| item.get("id"))
                                        .and_then(Value::as_str)
                                        .map(|id| {
                                            let name = item
                                                .get("name")
                                                .and_then(Value::as_str)
                                                .unwrap_or(id);
                                            (id.to_string(), name.to_string())
                                        })
                                };
                                if let Some((id, name)) = pair {
                                    if !cs
                                        .recent_channels
                                        .iter()
                                        .any(|(x, _)| x.eq_ignore_ascii_case(&id))
                                    {
                                        cs.recent_channels.push((id, name));
                                    }
                                }
                            }
                            cs.recent_channels.truncate(50);
                            applied = true;
                        }
                    }
                    "hiddenUsers" if options.include_hidden => {
                        if let Some(arr) = val.as_array() {
                            for u in arr.iter().filter_map(Value::as_str) {
                                if !cs.hidden_users.iter().any(|x| x.eq_ignore_ascii_case(u)) {
                                    cs.hidden_users.push(u.to_string());
                                }
                            }
                            applied = true;
                        }
                    }
                    "ads" if options.include_ads || options.include_character_settings => {
                        if let Some(arr) = val.as_array() {
                            for item in arr {
                                let content = item
                                    .get("content")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .trim()
                                    .to_string();
                                if content.is_empty() {
                                    continue;
                                }
                                if cs.ads.iter().any(|a| a.content.trim() == content) {
                                    continue;
                                }
                                let disabled = item
                                    .get("disabled")
                                    .and_then(Value::as_bool)
                                    .unwrap_or(false);
                                let tags: Vec<String> = item
                                    .get("tags")
                                    .and_then(Value::as_array)
                                    .map(|a| {
                                        a.iter()
                                            .filter_map(Value::as_str)
                                            .map(String::from)
                                            .collect()
                                    })
                                    .filter(|v: &Vec<String>| !v.is_empty())
                                    .unwrap_or_else(|| vec!["default".into()]);
                                cs.ads.push(AdEntry {
                                    id: Uuid::new_v4().to_string(),
                                    disabled,
                                    tags,
                                    content,
                                });
                            }
                            applied = true;
                        }
                    }
                    "modes" if options.include_character_settings => {
                        if let Some(obj) = val.as_object() {
                            for (k, v) in obj {
                                if let Some(ms) = v.as_str() {
                                    cs.channel_modes
                                        .insert(k.clone(), ChannelMode::from_protocol_str(ms));
                                }
                            }
                            applied = true;
                        }
                    }
                    "statusHistory" if options.include_character_settings => {
                        if let Some(arr) = val.as_array() {
                            for st in arr.iter().filter_map(Value::as_str) {
                                if !cs.status_history.iter().any(|x| x == st) {
                                    cs.status_history.push(st.to_string());
                                }
                            }
                            cs.status_history.truncate(25);
                            applied = true;
                        }
                    }
                    "statusPins" if options.include_character_settings => {
                        if let Some(arr) = val.as_array() {
                            for st in arr.iter().filter_map(Value::as_str) {
                                if !cs.status_pins.iter().any(|x| x == st) {
                                    cs.status_pins.push(st.to_string());
                                }
                            }
                            applied = true;
                        }
                    }
                    "settings" if options.include_character_settings => {
                        if let Some(arr) = val.get("highlightWords").and_then(Value::as_array) {
                            for w in arr.iter().filter_map(Value::as_str) {
                                if !cs.highlight_words.iter().any(|x| x.eq_ignore_ascii_case(w)) {
                                    cs.highlight_words.push(w.to_string());
                                }
                            }
                            applied = true;
                        }
                        if let Some(arr) =
                            val.get("horizonHighlightUsers").and_then(Value::as_array)
                        {
                            for u in arr.iter().filter_map(Value::as_str) {
                                if !cs.highlight_users.iter().any(|x| x.eq_ignore_ascii_case(u)) {
                                    cs.highlight_users.push(u.to_string());
                                }
                            }
                            applied = true;
                        }
                    }
                    _ => {}
                }

                if applied {
                    imported_chars.insert(char_name.to_string());
                    report.settings_updated += 1;
                }
            }
            _ => {}
        }
    }

    for (char_name, cs) in modified_char_settings {
        settings_store.save_character(&char_name, &cs);
    }
    if report.general_settings_imported {
        settings_store.save_general(general);
    }
    report.characters_imported = imported_chars.len();

    Ok(report)
}

fn parse_json_log_bytes(raw: &[u8]) -> Option<(Option<String>, Vec<LogRecord>)> {
    let text = std::str::from_utf8(raw).ok()?;
    let (name, msgs) = if let Ok(arr) = serde_json::from_str::<Vec<JsonLogMessage>>(text) {
        (None, arr)
    } else if let Ok(obj) = serde_json::from_str::<JsonLogObject>(text) {
        (obj.name, obj.messages)
    } else {
        return None;
    };

    let records = msgs
        .into_iter()
        .map(|m| LogRecord {
            time: Utc.timestamp_opt(m.time, 0).single().unwrap_or_else(Utc::now),
            msg_type: LogMessageType::from_u8(m.msg_type),
            sender: m.sender,
            text: m.text,
        })
        .collect();
    Some((name, records))
}

fn merge_log_records(existing: Vec<LogRecord>, incoming: Vec<LogRecord>) -> Vec<LogRecord> {
    let mut combined = Vec::with_capacity(existing.len() + incoming.len());
    let mut seen: HashSet<(i64, u8, String, String)> = HashSet::new();

    for rec in existing.into_iter().chain(incoming.into_iter()) {
        let key = (
            rec.time.timestamp(),
            rec.msg_type as u8,
            rec.sender.clone(),
            rec.text.clone(),
        );
        if seen.insert(key) {
            combined.push(rec);
        }
    }
    combined.sort_by_key(|r| r.time.timestamp());
    combined
}

fn apply_horizon_general_settings(val: &Value, general: &mut GeneralSettings) {
    if let Some(acc) = val.get("account").and_then(Value::as_str) {
        if !acc.is_empty() && general.account.is_empty() {
            general.account = acc.to_string();
        }
    }
    if let Some(b) = val.get("use12HourTime").and_then(Value::as_bool) {
        general.use_12_hour_time = b;
    }
    if let Some(b) = val.get("showSeconds").and_then(Value::as_bool) {
        general.show_seconds = b;
    }
    if let Some(b) = val.get("horizonAutoLogin").and_then(Value::as_bool) {
        general.auto_login = b;
    }
}

fn apply_horizon_global_chat_settings(val: &Value, general: &mut GeneralSettings) {
    if let Some(b) = val.get("showAvatars").and_then(Value::as_bool) {
        general.show_avatars = b;
    }
    if let Some(b) = val.get("animatedEicons").and_then(Value::as_bool) {
        general.animated_eicons = b;
    }
    if let Some(b) = val.get("playSound").and_then(Value::as_bool) {
        general.play_sound = b;
    }
    if let Some(b) = val.get("notifications").and_then(Value::as_bool) {
        general.desktop_notifications = b;
    }
    if let Some(b) = val.get("alwaysNotify").and_then(Value::as_bool) {
        general.always_notify = b;
    }
    if let Some(b) = val.get("highlight").and_then(Value::as_bool) {
        general.highlight_self = b;
    }
    if let Some(b) = val.get("logMessages").and_then(Value::as_bool) {
        general.log_messages = b;
    }
    if let Some(b) = val.get("horizonLogChannels").and_then(Value::as_bool) {
        general.log_channels = b;
    }
    if let Some(b) = val.get("logAds").and_then(Value::as_bool) {
        general.log_ads = b;
    }
    if let Some(b) = val.get("enterSend").and_then(Value::as_bool) {
        general.enter_send = b;
    }
    if let Some(b) = val.get("eventMessages").and_then(Value::as_bool) {
        general.event_messages_in_active_tab = b;
    }
    if let Some(b) = val.get("horizonShowSigninNotifications").and_then(Value::as_bool) {
        general.show_signin_notifications = b;
    }
    if let Some(b) = val.get("joinMessages").and_then(Value::as_bool) {
        general.show_join_messages = b;
    }
    if let Some(b) = val.get("horizonShowGenderMarker").and_then(Value::as_bool) {
        general.show_gender_markers = b;
    }
    if let Some(b) = val.get("messageGrouping").and_then(Value::as_bool) {
        general.message_grouping = b;
    }
    if let Some(mode) = val.get("chatLayoutMode").and_then(Value::as_str) {
        general.layout_mode = if mode == "classic" {
            ChatLayoutMode::Classic
        } else {
            ChatLayoutMode::Modern
        };
    }
    if let Some(idle) = val.get("idleTimer").and_then(Value::as_u64) {
        general.idle_timer_minutes = idle.min(1440) as u32;
    }
    if let Some(arr) = val.get("highlightWords").and_then(Value::as_array) {
        for w in arr.iter().filter_map(Value::as_str) {
            if !general.highlight_words.iter().any(|x| x.eq_ignore_ascii_case(w)) {
                general.highlight_words.push(w.to_string());
            }
        }
    }
    if let Some(arr) = val.get("horizonHighlightUsers").and_then(Value::as_array) {
        for u in arr.iter().filter_map(Value::as_str) {
            if !general.highlight_users.iter().any(|x| x.eq_ignore_ascii_case(u)) {
                general.highlight_users.push(u.to_string());
            }
        }
    }
    if let Some(arr) = val.get("disallowedTags").and_then(Value::as_array) {
        for t in arr.iter().filter_map(Value::as_str) {
            if !general.disallowed_tags.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                general.disallowed_tags.push(t.to_string());
            }
        }
    }
}

/// Auto-detect existing local Horizon / F-Chat data directories on this machine.
pub fn detect_horizon_data_dirs() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(base) = directories::BaseDirs::new() {
        let cfg = base.config_dir();
        for name in ["Horizon", "horizon", "horizon-electron", "fchat"] {
            let candidate = cfg.join(name).join("data");
            if candidate.is_dir() && !found.contains(&candidate) {
                found.push(candidate);
            }
        }
    }
    found
}

// ─── Export & Automated Backup Engine ───────────────────────────────────────

#[derive(Debug, Clone)]
pub struct LocalCharacterBackupInfo {
    pub name: String,
    pub has_settings: bool,
    pub log_file_count: usize,
    pub log_bytes: u64,
}

#[derive(Debug, Clone, Default)]
pub struct LocalBackupInventory {
    pub characters: Vec<LocalCharacterBackupInfo>,
    pub total_log_files: usize,
    pub total_log_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BackupExportOptions {
    pub selected_characters: HashSet<String>,
    pub include_general_settings: bool,
    pub include_logs: bool,
    pub include_character_settings: bool,
}

impl BackupExportOptions {
    pub fn all_from_inventory(inv: &LocalBackupInventory) -> Self {
        Self {
            selected_characters: inv.characters.iter().map(|c| c.name.clone()).collect(),
            include_general_settings: true,
            include_logs: true,
            include_character_settings: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct BackupExportReport {
    pub zip_path: PathBuf,
    pub characters_exported: usize,
    pub log_files_exported: usize,
    pub total_files: usize,
    pub archive_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct BackupArchiveEntry {
    pub filename: String,
    pub path: PathBuf,
    pub size_bytes: u64,
    pub modified_unix: i64,
}

fn is_non_character_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "cache" | "backups" | "dictionaries" | "logs" | "tmp" | "_"
    ) || name.starts_with('.')
}

/// Scan local `SettingsStore` and `LogStore` directories to build an export inventory.
pub fn inspect_local_backup_data(
    settings_store: &SettingsStore,
    log_store: &LogStore,
) -> LocalBackupInventory {
    let mut map: BTreeMap<String, LocalCharacterBackupInfo> = BTreeMap::new();

    // 1. Scan settings directories
    if let Ok(entries) = std::fs::read_dir(settings_store.data_dir()) {
        for entry in entries.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_non_character_dir(&name) {
                continue;
            }
            let has_settings = entry.path().join("character_settings.json").is_file();
            if has_settings {
                let info = map.entry(name.clone()).or_insert_with(|| LocalCharacterBackupInfo {
                    name,
                    has_settings: false,
                    log_file_count: 0,
                    log_bytes: 0,
                });
                info.has_settings = true;
            }
        }
    }

    // 2. Scan log directories
    if let Ok(entries) = std::fs::read_dir(log_store.root_dir()) {
        for entry in entries.flatten() {
            if !entry.path().is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if is_non_character_dir(&name) {
                continue;
            }
            let logs_dir = entry.path().join("logs");
            if !logs_dir.is_dir() {
                continue;
            }
            let mut count = 0usize;
            let mut bytes = 0u64;
            if let Ok(files) = std::fs::read_dir(&logs_dir) {
                for f in files.flatten() {
                    let p = f.path();
                    if !p.is_file() {
                        continue;
                    }
                    let fname = f.file_name().to_string_lossy().into_owned();
                    if is_filesystem_artifact(&fname) {
                        continue;
                    }
                    let sz = f.metadata().map(|m| m.len()).unwrap_or(0);
                    bytes = bytes.saturating_add(sz);
                    if !fname.ends_with(".idx") {
                        count += 1;
                    }
                }
            }
            if count > 0 {
                let info = map.entry(name.clone()).or_insert_with(|| LocalCharacterBackupInfo {
                    name,
                    has_settings: false,
                    log_file_count: 0,
                    log_bytes: 0,
                });
                info.log_file_count += count;
                info.log_bytes = info.log_bytes.saturating_add(bytes);
            }
        }
    }

    let mut inv = LocalBackupInventory::default();
    for info in map.into_values() {
        inv.total_log_files += info.log_file_count;
        inv.total_log_bytes = inv.total_log_bytes.saturating_add(info.log_bytes);
        inv.characters.push(info);
    }
    inv
}

/// Export selected settings and chat logs into a compressed, atomic F-Chat RS `.zip` backup archive.
pub fn export_backup(
    dest_zip: &Path,
    options: &BackupExportOptions,
    log_store: &LogStore,
    settings_store: &SettingsStore,
    general: &GeneralSettings,
) -> Result<BackupExportReport, BackupError> {
    if let Some(parent) = dest_zip.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    let tmp_zip = dest_zip.with_extension(format!("zip.tmp.{}", Uuid::new_v4()));
    let write_res: Result<(usize, usize, usize), BackupError> = (|| {
        let file = File::create(&tmp_zip)?;
        let mut zw = ZipWriter::new(file);
        let zip_opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let mut total_files = 0usize;
        let mut log_files_exported = 0usize;
        let mut exported_chars: Vec<String> = Vec::new();
        let mut wrote_pinned = false;
        let mut wrote_eicons = false;
        let mut wrote_recents = false;
        let mut wrote_hidden = false;
        let mut wrote_char_settings = false;

        if options.include_general_settings {
            // 1. Horizon-compatible root `settings` file
            let horizon_general = serde_json::json!({
                "account": general.account,
                "host": general.host,
                "use12HourTime": general.use_12_hour_time,
                "showSeconds": general.show_seconds,
                "enterSend": general.enter_send,
                "playSound": general.play_sound,
                "soundVolume": general.sound_volume,
                "notifications": general.desktop_notifications,
                "alwaysNotify": general.always_notify,
                "highlight": general.highlight_self,
                "highlightWords": general.highlight_words,
                "disallowedTags": general.disallowed_tags,
                "logMessages": general.log_messages,
                "logChannels": general.log_channels,
                "logAds": general.log_ads,
                "eventMessages": general.event_messages_in_active_tab,
                "showAvatars": general.show_avatars,
                "animatedEicons": general.animated_eicons,
                "fontSize": general.font_size,
                "idleTimer": general.idle_timer_minutes,
                "horizonShowCustomCharacterColors": general.show_horizon_name_colors,
                "horizonShowCustomAvatars": general.show_horizon_portraits,
            });
            if let Ok(json) = serde_json::to_vec_pretty(&horizon_general) {
                zw.start_file("settings", zip_opts)?;
                zw.write_all(&json)?;
                total_files += 1;
            }
            // 2. Lossless F-Chat RS native general settings (ignored by Horizon, used by F-Chat RS)
            if let Ok(json) = serde_json::to_vec_pretty(general) {
                zw.start_file("fchat_rs_general_settings.json", zip_opts)?;
                zw.write_all(&json)?;
                total_files += 1;
            }
        }

        let mut sorted_chars: Vec<String> = options.selected_characters.iter().cloned().collect();
        sorted_chars.sort();

        for ch in &sorted_chars {
            let mut ch_had_data = false;

            if options.include_character_settings {
                let cs_path = settings_store
                    .data_dir()
                    .join(crate::safe_path_component(ch))
                    .join("character_settings.json");
                if cs_path.is_file() {
                    let cs = settings_store.load_character(ch);

                    // Write Horizon-compatible per-character settings files
                    let pinned_val = serde_json::json!({
                        "channels": cs.pinned_channels,
                        "private": cs.pinned_private,
                    });
                    if let Ok(b) = serde_json::to_vec_pretty(&pinned_val) {
                        zw.start_file(format!("characters/{ch}/settings/pinned"), zip_opts)?;
                        zw.write_all(&b)?;
                        total_files += 1;
                        wrote_pinned = true;
                        ch_had_data = true;
                    }
                    let mut exported_eicons = cs.favorite_eicons.clone();
                    for g in &general.pinned_eicons {
                        if !exported_eicons.iter().any(|x| x.eq_ignore_ascii_case(g)) {
                            exported_eicons.push(g.clone());
                        }
                    }
                    if !exported_eicons.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&exported_eicons) {
                            zw.start_file(
                                format!("characters/{ch}/settings/favoriteEIcons"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_eicons = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.recent_private.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.recent_private) {
                            zw.start_file(format!("characters/{ch}/settings/recent"), zip_opts)?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_recents = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.recent_channels.is_empty() {
                        let rec_chans: Vec<Value> = cs
                            .recent_channels
                            .iter()
                            .map(|(id, name)| serde_json::json!({ "channel": id, "name": name }))
                            .collect();
                        if let Ok(b) = serde_json::to_vec_pretty(&rec_chans) {
                            zw.start_file(
                                format!("characters/{ch}/settings/recentChannels"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_recents = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.hidden_users.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.hidden_users) {
                            zw.start_file(
                                format!("characters/{ch}/settings/hiddenUsers"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_hidden = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.ads.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.ads) {
                            zw.start_file(format!("characters/{ch}/settings/ads"), zip_opts)?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_char_settings = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.channel_groups.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.channel_groups) {
                            zw.start_file(
                                format!("characters/{ch}/settings/channelGroups"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_char_settings = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.channel_modes.is_empty() {
                        let modes: BTreeMap<&String, &str> = cs
                            .channel_modes
                            .iter()
                            .map(|(k, v)| {
                                let s = match v {
                                    ChannelMode::Chat => "chat",
                                    ChannelMode::Ads => "ads",
                                    ChannelMode::Both => "both",
                                };
                                (k, s)
                            })
                            .collect();
                        if let Ok(b) = serde_json::to_vec_pretty(&modes) {
                            zw.start_file(format!("characters/{ch}/settings/modes"), zip_opts)?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_char_settings = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.status_history.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.status_history) {
                            zw.start_file(
                                format!("characters/{ch}/settings/statusHistory"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_char_settings = true;
                            ch_had_data = true;
                        }
                    }
                    if !cs.status_pins.is_empty() {
                        if let Ok(b) = serde_json::to_vec_pretty(&cs.status_pins) {
                            zw.start_file(
                                format!("characters/{ch}/settings/statusPins"),
                                zip_opts,
                            )?;
                            zw.write_all(&b)?;
                            total_files += 1;
                            wrote_char_settings = true;
                            ch_had_data = true;
                        }
                    }
                    let char_generic = serde_json::json!({
                        "highlightWords": cs.highlight_words,
                        "horizonHighlightUsers": cs.highlight_users,
                    });
                    if let Ok(b) = serde_json::to_vec_pretty(&char_generic) {
                        zw.start_file(format!("characters/{ch}/settings/settings"), zip_opts)?;
                        zw.write_all(&b)?;
                        total_files += 1;
                        wrote_char_settings = true;
                        ch_had_data = true;
                    }

                    // Lossless F-Chat RS character settings (ignored by Horizon, used by F-Chat RS)
                    if let Ok(bytes) = std::fs::read(&cs_path) {
                        zw.start_file(format!("characters/{ch}/fchat_rs_settings.json"), zip_opts)?;
                        zw.write_all(&bytes)?;
                        total_files += 1;
                        ch_had_data = true;
                    }
                }
            }

            if options.include_logs {
                let logs_dir = log_store
                    .root_dir()
                    .join(crate::safe_path_component(ch))
                    .join("logs");
                if logs_dir.is_dir() {
                    if let Ok(entries) = std::fs::read_dir(&logs_dir) {
                        for entry in entries.flatten() {
                            let p = entry.path();
                            if !p.is_file() {
                                continue;
                            }
                            let fname = entry.file_name().to_string_lossy().into_owned();
                            if is_filesystem_artifact(&fname) {
                                continue;
                            }
                            if let Ok(bytes) = std::fs::read(&p) {
                                zw.start_file(format!("characters/{ch}/logs/{fname}"), zip_opts)?;
                                zw.write_all(&bytes)?;
                                total_files += 1;
                                if !fname.ends_with(".idx") {
                                    log_files_exported += 1;
                                }
                                ch_had_data = true;
                            }
                        }
                    }
                }
            }

            if ch_had_data {
                exported_chars.push(ch.clone());
            }
        }

        // Write Horizon v2-compliant manifest (`app: "horizon"`, `includes`, `expectedFiles` = non-manifest count)
        let manifest = HorizonManifest {
            version: 2,
            created_at: Utc::now().to_rfc3339(),
            app: "horizon".to_string(),
            expected_files: total_files,
            characters: exported_chars.clone(),
            includes: HorizonManifestIncludes {
                general_settings: options.include_general_settings,
                logs: options.include_logs && log_files_exported > 0,
                drafts: false,
                character_settings: wrote_char_settings,
                pinned: wrote_pinned,
                eicons: wrote_eicons,
                recents: wrote_recents,
                hidden: wrote_hidden,
                json_logs: false,
            },
            log_directory: None,
        };
        if let Ok(m_json) = serde_json::to_vec_pretty(&manifest) {
            zw.start_file("manifest.json", zip_opts)?;
            zw.write_all(&m_json)?;
            total_files += 1;
        }

        zw.finish()?;
        Ok((exported_chars.len(), log_files_exported, total_files))
    })();

    let (characters_exported, log_files_exported, total_files) = match write_res {
        Ok(v) => v,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_zip);
            return Err(e);
        }
    };

    if dest_zip.exists() {
        let _ = std::fs::remove_file(dest_zip);
    }
    std::fs::rename(&tmp_zip, dest_zip)?;
    let archive_bytes = std::fs::metadata(dest_zip).map(|m| m.len()).unwrap_or(0);

    Ok(BackupExportReport {
        zip_path: dest_zip.to_path_buf(),
        characters_exported,
        log_files_exported,
        total_files,
        archive_bytes,
    })
}

const AUTO_BACKUP_PREFIX: &str = "fchat-rs-auto-backup-";

/// List existing `.zip` backups in `backup_dir`, newest first.
pub fn list_existing_backups(backup_dir: &Path) -> Vec<BackupArchiveEntry> {
    let Ok(entries) = std::fs::read_dir(backup_dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().into_owned();
        if !fname.to_ascii_lowercase().ends_with(".zip") {
            continue;
        }
        let meta = entry.metadata().ok();
        let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let modified_unix = meta
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        out.push(BackupArchiveEntry {
            filename: fname,
            path: p,
            size_bytes,
            modified_unix,
        });
    }
    out.sort_by(|a, b| {
        b.modified_unix
            .cmp(&a.modified_unix)
            .then_with(|| b.filename.cmp(&a.filename))
    });
    out
}

/// Run an automated backup into `backup_dir` and prune oldest auto-backups beyond `max_backups_to_keep`.
pub fn run_auto_backup(
    settings_store: &SettingsStore,
    log_store: &LogStore,
    general: &GeneralSettings,
    backup_dir: &Path,
) -> Result<BackupExportReport, BackupError> {
    std::fs::create_dir_all(backup_dir)?;
    let inv = inspect_local_backup_data(settings_store, log_store);
    let opts = BackupExportOptions {
        selected_characters: inv.characters.iter().map(|c| c.name.clone()).collect(),
        include_general_settings: general.auto_backup.include_general_settings,
        include_logs: general.auto_backup.include_logs,
        include_character_settings: general.auto_backup.include_character_settings,
    };

    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S");
    let dest = backup_dir.join(format!("{AUTO_BACKUP_PREFIX}{stamp}.zip"));
    let report = export_backup(&dest, &opts, log_store, settings_store, general)?;

    // Prune oldest automatic backups beyond retention limit
    let keep = general.auto_backup.max_backups_to_keep.max(1);
    let mut auto_files: Vec<BackupArchiveEntry> = list_existing_backups(backup_dir)
        .into_iter()
        .filter(|e| e.filename.starts_with(AUTO_BACKUP_PREFIX))
        .collect();
    if auto_files.len() > keep {
        for old in auto_files.drain(keep..) {
            let _ = std::fs::remove_file(&old.path);
        }
    }

    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_v2_horizon_backup_inspect_import_and_merge() {
        let tmp = std::env::temp_dir().join(format!("horizon_rs_bk_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("horizon-export-2026.zip");

        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            let opts = SimpleFileOptions::default();

            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(
                br#"{
                  "version": 2,
                  "createdAt": "2026-12-11T00:00:00Z",
                  "app": "horizon",
                  "expectedFiles": 5,
                  "characters": ["Alice"],
                  "includes": { "generalSettings": true, "logs": true, "jsonLogs": true }
                }"#,
            )
            .unwrap();

            zw.start_file("settings", opts).unwrap();
            zw.write_all(br#"{"account":"testacc","use12HourTime":true}"#)
                .unwrap();

            zw.start_file("characters/Alice/conversation-names.json", opts)
                .unwrap();
            zw.write_all(br##"{"#frontpage":"Frontpage","bob":"Bob"}"##)
                .unwrap();

            zw.start_file("characters/Alice/logs/#frontpage.json", opts)
                .unwrap();
            zw.write_all(
                br#"[
                  {"time": 1700000100, "type": 0, "sender": "Bob", "text": "Hello from v2 backup!"},
                  {"time": 1700000200, "type": 1, "sender": "Alice", "text": "waves back"}
                ]"#,
            )
            .unwrap();

            zw.start_file("characters/Alice/settings/pinned", opts)
                .unwrap();
            zw.write_all(br#"{"channels":["Frontpage"],"private":["Bob"]}"#)
                .unwrap();

            zw.start_file("characters/Alice/settings/ads", opts).unwrap();
            zw.write_all(br#"[{"disabled":false,"tags":["rp"],"content":"Looking for RP!"}]"#)
                .unwrap();

            zw.finish().unwrap();
        }

        let insp = inspect_horizon_backup(&zip_path).unwrap();
        assert!(insp.manifest.is_some());
        assert!(insp.has_general_settings);
        assert_eq!(insp.characters.len(), 1);
        assert_eq!(insp.characters[0].name, "Alice");
        assert!(insp.characters[0].has_logs);
        assert!(insp.characters[0].has_pinned);
        assert!(insp.characters[0].has_ads);

        let data_dir = tmp.join("data");
        let log_store = LogStore::new(&data_dir);
        let settings_store = SettingsStore::new(&data_dir);
        let mut general = GeneralSettings::default();

        // Pre-seed one overlapping message + one newer local message to test merge deduplication
        log_store
            .append(
                "Alice",
                "#frontpage",
                "Frontpage",
                &LogRecord {
                    time: Utc.timestamp_opt(1700000100, 0).unwrap(),
                    msg_type: LogMessageType::Message,
                    sender: "Bob".into(),
                    text: "Hello from v2 backup!".into(),
                },
            )
            .unwrap();
        log_store
            .append(
                "Alice",
                "#frontpage",
                "Frontpage",
                &LogRecord {
                    time: Utc.timestamp_opt(1700000300, 0).unwrap(),
                    msg_type: LogMessageType::Message,
                    sender: "Alice".into(),
                    text: "Local newer message".into(),
                },
            )
            .unwrap();

        let opts = BackupImportOptions::all_from_inspection(&insp);
        let report =
            import_horizon_backup(&zip_path, &opts, &log_store, &settings_store, &mut general)
                .unwrap();
        assert_eq!(report.characters_imported, 1);
        assert_eq!(report.log_conversations_imported, 1);
        assert_eq!(report.log_messages_imported, 3); // 1 overlapping deduped + 1 imported + 1 local!
        assert!(general.use_12_hour_time);
        assert_eq!(general.account, "testacc");

        let recs = log_store.get_logs_for_day("Alice", "#frontpage", None).unwrap();
        assert_eq!(recs.len(), 3);
        assert_eq!(recs[0].text, "Hello from v2 backup!");
        assert_eq!(recs[1].text, "waves back");
        assert_eq!(recs[2].text, "Local newer message");

        let cs = settings_store.load_character("Alice");
        assert_eq!(cs.pinned_channels, vec!["Frontpage"]);
        assert_eq!(cs.pinned_private, vec!["Bob"]);
        assert_eq!(cs.ads.len(), 1);
        assert_eq!(cs.ads[0].content, "Looking for RP!");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_rejects_log_viewer_zip_export() {
        let tmp = std::env::temp_dir().join(format!("horizon_rs_lv_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let zip_path = tmp.join("logs-viewer.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = ZipWriter::new(f);
            zw.start_file("Frontpage/2026-12-10.txt", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"[12:00] Bob: hi").unwrap();
            zw.finish().unwrap();
        }
        let err = inspect_horizon_backup(&zip_path).unwrap_err();
        assert!(matches!(err, BackupError::LogViewerExportNotSupported));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn test_export_and_reimport_roundtrip_and_auto_backup_pruning() {
        let tmp = std::env::temp_dir().join(format!("fchat_rs_exp_ut_{}", Uuid::new_v4()));
        let src_data = tmp.join("src_data");
        let dst_data = tmp.join("dst_data");
        let backups_dir = tmp.join("backups");
        std::fs::create_dir_all(&src_data).unwrap();
        std::fs::create_dir_all(&dst_data).unwrap();

        let src_logs = LogStore::new(&src_data);
        let src_settings = SettingsStore::new(&src_data);
        let mut src_general = GeneralSettings::default();
        src_general.account = "export_acc".into();
        src_general.font_size = 17.5;
        src_general.auto_backup.max_backups_to_keep = 2;
        src_settings.save_general(&src_general);

        let mut cs = crate::CharacterSettings::default();
        cs.pinned_channels = vec!["Frontpage".into()];
        cs.favorite_eicons = vec!["party".into()];
        src_settings.save_character("Nova", &cs);

        src_logs
            .append(
                "Nova",
                "#frontpage",
                "Frontpage",
                &LogRecord {
                    time: Utc.timestamp_opt(1700001000, 0).unwrap(),
                    msg_type: LogMessageType::Message,
                    sender: "Nova".into(),
                    text: "Export roundtrip test!".into(),
                },
            )
            .unwrap();

        let inv = inspect_local_backup_data(&src_settings, &src_logs);
        assert_eq!(inv.characters.len(), 1);
        assert_eq!(inv.characters[0].name, "Nova");
        assert_eq!(inv.characters[0].log_file_count, 1);

        let export_zip = tmp.join("manual-export.zip");
        let opts = BackupExportOptions::all_from_inventory(&inv);
        let exp_rep =
            export_backup(&export_zip, &opts, &src_logs, &src_settings, &src_general).unwrap();
        assert_eq!(exp_rep.characters_exported, 1);
        assert_eq!(exp_rep.log_files_exported, 1);
        assert!(exp_rep.archive_bytes > 0);

        // Inspect & verify Horizon v2 manifest + entries + import into a fresh data dir
        let insp = inspect_horizon_backup(&export_zip).unwrap();
        let manifest = insp.manifest.as_ref().unwrap();
        assert_eq!(manifest.app, "horizon");
        assert_eq!(manifest.version, 2);
        assert!(manifest.includes.general_settings);
        assert!(manifest.includes.logs);
        assert!(manifest.includes.pinned);
        assert!(manifest.includes.eicons);
        assert!(!manifest.includes.json_logs);
        assert!(insp.has_general_settings);
        assert_eq!(insp.characters.len(), 1);

        // Verify Horizon-required entries exist directly inside the ZIP
        {
            let f = File::open(&export_zip).unwrap();
            let mut za = ZipArchive::new(f).unwrap();
            assert!(za.by_name("manifest.json").is_ok());
            assert!(za.by_name("settings").is_ok());
            assert!(za.by_name("characters/Nova/settings/pinned").is_ok());
            assert!(za.by_name("characters/Nova/settings/favoriteEIcons").is_ok());
            assert!(za.by_name("characters/Nova/logs/#frontpage").is_ok());
            assert!(za.by_name("characters/Nova/logs/#frontpage.idx").is_ok());
        }

        let dst_logs = LogStore::new(&dst_data);
        let dst_settings = SettingsStore::new(&dst_data);
        let mut dst_general = GeneralSettings::default();
        let imp_opts = BackupImportOptions::all_from_inspection(&insp);
        let imp_rep = import_horizon_backup(
            &export_zip,
            &imp_opts,
            &dst_logs,
            &dst_settings,
            &mut dst_general,
        )
        .unwrap();
        assert_eq!(imp_rep.characters_imported, 1);
        assert_eq!(imp_rep.log_messages_imported, 1);
        assert_eq!(dst_general.account, "export_acc");
        assert!((dst_general.font_size - 17.5).abs() < 0.01);
        let restored_cs = dst_settings.load_character("Nova");
        assert_eq!(restored_cs.pinned_channels, vec!["Frontpage"]);
        assert_eq!(restored_cs.favorite_eicons, vec!["party"]);

        // Test auto-backup creation + retention pruning (max_backups_to_keep = 2)
        std::fs::create_dir_all(&backups_dir).unwrap();
        for idx in 0..3 {
            let fake = backups_dir.join(format!("fchat-rs-auto-backup-2026-01-0{}_000000.zip", idx + 1));
            std::fs::write(&fake, b"old").unwrap();
        }
        let auto_rep = run_auto_backup(&src_settings, &src_logs, &src_general, &backups_dir).unwrap();
        assert!(auto_rep.zip_path.is_file());
        let listed = list_existing_backups(&backups_dir);
        assert_eq!(listed.len(), 2);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
