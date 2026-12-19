use crate::{
    decode_html, API_BASE_URL, CLIENT_VERSION, EICON_BASE_URL, EICON_DELTA_URL, JSON_BASE_URL,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::{Mutex, Semaphore};

const TICKET_LIFETIME: Duration = Duration::from_secs(25 * 60);

#[derive(Debug, Error)]
pub enum ApiError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),
    #[error("JSON parse error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("F-List API error: {0}")]
    Server(String),
    #[error("No ticket available")]
    NoTicket,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SimpleCharacter {
    pub id: u64,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct FriendEntry {
    pub id: u64,
    pub source: SimpleCharacter,
    pub target: SimpleCharacter,
    pub created_at: Option<i64>,
}

#[derive(Debug, Clone, Default)]
pub struct CharacterFriendsData {
    pub existing: Vec<FriendEntry>,
    pub pending: Vec<FriendEntry>,
    pub incoming: Vec<FriendEntry>,
}

fn parse_u64_flex(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

fn parse_i64_flex(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.parse().ok(),
        _ => None,
    }
}

fn parse_simple_char(v: Option<&Value>) -> SimpleCharacter {
    SimpleCharacter {
        id: parse_u64_flex(v.and_then(|o| o.get("id"))),
        name: v
            .and_then(|o| o.get("name"))
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
    }
}

fn parse_friend_entries(arr: Option<&Value>) -> Vec<FriendEntry> {
    arr.and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .map(|item| FriendEntry {
                    id: parse_u64_flex(item.get("id")),
                    source: parse_simple_char(item.get("source")),
                    target: parse_simple_char(item.get("target")),
                    created_at: parse_i64_flex(item.get("createdAt"))
                        .or_else(|| parse_i64_flex(item.get("created_at"))),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_character_friends_json(val: &Value) -> CharacterFriendsData {
    CharacterFriendsData {
        existing: parse_friend_entries(val.get("existing")),
        pending: parse_friend_entries(val.get("pending")),
        incoming: parse_friend_entries(val.get("incoming")),
    }
}

#[derive(Debug, Clone)]
pub struct TicketResult {
    pub ticket: String,
    pub characters: HashMap<String, u64>,
    pub default_character: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedTicket {
    result: TicketResult,
    expires_at: Instant,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendPair {
    pub source: String,
    pub dest: String,
    #[serde(default)]
    pub last_online: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProfileInlineImage {
    pub hash: String,
    pub extension: String,
    pub nsfw: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CharacterProfile {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub custom_title: String,
    pub views: u64,
    pub created_at: i64,
    pub updated_at: i64,
    pub last_online_at: Option<i64>,
    pub timezone: Option<i32>,
    pub is_self: bool,
    pub badges: Vec<String>,
    pub character_list: Vec<String>,
    pub infotags: HashMap<String, String>,
    pub kinks: HashMap<String, String>,
    pub custom_kinks: Vec<CustomKink>,
    pub images: Vec<CharacterImage>,
    pub inlines: HashMap<String, ProfileInlineImage>,
    pub memo: Option<String>,
    pub memo_id: Option<u64>,
    #[serde(default)]
    pub guestbook_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GuestbookPost {
    pub id: u64,
    pub character: SimpleCharacter,
    pub approved: bool,
    pub private: bool,
    pub posted_at: Option<i64>,
    pub message: String,
    pub reply: Option<String>,
    pub replied_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GuestbookPage {
    pub page: u32,
    pub next_page: bool,
    pub posts: Vec<GuestbookPost>,
}

/// Parse an F-List `character-guestbook.php` JSON response into a `GuestbookPage`.
pub fn parse_guestbook_json(val: &Value, page: u32) -> GuestbookPage {
    let next_page = val
        .get("nextPage")
        .or_else(|| val.get("next_page"))
        .and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0)))
        .unwrap_or(false);

    let posts = val
        .get("posts")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|item| {
                    let reply = item
                        .get("reply")
                        .and_then(Value::as_str)
                        .map(decode_html)
                        .filter(|s| !s.trim().is_empty());
                    GuestbookPost {
                        id: parse_u64_flex(item.get("id")),
                        character: parse_simple_char(item.get("character")),
                        approved: item
                            .get("approved")
                            .and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0)))
                            .unwrap_or(true),
                        private: item
                            .get("private")
                            .and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0)))
                            .unwrap_or(false),
                        posted_at: parse_i64_flex(item.get("postedAt"))
                            .or_else(|| parse_i64_flex(item.get("posted_at"))),
                        message: decode_html(
                            item.get("message")
                                .and_then(Value::as_str)
                                .unwrap_or_default(),
                        ),
                        reply,
                        replied_at: parse_i64_flex(item.get("repliedAt"))
                            .or_else(|| parse_i64_flex(item.get("replied_at"))),
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    GuestbookPage {
        page,
        next_page,
        posts,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomKink {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub choice: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CharacterImage {
    pub id: u64,
    pub extension: String,
    pub description: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MappingList {
    pub kinks: Vec<MappingKink>,
    pub kink_groups: HashMap<u64, String>,
    pub infotags: HashMap<u64, MappingInfotag>,
    pub infotag_groups: HashMap<u64, String>,
    pub listitems: HashMap<u64, MappingListItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingKink {
    pub id: u64,
    pub name: String,
    pub description: String,
    pub group_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingInfotag {
    pub id: u64,
    pub name: String,
    pub kind: String,
    pub list: Option<String>,
    pub group_id: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MappingListItem {
    pub id: u64,
    pub name: String,
    pub value: String,
}

/// Shared F-List HTTP API client with Horizon-compatible ticket caching and 2-way concurrency cap.
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    cache: Arc<Mutex<HashMap<String, CachedTicket>>>,
    semaphore: Arc<Semaphore>,
}

impl Default for ApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ApiClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent(format!("F-Chat-RS/{CLIENT_VERSION}"))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("failed to build reqwest client");
        Self {
            http,
            cache: Arc::new(Mutex::new(HashMap::new())),
            semaphore: Arc::new(Semaphore::new(2)),
        }
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    fn cache_key(account: &str, password: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(password.as_bytes());
        let hash = hex::encode(hasher.finalize());
        format!("{}:{}", account.to_lowercase(), hash)
    }

    /// Fetch or reuse a cached F-List API ticket (`POST /json/getApiTicket.php`).
    pub async fn get_ticket(
        &self,
        account: &str,
        password: &str,
        invalidate_ticket: Option<&str>,
    ) -> Result<TicketResult, ApiError> {
        let key = Self::cache_key(account, password);
        {
            let mut guard = self.cache.lock().await;
            if let Some(cached) = guard.get(&key) {
                let invalidated = invalidate_ticket
                    .map(|bad| bad == cached.result.ticket)
                    .unwrap_or(false);
                if !invalidated && Instant::now() < cached.expires_at {
                    return Ok(cached.result.clone());
                }
            }
            if invalidate_ticket.is_some() {
                guard.remove(&key);
            }
        }

        let _permit = self.semaphore.acquire().await.expect("semaphore closed");
        let url = format!("{JSON_BASE_URL}getApiTicket.php");
        let params = [
            ("account", account),
            ("password", password),
            ("no_friends", "true"),
            ("no_bookmarks", "true"),
            ("new_character_list", "true"),
        ];
        let resp: Value = self
            .http
            .post(url)
            .query(&[("__fchat", format!("desktop/{CLIENT_VERSION}"))])
            .form(&params)
            .send()
            .await?
            .json()
            .await?;

        if let Some(err) = resp.get("error").and_then(Value::as_str) {
            if !err.is_empty() {
                return Err(ApiError::Server(err.to_string()));
            }
        }

        let ticket = resp
            .get("ticket")
            .and_then(Value::as_str)
            .ok_or(ApiError::NoTicket)?
            .to_string();

        let mut characters = HashMap::new();
        if let Some(map) = resp.get("characters").and_then(Value::as_object) {
            for (name, id_val) in map {
                let id = id_val
                    .as_u64()
                    .or_else(|| id_val.as_str().and_then(|s| s.parse().ok()))
                    .unwrap_or(0);
                characters.insert(name.clone(), id);
            }
        } else if let Some(arr) = resp.get("characters").and_then(Value::as_array) {
            for item in arr {
                if let Some(name) = item.as_str() {
                    characters.insert(name.to_string(), 0);
                }
            }
        }

        let default_character = match resp.get("default_character") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Number(n)) => {
                let target_id = n.as_u64().unwrap_or(0);
                characters
                    .iter()
                    .find(|(_, &id)| id == target_id)
                    .map(|(name, _)| name.clone())
            }
            _ => None,
        };

        let result = TicketResult {
            ticket,
            characters,
            default_character,
        };

        let mut guard = self.cache.lock().await;
        guard.insert(
            key,
            CachedTicket {
                result: result.clone(),
                expires_at: Instant::now() + TICKET_LIFETIME,
            },
        );

        Ok(result)
    }

    /// Execute an authenticated `POST /json/api/{endpoint}` with automatic ticket refresh on expiry.
    pub async fn query_api(
        &self,
        account: &str,
        password: &str,
        endpoint: &str,
        extra_params: &[(&str, String)],
    ) -> Result<Value, ApiError> {
        let mut ticket = self.get_ticket(account, password, None).await?.ticket;
        for attempt in 0..2 {
            let resp = self
                .post_api_raw(account, &ticket, endpoint, extra_params)
                .await?;
            if let Some(err) = resp.get("error").and_then(Value::as_str) {
                if !err.is_empty() {
                    let expired = err == "Invalid ticket."
                        || err.contains("login ticket has expired")
                        || err.contains("no ticket requested");
                    if expired && attempt == 0 {
                        ticket = self
                            .get_ticket(account, password, Some(&ticket))
                            .await?
                            .ticket;
                        continue;
                    }
                    return Err(ApiError::Server(err.to_string()));
                }
            }
            return Ok(resp);
        }
        Err(ApiError::NoTicket)
    }

    async fn post_api_raw(
        &self,
        account: &str,
        ticket: &str,
        endpoint: &str,
        extra_params: &[(&str, String)],
    ) -> Result<Value, ApiError> {
        let _permit = self.semaphore.acquire().await.expect("semaphore closed");
        let url = format!("{API_BASE_URL}{endpoint}");
        let mut form: Vec<(&str, String)> = Vec::with_capacity(extra_params.len() + 2);
        form.push(("account", account.to_string()));
        form.push(("ticket", ticket.to_string()));
        for (k, v) in extra_params {
            form.push((*k, v.clone()));
        }
        let resp: Value = self
            .http
            .post(url)
            .query(&[("__fchat", format!("desktop/{CLIENT_VERSION}"))])
            .form(&form)
            .send()
            .await?
            .json()
            .await?;
        Ok(resp)
    }

    pub async fn get_bookmarks(
        &self,
        account: &str,
        password: &str,
    ) -> Result<Vec<String>, ApiError> {
        let val = self
            .query_api(account, password, "bookmark-list.php", &[])
            .await?;
        Ok(val
            .get("characters")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default())
    }

    pub async fn set_bookmark(
        &self,
        account: &str,
        password: &str,
        character: &str,
        add: bool,
    ) -> Result<(), ApiError> {
        let endpoint = if add {
            "bookmark-add.php"
        } else {
            "bookmark-remove.php"
        };
        self.query_api(account, password, endpoint, &[("name", character.to_string())])
            .await?;
        Ok(())
    }

    pub async fn get_friends(
        &self,
        account: &str,
        password: &str,
    ) -> Result<Vec<FriendPair>, ApiError> {
        let val = self
            .query_api(account, password, "friend-list.php", &[])
            .await?;
        let friends = val
            .get("friends")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|item| {
                        Some(FriendPair {
                            source: item.get("source")?.as_str()?.to_string(),
                            dest: item.get("dest")?.as_str()?.to_string(),
                            last_online: item
                                .get("last_online")
                                .and_then(Value::as_i64)
                                .unwrap_or(0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(friends)
    }

    pub async fn get_character_profile(
        &self,
        account: &str,
        password: &str,
        name: &str,
    ) -> Result<CharacterProfile, ApiError> {
        let val = self
            .query_api(
                account,
                password,
                "character-data.php",
                &[("name", name.to_string())],
            )
            .await?;

        let mut infotags = HashMap::new();
        if let Some(obj) = val.get("infotags").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    infotags.insert(k.clone(), decode_html(s));
                } else if let Some(n) = v.as_i64() {
                    infotags.insert(k.clone(), n.to_string());
                }
            }
        }

        let mut kinks = HashMap::new();
        if let Some(obj) = val.get("kinks").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(s) = v.as_str() {
                    kinks.insert(k.clone(), s.to_string());
                }
            }
        }

        let mut custom_kinks = Vec::new();
        if let Some(obj) = val.get("custom_kinks").and_then(Value::as_object) {
            for (k, v) in obj {
                let id = k.parse::<u64>().unwrap_or(0);
                let name = decode_html(v.get("name").and_then(Value::as_str).unwrap_or_default());
                let description = decode_html(
                    v.get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default(),
                );
                let choice = v
                    .get("choice")
                    .and_then(Value::as_str)
                    .unwrap_or("yes")
                    .to_string();
                custom_kinks.push(CustomKink {
                    id,
                    name,
                    description,
                    choice,
                });
            }
        }

        let images = val
            .get("images")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|img| {
                        let id = img
                            .get("image_id")
                            .or_else(|| img.get("id"))
                            .and_then(|v| {
                                v.as_u64()
                                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                            })?;
                        Some(CharacterImage {
                            id,
                            extension: img
                                .get("extension")
                                .and_then(Value::as_str)
                                .unwrap_or("png")
                                .to_string(),
                            description: decode_html(
                                img.get("description")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default(),
                            ),
                            width: img
                                .get("width")
                                .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                                .unwrap_or(0) as u32,
                            height: img
                                .get("height")
                                .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                                .unwrap_or(0) as u32,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut inlines = HashMap::new();
        if let Some(obj) = val.get("inlines").and_then(Value::as_object) {
            for (k, v) in obj {
                if let Some(hash) = v.get("hash").and_then(Value::as_str) {
                    let extension = v
                        .get("extension")
                        .and_then(Value::as_str)
                        .unwrap_or("png")
                        .to_string();
                    let nsfw = v.get("nsfw").and_then(Value::as_bool).unwrap_or(false);
                    inlines.insert(
                        k.clone(),
                        ProfileInlineImage {
                            hash: hash.to_string(),
                            extension,
                            nsfw,
                        },
                    );
                }
            }
        }

        let (memo_id, memo) = match val.get("memo") {
            Some(m) if m.is_object() => (
                m.get("id").and_then(Value::as_u64),
                m.get("memo").and_then(Value::as_str).map(decode_html),
            ),
            _ => (None, None),
        };

        let badges = val
            .get("badges")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();

        let mut character_list: Vec<String> = val
            .get("character_list")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|entry| {
                        entry
                            .get("name")
                            .and_then(Value::as_str)
                            .map(decode_html)
                    })
                    .collect()
            })
            .unwrap_or_default();
        character_list.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));

        let last_online_at = val
            .get("last_online_at")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .filter(|&t| t > 0);
        let timezone = val
            .get("timezone")
            .and_then(|v| v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
            .map(|z| z as i32);

        let guestbook_enabled = val
            .get("settings")
            .and_then(|s| s.get("guestbook"))
            .and_then(|v| v.as_bool().or_else(|| v.as_i64().map(|n| n != 0)))
            .unwrap_or(false);

        Ok(CharacterProfile {
            id: val
                .get("id")
                .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                .unwrap_or(0),
            name: val
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(name)
                .to_string(),
            description: decode_html(
                val.get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
            custom_title: decode_html(
                val.get("custom_title")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ),
            views: val.get("views").and_then(Value::as_u64).unwrap_or(0),
            created_at: val.get("created_at").and_then(Value::as_i64).unwrap_or(0),
            updated_at: val.get("updated_at").and_then(Value::as_i64).unwrap_or(0),
            last_online_at,
            timezone,
            is_self: val.get("is_self").and_then(Value::as_bool).unwrap_or(false),
            badges,
            character_list,
            infotags,
            kinks,
            custom_kinks,
            images,
            inlines,
            memo,
            memo_id,
            guestbook_enabled,
        })
    }

    /// Fetch a paginated page (0-indexed, 10 posts/page) of a character's guestbook via `character-guestbook.php`.
    pub async fn get_character_guestbook(
        &self,
        account: &str,
        password: &str,
        character_id: u64,
        page: u32,
    ) -> Result<GuestbookPage, ApiError> {
        let val = self
            .query_api(
                account,
                password,
                "character-guestbook.php",
                &[
                    ("id", character_id.to_string()),
                    ("page", page.to_string()),
                ],
            )
            .await?;
        Ok(parse_guestbook_json(&val, page))
    }

    pub async fn get_memo(
        &self,
        account: &str,
        password: &str,
        target: &str,
    ) -> Result<(u64, String), ApiError> {
        let val = self
            .query_api(
                account,
                password,
                "character-memo-get2.php",
                &[("target", target.to_string())],
            )
            .await?;
        let id = val.get("id").and_then(Value::as_u64).unwrap_or(0);
        let note = val
            .get("note")
            .and_then(Value::as_str)
            .map(decode_html)
            .unwrap_or_default();
        Ok((id, note))
    }

    pub async fn save_memo(
        &self,
        account: &str,
        password: &str,
        target_id: u64,
        note: &str,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "character-memo-save.php",
            &[
                ("target", target_id.to_string()),
                ("note", note.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    /// Fetch all friendships, pending outgoing requests, and incoming requests between
    /// the user's account characters and `target_id` (`character-friend-list.php`),
    /// along with the account's full character list `(name, id)`.
    pub async fn get_character_friends(
        &self,
        account: &str,
        password: &str,
        target_id: u64,
    ) -> Result<(CharacterFriendsData, Vec<(String, u64)>), ApiError> {
        let ticket = self.get_ticket(account, password, None).await?;
        let mut our_chars: Vec<(String, u64)> = ticket.characters.into_iter().collect();
        our_chars.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
        let val = self
            .query_api(
                account,
                password,
                "character-friend-list.php",
                &[("id", target_id.to_string())],
            )
            .await?;
        Ok((parse_character_friends_json(&val), our_chars))
    }

    /// Send a friend request from `source_id` (one of the user's characters) to `target_id`
    /// using F-List's `request-send2.php` endpoint.
    pub async fn send_friend_request_by_id(
        &self,
        account: &str,
        password: &str,
        source_id: u64,
        target_id: u64,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "request-send2.php",
            &[
                ("source_id", source_id.to_string()),
                ("target_id", target_id.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    /// Remove an existing friendship between `source_id` and `target_id` (`friend-remove.php`).
    pub async fn remove_friend_by_id(
        &self,
        account: &str,
        password: &str,
        source_id: u64,
        target_id: u64,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "friend-remove.php",
            &[
                ("source_id", source_id.to_string()),
                ("dest_id", target_id.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    /// Cancel an outgoing pending friend request (`request-cancel.php`).
    pub async fn cancel_friend_request(
        &self,
        account: &str,
        password: &str,
        request_id: u64,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "request-cancel.php",
            &[("request_id", request_id.to_string())],
        )
        .await?;
        Ok(())
    }

    /// Accept an incoming friend request (`request-accept.php`).
    pub async fn accept_friend_request(
        &self,
        account: &str,
        password: &str,
        request_id: u64,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "request-accept.php",
            &[("request_id", request_id.to_string())],
        )
        .await?;
        Ok(())
    }

    /// Ignore/deny an incoming friend request (`request-deny.php`).
    pub async fn deny_friend_request(
        &self,
        account: &str,
        password: &str,
        request_id: u64,
    ) -> Result<(), ApiError> {
        self.query_api(
            account,
            password,
            "request-deny.php",
            &[("request_id", request_id.to_string())],
        )
        .await?;
        Ok(())
    }

    /// Send a friend request from `source_character` (owned by `account`) to `target_id`
    /// using F-List's `request-send2.php` endpoint (matching Horizon's `profile_api.ts`).
    pub async fn send_friend_request(
        &self,
        account: &str,
        password: &str,
        source_character: &str,
        target_id: u64,
    ) -> Result<(), ApiError> {
        let ticket = self.get_ticket(account, password, None).await?;
        let source_id = ticket
            .characters
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(source_character))
            .map(|(_, id)| *id)
            .ok_or_else(|| {
                ApiError::Server(format!(
                    "Could not find character ID for '{source_character}'"
                ))
            })?;
        self.query_api(
            account,
            password,
            "request-send2.php",
            &[
                ("source_id", source_id.to_string()),
                ("target_id", target_id.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    /// Remove an existing friendship between `source_character` and `target_id`
    /// using F-List's `friend-remove.php` endpoint (matching Horizon's `profile_api.ts`).
    pub async fn remove_friend(
        &self,
        account: &str,
        password: &str,
        source_character: &str,
        target_id: u64,
    ) -> Result<(), ApiError> {
        let ticket = self.get_ticket(account, password, None).await?;
        let source_id = ticket
            .characters
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(source_character))
            .map(|(_, id)| *id)
            .ok_or_else(|| {
                ApiError::Server(format!(
                    "Could not find character ID for '{source_character}'"
                ))
            })?;
        self.query_api(
            account,
            password,
            "friend-remove.php",
            &[
                ("source_id", source_id.to_string()),
                ("dest_id", target_id.to_string()),
            ],
        )
        .await?;
        Ok(())
    }

    pub async fn submit_report(
        &self,
        account: &str,
        password: &str,
        character: &str,
        report_text: &str,
        log_json: &str,
        channel: &str,
        report_user: Option<&str>,
    ) -> Result<Option<u64>, ApiError> {
        let mut params = vec![
            ("character", character.to_string()),
            ("reportText", report_text.to_string()),
            ("log", log_json.to_string()),
            ("channel", channel.to_string()),
            ("text", "true".to_string()),
        ];
        if let Some(u) = report_user {
            params.push(("reportUser", u.to_string()));
        }
        let val = self
            .query_api(account, password, "report-submit.php", &params)
            .await?;
        Ok(val.get("log_id").and_then(Value::as_u64))
    }

    /// Fetch unauthenticated F-List kink/infotag/search mappings (`GET /json/api/mapping-list.php`).
    pub async fn get_mapping_list(&self) -> Result<MappingList, ApiError> {
        let url = format!("{API_BASE_URL}mapping-list.php");
        let val: Value = self.http.get(url).send().await?.json().await?;
        let mut out = MappingList::default();

        if let Some(arr) = val.get("kinks").and_then(Value::as_array) {
            for item in arr {
                let id = item
                    .get("id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                    .unwrap_or(0);
                let group_id = item
                    .get("group_id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                    .unwrap_or(0);
                out.kinks.push(MappingKink {
                    id,
                    name: decode_html(item.get("name").and_then(Value::as_str).unwrap_or_default()),
                    description: decode_html(
                        item.get("description")
                            .and_then(Value::as_str)
                            .unwrap_or_default(),
                    ),
                    group_id,
                });
            }
        }

        if let Some(arr) = val.get("kink_groups").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item
                    .get("id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                {
                    let name =
                        decode_html(item.get("name").and_then(Value::as_str).unwrap_or_default());
                    out.kink_groups.insert(id, name);
                }
            }
        }

        if let Some(arr) = val.get("infotags").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item
                    .get("id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                {
                    let group_id = item
                        .get("group_id")
                        .and_then(|v| {
                            v.as_u64()
                                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                        })
                        .unwrap_or(0);
                    out.infotags.insert(
                        id,
                        MappingInfotag {
                            id,
                            name: decode_html(
                                item.get("name").and_then(Value::as_str).unwrap_or_default(),
                            ),
                            kind: item
                                .get("type")
                                .and_then(Value::as_str)
                                .unwrap_or("text")
                                .to_string(),
                            list: item
                                .get("list")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(String::from),
                            group_id,
                        },
                    );
                }
            }
        }

        if let Some(arr) = val.get("infotag_groups").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item
                    .get("id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                {
                    let name =
                        decode_html(item.get("name").and_then(Value::as_str).unwrap_or_default());
                    out.infotag_groups.insert(id, name);
                }
            }
        }

        if let Some(arr) = val.get("listitems").and_then(Value::as_array) {
            for item in arr {
                if let Some(id) = item
                    .get("id")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
                {
                    out.listitems.insert(
                        id,
                        MappingListItem {
                            id,
                            name: item
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string(),
                            value: decode_html(
                                item.get("value").and_then(Value::as_str).unwrap_or_default(),
                            ),
                        },
                    );
                }
            }
        }

        Ok(out)
    }

    /// Fetch the full eicon name database and its `# As Of:` timestamp from xariah.net.
    pub async fn fetch_eicon_index(&self) -> Result<EIconIndexData, ApiError> {
        let text = self
            .http
            .get(EICON_BASE_URL)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        Ok(parse_eicon_base(&text))
    }

    /// Fetch incremental eicon additions/removals since `since_ts` (Unix seconds).
    pub async fn fetch_eicon_delta(&self, since_ts: i64) -> Result<EIconDeltaData, ApiError> {
        let url = format!("{EICON_DELTA_URL}{since_ts}");
        let text = self
            .http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .text()
            .await?;
        Ok(parse_eicon_delta(&text))
    }

    /// Synchronize the local eicon index using an incremental delta when possible,
    /// falling back to a full download when empty, missing a timestamp, or >2000 delta entries.
    pub async fn sync_eicon_index(
        &self,
        mut existing: Vec<String>,
        since_ts: i64,
    ) -> Result<EIconIndexData, ApiError> {
        if existing.is_empty() || since_ts <= 0 {
            return self.fetch_eicon_index().await;
        }
        match self.fetch_eicon_delta(since_ts).await {
            Ok(delta) if delta.as_of > 0 && delta.added.len() + delta.removed.len() <= 2000 => {
                apply_eicon_delta(&mut existing, &delta);
                Ok(EIconIndexData {
                    as_of: delta.as_of,
                    names: existing,
                })
            }
            Ok(_) => self.fetch_eicon_index().await,
            Err(e) => {
                // If the server returned an HTTP status error for an old timestamp, retry full download.
                if matches!(&e, ApiError::Http(he) if he.status().is_some()) {
                    self.fetch_eicon_index().await
                } else {
                    Err(e)
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EIconIndexData {
    pub as_of: i64,
    pub names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EIconDeltaData {
    pub as_of: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

fn parse_as_of_timestamp(text: &str) -> i64 {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# As Of:") {
            if let Ok(ts) = rest.trim().parse::<i64>() {
                return ts;
            }
        }
    }
    0
}

pub fn parse_eicon_base(text: &str) -> EIconIndexData {
    let as_of = parse_as_of_timestamp(text);
    let mut seen = std::collections::HashSet::new();
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(raw_name) = trimmed.split('\t').next() {
            let name = raw_name.trim().to_lowercase();
            if !name.is_empty() && seen.insert(name.clone()) {
                names.push(name);
            }
        }
    }
    EIconIndexData { as_of, names }
}

pub fn parse_eicon_delta(text: &str) -> EIconDeltaData {
    let as_of = parse_as_of_timestamp(text);
    let mut added = Vec::new();
    let mut removed = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split('\t');
        let action = parts.next().unwrap_or("").trim();
        let name = parts.next().unwrap_or("").trim().to_lowercase();
        if name.is_empty() {
            continue;
        }
        match action {
            "+" => added.push(name),
            "-" => removed.push(name),
            _ => {}
        }
    }
    EIconDeltaData {
        as_of,
        added,
        removed,
    }
}

pub fn apply_eicon_delta(existing: &mut Vec<String>, delta: &EIconDeltaData) {
    if !delta.removed.is_empty() {
        let rm_set: std::collections::HashSet<&str> =
            delta.removed.iter().map(|s| s.as_str()).collect();
        existing.retain(|n| !rm_set.contains(n.as_str()));
    }
    if !delta.added.is_empty() {
        let mut present: std::collections::HashSet<String> = existing.iter().cloned().collect();
        for name in &delta.added {
            if present.insert(name.clone()) {
                existing.push(name.clone());
            }
        }
    }
}

#[cfg(test)]
mod eicon_tests {
    use super::*;

    #[test]
    fn test_parse_eicon_base_and_delta() {
        let base_doc = "\
# As Of: 1700000000
# comment
AlphaIcon\t12345
Beta_Icon\t67890
alphaicon\t99999
";
        let mut idx = parse_eicon_base(base_doc);
        assert_eq!(idx.as_of, 1700000000);
        assert_eq!(idx.names, vec!["alphaicon", "beta_icon"]);

        let delta_doc = "\
# As Of: 1700003600
-\tBeta_Icon\t67890
+\tGammaIcon\t77777
+\tAlphaIcon\t88888
";
        let delta = parse_eicon_delta(delta_doc);
        assert_eq!(delta.as_of, 1700003600);
        assert_eq!(delta.removed, vec!["beta_icon"]);
        assert_eq!(delta.added, vec!["gammaicon", "alphaicon"]);

        apply_eicon_delta(&mut idx.names, &delta);
        assert_eq!(idx.names, vec!["alphaicon", "gammaicon"]);
    }

    #[test]
    fn test_parse_guestbook_json() {
        let raw: Value = serde_json::from_str(
            r#"{
                "nextPage": true,
                "posts": [
                    {
                        "id": 901,
                        "character": { "id": 42, "name": "Alice" },
                        "approved": true,
                        "private": false,
                        "postedAt": 1700000100,
                        "message": "Great [b]RP[/b] &amp; fun!",
                        "reply": "Thanks!",
                        "repliedAt": 1700000500
                    },
                    {
                        "id": 902,
                        "character": { "id": 99, "name": "Bob" },
                        "approved": false,
                        "private": true,
                        "postedAt": 1700000200,
                        "message": "Secret note",
                        "reply": null,
                        "repliedAt": null
                    }
                ]
            }"#,
        )
        .unwrap();
        let gb = parse_guestbook_json(&raw, 0);
        assert_eq!(gb.page, 0);
        assert!(gb.next_page);
        assert_eq!(gb.posts.len(), 2);
        assert_eq!(gb.posts[0].id, 901);
        assert_eq!(gb.posts[0].character.name, "Alice");
        assert_eq!(gb.posts[0].message, "Great [b]RP[/b] & fun!");
        assert_eq!(gb.posts[0].reply.as_deref(), Some("Thanks!"));
        assert_eq!(gb.posts[0].replied_at, Some(1700000500));
        assert!(!gb.posts[1].approved);
        assert!(gb.posts[1].private);
        assert!(gb.posts[1].reply.is_none());
    }
}
