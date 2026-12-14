use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Gender {
    #[default]
    None,
    Male,
    Female,
    Shemale,
    Herm,
    #[serde(rename = "Male-Herm")]
    MaleHerm,
    #[serde(rename = "Cunt-boy")]
    CuntBoy,
    Transgender,
}

impl Gender {
    pub const ALL: [Gender; 8] = [
        Gender::Female,
        Gender::Male,
        Gender::Herm,
        Gender::Shemale,
        Gender::CuntBoy,
        Gender::Transgender,
        Gender::MaleHerm,
        Gender::None,
    ];

    pub fn from_protocol_str(s: &str) -> Self {
        match s {
            "Male" => Gender::Male,
            "Female" => Gender::Female,
            "Shemale" => Gender::Shemale,
            "Herm" => Gender::Herm,
            "Male-Herm" => Gender::MaleHerm,
            "Cunt-boy" => Gender::CuntBoy,
            "Transgender" => Gender::Transgender,
            _ => Gender::None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Gender::None => "None",
            Gender::Male => "Male",
            Gender::Female => "Female",
            Gender::Shemale => "Shemale",
            Gender::Herm => "Herm",
            Gender::MaleHerm => "Male-Herm",
            Gender::CuntBoy => "Cunt-boy",
            Gender::Transgender => "Transgender",
        }
    }

    /// Sort priority matching Horizon's `memberFilters.ts` gender sort order.
    pub fn sort_rank(&self) -> u8 {
        match self {
            Gender::Female => 0,
            Gender::Male => 1,
            Gender::Herm => 2,
            Gender::Shemale => 3,
            Gender::CuntBoy => 4,
            Gender::Transgender => 5,
            Gender::MaleHerm => 6,
            Gender::None => 7,
        }
    }

    /// Exact hex RGB tuple matching Horizon's `scss/_chat.scss`.
    pub fn default_rgb(&self) -> (u8, u8, u8) {
        match self {
            Gender::Male => (0x66, 0x99, 0xff),
            Gender::Female => (0xff, 0x66, 0x99),
            Gender::Herm => (0x9b, 0x30, 0xff),
            Gender::MaleHerm => (0x00, 0x7f, 0xff),
            Gender::Shemale => (0xcc, 0x66, 0xff),
            Gender::CuntBoy => (0x00, 0xcc, 0x66),
            Gender::Transgender => (0xee, 0x88, 0x22),
            Gender::None => (0x8c, 0x8c, 0xc8),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Offline,
    Online,
    Away,
    Idle,
    Looking,
    Busy,
    Dnd,
    Crown,
}

impl Status {
    pub const USER_SELECTABLE: [Status; 5] = [
        Status::Online,
        Status::Looking,
        Status::Away,
        Status::Busy,
        Status::Dnd,
    ];

    pub fn from_protocol_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "online" => Status::Online,
            "away" => Status::Away,
            "idle" => Status::Idle,
            "looking" => Status::Looking,
            "busy" => Status::Busy,
            "dnd" => Status::Dnd,
            "crown" => Status::Crown,
            _ => Status::Offline,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Status::Offline => "offline",
            Status::Online => "online",
            Status::Away => "away",
            Status::Idle => "idle",
            Status::Looking => "looking",
            Status::Busy => "busy",
            Status::Dnd => "dnd",
            Status::Crown => "crown",
        }
    }

