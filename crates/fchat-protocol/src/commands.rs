use crate::decode_html;
use crate::types::{ChannelMode, Gender, Status, TypingStatus};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("Frame too short: {0:?}")]
    FrameTooShort(String),
    #[error("JSON parse error for command {cmd}: {source}")]
    JsonParse {
        cmd: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("JSON serialize error: {0}")]
    JsonSerialize(#[from] serde_json::Error),
}

/// Fatal errors that cause disconnect (with reconnect unless also in `DIE_ERRORS`).
pub const FATAL_ERRORS: &[i32] = &[2, 3, 4, 9, 30, 31, 33, 39, 40, 62, -4];
/// Terminal errors that abort reconnection completely.
pub const DIE_ERRORS: &[i32] = &[9, 30, 31, 39, 40];

/// All Client -> Server WebSocket commands.
#[derive(Debug, Clone)]
pub enum ClientCommand {
    Acb { character: String },
    Aop { character: String },
    Bro { message: String },
    Cbl { channel: String },
    Cbu { character: String, channel: String },
    Ccr { channel: String },
    Cds { channel: String, description: String },
    Cha,
    Ciu { channel: String, character: String },
    Cku { channel: String, character: String },
    Coa { channel: String, character: String },
    Col { channel: String },
    Cor { channel: String, character: String },
    Crc { channel: String },
    Cso { character: String, channel: String },
    Ctu { channel: String, character: String, length: u32 },
    Cub { channel: String, character: String },
    Dop { character: String },
    Fks(FksRequest),
    Frl,
    Idn {
        account: String,
        ticket: String,
        character: String,
        cname: String,
        cversion: String,
    },
    IgnAdd { character: String },
    IgnDelete { character: String },
    IgnNotify { character: String },
    IgnList,
    Jch { channel: String },
    Kic { channel: String },
    Kik { character: String },
    Kin { character: String },
    Lch { channel: String },
    Lrp { channel: String, message: String },
    Msg { channel: String, message: String },
    Ors,
    Pcr,
    Pin,
    Pri { recipient: String, message: String },
    Pro { character: String },
    Rld { save: Option<String> },
    RllChannel { channel: String, dice: String },
    RllPrivate { recipient: String, dice: String },
    Rmo { channel: String, mode: ChannelMode },
    Rst { channel: String, public: bool },
    Rwd { character: String },
    Scp { add: bool, character: String },
    SfcReport { report: String, tab: Option<String>, logid: u64 },
    SfcConfirm { callid: u64 },
    Sta { status: Status, statusmsg: String },
    Tmo { character: String, time: u32, reason: String },
    Tpn { character: String, status: TypingStatus },
    Unb { character: String },
    Upt,
    Zzz { command: String, arg: String },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FksRequest {
    pub kinks: Vec<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub genders: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub orientations: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub languages: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub furryprefs: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub roles: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub positions: Vec<String>,
}

impl ClientCommand {
    /// Encode into F-Chat wire frame: `CMD` or `CMD {json}`.
    pub fn encode(&self) -> Result<String, ProtocolError> {
        let (code, payload): (&str, Option<Value>) = match self {
            Self::Acb { character } => ("ACB", Some(serde_json::json!({ "character": character }))),
            Self::Aop { character } => ("AOP", Some(serde_json::json!({ "character": character }))),
            Self::Bro { message } => ("BRO", Some(serde_json::json!({ "message": message }))),
            Self::Cbl { channel } => ("CBL", Some(serde_json::json!({ "channel": channel }))),
            Self::Cbu { character, channel } => (
                "CBU",
                Some(serde_json::json!({ "character": character, "channel": channel })),
            ),
            Self::Ccr { channel } => ("CCR", Some(serde_json::json!({ "channel": channel }))),
            Self::Cds {
                channel,
                description,
            } => (
                "CDS",
                Some(serde_json::json!({ "channel": channel, "description": description })),
            ),
            Self::Cha => ("CHA", None),
            Self::Ciu { channel, character } => (
                "CIU",
                Some(serde_json::json!({ "channel": channel, "character": character })),
            ),
            Self::Cku { channel, character } => (
                "CKU",
                Some(serde_json::json!({ "channel": channel, "character": character })),
            ),
            Self::Coa { channel, character } => (
                "COA",
                Some(serde_json::json!({ "channel": channel, "character": character })),
            ),
            Self::Col { channel } => ("COL", Some(serde_json::json!({ "channel": channel }))),
            Self::Cor { channel, character } => (
                "COR",
                Some(serde_json::json!({ "channel": channel, "character": character })),
            ),
            Self::Crc { channel } => ("CRC", Some(serde_json::json!({ "channel": channel }))),
            Self::Cso { character, channel } => (
                "CSO",
                Some(serde_json::json!({ "character": character, "channel": channel })),
            ),
            Self::Ctu {
                channel,
                character,
                length,
            } => (
                "CTU",
                Some(serde_json::json!({ "channel": channel, "character": character, "length": length })),
            ),
            Self::Cub { channel, character } => (
                "CUB",
                Some(serde_json::json!({ "channel": channel, "character": character })),
            ),
            Self::Dop { character } => ("DOP", Some(serde_json::json!({ "character": character }))),
            Self::Fks(req) => ("FKS", Some(serde_json::to_value(req)?)),
            Self::Frl => ("FRL", None),
            Self::Idn {
                account,
                ticket,
                character,
                cname,
                cversion,
            } => (
                "IDN",
                Some(serde_json::json!({
                    "method": "ticket",
                    "account": account,
                    "ticket": ticket,
                    "character": character,
                    "cname": cname,
                    "cversion": cversion,
                })),
            ),
            Self::IgnAdd { character } => (
                "IGN",
                Some(serde_json::json!({ "action": "add", "character": character })),
            ),
            Self::IgnDelete { character } => (
                "IGN",
                Some(serde_json::json!({ "action": "delete", "character": character })),
            ),
            Self::IgnNotify { character } => (
                "IGN",
                Some(serde_json::json!({ "action": "notify", "character": character })),
            ),
            Self::IgnList => ("IGN", Some(serde_json::json!({ "action": "list" }))),
            Self::Jch { channel } => ("JCH", Some(serde_json::json!({ "channel": channel }))),
            Self::Kic { channel } => ("KIC", Some(serde_json::json!({ "channel": channel }))),
            Self::Kik { character } => ("KIK", Some(serde_json::json!({ "character": character }))),
            Self::Kin { character } => ("KIN", Some(serde_json::json!({ "character": character }))),
            Self::Lch { channel } => ("LCH", Some(serde_json::json!({ "channel": channel }))),
            Self::Lrp { channel, message } => (
                "LRP",
                Some(serde_json::json!({ "channel": channel, "message": message })),
            ),
            Self::Msg { channel, message } => (
                "MSG",
                Some(serde_json::json!({ "channel": channel, "message": message })),
            ),
            Self::Ors => ("ORS", None),
            Self::Pcr => ("PCR", None),
            Self::Pin => ("PIN", None),
            Self::Pri { recipient, message } => (
                "PRI",
                Some(serde_json::json!({ "recipient": recipient, "message": message })),
            ),
            Self::Pro { character } => ("PRO", Some(serde_json::json!({ "character": character }))),
            Self::Rld { save } => (
                "RLD",
                save.as_ref().map(|s| serde_json::json!({ "save": s })),
            ),
            Self::RllChannel { channel, dice } => (
                "RLL",
                Some(serde_json::json!({ "channel": channel, "dice": dice })),
            ),
            Self::RllPrivate { recipient, dice } => (
                "RLL",
                Some(serde_json::json!({ "recipient": recipient, "dice": dice })),
            ),
            Self::Rmo { channel, mode } => (
                "RMO",
                Some(serde_json::json!({ "channel": channel, "mode": mode.as_str() })),
            ),
            Self::Rst { channel, public } => (
                "RST",
                Some(serde_json::json!({ "channel": channel, "status": if *public { "public" } else { "private" } })),
            ),
            Self::Rwd { character } => ("RWD", Some(serde_json::json!({ "character": character }))),
            Self::Scp { add, character } => (
                "SCP",
                Some(serde_json::json!({ "action": if *add { "add" } else { "remove" }, "character": character })),
            ),
            Self::SfcReport { report, tab, logid } => {
                let mut map = serde_json::Map::new();
                map.insert("action".into(), Value::String("report".into()));
                map.insert("report".into(), Value::String(report.clone()));
                if let Some(t) = tab {
                    map.insert("tab".into(), Value::String(t.clone()));
                }
                map.insert("logid".into(), Value::Number((*logid).into()));
                ("SFC", Some(Value::Object(map)))
            }
            Self::SfcConfirm { callid } => (
                "SFC",
                Some(serde_json::json!({ "action": "confirm", "callid": callid })),
            ),
            Self::Sta { status, statusmsg } => (
                "STA",
                Some(serde_json::json!({ "status": status.as_str(), "statusmsg": statusmsg })),
            ),
            Self::Tmo {
                character,
                time,
                reason,
            } => (
                "TMO",
                Some(serde_json::json!({ "character": character, "time": time, "reason": reason })),
            ),
            Self::Tpn { character, status } => (
                "TPN",
                Some(serde_json::json!({ "character": character, "status": status })),
            ),
            Self::Unb { character } => ("UNB", Some(serde_json::json!({ "character": character }))),
            Self::Upt => ("UPT", None),
            Self::Zzz { command, arg } => (
                "ZZZ",
                Some(serde_json::json!({ "command": command, "arg": arg })),
            ),
        };

        match payload {
            Some(val) => Ok(format!("{code} {}", serde_json::to_string(&val)?)),
            None => Ok(code.to_string()),
        }
    }
}

/// Parsed Server -> Client WebSocket commands.
#[derive(Debug, Clone)]
pub enum ServerCommand {
    Adl { ops: Vec<String> },
    Aop { character: String },
    Bro { message: String, character: Option<String> },
    Cbu { operator: String, channel: String, character: String },
    Cds { channel: String, description: String },
    Cha { channels: Vec<ChaEntry> },
    Ciu { sender: String, title: String, name: String },
    Cku { operator: String, channel: String, character: String },
    Coa { character: String, channel: String },
    Col { channel: String, oplist: Vec<String> },
    Con { count: u64 },
    Cor { character: String, channel: String },
    Cso { character: String, channel: String },
    Ctu { operator: String, channel: String, length: u32, character: String },
    Dop { character: String },
    Err { number: i32, message: String },
    Fks { characters: Vec<String>, kinks: Vec<u64> },
    Fln { character: String },
    Frl { characters: Vec<String> },
    Hlo { message: String },
    Ich { users: Vec<String>, channel: String, mode: ChannelMode },
    Idn { character: String },
    Ign(IgnPayload),
    Jch { channel: String, character: String, title: String },
    Lch { channel: String, character: String },
    Lis { characters: Vec<(String, Gender, Status, String)> },
    Lrp { character: String, message: String, channel: String },
    Msg { character: String, message: String, channel: String },
    Nln { identity: String, gender: Gender, status: Status },
    Ors { channels: Vec<OrsEntry> },
    Pin,
    Pri { character: String, message: String },
    Rll(RllPayload),
    Rmo { mode: ChannelMode, channel: String },
    Rtb(RtbPayload),
    Sfc(SfcPayload),
    Sta { status: Status, character: String, statusmsg: String },
    Sys { message: String, channel: Option<String> },
    Tpn { character: String, status: TypingStatus },
    Upt {
        time: u64,
        starttime: u64,
        startstring: String,
        accepted: u64,
        channels: u64,
        users: u64,
        maxusers: u64,
    },
    Var { variable: String, value: Value },
    Zzz { message: String },
    Unknown { code: String, raw: Option<Value> },
}

#[derive(Debug, Clone)]
pub struct ChaEntry {
    pub name: String,
    pub mode: ChannelMode,
    pub characters: u32,
}

#[derive(Debug, Clone)]
pub struct OrsEntry {
    pub name: String,
    pub title: String,
    pub characters: u32,
}

#[derive(Debug, Clone)]
pub enum IgnPayload {
    Init(Vec<String>),
    List(Vec<String>),
    Add(String),
    Delete(String),
}

#[derive(Debug, Clone)]
pub enum RllPayload {
    Dice {
        channel: Option<String>,
        recipient: Option<String>,
        character: String,
        message: String,
        rolls: Vec<String>,
        results: Vec<i64>,
        endresult: i64,
    },
    Bottle {
        channel: Option<String>,
        recipient: Option<String>,
        character: String,
        target: String,
        message: String,
    },
}

#[derive(Debug, Clone)]
pub enum RtbPayload {
    Note { sender: String, subject: String, id: u64 },
    TrackAdd { name: String },
    TrackRem { name: String },
    FriendAdd { name: String },
    FriendRemove { name: String },
    FriendRequest { name: String },
    Other { rtb_type: String, raw: Value },
}

#[derive(Debug, Clone)]
pub enum SfcPayload {
    Report {
        callid: u64,
        report: String,
        timestamp: String,
        character: String,
        tab: String,
        logid: u64,
        old: bool,
    },
    Confirm {
        moderator: String,
        character: String,
        timestamp: String,
        tab: String,
        logid: u64,
    },
}

fn str_field(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn str_array(v: &Value, k: &str) -> Vec<String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| item.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

impl ServerCommand {
    /// Decode a raw F-Chat text WebSocket frame (`CMD` or `CMD {json}`).
    pub fn decode(frame: &str) -> Result<Self, ProtocolError> {
        if frame.len() < 3 {
            return Err(ProtocolError::FrameTooShort(frame.to_string()));
        }
        let code = &frame[..3];
        let data: Option<Value> = if frame.len() > 4 {
            let json_str = &frame[4..];
            Some(
                serde_json::from_str(json_str).map_err(|source| ProtocolError::JsonParse {
                    cmd: code.to_string(),
                    source,
                })?,
            )
        } else {
            None
        };

        let obj = data.as_ref().unwrap_or(&Value::Null);

        let cmd = match code {
            "PIN" => Self::Pin,
            "ADL" => Self::Adl {
                ops: str_array(obj, "ops"),
            },
            "AOP" => Self::Aop {
                character: str_field(obj, "character"),
            },
            "BRO" => Self::Bro {
                message: decode_html(&str_field(obj, "message")),
                character: obj
                    .get("character")
                    .and_then(Value::as_str)
                    .map(String::from),
            },
            "CBU" => Self::Cbu {
                operator: str_field(obj, "operator"),
                channel: str_field(obj, "channel"),
                character: str_field(obj, "character"),
            },
            "CDS" => Self::Cds {
                channel: str_field(obj, "channel"),
                description: decode_html(&str_field(obj, "description")),
            },
            "CHA" => {
                let channels = obj
                    .get("channels")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|c| ChaEntry {
                                name: str_field(c, "name"),
                                mode: ChannelMode::from_protocol_str(&str_field(c, "mode")),
                                characters: c
                                    .get("characters")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0)
                                    as u32,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Cha { channels }
            }
            "CIU" => Self::Ciu {
                sender: str_field(obj, "sender"),
                title: decode_html(&str_field(obj, "title")),
                name: str_field(obj, "name"),
            },
            "CKU" => Self::Cku {
                operator: str_field(obj, "operator"),
                channel: str_field(obj, "channel"),
                character: str_field(obj, "character"),
            },
            "COA" => Self::Coa {
                character: str_field(obj, "character"),
                channel: str_field(obj, "channel"),
            },
            "COL" => Self::Col {
                channel: str_field(obj, "channel"),
                oplist: str_array(obj, "oplist"),
            },
            "CON" => Self::Con {
                count: obj.get("count").and_then(Value::as_u64).unwrap_or(0),
            },
            "COR" => Self::Cor {
                character: str_field(obj, "character"),
                channel: str_field(obj, "channel"),
            },
            "CSO" => Self::Cso {
                character: str_field(obj, "character"),
                channel: str_field(obj, "channel"),
            },
            "CTU" => Self::Ctu {
                operator: str_field(obj, "operator"),
                channel: str_field(obj, "channel"),
                length: obj.get("length").and_then(Value::as_u64).unwrap_or(0) as u32,
                character: str_field(obj, "character"),
            },
            "DOP" => Self::Dop {
                character: str_field(obj, "character"),
            },
            "ERR" => Self::Err {
                number: obj.get("number").and_then(Value::as_i64).unwrap_or(-1) as i32,
                message: decode_html(&str_field(obj, "message")),
            },
            "FKS" => {
                let kinks = obj
                    .get("kinks")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| {
                                v.as_u64()
                                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Fks {
                    characters: str_array(obj, "characters"),
                    kinks,
                }
            }
            "FLN" => Self::Fln {
                character: str_field(obj, "character"),
            },
            "FRL" => Self::Frl {
                characters: str_array(obj, "characters"),
            },
            "HLO" => Self::Hlo {
                message: decode_html(&str_field(obj, "message")),
            },
            "ICH" => {
                let users = obj
                    .get("users")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|u| {
                                u.get("identity")
                                    .and_then(Value::as_str)
                                    .map(String::from)
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Ich {
                    users,
                    channel: str_field(obj, "channel"),
                    mode: ChannelMode::from_protocol_str(&str_field(obj, "mode")),
                }
            }
            "IDN" => Self::Idn {
                character: str_field(obj, "character"),
            },
            "IGN" => {
                let action = str_field(obj, "action");
                let payload = match action.as_str() {
                    "init" => IgnPayload::Init(str_array(obj, "characters")),
                    "list" => IgnPayload::List(str_array(obj, "characters")),
                    "add" => IgnPayload::Add(str_field(obj, "character")),
                    "delete" => IgnPayload::Delete(str_field(obj, "character")),
                    _ => IgnPayload::List(str_array(obj, "characters")),
                };
                Self::Ign(payload)
            }
            "JCH" => {
                let character = obj
                    .get("character")
                    .and_then(|c| c.get("identity").and_then(Value::as_str).or_else(|| c.as_str()))
                    .unwrap_or_default()
                    .to_string();
                Self::Jch {
                    channel: str_field(obj, "channel"),
                    character,
                    title: decode_html(&str_field(obj, "title")),
                }
            }
            "LCH" => Self::Lch {
                channel: str_field(obj, "channel"),
                character: str_field(obj, "character"),
            },
            "LIS" => {
                let characters = obj
                    .get("characters")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|entry| {
                                let tuple = entry.as_array()?;
                                if tuple.len() < 4 {
                                    return None;
                                }
                                let name = tuple[0].as_str()?.to_string();
                                let gender =
                                    Gender::from_protocol_str(tuple[1].as_str().unwrap_or("None"));
                                let status = Status::from_protocol_str(
                                    tuple[2].as_str().unwrap_or("online"),
                                );
                                let statusmsg = decode_html(tuple[3].as_str().unwrap_or(""));
                                Some((name, gender, status, statusmsg))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Lis { characters }
            }
            "LRP" => Self::Lrp {
                character: str_field(obj, "character"),
                message: decode_html(&str_field(obj, "message")),
                channel: str_field(obj, "channel"),
            },
            "MSG" => Self::Msg {
                character: str_field(obj, "character"),
                message: decode_html(&str_field(obj, "message")),
                channel: str_field(obj, "channel"),
            },
            "NLN" => Self::Nln {
                identity: str_field(obj, "identity"),
                gender: Gender::from_protocol_str(&str_field(obj, "gender")),
                status: Status::from_protocol_str(&str_field(obj, "status")),
            },
            "ORS" => {
                let channels = obj
                    .get("channels")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .map(|c| OrsEntry {
                                name: str_field(c, "name"),
                                title: decode_html(&str_field(c, "title")),
                                characters: c
                                    .get("characters")
                                    .and_then(Value::as_u64)
                                    .unwrap_or(0)
                                    as u32,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                Self::Ors { channels }
            }
            "PRI" => Self::Pri {
                character: str_field(obj, "character"),
                message: decode_html(&str_field(obj, "message")),
            },
            "RLL" => {
                let kind = str_field(obj, "type");
                let channel = obj.get("channel").and_then(Value::as_str).map(String::from);
                let recipient = obj
                    .get("recipient")
                    .and_then(Value::as_str)
                    .map(String::from);
                if kind == "bottle" {
                    Self::Rll(RllPayload::Bottle {
                        channel,
                        recipient,
                        character: str_field(obj, "character"),
                        target: str_field(obj, "target"),
                        message: decode_html(&str_field(obj, "message")),
                    })
                } else {
                    let results = obj
                        .get("results")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_i64).collect())
                        .unwrap_or_default();
                    Self::Rll(RllPayload::Dice {
                        channel,
                        recipient,
                        character: str_field(obj, "character"),
                        message: decode_html(&str_field(obj, "message")),
                        rolls: str_array(obj, "rolls"),
                        results,
                        endresult: obj.get("endresult").and_then(Value::as_i64).unwrap_or(0),
                    })
                }
            }
            "RMO" => Self::Rmo {
                mode: ChannelMode::from_protocol_str(&str_field(obj, "mode")),
                channel: str_field(obj, "channel"),
            },
            "RTB" => {
                let rtb_type = str_field(obj, "type");
                let payload = match rtb_type.as_str() {
                    "note" => RtbPayload::Note {
                        sender: str_field(obj, "sender"),
                        subject: decode_html(&str_field(obj, "subject")),
                        id: obj.get("id").and_then(Value::as_u64).unwrap_or(0),
                    },
                    "trackadd" => RtbPayload::TrackAdd {
                        name: str_field(obj, "name"),
                    },
                    "trackrem" => RtbPayload::TrackRem {
                        name: str_field(obj, "name"),
                    },
                    "friendadd" => RtbPayload::FriendAdd {
                        name: str_field(obj, "name"),
                    },
                    "friendremove" => RtbPayload::FriendRemove {
                        name: str_field(obj, "name"),
                    },
                    "friendrequest" => RtbPayload::FriendRequest {
                        name: str_field(obj, "name"),
                    },
                    _ => RtbPayload::Other {
                        rtb_type,
                        raw: obj.clone(),
                    },
                };
                Self::Rtb(payload)
            }
            "SFC" => {
                let action = str_field(obj, "action");
                if action == "confirm" {
                    Self::Sfc(SfcPayload::Confirm {
                        moderator: str_field(obj, "moderator"),
                        character: str_field(obj, "character"),
                        timestamp: str_field(obj, "timestamp"),
                        tab: decode_html(&str_field(obj, "tab")),
                        logid: obj.get("logid").and_then(Value::as_u64).unwrap_or(0),
                    })
                } else {
                    Self::Sfc(SfcPayload::Report {
                        callid: obj.get("callid").and_then(Value::as_u64).unwrap_or(0),
                        report: decode_html(&str_field(obj, "report")),
                        timestamp: str_field(obj, "timestamp"),
                        character: str_field(obj, "character"),
                        tab: decode_html(&str_field(obj, "tab")),
                        logid: obj.get("logid").and_then(Value::as_u64).unwrap_or(0),
                        old: obj.get("old").and_then(Value::as_bool).unwrap_or(false),
                    })
                }
            }
            "STA" => Self::Sta {
                status: Status::from_protocol_str(&str_field(obj, "status")),
                character: str_field(obj, "character"),
                statusmsg: decode_html(&str_field(obj, "statusmsg")),
            },
            "SYS" => Self::Sys {
                message: decode_html(&str_field(obj, "message")),
                channel: obj.get("channel").and_then(Value::as_str).map(String::from),
            },
            "TPN" => {
                let status = match str_field(obj, "status").as_str() {
                    "typing" => TypingStatus::Typing,
                    "paused" => TypingStatus::Paused,
                    _ => TypingStatus::Clear,
                };
                Self::Tpn {
                    character: str_field(obj, "character"),
                    status,
                }
            }
            "UPT" => Self::Upt {
                time: obj.get("time").and_then(Value::as_u64).unwrap_or(0),
                starttime: obj.get("starttime").and_then(Value::as_u64).unwrap_or(0),
                startstring: str_field(obj, "startstring"),
                accepted: obj.get("accepted").and_then(Value::as_u64).unwrap_or(0),
                channels: obj.get("channels").and_then(Value::as_u64).unwrap_or(0),
                users: obj.get("users").and_then(Value::as_u64).unwrap_or(0),
                maxusers: obj.get("maxusers").and_then(Value::as_u64).unwrap_or(0),
            },
            "VAR" => Self::Var {
                variable: str_field(obj, "variable"),
                value: obj.get("value").cloned().unwrap_or(Value::Null),
            },
            "ZZZ" => Self::Zzz {
                message: decode_html(&str_field(obj, "message")),
            },
            _ => Self::Unknown {
                code: code.to_string(),
                raw: data,
            },
        };

        Ok(cmd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_commands() {
        assert_eq!(ClientCommand::Pin.encode().unwrap(), "PIN");
        let msg = ClientCommand::Msg {
            channel: "Frontpage".into(),
            message: "Hello!".into(),
        }
        .encode()
        .unwrap();
        assert!(msg.starts_with("MSG {"));
        assert!(msg.contains("\"Frontpage\""));
    }

    #[test]
    fn test_decode_lis_and_msg() {
        let lis = ServerCommand::decode(
            r#"LIS {"characters":[["Alice","Female","looking","Hi &amp; bye"],["Bob","Male","online",""]]}"#,
        )
        .unwrap();
        match lis {
            ServerCommand::Lis { characters } => {
                assert_eq!(characters.len(), 2);
                assert_eq!(characters[0].0, "Alice");
                assert_eq!(characters[0].1, Gender::Female);
                assert_eq!(characters[0].2, Status::Looking);
                assert_eq!(characters[0].3, "Hi & bye");
            }
            _ => panic!("expected LIS"),
        }

        let pin = ServerCommand::decode("PIN").unwrap();
        assert!(matches!(pin, ServerCommand::Pin));
    }
}
