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
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use zip::ZipArchive;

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
    #[serde(rename = "logDirectory")]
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
                    if m.app == "horizon" {
                        manifest = Some(m);
                    }
                }
            }
            continue;
        }

        if norm == "settings" {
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

    // Second pass: extract logs and settings
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let Some(norm) = normalize_zip_path(entry.name()) else {
            continue;
        };

        // Root general settings (`settings`)
        if norm == "settings" && options.include_general_settings {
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
            "settings" => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;
    use zip::ZipWriter;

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
}
