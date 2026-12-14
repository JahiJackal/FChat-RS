use crate::safe_path_component;
use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Horizon-compatible message type byte values (`Conversation.Message.Type`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LogMessageType {
    Message = 0,
    Action = 1,
    Ad = 2,
    Roll = 3,
    Warn = 4,
    Event = 5,
    Bcast = 6,
}

impl LogMessageType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Message,
            1 => Self::Action,
            2 => Self::Ad,
            3 => Self::Roll,
            4 => Self::Warn,
            5 => Self::Event,
            6 => Self::Bcast,
            _ => Self::Message,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogRecord {
    pub time: DateTime<Utc>,
    pub msg_type: LogMessageType,
    pub sender: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct LoggedConversation {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy)]
pub struct DayIndexEntry {
    pub day_number: u16,
    pub byte_offset: u64,
}

#[derive(Debug, Error)]
pub enum LogError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Corrupt log record")]
    Corrupt,
}

/// Compute Horizon's local calendar day number (`Math.floor(ms / 86400000 - tzOffsetMin / 1440)`).
pub fn local_day_number(time: DateTime<Utc>) -> u16 {
    let local = time.with_timezone(&Local);
    let offset_secs = local.offset().local_minus_utc() as i64;
    let adjusted = time.timestamp() + offset_secs;
    (adjusted.div_euclid(86_400)).clamp(0, u16::MAX as i64) as u16
}

/// Convert a local day number back to a formatted `YYYY-MM-DD` label.
pub fn format_day_number(day: u16) -> String {
    let secs = (day as i64) * 86_400 + 43_200; // noon UTC avoids date boundary shifts
    Utc.timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| format!("Day {day}"))
}

/// Binary log store implementing Horizon's exact `<key>` + `<key>.idx` on-disk format.
#[derive(Debug, Clone)]
pub struct LogStore {
    root_dir: PathBuf,
}