    pub fn display_name(&self) -> &'static str {
        match self {
            Status::Offline => "Offline",
            Status::Online => "Online",
            Status::Away => "Away",
            Status::Idle => "Idle",
            Status::Looking => "Looking",
            Status::Busy => "Busy",
            Status::Dnd => "Do Not Disturb",
            Status::Crown => "Crown",
        }
    }

    /// Sort priority matching Horizon's status sort order.
    pub fn sort_rank(&self) -> u8 {
        match self {
            Status::Crown => 0,
            Status::Looking => 1,
            Status::Online => 2,
            Status::Idle => 3,
            Status::Away => 4,
            Status::Busy => 5,
            Status::Dnd => 6,
            Status::Offline => 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TypingStatus {
    #[default]
    Clear,
    Typing,
    Paused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CharacterColor {
    #[default]
    None,
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Purple,
    Blue,
    Pink,
    Black,
    Brown,
    White,
    Gray,
}

impl CharacterColor {
    /// Parse a Horizon custom name color tag value (case-insensitive).
    pub fn from_str_opt(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "red" => Some(Self::Red),
            "orange" => Some(Self::Orange),
            "yellow" => Some(Self::Yellow),
            "green" => Some(Self::Green),
            "cyan" => Some(Self::Cyan),
            "purple" => Some(Self::Purple),
            "blue" => Some(Self::Blue),
            "pink" => Some(Self::Pink),
            "black" => Some(Self::Black),
            "brown" => Some(Self::Brown),
            "white" => Some(Self::White),
            "gray" => Some(Self::Gray),
            _ => None,
        }
    }

    /// Theme-aware RGB color matching Horizon's `.{color}NameText` palette.
    pub fn rgb(self, dark: bool) -> Option<(u8, u8, u8)> {
        if dark {
            match self {
                Self::None => None,
                Self::Red => Some((0xff, 0x55, 0x55)),
                Self::Orange => Some((0xff, 0x99, 0x44)),
                Self::Yellow => Some((0xff, 0xd8, 0x4d)),
                Self::Green => Some((0x50, 0xfa, 0x7b)),
                Self::Cyan => Some((0x56, 0xe0, 0xf5)),
                Self::Purple => Some((0xbd, 0x93, 0xf9)),
                Self::Blue => Some((0x66, 0xa3, 0xff)),
                Self::Pink => Some((0xff, 0x79, 0xc6)),
                Self::Black => Some((0x7c, 0x84, 0x94)),
                Self::Brown => Some((0xc6, 0x8b, 0x59)),
                Self::White => Some((0xf8, 0xf8, 0xf2)),
                Self::Gray => Some((0xa6, 0xad, 0xc8)),
            }
        } else {
            match self {
                Self::None => None,
                Self::Red => Some((0xcc, 0x24, 0x1d)),
                Self::Orange => Some((0xc7, 0x5b, 0x00)),
                Self::Yellow => Some((0x9e, 0x74, 0x00)),
                Self::Green => Some((0x1b, 0x87, 0x3f)),
                Self::Cyan => Some((0x00, 0x7a, 0x8c)),
                Self::Purple => Some((0x7c, 0x3a, 0xed)),
                Self::Blue => Some((0x1d, 0x4e, 0xd8)),
                Self::Pink => Some((0xc8, 0x23, 0x7b)),
                Self::Black => Some((0x1f, 0x24, 0x30)),
                Self::Brown => Some((0x85, 0x4d, 0x0e)),
                Self::White => Some((0x57, 0x60, 0x6a)),
                Self::Gray => Some((0x5c, 0x64, 0x70)),
            }
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CharacterOverrides {
    pub avatar_url: Option<String>,
    pub character_color: Option<CharacterColor>,
    pub gender: Option<Gender>,
    pub status: Option<Status>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Character {
    pub name: String,
    pub gender: Gender,
    pub status: Status,
    pub status_text: String,
    pub previous_status_text: String,
    pub is_friend: bool,
    pub is_character_friend: bool,
    pub is_bookmarked: bool,
    pub is_chat_op: bool,
    pub is_ignored: bool,
    pub overrides: CharacterOverrides,
}

impl Character {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            gender: Gender::None,
            status: Status::Offline,
            status_text: String::new(),
            previous_status_text: String::new(),
            is_friend: false,
            is_character_friend: false,
            is_bookmarked: false,
            is_chat_op: false,
            is_ignored: false,
            overrides: CharacterOverrides::default(),
        }
    }

    pub fn effective_gender(&self) -> Gender {
        self.overrides.gender.unwrap_or(self.gender)
    }

    pub fn has_status_text_changed(&self) -> bool {
        self.status_text != self.previous_status_text
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMode {
    Chat,
    Ads,
    #[default]
    Both,
}

impl ChannelMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChannelMode::Chat => "chat",
            ChannelMode::Ads => "ads",
            ChannelMode::Both => "both",
        }
    }

    pub fn from_protocol_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "chat" => ChannelMode::Chat,
            "ads" => ChannelMode::Ads,
            _ => ChannelMode::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub enum ChannelRank {
    #[default]
    Member = 0,
    Op = 1,
    Owner = 2,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelMember {
    pub name: String,
    pub rank: ChannelRank,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub description: String,
    pub mode: ChannelMode,
    pub owner: String,
    pub op_list: Vec<String>,
    pub members: HashMap<String, ChannelMember>,
}

impl Channel {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            mode: ChannelMode::Both,
            owner: String::new(),
            op_list: Vec::new(),
            members: HashMap::new(),
        }
    }

    pub fn is_private(&self) -> bool {
        self.id.starts_with("adh-")
    }

    pub fn member_rank(&self, name: &str) -> ChannelRank {
        if !self.owner.is_empty() && self.owner.eq_ignore_ascii_case(name) {
            ChannelRank::Owner
        } else if self.op_list.iter().any(|op| op.eq_ignore_ascii_case(name)) {
            ChannelRank::Op
        } else {
            ChannelRank::Member
        }
    }

    /// Sort members matching Horizon's exact 5-tier priority:
    /// 1. Global ChatOp
    /// 2. Channel Rank (Owner > Op > Member)
    /// 3. Friend
    /// 4. Bookmark
    /// 5. Alphabetical (case-insensitive)
    pub fn sorted_member_names(&self, characters: &HashMap<String, Character>) -> Vec<String> {
        let mut list: Vec<&ChannelMember> = self.members.values().collect();
        list.sort_by(|a, b| {
            let ca = characters.get(&a.name.to_lowercase());
            let cb = characters.get(&b.name.to_lowercase());
            let a_chatop = ca.map(|c| c.is_chat_op).unwrap_or(false);
            let b_chatop = cb.map(|c| c.is_chat_op).unwrap_or(false);
            b_chatop
                .cmp(&a_chatop)
                .then_with(|| b.rank.cmp(&a.rank))
                .then_with(|| {
                    let af = ca.map(|c| c.is_friend).unwrap_or(false);
                    let bf = cb.map(|c| c.is_friend).unwrap_or(false);
                    bf.cmp(&af)
                })
                .then_with(|| {
                    let ab = ca.map(|c| c.is_bookmarked).unwrap_or(false);
                    let bb = cb.map(|c| c.is_bookmarked).unwrap_or(false);
                    bb.cmp(&ab)
                })
                .then_with(|| {
                    a.name
                        .to_lowercase()
                        .cmp(&b.name.to_lowercase())
                        .then_with(|| Ordering::Equal)
                })
        });
        list.into_iter().map(|m| m.name.clone()).collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PublicChannelInfo {
    pub name: String,
    pub mode: ChannelMode,
    pub characters: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenRoomInfo {
    pub id: String,
    pub title: String,
    pub characters: u32,
}

/// Global permission flags from server `VAR permissions`.
pub const PERM_ADMIN: u32 = 1;
pub const PERM_CHAT_OP: u32 = 2;
pub const PERM_CHANNEL_MOD: u32 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerVars {
    pub chat_max: usize,
    pub priv_max: usize,
    pub lfrp_max: usize,
    pub cds_max: usize,
    pub lfrp_flood: f64,
    pub msg_flood: f64,
    pub sta_flood: f64,
    pub permissions: u32,
    pub icon_blacklist: Vec<String>,
}

impl Default for ServerVars {
    fn default() -> Self {
        Self {
            chat_max: 4096,
            priv_max: 50000,
            lfrp_max: 50000,
            cds_max: 50000,
            lfrp_flood: 600.0,
            msg_flood: 0.5,
            sta_flood: 5.0,
            permissions: 0,
            icon_blacklist: Vec::new(),
        }
    }
}

impl ServerVars {
    pub fn apply_var(&mut self, variable: &str, value: &serde_json::Value) {
        match variable {
            "chat_max" => {
                if let Some(n) = value.as_u64() {
                    self.chat_max = n as usize;
                }
            }
            "priv_max" => {
                if let Some(n) = value.as_u64() {
                    self.priv_max = n as usize;
                }
            }
            "lfrp_max" => {
                if let Some(n) = value.as_u64() {
                    self.lfrp_max = n as usize;
                }
            }
            "cds_max" => {
                if let Some(n) = value.as_u64() {
                    self.cds_max = n as usize;
                }
            }
            "lfrp_flood" => {
                if let Some(n) = value.as_f64() {
                    self.lfrp_flood = n;
                }
            }
            "msg_flood" => {
                if let Some(n) = value.as_f64() {
                    self.msg_flood = n;
                }
            }
            "sta_flood" => {
                if let Some(n) = value.as_f64() {
                    self.sta_flood = n;
                }
            }
            "permissions" => {
                if let Some(n) = value.as_u64() {
                    self.permissions = n as u32;
                }
            }
            "icon_blacklist" => {
                if let Some(arr) = value.as_array() {
                    self.icon_blacklist = arr
                        .iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_lowercase()))
                        .collect();
                }
            }
            _ => {}
        }
    }

    pub fn is_admin(&self) -> bool {
        (self.permissions & PERM_ADMIN) != 0
    }

    pub fn is_chat_op(&self) -> bool {
        (self.permissions & (PERM_ADMIN | PERM_CHAT_OP)) != 0
    }

    pub fn is_channel_mod(&self) -> bool {
        (self.permissions & (PERM_ADMIN | PERM_CHAT_OP | PERM_CHANNEL_MOD)) != 0
    }
}
