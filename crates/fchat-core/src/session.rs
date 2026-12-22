use crate::commands::{
    indented_command_name, is_action_text, is_slash_command, is_warn_text, parse_slash_command,
    CommandContext, ParsedCommandAction,
};
use crate::conversation::{
    channel_conv_key, matches_highlight_words, ChatMessage, Conversation, ConversationKind,
    SfcMeta, UnreadState, CONSOLE_KEY,
};
use crate::{GlobalAdCoordinator, NotificationEvent, SharedServerState, SoundId};
use fchat_bbcode::{format_eicon_message, strip_bbcode_for_notification};
use fchat_protocol::{
    ApiClient, Channel, ChannelMember, ChannelMode, ChannelRank, Character, ClientCommand,
    FriendPair, IgnPayload, OpenRoomInfo, PublicChannelInfo, RllPayload, RtbPayload,
    ServerCommand, ServerVars, SfcPayload, Status, TypingStatus, CLIENT_NAME, CLIENT_VERSION,
    DIE_ERRORS, FATAL_ERRORS,
};
use fchat_storage::{
    CharacterSettings, GeneralSettings, LogMessageType, LogRecord, LogStore, SettingsStore,
    TriState,
};
use futures_util::{SinkExt, StreamExt};
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;
use tracing::{debug, info, warn};

const PIN_WATCHDOG_SECS: u64 = 90;
const POST_THROTTLE_MS: u64 = 1250;
const TYPING_PAUSE_SECS: u64 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
    Reconnecting { attempt: u32, wait_secs: u64 },
    FatalError(String),
}

#[derive(Debug)]
pub enum WsEvent {
    StatusChanged(ConnectionStatus),
    ServerCmd(ServerCommand),
    FriendsLoaded(Vec<FriendPair>),
    BookmarksLoaded(Vec<String>),
    TransportError(String),
}

#[derive(Debug, Clone)]
pub struct UserAdEntry {
    /// Channels `(channel_id, channel_name)` where this exact ad text was seen (newest first).
    pub channels: Vec<(String, String)>,
    pub time: chrono::DateTime<chrono::Utc>,
    pub text: String,
}

#[derive(Debug)]
enum WsControl {
    Send(ClientCommand),
    Disconnect,
}

pub struct ChatSession {
    pub account: String,
    pub password: String,
    pub own_character: String,
    pub host: String,
    pub status: ConnectionStatus,
    pub reconnect_at: Option<Instant>,
    pub last_connection_error: Option<String>,
    pub vars: ServerVars,
    pub online_count: u64,
    /// Cross-tab shared online character table and bounded `user_ads` cache.
    pub shared: SharedServerState,
    pub channels: HashMap<String, Channel>,
    pub official_channels: Vec<PublicChannelInfo>,
    pub open_rooms: Vec<OpenRoomInfo>,
    pub ignore_list: Vec<String>,
    pub op_list: Vec<String>,
    pub friend_list: Vec<String>,
    pub character_friend_list: Vec<String>,
    /// Lowercase mirror of `character_friend_list` for O(1) per-character friend checks.
    pub character_friends_set: HashSet<String>,
    /// Cached mapping from `friend_name.to_lowercase()` -> sorted list of your own characters
    /// that are friends with that person (populated from `WsEvent::FriendsLoaded` & friend modal).
    pub friend_sources: HashMap<String, Vec<String>>,
    pub bookmark_list: Vec<String>,
    pub console: Conversation,
    pub private_convs: Vec<Conversation>,
    pub channel_convs: Vec<Conversation>,
    pub selected_key: String,
    pub nav_history: Vec<String>,
    pub nav_index: usize,
    pub char_settings: CharacterSettings,
    pub search_results: Vec<String>,
    pub search_in_progress: bool,
    pub search_error: Option<String>,
    pub pending_notifications: Vec<NotificationEvent>,
    pub pending_clipboard: Option<String>,
    pub unread_notes_count: usize,
    pub unread_notifications_count: usize,
    pub own_status: Status,
    pub own_status_msg: String,
    pub pre_idle_status: Option<Status>,

    next_msg_id: u64,
    last_post_at: Option<Instant>,
    join_queue: VecDeque<String>,
    last_join_sent: Option<Instant>,
    was_connected: bool,
    joined_before_disconnect: Vec<String>,
    ws_tx: Option<mpsc::UnboundedSender<WsControl>>,
    ws_rx: Option<mpsc::UnboundedReceiver<WsEvent>>,
    log_store: LogStore,
    settings_store: SettingsStore,
    ad_coordinator: GlobalAdCoordinator,
}

impl ChatSession {
    pub fn new(
        account: String,
        password: String,
        own_character: String,
        host: String,
        log_store: LogStore,
        settings_store: SettingsStore,
        ad_coordinator: GlobalAdCoordinator,
        shared: SharedServerState,
    ) -> Self {
        let char_settings = settings_store.load_character(&own_character);
        let mut session = Self {
            account,
            password,
            own_character: own_character.clone(),
            host,
            status: ConnectionStatus::Disconnected,
            reconnect_at: None,
            last_connection_error: None,
            vars: ServerVars::default(),
            online_count: 0,
            shared,
            channels: HashMap::new(),
            official_channels: Vec::new(),
            open_rooms: Vec::new(),
            ignore_list: Vec::new(),
            op_list: Vec::new(),
            friend_list: Vec::new(),
            character_friend_list: Vec::new(),
            character_friends_set: HashSet::new(),
            friend_sources: HashMap::new(),
            bookmark_list: Vec::new(),
            console: Conversation::console(),
            private_convs: Vec::new(),
            channel_convs: Vec::new(),
            selected_key: CONSOLE_KEY.to_string(),
            nav_history: vec![CONSOLE_KEY.to_string()],
            nav_index: 0,
            char_settings,
            search_results: Vec::new(),
            search_in_progress: false,
            search_error: None,
            pending_notifications: Vec::new(),
            pending_clipboard: None,
            unread_notes_count: 0,
            unread_notifications_count: 0,
            own_status: Status::Online,
            own_status_msg: String::new(),
            pre_idle_status: None,
            next_msg_id: 1,
            last_post_at: None,
            join_queue: VecDeque::new(),
            last_join_sent: None,
            was_connected: false,
            joined_before_disconnect: Vec::new(),
            ws_tx: None,
            ws_rx: None,
            log_store,
            settings_store,
            ad_coordinator,
        };
        // Pre-populate pinned PM conversations
        let pinned_pms = session.char_settings.pinned_private.clone();
        for partner in pinned_pms {
            session.ensure_private_conversation(&partner);
        }
        session
    }

    fn alloc_msg_id(&mut self) -> u64 {
        let id = self.next_msg_id;
        self.next_msg_id += 1;
        id
    }

    pub fn save_char_settings(&self) {
        self.settings_store
            .save_character(&self.own_character, &self.char_settings);
    }

    /// Seconds remaining until the next automatic reconnect attempt (0 if not waiting).
    pub fn reconnect_remaining_secs(&self) -> u64 {
        let Some(at) = self.reconnect_at else {
            return 0;
        };
        let rem = at.saturating_duration_since(Instant::now());
        if rem.is_zero() {
            0
        } else {
            rem.as_secs() + u64::from(rem.subsec_nanos() > 0)
        }
    }

    /// Connect this character tab to F-Chat using the shared `ApiClient` & Tokio runtime.
    pub fn connect(&mut self, rt: &tokio::runtime::Handle, api: ApiClient) {
        self.disconnect();
        let (ctrl_tx, ctrl_rx) = mpsc::unbounded_channel();
        let (evt_tx, evt_rx) = mpsc::unbounded_channel();
        self.ws_tx = Some(ctrl_tx);
        self.ws_rx = Some(evt_rx);
        self.status = ConnectionStatus::Connecting;
        self.reconnect_at = None;
        self.last_connection_error = None;

        let account = self.account.clone();
        let password = self.password.clone();
        let character = self.own_character.clone();
        let host = self.host.clone();

        // Fetch friends & bookmarks via HTTP API concurrently with WS handshake
        let api_fb = api.clone();
        let acc_fb = account.clone();
        let pw_fb = password.clone();
        let evt_fb = evt_tx.clone();
        rt.spawn(async move {
            if let Ok(friends) = api_fb.get_friends(&acc_fb, &pw_fb).await {
                let _ = evt_fb.send(WsEvent::FriendsLoaded(friends));
            }
            if let Ok(bookmarks) = api_fb.get_bookmarks(&acc_fb, &pw_fb).await {
                let _ = evt_fb.send(WsEvent::BookmarksLoaded(bookmarks));
            }
        });

        rt.spawn(run_ws_loop(
            api, account, password, character, host, ctrl_rx, evt_tx,
        ));
    }

    pub fn disconnect(&mut self) {
        if let Some(tx) = self.ws_tx.take() {
            let _ = tx.send(WsControl::Disconnect);
        }
        self.ws_rx = None;
        self.status = ConnectionStatus::Disconnected;
        self.shared.mark_tab_disconnected(&self.own_character);
    }

    pub fn send_protocol(&self, cmd: ClientCommand) {
        if let Some(tx) = &self.ws_tx {
            let _ = tx.send(WsControl::Send(cmd));
        }
    }

    pub fn total_unread_mentions(&self) -> usize {
        let mut total = self.console.unread_count;
        for c in &self.private_convs {
            total += c.unread_count;
        }
        for c in &self.channel_convs {
            total += c.unread_count;
        }
        total
    }

    pub fn has_any_unread(&self) -> bool {
        self.console.unread != UnreadState::None
            || self.private_convs.iter().any(|c| c.unread != UnreadState::None)
            || self.channel_convs.iter().any(|c| c.unread != UnreadState::None)
    }

    /// Record an RP ad posted by `character` in `channel_id` (shared across all tabs).
    pub fn record_user_ad(
        &mut self,
        character: &str,
        channel_id: &str,
        channel_name: &str,
        time: chrono::DateTime<chrono::Utc>,
        text: &str,
    ) {
        self.shared
            .record_user_ad(character, channel_id, channel_name, time, text);
    }

    /// Return all recent RP ads seen from `character` across all tabs (newest first).
    pub fn ads_by_character(&self, character: &str) -> Vec<UserAdEntry> {
        self.shared.ads_by_character(character)
    }

    /// Return the count of cached RP ads for `character` without cloning.
    pub fn ad_count_by_character(&self, character: &str) -> usize {
        self.shared.ad_count_by_character(character)
    }