impl LogStore {
    pub fn new(root_dir: impl Into<PathBuf>) -> Self {
        Self {
            root_dir: root_dir.into(),
        }
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn logs_dir(&self, character: &str) -> PathBuf {
        self.root_dir
            .join(safe_path_component(character))
            .join("logs")
    }

    fn data_path(&self, character: &str, conv_key: &str) -> PathBuf {
        self.logs_dir(character).join(safe_path_component(conv_key))
    }

    fn idx_path(&self, character: &str, conv_key: &str) -> PathBuf {
        self.logs_dir(character)
            .join(format!("{}.idx", safe_path_component(conv_key)))
    }

    /// Append a message record in Horizon's binary format and update `.idx` if the day rolled over.
    pub fn append(
        &self,
        character: &str,
        conv_key: &str,
        conv_name: &str,
        record: &LogRecord,
    ) -> Result<(), LogError> {
        let dir = self.logs_dir(character);
        fs::create_dir_all(&dir)?;

        let data_path = self.data_path(character, conv_key);
        let idx_path = self.idx_path(character, conv_key);

        let mut data_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&data_path)?;
        let start_offset = data_file.metadata()?.len();

        let sender_bytes = if record.msg_type == LogMessageType::Event {
            &[][..]
        } else {
            let b = record.sender.as_bytes();
            &b[..b.len().min(255)]
        };
        let text_bytes = {
            let b = record.text.as_bytes();
            &b[..b.len().min(u16::MAX as usize)]
        };

        let body_len = 4 + 1 + 1 + sender_bytes.len() + 2 + text_bytes.len();
        let mut buf = Vec::with_capacity(body_len + 2);
        buf.extend_from_slice(&(record.time.timestamp() as u32).to_le_bytes());
        buf.push(record.msg_type as u8);
        buf.push(sender_bytes.len() as u8);
        buf.extend_from_slice(sender_bytes);
        buf.extend_from_slice(&(text_bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(text_bytes);
        buf.extend_from_slice(&(body_len as u16).to_le_bytes());

        data_file.write_all(&buf)?;

        // Update `.idx` file if new file or new calendar day
        let day = local_day_number(record.time);
        let needs_header = !idx_path.exists() || fs::metadata(&idx_path)?.len() == 0;
        let last_day = if needs_header {
            None
        } else {
            self.read_index(character, conv_key)?
                .1
                .last()
                .map(|e| e.day_number)
        };

        if needs_header || last_day != Some(day) {
            let mut idx_file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&idx_path)?;
            if needs_header {
                let name_bytes = conv_name.as_bytes();
                let nlen = name_bytes.len().min(255);
                idx_file.write_all(&[nlen as u8])?;
                idx_file.write_all(&name_bytes[..nlen])?;
            }
            // 2-byte day + 5-byte (40-bit) little-endian offset
            let mut entry = [0u8; 7];
            entry[0..2].copy_from_slice(&day.to_le_bytes());
            let off_bytes = start_offset.to_le_bytes();
            entry[2..7].copy_from_slice(&off_bytes[0..5]);
            idx_file.write_all(&entry)?;
        }

        Ok(())
    }

    /// Read the `.idx` header name and day-offset entries.
    pub fn read_index(
        &self,
        character: &str,
        conv_key: &str,
    ) -> Result<(String, Vec<DayIndexEntry>), LogError> {
        let idx_path = self.idx_path(character, conv_key);
        if !idx_path.exists() {
            return Ok((conv_key.to_string(), Vec::new()));
        }
        let bytes = fs::read(&idx_path)?;
        if bytes.is_empty() {
            return Ok((conv_key.to_string(), Vec::new()));
        }
        let name_len = bytes[0] as usize;
        if bytes.len() < 1 + name_len {
            return Err(LogError::Corrupt);
        }
        let name = String::from_utf8_lossy(&bytes[1..1 + name_len]).into_owned();
        let mut entries = Vec::new();
        let mut pos = 1 + name_len;
        while pos + 7 <= bytes.len() {
            let day_number = u16::from_le_bytes([bytes[pos], bytes[pos + 1]]);
            let mut off_buf = [0u8; 8];
            off_buf[0..5].copy_from_slice(&bytes[pos + 2..pos + 7]);
            let byte_offset = u64::from_le_bytes(off_buf);
            entries.push(DayIndexEntry {
                day_number,
                byte_offset,
            });
            pos += 7;
        }
        Ok((name, entries))
    }

    /// Reverse-scan from EOF using the 2-byte trailer to load the last `limit` records in O(limit) seeks.
    pub fn get_backlog(
        &self,
        character: &str,
        conv_key: &str,
        limit: usize,
    ) -> Result<Vec<LogRecord>, LogError> {
        let data_path = self.data_path(character, conv_key);
        if !data_path.exists() || limit == 0 {
            return Ok(Vec::new());
        }
        let mut file = File::open(&data_path)?;
        let mut cursor = file.metadata()?.len();
        let mut records = Vec::with_capacity(limit);

        while cursor >= 2 && records.len() < limit {
            file.seek(SeekFrom::Start(cursor - 2))?;
            let mut trailer = [0u8; 2];
            file.read_exact(&mut trailer)?;
            let body_len = u16::from_le_bytes(trailer) as u64;
            if body_len < 8 || cursor < body_len + 2 {
                break;
            }
            let record_start = cursor - 2 - body_len;
            file.seek(SeekFrom::Start(record_start))?;
            let mut body = vec![0u8; body_len as usize];
            file.read_exact(&mut body)?;
            if let Ok(rec) = decode_record(&body) {
                records.push(rec);
            } else {
                break;
            }
            cursor = record_start;
        }

        records.reverse();
        Ok(records)
    }

    /// Load all messages for a specific calendar day (or all days if `day` is `None`).
    pub fn get_logs_for_day(
        &self,
        character: &str,
        conv_key: &str,
        day: Option<u16>,
    ) -> Result<Vec<LogRecord>, LogError> {
        let data_path = self.data_path(character, conv_key);
        if !data_path.exists() {
            return Ok(Vec::new());
        }
        let mut file = File::open(&data_path)?;
        let file_len = file.metadata()?.len();

        let (start_offset, end_offset) = match day {
            None => (0, file_len),
            Some(target_day) => {
                let (_, entries) = self.read_index(character, conv_key)?;
                let Some(pos) = entries.iter().position(|e| e.day_number == target_day) else {
                    return Ok(Vec::new());
                };
                let start = entries[pos].byte_offset;
                let end = entries
                    .get(pos + 1)
                    .map(|e| e.byte_offset)
                    .unwrap_or(file_len);
                (start, end.min(file_len))
            }
        };

        if start_offset >= end_offset {
            return Ok(Vec::new());
        }

        file.seek(SeekFrom::Start(start_offset))?;
        let mut chunk = vec![0u8; (end_offset - start_offset) as usize];
        file.read_exact(&mut chunk)?;

        let mut records = Vec::new();
        let mut pos = 0;
        while pos + 8 <= chunk.len() {
            let sender_len = chunk[pos + 5] as usize;
            if pos + 6 + sender_len + 2 > chunk.len() {
                break;
            }
            let msg_len =
                u16::from_le_bytes([chunk[pos + 6 + sender_len], chunk[pos + 7 + sender_len]])
                    as usize;
            let body_len = 8 + sender_len + msg_len;
            if pos + body_len + 2 > chunk.len() {
                break;
            }
            if let Ok(rec) = decode_record(&chunk[pos..pos + body_len]) {
                records.push(rec);
            }
            pos += body_len + 2;
        }
        Ok(records)
    }

    /// Replace a conversation's binary log and `.idx` file from a sorted slice of `LogRecord`s.
    pub fn write_records(
        &self,
        character: &str,
        conv_key: &str,
        conv_name: &str,
        records: &[LogRecord],
    ) -> Result<(), LogError> {
        let dir = self.logs_dir(character);
        fs::create_dir_all(&dir)?;

        let data_path = self.data_path(character, conv_key);
        let idx_path = self.idx_path(character, conv_key);

        let mut data_buf = Vec::new();
        let mut idx_entries: Vec<(u16, u64)> = Vec::new();
        let mut last_day: Option<u16> = None;

        for record in records {
            let start_offset = data_buf.len() as u64;
            let day = local_day_number(record.time);
            if last_day != Some(day) {
                idx_entries.push((day, start_offset));
                last_day = Some(day);
            }

            let sender_bytes = if record.msg_type == LogMessageType::Event {
                &[][..]
            } else {
                let b = record.sender.as_bytes();
                &b[..b.len().min(255)]
            };
            let text_bytes = {
                let b = record.text.as_bytes();
                &b[..b.len().min(u16::MAX as usize)]
            };
            let body_len = 4 + 1 + 1 + sender_bytes.len() + 2 + text_bytes.len();
            data_buf.extend_from_slice(&(record.time.timestamp() as u32).to_le_bytes());
            data_buf.push(record.msg_type as u8);
            data_buf.push(sender_bytes.len() as u8);
            data_buf.extend_from_slice(sender_bytes);
            data_buf.extend_from_slice(&(text_bytes.len() as u16).to_le_bytes());
            data_buf.extend_from_slice(text_bytes);
            data_buf.extend_from_slice(&(body_len as u16).to_le_bytes());
        }

        fs::write(&data_path, &data_buf)?;

        let mut idx_buf = Vec::new();
        let name_bytes = conv_name.as_bytes();
        let nlen = name_bytes.len().min(255);
        idx_buf.push(nlen as u8);
        idx_buf.extend_from_slice(&name_bytes[..nlen]);
        for (day, off) in idx_entries {
            idx_buf.extend_from_slice(&day.to_le_bytes());
            let off_bytes = off.to_le_bytes();
            idx_buf.extend_from_slice(&off_bytes[0..5]);
        }
        fs::write(&idx_path, &idx_buf)?;

        Ok(())
    }

    pub fn list_characters(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.root_dir) else {
            return Vec::new();
        };
        let mut chars: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join("logs").is_dir())
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|n| n != "_")
            .collect();
        chars.sort_by_key(|a| a.to_lowercase());
        chars
    }

    pub fn list_conversations(&self, character: &str) -> Vec<LoggedConversation> {
        let dir = self.logs_dir(character);
        let Ok(entries) = fs::read_dir(&dir) else {
            return Vec::new();
        };
        let mut convs = Vec::new();
        for entry in entries.filter_map(|e| e.ok()) {
            let fname = entry.file_name().to_string_lossy().into_owned();
            if let Some(key) = fname.strip_suffix(".idx") {
                let name = self
                    .read_index(character, key)
                    .map(|(n, _)| n)
                    .unwrap_or_else(|_| key.to_string());
                convs.push(LoggedConversation {
                    key: key.to_string(),
                    name,
                });
            }
        }
        convs.sort_by_key(|c| c.name.to_lowercase());
        convs
    }
}

/// Parse all valid binary records from an in-memory Horizon log byte buffer.
pub fn parse_binary_log_bytes(bytes: &[u8]) -> Vec<LogRecord> {
    let mut records = Vec::new();
    let mut pos = 0;
    while pos + 10 <= bytes.len() {
        let sender_len = bytes[pos + 5] as usize;
        if pos + 6 + sender_len + 2 > bytes.len() {
            break;
        }
        let msg_len =
            u16::from_le_bytes([bytes[pos + 6 + sender_len], bytes[pos + 7 + sender_len]]) as usize;
        let body_len = 8 + sender_len + msg_len;
        if pos + body_len + 2 > bytes.len() {
            break;
        }
        let trailer = u16::from_le_bytes([bytes[pos + body_len], bytes[pos + body_len + 1]]) as usize;
        if trailer != body_len {
            break;
        }
        if let Ok(rec) = decode_record(&bytes[pos..pos + body_len]) {
            records.push(rec);
        } else {
            break;
        }
        pos += body_len + 2;
    }
    records
}

/// Read the UTF-8 conversation display name from a raw Horizon `.idx` header buffer.
pub fn read_index_header_name(bytes: &[u8]) -> Option<String> {
    let len = *bytes.first()? as usize;
    if len == 0 || bytes.len() < 1 + len {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes[1..1 + len]).into_owned())
}