    /// Return joined channels that `character` is also currently in: `(channel_id, channel_name, member_count)`.
    pub fn shared_channels_with(&self, character: &str) -> Vec<(String, String, usize)> {
        let mut out: Vec<(String, String, usize)> = self
            .channel_convs
            .iter()
            .filter_map(|conv| {
                let cid = conv.channel_id.as_deref()?;
                let ch = self.channels.get(&cid.to_lowercase())?;
                let present = ch.members.contains_key(character)
                    || ch.members.keys().any(|k| k.eq_ignore_ascii_case(character));
                if present {
                    Some((cid.to_string(), conv.name.clone(), ch.members.len()))
                } else {
                    None
                }
            })
            .collect();
        out.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
        out
    }

    pub fn characters_read(&self) -> std::sync::RwLockReadGuard<'_, HashMap<String, Character>> {
        self.shared.characters_read()
    }

    pub fn characters_write(&self) -> std::sync::RwLockWriteGuard<'_, HashMap<String, Character>> {
        self.shared.characters_write()
    }

    pub fn with_character<R>(&self, name: &str, f: impl FnOnce(&Character) -> R) -> Option<R> {
        self.shared.with_character(name, f)
    }

    pub fn get_character_cloned(&self, name: &str) -> Option<Character> {
        self.shared.get_character_cloned(name)
    }

    pub fn with_character_mut<R>(&self, name: &str, f: impl FnOnce(&mut Character) -> R) -> R {
        self.shared.with_character_mut(name, f)
    }

    pub fn is_character_friend(&self, name: &str) -> bool {
        self.character_friends_set.contains(&name.to_lowercase())
    }

    pub fn set_character_friend(&mut self, name: &str, is_friend: bool) {
        let low = name.to_lowercase();
        if is_friend {
            if self.character_friends_set.insert(low) {
                self.character_friend_list.push(name.to_string());
            }
        } else if self.character_friends_set.remove(&low) {
            self.character_friend_list
                .retain(|n| !n.eq_ignore_ascii_case(name));
        }
    }

    pub fn select_conversation(&mut self, key: &str) {
        if self.selected_key == key {
            if let Some(c) = self.conversation_mut(key) {
                c.mark_read();
            }
            return;
        }
        if let Some(prev) = self.conversation_mut(&self.selected_key.clone()) {
            prev.mark_read();
        }
        self.selected_key = key.to_string();
        if let Some(next) = self.conversation_mut(key) {
            next.mark_read();
        }
        // Push to navigation history (cap at 50)
        if self.nav_index + 1 < self.nav_history.len() {
            self.nav_history.truncate(self.nav_index + 1);
        }
        self.nav_history.push(key.to_string());
        if self.nav_history.len() > 50 {
            self.nav_history.remove(0);
        }
        self.nav_index = self.nav_history.len().saturating_sub(1);
    }

    pub fn navigate_back(&mut self) {
        if self.nav_index > 0 {
            self.nav_index -= 1;
            let key = self.nav_history[self.nav_index].clone();
            if self.conversation(&key).is_some() {
                if let Some(prev) = self.conversation_mut(&self.selected_key.clone()) {
                    prev.mark_read();
                }
                self.selected_key = key.clone();
                if let Some(c) = self.conversation_mut(&key) {
                    c.mark_read();
                }
            }
        }
    }

    pub fn navigate_forward(&mut self) {
        if self.nav_index + 1 < self.nav_history.len() {
            self.nav_index += 1;
            let key = self.nav_history[self.nav_index].clone();
            if self.conversation(&key).is_some() {
                if let Some(prev) = self.conversation_mut(&self.selected_key.clone()) {
                    prev.mark_read();
                }
                self.selected_key = key.clone();
                if let Some(c) = self.conversation_mut(&key) {
                    c.mark_read();
                }
            }
        }
    }

    pub fn conversation(&self, key: &str) -> Option<&Conversation> {
        if key == CONSOLE_KEY {
            return Some(&self.console);
        }
        if let Some(c) = self.private_convs.iter().find(|c| c.key == key) {
            return Some(c);
        }
        self.channel_convs.iter().find(|c| c.key == key)
    }

    pub fn conversation_mut(&mut self, key: &str) -> Option<&mut Conversation> {
        if key == CONSOLE_KEY {
            return Some(&mut self.console);
        }
        if let Some(c) = self.private_convs.iter_mut().find(|c| c.key == key) {
            return Some(c);
        }
        self.channel_convs.iter_mut().find(|c| c.key == key)
    }

    pub fn active_conversation(&self) -> &Conversation {
        self.conversation(&self.selected_key)
            .unwrap_or(&self.console)
    }

    pub fn active_conversation_mut(&mut self) -> &mut Conversation {
        let key = self.selected_key.clone();
        if self.conversation(&key).is_none() {
            self.selected_key = CONSOLE_KEY.to_string();
            return &mut self.console;
        }
        self.conversation_mut(&key).unwrap()
    }

    pub fn ensure_private_conversation(&mut self, partner: &str) -> String {
        let key = partner.to_lowercase();
        if !self.private_convs.iter().any(|c| c.key == key) {
            let mut conv = Conversation::private(partner);
            // Load last 100 messages from Horizon-compatible binary log
            if let Ok(backlog) = self.log_store.get_backlog(&self.own_character, &key, 100) {
                for rec in backlog {
                    let id = self.alloc_msg_id();
                    let is_own = rec.sender.eq_ignore_ascii_case(&self.own_character);
                    let mut m = ChatMessage::new(id, rec.msg_type, rec.sender, rec.text, is_own);
                    m.time = rec.time;
                    conv.push_message(m);
                }
            }
            self.private_convs.push(conv);
            self.apply_private_order();
            // Update recent PMs (cap 50)
            self.char_settings
                .recent_private
                .retain(|n| !n.eq_ignore_ascii_case(partner));
            self.char_settings
                .recent_private
                .insert(0, partner.to_string());
            self.char_settings.recent_private.truncate(50);
            self.save_char_settings();
        }
        key
    }

    /// Reorder a private conversation relative to another (`insert_after` = below target) and persist.
    pub fn reorder_private_conversation(
        &mut self,
        from_key: &str,
        to_key: &str,
        insert_after: bool,
    ) {
        if !move_item_relative(&mut self.private_convs, |c| c.key == from_key, |c| c.key == to_key, insert_after) {
            return;
        }
        let current_ids: Vec<String> = self
            .private_convs
            .iter()
            .map(|c| c.key.to_lowercase())
            .collect();
        self.char_settings.private_order =
            merge_saved_order(&current_ids, &self.char_settings.private_order, 200);
        // Keep pinned_private aligned with the user's preferred order
        let order = &self.char_settings.private_order;
        self.char_settings.pinned_private.sort_by_key(|p| {
            let low = p.to_lowercase();
            order.iter().position(|o| o == &low).unwrap_or(usize::MAX)
        });
        self.save_char_settings();
    }

    /// Reorder a channel conversation relative to another (`insert_after` = below target) and persist.
    pub fn reorder_channel_conversation(
        &mut self,
        from_key: &str,
        to_key: &str,
        insert_after: bool,
    ) {
        if !move_item_relative(&mut self.channel_convs, |c| c.key == from_key, |c| c.key == to_key, insert_after) {
            return;
        }
        let current_ids: Vec<String> = self
            .channel_convs
            .iter()
            .filter_map(|c| c.channel_id.as_deref())
            .map(|id| id.to_lowercase())
            .collect();
        self.char_settings.channel_order =
            merge_saved_order(&current_ids, &self.char_settings.channel_order, 200);
        let order = &self.char_settings.channel_order;
        self.char_settings.pinned_channels.sort_by_key(|cid| {
            let low = cid.to_lowercase();
            order.iter().position(|o| o == &low).unwrap_or(usize::MAX)
        });
        for grp in &mut self.char_settings.channel_groups {
            grp.channels.sort_by_key(|cid| {
                let low = cid.to_lowercase();
                order.iter().position(|o| o == &low).unwrap_or(usize::MAX)
            });
        }
        self.save_char_settings();
    }

    /// Stably sort `private_convs` according to the user's persisted `private_order`.
    pub fn apply_private_order(&mut self) {
        if self.char_settings.private_order.is_empty() {
            return;
        }
        let order = &self.char_settings.private_order;
        self.private_convs.sort_by_key(|c| {
            let low = c.key.to_lowercase();
            order.iter().position(|o| o == &low).unwrap_or(usize::MAX)
        });
    }

    /// Stably sort `channel_convs` according to the user's persisted `channel_order`.
    pub fn apply_channel_order(&mut self) {
        if self.char_settings.channel_order.is_empty() {
            return;
        }
        let order = &self.char_settings.channel_order;
        self.channel_convs.sort_by_key(|c| {
            let low = c
                .channel_id
                .as_deref()
                .unwrap_or(&c.key)
                .to_lowercase();
            order.iter().position(|o| o == &low).unwrap_or(usize::MAX)
        });
    }

    pub fn close_conversation(&mut self, key: &str) {
        if key == CONSOLE_KEY {
            return;
        }
        if let Some(pos) = self.private_convs.iter().position(|c| c.key == key) {
            let conv = self.private_convs.remove(pos);
            if let Some(partner) = conv.partner {
                if conv.own_typing_status != TypingStatus::Clear {
                    self.send_protocol(ClientCommand::Tpn {
                        character: partner.clone(),
                        status: TypingStatus::Clear,
                    });
                }
                self.char_settings
                    .recent_private
                    .retain(|n| !n.eq_ignore_ascii_case(&partner));
                self.char_settings.recent_private.insert(0, partner);
                self.char_settings.recent_private.truncate(50);
                self.save_char_settings();
            }
        } else if let Some(pos) = self.channel_convs.iter().position(|c| c.key == key) {
            let conv = self.channel_convs.remove(pos);
            if let Some(chan_id) = conv.channel_id {
                self.channels.remove(&chan_id.to_lowercase());
                self.char_settings
                    .recent_channels
                    .retain(|(id, _)| !id.eq_ignore_ascii_case(&chan_id));
                self.char_settings
                    .recent_channels
                    .insert(0, (chan_id.clone(), conv.name));
                self.char_settings.recent_channels.truncate(50);
                self.save_char_settings();
                self.send_protocol(ClientCommand::Lch { channel: chan_id });
            }
        }
        if self.selected_key == key {
            self.selected_key = CONSOLE_KEY.to_string();
        }
    }

    pub fn mark_all_read(&mut self) {
        self.console.mark_read();
        for c in &mut self.private_convs {
            c.mark_read();
        }
        for c in &mut self.channel_convs {
            c.mark_read();
        }
    }

    /// Update local typing indicator when the user types in a PM conversation.
    pub fn notify_pm_input_changed(&mut self, conv_key: &str) {
        let mut to_send: Option<(String, TypingStatus)> = None;
        if let Some(conv) = self.private_convs.iter_mut().find(|c| c.key == conv_key) {
            let has_text = !conv.entered_chat.is_empty();
            if has_text {
                if conv.own_typing_status != TypingStatus::Typing {
                    conv.own_typing_status = TypingStatus::Typing;
                    if let Some(p) = &conv.partner {
                        to_send = Some((p.clone(), TypingStatus::Typing));
                    }
                }
                conv.own_typing_updated_at = Some(Instant::now());
            } else if conv.own_typing_status != TypingStatus::Clear {
                conv.own_typing_status = TypingStatus::Clear;
                conv.own_typing_updated_at = None;
                if let Some(p) = &conv.partner {
                    to_send = Some((p.clone(), TypingStatus::Clear));
                }
            }
        }
        if let Some((character, status)) = to_send {
            self.send_protocol(ClientCommand::Tpn { character, status });
        }
    }

    /// Poll incoming WebSocket events, tick timers (typing pause, queued channel joins, automated ads).
    pub fn tick(&mut self, general: &GeneralSettings, window_focused: bool) -> bool {
        let mut changed = false;

        // If the window & tab are focused, clear any unread highlight on the currently viewed conversation
        if window_focused && self.active_conversation().unread != UnreadState::None {
            self.active_conversation_mut().mark_read();
            changed = true;
        }

        // 1. Drain incoming WebSocket events
        let mut events = Vec::new();
        if let Some(rx) = &mut self.ws_rx {
            while let Ok(evt) = rx.try_recv() {
                events.push(evt);
            }
        }
        for evt in events {
            changed = true;
            self.handle_ws_event(evt, general, window_focused);
        }

        // 2. Staggered channel auto-join queue (100ms spacing like Horizon)
        if self.status == ConnectionStatus::Connected && !self.join_queue.is_empty() {
            let ready = self
                .last_join_sent
                .map(|t| t.elapsed() >= Duration::from_millis(100))
                .unwrap_or(true);
            if ready {
                if let Some(chan) = self.join_queue.pop_front() {
                    self.send_protocol(ClientCommand::Jch { channel: chan });
                    self.last_join_sent = Some(Instant::now());
                    changed = true;
                }
            }
        }

        // 3. PM typing 5-second pause timer
        let mut pause_sends = Vec::new();
        for conv in &mut self.private_convs {
            if conv.own_typing_status == TypingStatus::Typing {
                if let Some(t) = conv.own_typing_updated_at {
                    if t.elapsed() >= Duration::from_secs(TYPING_PAUSE_SECS) {
                        conv.own_typing_status = TypingStatus::Paused;
                        if let Some(p) = &conv.partner {
                            pause_sends.push(p.clone());
                        }
                    }
                }
            }
        }
        for character in pause_sends {
            self.send_protocol(ClientCommand::Tpn {
                character,
                status: TypingStatus::Paused,
            });
            changed = true;
        }

        // 4. Automated channel ad posting campaigns
        if self.status == ConnectionStatus::Connected {
            let mut due_idx = None;
            for (idx, conv) in self.channel_convs.iter_mut().enumerate() {
                if conv.ad_runner.check_expired() {
                    changed = true;
                }
                if conv.ad_runner.is_due() {
                    due_idx = Some(idx);
                    break;
                }
            }
            if let Some(idx) = due_idx {
                let post_ready = self
                    .last_post_at
                    .map(|t| t.elapsed() >= Duration::from_millis(5000))
                    .unwrap_or(true);
                if post_ready && self.ad_coordinator.try_claim_slot() {
                    let lfrp_flood = self.vars.lfrp_flood.max(600.0) as u64;
                    let (chan_id, ad_text, desc) = {
                        let conv = &self.channel_convs[idx];
                        let cid = conv.channel_id.clone().unwrap_or_default();
                        let ad = conv.ad_runner.current_ad().unwrap_or("").to_string();
                        let d = self
                            .channels
                            .get(&cid.to_lowercase())
                            .map(|c| c.description.clone())
                            .unwrap_or_default();
                        (cid, ad, d)
                    };
                    if !chan_id.is_empty() && !ad_text.is_empty() {
                        self.send_protocol(ClientCommand::Lrp {
                            channel: chan_id.clone(),
                            message: ad_text.clone(),
                        });
                        self.last_post_at = Some(Instant::now());
                        let msg_id = self.alloc_msg_id();
                        let msg = ChatMessage::new(
                            msg_id,
                            LogMessageType::Ad,
                            self.own_character.clone(),
                            ad_text,
                            true,
                        );
                        let conv = &mut self.channel_convs[idx];
                        conv.ad_runner.record_sent(&desc, lfrp_flood);
                        conv.push_message(msg.clone());
                        let key = conv.key.clone();
                        let name = conv.name.clone();
                        self.maybe_log(&key, &name, ConversationKind::Channel, &msg, general);
                        changed = true;
                    }
                }
            }
        }

        changed
    }

    /// Send the current input text from the specified conversation (handles slash commands, `/me`, `/warn`, ads, throttling).
    pub fn send_input(&mut self, conv_key: &str, general: &GeneralSettings) {
        let (kind, channel_id, partner, is_sending_ads, raw_text, prev_indented_warn) = {
            let Some(conv) = self.conversation(conv_key) else {
                return;
            };
            (
                conv.kind,
                conv.channel_id.clone(),
                conv.partner.clone(),
                conv.is_sending_ads,
                conv.entered_text().to_string(),
                conv.indented_warning_text.clone(),
            )
        };

        if raw_text.trim().is_empty() {
            return;
        }

        // Check Horizon's indented command guard (e.g. ` /me hi`)
        if let Some(cmd_name) = indented_command_name(&raw_text) {
            if prev_indented_warn.as_deref() != Some(raw_text.as_str()) {
                if let Some(conv) = self.conversation_mut(conv_key) {
                    conv.indented_warning_text = Some(raw_text.clone());
                    conv.info_text = Some(format!(
                        "Warning: Leading spaces before '{cmd_name}'. Press Enter again to send literally, or remove the spaces."
                    ));
                }
                return;
            }
        }
        if let Some(conv) = self.conversation_mut(conv_key) {
            conv.indented_warning_text = None;
            conv.error_text = None;
            conv.info_text = None;
        }

        // Slash command dispatch
        if is_slash_command(&raw_text) {
            let ctx = match kind {
                ConversationKind::Console => CommandContext::Console,
                ConversationKind::Channel => CommandContext::Channel,
                ConversationKind::Private => CommandContext::Private,
            };
            let action =
                parse_slash_command(&raw_text, ctx, channel_id.as_deref(), partner.as_deref());
            match action {
                ParsedCommandAction::SendProtocol(cmd) => {
                    if let ClientCommand::Sta { status, statusmsg } = &cmd {
                        self.own_status = *status;
                        self.own_status_msg = statusmsg.clone();
                    }
                    self.send_protocol(cmd);
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.last_sent = raw_text;
                        conv.entered_text_mut().clear();
                    }
                }
                ParsedCommandAction::OpenPrivate(target) => {
                    let key = self.ensure_private_conversation(&target);
                    self.select_conversation(&key);
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.entered_text_mut().clear();
                    }
                }
                ParsedCommandAction::CloseCurrent => {
                    self.close_conversation(conv_key);
                }
                ParsedCommandAction::ClearCurrent => {
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.clear();
                        conv.entered_text_mut().clear();
                    }
                }
                ParsedCommandAction::ShowIgnoreList => {
                    let text = if self.ignore_list.is_empty() {
                        "Your ignore list is empty.".to_string()
                    } else {
                        format!("Ignored characters: {}", self.ignore_list.join(", "))
                    };
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.info_text = Some(text);
                        conv.entered_text_mut().clear();
                    }
                }
                ParsedCommandAction::ShowChannelCode => {
                    if let Some(cid) = channel_id {
                        let title = self
                            .conversation(conv_key)
                            .map(|c| c.name.clone())
                            .unwrap_or_else(|| cid.clone());
                        let code = format!("[session={title}]{cid}[/session]");
                        self.pending_clipboard = Some(code.clone());
                        if let Some(conv) = self.conversation_mut(conv_key) {
                            conv.info_text = Some(format!("Copied channel code: {code}"));
                            conv.entered_text_mut().clear();
                        }
                    }
                }
                ParsedCommandAction::Info(msg) => {
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.info_text = Some(msg);
                        conv.entered_text_mut().clear();
                    }
                }
                ParsedCommandAction::Error(err) => {
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv.error_text = Some(err);
                    }
                }
            }
            return;
        }

        // Regular chat / ad sending
        if kind == ConversationKind::Console {
            self.console.error_text =
                Some("You cannot send chat messages in the Console tab. Use a /command.".into());
            return;
        }

        if self.status != ConnectionStatus::Connected {
            if let Some(conv) = self.conversation_mut(conv_key) {
                conv.error_text = Some("Not connected to F-Chat.".into());
            }
            return;
        }

        // Post throttle (1250ms)
        if let Some(last) = self.last_post_at {
            if last.elapsed() < Duration::from_millis(POST_THROTTLE_MS) {
                if let Some(conv) = self.conversation_mut(conv_key) {
                    conv.error_text = Some("Please wait a moment before sending another message.".into());
                }
                return;
            }
        }

        let formatted = format_eicon_message(&raw_text);
        let max_bytes = match kind {
            ConversationKind::Channel if is_sending_ads => self.vars.lfrp_max,
            ConversationKind::Channel => self.vars.chat_max,
            ConversationKind::Private => self.vars.priv_max,
            ConversationKind::Console => 0,
        };
        if formatted.len() > max_bytes {
            if let Some(conv) = self.conversation_mut(conv_key) {
                conv.error_text = Some(format!(
                    "Message exceeds server limit ({} / {} bytes).",
                    formatted.len(),
                    max_bytes
                ));
            }
            return;
        }

        match kind {
            ConversationKind::Private => {
                let Some(recipient) = partner else { return };
                let char_check = self.with_character(&recipient, |ch| (ch.status, ch.is_ignored));
                if let Some((st, is_ignored)) = char_check {
                    if st == Status::Offline {
                        if let Some(conv) = self.conversation_mut(conv_key) {
                            conv.error_text = Some(format!("{recipient} is offline."));
                        }
                        return;
                    }
                    if is_ignored {
                        if let Some(conv) = self.conversation_mut(conv_key) {
                            conv.error_text = Some(format!("You are ignoring {recipient}."));
                        }
                        return;
                    }
                }

                self.send_protocol(ClientCommand::Pri {
                    recipient: recipient.clone(),
                    message: formatted.clone(),
                });
                self.last_post_at = Some(Instant::now());

                let (msg_type, display_text) = classify_outgoing_text(&formatted, false);
                let msg_id = self.alloc_msg_id();
                let msg = ChatMessage::new(msg_id, msg_type, self.own_character.clone(), display_text, true);
                let mut conv_name = recipient.clone();
                if let Some(conv) = self.conversation_mut(conv_key) {
                    conv_name = conv.name.clone();
                    conv.last_sent = raw_text;
                    conv.entered_text_mut().clear();
                    conv.own_typing_status = TypingStatus::Clear;
                    conv.own_typing_updated_at = None;
                    conv.push_message(msg.clone());
                }
                self.maybe_log(conv_key, &conv_name, ConversationKind::Private, &msg, general);
            }
            ConversationKind::Channel => {
                let Some(cid) = channel_id else { return };
                if is_sending_ads {
                    // Enforce manual ad cooldown & block while auto-ads active
                    let (active, rem) = self
                        .conversation(conv_key)
                        .map(|c| (c.ad_runner.active, c.ad_runner.remaining_manual_cooldown_secs()))
                        .unwrap_or((false, 0));
                    if active {
                        if let Some(conv) = self.conversation_mut(conv_key) {
                            conv.error_text =
                                Some("Stop auto-posting ads before manually posting an ad.".into());
                        }
                        return;
                    }
                    if rem > 0 {
                        if let Some(conv) = self.conversation_mut(conv_key) {
                            conv.error_text = Some(format!(
                                "Please wait {rem}s before posting another ad in this channel."
                            ));
                        }
                        return;
                    }

                    self.send_protocol(ClientCommand::Lrp {
                        channel: cid.clone(),
                        message: formatted.clone(),
                    });
                    self.last_post_at = Some(Instant::now());
                    let lfrp_flood = self.vars.lfrp_flood.max(600.0) as u64;
                    let msg_id = self.alloc_msg_id();
                    let msg = ChatMessage::new(
                        msg_id,
                        LogMessageType::Ad,
                        self.own_character.clone(),
                        formatted,
                        true,
                    );
                    let mut conv_name = cid.clone();
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv_name = conv.name.clone();
                        conv.last_sent = raw_text;
                        conv.entered_text_mut().clear();
                        conv.ad_runner.manual_cooldown_until =
                            Some(Instant::now() + Duration::from_secs(lfrp_flood));
                        conv.push_message(msg.clone());
                    }
                    self.maybe_log(conv_key, &conv_name, ConversationKind::Channel, &msg, general);
                } else {
                    self.send_protocol(ClientCommand::Msg {
                        channel: cid.clone(),
                        message: formatted.clone(),
                    });
                    self.last_post_at = Some(Instant::now());
                    let can_warn = self.is_op_in_channel(&cid, &self.own_character);
                    let (msg_type, display_text) = classify_outgoing_text(&formatted, can_warn);
                    let msg_id = self.alloc_msg_id();
                    let msg = ChatMessage::new(
                        msg_id,
                        msg_type,
                        self.own_character.clone(),
                        display_text,
                        true,
                    );
                    let mut conv_name = cid.clone();
                    if let Some(conv) = self.conversation_mut(conv_key) {
                        conv_name = conv.name.clone();
                        conv.last_sent = raw_text;
                        conv.entered_text_mut().clear();
                        conv.push_message(msg.clone());
                    }
                    self.maybe_log(conv_key, &conv_name, ConversationKind::Channel, &msg, general);
                }
            }
            ConversationKind::Console => {}
        }
    }

    pub fn is_op_in_channel(&self, channel_id: &str, character: &str) -> bool {
        if self
            .with_character(character, |c| c.is_chat_op)
            .unwrap_or(false)
        {
            return true;
        }
        self.channels
            .get(&channel_id.to_lowercase())
            .map(|ch| ch.member_rank(character) > ChannelRank::Member)
            .unwrap_or(false)
    }

    /// Launch an ad campaign from Ad Center / Ad Launcher across target channels.
    pub fn launch_ad_campaign(
        &mut self,
        selected_tags: &[String],
        target_channel_ids: &[String],
        random_order: bool,
        timeout_mins: u64,
        interval_mins: u64,
    ) {
        let tag_set: HashSet<String> = selected_tags.iter().map(|t| t.to_lowercase()).collect();
        let matching_ads: Vec<String> = self
            .char_settings
            .ads
            .iter()
            .filter(|a| !a.disabled && !a.content.trim().is_empty())
            .filter(|a| {
                tag_set.is_empty()
                    || a.tags
                        .iter()
                        .any(|t| tag_set.contains(&t.to_lowercase()))
            })
            .map(|a| a.content.clone())
            .collect();

        let lfrp_flood = self.vars.lfrp_flood.max(600.0) as u64;
        for cid in target_channel_ids {
            let key = channel_conv_key(cid);
            if let Some(conv) = self.channel_convs.iter_mut().find(|c| c.key == key) {
                conv.ad_runner.start(
                    matching_ads.clone(),
                    random_order,
                    Duration::from_secs(timeout_mins * 60),
                    interval_mins * 60,
                    lfrp_flood,
                );
            }
        }
    }

    pub fn stop_all_ads(&mut self) {
        for conv in &mut self.channel_convs {
            conv.ad_runner.stop();
        }
    }

    pub fn has_active_ads(&self) -> bool {
        self.channel_convs.iter().any(|c| c.ad_runner.active)
    }

    /// Push an in-memory-only (never saved to disk logs) status/login/logout event into an open
    /// PM conversation with `partner`, respecting per-conversation and global default settings.
    fn push_pm_status_event(&mut self, partner: &str, text: String, general: &GeneralSettings) {
        let pm_key = partner.to_lowercase();
        let enabled = self
            .char_settings
            .conversation_settings
            .get(&pm_key)
            .map(|cs| cs.status_messages.resolve(general.pm_status_messages))
            .unwrap_or(general.pm_status_messages);
        if !enabled {
            return;
        }
        if let Some(pm) = self.private_convs.iter().find(|c| c.key == pm_key) {
            if pm
                .chat_messages
                .back()
                .is_some_and(|m| m.msg_type == LogMessageType::Event && m.text == text)
            {
                return;
            }
        } else {
            return;
        }
        let id = self.alloc_msg_id();
        let msg = ChatMessage::new(id, LogMessageType::Event, "", text, false);
        if let Some(pm) = self.private_convs.iter_mut().find(|c| c.key == pm_key) {
            pm.push_message(msg);
        }
    }

    fn add_console_event(&mut self, text: impl Into<String>, mirror_to_active: bool, general: &GeneralSettings) {
        let text = text.into();
        let id = self.alloc_msg_id();
        let msg = ChatMessage::new(id, LogMessageType::Event, "", text.clone(), false);
        self.console.push_message(msg.clone());
        if self.selected_key != CONSOLE_KEY {
            self.console.mark_unread(false);
            if mirror_to_active && general.event_messages_in_active_tab {
                let id2 = self.alloc_msg_id();
                let mirror = ChatMessage::new(id2, LogMessageType::Event, "", text, false);
                if let Some(active) = self.conversation_mut(&self.selected_key.clone()) {
                    active.push_message(mirror);
                }
            }
        }
        self.maybe_log(CONSOLE_KEY, "Console", ConversationKind::Console, &msg, general);
    }

    fn maybe_log(
        &self,
        conv_key: &str,
        conv_name: &str,
        kind: ConversationKind,
        msg: &ChatMessage,
        general: &GeneralSettings,
    ) {
        let conv_log = self
            .char_settings
            .conversation_settings
            .get(conv_key)
            .map(|s| s.log_messages)
            .unwrap_or(TriState::Default);

        if conv_log == TriState::False {
            return;
        }
        let should_log = if msg.msg_type == LogMessageType::Ad {
            general.log_ads
        } else {
            match conv_log {
                TriState::True => true,
                TriState::False => false,
                TriState::Default => match kind {
                    ConversationKind::Channel => general.log_channels,
                    ConversationKind::Private | ConversationKind::Console => general.log_messages,
                },
            }
        };
        if !should_log {
            return;
        }
        let _ = self.log_store.append(
            &self.own_character,
            conv_key,
            conv_name,
            &LogRecord {
                time: msg.time,
                msg_type: msg.msg_type,
                sender: msg.sender.clone(),
                text: msg.text.clone(),
            },
        );
    }

    fn push_notification(
        &mut self,
        title: String,
        body: String,
        sound: SoundId,
        conv_key: String,
        is_urgent: bool,
        general: &GeneralSettings,
        window_focused: bool,
    ) {
        if self.own_status == Status::Dnd {
            return;
        }
        let in_background = !window_focused || self.selected_key != conv_key;
        if in_background || general.always_notify {
            self.pending_notifications.push(NotificationEvent {
                title,
                body: strip_bbcode_for_notification(&body),
                sound,
                conversation_key: conv_key,
                character_name: self.own_character.clone(),
                is_urgent,
            });
        }
    }

    fn handle_ws_event(&mut self, evt: WsEvent, general: &GeneralSettings, window_focused: bool) {
        match evt {
            WsEvent::StatusChanged(new_status) => {
                if matches!(
                    new_status,
                    ConnectionStatus::Reconnecting { .. } | ConnectionStatus::Disconnected
                ) && self.status == ConnectionStatus::Connected
                {
                    self.joined_before_disconnect = self
                        .channel_convs
                        .iter()
                        .filter_map(|c| c.channel_id.clone())
                        .collect();
                    // Mark everyone offline only if this was the last connected tab on this host
                    self.shared.mark_tab_disconnected(&self.own_character);
                    self.add_console_event(
                        "Disconnected from F-Chat server.",
                        true,
                        general,
                    );
                }
                if let ConnectionStatus::Reconnecting { attempt, wait_secs } = &new_status {
                    self.reconnect_at = Some(Instant::now() + Duration::from_secs(*wait_secs));
                    self.add_console_event(
                        format!("Reconnecting (attempt {attempt}) in {wait_secs}s..."),
                        true,
                        general,
                    );
                } else {
                    self.reconnect_at = None;
                }
                if new_status == ConnectionStatus::Connected {
                    self.last_connection_error = None;
                }
                if let ConnectionStatus::FatalError(err) = &new_status {
                    self.last_connection_error = Some(err.clone());
                    self.add_console_event(format!("Fatal connection error: {err}"), true, general);
                }
                self.status = new_status;
            }
            WsEvent::TransportError(err) => {
                self.last_connection_error = Some(err.clone());
                self.add_console_event(format!("Connection error: {err}"), true, general);
            }
            WsEvent::FriendsLoaded(pairs) => {
                self.friend_list.clear();
                self.character_friend_list.clear();
                self.character_friends_set.clear();
                self.friend_sources.clear();
                let mut friend_keys = HashSet::new();
                for p in pairs {
                    let dl = p.dest.to_lowercase();
                    if friend_keys.insert(dl.clone()) {
                        self.friend_list.push(p.dest.clone());
                    }
                    let sources = self.friend_sources.entry(dl.clone()).or_default();
                    if !sources.iter().any(|s| s.eq_ignore_ascii_case(&p.source)) {
                        sources.push(p.source.clone());
                    }
                    if p.source.eq_ignore_ascii_case(&self.own_character)
                        && self.character_friends_set.insert(dl.clone())
                    {
                        self.character_friend_list.push(p.dest.clone());
                    }
                    self.with_character_mut(&p.dest, |ch| {
                        ch.is_friend = true;
                    });
                }
                for sources in self.friend_sources.values_mut() {
                    sources.sort_by_key(|s| s.to_lowercase());
                }
            }
            WsEvent::BookmarksLoaded(bookmarks) => {
                self.bookmark_list = bookmarks.clone();
                for b in bookmarks {
                    self.with_character_mut(&b, |ch| {
                        ch.is_bookmarked = true;
                    });
                }
            }
            WsEvent::ServerCmd(cmd) => {
                self.handle_server_command(cmd, general, window_focused);
            }
        }
    }

    fn handle_server_command(
        &mut self,
        cmd: ServerCommand,
        general: &GeneralSettings,
        window_focused: bool,
    ) {
        match cmd {
            ServerCommand::Pin => {}
            ServerCommand::Idn { character } => {
                self.own_character = character;
            }
            ServerCommand::Hlo { message } => {
                self.add_console_event(message, false, general);
            }
            ServerCommand::Con { count } => {
                self.online_count = count;
                self.add_console_event(format!("{count} characters currently online."), false, general);
            }
            ServerCommand::Var { variable, value } => {
                self.vars.apply_var(&variable, &value);
            }
            ServerCommand::Adl { ops } => {
                self.op_list = ops.clone();
                let mut chars = self.characters_write();
                for op in ops {
                    let key = op.to_lowercase();
                    chars
                        .entry(key)
                        .or_insert_with(|| Character::new(&op))
                        .is_chat_op = true;
                }
            }
            ServerCommand::Aop { character } => {
                if !self.op_list.contains(&character) {
                    self.op_list.push(character.clone());
                }
                self.with_character_mut(&character, |ch| ch.is_chat_op = true);
                self.add_console_event(format!("{character} has been promoted to ChatOp."), false, general);
            }
            ServerCommand::Dop { character } => {
                self.op_list.retain(|o| o != &character);
                self.with_character_mut(&character, |ch| ch.is_chat_op = false);
                self.add_console_event(format!("{character} has been demoted from ChatOp."), false, general);
            }
            ServerCommand::Frl { characters } => {
                let mut chars = self.characters_write();
                for name in characters {
                    let key = name.to_lowercase();
                    chars.entry(key).or_insert_with(|| Character::new(&name));
                }
            }
            ServerCommand::Ign(payload) => match payload {
                IgnPayload::Init(list) | IgnPayload::List(list) => {
                    self.ignore_list = list.iter().map(|s| s.to_lowercase()).collect();
                    let mut chars = self.characters_write();
                    for ch in chars.values_mut() {
                        ch.is_ignored = false;
                    }
                    for name in &list {
                        let key = name.to_lowercase();
                        chars
                            .entry(key)
                            .or_insert_with(|| Character::new(name))
                            .is_ignored = true;
                    }
                }
                IgnPayload::Add(name) => {
                    let low = name.to_lowercase();
                    if !self.ignore_list.contains(&low) {
                        self.ignore_list.push(low);
                    }
                    self.with_character_mut(&name, |ch| ch.is_ignored = true);
                    self.add_console_event(format!("Added {name} to ignore list."), true, general);
                }
                IgnPayload::Delete(name) => {
                    let low = name.to_lowercase();
                    self.ignore_list.retain(|n| n != &low);
                    self.with_character_mut(&name, |ch| ch.is_ignored = false);
                    self.add_console_event(format!("Removed {name} from ignore list."), true, general);
                }
            },
            ServerCommand::Lis { characters } => {
                let mut chars = self.characters_write();
                for (name, gender, status, statusmsg) in characters {
                    let key = name.to_lowercase();
                    let ch = chars.entry(key).or_insert_with(|| Character::new(&name));
                    ch.name = name;
                    ch.gender = gender;
                    ch.status = status;
                    ch.previous_status_text = ch.status_text.clone();
                    ch.status_text = statusmsg;
                }
            }
            ServerCommand::Nln {
                identity,
                gender,
                status,
            } => {
                let is_self = identity.eq_ignore_ascii_case(&self.own_character);
                let is_interesting = self.with_character_mut(&identity, |ch| {
                    ch.name = identity.clone();
                    ch.gender = gender;
                    ch.status = status;
                    ch.is_friend || ch.is_bookmarked
                });
                if is_self {
                    self.status = ConnectionStatus::Connected;
                    self.own_character = identity.clone();
                    self.shared.mark_tab_connected(&self.own_character);
                    self.add_console_event(
                        format!("Connected to F-Chat as {identity}."),
                        false,
                        general,
                    );
                    // Request public channels & open rooms
                    self.send_protocol(ClientCommand::Cha);
                    self.send_protocol(ClientCommand::Ors);

                    // Restore status on reconnect
                    if self.was_connected
                        && (self.own_status != Status::Online || !self.own_status_msg.is_empty())
                    {
                        self.send_protocol(ClientCommand::Sta {
                            status: self.own_status,
                            statusmsg: self.own_status_msg.clone(),
                        });
                    }

                    // Queue auto-join for pinned/grouped channels or previously joined channels
                    let mut to_join = Vec::new();
                    if self.was_connected {
                        to_join.extend(self.joined_before_disconnect.clone());
                    } else {
                        to_join.extend(self.char_settings.pinned_channels.clone());
                        for grp in &self.char_settings.channel_groups {
                            to_join.extend(grp.channels.clone());
                        }
                    }
                    let mut seen = HashSet::new();
                    for ch in to_join {
                        if seen.insert(ch.to_lowercase()) {
                            self.join_queue.push_back(ch);
                        }
                    }
                    self.was_connected = true;
                } else if self.status == ConnectionStatus::Connected {
                    let msg_text = format!("[user]{identity}[/user] has signed in.");
                    if is_interesting && general.show_signin_notifications {
                        self.add_console_event(msg_text.clone(), false, general);
                    }
                    self.push_pm_status_event(&identity, msg_text, general);
                }
            }
            ServerCommand::Fln { character } => {
                let is_interesting = self.with_character_mut(&character, |ch| {
                    ch.status = Status::Offline;
                    ch.is_friend || ch.is_bookmarked
                });
                // Remove from all joined channels
                for chan in self.channels.values_mut() {
                    chan.members.remove(&character);
                }
                // Clear PM typing status
                let pm_key = character.to_lowercase();
                if let Some(pm) = self.private_convs.iter_mut().find(|c| c.key == pm_key) {
                    pm.typing_status = TypingStatus::Clear;
                }
                let msg_text = format!("[user]{character}[/user] has signed out.");
                if is_interesting && general.show_signin_notifications {
                    self.add_console_event(msg_text.clone(), false, general);
                }
                self.push_pm_status_event(&character, msg_text, general);
            }
            ServerCommand::Sta {
                status,
                character,
                statusmsg,
            } => {
                let is_self = character.eq_ignore_ascii_case(&self.own_character);
                if is_self {
                    self.own_status = status;
                    self.own_status_msg = statusmsg.clone();
                }
                let (is_interesting, status_changed, changed_text) =
                    self.with_character_mut(&character, |ch| {
                        let st_changed = ch.status != status;
                        ch.status = status;
                        ch.previous_status_text = ch.status_text.clone();
                        ch.status_text = statusmsg.clone();
                        (
                            ch.is_friend || ch.is_bookmarked,
                            st_changed,
                            ch.has_status_text_changed(),
                        )
                    });
                if !is_self {
                    let detail = if statusmsg.is_empty() {
                        format!("[user]{character}[/user] is now {}.", status.display_name())
                    } else {
                        format!(
                            "[user]{character}[/user] is now {}: {statusmsg}",
                            status.display_name()
                        )
                    };
                    if (status_changed || changed_text)
                        && is_interesting
                        && changed_text
                        && general.show_signin_notifications
                    {
                        self.add_console_event(detail.clone(), false, general);
                    }
                    self.push_pm_status_event(&character, detail, general);
                }
            }
            ServerCommand::Cha { channels } => {
                self.official_channels = channels
                    .into_iter()
                    .map(|c| PublicChannelInfo {
                        name: c.name,
                        mode: c.mode,
                        characters: c.characters,
                    })
                    .collect();
            }
            ServerCommand::Ors { channels } => {
                self.open_rooms = channels
                    .into_iter()
                    .map(|c| OpenRoomInfo {
                        id: c.name,
                        title: c.title,
                        characters: c.characters,
                    })
                    .collect();
            }
            ServerCommand::Jch {
                channel,
                character,
                title,
            } => {
                let chan_lower = channel.to_lowercase();
                let is_self = character.eq_ignore_ascii_case(&self.own_character);
                if is_self {
                    let chan = self
                        .channels
                        .entry(chan_lower.clone())
                        .or_insert_with(|| Channel::new(channel.clone(), title.clone()));
                    chan.name = title.clone();
                    let conv_key = channel_conv_key(&channel);
                    if !self.channel_convs.iter().any(|c| c.key == conv_key) {
                        let saved_mode = self
                            .char_settings
                            .channel_modes
                            .get(&conv_key)
                            .copied()
                            .unwrap_or(ChannelMode::Both);
                        let mut conv = Conversation::channel(channel.clone(), title.clone(), saved_mode);
                        // Load last 100 backlog messages
                        if let Ok(backlog) =
                            self.log_store.get_backlog(&self.own_character, &conv_key, 100)
                        {
                            for rec in backlog {
                                let id = self.alloc_msg_id();
                                let own = rec.sender.eq_ignore_ascii_case(&self.own_character);
                                let mut m = ChatMessage::new(id, rec.msg_type, rec.sender, rec.text, own);
                                m.time = rec.time;
                                conv.push_message(m);
                            }
                        }
                        self.channel_convs.push(conv);
                        self.apply_channel_order();
                        // Record recent channel
                        self.char_settings
                            .recent_channels
                            .retain(|(id, _)| !id.eq_ignore_ascii_case(&channel));
                        self.char_settings
                            .recent_channels
                            .insert(0, (channel.clone(), title.clone()));
                        self.char_settings.recent_channels.truncate(50);
                        self.save_char_settings();
                    }
                } else if let Some(chan) = self.channels.get_mut(&chan_lower) {
                    let rank = chan.member_rank(&character);
                    chan.members.insert(
                        character.clone(),
                        ChannelMember {
                            name: character.clone(),
                            rank,
                        },
                    );
                    let conv_key = channel_conv_key(&channel);
                    let show_join = self
                        .char_settings
                        .conversation_settings
                        .get(&conv_key)
                        .map(|s| match s.join_messages {
                            TriState::True => true,
                            TriState::False => false,
                            TriState::Default => general.show_join_messages,
                        })
                        .unwrap_or(general.show_join_messages);
                    if show_join {
                        let id = self.alloc_msg_id();
                        let msg = ChatMessage::new(
                            id,
                            LogMessageType::Event,
                            "",
                            format!("[user]{character}[/user] joined the channel."),
                            false,
                        );
                        if let Some(conv) = self.conversation_mut(&conv_key) {
                            conv.push_message(msg);
                        }
                    }
                }
            }
            ServerCommand::Lch { channel, character } => {
                let chan_lower = channel.to_lowercase();
                let conv_key = channel_conv_key(&channel);
                if character.eq_ignore_ascii_case(&self.own_character) {
                    self.channels.remove(&chan_lower);
                    self.channel_convs.retain(|c| c.key != conv_key);
                    if self.selected_key == conv_key {
                        self.selected_key = CONSOLE_KEY.to_string();
                    }
                } else if let Some(chan) = self.channels.get_mut(&chan_lower) {
                    chan.members.remove(&character);
                    let show_join = self
                        .char_settings
                        .conversation_settings
                        .get(&conv_key)
                        .map(|s| match s.join_messages {
                            TriState::True => true,
                            TriState::False => false,
                            TriState::Default => general.show_join_messages,
                        })
                        .unwrap_or(general.show_join_messages);
                    if show_join {
                        let id = self.alloc_msg_id();
                        let msg = ChatMessage::new(
                            id,
                            LogMessageType::Event,
                            "",
                            format!("[user]{character}[/user] left the channel."),
                            false,
                        );
                        if let Some(conv) = self.conversation_mut(&conv_key) {
                            conv.push_message(msg);
                        }
                    }
                }
            }
            ServerCommand::Ich {
                users,
                channel,
                mode,
            } => {
                let chan_lower = channel.to_lowercase();
                if let Some(chan) = self.channels.get_mut(&chan_lower) {
                    chan.mode = mode;
                    chan.members.clear();
                    for u in users {
                        let rank = chan.member_rank(&u);
                        chan.members.insert(u.clone(), ChannelMember { name: u, rank });
                    }
                }
                let conv_key = channel_conv_key(&channel);
                if let Some(conv) = self.channel_convs.iter_mut().find(|c| c.key == conv_key) {
                    if mode != ChannelMode::Both {
                        conv.view_mode = mode;
                        conv.is_sending_ads = mode == ChannelMode::Ads;
                    }
                }
            }
            ServerCommand::Col { channel, oplist } => {
                let chan_lower = channel.to_lowercase();
                if let Some(chan) = self.channels.get_mut(&chan_lower) {
                    chan.owner = oplist.first().cloned().unwrap_or_default();
                    chan.op_list = oplist.into_iter().skip(1).collect();
                    // Refresh member ranks
                    let owner = chan.owner.clone();
                    let ops = chan.op_list.clone();
                    for m in chan.members.values_mut() {
                        m.rank = if !owner.is_empty() && m.name.eq_ignore_ascii_case(&owner) {
                            ChannelRank::Owner
                        } else if ops.iter().any(|o| o.eq_ignore_ascii_case(&m.name)) {
                            ChannelRank::Op
                        } else {
                            ChannelRank::Member
                        };
                    }
                }
            }
            ServerCommand::Cds {
                channel,
                description,
            } => {
                if let Some(chan) = self.channels.get_mut(&channel.to_lowercase()) {
                    chan.description = description;
                }
            }
            ServerCommand::Rmo { mode, channel } => {
                if let Some(chan) = self.channels.get_mut(&channel.to_lowercase()) {
                    chan.mode = mode;
                }
                let conv_key = channel_conv_key(&channel);
                let id = self.alloc_msg_id();
                let ev = ChatMessage::new(
                    id,
                    LogMessageType::Event,
                    "",
                    format!("Channel mode changed to {}.", mode.as_str()),
                    false,
                );
                if let Some(conv) = self.channel_convs.iter_mut().find(|c| c.key == conv_key) {
                    if mode != ChannelMode::Both {
                        conv.view_mode = mode;
                        conv.is_sending_ads = mode == ChannelMode::Ads;
                    }
                    conv.push_message(ev);
                }
            }
            ServerCommand::Coa { character, channel } => {
                if let Some(chan) = self.channels.get_mut(&channel.to_lowercase()) {
                    if !chan.op_list.iter().any(|o| o.eq_ignore_ascii_case(&character)) {
                        chan.op_list.push(character.clone());
                    }
                    if let Some(m) = chan.members.get_mut(&character) {
                        m.rank = ChannelRank::Op;
                    }
                }
                let conv_key = channel_conv_key(&channel);
                let id = self.alloc_msg_id();
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv.push_message(ChatMessage::new(
                        id,
                        LogMessageType::Event,
                        "",
                        format!("[user]{character}[/user] was promoted to channel operator."),
                        false,
                    ));
                }
            }
            ServerCommand::Cor { character, channel } => {
                if let Some(chan) = self.channels.get_mut(&channel.to_lowercase()) {
                    chan.op_list.retain(|o| !o.eq_ignore_ascii_case(&character));
                    if let Some(m) = chan.members.get_mut(&character) {
                        m.rank = ChannelRank::Member;
                    }
                }
                let conv_key = channel_conv_key(&channel);
                let id = self.alloc_msg_id();
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv.push_message(ChatMessage::new(
                        id,
                        LogMessageType::Event,
                        "",
                        format!("[user]{character}[/user] was demoted from channel operator."),
                        false,
                    ));
                }
            }
            ServerCommand::Cso { character, channel } => {
                if let Some(chan) = self.channels.get_mut(&channel.to_lowercase()) {
                    chan.owner = character.clone();
                    for m in chan.members.values_mut() {
                        if m.name.eq_ignore_ascii_case(&character) {
                            m.rank = ChannelRank::Owner;
                        } else if m.rank == ChannelRank::Owner {
                            m.rank = ChannelRank::Member;
                        }
                    }
                }
                let conv_key = channel_conv_key(&channel);
                let id = self.alloc_msg_id();
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv.push_message(ChatMessage::new(
                        id,
                        LogMessageType::Event,
                        "",
                        format!("[user]{character}[/user] is now the channel owner."),
                        false,
                    ));
                }
            }
            ServerCommand::Cku {
                operator,
                channel,
                character,
            } => {
                self.handle_mod_event(
                    &channel,
                    &character,
                    format!("[user]{character}[/user] was kicked by [user]{operator}[/user]."),
                    general,
                );
            }
            ServerCommand::Cbu {
                operator,
                channel,
                character,
            } => {
                self.handle_mod_event(
                    &channel,
                    &character,
                    format!("[user]{character}[/user] was banned by [user]{operator}[/user]."),
                    general,
                );
            }
            ServerCommand::Ctu {
                operator,
                channel,
                length,
                character,
            } => {
                self.handle_mod_event(
                    &channel,
                    &character,
                    format!(
                        "[user]{character}[/user] was timed out for {length}m by [user]{operator}[/user]."
                    ),
                    general,
                );
            }
            ServerCommand::Ciu {
                sender,
                title,
                name,
            } => {
                self.add_console_event(
                    format!(
                        "[user]{sender}[/user] invited you to [session={title}]{name}[/session]."
                    ),
                    true,
                    general,
                );
                self.push_notification(
                    format!("Channel Invite from {sender}"),
                    format!("Invited you to {title}"),
                    SoundId::Attention,
                    CONSOLE_KEY.to_string(),
                    false,
                    general,
                    window_focused,
                );
            }
            ServerCommand::Msg {
                character,
                message,
                channel,
            } => {
                if self.is_ignored(&character) {
                    return;
                }
                let conv_key = channel_conv_key(&channel);
                let can_warn = self.is_op_in_channel(&channel, &character);
                let (msg_type, display_text) = classify_outgoing_text(&message, can_warn);
                let id = self.alloc_msg_id();
                let mut msg = ChatMessage::new(id, msg_type, character.clone(), display_text.clone(), false);

                // Highlight / Mention check (Horizon priority cascade)
                let (is_highlight, always_notify, notify_disabled, muted, view_mode, conv_name) = {
                    let cset = self.char_settings.conversation_settings.get(&conv_key);
                    let mut words = Vec::new();
                    let use_defaults = cset.map(|s| s.default_highlights).unwrap_or(true);
                    if let Some(s) = cset {
                        words.extend(s.highlight_words.clone());
                    }
                    if use_defaults {
                        words.extend(general.highlight_words.clone());
                        words.extend(self.char_settings.highlight_words.clone());
                    }
                    let hl_self = cset
                        .map(|s| match s.highlight {
                            TriState::True => true,
                            TriState::False => false,
                            TriState::Default => general.highlight_self,
                        })
                        .unwrap_or(general.highlight_self);
                    if hl_self {
                        words.push(self.own_character.clone());
                    }

                    let word_hit = matches_highlight_words(&display_text, &words);
                    let user_hit = general
                        .highlight_users
                        .iter()
                        .chain(self.char_settings.highlight_users.iter())
                        .chain(cset.iter().flat_map(|s| s.highlight_users.iter()))
                        .any(|u| u.eq_ignore_ascii_case(&character));
                    let notify_always = cset.map(|s| s.notify == TriState::True).unwrap_or(false);
                    let notify_never = cset.map(|s| s.notify == TriState::False).unwrap_or(false);
                    let muted = cset.map(|s| s.muted).unwrap_or(false);
                    let (vm, cname) = self
                        .conversation(&conv_key)
                        .map(|c| (c.view_mode, c.name.clone()))
                        .unwrap_or((ChannelMode::Both, channel.clone()));
                    (word_hit || user_hit, notify_always, notify_never, muted, vm, cname)
                };

                msg.is_highlight = is_highlight;

                let unfocused = self.selected_key != conv_key || !window_focused;
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv.push_message(msg.clone());
                    if !muted && unfocused {
                        if is_highlight || always_notify {
                            conv.mark_unread(!notify_disabled);
                        } else if view_mode != ChannelMode::Ads {
                            conv.mark_unread(false);
                        }
                    }
                }
                self.maybe_log(&conv_key, &conv_name, ConversationKind::Channel, &msg, general);

                if !muted && !notify_disabled && (is_highlight || always_notify) {
                    if is_highlight {
                        self.add_console_event(
                            format!(
                                "[user]{character}[/user] mentioned you in [session={conv_name}]{channel}[/session]: {display_text}"
                            ),
                            false,
                            general,
                        );
                    }
                    self.push_notification(
                        format!("{character} in {conv_name}"),
                        display_text,
                        SoundId::Attention,
                        conv_key,
                        true,
                        general,
                        window_focused,
                    );
                }
            }
            ServerCommand::Lrp {
                character,
                message,
                channel,
            } => {
                if self.is_ignored(&character)
                    || general.is_vanished(&character)
                    || self
                        .char_settings
                        .hidden_users
                        .iter()
                        .any(|u| u.eq_ignore_ascii_case(&character))
                {
                    return;
                }
                let conv_key = channel_conv_key(&channel);
                let id = self.alloc_msg_id();
                let msg = ChatMessage::new(id, LogMessageType::Ad, character.clone(), message.clone(), false);
                let mut conv_name = channel.clone();
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv_name = conv.name.clone();
                    conv.push_message(msg.clone());
                }
                self.record_user_ad(&character, &channel, &conv_name, msg.time, &message);
                self.maybe_log(&conv_key, &conv_name, ConversationKind::Channel, &msg, general);
            }
            ServerCommand::Pri { character, message } => {
                if self.is_ignored(&character) {
                    self.send_protocol(ClientCommand::IgnNotify {
                        character: character.clone(),
                    });
                    return;
                }
                let conv_key = self.ensure_private_conversation(&character);
                let (msg_type, display_text) = classify_outgoing_text(&message, false);
                let id = self.alloc_msg_id();
                let msg = ChatMessage::new(
                    id,
                    msg_type,
                    character.clone(),
                    display_text.clone(),
                    false,
                );
                let (muted, notify_disabled) = self
                    .char_settings
                    .conversation_settings
                    .get(&conv_key)
                    .map(|s| (s.muted, s.notify == TriState::False))
                    .unwrap_or((false, false));

                let unfocused = self.selected_key != conv_key || !window_focused;
                if let Some(conv) = self.conversation_mut(&conv_key) {
                    conv.typing_status = TypingStatus::Clear;
                    conv.push_message(msg.clone());
                    if !muted && unfocused {
                        conv.mark_unread(!notify_disabled);
                    }
                }
                self.maybe_log(&conv_key, &character, ConversationKind::Private, &msg, general);
                if !muted && !notify_disabled {
                    self.push_notification(
                        character,
                        display_text,
                        SoundId::Attention,
                        conv_key,
                        true,
                        general,
                        window_focused,
                    );
                }
            }
            ServerCommand::Tpn { character, status } => {
                let key = character.to_lowercase();
                if let Some(conv) = self.private_convs.iter_mut().find(|c| c.key == key) {
                    conv.typing_status = status;
                }
            }
            ServerCommand::Rll(payload) => match payload {
                RllPayload::Dice {
                    channel,
                    recipient,
                    character,
                    message,
                    ..
                } => {
                    if self.is_ignored(&character) {
                        return;
                    }
                    let (conv_key, kind, conv_name) = if let Some(ch) = channel {
                        let k = channel_conv_key(&ch);
                        let n = self
                            .conversation(&k)
                            .map(|c| c.name.clone())
                            .unwrap_or(ch);
                        (k, ConversationKind::Channel, n)
                    } else if let Some(recip) = recipient {
                        let partner = if character.eq_ignore_ascii_case(&self.own_character) {
                            recip
                        } else {
                            character.clone()
                        };
                        let k = self.ensure_private_conversation(&partner);
                        (k, ConversationKind::Private, partner)
                    } else {
                        (CONSOLE_KEY.to_string(), ConversationKind::Console, "Console".into())
                    };
                    let id = self.alloc_msg_id();
                    let is_own = character.eq_ignore_ascii_case(&self.own_character);
                    let msg = ChatMessage::new(id, LogMessageType::Roll, character, message, is_own);
                    if let Some(conv) = self.conversation_mut(&conv_key) {
                        conv.push_message(msg.clone());
                    }
                    self.maybe_log(&conv_key, &conv_name, kind, &msg, general);
                }
                RllPayload::Bottle {
                    channel,
                    recipient,
                    character,
                    target,
                    message,
                } => {
                    if self.is_ignored(&character) {
                        return;
                    }
                    let is_target_self = target.eq_ignore_ascii_case(&self.own_character);
                    let (conv_key, kind, conv_name) = if let Some(ch) = channel {
                        let k = channel_conv_key(&ch);
                        let n = self
                            .conversation(&k)
                            .map(|c| c.name.clone())
                            .unwrap_or(ch);
                        (k, ConversationKind::Channel, n)
                    } else if let Some(recip) = recipient {
                        let partner = if character.eq_ignore_ascii_case(&self.own_character) {
                            recip
                        } else {
                            character.clone()
                        };
                        let k = self.ensure_private_conversation(&partner);
                        (k, ConversationKind::Private, partner)
                    } else {
                        (CONSOLE_KEY.to_string(), ConversationKind::Console, "Console".into())
                    };
                    let id = self.alloc_msg_id();
                    let is_own = character.eq_ignore_ascii_case(&self.own_character);
                    let mut msg = ChatMessage::new(
                        id,
                        LogMessageType::Roll,
                        character.clone(),
                        message.clone(),
                        is_own,
                    );
                    msg.is_highlight = is_target_self;
                    let unfocused = self.selected_key != conv_key || !window_focused;
                    if let Some(conv) = self.conversation_mut(&conv_key) {
                        conv.push_message(msg.clone());
                        if is_target_self && unfocused {
                            conv.mark_unread(true);
                        }
                    }
                    self.maybe_log(&conv_key, &conv_name, kind, &msg, general);
                    if is_target_self {
                        self.push_notification(
                            format!("Bottle spin in {conv_name}"),
                            message,
                            SoundId::Attention,
                            conv_key,
                            true,
                            general,
                            window_focused,
                        );
                    }
                }
            },
            ServerCommand::Bro { message, character } => {
                let id = self.alloc_msg_id();
                let sender = character.clone().unwrap_or_else(|| "Broadcast".into());
                let display = if let Some(ch) = &character {
                    let prefix_len = ch.len() + 24;
                    if message.len() > prefix_len {
                        message[prefix_len..].to_string()
                    } else {
                        message.clone()
                    }
                } else {
                    message.clone()
                };
                let msg = ChatMessage::new(id, LogMessageType::Bcast, sender.clone(), display.clone(), false);
                self.console.push_message(msg.clone());
                if self.selected_key != CONSOLE_KEY || !window_focused {
                    self.console.mark_unread(true);
                }
                self.maybe_log(CONSOLE_KEY, "Console", ConversationKind::Console, &msg, general);
                self.push_notification(
                    format!("Broadcast from {sender}"),
                    display,
                    SoundId::Attention,
                    CONSOLE_KEY.to_string(),
                    true,
                    general,
                    window_focused,
                );
            }
            ServerCommand::Sys { message, channel } => {
                if let Some(ch) = channel {
                    let key = channel_conv_key(&ch);
                    let id = self.alloc_msg_id();
                    if let Some(conv) = self.conversation_mut(&key) {
                        conv.push_message(ChatMessage::new(
                            id,
                            LogMessageType::Event,
                            "",
                            message,
                            false,
                        ));
                        return;
                    }
                }
                self.add_console_event(message, true, general);
            }
            ServerCommand::Err { number, message } => {
                // Search error codes
                if matches!(number, 18 | 50 | 72) && self.search_in_progress {
                    self.search_in_progress = false;
                    self.search_error = Some(message.clone());
                }
                let formatted = format!("Error #{number}: {message}");
                if let Some(active) = self.conversation_mut(&self.selected_key.clone()) {
                    active.error_text = Some(formatted.clone());
                }
                self.add_console_event(formatted, false, general);
            }
            ServerCommand::Fks { characters, .. } => {
                self.search_in_progress = false;
                self.search_error = None;
                self.search_results = characters;
            }
            ServerCommand::Rtb(payload) => match payload {
                RtbPayload::Note { sender, subject, .. } => {
                    self.unread_notes_count += 1;
                    self.add_console_event(
                        format!("New note from [user]{sender}[/user]: {subject}"),
                        true,
                        general,
                    );
                    self.push_notification(
                        format!("New Note from {sender}"),
                        subject,
                        SoundId::NewNote,
                        CONSOLE_KEY.to_string(),
                        false,
                        general,
                        window_focused,
                    );
                }
                RtbPayload::TrackAdd { name } => {
                    if !self.bookmark_list.iter().any(|b| b.eq_ignore_ascii_case(&name)) {
                        self.bookmark_list.push(name.clone());
                    }
                    self.with_character_mut(&name, |ch| ch.is_bookmarked = true);
                }
                RtbPayload::TrackRem { name } => {
                    self.bookmark_list.retain(|b| !b.eq_ignore_ascii_case(&name));
                    self.with_character_mut(&name, |ch| ch.is_bookmarked = false);
                }
                RtbPayload::FriendAdd { name } => {
                    if !self.friend_list.iter().any(|f| f.eq_ignore_ascii_case(&name)) {
                        self.friend_list.push(name.clone());
                    }
                    self.with_character_mut(&name, |ch| ch.is_friend = true);
                    self.add_console_event(format!("[user]{name}[/user] is now your friend."), false, general);
                }
                RtbPayload::FriendRemove { name } => {
                    self.friend_list.retain(|f| !f.eq_ignore_ascii_case(&name));
                    self.with_character_mut(&name, |ch| ch.is_friend = false);
                }
                RtbPayload::FriendRequest { name } => {
                    self.unread_notifications_count += 1;
                    self.add_console_event(
                        format!("[user]{name}[/user] sent you a friend request."),
                        true,
                        general,
                    );
                }
                RtbPayload::Other { rtb_type, .. } => {
                    if matches!(
                        rtb_type.as_str(),
                        "comment"
                            | "grouprequest"
                            | "bugreport"
                            | "helpdeskticket"
                            | "helpdeskreply"
                            | "featurerequest"
                    ) {
                        self.unread_notifications_count += 1;
                    }
                    debug!("Unhandled RTB type: {rtb_type}");
                }
            },
            ServerCommand::Sfc(payload) => match payload {
                SfcPayload::Report {
                    callid,
                    report,
                    character,
                    tab,
                    logid,
                    old,
                    ..
                } => {
                    let id = self.alloc_msg_id();
                    let text = format!(
                        "STAFF ALERT from [user]{character}[/user] (tab: {tab}): {report}"
                    );
                    let mut msg = ChatMessage::new(id, LogMessageType::Warn, character, text.clone(), false);
                    msg.sfc = Some(SfcMeta {
                        callid,
                        logid,
                        tab,
                        confirmed_by: None,
                    });
                    self.console.push_message(msg);
                    if !old {
                        self.push_notification(
                            "Staff Alert".into(),
                            text,
                            SoundId::ModAlert,
                            CONSOLE_KEY.to_string(),
                            true,
                            general,
                            window_focused,
                        );
                    }
                }
                SfcPayload::Confirm {
                    moderator,
                    character,
                    ..
                } => {
                    self.add_console_event(
                        format!("[user]{moderator}[/user] handled the report from [user]{character}[/user]."),
                        false,
                        general,
                    );
                }
            },
            ServerCommand::Upt {
                startstring,
                accepted,
                channels,
                users,
                maxusers,
                ..
            } => {
                self.add_console_event(
                    format!(
                        "Server running since {startstring} | Users: {users} (max {maxusers}) | Channels: {channels} | Connections: {accepted}"
                    ),
                    true,
                    general,
                );
            }
            ServerCommand::Zzz { message } => {
                self.add_console_event(message, true, general);
            }
            ServerCommand::Unknown { code, .. } => {
                debug!("Unhandled server command: {code}");
            }
        }
    }

    fn handle_mod_event(
        &mut self,
        channel: &str,
        target: &str,
        text: String,
        general: &GeneralSettings,
    ) {
        let conv_key = channel_conv_key(channel);
        if target.eq_ignore_ascii_case(&self.own_character) {
            self.channels.remove(&channel.to_lowercase());
            self.channel_convs.retain(|c| c.key != conv_key);
            if self.selected_key == conv_key {
                self.selected_key = CONSOLE_KEY.to_string();
            }
            self.add_console_event(format!("[{channel}] {text}"), true, general);
        } else {
            if let Some(ch) = self.channels.get_mut(&channel.to_lowercase()) {
                ch.members.remove(target);
            }
            let id = self.alloc_msg_id();
            if let Some(conv) = self.conversation_mut(&conv_key) {
                conv.push_message(ChatMessage::new(id, LogMessageType::Event, "", text, false));
            }
        }
    }

    pub fn is_ignored(&self, name: &str) -> bool {
        self.ignore_list.iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    /// Return the names of your *other* characters (excluding the currently logged-in character)
    /// who are friends with `target_name`.
    pub fn other_friend_characters(&self, target_name: &str) -> Vec<&str> {
        let Some(sources) = self.friend_sources.get(&target_name.to_lowercase()) else {
            return Vec::new();
        };
        sources
            .iter()
            .filter(|s| !s.eq_ignore_ascii_case(&self.own_character))
            .map(String::as_str)
            .collect()
    }
}

fn classify_outgoing_text(raw: &str, can_warn: bool) -> (LogMessageType, String) {
    if is_action_text(raw) {
        let stripped = if raw.len() > 4 && raw.as_bytes()[3] == b' ' {
            &raw[4..]
        } else {
            &raw[3..]
        };
        (LogMessageType::Action, stripped.to_string())
    } else if can_warn && is_warn_text(raw) {
        let stripped = raw.get(6..).unwrap_or("").trim_start();
        (LogMessageType::Warn, stripped.to_string())
    } else {
        (LogMessageType::Message, raw.to_string())
    }
}

async fn run_ws_loop(
    api: ApiClient,
    account: String,
    password: String,
    character: String,
    host: String,
    mut ctrl_rx: mpsc::UnboundedReceiver<WsControl>,
    evt_tx: mpsc::UnboundedSender<WsEvent>,
) {
    let backoff_secs = [0u64, 10, 30, 60];
    let mut attempt: u32 = 0;
    let mut invalid_ticket: Option<String> = None;

    loop {
        if attempt > 0 {
            let wait = backoff_secs[(attempt as usize).min(backoff_secs.len() - 1)];
            let _ = evt_tx.send(WsEvent::StatusChanged(ConnectionStatus::Reconnecting {
                attempt,
                wait_secs: wait,
            }));
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
                ctrl = ctrl_rx.recv() => {
                    if matches!(ctrl, None | Some(WsControl::Disconnect)) {
                        let _ = evt_tx.send(WsEvent::StatusChanged(ConnectionStatus::Disconnected));
                        return;
                    }
                }
            }
        }

        let _ = evt_tx.send(WsEvent::StatusChanged(ConnectionStatus::Connecting));
        let ticket = match api
            .get_ticket(&account, &password, invalid_ticket.as_deref())
            .await
        {
            Ok(res) => {
                invalid_ticket = None;
                res.ticket
            }
            Err(e) => {
                let _ = evt_tx.send(WsEvent::TransportError(format!("Ticket error: {e}")));
                attempt += 1;
                continue;
            }
        };

        let ws_stream = match tokio_tungstenite::connect_async(&host).await {
            Ok((stream, _)) => stream,
            Err(e) => {
                let _ = evt_tx.send(WsEvent::TransportError(format!("WebSocket connect error: {e}")));
                attempt += 1;
                continue;
            }
        };

        info!("WebSocket connected to {host} for character {character}");
        let (mut write, mut read) = ws_stream.split();

        let idn = ClientCommand::Idn {
            account: account.clone(),
            ticket: ticket.clone(),
            character: character.clone(),
            cname: format!("{CLIENT_NAME} ({})", std::env::consts::OS),
            cversion: CLIENT_VERSION.to_string(),
        };
        if let Ok(frame) = idn.encode() {
            if let Err(e) = write.send(WsMessage::Text(frame.into())).await {
                let _ = evt_tx.send(WsEvent::TransportError(format!("IDN send failed: {e}")));
                attempt += 1;
                continue;
            }
        }

        let mut last_pin = Instant::now();
        let mut watchdog = tokio::time::interval(Duration::from_secs(10));
        let mut clean_disconnect = false;
        let mut fatal_die: Option<String> = None;

        loop {
            tokio::select! {
                _ = watchdog.tick() => {
                    if last_pin.elapsed() > Duration::from_secs(PIN_WATCHDOG_SECS) {
                        warn!("PIN watchdog expired (>90s) for {character}; reconnecting");
                        break;
                    }
                }
                ctrl = ctrl_rx.recv() => {
                    match ctrl {
                        None | Some(WsControl::Disconnect) => {
                            clean_disconnect = true;
                            let _ = write.close().await;
                            break;
                        }
                        Some(WsControl::Send(cmd)) => {
                            if let Ok(frame) = cmd.encode() {
                                if let Err(e) = write.send(WsMessage::Text(frame.into())).await {
                                    warn!("WS write error: {e}");
                                    break;
                                }
                            }
                        }
                    }
                }
                incoming = read.next() => {
                    match incoming {
                        Some(Ok(WsMessage::Text(text))) => {
                            let s: &str = text.as_ref();
                            match ServerCommand::decode(s) {
                                Ok(ServerCommand::Pin) => {
                                    last_pin = Instant::now();
                                    if let Err(e) = write.send(WsMessage::Text("PIN".into())).await {
                                        warn!("PIN reply failed: {e}");
                                        break;
                                    }
                                }
                                Ok(cmd) => {
                                    if let ServerCommand::Nln { ref identity, .. } = cmd {
                                        if identity.eq_ignore_ascii_case(&character) {
                                            attempt = 0;
                                        }
                                    }
                                    if let ServerCommand::Err { number, ref message } = cmd {
                                        if number == 4 {
                                            invalid_ticket = Some(ticket.clone());
                                        }
                                        if DIE_ERRORS.contains(&number) {
                                            fatal_die = Some(format!("Error #{number}: {message}"));
                                            let _ = evt_tx.send(WsEvent::ServerCmd(cmd));
                                            break;
                                        }
                                        if FATAL_ERRORS.contains(&number) {
                                            let _ = evt_tx.send(WsEvent::ServerCmd(cmd));
                                            break;
                                        }
                                    }
                                    let _ = evt_tx.send(WsEvent::ServerCmd(cmd));
                                }
                                Err(e) => {
                                    debug!("Frame decode warning: {e}");
                                }
                            }
                        }
                        Some(Ok(WsMessage::Ping(payload))) => {
                            let _ = write.send(WsMessage::Pong(payload)).await;
                        }
                        Some(Ok(WsMessage::Close(_))) | None => {
                            break;
                        }
                        Some(Err(e)) => {
                            let _ = evt_tx.send(WsEvent::TransportError(format!("WS read error: {e}")));
                            break;
                        }
                        _ => {}
                    }
                }
            }
        }

        if clean_disconnect {
            let _ = evt_tx.send(WsEvent::StatusChanged(ConnectionStatus::Disconnected));
            return;
        }
        if let Some(msg) = fatal_die {
            let _ = evt_tx.send(WsEvent::StatusChanged(ConnectionStatus::FatalError(msg)));
            return;
        }
        attempt += 1;
    }
}