fn decode_record(body: &[u8]) -> Result<LogRecord, LogError> {
    if body.len() < 8 {
        return Err(LogError::Corrupt);
    }
    let ts = u32::from_le_bytes([body[0], body[1], body[2], body[3]]) as i64;
    let msg_type = LogMessageType::from_u8(body[4]);
    let sender_len = body[5] as usize;
    if body.len() < 6 + sender_len + 2 {
        return Err(LogError::Corrupt);
    }
    let sender = String::from_utf8_lossy(&body[6..6 + sender_len]).into_owned();
    let msg_len =
        u16::from_le_bytes([body[6 + sender_len], body[7 + sender_len]]) as usize;
    if body.len() < 8 + sender_len + msg_len {
        return Err(LogError::Corrupt);
    }
    let text =
        String::from_utf8_lossy(&body[8 + sender_len..8 + sender_len + msg_len]).into_owned();
    let time = Utc.timestamp_opt(ts, 0).single().unwrap_or_else(Utc::now);
    Ok(LogRecord {
        time,
        msg_type,
        sender,
        text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn test_binary_log_roundtrip_and_backlog() {
        let dir = env::temp_dir().join(format!("horizon_rs_log_test_{}", uuid::Uuid::new_v4()));
        let store = LogStore::new(&dir);

        let now = Utc::now();
        for i in 0..5 {
            store
                .append(
                    "Alice",
                    "#frontpage",
                    "Frontpage",
                    &LogRecord {
                        time: now,
                        msg_type: if i == 1 {
                            LogMessageType::Action
                        } else {
                            LogMessageType::Message
                        },
                        sender: "Bob".into(),
                        text: format!("Message #{i}"),
                    },
                )
                .unwrap();
        }

        let backlog = store.get_backlog("Alice", "#frontpage", 3).unwrap();
        assert_eq!(backlog.len(), 3);
        assert_eq!(backlog[0].text, "Message #2");
        assert_eq!(backlog[2].text, "Message #4");

        let (name, idx) = store.read_index("Alice", "#frontpage").unwrap();
        assert_eq!(name, "Frontpage");
        assert_eq!(idx.len(), 1);

        let day_logs = store
            .get_logs_for_day("Alice", "#frontpage", Some(idx[0].day_number))
            .unwrap();
        assert_eq!(day_logs.len(), 5);
        assert_eq!(day_logs[1].msg_type, LogMessageType::Action);

        let _ = fs::remove_dir_all(&dir);
    }
}