/// Move the element matching `is_from` to just before or just after the element matching `is_to`.
/// Returns `true` if the slice order actually changed.
fn move_item_relative<T>(
    items: &mut Vec<T>,
    is_from: impl Fn(&T) -> bool,
    is_to: impl Fn(&T) -> bool,
    insert_after: bool,
) -> bool {
    let Some(from_idx) = items.iter().position(&is_from) else {
        return false;
    };
    let Some(to_idx) = items.iter().position(&is_to) else {
        return false;
    };
    if from_idx == to_idx {
        return false;
    }
    let item = items.remove(from_idx);
    // Re-locate target after removal so indices are always exact
    let Some(new_to_idx) = items.iter().position(&is_to) else {
        items.insert(from_idx.min(items.len()), item);
        return false;
    };
    let insert_idx = if insert_after {
        (new_to_idx + 1).min(items.len())
    } else {
        new_to_idx
    };
    items.insert(insert_idx, item);
    insert_idx != from_idx
}

/// Build an updated persisted order list: all currently open IDs in their exact new order,
/// followed by any previously remembered (currently closed) IDs so reopening them keeps their order.
fn merge_saved_order(current_open: &[String], previous: &[String], cap: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(current_open.len() + previous.len());
    let mut seen: HashSet<String> = HashSet::new();
    for id in current_open {
        let low = id.to_lowercase();
        if seen.insert(low.clone()) {
            out.push(low);
        }
    }
    for id in previous {
        let low = id.to_lowercase();
        if seen.insert(low.clone()) {
            out.push(low);
        }
    }
    out.truncate(cap);
    out
}

#[cfg(test)]
mod order_tests {
    use super::*;

    #[test]
    fn test_move_item_relative_up_and_down() {
        let mut v = vec!["a", "b", "c", "d"];
        // Drag "d" before "b" -> ["a", "d", "b", "c"]
        assert!(move_item_relative(&mut v, |x| *x == "d", |x| *x == "b", false));
        assert_eq!(v, vec!["a", "d", "b", "c"]);

        // Drag "a" after "b" -> ["d", "b", "a", "c"]
        assert!(move_item_relative(&mut v, |x| *x == "a", |x| *x == "b", true));
        assert_eq!(v, vec!["d", "b", "a", "c"]);

        // Drag "b" after "d" is a no-op (already right after "d")
        assert!(!move_item_relative(&mut v, |x| *x == "b", |x| *x == "d", true));
        assert_eq!(v, vec!["d", "b", "a", "c"]);
    }

    #[test]
    fn test_merge_saved_order_preserves_closed_items() {
        let cur = vec!["c".to_string(), "a".to_string()];
        let prev = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        let merged = merge_saved_order(&cur, &prev, 10);
        assert_eq!(merged, vec!["c", "a", "b"]);
    }
}
