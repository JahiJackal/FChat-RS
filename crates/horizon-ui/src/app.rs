use crate::audio;
use crate::bbcode_render::{
    clear_hovered_character, extract_urls, get_hovered_character, intercept_bbcode_url_paste,
    mark_hovered_character, render_bbcode, render_dm_media_embeds, render_hover_media_preview,
    wrap_selection_with_bbcode, BBCodeAction, BBCodeRenderCtx,
};
use crate::fonts::{apply_fonts, bold_font_family, discover_system_fonts};
use crate::icons::{
    header_icon_button, icon_text_button, paint_icon, toolbar_glyph_button, toolbar_icon_button,
    IconKind,
};
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::{render_modals, ActiveModal, ModalAction, ModalStates};
use crate::theme::{gender_marker, status_glyph, ThemePalette};
use crate::uploader::{self, ImageUploadManager, UploadPhase};
use chrono::Local;
use std::sync::atomic::Ordering;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_bbcode::{truncate_bbcode_safe, BBCodeColor, BBCodeParser};
use fchat_core::{
    ChatMessage, ChatSession, ConnectionStatus, ConversationKind, GlobalAdCoordinator,
    UnreadState, CONSOLE_KEY,
};
use fchat_protocol::{
    extract_horizon_name_color, extract_safe_horizon_portrait_url, ApiClient, ChannelMode,
    ChannelRank, CharacterProfile, ClientCommand, EIconIndexData, Gender, MappingList, Status,
    TypingStatus, DEFAULT_WS_URL,
};
use fchat_storage::{
    default_data_dir, detect_horizon_data_dirs, import_horizon_backup, inspect_horizon_backup,
    BackupImportOptions, BackupImportReport, BackupInspection, ChannelGroup, ChatLayoutMode,
    GeneralSettings, LogMessageType, LogStore, SettingsStore,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use uuid::Uuid;

const MAX_TABS: usize = 3;
/// Automatically refresh the eicon index via incremental deltas every hour (matching Horizon).
const EICON_REFRESH_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// Retry interval when an automatic eicon sync fails (e.g. offline at launch).
const EICON_RETRY_INTERVAL_EMPTY: Duration = Duration::from_secs(60);
const EICON_RETRY_INTERVAL_CACHED: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MemberSortMode {
    Normal,
    Status,
    Gender,
}

enum BgResult {
    LoginOk {
        tab_id: usize,
        account: String,
        password: String,
        host: String,
        characters: Vec<(String, u64)>,
        default_character: Option<String>,
    },
    LoginErr {
        tab_id: usize,
        error: String,
    },
    ProfileOk(CharacterProfile),
    ProfileErr {
        name: String,
        error: String,
    },
    MemoOk {
        name: String,
        target_id: u64,
        note: String,
    },
    MemoErr {
        name: String,
        error: String,
    },
    MappingsOk(MappingList),
    EIconIndexOk(EIconIndexData),
    EIconIndexErr,
    ReportSubmitted {
        tab_id: usize,
        log_id: Option<u64>,
        report_text: String,
        channel: String,
    },
    PickedBackupFile(PathBuf),
    PickedLogDir(PathBuf),
    PickedFontFile(PathBuf),
    PickedSxcuFile(PathBuf),
    PickedImageToUpload {
        conv_key: String,
        path: PathBuf,
    },
    BackupInspected(Result<BackupInspection, String>),
    BackupImported {
        result: Result<BackupImportReport, String>,
        updated_general: GeneralSettings,
    },
    FriendActionResult {
        target_name: String,
        removed: bool,
        result: Result<(), String>,
    },
}

struct LoginForm {
    account: String,
    password: String,
    host: String,
    save_login: bool,
    auto_login: bool,
    logging_in: bool,
    error: Option<String>,
}

struct CharacterSelectState {
    account: String,
    password: String,
    host: String,
    characters: Vec<(String, u64)>,
    default_character: Option<String>,
    filter: String,
    selected: Option<String>,
    error: Option<String>,
}

enum TabMode {
    Login(LoginForm),
    CharacterSelect(CharacterSelectState),
    Connected(Box<ChatSession>),
}

struct AppTab {
    id: usize,
    mode: TabMode,
}

impl AppTab {
    fn title(&self) -> String {
        match &self.mode {
            TabMode::Login(_) => "New Tab".into(),
            TabMode::CharacterSelect(s) => format!("Select ({})", s.account),
            TabMode::Connected(sess) => sess.own_character.clone(),
        }
    }

    fn connected_character(&self) -> Option<&str> {
        match &self.mode {
            TabMode::Connected(s) => Some(&s.own_character),
            _ => None,
        }
    }

    fn unread_mentions(&self) -> usize {
        match &self.mode {
            TabMode::Connected(s) => s.total_unread_mentions(),
            _ => 0,
        }
    }

    fn has_unread(&self) -> bool {
        match &self.mode {
            TabMode::Connected(s) => s.has_any_unread(),
            _ => false,
        }
    }
}

pub struct HorizonApp {
    rt: tokio::runtime::Runtime,
    api: ApiClient,
    settings_store: SettingsStore,
    log_store: LogStore,
    general: GeneralSettings,
    ad_coordinator: GlobalAdCoordinator,
    images: ImageCache,
    uploader: ImageUploadManager,

    tabs: Vec<AppTab>,
    active_tab_idx: usize,
    next_tab_id: usize,

    // UI transient state
    modals: ModalStates,
    show_bbcode_toolbar: bool,
    show_bbcode_preview: bool,
    show_color_picker: bool,
    color_picker_buffer: String,
    show_find_bar: bool,
    find_query: String,
    right_tab: usize, // 0=Friends, 1=Members/Profile/AllFriends
    member_filter: String,
    member_sort: MemberSortMode,
    member_filter_statuses: HashSet<Status>,
    member_filter_genders: HashSet<Gender>,
    show_member_filter_panel: bool,
    new_group_name: String,
    show_new_group_input: bool,
    expanded_ads: HashSet<u64>,
    revealed_spoilers: HashSet<String>,
    collapsed_embeds: HashSet<String>,

    // Shared caches
    profiles: HashMap<String, CharacterProfile>,
    loading_profiles: HashSet<String>,
    auto_fetched_profiles: HashSet<String>,
    memos: HashMap<String, (u64, String)>,
    loading_memos: HashSet<String>,
    mappings: Option<MappingList>,
    eicon_index: Vec<String>,
    eicon_as_of: i64,
    eicon_syncing: bool,
    eicon_next_sync: Option<Instant>,

    bg_tx: mpsc::UnboundedSender<BgResult>,
    bg_rx: mpsc::UnboundedReceiver<BgResult>,
    egui_ctx: egui::Context,
    auto_login_triggered: bool,
    last_theme: Option<(fchat_storage::ThemeKind, u32)>,
    last_font_path: Option<Option<PathBuf>>,
    last_saved_general_json: String,
    ime_preedit_active: bool,
}

impl HorizonApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let data_dir = default_data_dir();
        let settings_store = SettingsStore::new(data_dir.clone());
        let general = settings_store.load_general();
        let log_root = general
            .custom_log_dir
            .clone()
            .unwrap_or_else(|| data_dir.clone());
        let log_store = LogStore::new(log_root);
        let api = ApiClient::new();
        let images = ImageCache::new(
            api.http().clone(),
            rt.handle().clone(),
            data_dir.join("cache"),
        );
        let (bg_tx, bg_rx) = mpsc::unbounded_channel();

        let saved_pw = if general.save_login && !general.account.is_empty() {
            settings_store
                .load_password(&general.account)
                .unwrap_or_default()
        } else {
            String::new()
        };

        let initial_tab = AppTab {
            id: 1,
            mode: TabMode::Login(LoginForm {
                account: general.account.clone(),
                password: saved_pw,
                host: if general.host.is_empty() {
                    DEFAULT_WS_URL.to_string()
                } else {
                    general.host.clone()
                },
                save_login: general.save_login,
                auto_login: general.auto_login,
                logging_in: false,
                error: None,
            }),
        };

        // Register bundled fonts (including the `bold` family) and theme BEFORE Frame 0 begins
        let init_font_err = match apply_fonts(&cc.egui_ctx, general.custom_font_path.as_deref()) {
            Ok(()) => None,
            Err(e) => {
                let _ = apply_fonts(&cc.egui_ctx, None);
                Some(e)
            }
        };
        let init_theme_key = (general.theme, (general.font_size * 10.0) as u32);
        ThemePalette::for_theme(general.theme).apply_to_egui(&cc.egui_ctx, general.font_size);
        let init_font_path = general.custom_font_path.clone();

        let (cached_eicon_as_of, cached_eicons) =
            settings_store.load_eicon_cache().unwrap_or((0, Vec::new()));
        let initial_general_json = serde_json::to_string(&general).unwrap_or_default();
        let mut modals = ModalStates::default();
        modals.font_error = init_font_err;
        let mut app = Self {
            rt,
            api,
            settings_store,
            log_store,
            general,
            ad_coordinator: GlobalAdCoordinator::new(),
            images,
            uploader: ImageUploadManager::new(),
            tabs: vec![initial_tab],
            active_tab_idx: 0,
            next_tab_id: 2,
            modals,
            show_bbcode_toolbar: true,
            show_bbcode_preview: false,
            show_color_picker: false,
            color_picker_buffer: String::new(),
            show_find_bar: false,
            find_query: String::new(),
            right_tab: 1,
            member_filter: String::new(),
            member_sort: MemberSortMode::Normal,
            member_filter_statuses: HashSet::new(),
            member_filter_genders: HashSet::new(),
            show_member_filter_panel: false,
            new_group_name: String::new(),
            show_new_group_input: false,
            expanded_ads: HashSet::new(),
            revealed_spoilers: HashSet::new(),
            collapsed_embeds: HashSet::new(),
            profiles: HashMap::new(),
            loading_profiles: HashSet::new(),
            auto_fetched_profiles: HashSet::new(),
            memos: HashMap::new(),
            loading_memos: HashSet::new(),
            mappings: None,
            eicon_index: cached_eicons,
            eicon_as_of: cached_eicon_as_of,
            eicon_syncing: false,
            eicon_next_sync: None,
            bg_tx,
            bg_rx,
            egui_ctx: cc.egui_ctx.clone(),
            auto_login_triggered: false,
            last_theme: Some(init_theme_key),
            last_font_path: Some(init_font_path),
            last_saved_general_json: initial_general_json,
            ime_preedit_active: false,
        };

        // Pre-fetch F-List mapping list and sync eicon index automatically in background
        app.fetch_mappings();
        app.sync_eicon_index();
        app
    }

    fn spawn_new_tab(&mut self) {
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        let pw = if self.general.save_login && !self.general.account.is_empty() {
            self.settings_store
                .load_password(&self.general.account)
                .unwrap_or_default()
        } else {
            String::new()
        };
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        self.tabs.push(AppTab {
            id,
            mode: TabMode::Login(LoginForm {
                account: self.general.account.clone(),
                password: pw,
                host: if self.general.host.is_empty() {
                    DEFAULT_WS_URL.to_string()
                } else {
                    self.general.host.clone()
                },
                save_login: self.general.save_login,
                auto_login: self.general.auto_login,
                logging_in: false,
                error: None,
            }),
        });
        self.active_tab_idx = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        if let TabMode::Connected(mut sess) = std::mem::replace(
            &mut self.tabs[idx].mode,
            TabMode::Login(LoginForm {
                account: String::new(),
                password: String::new(),
                host: DEFAULT_WS_URL.into(),
                save_login: false,
                auto_login: false,
                logging_in: false,
                error: None,
            }),
        ) {
            sess.disconnect();
        }
        self.tabs.remove(idx);
        if self.tabs.is_empty() {
            self.spawn_new_tab();
        } else if self.active_tab_idx >= self.tabs.len() {
            self.active_tab_idx = self.tabs.len() - 1;
        }
    }

    fn start_login(&mut self, tab_idx: usize) {
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let tab_id = tab.id;
        let (account, password, host, save_login, auto_login) = match &mut tab.mode {
            TabMode::Login(form) => {
                if form.logging_in {
                    return;
                }
                let acc = form.account.trim().to_string();
                let pw = form.password.clone();
                if acc.is_empty() || pw.is_empty() {
                    form.error = Some("Please enter both your F-List account and password.".into());
                    return;
                }
                form.logging_in = true;
                form.error = None;
                (acc, pw, form.host.trim().to_string(), form.save_login, form.auto_login)
            }
            _ => return,
        };

        self.general.account = account.clone();
        self.general.host = host.clone();
        self.general.save_login = save_login;
        self.general.auto_login = auto_login;
        self.settings_store.save_general(&self.general);
        if save_login {
            self.settings_store.save_password(&account, &password);
        } else {
            self.settings_store.clear_password(&account);
        }

        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            match api.get_ticket(&account, &password, None).await {
                Ok(res) => {
                    let mut chars: Vec<(String, u64)> = res.characters.into_iter().collect();
                    chars.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
                    let _ = tx.send(BgResult::LoginOk {
                        tab_id,
                        account,
                        password,
                        host,
                        characters: chars,
                        default_character: res.default_character,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgResult::LoginErr {
                        tab_id,
                        error: e.to_string(),
                    });
                }
            }
        });
    }

    fn connect_character(&mut self, tab_idx: usize, char_name: String) {
        // Prevent duplicate logins of the same character across tabs
        if self
            .tabs
            .iter()
            .filter_map(|t| t.connected_character())
            .any(|c| c.eq_ignore_ascii_case(&char_name))
        {
            if let Some(TabMode::CharacterSelect(s)) = self.tabs.get_mut(tab_idx).map(|t| &mut t.mode) {
                s.error = Some(format!("{char_name} is already connected in another tab."));
            }
            return;
        }
        let Some(tab) = self.tabs.get_mut(tab_idx) else {
            return;
        };
        let (account, password, host) = match &tab.mode {
            TabMode::CharacterSelect(s) => (s.account.clone(), s.password.clone(), s.host.clone()),
            _ => return,
        };
        let own_char = char_name.clone();
        let mut session = ChatSession::new(
            account,
            password,
            char_name,
            host,
            self.log_store.clone(),
            self.settings_store.clone(),
            self.ad_coordinator.clone(),
        );
        session.connect(self.rt.handle(), self.api.clone());
        tab.mode = TabMode::Connected(Box::new(session));
        // Fetch own profile immediately to apply any Horizon/Rising Portrait override
        self.auto_fetched_profiles.insert(own_char.to_lowercase());
        self.fetch_profile(own_char);
    }

    fn fetch_mappings(&mut self) {
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        self.rt.spawn(async move {
            if let Ok(map) = api.get_mapping_list().await {
                let _ = tx.send(BgResult::MappingsOk(map));
            }
        });
    }

    fn sync_eicon_index(&mut self) {
        if self.eicon_syncing {
            return;
        }
        self.eicon_syncing = true;
        let api = self.api.clone();
        let store = self.settings_store.clone();
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        let existing = self.eicon_index.clone();
        let since_ts = self.eicon_as_of;
        self.rt.spawn(async move {
            match api.sync_eicon_index(existing, since_ts).await {
                Ok(data) => {
                    store.save_eicon_cache(data.as_of, &data.names);
                    let _ = tx.send(BgResult::EIconIndexOk(data));
                }
                Err(e) => {
                    tracing::warn!("Failed to sync eicon index: {e}");
                    let _ = tx.send(BgResult::EIconIndexErr);
                }
            }
            ctx.request_repaint();
        });
    }

    fn fetch_profile(&mut self, name: String) {
        let low = name.to_lowercase();
        if self.loading_profiles.contains(&low) {
            return;
        }
        let creds = self.active_credentials();
        let Some((account, password)) = creds else {
            return;
        };
        self.loading_profiles.insert(low);
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        self.rt.spawn(async move {
            match api.get_character_profile(&account, &password, &name).await {
                Ok(prof) => {
                    let _ = tx.send(BgResult::ProfileOk(prof));
                }
                Err(e) => {
                    let _ = tx.send(BgResult::ProfileErr {
                        name,
                        error: e.to_string(),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    fn fetch_memo(&mut self, name: String) {
        let low = name.to_lowercase();
        if self.loading_memos.contains(&low) {
            return;
        }
        let Some((account, password)) = self.active_credentials() else {
            return;
        };
        self.loading_memos.insert(low);
        let api = self.api.clone();
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        self.rt.spawn(async move {
            match api.get_memo(&account, &password, &name).await {
                Ok((target_id, note)) => {
                    let _ = tx.send(BgResult::MemoOk {
                        name,
                        target_id,
                        note,
                    });
                }
                Err(e) => {
                    let _ = tx.send(BgResult::MemoErr {
                        name,
                        error: e.to_string(),
                    });
                }
            }
            ctx.request_repaint();
        });
    }

    fn open_profile_modal(&mut self, name: String) {
        if self.modals.profile_history.is_empty()
            || self.modals.profile_history.get(self.modals.profile_history_idx) != Some(&name)
        {
            if self.modals.profile_history_idx + 1 < self.modals.profile_history.len() {
                self.modals
                    .profile_history
                    .truncate(self.modals.profile_history_idx + 1);
            }
            self.modals.profile_history.push(name.clone());
            if self.modals.profile_history.len() > 30 {
                self.modals.profile_history.remove(0);
            }
            self.modals.profile_history_idx = self.modals.profile_history.len().saturating_sub(1);
        }
        self.modals.profile_target = name.clone();
        self.modals.profile_tab = 0;
        self.modals.active = ActiveModal::ProfileViewer;
        if !self.profiles.contains_key(&name.to_lowercase()) {
            self.fetch_profile(name);
        }
    }

    fn active_credentials(&self) -> Option<(String, String)> {
        if let Some(tab) = self.tabs.get(self.active_tab_idx) {
            match &tab.mode {
                TabMode::Connected(s) => return Some((s.account.clone(), s.password.clone())),
                TabMode::CharacterSelect(s) => return Some((s.account.clone(), s.password.clone())),
                TabMode::Login(_) => {}
            }
        }
        for tab in &self.tabs {
            if let TabMode::Connected(s) = &tab.mode {
                return Some((s.account.clone(), s.password.clone()));
            }
        }
        None
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        let mut any = false;
        while let Ok(msg) = self.bg_rx.try_recv() {
            any = true;
            match msg {
                BgResult::LoginOk {
                    tab_id,
                    account,
                    password,
                    host,
                    characters,
                    default_character,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        let selected = default_character
                            .clone()
                            .or_else(|| characters.first().map(|(n, _)| n.clone()));
                        tab.mode = TabMode::CharacterSelect(CharacterSelectState {
                            account,
                            password,
                            host,
                            characters,
                            default_character,
                            filter: String::new(),
                            selected,
                            error: None,
                        });
                    }
                }
                BgResult::LoginErr { tab_id, error } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if let TabMode::Login(form) = &mut tab.mode {
                            form.logging_in = false;
                            form.error = Some(error);
                        }
                    }
                }
                BgResult::ProfileOk(prof) => {
                    let low = prof.name.to_lowercase();
                    self.loading_profiles.remove(&low);
                    let portrait = extract_safe_horizon_portrait_url(&prof.description);
                    self.images.set_portrait_override(&prof.name, portrait);
                    let custom_color = extract_horizon_name_color(&prof.description);
                    self.images.set_name_color_override(&prof.name, custom_color);
                    if prof.id > 0 {
                        self.memos.insert(
                            low.clone(),
                            (prof.id, prof.memo.clone().unwrap_or_default()),
                        );
                    }
                    self.profiles.insert(low, prof);
                }
                BgResult::ProfileErr { name, error } => {
                    tracing::warn!("Failed to load profile for {name}: {error}");
                    self.loading_profiles.remove(&name.to_lowercase());
                }
                BgResult::MemoOk {
                    name,
                    target_id,
                    note,
                } => {
                    let low = name.to_lowercase();
                    self.loading_memos.remove(&low);
                    if self.modals.memo_target.eq_ignore_ascii_case(&name) {
                        self.modals.memo_error = None;
                    }
                    self.memos.insert(low.clone(), (target_id, note.clone()));
                    if let Some(prof) = self.profiles.get_mut(&low) {
                        prof.memo = if note.is_empty() { None } else { Some(note) };
                    }
                }
                BgResult::MemoErr { name, error } => {
                    tracing::warn!("Failed to load memo for {name}: {error}");
                    self.loading_memos.remove(&name.to_lowercase());
                    if self.modals.memo_target.eq_ignore_ascii_case(&name) {
                        self.modals.memo_error = Some(error);
                    }
                }
                BgResult::MappingsOk(map) => {
                    self.mappings = Some(map);
                }
                BgResult::EIconIndexOk(data) => {
                    self.eicon_index = data.names;
                    self.eicon_as_of = data.as_of;
                    self.eicon_syncing = false;
                    self.eicon_next_sync = Some(Instant::now() + EICON_REFRESH_INTERVAL);
                }
                BgResult::EIconIndexErr => {
                    self.eicon_syncing = false;
                    let retry = if self.eicon_index.is_empty() {
                        EICON_RETRY_INTERVAL_EMPTY
                    } else {
                        EICON_RETRY_INTERVAL_CACHED
                    };
                    self.eicon_next_sync = Some(Instant::now() + retry);
                }
                BgResult::ReportSubmitted {
                    tab_id,
                    log_id,
                    report_text,
                    channel,
                } => {
                    if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == tab_id) {
                        if let TabMode::Connected(sess) = &mut tab.mode {
                            if let Some(lid) = log_id {
                                sess.send_protocol(ClientCommand::SfcReport {
                                    report: report_text,
                                    tab: Some(channel),
                                    logid: lid,
                                });
                            }
                        }
                    }
                }
                BgResult::PickedBackupFile(path) => {
                    self.modals.backup_path_input = path.to_string_lossy().into_owned();
                    self.modals.backup_report = None;
                    self.modals.backup_error = None;
                    self.inspect_backup_path(ctx, path);
                }
                BgResult::PickedLogDir(path) => {
                    self.modals.custom_log_dir_buf = path.to_string_lossy().into_owned();
                }
                BgResult::PickedFontFile(path) => {
                    self.general.custom_font_path = Some(path);
                }
                BgResult::PickedSxcuFile(path) => {
                    match std::fs::read_to_string(&path) {
                        Ok(raw) => match uploader::parse_sxcu(&raw) {
                            Ok(cfg) => {
                                let name = cfg.display_name();
                                let up = &mut self.general.image_uploader;
                                up.sharex_uploaders
                                    .retain(|u| !u.display_name().eq_ignore_ascii_case(&name));
                                up.sharex_uploaders.push(cfg);
                                up.active_provider = format!("sharex:{name}");
                                self.modals.sxcu_status =
                                    Some((format!("Imported ShareX uploader '{name}'."), false));
                            }
                            Err(err) => {
                                self.modals.sxcu_status = Some((err, true));
                            }
                        },
                        Err(e) => {
                            self.modals.sxcu_status =
                                Some((format!("Could not read file: {e}"), true));
                        }
                    }
                }
                BgResult::PickedImageToUpload { conv_key, path } => {
                    if let Ok(bytes) = std::fs::read(&path) {
                        let fname = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("image.png")
                            .to_string();
                        self.uploader.start_upload(
                            self.rt.handle(),
                            ctx.clone(),
                            conv_key,
                            fname,
                            bytes,
                            self.general.image_uploader.clone(),
                        );
                    }
                }
                BgResult::BackupInspected(res) => match res {
                    Ok(insp) => {
                        let opts = BackupImportOptions::all_from_inspection(&insp);
                        self.modals.backup_inspection = Some(insp);
                        self.modals.backup_options = Some(opts);
                        self.modals.backup_error = None;
                    }
                    Err(err) => {
                        self.modals.backup_inspection = None;
                        self.modals.backup_options = None;
                        self.modals.backup_error = Some(err);
                    }
                },
                BgResult::BackupImported {
                    result,
                    updated_general,
                } => {
                    self.modals.backup_in_progress = false;
                    match result {
                        Ok(rep) => {
                            if rep.general_settings_imported {
                                self.general = updated_general;
                            }
                            self.modals.backup_report = Some(rep);
                            self.modals.backup_error = None;
                            // Refresh LogViewer cache so newly imported logs appear immediately
                            self.modals.log_loaded_key.clear();
                            // Reload active character settings in any connected tabs
                            for tab in &mut self.tabs {
                                if let TabMode::Connected(sess) = &mut tab.mode {
                                    sess.char_settings =
                                        self.settings_store.load_character(&sess.own_character);
                                }
                            }
                        }
                        Err(err) => {
                            self.modals.backup_error = Some(err);
                        }
                    }
                }
                BgResult::FriendActionResult {
                    target_name,
                    removed,
                    result,
                } => {
                    let low = target_name.to_lowercase();
                    match result {
                        Ok(()) => {
                            if removed {
                                for tab in &mut self.tabs {
                                    if let TabMode::Connected(sess) = &mut tab.mode {
                                        if let Some(ch) = sess.characters.get_mut(&low) {
                                            ch.is_character_friend = false;
                                        }
                                        sess.character_friend_list
                                            .retain(|f| !f.eq_ignore_ascii_case(&target_name));
                                    }
                                }
                                self.modals.profile_friend_status =
                                    Some((low, format!("Removed {target_name} from friends."), false));
                            } else {
                                self.modals.profile_friend_status =
                                    Some((low, format!("Friend request sent to {target_name}!"), false));
                            }
                        }
                        Err(err) => {
                            self.modals.profile_friend_status = Some((low, err, true));
                        }
                    }
                }
            }
        }
        if any {
            ctx.request_repaint();
        }
    }

    fn execute_modal_actions(&mut self, ctx: &egui::Context, actions: Vec<ModalAction>) {
        for act in actions {
            match act {
                ModalAction::FetchProfile(name) => self.fetch_profile(name),
                ModalAction::FetchMemo(name) => self.fetch_memo(name),
                ModalAction::OpenProfile(name) => self.open_profile_modal(name),
                ModalAction::OpenUserMenu(name) => {
                    self.modals.user_menu_target = name;
                    self.modals.user_menu_pos = ctx
                        .pointer_interact_pos()
                        .or_else(|| ctx.pointer_latest_pos());
                    self.modals.user_menu_opened_frame = ctx.cumulative_pass_nr();
                    self.modals.active = ActiveModal::UserMenu;
                }
                ModalAction::JoinChannel(ch) => {
                    if let Some(TabMode::Connected(sess)) =
                        self.tabs.get_mut(self.active_tab_idx).map(|t| &mut t.mode)
                    {
                        sess.send_protocol(ClientCommand::Jch { channel: ch });
                    }
                }
                ModalAction::OpenUrl(url) => {
                    let _ = open::that(url);
                }
                ModalAction::OpenMediaLightbox(url) => {
                    self.modals.media_lightbox_url = Some(url);
                    self.modals.media_lightbox_zoom = None;
                }
                ModalAction::SaveGeneralSettings => {
                    self.settings_store.save_general(&self.general);
                    let new_log_root = self
                        .general
                        .custom_log_dir
                        .clone()
                        .unwrap_or_else(default_data_dir);
                    self.log_store = LogStore::new(new_log_root);
                    self.modals.log_loaded_key.clear();
                }
                ModalAction::PickBackupFile => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Choose Horizon Backup Archive (.zip)")
                            .add_filter("Horizon Backup ZIP", &["zip"])
                            .pick_file()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedBackupFile(file.path().to_path_buf()));
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::PickLogDir => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(folder) = rfd::AsyncFileDialog::new()
                            .set_title("Choose Horizon Log Directory")
                            .pick_folder()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedLogDir(folder.path().to_path_buf()));
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::PickFontFile => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Choose UI Font (.ttf / .otf)")
                            .add_filter("Fonts", &["ttf", "otf"])
                            .pick_file()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedFontFile(file.path().to_path_buf()));
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::PickSxcuFile => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Import ShareX Custom Uploader (.sxcu)")
                            .add_filter("ShareX Custom Uploader", &["sxcu", "json"])
                            .pick_file()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedSxcuFile(file.path().to_path_buf()));
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::TestImageUploader(provider_override) => {
                    self.modals.uploader_test_busy = true;
                    self.modals.uploader_test_result = None;
                    self.uploader.start_test_upload(
                        self.rt.handle(),
                        ctx.clone(),
                        self.general.image_uploader.clone(),
                        provider_override,
                    );
                }
                ModalAction::PickImageToUpload(conv_key) => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Upload Image to Conversation")
                            .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                            .pick_file()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedImageToUpload {
                                conv_key,
                                path: file.path().to_path_buf(),
                            });
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::InspectBackup(path) => {
                    self.modals.backup_report = None;
                    self.modals.backup_error = None;
                    self.inspect_backup_path(ctx, path);
                }
                ModalAction::RunBackupImport { path, options } => {
                    self.modals.backup_in_progress = true;
                    self.modals.backup_error = None;
                    self.modals.backup_report = None;
                    let log_store = self.log_store.clone();
                    let settings_store = self.settings_store.clone();
                    let mut general_clone = self.general.clone();
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn_blocking(move || {
                        let result = import_horizon_backup(
                            &path,
                            &options,
                            &log_store,
                            &settings_store,
                            &mut general_clone,
                        )
                        .map_err(|e| e.to_string());
                        let _ = tx.send(BgResult::BackupImported {
                            result,
                            updated_general: general_clone,
                        });
                        ctx.request_repaint();
                    });
                }
                ModalAction::FetchMappings => self.fetch_mappings(),
                ModalAction::InsertIntoInput(snippet) => {
                    if let Some(TabMode::Connected(sess)) =
                        self.tabs.get_mut(self.active_tab_idx).map(|t| &mut t.mode)
                    {
                        sess.active_conversation_mut()
                            .entered_text_mut()
                            .push_str(&snippet);
                    }
                }
                ModalAction::SaveMemo {
                    target_name,
                    target_id,
                    note,
                } => {
                    let low = target_name.to_lowercase();
                    self.memos.insert(low.clone(), (target_id, note.clone()));
                    if let Some(prof) = self.profiles.get_mut(&low) {
                        prof.memo = if note.is_empty() {
                            None
                        } else {
                            Some(note.clone())
                        };
                    }
                    if self.modals.profile_memo_loaded_for == low {
                        self.modals.profile_memo_draft = note.clone();
                    }
                    if self.modals.memo_loaded_for == low {
                        self.modals.memo_draft = note.clone();
                    }
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        self.rt.spawn(async move {
                            let _ = api.save_memo(&account, &password, target_id, &note).await;
                        });
                    }
                }
                ModalAction::ToggleBookmark { name, add } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        self.rt.spawn(async move {
                            let _ = api.set_bookmark(&account, &password, &name, add).await;
                        });
                    }
                }
                ModalAction::SendFriendRequest {
                    target_name,
                    target_id,
                } => {
                    let active_char = self
                        .tabs
                        .get(self.active_tab_idx)
                        .and_then(|t| t.connected_character())
                        .map(String::from);
                    if let (Some((account, password)), Some(own_char)) =
                        (self.active_credentials(), active_char)
                    {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = api
                                .send_friend_request(&account, &password, &own_char, target_id)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(BgResult::FriendActionResult {
                                target_name,
                                removed: false,
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::RemoveFriend {
                    target_name,
                    target_id,
                } => {
                    let active_char = self
                        .tabs
                        .get(self.active_tab_idx)
                        .and_then(|t| t.connected_character())
                        .map(String::from);
                    if let (Some((account, password)), Some(own_char)) =
                        (self.active_credentials(), active_char)
                    {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = api
                                .remove_friend(&account, &password, &own_char, target_id)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(BgResult::FriendActionResult {
                                target_name,
                                removed: true,
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::SubmitReport {
                    character,
                    report_text,
                    channel,
                    report_user,
                } => {
                    if let Some(tab) = self.tabs.get(self.active_tab_idx) {
                        let tab_id = tab.id;
                        if let TabMode::Connected(sess) = &tab.mode {
                            let log_lines: Vec<String> = sess
                                .active_conversation()
                                .visible_messages()
                                .iter()
                                .map(|m| format!("[{}] {}: {}", m.time.format("%H:%M"), m.sender, m.text))
                                .collect();
                            let log_json = serde_json::to_string(&log_lines).unwrap_or_else(|_| "[]".into());
                            let acc = sess.account.clone();
                            let pw = sess.password.clone();
                            let api = self.api.clone();
                            let tx = self.bg_tx.clone();
                            self.rt.spawn(async move {
                                if let Ok(log_id) = api
                                    .submit_report(
                                        &acc,
                                        &pw,
                                        &character,
                                        &report_text,
                                        &log_json,
                                        &channel,
                                        report_user.as_deref(),
                                    )
                                    .await
                                {
                                    let _ = tx.send(BgResult::ReportSubmitted {
                                        tab_id,
                                        log_id,
                                        report_text,
                                        channel,
                                    });
                                }
                            });
                        }
                    }
                }
            }
        }
    }

    fn inspect_backup_path(&self, ctx: &egui::Context, path: PathBuf) {
        let tx = self.bg_tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn_blocking(move || {
            let res = inspect_horizon_backup(&path).map_err(|e| e.to_string());
            let _ = tx.send(BgResult::BackupInspected(res));
            ctx.request_repaint();
        });
    }

    fn open_settings_modal(&mut self) {
        self.modals.hl_words_buf = self.general.highlight_words.join(", ");
        self.modals.hl_users_buf = self.general.highlight_users.join(", ");
        self.modals.disallowed_tags_buf = self.general.disallowed_tags.join(", ");
        self.modals.custom_log_dir_buf = self
            .general
            .custom_log_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.modals.detected_horizon_dirs = detect_horizon_data_dirs();
        if self.modals.system_fonts.is_empty() {
            self.modals.system_fonts = discover_system_fonts();
        }
        self.modals.active = ActiveModal::Settings;
    }

    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        let mut quick_jump = false;
        let mut find_bar = false;
        let mut nav_back = false;
        let mut nav_fwd = false;
        let mut cycle_up = false;
        let mut cycle_down = false;

        ctx.input(|i| {
            if i.modifiers.command && i.key_pressed(egui::Key::T) {
                quick_jump = true;
            }
            if i.modifiers.command && i.key_pressed(egui::Key::F) {
                find_bar = true;
            }
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowLeft) {
                nav_back = true;
            }
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowRight) {
                nav_fwd = true;
            }
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowUp) {
                cycle_up = true;
            }
            if i.modifiers.alt && i.key_pressed(egui::Key::ArrowDown) {
                cycle_down = true;
            }
        });

        if quick_jump && matches!(self.tabs.get(self.active_tab_idx).map(|t| &t.mode), Some(TabMode::Connected(_))) {
            self.modals.quick_jump_query.clear();
            self.modals.quick_jump_focus_req = true;
            self.modals.active = ActiveModal::QuickJump;
        }
        if find_bar {
            self.show_find_bar = !self.show_find_bar;
        }
        if let Some(TabMode::Connected(sess)) = self.tabs.get_mut(self.active_tab_idx).map(|t| &mut t.mode) {
            if nav_back {
                sess.navigate_back();
            }
            if nav_fwd {
                sess.navigate_forward();
            }
            if cycle_up || cycle_down {
                let mut keys = vec![CONSOLE_KEY.to_string()];
                keys.extend(sess.private_convs.iter().map(|c| c.key.clone()));
                keys.extend(sess.channel_convs.iter().map(|c| c.key.clone()));
                if let Some(pos) = keys.iter().position(|k| k == &sess.selected_key) {
                    let next = if cycle_up {
                        if pos == 0 { keys.len() - 1 } else { pos - 1 }
                    } else {
                        (pos + 1) % keys.len()
                    };
                    sess.select_conversation(&keys[next]);
                }
            }
        }
    }
}

impl eframe::App for HorizonApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Workaround for egui 0.31 + winit X11 dead keys (', ", ~, ^, accents):
        // X11 XIM sends `Ime::Commit` without a prior `Ime::Preedit`, which egui's TextEdit
        // silently drops whenever the cursor is not at index 0. Convert orphan commits into
        // normal `Event::Text` so dead keys work reliably everywhere.
        ctx.input_mut(|i| {
            for ev in &mut i.events {
                match ev {
                    egui::Event::Ime(egui::ImeEvent::Preedit(s)) => {
                        self.ime_preedit_active = !s.is_empty();
                    }
                    egui::Event::Ime(egui::ImeEvent::Disabled) => {
                        self.ime_preedit_active = false;
                    }
                    egui::Event::Ime(egui::ImeEvent::Commit(s)) => {
                        if !self.ime_preedit_active {
                            let committed = std::mem::take(s);
                            *ev = egui::Event::Text(committed);
                        } else {
                            self.ime_preedit_active = false;
                        }
                    }
                    _ => {}
                }
            }
        });

        let palette = ThemePalette::for_theme(self.general.theme);
        let theme_key = (self.general.theme, (self.general.font_size * 10.0) as u32);
        if self.last_theme != Some(theme_key) {
            palette.apply_to_egui(ctx, self.general.font_size);
            self.last_theme = Some(theme_key);
        }
        if self.last_font_path.as_ref() != Some(&self.general.custom_font_path) {
            match apply_fonts(ctx, self.general.custom_font_path.as_deref()) {
                Ok(()) => self.modals.font_error = None,
                Err(e) => self.modals.font_error = Some(e),
            }
            self.last_font_path = Some(self.general.custom_font_path.clone());
        }

        // Auto-login on first frame if configured
        if !self.auto_login_triggered {
            self.auto_login_triggered = true;
            if self.general.auto_login && self.general.save_login && !self.general.account.is_empty() {
                if let Some(TabMode::Login(f)) = self.tabs.first().map(|t| &t.mode) {
                    if !f.password.is_empty() {
                        self.start_login(0);
                    }
                }
            }
        }

        // Poll async media, background API tasks, periodic eicon refresh, and all active character sessions
        self.images
            .set_show_horizon_portraits(self.general.show_horizon_portraits);
        self.images
            .set_show_horizon_name_colors(self.general.show_horizon_name_colors);
        self.images.poll(ctx);
        self.poll_background(ctx);
        // Poll active image uploads and insert completed links into target conversations
        let completed_uploads = self.uploader.poll();
        self.modals.uploader_test_busy = self.uploader.has_active_test();
        if let Some(res) = self.uploader.last_test_result.take() {
            self.modals.uploader_test_result = Some(res);
        }
        for done in completed_uploads {
            let snippet = if done.wrap_in_url_tag {
                format!("[url={}]Image[/url]", done.url)
            } else {
                done.url
            };
            let mut inserted = false;
            if let Some(TabMode::Connected(sess)) =
                self.tabs.get_mut(self.active_tab_idx).map(|t| &mut t.mode)
            {
                if let Some(conv) = sess.conversation_mut(&done.target_conv_key) {
                    let buf = conv.entered_text_mut();
                    if !buf.is_empty() && !buf.ends_with(char::is_whitespace) {
                        buf.push(' ');
                    }
                    buf.push_str(&snippet);
                    inserted = true;
                }
            }
            if !inserted {
                for tab in &mut self.tabs {
                    if let TabMode::Connected(sess) = &mut tab.mode {
                        if let Some(conv) = sess.conversation_mut(&done.target_conv_key) {
                            let buf = conv.entered_text_mut();
                            if !buf.is_empty() && !buf.ends_with(char::is_whitespace) {
                                buf.push(' ');
                            }
                            buf.push_str(&snippet);
                            break;
                        }
                    }
                }
            }
        }
        // Auto-fetch active DM partner's profile once per session so their Horizon Portrait & memo appear automatically
        if let Some(TabMode::Connected(sess)) = self.tabs.get(self.active_tab_idx).map(|t| &t.mode)
        {
            if let Some(partner) = sess.active_conversation().partner.clone() {
                let low = partner.to_lowercase();
                if !self.profiles.contains_key(&low)
                    && !self.loading_profiles.contains(&low)
                    && self.auto_fetched_profiles.insert(low)
                {
                    self.fetch_profile(partner);
                }
            }
        }
        if !self.eicon_syncing {
            if let Some(next) = self.eicon_next_sync {
                if Instant::now() >= next {
                    self.sync_eicon_index();
                }
            }
        }

        let window_focused = ctx.input(|i| i.focused);
        let mut any_connected = false;
        let mut notifications = Vec::new();
        let mut clipboard_out = None;
        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            if let TabMode::Connected(sess) = &mut tab.mode {
                any_connected = true;
                let tab_focused = window_focused && idx == self.active_tab_idx;
                sess.tick(&self.general, tab_focused);
                notifications.extend(sess.pending_notifications.drain(..));
                if let Some(clip) = sess.pending_clipboard.take() {
                    clipboard_out = Some(clip);
                }
            }
        }
        if let Some(clip) = clipboard_out {
            ctx.copy_text(clip);
        }
        for notif in &notifications {
            audio::dispatch_notification(notif, &self.general);
        }
        if any_connected {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        self.handle_global_shortcuts(ctx);

        // Top Multi-Character Tab Bar (matches Horizon's Window.vue `#window-tabs`)
        let mut close_tab_req = None;
        let mut open_settings_req = false;
        let mut open_logs_req = false;
        let mut open_import_req = false;
        let mut add_tab_req = false;

        egui::TopBottomPanel::top("horizon_tab_bar")
            .exact_height(38.0)
            .frame(
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .inner_margin(egui::Margin::symmetric(10, 5))
                    .stroke(Stroke::new(1.0_f32, palette.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new("✦ F-Chat RS")
                            .family(bold_font_family())
                            .color(palette.accent_hover),
                    );
                    ui.separator();

                    let tab_h = 26.0_f32;
                    for (idx, tab) in self.tabs.iter().enumerate() {
                        let is_active = idx == self.active_tab_idx;
                        let mentions = tab.unread_mentions();
                        let has_unread = tab.has_unread();
                        let fill = if is_active {
                            palette.accent
                        } else if mentions > 0 {
                            palette.warning
                        } else if has_unread {
                            palette.panel_bg
                        } else {
                            palette.sidebar_bg
                        };

                        egui::Frame::new()
                            .fill(fill)
                            .corner_radius(7.0)
                            .inner_margin(egui::Margin::symmetric(8, 0))
                            .stroke(Stroke::new(
                                1.0_f32,
                                if is_active {
                                    palette.accent_hover
                                } else {
                                    palette.border
                                },
                            ))
                            .show(ui, |ui| {
                                ui.set_height(tab_h);
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if let Some(ch_name) = tab.connected_character() {
                                        if let Some((tex, sz)) =
                                            self.images.get_or_load_avatar(ui.ctx(), ch_name)
                                        {
                                            add_avatar_image(
                                                ui,
                                                &tex,
                                                sz,
                                                18.0,
                                                4.0,
                                                Sense::empty(),
                                            );
                                        }
                                    }
                                    let title = if mentions > 0 {
                                        format!("{} ({mentions})", tab.title())
                                    } else {
                                        tab.title()
                                    };
                                    let text_col = if is_active {
                                        Color32::WHITE
                                    } else if mentions > 0 {
                                        Color32::BLACK
                                    } else {
                                        palette.text_primary
                                    };
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(title)
                                                .family(bold_font_family())
                                                .size(12.5)
                                                .color(text_col),
                                        )
                                        .selectable(false)
                                        .sense(Sense::click()),
                                    );
                                    if resp.clicked() {
                                        self.active_tab_idx = idx;
                                    }
                                    if resp.middle_clicked() {
                                        close_tab_req = Some(idx);
                                    }
                                    let (close_rect, close_resp) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                                    if close_resp.hovered() {
                                        ui.painter().rect_filled(
                                            close_rect,
                                            4.0,
                                            Color32::from_rgba_unmultiplied(0, 0, 0, 55),
                                        );
                                    }
                                    paint_icon(
                                        ui.painter(),
                                        close_rect.center(),
                                        11.0,
                                        IconKind::Close,
                                        text_col,
                                    );
                                    if close_resp.clicked() {
                                        close_tab_req = Some(idx);
                                    }
                                });
                            });
                    }

                    if self.tabs.len() < MAX_TABS {
                        let (plus_rect, plus_resp) =
                            ui.allocate_exact_size(Vec2::splat(tab_h), Sense::click());
                        let plus_resp = plus_resp.on_hover_text("New Character Tab (max 3)");
                        let plus_fill = if plus_resp.hovered() {
                            palette.panel_bg
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect(
                            plus_rect,
                            7.0,
                            plus_fill,
                            Stroke::new(
                                1.0_f32,
                                if plus_resp.hovered() {
                                    palette.accent_hover
                                } else {
                                    palette.border
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        paint_icon(
                            ui.painter(),
                            plus_rect.center(),
                            13.0,
                            IconKind::Plus,
                            if plus_resp.hovered() {
                                palette.text_primary
                            } else {
                                palette.text_muted
                            },
                        );
                        if plus_resp.clicked() {
                            add_tab_req = true;
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_text_button(
                            ui,
                            IconKind::Settings,
                            "Settings",
                            palette.text_muted,
                            palette.panel_bg,
                            palette.text_primary,
                        )
                        .clicked()
                        {
                            open_settings_req = true;
                        }
                        if icon_text_button(
                            ui,
                            IconKind::ScrollLogs,
                            "Logs",
                            palette.text_muted,
                            palette.panel_bg,
                            palette.text_primary,
                        )
                        .clicked()
                        {
                            open_logs_req = true;
                        }
                        if icon_text_button(
                            ui,
                            IconKind::ImportBox,
                            "Import Backup",
                            palette.text_muted,
                            palette.panel_bg,
                            palette.text_primary,
                        )
                        .on_hover_text("Import Horizon .zip Backup")
                        .clicked()
                        {
                            open_import_req = true;
                        }
                    });
                });
            });

        if let Some(idx) = close_tab_req {
            self.close_tab(idx);
        }
        if add_tab_req {
            self.spawn_new_tab();
        }
        if open_settings_req {
            self.open_settings_modal();
        }
        if open_logs_req {
            self.modals.active = ActiveModal::LogViewer;
        }
        if open_import_req {
            self.modals.active = ActiveModal::ImportBackup;
        }

        // Main Body: Login | CharacterSelect | Connected 3-column ChatView
        let active_idx = self.active_tab_idx;
        let is_login = matches!(self.tabs[active_idx].mode, TabMode::Login(_));
        let is_char_select = matches!(self.tabs[active_idx].mode, TabMode::CharacterSelect(_));

        let mut pending_actions: Vec<ModalAction> = Vec::new();
        let mut do_login = false;
        let mut connect_char: Option<String> = None;
        let mut logout_to_chars = false;

        if is_login {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let TabMode::Login(form) = &mut self.tabs[active_idx].mode {
                    ui.vertical_centered(|ui| {
                        ui.add_space(60.0);
                        egui::Frame::new()
                            .fill(palette.panel_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(24))
                            .show(ui, |ui| {
                                ui.set_width(380.0);
                                ui.heading(RichText::new("F-Chat RS — Native F-Chat Client").color(palette.text_primary));
                                ui.label(RichText::new("Sign in with your F-List account").color(palette.text_muted));
                                ui.add_space(12.0);

                                ui.label("Account:");
                                ui.add(egui::TextEdit::singleline(&mut form.account).desired_width(f32::INFINITY));
                                ui.add_space(6.0);

                                ui.label("Password:");
                                let pw_resp = ui.add(
                                    egui::TextEdit::singleline(&mut form.password)
                                        .password(true)
                                        .desired_width(f32::INFINITY),
                                );
                                if pw_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                    do_login = true;
                                }
                                ui.add_space(8.0);

                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut form.save_login, "Save Login");
                                    ui.checkbox(&mut form.auto_login, "Auto-Login");
                                });

                                ui.collapsing("Advanced Server Settings", |ui| {
                                    ui.label("WebSocket Server URL:");
                                    ui.horizontal(|ui| {
                                        ui.add(egui::TextEdit::singleline(&mut form.host).desired_width(270.0));
                                        if ui.button("Reset").clicked() {
                                            form.host = DEFAULT_WS_URL.to_string();
                                        }
                                    });
                                });

                                if let Some(err) = &form.error {
                                    ui.add_space(6.0);
                                    ui.colored_label(palette.danger, err);
                                }

                                ui.add_space(12.0);
                                ui.horizontal(|ui| {
                                    if form.logging_in {
                                        ui.spinner();
                                        ui.label("Authenticating with F-List...");
                                    } else if ui
                                        .add(
                                            egui::Button::new(RichText::new("Sign In").strong().color(Color32::WHITE))
                                                .fill(palette.accent)
                                                .min_size(Vec2::new(120.0, 32.0)),
                                        )
                                        .clicked()
                                    {
                                        do_login = true;
                                    }
                                    if ui.button("📜 Offline Logs").clicked() {
                                        self.modals.active = ActiveModal::LogViewer;
                                    }
                                    if ui.button("📦 Import Backup").clicked() {
                                        self.modals.active = ActiveModal::ImportBackup;
                                    }
                                });
                            });
                    });
                }
            });
        } else if is_char_select {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let TabMode::CharacterSelect(sel) = &mut self.tabs[active_idx].mode {
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.heading(format!(
                            "Select Character — {} ({})",
                            sel.account,
                            sel.characters.len()
                        ));
                        ui.add_space(12.0);
                        ui.add(
                            egui::TextEdit::singleline(&mut sel.filter)
                                .hint_text("Filter characters...")
                                .desired_width(240.0),
                        );
                        if let Some(chosen) = &sel.selected {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("Connect as {chosen}"))
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent),
                                )
                                .clicked()
                            {
                                connect_char = Some(chosen.clone());
                            }
                        }
                        if ui.button("📜 Logs").clicked() {
                            self.modals.active = ActiveModal::LogViewer;
                        }
                    });
                    if let Some(err) = &sel.error {
                        ui.colored_label(palette.danger, err);
                    }
                    ui.add_space(4.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // Order: Default first -> Pinned -> Alphabetical
                    let flt = sel.filter.to_lowercase();
                    let mut ordered = sel.characters.clone();
                    ordered.retain(|(n, _)| flt.is_empty() || n.to_lowercase().contains(&flt));
                    ordered.sort_by(|(a, _), (b, _)| {
                        let a_def = sel.default_character.as_deref() == Some(a.as_str());
                        let b_def = sel.default_character.as_deref() == Some(b.as_str());
                        let a_pin = self.general.pinned_characters.iter().any(|p| p == a);
                        let b_pin = self.general.pinned_characters.iter().any(|p| p == b);
                        b_def
                            .cmp(&a_def)
                            .then_with(|| b_pin.cmp(&a_pin))
                            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
                    });

                    let card_outer_w = 114.0_f32;
                    let card_outer_h = 118.0_f32;
                    let gap = 8.0_f32;
                    let avail_w = (ui.available_width() - 18.0).max(card_outer_w);
                    let cols = (((avail_w + gap) / (card_outer_w + gap)).floor() as usize).max(1);

                    ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = Vec2::splat(gap);
                            for row in ordered.chunks(cols) {
                                ui.horizontal(|ui| {
                                    for (name, _) in row {
                                        let is_selected =
                                            sel.selected.as_deref() == Some(name.as_str());
                                        let is_def = sel.default_character.as_deref()
                                            == Some(name.as_str());
                                        let is_pin = self
                                            .general
                                            .pinned_characters
                                            .iter()
                                            .any(|p| p == name);

                                        let card_id = ui.make_persistent_id(("char_sel_card", name));
                                        let was_hov = ui
                                            .ctx()
                                            .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
                                        let card_fill = if is_selected {
                                            palette.accent
                                        } else if was_hov {
                                            palette.sidebar_bg
                                        } else {
                                            palette.panel_bg
                                        };
                                        let card_stroke = if is_selected {
                                            Stroke::new(1.5_f32, Color32::WHITE)
                                        } else if was_hov {
                                            Stroke::new(1.5_f32, palette.accent_hover)
                                        } else {
                                            Stroke::new(1.0_f32, palette.border)
                                        };
                                        let resp = ui
                                            .allocate_ui_with_layout(
                                                Vec2::new(card_outer_w, card_outer_h),
                                                egui::Layout::top_down(egui::Align::Center),
                                                |ui| {
                                                    egui::Frame::new()
                                                        .fill(card_fill)
                                                        .stroke(card_stroke)
                                                        .corner_radius(6.0)
                                                        .inner_margin(egui::Margin::same(6))
                                                        .show(ui, |ui| {
                                                            ui.set_min_size(Vec2::new(
                                                                card_outer_w - 14.0,
                                                                card_outer_h - 14.0,
                                                            ));
                                                            ui.set_max_size(Vec2::new(
                                                                card_outer_w - 14.0,
                                                                card_outer_h - 14.0,
                                                            ));
                                                            ui.vertical_centered(|ui| {
                                                                if let Some((tex, sz)) = self
                                                                    .images
                                                                    .get_or_load_avatar(
                                                                        ui.ctx(),
                                                                        name,
                                                                    )
                                                                {
                                                                    add_avatar_image(
                                                                        ui,
                                                                        &tex,
                                                                        sz,
                                                                        64.0,
                                                                        6.0,
                                                                        Sense::empty(),
                                                                    );
                                                                } else {
                                                                    ui.allocate_space(Vec2::splat(
                                                                        64.0,
                                                                    ));
                                                                }
                                                                ui.add_space(4.0);
                                                                let prefix = if is_def {
                                                                    "★ "
                                                                } else if is_pin {
                                                                    "📌 "
                                                                } else {
                                                                    ""
                                                                };
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        RichText::new(format!(
                                                                            "{prefix}{name}"
                                                                        ))
                                                                        .small()
                                                                        .strong()
                                                                        .color(if is_selected {
                                                                            Color32::WHITE
                                                                        } else {
                                                                            palette.text_primary
                                                                        }),
                                                                    )
                                                                    .wrap(),
                                                                );
                                                            });
                                                        });
                                                },
                                            )
                                            .response
                                            .interact(Sense::click())
                                            .on_hover_text(format!(
                                                "{name}\nDouble-click to connect • Right-click to pin"
                                            ));
                                        ui.ctx().data_mut(|d| {
                                            d.insert_temp(card_id, resp.hovered());
                                        });

                                        if resp.clicked() {
                                            sel.selected = Some(name.clone());
                                        }
                                        if resp.double_clicked() {
                                            connect_char = Some(name.clone());
                                        }
                                        resp.context_menu(|ui| {
                                            if ui
                                                .button(if is_pin {
                                                    "Unpin Character"
                                                } else {
                                                    "Pin Character"
                                                })
                                                .clicked()
                                            {
                                                if is_pin {
                                                    self.general
                                                        .pinned_characters
                                                        .retain(|p| p != name);
                                                } else {
                                                    self.general
                                                        .pinned_characters
                                                        .push(name.clone());
                                                }
                                                self.settings_store.save_general(&self.general);
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                });
                            }
                        });
                }
            });
        } else {
            // Connected 3-column Horizon Chat View!
            if let TabMode::Connected(sess) = &mut self.tabs[active_idx].mode {
                let (acts, do_logout) = render_chat_view(
                    ctx,
                    sess,
                    &self.general,
                    &palette,
                    &mut self.images,
                    &mut self.uploader,
                    self.rt.handle(),
                    &mut self.modals,
                    &self.profiles,
                    &self.memos,
                    &mut self.show_bbcode_toolbar,
                    &mut self.show_bbcode_preview,
                    &mut self.show_color_picker,
                    &mut self.color_picker_buffer,
                    &mut self.show_find_bar,
                    &mut self.find_query,
                    &mut self.right_tab,
                    &mut self.member_filter,
                    &mut self.member_sort,
                    &mut self.member_filter_statuses,
                    &mut self.member_filter_genders,
                    &mut self.show_member_filter_panel,
                    &mut self.new_group_name,
                    &mut self.show_new_group_input,
                    &mut self.expanded_ads,
                    &mut self.revealed_spoilers,
                    &mut self.collapsed_embeds,
                );
                pending_actions.extend(acts);
                logout_to_chars = do_logout;
            }
        }

        if do_login {
            self.start_login(active_idx);
        }
        if let Some(ch_name) = connect_char {
            self.connect_character(active_idx, ch_name);
        }
        if logout_to_chars {
            if let TabMode::Connected(mut sess) = std::mem::replace(
                &mut self.tabs[active_idx].mode,
                TabMode::Login(LoginForm {
                    account: self.general.account.clone(),
                    password: self
                        .settings_store
                        .load_password(&self.general.account)
                        .unwrap_or_default(),
                    host: self.general.host.clone(),
                    save_login: self.general.save_login,
                    auto_login: self.general.auto_login,
                    logging_in: false,
                    error: None,
                }),
            ) {
                sess.disconnect();
            }
        }

        // Render active modal window on top
        if self.modals.active == ActiveModal::Settings && self.modals.system_fonts.is_empty() {
            self.open_settings_modal();
        }
        let modal_actions = {
            let active_sess = match &mut self.tabs[self.active_tab_idx].mode {
                TabMode::Connected(s) => Some(s.as_mut()),
                _ => None,
            };
            render_modals(
                ctx,
                &mut self.modals,
                active_sess,
                &mut self.general,
                &palette,
                &mut self.images,
                &self.profiles,
                &self.loading_profiles,
                &self.memos,
                &self.loading_memos,
                self.mappings.as_ref(),
                &self.eicon_index,
                self.eicon_syncing,
                &self.log_store,
                &mut self.revealed_spoilers,
            )
        };
        pending_actions.extend(modal_actions);
        self.execute_modal_actions(ctx, pending_actions);

        // Standalone Media Lightbox (clicked DM embed or profile inline image)
        if let Some(url) = self.modals.media_lightbox_url.clone() {
            let mut lightbox_actions = Vec::new();
            let closed = crate::media_ui::render_media_lightbox(
                ctx,
                &url,
                &mut self.modals.media_lightbox_zoom,
                &palette,
                &mut self.images,
                &mut lightbox_actions,
            );
            if closed {
                self.modals.media_lightbox_url = None;
                self.modals.media_lightbox_zoom = None;
            }
            if !lightbox_actions.is_empty() {
                self.execute_modal_actions(ctx, lightbox_actions);
            }
        }

        // Top-left floating Character Hover Preview Card (works over main chat and Character Search)
        if self.modals.media_lightbox_url.is_none()
            && matches!(
                self.modals.active,
                ActiveModal::None | ActiveModal::CharacterSearch
            )
        {
            if let Some(hovered_name) = get_hovered_character(ctx) {
                if let Some(TabMode::Connected(sess)) =
                    self.tabs.get(self.active_tab_idx).map(|t| &t.mode)
                {
                    render_character_hover_card(
                        ctx,
                        &hovered_name,
                        sess,
                        &self.memos,
                        &self.general,
                        &palette,
                        &mut self.images,
                        &mut self.revealed_spoilers,
                    );
                }
            }
        }

        // Auto-save general_settings.json immediately whenever any preference changes
        if let Ok(cur_json) = serde_json::to_string(&self.general) {
            if cur_json != self.last_saved_general_json {
                self.settings_store.save_general(&self.general);
                self.last_saved_general_json = cur_json;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_chat_view(
    ctx: &egui::Context,
    sess: &mut ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    uploader: &mut ImageUploadManager,
    rt_handle: &tokio::runtime::Handle,
    modals: &mut ModalStates,
    profiles: &HashMap<String, CharacterProfile>,
    memos: &HashMap<String, (u64, String)>,
    show_bbcode_toolbar: &mut bool,
    show_bbcode_preview: &mut bool,
    show_color_picker: &mut bool,
    color_picker_buffer: &mut String,
    show_find_bar: &mut bool,
    find_query: &mut String,
    right_tab: &mut usize,
    member_filter: &mut String,
    member_sort: &mut MemberSortMode,
    member_filter_statuses: &mut HashSet<Status>,
    member_filter_genders: &mut HashSet<Gender>,
    show_member_filter_panel: &mut bool,
    new_group_name: &mut String,
    show_new_group_input: &mut bool,
    expanded_ads: &mut HashSet<u64>,
    revealed_spoilers: &mut HashSet<String>,
    collapsed_embeds: &mut HashSet<String>,
) -> (Vec<ModalAction>, bool) {
    let mut actions = Vec::new();
    let mut do_logout = false;
    clear_hovered_character(ctx);

    // ─── LEFT SIDEBAR ───────────────────────────────────────────────
    egui::SidePanel::left("horizon_left_sidebar")
        .resizable(true)
        .default_width(230.0)
        .width_range(190.0..=360.0)
        .frame(
            egui::Frame::new()
                .fill(palette.sidebar_bg)
                .inner_margin(egui::Margin::same(8))
                .stroke(Stroke::new(1.0_f32, palette.border)),
        )
        .show(ctx, |ui| {
            // Own Character Header (`#sidebarUserInfo` — clean borderless Horizon style)
            ui.horizontal(|ui| {
                if general.show_avatars {
                    if let Some((tex, sz)) =
                        images.get_or_load_avatar(ui.ctx(), &sess.own_character)
                    {
                        let resp = add_avatar_image(ui, &tex, sz, 52.0, 6.0, Sense::click())
                            .on_hover_text("View Own Profile");
                        if resp.clicked() {
                            actions.push(ModalAction::OpenProfile(sess.own_character.clone()));
                        }
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
                        ui.painter().rect_filled(rect, 6.0, palette.panel_bg);
                    }
                }

                // Combined borderless clickable Name + Status block (soft hover fill like Horizon)
                let conn_suffix = match &sess.status {
                    ConnectionStatus::Connected => "",
                    ConnectionStatus::Connecting => " (Connecting...)",
                    ConnectionStatus::Reconnecting { .. } => " (Reconnecting...)",
                    ConnectionStatus::FatalError(_) => " (Error)",
                    ConnectionStatus::Disconnected => " (Offline)",
                };
                let status_card_id = ui.id().with("own_status_card");
                let prev_hovered = ui.ctx().data(|d| d.get_temp::<bool>(status_card_id).unwrap_or(false));
                let card_fill = if prev_hovered {
                    palette.panel_bg
                } else {
                    Color32::TRANSPARENT
                };

                let status_resp = egui::Frame::new()
                    .fill(card_fill)
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.set_min_height(40.0);
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("{}{}", sess.own_character, conn_suffix))
                                        .strong()
                                        .size((general.font_size + 1.0).min(18.0))
                                        .color(palette.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.colored_label(
                                    palette.status_color(sess.own_status),
                                    RichText::new(status_glyph(sess.own_status)).small(),
                                );
                                ui.label(
                                    RichText::new(sess.own_status.display_name())
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                        });
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_text("Click to change status or status message");

                ui.ctx().data_mut(|d| d.insert_temp(status_card_id, status_resp.hovered()));
                if status_resp.clicked() {
                    modals.status_draft = sess.own_status;
                    modals.status_msg_draft = sess.own_status_msg.clone();
                    modals.active = ActiveModal::StatusSwitcher;
                }
            });

            // Horizon-style borderless 4-quarter action bar with crisp Lucide-style vector icons
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let total_w = ui.available_width();
                let cell_w = (total_w / 4.0).max(24.0);
                let cell_h = 34.0_f32;
                let ads_active = sess.has_active_ads();

                let items: [(IconKind, &str, Color32, Color32); 4] = [
                    (
                        IconKind::Search,
                        "Character Search",
                        palette.text_muted,
                        palette.text_primary,
                    ),
                    (
                        IconKind::Megaphone,
                        if ads_active {
                            "Ad Launcher (Active)"
                        } else {
                            "Ad Launcher / Ad Center"
                        },
                        if ads_active {
                            palette.success
                        } else {
                            palette.text_muted
                        },
                        if ads_active {
                            palette.success
                        } else {
                            palette.text_primary
                        },
                    ),
                    (
                        IconKind::Settings,
                        "Settings",
                        palette.text_muted,
                        palette.text_primary,
                    ),
                    (
                        IconKind::LogOut,
                        "Logout Character",
                        palette.text_muted,
                        palette.danger,
                    ),
                ];

                for (idx, (icon, tooltip, rest_col, hover_col)) in items.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                    let resp = resp.on_hover_text(*tooltip);
                    if resp.is_pointer_button_down_on() {
                        ui.painter()
                            .rect_filled(rect.shrink(2.0), 6.0, palette.accent);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect.shrink(2.0), 6.0, palette.panel_bg);
                    }
                    let icon_col = if resp.is_pointer_button_down_on() {
                        Color32::WHITE
                    } else if resp.hovered() {
                        *hover_col
                    } else {
                        *rest_col
                    };
                    paint_icon(ui.painter(), rect.center(), 17.5, *icon, icon_col);
                    // Small green dot indicator when automated ads are running
                    if idx == 1 && ads_active {
                        ui.painter().circle_filled(
                            egui::pos2(rect.center().x + 9.0, rect.center().y - 7.0),
                            3.0,
                            palette.success,
                        );
                    }
                    if resp.clicked() {
                        match idx {
                            0 => modals.active = ActiveModal::CharacterSearch,
                            1 => modals.active = ActiveModal::AdLauncher,
                            2 => modals.active = ActiveModal::Settings,
                            3 => do_logout = true,
                            _ => {}
                        }
                    }
                }
            });

            // Horizon-style Notifications & Notes row directly below the 4 action buttons
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let total_w = ui.available_width();
                let cell_w = (total_w / 2.0).max(48.0);
                let cell_h = 30.0_f32;

                let pager_items: [(IconKind, usize, &str, &str); 2] = [
                    (
                        IconKind::Bell,
                        sess.unread_notifications_count,
                        "F-List Notifications (messages.php)",
                        "https://www.f-list.net/messages.php",
                    ),
                    (
                        IconKind::Mail,
                        sess.unread_notes_count,
                        "F-List Notes (read_notes.php)",
                        "https://www.f-list.net/read_notes.php",
                    ),
                ];

                for (idx, (icon, count, tooltip, url)) in pager_items.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                    let full_tip = if *count > 0 {
                        format!("{tooltip} — {count} unread")
                    } else {
                        tooltip.to_string()
                    };
                    let resp = resp.on_hover_text(full_tip);

                    let has_unread = *count > 0;
                    if resp.is_pointer_button_down_on() {
                        ui.painter()
                            .rect_filled(rect.shrink(2.0), 6.0, palette.accent);
                    } else if resp.hovered() {
                        ui.painter()
                            .rect_filled(rect.shrink(2.0), 6.0, palette.panel_bg);
                    }

                    let icon_col = if resp.is_pointer_button_down_on() {
                        Color32::WHITE
                    } else if has_unread {
                        palette.warning
                    } else if resp.hovered() {
                        palette.text_primary
                    } else {
                        palette.text_muted
                    };

                    // Center the icon + pill badge pair inside this half of the sidebar
                    let count_str = count.to_string();
                    let badge_font = egui::FontId::proportional(11.0);
                    let galley = ui.painter().layout_no_wrap(
                        count_str,
                        badge_font,
                        if has_unread || resp.is_pointer_button_down_on() {
                            Color32::WHITE
                        } else {
                            palette.text_muted
                        },
                    );
                    let icon_sz = 15.5_f32;
                    let gap = 6.0_f32;
                    let pill_w = (galley.size().x + 10.0).max(18.0);
                    let pill_h = (galley.size().y + 3.0).max(15.0);
                    let group_w = icon_sz + gap + pill_w;
                    let start_x = rect.center().x - group_w * 0.5;

                    paint_icon(
                        ui.painter(),
                        egui::pos2(start_x + icon_sz * 0.5, rect.center().y),
                        icon_sz,
                        *icon,
                        icon_col,
                    );

                    let pill_rect = egui::Rect::from_center_size(
                        egui::pos2(start_x + icon_sz + gap + pill_w * 0.5, rect.center().y),
                        Vec2::new(pill_w, pill_h),
                    );
                    let pill_fill = if resp.is_pointer_button_down_on() {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 45)
                    } else if has_unread {
                        palette.accent
                    } else {
                        palette.panel_bg
                    };
                    ui.painter().rect_filled(pill_rect, pill_h * 0.5, pill_fill);
                    let text_pos = egui::pos2(
                        pill_rect.center().x - galley.size().x * 0.5,
                        pill_rect.center().y - galley.size().y * 0.5,
                    );
                    ui.painter().galley(text_pos, galley, Color32::WHITE);

                    if resp.clicked() {
                        if idx == 0 {
                            sess.unread_notifications_count = 0;
                        } else {
                            sess.unread_notes_count = 0;
                        }
                        actions.push(ModalAction::OpenUrl((*url).to_string()));
                    }
                }
            });

            ui.add_space(4.0);
            ui.separator();

            ScrollArea::vertical().show(ui, |ui| {
                // Modern Console Card
                let cons_sel = sess.selected_key == CONSOLE_KEY;
                if render_console_card(
                    ui,
                    cons_sel,
                    sess.console.unread,
                    sess.console.unread_count,
                    general,
                    palette,
                )
                .clicked()
                {
                    sess.select_conversation(CONSOLE_KEY);
                }

                ui.add_space(6.0);
                // PMs Header
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("Private Messages ({})", sess.private_convs.len()))
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if header_icon_button(
                            ui,
                            IconKind::ArrowUpDown,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Quick Jump (Ctrl+T)",
                        )
                        .clicked()
                        {
                            modals.quick_jump_query.clear();
                            modals.quick_jump_focus_req = true;
                            modals.active = ActiveModal::QuickJump;
                        }
                        if header_icon_button(
                            ui,
                            IconKind::History,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Recent Conversations (reopen previous PMs & channels)",
                        )
                        .clicked()
                        {
                            modals.recent_tab = 0;
                            modals.recent_filter.clear();
                            modals.active = ActiveModal::RecentConversations;
                        }
                        if header_icon_button(
                            ui,
                            IconKind::Plus,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "New Private Message",
                        )
                        .clicked()
                        {
                            modals.active = ActiveModal::AddPmPartner;
                        }
                    });
                });

                let mut select_key: Option<String> = None;
                let mut close_key: Option<String> = None;
                let mut toggle_pin_pm: Option<String> = None;

                for pm in &sess.private_convs {
                    let is_sel = sess.selected_key == pm.key;
                    let partner = pm.partner.as_deref().unwrap_or(&pm.name);
                    let ch_opt = sess.get_character(partner);
                    let is_pinned = sess
                        .char_settings
                        .pinned_private
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(partner));

                    match render_pm_card(
                        ui,
                        partner,
                        &pm.name,
                        ch_opt,
                        is_sel,
                        is_pinned,
                        pm.unread,
                        pm.unread_count,
                        pm.typing_status,
                        general,
                        palette,
                        images,
                    ) {
                        PmRowEvent::Select => select_key = Some(pm.key.clone()),
                        PmRowEvent::Close => close_key = Some(pm.key.clone()),
                        PmRowEvent::TogglePin => toggle_pin_pm = Some(partner.to_string()),
                        PmRowEvent::OpenProfile => {
                            actions.push(ModalAction::OpenProfile(partner.to_string()));
                        }
                        PmRowEvent::None => {}
                    }
                }

                ui.add_space(8.0);
                // Channels Header
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Channels ({})", sess.channel_convs.len())).small().strong().color(palette.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if header_icon_button(
                            ui,
                            IconKind::Plus,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Browse / Join Channels",
                        )
                        .clicked()
                        {
                            sess.send_protocol(ClientCommand::Cha);
                            sess.send_protocol(ClientCommand::Ors);
                            modals.active = ActiveModal::ChannelBrowser;
                        }
                        if header_icon_button(
                            ui,
                            IconKind::FolderPlus,
                            None,
                            *show_new_group_input,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Create Channel Group",
                        )
                        .clicked()
                        {
                            *show_new_group_input = !*show_new_group_input;
                        }
                        if header_icon_button(
                            ui,
                            IconKind::CheckCheck,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Mark All Read",
                        )
                        .clicked()
                        {
                            sess.mark_all_read();
                        }
                        if header_icon_button(
                            ui,
                            IconKind::History,
                            None,
                            false,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Recent Channels",
                        )
                        .clicked()
                        {
                            modals.recent_tab = 1;
                            modals.recent_filter.clear();
                            modals.active = ActiveModal::RecentConversations;
                        }
                    });
                });

                if *show_new_group_input {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(new_group_name).hint_text("Group name").desired_width(130.0));
                        if ui.small_button("Add").clicked() && !new_group_name.trim().is_empty() {
                            sess.char_settings.channel_groups.push(ChannelGroup {
                                id: Uuid::new_v4().to_string(),
                                name: new_group_name.trim().to_string(),
                                collapsed: false,
                                channels: Vec::new(),
                            });
                            sess.save_char_settings();
                            new_group_name.clear();
                            *show_new_group_input = false;
                        }
                    });
                }

                let mut toggle_pin_chan: Option<String> = None;
                let mut assign_group: Option<(String, String)> = None;
                let mut grouped_ids: HashSet<String> = HashSet::new();
                let groups_snapshot = sess.char_settings.channel_groups.clone();

                // Channel Groups
                for grp in &groups_snapshot {
                    for cid in &grp.channels {
                        grouped_ids.insert(cid.to_lowercase());
                    }
                    egui::CollapsingHeader::new(RichText::new(&grp.name).small().strong())
                        .id_salt(format!("grp:{}", grp.id))
                        .default_open(!grp.collapsed)
                        .show(ui, |ui| {
                            for ch in &sess.channel_convs {
                                let cid = ch.channel_id.as_deref().unwrap_or("");
                                if grp.channels.iter().any(|g| g.eq_ignore_ascii_case(cid)) {
                                    let is_sel = sess.selected_key == ch.key;
                                    let is_pinned = sess
                                        .char_settings
                                        .pinned_channels
                                        .iter()
                                        .any(|p| p.eq_ignore_ascii_case(cid));
                                    let ev = render_channel_row(
                                        ui,
                                        &ch.name,
                                        is_sel,
                                        is_pinned,
                                        ch.unread,
                                        ch.unread_count,
                                        ch.ad_runner.active,
                                        palette,
                                        &groups_snapshot,
                                        cid,
                                    );
                                    match ev {
                                        ChannelRowEvent::Select => select_key = Some(ch.key.clone()),
                                        ChannelRowEvent::Close => close_key = Some(ch.key.clone()),
                                        ChannelRowEvent::TogglePin => toggle_pin_chan = Some(cid.to_string()),
                                        ChannelRowEvent::MoveToGroup(gid) => assign_group = Some((gid, cid.to_string())),
                                        ChannelRowEvent::None => {}
                                    }
                                }
                            }
                        });
                }

                // Ungrouped Channels
                for ch in &sess.channel_convs {
                    let cid = ch.channel_id.as_deref().unwrap_or("");
                    if grouped_ids.contains(&cid.to_lowercase()) {
                        continue;
                    }
                    let is_sel = sess.selected_key == ch.key;
                    let is_pinned = sess
                        .char_settings
                        .pinned_channels
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(cid));
                    let ev = render_channel_row(
                        ui,
                        &ch.name,
                        is_sel,
                        is_pinned,
                        ch.unread,
                        ch.unread_count,
                        ch.ad_runner.active,
                        palette,
                        &groups_snapshot,
                        cid,
                    );
                    match ev {
                        ChannelRowEvent::Select => select_key = Some(ch.key.clone()),
                        ChannelRowEvent::Close => close_key = Some(ch.key.clone()),
                        ChannelRowEvent::TogglePin => toggle_pin_chan = Some(cid.to_string()),
                        ChannelRowEvent::MoveToGroup(gid) => assign_group = Some((gid, cid.to_string())),
                        ChannelRowEvent::None => {}
                    }
                }

                if let Some(k) = select_key {
                    sess.select_conversation(&k);
                }
                if let Some(k) = close_key {
                    sess.close_conversation(&k);
                }
                if let Some(p) = toggle_pin_pm {
                    if sess.char_settings.pinned_private.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                        sess.char_settings.pinned_private.retain(|x| !x.eq_ignore_ascii_case(&p));
                    } else {
                        sess.char_settings.pinned_private.push(p);
                    }
                    sess.save_char_settings();
                }
                if let Some(cid) = toggle_pin_chan {
                    if sess.char_settings.pinned_channels.iter().any(|x| x.eq_ignore_ascii_case(&cid)) {
                        sess.char_settings.pinned_channels.retain(|x| !x.eq_ignore_ascii_case(&cid));
                    } else {
                        sess.char_settings.pinned_channels.push(cid);
                    }
                    sess.save_char_settings();
                }
                if let Some((gid, cid)) = assign_group {
                    for g in &mut sess.char_settings.channel_groups {
                        g.channels.retain(|c| !c.eq_ignore_ascii_case(&cid));
                        if g.id == gid {
                            g.channels.push(cid.clone());
                        }
                    }
                    sess.save_char_settings();
                }
            });
        });

    // ─── RIGHT SIDEBAR (Friends / Members / Inline Profile) ─────────
    let active_kind = sess.active_conversation().kind;
    let active_chan_id = sess.active_conversation().channel_id.clone();
    let active_partner = sess.active_conversation().partner.clone();

    egui::SidePanel::right("horizon_right_sidebar")
        .resizable(true)
        .default_width(240.0)
        .width_range(190.0..=380.0)
        .frame(
            egui::Frame::new()
                .fill(palette.sidebar_bg)
                .inner_margin(egui::Margin::same(8))
                .stroke(Stroke::new(1.0_f32, palette.border)),
        )
        .show(ctx, |ui| {
            let tab1_label = match active_kind {
                ConversationKind::Channel => {
                    let total = active_chan_id
                        .as_deref()
                        .and_then(|id| sess.channels.get(&id.to_lowercase()))
                        .map(|c| c.members.len())
                        .unwrap_or(0);
                    format!("Members ({total})")
                }
                ConversationKind::Private => "Profile".into(),
                ConversationKind::Console => "All Friends".into(),
            };

            // Sleek full-width 2-segment tab bar matching the left sidebar's modern style
            egui::Frame::new()
                .fill(palette.body_bg)
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(3))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        let half_w = ((ui.available_width() - 3.0) * 0.5).max(60.0);
                        for (idx, lbl) in [(0usize, "Friends".to_string()), (1usize, tab1_label)] {
                            let active = *right_tab == idx;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(half_w, 26.0), Sense::click());
                            let fill = if active {
                                palette.panel_bg
                            } else if resp.hovered() {
                                Color32::from_rgba_unmultiplied(
                                    palette.panel_bg.r(),
                                    palette.panel_bg.g(),
                                    palette.panel_bg.b(),
                                    130,
                                )
                            } else {
                                Color32::TRANSPARENT
                            };
                            if fill != Color32::TRANSPARENT {
                                ui.painter().rect_filled(rect, 4.0, fill);
                            }
                            if active {
                                ui.painter().rect_stroke(
                                    rect,
                                    4.0,
                                    Stroke::new(1.0_f32, palette.border),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let text_col = if active {
                                palette.text_primary
                            } else if resp.hovered() {
                                palette.text_primary
                            } else {
                                palette.text_muted
                            };
                            let galley = ui.painter().layout_no_wrap(
                                lbl,
                                egui::FontId::proportional((general.font_size * 0.90).max(11.5)),
                                text_col,
                            );
                            let tpos = egui::pos2(
                                rect.center().x - galley.size().x * 0.5,
                                rect.center().y - galley.size().y * 0.5,
                            );
                            ui.painter().galley(tpos, galley, text_col);
                            if resp.clicked() {
                                *right_tab = idx;
                            }
                        }
                    });
                });
            ui.add_space(6.0);

            if *right_tab == 0 {
                // Online Friends & Bookmarks
                ScrollArea::vertical()
                    .id_salt("right_friends_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let mut online_char_friends: Vec<_> = sess
                            .characters
                            .values()
                            .filter(|c| c.is_character_friend && c.status != Status::Offline)
                            .collect();
                        online_char_friends
                            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

                        let mut online_friends: Vec<_> = sess
                            .characters
                            .values()
                            .filter(|c| {
                                c.is_friend && !c.is_character_friend && c.status != Status::Offline
                            })
                            .collect();
                        online_friends
                            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

                        let mut online_bookmarks: Vec<_> = sess
                            .characters
                            .values()
                            .filter(|c| {
                                c.is_bookmarked && !c.is_friend && c.status != Status::Offline
                            })
                            .collect();
                        online_bookmarks
                            .sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

                        let mut left_clicked_user: Option<String> = None;
                        let mut right_clicked_user: Option<String> = None;

                        if !online_char_friends.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "CHARACTER FRIENDS ({})",
                                    online_char_friends.len()
                                ))
                                .small()
                                .strong()
                                .color(palette.text_muted),
                            );
                            ui.add_space(3.0);
                            for c in online_char_friends {
                                let resp = render_featured_friend_card(
                                    ui, c, None, general, palette, images,
                                );
                                if resp.clicked() {
                                    left_clicked_user = Some(c.name.clone());
                                } else if resp.secondary_clicked() {
                                    right_clicked_user = Some(c.name.clone());
                                }
                                ui.add_space(3.0);
                            }
                            ui.add_space(6.0);
                        }
                        if !online_friends.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "OTHER FRIENDS ({})",
                                    online_friends.len()
                                ))
                                .small()
                                .strong()
                                .color(palette.text_muted),
                            );
                            ui.add_space(2.0);
                            for c in online_friends {
                                let resp = render_user_list_row(
                                    ui, c, None, false, general, palette, images,
                                );
                                if resp.clicked() {
                                    left_clicked_user = Some(c.name.clone());
                                } else if resp.secondary_clicked() {
                                    right_clicked_user = Some(c.name.clone());
                                }
                            }
                            ui.add_space(6.0);
                        }
                        if !online_bookmarks.is_empty() {
                            ui.label(
                                RichText::new(format!("BOOKMARKS ({})", online_bookmarks.len()))
                                    .small()
                                    .strong()
                                    .color(palette.text_muted),
                            );
                            ui.add_space(2.0);
                            for c in online_bookmarks {
                                let resp = render_user_list_row(
                                    ui, c, None, false, general, palette, images,
                                );
                                if resp.clicked() {
                                    left_clicked_user = Some(c.name.clone());
                                } else if resp.secondary_clicked() {
                                    right_clicked_user = Some(c.name.clone());
                                }
                            }
                        }

                        if let Some(u) = left_clicked_user {
                            actions.push(ModalAction::OpenProfile(u));
                        } else if let Some(u) = right_clicked_user {
                            actions.push(ModalAction::OpenUserMenu(u));
                        }
                    });
            } else {
                match active_kind {
                    ConversationKind::Channel => {
                        let Some(cid) = active_chan_id.as_deref() else { return };
                        let Some(chan) = sess.channels.get(&cid.to_lowercase()) else { return };

                        let mut names = chan.sorted_member_names(&sess.characters);
                        let total = names.len();

                        // Apply name/status/gender filters
                        let flt = member_filter.to_lowercase();
                        names.retain(|n| {
                            if !flt.is_empty() && !n.to_lowercase().contains(&flt) {
                                return false;
                            }
                            if let Some(c) = sess.get_character(n) {
                                if !member_filter_statuses.is_empty() && !member_filter_statuses.contains(&c.status) {
                                    return false;
                                }
                                if !member_filter_genders.is_empty() && !member_filter_genders.contains(&c.effective_gender()) {
                                    return false;
                                }
                            }
                            true
                        });

                        // Apply alternate sort modes
                        match *member_sort {
                            MemberSortMode::Normal => {}
                            MemberSortMode::Status => {
                                names.sort_by(|a, b| {
                                    let sa = sess.get_character(a).map(|c| c.status.sort_rank()).unwrap_or(9);
                                    let sb = sess.get_character(b).map(|c| c.status.sort_rank()).unwrap_or(9);
                                    sa.cmp(&sb).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
                                });
                            }
                            MemberSortMode::Gender => {
                                names.sort_by(|a, b| {
                                    let ga = sess.get_character(a).map(|c| c.effective_gender().sort_rank()).unwrap_or(9);
                                    let gb = sess.get_character(b).map(|c| c.effective_gender().sort_rank()).unwrap_or(9);
                                    ga.cmp(&gb).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
                                });
                            }
                        }

                        if names.len() != total {
                            ui.label(RichText::new(format!("Showing {} / {} members", names.len(), total)).small().color(palette.text_muted));
                        }

                        let filter_height = if *show_member_filter_panel { 174.0 } else { 36.0 };
                        let list_h = (ui.available_height() - filter_height).max(100.0);

                        let mut left_clicked_member: Option<String> = None;
                        let mut right_clicked_member: Option<String> = None;
                        let (char_friend_names, other_member_names): (Vec<&String>, Vec<&String>) =
                            names.iter().partition(|n| {
                                sess.get_character(n)
                                    .map(|c| c.is_character_friend)
                                    .unwrap_or(false)
                            });

                        ScrollArea::vertical()
                            .id_salt(("right_members_scroll", cid))
                            .max_height(list_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if !char_friend_names.is_empty() {
                                    ui.label(
                                        RichText::new(format!(
                                            "CHARACTER FRIENDS ({})",
                                            char_friend_names.len()
                                        ))
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                    );
                                    ui.add_space(3.0);
                                    for name in &char_friend_names {
                                        let rank = chan.member_rank(name);
                                        if let Some(c) = sess.get_character(name) {
                                            let resp = render_featured_friend_card(
                                                ui,
                                                c,
                                                Some((rank, chan.is_private())),
                                                general,
                                                palette,
                                                images,
                                            );
                                            if resp.clicked() {
                                                left_clicked_member = Some((*name).clone());
                                            } else if resp.secondary_clicked() {
                                                right_clicked_member = Some((*name).clone());
                                            }
                                            ui.add_space(3.0);
                                        }
                                    }
                                    if !other_member_names.is_empty() {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "MEMBERS ({})",
                                                other_member_names.len()
                                            ))
                                            .small()
                                            .strong()
                                            .color(palette.text_muted),
                                        );
                                        ui.add_space(2.0);
                                    }
                                }
                                for name in &other_member_names {
                                    let rank = chan.member_rank(name);
                                    let resp = if let Some(c) = sess.get_character(name) {
                                        render_user_list_row(
                                            ui,
                                            c,
                                            Some((rank, chan.is_private())),
                                            true,
                                            general,
                                            palette,
                                            images,
                                        )
                                    } else {
                                        let tmp = fchat_protocol::Character::new(*name);
                                        render_user_list_row(
                                            ui,
                                            &tmp,
                                            Some((rank, chan.is_private())),
                                            true,
                                            general,
                                            palette,
                                            images,
                                        )
                                    };
                                    if resp.clicked() {
                                        left_clicked_member = Some((*name).clone());
                                    } else if resp.secondary_clicked() {
                                        right_clicked_member = Some((*name).clone());
                                    }
                                }
                            });
                        if let Some(u) = left_clicked_member {
                            actions.push(ModalAction::OpenProfile(u));
                        } else if let Some(u) = right_clicked_member {
                            actions.push(ModalAction::OpenUserMenu(u));
                        }

                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::TextEdit::singleline(member_filter)
                                    .hint_text("Filter members...")
                                    .desired_width((ui.available_width() - 36.0).max(80.0)),
                            );
                            let active_f = *member_sort != MemberSortMode::Normal
                                || !member_filter_statuses.is_empty()
                                || !member_filter_genders.is_empty();
                            if header_icon_button(
                                ui,
                                IconKind::Sliders,
                                None,
                                *show_member_filter_panel || active_f,
                                None,
                                palette.text_muted,
                                palette.text_primary,
                                palette.panel_bg,
                                palette.accent,
                                "Sort & Filter Members",
                            )
                            .clicked()
                            {
                                *show_member_filter_panel = !*show_member_filter_panel;
                            }
                        });

                        if *show_member_filter_panel {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Sort:").small());
                                ui.selectable_value(member_sort, MemberSortMode::Normal, "Normal");
                                ui.selectable_value(member_sort, MemberSortMode::Status, "Status");
                                ui.selectable_value(member_sort, MemberSortMode::Gender, "Gender");
                            });
                            ui.horizontal_wrapped(|ui| {
                                for st in [Status::Looking, Status::Online, Status::Idle, Status::Away, Status::Busy] {
                                    let mut chk = member_filter_statuses.contains(&st);
                                    if ui.checkbox(&mut chk, st.as_str()).changed() {
                                        if chk {
                                            member_filter_statuses.insert(st);
                                        } else {
                                            member_filter_statuses.remove(&st);
                                        }
                                    }
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                for g in Gender::ALL {
                                    let mut chk = member_filter_genders.contains(&g);
                                    if ui.checkbox(&mut chk, g.as_str()).changed() {
                                        if chk {
                                            member_filter_genders.insert(g);
                                        } else {
                                            member_filter_genders.remove(&g);
                                        }
                                    }
                                }
                            });
                        }
                    }
                    ConversationKind::Private => {
                        if let Some(partner) = active_partner.as_deref() {
                            if ui.button("📄 Open Full Profile Modal").clicked() {
                                actions.push(ModalAction::OpenProfile(partner.to_string()));
                            }
                            ui.separator();
                            if let Some(prof) = profiles.get(&partner.to_lowercase()) {
                                ScrollArea::vertical().show(ui, |ui| {
                                    let parser = BBCodeParser::standard();
                                    let nodes = parser.parse(&prof.description);
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size * 0.9,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &format!("sideprof:{partner}"),
                                        hover_preview_links: true,
                                        inlines: Some(&prof.inlines),
                                        underline_users: true,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, &mut actions);
                                    }
                                });
                            } else if ui.button("Load Inline Profile").clicked() {
                                actions.push(ModalAction::FetchProfile(partner.to_string()));
                            }
                        }
                    }
                    ConversationKind::Console => {
                        ScrollArea::vertical()
                            .id_salt("right_all_friends_scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let mut all: Vec<_> = sess
                                    .characters
                                    .values()
                                    .filter(|c| c.is_friend || c.is_bookmarked)
                                    .collect();
                                all.sort_by(|a, b| {
                                    let ao = a.status != Status::Offline;
                                    let bo = b.status != Status::Offline;
                                    bo.cmp(&ao)
                                        .then_with(|| b.is_character_friend.cmp(&a.is_character_friend))
                                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                                });
                                let (featured, rest): (Vec<_>, Vec<_>) = all
                                    .into_iter()
                                    .partition(|c| c.is_character_friend && c.status != Status::Offline);

                                if !featured.is_empty() {
                                    ui.label(
                                        RichText::new(format!(
                                            "CHARACTER FRIENDS ({})",
                                            featured.len()
                                        ))
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                    );
                                    ui.add_space(3.0);
                                    for c in featured {
                                        let resp = render_featured_friend_card(
                                            ui, c, None, general, palette, images,
                                        );
                                        if resp.clicked() {
                                            actions.push(ModalAction::OpenProfile(c.name.clone()));
                                        } else if resp.secondary_clicked() {
                                            actions.push(ModalAction::OpenUserMenu(c.name.clone()));
                                        }
                                        ui.add_space(3.0);
                                    }
                                    if !rest.is_empty() {
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(format!("ALL OTHERS ({})", rest.len()))
                                                .small()
                                                .strong()
                                                .color(palette.text_muted),
                                        );
                                        ui.add_space(2.0);
                                    }
                                }
                                for c in rest {
                                    let resp = render_user_list_row(
                                        ui, c, None, false, general, palette, images,
                                    );
                                    if resp.clicked() {
                                        actions.push(ModalAction::OpenProfile(c.name.clone()));
                                    } else if resp.secondary_clicked() {
                                        actions.push(ModalAction::OpenUserMenu(c.name.clone()));
                                    }
                                }
                            });
                    }
                }
            }
        });

    // ─── MAIN CONVERSATION AREA ─────────────────────────────────────
    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(palette.body_bg)
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ctx, |ui| {
            let conv_key = sess.selected_key.clone();
            let conv_kind = sess.active_conversation().kind;
            let conv_name = sess.active_conversation().name.clone();
            let conv_chan_id = sess.active_conversation().channel_id.clone();
            let conv_partner = sess.active_conversation().partner.clone();

            // 1. Conversation Header (always full-width across Console, DM, and Channel)
            egui::Frame::new()
                .fill(palette.panel_bg)
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(10, 6))
                .stroke(Stroke::new(1.0_f32, palette.border))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        match conv_kind {
                            ConversationKind::Console => {
                                ui.heading("🏠 Console");
                                ui.label(RichText::new(format!("({} online)", sess.online_count)).small().color(palette.text_muted));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if header_icon_button(
                                        ui,
                                        IconKind::ScrollLogs,
                                        None,
                                        false,
                                        None,
                                        palette.text_muted,
                                        palette.text_primary,
                                        palette.sidebar_bg,
                                        palette.accent,
                                        "Open Console Logs",
                                    )
                                    .clicked()
                                    {
                                        modals.log_char = sess.own_character.clone();
                                        modals.log_conv_key = conv_key.clone();
                                        modals.log_loaded_key.clear();
                                        modals.active = ActiveModal::LogViewer;
                                    }
                                });
                            }
                            ConversationKind::Private => {
                                if let Some(partner) = &conv_partner {
                                    if general.show_avatars {
                                        if let Some((tex, sz)) =
                                            images.get_or_load_avatar(ui.ctx(), partner)
                                        {
                                            let av = add_avatar_image(
                                                ui,
                                                &tex,
                                                sz,
                                                44.0,
                                                5.0,
                                                Sense::click(),
                                            );
                                            if av.hovered() {
                                                mark_hovered_character(ui.ctx(), partner);
                                            }
                                            if av.clicked() {
                                                actions.push(ModalAction::OpenProfile(partner.clone()));
                                            } else if av.secondary_clicked() {
                                                actions.push(ModalAction::OpenUserMenu(partner.clone()));
                                            }
                                        }
                                    }
                                    ui.vertical(|ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let gender = sess.get_character(partner).map(|c| c.effective_gender()).unwrap_or(Gender::None);
                                            let st = sess.get_character(partner).map(|c| c.status).unwrap_or(Status::Offline);
                                            ui.colored_label(palette.status_color(st), status_glyph(st));
                                            let name_resp = ui
                                                .link(RichText::new(partner).heading().color(palette.character_name_color(
                                                    gender,
                                                    images.effective_name_color_override(partner),
                                                    general.colorblind_mode,
                                                    general.show_horizon_name_colors,
                                                )));
                                            if name_resp.hovered() {
                                                mark_hovered_character(ui.ctx(), partner);
                                            }
                                            if name_resp.clicked() {
                                                actions.push(ModalAction::OpenProfile(partner.clone()));
                                            } else if name_resp.secondary_clicked() {
                                                actions.push(ModalAction::OpenUserMenu(partner.clone()));
                                            }

                                            // Right-aligned DM action buttons (visual order L->R: Logs, Ads, Channels, Memo, Settings, Report)
                                            let is_muted = sess
                                                .char_settings
                                                .conversation_settings
                                                .get(&conv_key)
                                                .map(|s| s.muted)
                                                .unwrap_or(false);
                                            let ad_count = sess.ads_by_character(partner).len();
                                            let shared_count = sess.shared_channels_with(partner).len();
                                            let memo_text = memos
                                                .get(&partner.to_lowercase())
                                                .map(|(_, m)| m.as_str())
                                                .filter(|m| !m.is_empty());

                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                ui.spacing_mut().item_spacing.x = 2.0;
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::AlertTriangle,
                                                    None,
                                                    false,
                                                    None,
                                                    palette.text_muted,
                                                    palette.danger,
                                                    palette.sidebar_bg,
                                                    palette.danger,
                                                    "Report this character / conversation to staff",
                                                )
                                                .clicked()
                                                {
                                                    modals.report_user = partner.clone();
                                                    modals.active = ActiveModal::ReportDialog;
                                                }
                                                let set_tip = if is_muted {
                                                    "Conversation settings (Muted)"
                                                } else {
                                                    "Conversation settings (mute, logging, notifications)"
                                                };
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::Settings,
                                                    None,
                                                    false,
                                                    if is_muted { Some(palette.warning) } else { None },
                                                    if is_muted { palette.warning } else { palette.text_muted },
                                                    palette.text_primary,
                                                    palette.sidebar_bg,
                                                    palette.accent,
                                                    set_tip,
                                                )
                                                .clicked()
                                                {
                                                    modals.conv_settings_key.clear();
                                                    modals.active = ActiveModal::ConversationSettings;
                                                }
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::EditNote,
                                                    None,
                                                    false,
                                                    if memo_text.is_some() { Some(palette.accent_hover) } else { None },
                                                    if memo_text.is_some() { palette.accent_hover } else { palette.text_muted },
                                                    palette.text_primary,
                                                    palette.sidebar_bg,
                                                    palette.accent,
                                                    "View or edit private memo for this character",
                                                )
                                                .clicked()
                                                {
                                                    modals.memo_target = partner.clone();
                                                    modals.memo_loaded_for.clear();
                                                    modals.memo_draft.clear();
                                                    modals.memo_error = None;
                                                    modals.active = ActiveModal::UserMemo;
                                                }
                                                let ch_badge = (shared_count > 0).then(|| shared_count.to_string());
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::Hash,
                                                    ch_badge.as_deref(),
                                                    false,
                                                    None,
                                                    palette.text_muted,
                                                    palette.text_primary,
                                                    palette.sidebar_bg,
                                                    palette.accent,
                                                    "View channels you share with this character",
                                                )
                                                .clicked()
                                                {
                                                    modals.shared_channels_target = partner.clone();
                                                    modals.active = ActiveModal::SharedChannels;
                                                }
                                                let ad_badge = (ad_count > 0).then(|| ad_count.to_string());
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::Megaphone,
                                                    ad_badge.as_deref(),
                                                    false,
                                                    None,
                                                    palette.text_muted,
                                                    palette.text_primary,
                                                    palette.sidebar_bg,
                                                    palette.accent,
                                                    "View RP ads posted by this character",
                                                )
                                                .clicked()
                                                {
                                                    modals.user_ads_target = partner.clone();
                                                    modals.active = ActiveModal::UserAds;
                                                }
                                                if header_icon_button(
                                                    ui,
                                                    IconKind::ScrollLogs,
                                                    None,
                                                    false,
                                                    None,
                                                    palette.text_muted,
                                                    palette.text_primary,
                                                    palette.sidebar_bg,
                                                    palette.accent,
                                                    "Open chat logs for this conversation",
                                                )
                                                .clicked()
                                                {
                                                    modals.log_char = sess.own_character.clone();
                                                    modals.log_conv_key = conv_key.clone();
                                                    modals.log_loaded_key.clear();
                                                    modals.active = ActiveModal::LogViewer;
                                                }
                                            });
                                        });

                                        // Custom status directly below the name (full width, BBCode + hover preview)
                                        let status_info = sess.get_character(partner).map(|c| (c.status, c.status_text.clone()));
                                        if let Some((st, status_txt)) = status_info {
                                            if !status_txt.is_empty() {
                                                let st_parser = BBCodeParser::chat()
                                                    .with_disallowed(general.disallowed_tags.clone());
                                                let st_nodes = st_parser.parse(&status_txt);
                                                let mut rctx = BBCodeRenderCtx {
                                                    palette,
                                                    colorblind: general.colorblind_mode,
                                                    show_gender_markers: general.show_gender_markers,
                                                    animated_eicons: general.animated_eicons,
                                                    base_font_size: (general.font_size * 0.88).max(11.0),
                                                    characters: &sess.characters,
                                                    images,
                                                    revealed_spoilers,
                                                    scope_id: &format!("pmstat:{partner}"),
                                                    hover_preview_links: true,
                                                    inlines: None,
                                                    underline_users: true,
                                                };
                                                if let Some(act) = render_bbcode(ui, &st_nodes, &mut rctx) {
                                                    push_bbcode_action(act, &mut actions);
                                                }
                                            } else {
                                                ui.label(
                                                    RichText::new(st.display_name())
                                                        .small()
                                                        .color(palette.text_muted),
                                                );
                                            }
                                        }

                                        // Show private memo right under custom status if present (matching Horizon)
                                        if let Some(note) = memos
                                            .get(&partner.to_lowercase())
                                            .map(|(_, m)| m.as_str())
                                            .filter(|m| !m.is_empty())
                                        {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("Memo:")
                                                        .small()
                                                        .strong()
                                                        .color(palette.accent_hover),
                                                );
                                                let memo_resp = ui
                                                    .add(
                                                        egui::Label::new(
                                                            RichText::new(note)
                                                                .small()
                                                                .color(palette.text_primary),
                                                        )
                                                        .sense(Sense::click()),
                                                    )
                                                    .on_hover_text("Click to edit memo");
                                                if memo_resp.clicked() {
                                                    modals.memo_target = partner.clone();
                                                    modals.memo_loaded_for.clear();
                                                    modals.memo_draft.clear();
                                                    modals.memo_error = None;
                                                    modals.active = ActiveModal::UserMemo;
                                                }
                                            });
                                        }
                                    });
                                }
                            }
                            ConversationKind::Channel => {
                                let is_priv = conv_chan_id.as_deref().map(|s| s.starts_with("adh-")).unwrap_or(false);
                                ui.heading(format!("{} {}", if is_priv { "#" } else { "★" }, conv_name));
                                ui.add_space(4.0);
                                let desc_open = sess.active_conversation().show_description;
                                if header_icon_button(
                                    ui,
                                    if desc_open { IconKind::ChevronUp } else { IconKind::ChevronDown },
                                    None,
                                    desc_open,
                                    None,
                                    palette.text_muted,
                                    palette.text_primary,
                                    palette.sidebar_bg,
                                    palette.accent,
                                    if desc_open { "Hide Channel Description" } else { "Show Channel Description" },
                                )
                                .clicked()
                                {
                                    let c = sess.active_conversation_mut();
                                    c.show_description = !c.show_description;
                                }
                                if let Some(cid) = &conv_chan_id {
                                    if sess.is_op_in_channel(cid, &sess.own_character)
                                        && header_icon_button(
                                            ui,
                                            IconKind::Sliders,
                                            None,
                                            false,
                                            None,
                                            palette.text_muted,
                                            palette.text_primary,
                                            palette.sidebar_bg,
                                            palette.accent,
                                            "Manage Channel (Description, Mode, Moderation)",
                                        )
                                        .clicked()
                                    {
                                        modals.active = ActiveModal::ManageChannel;
                                    }
                                }
                                if header_icon_button(
                                    ui,
                                    IconKind::ScrollLogs,
                                    None,
                                    false,
                                    None,
                                    palette.text_muted,
                                    palette.text_primary,
                                    palette.sidebar_bg,
                                    palette.accent,
                                    "Open Channel Logs",
                                )
                                .clicked()
                                {
                                    modals.log_char = sess.own_character.clone();
                                    modals.log_conv_key = conv_key.clone();
                                    modals.log_loaded_key.clear();
                                    modals.active = ActiveModal::LogViewer;
                                }
                                let chan_muted = sess
                                    .char_settings
                                    .conversation_settings
                                    .get(&conv_key)
                                    .map(|s| s.muted)
                                    .unwrap_or(false);
                                let chan_set_tip = if chan_muted {
                                    "Channel settings (Muted)"
                                } else {
                                    "Channel settings (mute, logging, notifications, highlights)"
                                };
                                if header_icon_button(
                                    ui,
                                    IconKind::Settings,
                                    None,
                                    false,
                                    if chan_muted { Some(palette.warning) } else { None },
                                    if chan_muted { palette.warning } else { palette.text_muted },
                                    palette.text_primary,
                                    palette.sidebar_bg,
                                    palette.accent,
                                    chan_set_tip,
                                )
                                .clicked()
                                {
                                    modals.conv_settings_key.clear();
                                    modals.active = ActiveModal::ConversationSettings;
                                }
                                if header_icon_button(
                                    ui,
                                    IconKind::AlertTriangle,
                                    None,
                                    false,
                                    None,
                                    palette.text_muted,
                                    palette.danger,
                                    palette.sidebar_bg,
                                    palette.danger,
                                    "Report to Staff",
                                )
                                .clicked()
                                {
                                    modals.active = ActiveModal::ReportDialog;
                                }

                                // Right-aligned View Mode & Find Controls
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if header_icon_button(
                                        ui,
                                        IconKind::Search,
                                        None,
                                        *show_find_bar,
                                        None,
                                        palette.text_muted,
                                        palette.text_primary,
                                        palette.sidebar_bg,
                                        palette.accent,
                                        "Find in Conversation (Ctrl+F)",
                                    )
                                    .clicked()
                                    {
                                        *show_find_bar = !*show_find_bar;
                                    }
                                    let server_mode = conv_chan_id
                                        .as_deref()
                                        .and_then(|id| sess.channels.get(&id.to_lowercase()))
                                        .map(|c| c.mode)
                                        .unwrap_or(ChannelMode::Both);
                                    if server_mode == ChannelMode::Both {
                                        let mut cur = sess.active_conversation().view_mode;
                                        let mut changed = false;
                                        for (m, lbl) in [(ChannelMode::Both, "Both"), (ChannelMode::Ads, "Ads"), (ChannelMode::Chat, "Chat")] {
                                            if ui.selectable_value(&mut cur, m, lbl).changed() {
                                                changed = true;
                                            }
                                        }
                                        if changed {
                                            sess.active_conversation_mut().view_mode = cur;
                                            sess.char_settings.channel_modes.insert(conv_key.clone(), cur);
                                            sess.save_char_settings();
                                        }
                                    }
                                });
                            }
                        }
                    });

                    // Expandable Channel Description Panel
                    if conv_kind == ConversationKind::Channel && sess.active_conversation().show_description {
                        if let Some(cid) = &conv_chan_id {
                            if let Some(desc) = sess.channels.get(&cid.to_lowercase()).map(|c| c.description.clone()) {
                                ui.separator();
                                ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                                    let parser = BBCodeParser::chat()
                                        .with_disallowed(general.disallowed_tags.clone());
                                    let nodes = parser.parse(&desc);
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size * 0.92,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &format!("desc:{cid}"),
                                        hover_preview_links: true,
                                        inlines: None,
                                        underline_users: true,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, &mut actions);
                                    }
                                });
                            }
                        }
                    }
                });

            // Optional Inline Find Bar (`Ctrl+F`)
            if *show_find_bar {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label("Find:");
                    ui.add(egui::TextEdit::singleline(find_query).desired_width(240.0));
                    if ui.small_button("×").clicked() {
                        *show_find_bar = false;
                        find_query.clear();
                    }
                });
            }

            // Auto-Posting Ads Banner
            if conv_kind == ConversationKind::Channel && sess.active_conversation().ad_runner.active {
                ui.add_space(4.0);
                let rem = sess.active_conversation().ad_runner.remaining_next_auto_secs().unwrap_or(0);
                let preview = sess
                    .active_conversation()
                    .ad_runner
                    .current_ad()
                    .unwrap_or("")
                    .chars()
                    .take(80)
                    .collect::<String>();
                egui::Frame::new()
                    .fill(palette.highlight_bg)
                    .corner_radius(4.0)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!("📢 Auto-Ads active (next in {}m {}s): {preview}...", rem / 60, rem % 60)).small());
                            if ui.small_button("Skip").clicked() {
                                sess.active_conversation_mut().ad_runner.skip_current();
                            }
                            if ui.small_button("Renew +3h").clicked() {
                                sess.active_conversation_mut().ad_runner.renew();
                            }
                            if ui.small_button("Stop").clicked() {
                                sess.active_conversation_mut().ad_runner.stop();
                            }
                        });
                    });
            }

            ui.add_space(4.0);

            // 2. Message List Area (leaves exact room at bottom for toolbar + auto-expanding input up to 3x)
            let base_input_h = 74.0_f32;
            let max_input_h = base_input_h * 3.0;
            let draft_text = sess.active_conversation().entered_text();
            let draft_wrap_w = (ui.available_width() - 32.0).max(120.0);
            let measured_text_h = if draft_text.is_empty() {
                0.0
            } else {
                ui.painter()
                    .layout(
                        draft_text.to_string(),
                        egui::FontId::proportional(general.font_size),
                        palette.text_primary,
                        draft_wrap_w,
                    )
                    .size()
                    .y
            };
            let target_input_h = (measured_text_h + 28.0).clamp(base_input_h, max_input_h);
            let input_box_h = ctx.animate_value_with_time(
                egui::Id::new(("chat_input_box_h", &conv_key)),
                target_input_h,
                0.08,
            );

            let bottom_reserved = 54.0
                + input_box_h
                + if *show_bbcode_preview { 64.0 } else { 0.0 }
                + if *show_color_picker { 68.0 } else { 0.0 };
            let feed_height = (ui.available_height() - bottom_reserved).max(120.0);

            let messages_snapshot: Vec<ChatMessage> = sess
                .active_conversation()
                .visible_messages()
                .iter()
                .cloned()
                .collect();
            let last_read_id = sess.active_conversation().last_read_id;
            let parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
            let find_low = find_query.to_lowercase();

            let scroll_out = ScrollArea::vertical()
                .id_salt(format!("msg_scroll:{conv_key}"))
                .max_height(feed_height)
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut groups: Vec<Vec<&ChatMessage>> = Vec::new();
                    let can_group_mode =
                        general.layout_mode == ChatLayoutMode::Modern && general.message_grouping;

                    for msg in &messages_snapshot {
                        if !find_low.is_empty()
                            && !msg.text.to_lowercase().contains(&find_low)
                            && !msg.sender.to_lowercase().contains(&find_low)
                        {
                            continue;
                        }

                        let fuse_with_prev = can_group_mode
                            && matches!(
                                msg.msg_type,
                                LogMessageType::Message | LogMessageType::Action
                            )
                            && !msg.sender.is_empty()
                            && groups
                                .last()
                                .and_then(|g| g.last().copied())
                                .map(|prev| {
                                    last_read_id != Some(prev.id)
                                        && prev.msg_type == msg.msg_type
                                        && prev.sender == msg.sender
                                        && prev.is_highlight == msg.is_highlight
                                        && prev.is_own == msg.is_own
                                })
                                .unwrap_or(false);

                        if fuse_with_prev {
                            groups.last_mut().unwrap().push(msg);
                        } else {
                            groups.push(vec![msg]);
                        }
                    }

                    for group in &groups {
                        render_chat_message_group(
                            ui,
                            group,
                            conv_kind == ConversationKind::Private,
                            conv_kind == ConversationKind::Console,
                            &parser,
                            sess,
                            general,
                            palette,
                            images,
                            expanded_ads,
                            revealed_spoilers,
                            collapsed_embeds,
                            &mut actions,
                        );

                        if group
                            .last()
                            .map(|m| last_read_id == Some(m.id))
                            .unwrap_or(false)
                        {
                            ui.add(egui::Separator::default().spacing(4.0));
                        }
                    }
                });

            ui.separator();

            // 3. Floating Typing Indicator Overlay (renders above the chat feed so it never shifts the input)
            if conv_kind == ConversationKind::Private {
                let typing_state = sess.active_conversation().typing_status;
                let is_active = typing_state != TypingStatus::Clear;
                let fade_id = egui::Id::new(("typing_overlay_fade", &conv_key));
                let last_label_id = egui::Id::new(("typing_overlay_last_lbl", &conv_key));
                let fade = ctx.animate_bool_with_time(fade_id, is_active, 0.22);

                if is_active {
                    let lbl = match typing_state {
                        TypingStatus::Typing => format!("{conv_name} is typing"),
                        TypingStatus::Paused => format!("{conv_name} has entered text"),
                        TypingStatus::Clear => String::new(),
                    };
                    ctx.data_mut(|d| d.insert_temp(last_label_id, (lbl, typing_state == TypingStatus::Typing)));
                }

                if fade > 0.01 {
                    let (label_text, animate_dots) = ctx
                        .data(|d| d.get_temp::<(String, bool)>(last_label_id))
                        .unwrap_or_else(|| (format!("{conv_name} is typing"), true));
                    let chat_rect = scroll_out.inner_rect;
                    let slide_y = (1.0 - fade) * 6.0;
                    let anchor = egui::pos2(chat_rect.min.x + 12.0, chat_rect.max.y - 34.0 + slide_y);

                    let bg_a = (228.0 * fade) as u8;
                    let border_a = (150.0 * fade) as u8;
                    let text_a = (240.0 * fade) as u8;
                    let shadow_a = (115.0 * fade) as u8;
                    let bg_col = Color32::from_rgba_unmultiplied(
                        palette.panel_bg.r(),
                        palette.panel_bg.g(),
                        palette.panel_bg.b(),
                        bg_a,
                    );
                    let border_col = Color32::from_rgba_unmultiplied(
                        palette.accent.r(),
                        palette.accent.g(),
                        palette.accent.b(),
                        border_a,
                    );
                    let text_col = Color32::from_rgba_unmultiplied(
                        palette.text_primary.r(),
                        palette.text_primary.g(),
                        palette.text_primary.b(),
                        text_a,
                    );
                    let dot_col = Color32::from_rgba_unmultiplied(
                        palette.accent_hover.r(),
                        palette.accent_hover.g(),
                        palette.accent_hover.b(),
                        text_a,
                    );

                    egui::Area::new(egui::Id::new(("typing_overlay_area", &conv_key)))
                        .order(egui::Order::Foreground)
                        .fixed_pos(anchor)
                        .interactable(false)
                        .show(ctx, |ui| {
                            egui::Frame::new()
                                .fill(bg_col)
                                .stroke(Stroke::new(1.0_f32, border_col))
                                .corner_radius(13.0)
                                .inner_margin(egui::Margin::symmetric(11, 5))
                                .shadow(egui::epaint::Shadow {
                                    offset: [0, 4],
                                    blur: 14,
                                    spread: 1,
                                    color: Color32::from_black_alpha(shadow_a),
                                })
                                .show(ui, |ui| {
                                    ui.horizontal_centered(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        // Animated 3-dot wave when actively typing
                                        let (dots_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(22.0, 14.0),
                                            Sense::empty(),
                                        );
                                        let t = ctx.input(|i| i.time) as f32;
                                        for i in 0..3 {
                                            let bob = if animate_dots {
                                                ((t * 6.5 - i as f32 * 0.9).sin().max(0.0)) * 3.5
                                            } else {
                                                0.0
                                            };
                                            let cx = dots_rect.min.x + 4.0 + i as f32 * 7.0;
                                            let cy = dots_rect.center().y + 1.5 - bob;
                                            ui.painter().circle_filled(
                                                egui::pos2(cx, cy),
                                                2.4,
                                                dot_col,
                                            );
                                        }
                                        if animate_dots {
                                            ctx.request_repaint();
                                        }
                                        ui.label(
                                            RichText::new(label_text)
                                                .small()
                                                .italics()
                                                .color(text_col),
                                        );
                                    });
                                });
                        });
                }
            }
            if let Some(info) = sess.active_conversation().info_text.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(palette.accent_hover, info);
                    if ui.small_button("×").clicked() {
                        sess.active_conversation_mut().info_text = None;
                    }
                });
            }
            if let Some(err) = sess.active_conversation().error_text.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(palette.danger, err);
                    if ui.small_button("×").clicked() {
                        sess.active_conversation_mut().error_text = None;
                    }
                });
            }

            // 4. BBCode Keyboard Shortcuts, Ctrl+D Color Autocomplete, & Icon Formatting Toolbar
            let text_edit_id = egui::Id::new(format!("chat_input:{conv_key}"));
            let mut input_changed = false;
            let mut apply_color_choice: Option<BBCodeColor> = None;
            let mut wrap_tag: Option<(&str, &str)> = None;

            // Handle Ctrl+D color type-to-autocomplete mode (consumes keys before TextEdit)
            if *show_color_picker {
                let mut close_picker = false;
                let mut enter_pick = false;
                let mut typed_chars = Vec::new();
                let mut backspace = false;

                ctx.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                        close_picker = true;
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                        backspace = true;
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                        enter_pick = true;
                    }
                    i.events.retain(|ev| match ev {
                        egui::Event::Text(s) => {
                            for ch in s.chars() {
                                if ch.is_ascii_alphabetic() {
                                    typed_chars.push(ch.to_ascii_lowercase());
                                }
                            }
                            false
                        }
                        _ => true,
                    });
                });

                if close_picker {
                    *show_color_picker = false;
                    color_picker_buffer.clear();
                    ctx.memory_mut(|m| m.request_focus(text_edit_id));
                } else {
                    if backspace {
                        color_picker_buffer.pop();
                    }
                    for ch in typed_chars {
                        color_picker_buffer.push(ch);
                    }
                    let prefix = color_picker_buffer.to_ascii_lowercase();
                    let matches: Vec<BBCodeColor> = BBCodeColor::ALL
                        .iter()
                        .copied()
                        .filter(|c| prefix.is_empty() || c.as_str().starts_with(&prefix))
                        .collect();

                    if !prefix.is_empty() {
                        if matches.len() == 1 {
                            apply_color_choice = Some(matches[0]);
                        } else if let Some(&exact) = matches.iter().find(|c| c.as_str() == prefix) {
                            apply_color_choice = Some(exact);
                        } else if enter_pick {
                            if let Some(&first) = matches.first() {
                                apply_color_choice = Some(first);
                            }
                        }
                    } else if enter_pick {
                        if let Some(&first) = matches.first() {
                            apply_color_choice = Some(first);
                        }
                    }
                }
            } else if modals.active == ActiveModal::None
                && ctx.memory(|m| m.has_focus(text_edit_id))
            {
                // Horizon BBCode keyboard shortcuts (Ctrl/Cmd + key)
                let mut open_color = false;
                let mut open_eicon = false;
                let mut toggle_preview = false;
                ctx.input_mut(|i| {
                    let cmd_only = egui::Modifiers::COMMAND;
                    let cmd_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
                    if i.consume_key(cmd_shift, egui::Key::P) {
                        toggle_preview = true;
                    } else if i.consume_key(cmd_only, egui::Key::B) {
                        wrap_tag = Some(("[b]", "[/b]"));
                    } else if i.consume_key(cmd_only, egui::Key::I) {
                        wrap_tag = Some(("[i]", "[/i]"));
                    } else if i.consume_key(cmd_only, egui::Key::U) {
                        wrap_tag = Some(("[u]", "[/u]"));
                    } else if i.consume_key(cmd_only, egui::Key::S) {
                        wrap_tag = Some(("[s]", "[/s]"));
                    } else if i.consume_key(cmd_only, egui::Key::D) {
                        open_color = true;
                    } else if i.consume_key(cmd_only, egui::Key::ArrowUp) {
                        wrap_tag = Some(("[sup]", "[/sup]"));
                    } else if i.consume_key(cmd_only, egui::Key::ArrowDown) {
                        wrap_tag = Some(("[sub]", "[/sub]"));
                    } else if i.consume_key(cmd_only, egui::Key::L) {
                        wrap_tag = Some(("[url=]", "[/url]"));
                    } else if i.consume_key(cmd_only, egui::Key::R) {
                        wrap_tag = Some(("[user]", "[/user]"));
                    } else if i.consume_key(cmd_only, egui::Key::O) {
                        wrap_tag = Some(("[icon]", "[/icon]"));
                    } else if i.consume_key(cmd_only, egui::Key::E) {
                        open_eicon = true;
                    } else if i.consume_key(cmd_only, egui::Key::K) {
                        wrap_tag = Some(("[spoiler]", "[/spoiler]"));
                    } else if i.consume_key(cmd_only, egui::Key::N) {
                        wrap_tag = Some(("[noparse]", "[/noparse]"));
                    }
                });
                if toggle_preview {
                    *show_bbcode_preview = !*show_bbcode_preview;
                }
                if open_color {
                    *show_color_picker = true;
                    color_picker_buffer.clear();
                }
                if open_eicon {
                    modals.active = ActiveModal::EIconPicker;
                }
            }

            // Color Autocomplete Popover (opens above toolbar via Ctrl+D or Eyedropper button)
            if *show_color_picker {
                let prefix = color_picker_buffer.to_ascii_lowercase();
                let matches: Vec<BBCodeColor> = BBCodeColor::ALL
                    .iter()
                    .copied()
                    .filter(|c| prefix.is_empty() || c.as_str().starts_with(&prefix))
                    .collect();

                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if prefix.is_empty() {
                                ui.label(
                                    RichText::new("🎨 Pick a color or start typing (e.g. r=red, blu=blue, pu=purple) • Esc to cancel")
                                        .small()
                                        .color(palette.text_muted),
                                );
                            } else if matches.is_empty() {
                                ui.label(
                                    RichText::new(format!("No color matches \"{prefix}\" (Backspace to edit)"))
                                        .small()
                                        .color(palette.danger),
                                );
                            } else {
                                ui.label(
                                    RichText::new(format!("Color: \"{prefix}\" →"))
                                        .small()
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                for m in &matches {
                                    let (r, g, b) = m.rgb(palette.dark);
                                    if ui
                                        .small_button(
                                            RichText::new(m.as_str())
                                                .strong()
                                                .color(Color32::from_rgb(r, g, b)),
                                        )
                                        .clicked()
                                    {
                                        apply_color_choice = Some(*m);
                                    }
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("×").clicked() {
                                    *show_color_picker = false;
                                    color_picker_buffer.clear();
                                    ctx.memory_mut(|m| m.request_focus(text_edit_id));
                                }
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            for c in BBCodeColor::ALL {
                                let is_match = prefix.is_empty() || c.as_str().starts_with(&prefix);
                                let (r, g, b) = c.rgb(palette.dark);
                                let fill = if is_match {
                                    Color32::from_rgb(r, g, b)
                                } else {
                                    Color32::from_rgba_unmultiplied(r, g, b, 45)
                                };
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::splat(22.0), Sense::click());
                                let resp = resp.on_hover_text(c.as_str());
                                let stroke = if resp.hovered() || (!prefix.is_empty() && is_match) {
                                    Stroke::new(2.0_f32, Color32::WHITE)
                                } else {
                                    Stroke::new(1.0_f32, palette.border)
                                };
                                ui.painter().rect(
                                    rect,
                                    4.0,
                                    fill,
                                    stroke,
                                    egui::StrokeKind::Inside,
                                );
                                if resp.clicked() {
                                    apply_color_choice = Some(c);
                                }
                            }
                        });
                    });
                ui.add_space(4.0);
            }

            let is_sending_ads = conv_kind == ConversationKind::Channel && sess.active_conversation().is_sending_ads;
            let max_bytes = match conv_kind {
                ConversationKind::Channel if is_sending_ads => sess.vars.lfrp_max,
                ConversationKind::Channel => sess.vars.chat_max,
                ConversationKind::Private => sess.vars.priv_max,
                ConversationKind::Console => 4096,
            };
            let mut should_send = false;

            // Unified Editor Bar: [Aa + BBCode Icons] on left, [Byte Count + Mode Toggle + Send] on right
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let rest = palette.text_muted;
                let hov_bg = palette.panel_bg;
                let hov_fg = palette.text_primary;

                if toolbar_glyph_button(
                    ui,
                    RichText::new("Aa")
                        .strong()
                        .size(12.5)
                        .color(if *show_bbcode_toolbar { palette.accent_hover } else { rest }),
                    "Toggle BBCode Formatting Icons",
                    hov_bg,
                )
                .clicked()
                {
                    *show_bbcode_toolbar = !*show_bbcode_toolbar;
                }

                if *show_bbcode_toolbar {
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("B").strong().size(14.5).color(hov_fg),
                        "Bold (Ctrl+B)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[b]", "[/b]"));
                    }
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("I").italics().size(14.5).color(hov_fg),
                        "Italic (Ctrl+I)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[i]", "[/i]"));
                    }
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("U").underline().size(14.0).color(hov_fg),
                        "Underline (Ctrl+U)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[u]", "[/u]"));
                    }
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("S").strikethrough().size(14.0).color(hov_fg),
                        "Strikethrough (Ctrl+S)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[s]", "[/s]"));
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::Eyedropper,
                        "Text Color (Ctrl+D — type to autocomplete)",
                        *show_color_picker,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        *show_color_picker = !*show_color_picker;
                        color_picker_buffer.clear();
                    }
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("x²").size(13.0).color(rest),
                        "Superscript (Ctrl+Up)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[sup]", "[/sup]"));
                    }
                    if toolbar_glyph_button(
                        ui,
                        RichText::new("x₂").size(13.0).color(rest),
                        "Subscript (Ctrl+Down)",
                        hov_bg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[sub]", "[/sub]"));
                    }

                    ui.separator();

                    if toolbar_icon_button(
                        ui,
                        IconKind::Link,
                        "Insert URL (Ctrl+L)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[url=]", "[/url]"));
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::User,
                        "Character Link [user] (Ctrl+R)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[user]", "[/user]"));
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::UserCircle,
                        "Character Avatar [icon] (Ctrl+O)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[icon]", "[/icon]"));
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::Smile,
                        "EIcon Picker (Ctrl+E)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        modals.active = ActiveModal::EIconPicker;
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::EyeSlash,
                        "Spoiler (Ctrl+K)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[spoiler]", "[/spoiler]"));
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::Ban,
                        "No-Parse (Ctrl+N)",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        wrap_tag = Some(("[noparse]", "[/noparse]"));
                    }

                    ui.separator();

                    if toolbar_icon_button(
                        ui,
                        IconKind::Eye,
                        "Toggle BBCode Preview (Ctrl+Shift+P)",
                        *show_bbcode_preview,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        *show_bbcode_preview = !*show_bbcode_preview;
                    }
                    if toolbar_icon_button(
                        ui,
                        IconKind::HelpCircle,
                        "Slash Commands Help",
                        false,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        modals.active = ActiveModal::CommandHelp;
                    }
                    if general.image_uploader.enabled && conv_kind != ConversationKind::Console {
                        if toolbar_icon_button(
                            ui,
                            IconKind::ImageUpload,
                            &format!(
                                "Upload Image via {} (or Drag & Drop / Ctrl+V)",
                                ImageUploadManager::active_provider_label(&general.image_uploader)
                            ),
                            false,
                            rest,
                            hov_bg,
                            palette.accent,
                            hov_fg,
                        )
                        .clicked()
                        {
                            actions.push(ModalAction::PickImageToUpload(conv_key.clone()));
                        }
                    }
                }

                // Right-aligned controls on the exact same bar: Chat/Ad mode toggle
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if conv_kind == ConversationKind::Channel {
                        let server_mode = conv_chan_id
                            .as_deref()
                            .and_then(|id| sess.channels.get(&id.to_lowercase()))
                            .map(|c| c.mode)
                            .unwrap_or(ChannelMode::Both);
                        if server_mode == ChannelMode::Both {
                            let cd = sess.active_conversation().ad_runner.remaining_manual_cooldown_secs();
                            let lbl = if is_sending_ads {
                                if cd > 0 { format!("Ad ({}m{}s)", cd / 60, cd % 60) } else { "Ad".into() }
                            } else {
                                "Chat".into()
                            };
                            let pill_fill = if is_sending_ads { palette.highlight_bg } else { palette.panel_bg };
                            if ui
                                .add(
                                    egui::Button::new(RichText::new(lbl).small().strong())
                                        .fill(pill_fill)
                                        .min_size(Vec2::new(46.0, 24.0)),
                                )
                                .on_hover_text("Toggle Chat vs RP Ad sending")
                                .clicked()
                            {
                                let c = sess.active_conversation_mut();
                                c.is_sending_ads = !c.is_sending_ads;
                            }
                        }
                    }
                });
            });

            // Apply chosen color or BBCode tag wrapping selection cleanly
            if let Some(color) = apply_color_choice {
                let open = format!("[color={}]", color.as_str());
                wrap_selection_with_bbcode(
                    ctx,
                    text_edit_id,
                    sess.active_conversation_mut().entered_text_mut(),
                    &open,
                    "[/color]",
                );
                *show_color_picker = false;
                color_picker_buffer.clear();
                input_changed = true;
            }
            if let Some((open_t, close_t)) = wrap_tag {
                wrap_selection_with_bbcode(
                    ctx,
                    text_edit_id,
                    sess.active_conversation_mut().entered_text_mut(),
                    open_t,
                    close_t,
                );
                input_changed = true;
            }

            if *show_bbcode_preview {
                let preview_text = sess.active_conversation().entered_text().to_string();
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        ScrollArea::vertical().max_height(52.0).show(ui, |ui| {
                            let nodes = parser.parse(&preview_text);
                            let mut rctx = BBCodeRenderCtx {
                                palette,
                                colorblind: general.colorblind_mode,
                                show_gender_markers: general.show_gender_markers,
                                animated_eicons: general.animated_eicons,
                                base_font_size: general.font_size,
                                characters: &sess.characters,
                                images,
                                revealed_spoilers,
                                scope_id: "bbcode_preview",
                                hover_preview_links: true,
                                inlines: None,
                                underline_users: true,
                            };
                            let _ = render_bbcode(ui, &nodes, &mut rctx);
                        });
                    });
            }

            // 4b. Active image upload progress bars for this conversation
            let mut dismiss_upload_id: Option<u64> = None;
            let active_for_conv: Vec<usize> = uploader
                .uploads
                .iter()
                .enumerate()
                .filter(|(_, u)| !u.is_test && u.target_conv_key == conv_key)
                .map(|(i, _)| i)
                .collect();
            for idx in active_for_conv {
                let u = &uploader.uploads[idx];
                let is_err = matches!(u.phase, UploadPhase::Error(_));
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(if is_err { palette.warn_bg } else { palette.panel_bg })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if is_err { palette.danger } else { palette.accent },
                    ))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("⬆ {}", u.filename))
                                    .small()
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            ui.label(
                                RichText::new(format!("({})", u.provider_label))
                                    .small()
                                    .color(palette.text_muted),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if is_err {
                                    if ui.small_button("×").clicked() {
                                        dismiss_upload_id = Some(u.id);
                                    }
                                }
                                let status_str = match &u.phase {
                                    UploadPhase::Optimizing => "Optimizing image...".into(),
                                    UploadPhase::Uploading => {
                                        let sent_kb = u.bytes_sent.load(Ordering::Relaxed) / 1024;
                                        let tot_kb =
                                            (u.total_bytes.load(Ordering::Relaxed) / 1024).max(1);
                                        let pct = (u.progress_fraction() * 100.0).round() as u32;
                                        format!("Uploading {sent_kb} / {tot_kb} KB ({pct}%)")
                                    }
                                    UploadPhase::WaitingResponse => {
                                        "Waiting for host response...".into()
                                    }
                                    UploadPhase::Error(e) => format!("Failed: {e}"),
                                };
                                ui.label(
                                    RichText::new(status_str)
                                        .small()
                                        .color(if is_err {
                                            palette.danger
                                        } else {
                                            palette.accent_hover
                                        }),
                                );
                            });
                        });
                        if !is_err {
                            ui.add_space(3.0);
                            ui.add(
                                egui::ProgressBar::new(u.progress_fraction())
                                    .desired_height(6.0)
                                    .animate(true)
                                    .fill(palette.accent),
                            );
                        }
                    });
            }
            if let Some(id) = dismiss_upload_id {
                uploader.dismiss(id);
            }

            // 5. Full-width, full-bleed Chat Input filling everything below the toolbar
            ui.add_space(4.0);
            let pasted_url = intercept_bbcode_url_paste(
                ui.ctx(),
                text_edit_id,
                sess.active_conversation_mut().entered_text_mut(),
            );
            if pasted_url {
                input_changed = true;
            } else if general.image_uploader.enabled
                && conv_kind != ConversationKind::Console
                && modals.active == ActiveModal::None
                && ctx.memory(|m| m.has_focus(text_edit_id))
            {
                // Detect Ctrl+V (without Shift) when no text was pasted — check OS clipboard for an image
                let (ctrl_v, has_text_paste) = ctx.input(|i| {
                    let cv = (i.modifiers.ctrl || i.modifiers.mac_cmd)
                        && !i.modifiers.shift
                        && i.key_pressed(egui::Key::V);
                    let txt = i.events.iter().any(|ev| match ev {
                        egui::Event::Paste(s) => !s.is_empty(),
                        _ => false,
                    });
                    (cv, txt)
                });
                if ctrl_v && !has_text_paste {
                    if let Some((fname, img_bytes)) = uploader::read_clipboard_image() {
                        uploader.start_upload(
                            rt_handle,
                            ctx.clone(),
                            conv_key.clone(),
                            fname,
                            img_bytes,
                            general.image_uploader.clone(),
                        );
                    }
                }
            }

            // Drag & Drop image upload (hover overlay + dropped files)
            if general.image_uploader.enabled
                && conv_kind != ConversationKind::Console
                && modals.active == ActiveModal::None
            {
                let hovered_files = ctx.input(|i| i.raw.hovered_files.clone());
                if !hovered_files.is_empty() {
                    let screen = ctx.screen_rect();
                    egui::Area::new(egui::Id::new("img_drop_overlay"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(screen.min)
                        .interactable(false)
                        .show(ctx, |ui| {
                            let painter = ui.painter();
                            painter.rect_filled(
                                screen,
                                0.0,
                                Color32::from_rgba_unmultiplied(12, 16, 26, 170),
                            );
                            let box_rect = egui::Rect::from_center_size(
                                screen.center(),
                                Vec2::new(380.0, 140.0),
                            );
                            painter.rect_filled(box_rect, 12.0, palette.panel_bg);
                            painter.rect_stroke(
                                box_rect,
                                12.0,
                                Stroke::new(2.0_f32, palette.accent),
                                egui::StrokeKind::Inside,
                            );
                            let provider =
                                ImageUploadManager::active_provider_label(&general.image_uploader);
                            painter.text(
                                box_rect.center() - Vec2::new(0.0, 14.0),
                                egui::Align2::CENTER_CENTER,
                                "Drop image to upload",
                                egui::FontId::proportional(20.0),
                                palette.text_primary,
                            );
                            painter.text(
                                box_rect.center() + Vec2::new(0.0, 16.0),
                                egui::Align2::CENTER_CENTER,
                                format!("Uploading via {provider} → inserts link into chat"),
                                egui::FontId::proportional(13.0),
                                palette.accent_hover,
                            );
                        });
                }

                let dropped_files = ctx.input(|i| i.raw.dropped_files.clone());
                for file in dropped_files {
                    if let Some(bytes) = file.bytes {
                        let fname = if file.name.is_empty() {
                            "dropped.png".to_string()
                        } else {
                            file.name.clone()
                        };
                        uploader.start_upload(
                            rt_handle,
                            ctx.clone(),
                            conv_key.clone(),
                            fname,
                            bytes.to_vec(),
                            general.image_uploader.clone(),
                        );
                    } else if let Some(path) = file.path {
                        if uploader::is_supported_image_path(&path) {
                            if let Ok(bytes) = std::fs::read(&path) {
                                let fname = path
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("dropped.png")
                                    .to_string();
                                uploader.start_upload(
                                    rt_handle,
                                    ctx.clone(),
                                    conv_key.clone(),
                                    fname,
                                    bytes,
                                    general.image_uploader.clone(),
                                );
                            }
                        }
                    }
                }
            }
            let enter_only = !*show_color_picker
                && general.enter_send
                && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);

            let input_fill = if is_sending_ads {
                palette.highlight_bg
            } else {
                palette.input_bg
            };
            let rem_h = ui.available_height().max(base_input_h);

            let input_frame = egui::Frame::new()
                .fill(input_fill)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height((rem_h - 14.0).max(56.0));
                    ScrollArea::vertical()
                        .id_salt(format!("chat_input_scroll:{conv_key}"))
                        .max_height((rem_h - 14.0).max(56.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let resp = ui.add_sized(
                                Vec2::new(ui.available_width(), (rem_h - 16.0).max(54.0)),
                                egui::TextEdit::multiline(sess.active_conversation_mut().entered_text_mut())
                                    .id(text_edit_id)
                                    .frame(false)
                                    .desired_width(f32::INFINITY)
                                    .hint_text(if conv_kind == ConversationKind::Console {
                                        "Type a /command (e.g. /join Frontpage, /uptime)..."
                                    } else if is_sending_ads {
                                        "Write your Roleplay Ad (LRP)..."
                                    } else {
                                        "Type a message or /command..."
                                    }),
                            );

                            if resp.changed() {
                                input_changed = true;
                            }
                            if resp.has_focus() && enter_only {
                                let buf = sess.active_conversation_mut().entered_text_mut();
                                if buf.ends_with('\n') {
                                    buf.pop();
                                }
                                should_send = true;
                            }
                        });
                });

            // Non-clickable character/byte limit counter painted at the bottom-right inside the text input
            let cur_bytes = sess.active_conversation().entered_text().len();
            let counter_color = if cur_bytes > max_bytes {
                palette.danger
            } else {
                Color32::from_rgba_unmultiplied(
                    palette.text_muted.r(),
                    palette.text_muted.g(),
                    palette.text_muted.b(),
                    190,
                )
            };
            let counter_galley = ui.painter().layout_no_wrap(
                format!("{cur_bytes} / {max_bytes}"),
                egui::FontId::proportional(11.0),
                counter_color,
            );
            let pad = Vec2::new(6.0, 2.0);
            let pill_sz = counter_galley.size() + pad * 2.0;
            let frame_rect = input_frame.response.rect;
            let pill_rect = egui::Rect::from_min_size(
                egui::pos2(
                    frame_rect.max.x - pill_sz.x - 8.0,
                    frame_rect.max.y - pill_sz.y - 5.0,
                ),
                pill_sz,
            );
            let pill_bg = Color32::from_rgba_unmultiplied(
                input_fill.r(),
                input_fill.g(),
                input_fill.b(),
                215,
            );
            ui.painter().rect_filled(pill_rect, 4.0, pill_bg);
            ui.painter()
                .galley(pill_rect.min + pad, counter_galley, counter_color);

            if input_changed && conv_kind == ConversationKind::Private {
                sess.notify_pm_input_changed(&conv_key);
            }
            if should_send {
                sess.send_input(&conv_key, general);
            }
        });

    (actions, do_logout)
}

enum ChannelRowEvent {
    None,
    Select,
    Close,
    TogglePin,
    MoveToGroup(String),
}

#[allow(clippy::too_many_arguments)]
fn render_channel_row(
    ui: &mut egui::Ui,
    name: &str,
    selected: bool,
    is_pinned: bool,
    unread: UnreadState,
    unread_count: usize,
    ads_active: bool,
    palette: &ThemePalette,
    groups: &[ChannelGroup],
    _cid: &str,
) -> ChannelRowEvent {
    let mut event = ChannelRowEvent::None;
    let font_size = ui.style().text_styles[&egui::TextStyle::Body].size * 0.94;
    let row_h = (font_size * 1.65 + 10.0).max(30.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click());

    // Sub-rects: [26px Pin] [Flexible Name] [26px Close]
    let btn_w = 26.0_f32;
    let pin_rect = egui::Rect::from_min_size(row_rect.min, Vec2::new(btn_w, row_h));
    let close_rect = egui::Rect::from_min_size(
        egui::pos2(row_rect.max.x - btn_w, row_rect.min.y),
        Vec2::new(btn_w, row_h),
    );

    let pin_resp = ui
        .interact(pin_rect, row_resp.id.with("pin"), Sense::click())
        .on_hover_text(if is_pinned {
            "Unpin channel"
        } else {
            "Pin channel (auto-join)"
        });
    let close_resp = ui
        .interact(close_rect, row_resp.id.with("close"), Sense::click())
        .on_hover_text("Leave channel");

    let row_hovered = row_resp.hovered() || pin_resp.hovered() || close_resp.hovered();
    let unread_fill = if palette.dark {
        if row_hovered {
            Color32::from_rgb(0x6e, 0x1b, 0x22)
        } else {
            Color32::from_rgb(0x54, 0x14, 0x1a)
        }
    } else if row_hovered {
        Color32::from_rgb(0xf4, 0xc2, 0xc7)
    } else {
        Color32::from_rgb(0xf8, 0xd4, 0xd8)
    };

    let fill = if selected {
        palette.accent
    } else {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => unread_fill,
            UnreadState::None => {
                if row_hovered {
                    palette.border
                } else {
                    palette.panel_bg
                }
            }
        }
    };
    let border_col = if selected {
        palette.accent_hover
    } else if unread == UnreadState::Unread {
        palette.danger
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        row_rect,
        4.0,
        fill,
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    // Left Pin button
    if pin_resp.hovered() {
        painter.rect_filled(
            pin_rect.shrink(3.0),
            4.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
        );
    }
    let pin_col = if is_pinned {
        if selected {
            Color32::WHITE
        } else if unread == UnreadState::Mention {
            Color32::BLACK
        } else {
            Color32::from_rgb(0xf2, 0xcd, 0x00)
        }
    } else if pin_resp.hovered() {
        if selected { Color32::WHITE } else { palette.text_primary }
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 130)
    } else if unread == UnreadState::Mention {
        Color32::from_rgba_unmultiplied(0, 0, 0, 120)
    } else {
        palette.text_muted
    };
    paint_icon(painter, pin_rect.center(), 13.0, IconKind::Pin, pin_col);

    // Right Close button
    if close_resp.hovered() {
        painter.rect_filled(
            close_rect.shrink(3.0),
            4.0,
            Color32::from_rgba_unmultiplied(220, 50, 50, 55),
        );
    }
    let close_col = if close_resp.hovered() {
        palette.danger
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 180)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(40, 40, 40)
    } else {
        palette.text_muted
    };
    paint_icon(painter, close_rect.center(), 12.0, IconKind::Close, close_col);

    // Middle Channel Name + Unread Badge + Active Ad Indicator (clipped cleanly between Pin and Close)
    let text_col = if selected {
        Color32::WHITE
    } else if unread == UnreadState::Mention {
        Color32::BLACK
    } else if unread == UnreadState::Unread {
        palette.text_primary
    } else {
        palette.text_primary
    };
    let mut label = name.to_string();
    if unread_count > 0 {
        label.push_str(&format!(" ({unread_count})"));
    }
    let text_left = pin_rect.max.x + 2.0;
    let text_right = close_rect.min.x - if ads_active { 12.0 } else { 4.0 };
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y),
        egui::pos2(text_right.max(text_left + 8.0), row_rect.max.y),
    );
    let font_size = ui.style().text_styles[&egui::TextStyle::Body].size * 0.94;
    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(font_size), text_col);
    let text_pos = egui::pos2(text_rect.min.x, text_rect.center().y - galley.size().y * 0.5);
    painter.with_clip_rect(text_rect).galley(text_pos, galley, text_col);

    if ads_active {
        painter.circle_filled(
            egui::pos2(close_rect.min.x - 6.0, row_rect.center().y),
            3.5,
            palette.success,
        );
    }

    // Event dispatch (specific sub-buttons take priority over row click)
    if pin_resp.clicked() {
        event = ChannelRowEvent::TogglePin;
    } else if close_resp.clicked() || row_resp.middle_clicked() {
        event = ChannelRowEvent::Close;
    } else if row_resp.clicked() {
        event = ChannelRowEvent::Select;
    }

    row_resp.context_menu(|ui| {
        if ui
            .button(if is_pinned {
                "Unpin Channel"
            } else {
                "Pin Channel (Auto-Join)"
            })
            .clicked()
        {
            event = ChannelRowEvent::TogglePin;
            ui.close_menu();
        }
        for g in groups {
            if ui.button(format!("Move to group '{}'", g.name)).clicked() {
                event = ChannelRowEvent::MoveToGroup(g.id.clone());
                ui.close_menu();
            }
        }
        if ui.button("Leave Channel").clicked() {
            event = ChannelRowEvent::Close;
            ui.close_menu();
        }
    });

    ui.add_space(3.0);
    event
}

enum PmRowEvent {
    None,
    Select,
    Close,
    TogglePin,
    OpenProfile,
}

#[allow(clippy::too_many_arguments)]
fn render_pm_card(
    ui: &mut egui::Ui,
    partner: &str,
    display_name: &str,
    ch_opt: Option<&fchat_protocol::Character>,
    selected: bool,
    is_pinned: bool,
    unread: UnreadState,
    unread_count: usize,
    typing_status: TypingStatus,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> PmRowEvent {
    let mut event = PmRowEvent::None;
    let st = ch_opt.map(|c| c.status).unwrap_or(Status::Offline);

    // Scale card height dynamically with the user's configured font size so status text never clips
    let name_font_sz = (general.font_size * 0.94).max(11.5);
    let sub_font_sz = (general.font_size * 0.80).max(10.5);
    let text_block_h = ((name_font_sz + sub_font_sz) * 1.35 + 4.0).ceil();
    let row_h = (text_block_h + 12.0).max(46.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click());

    // Dedicated Close button rect on the right edge, interacted AFTER row_resp so clicks always register
    let close_sz = 24.0_f32;
    let close_rect = egui::Rect::from_center_size(
        egui::pos2(row_rect.max.x - 16.0, row_rect.center().y),
        Vec2::splat(close_sz),
    );
    let close_resp = ui
        .interact(close_rect, row_resp.id.with("pm_close"), Sense::click())
        .on_hover_text("Close PM");

    let row_hovered = row_resp.hovered() || close_resp.hovered();
    let unread_fill = if palette.dark {
        if row_hovered {
            Color32::from_rgb(0x6e, 0x1b, 0x22)
        } else {
            Color32::from_rgb(0x54, 0x14, 0x1a)
        }
    } else if row_hovered {
        Color32::from_rgb(0xf4, 0xc2, 0xc7)
    } else {
        Color32::from_rgb(0xf8, 0xd4, 0xd8)
    };

    let fill = if selected {
        palette.accent
    } else {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => unread_fill,
            UnreadState::None => {
                if row_hovered {
                    Color32::from_rgba_unmultiplied(
                        palette.panel_bg.r().saturating_add(14),
                        palette.panel_bg.g().saturating_add(14),
                        palette.panel_bg.b().saturating_add(18),
                        255,
                    )
                } else {
                    palette.panel_bg
                }
            }
        }
    };
    let border_col = if selected {
        palette.accent_hover
    } else if unread == UnreadState::Unread {
        palette.danger
    } else if row_hovered {
        palette.accent_hover
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        row_rect,
        6.0,
        fill,
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    // Left avatar with corner status dot badge (scales gently with larger card heights)
    let pad_x = 7.0_f32;
    let mut text_left = row_rect.min.x + pad_x;
    if general.show_avatars {
        let av_sz = (row_h - 12.0).clamp(34.0, 44.0);
        let av_rect = egui::Rect::from_center_size(
            egui::pos2(row_rect.min.x + pad_x + av_sz * 0.5, row_rect.center().y),
            Vec2::splat(av_sz),
        );
        if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), partner) {
            let mut av_ui = ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
            add_avatar_image(&mut av_ui, &tex, sz, av_sz, 5.0, Sense::hover());
        } else {
            ui.painter().rect_filled(av_rect, 5.0, palette.body_bg);
        }
        let dot_center = egui::pos2(av_rect.max.x - 2.5, av_rect.max.y - 2.5);
        ui.painter().circle_filled(dot_center, 4.8, fill);
        ui.painter()
            .circle_filled(dot_center, 3.4, palette.status_color(st));
        text_left = av_rect.max.x + 8.0;
    }

    // Middle text block: bold gender-colored name + unread badge on top, status/typing below
    let name_color = if selected {
        Color32::WHITE
    } else if unread == UnreadState::Mention {
        Color32::BLACK
    } else if let Some(cc) = images.effective_name_color_override(partner) {
        palette.character_name_color(
            Gender::None,
            Some(cc),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    } else if let Some(ch) = ch_opt {
        palette.gender_color(ch.effective_gender(), general.colorblind_mode)
    } else {
        palette.text_primary
    };
    let meta_color = if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 215)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(30, 30, 30)
    } else if typing_status != TypingStatus::Clear {
        palette.accent_hover
    } else {
        palette.text_muted
    };

    let text_right = (close_rect.min.x - 4.0).max(text_left + 12.0);
    let text_top = (row_rect.center().y - text_block_h * 0.5).max(row_rect.min.y + 4.0);
    let text_rect = egui::Rect::from_min_max(
        egui::pos2(text_left, text_top),
        egui::pos2(text_right, (text_top + text_block_h).min(row_rect.max.y - 3.0)),
    );
    let pin_mark = if is_pinned { "📌 " } else { "" };
    let unread_suffix = if unread_count > 0 {
        format!(" ({unread_count})")
    } else {
        String::new()
    };
    let name_str = format!("{pin_mark}{display_name}{unread_suffix}");
    let sub_str = match typing_status {
        TypingStatus::Typing => "✎ Typing...",
        TypingStatus::Paused => "… Entered text",
        TypingStatus::Clear => st.display_name(),
    };

    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    text_ui.set_clip_rect(ui.clip_rect().intersect(text_rect));
    text_ui.spacing_mut().item_spacing.y = 2.0;
    text_ui.add(
        egui::Label::new(
            RichText::new(name_str)
                .strong()
                .size(name_font_sz)
                .color(name_color),
        )
        .truncate()
        .selectable(false),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(sub_str)
                .size(sub_font_sz)
                .color(meta_color),
        )
        .truncate()
        .selectable(false),
    );

    // Right Close icon button
    let painter = ui.painter();
    if close_resp.hovered() {
        painter.rect_filled(
            close_rect,
            4.0,
            Color32::from_rgba_unmultiplied(220, 50, 50, 55),
        );
    }
    let close_col = if close_resp.hovered() {
        palette.danger
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 190)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(40, 40, 40)
    } else {
        palette.text_muted
    };
    paint_icon(painter, close_rect.center(), 12.0, IconKind::Close, close_col);

    if row_hovered && !close_resp.hovered() {
        mark_hovered_character(ui.ctx(), partner);
    }

    // Dispatch events (Close button strictly takes precedence over row click)
    if close_resp.clicked() || row_resp.middle_clicked() {
        event = PmRowEvent::Close;
    } else if row_resp.clicked() {
        event = PmRowEvent::Select;
    }

    row_resp.context_menu(|ui| {
        if ui
            .button(if is_pinned { "Unpin PM" } else { "Pin PM" })
            .clicked()
        {
            event = PmRowEvent::TogglePin;
            ui.close_menu();
        }
        if ui.button("View Profile").clicked() {
            event = PmRowEvent::OpenProfile;
            ui.close_menu();
        }
        if ui.button("Close PM").clicked() {
            event = PmRowEvent::Close;
            ui.close_menu();
        }
    });

    ui.add_space(3.0);
    event
}

/// Sleek modern Console card matching the left sidebar's PM & Channel cards.
fn render_console_card(
    ui: &mut egui::Ui,
    selected: bool,
    unread: UnreadState,
    unread_count: usize,
    general: &GeneralSettings,
    palette: &ThemePalette,
) -> egui::Response {
    let font_sz = (general.font_size * 0.96).max(12.0);
    let row_h = (font_sz * 1.65 + 12.0).max(34.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click());
    let hovered = resp.hovered();

    let unread_fill = if palette.dark {
        if hovered {
            Color32::from_rgb(0x6e, 0x1b, 0x22)
        } else {
            Color32::from_rgb(0x54, 0x14, 0x1a)
        }
    } else if hovered {
        Color32::from_rgb(0xf4, 0xc2, 0xc7)
    } else {
        Color32::from_rgb(0xf8, 0xd4, 0xd8)
    };

    let fill = if selected {
        palette.accent
    } else {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => unread_fill,
            UnreadState::None => {
                if hovered {
                    Color32::from_rgba_unmultiplied(
                        palette.panel_bg.r().saturating_add(14),
                        palette.panel_bg.g().saturating_add(14),
                        palette.panel_bg.b().saturating_add(18),
                        255,
                    )
                } else {
                    palette.panel_bg
                }
            }
        }
    };
    let border_col = if selected || hovered {
        palette.accent_hover
    } else if unread == UnreadState::Unread {
        palette.danger
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        row_rect,
        6.0,
        fill,
        Stroke::new(1.0_f32, border_col),
        egui::StrokeKind::Inside,
    );

    let fg = if selected {
        Color32::WHITE
    } else if unread == UnreadState::Mention {
        Color32::BLACK
    } else {
        palette.text_primary
    };

    let icon_center = egui::pos2(row_rect.min.x + 17.0, row_rect.center().y);
    paint_icon(painter, icon_center, 15.5, IconKind::Home, fg);

    let galley = painter.layout_no_wrap(
        "Console".to_string(),
        egui::FontId::proportional(font_sz),
        fg,
    );
    let text_pos = egui::pos2(row_rect.min.x + 31.0, row_rect.center().y - galley.size().y * 0.5);
    painter.galley(text_pos, galley, fg);

    if unread_count > 0 {
        let badge_g = painter.layout_no_wrap(
            unread_count.to_string(),
            egui::FontId::proportional(11.0),
            Color32::WHITE,
        );
        let pill_w = (badge_g.size().x + 10.0).max(18.0);
        let pill_h = (badge_g.size().y + 4.0).max(16.0);
        let pill_rect = egui::Rect::from_center_size(
            egui::pos2(row_rect.max.x - 10.0 - pill_w * 0.5, row_rect.center().y),
            Vec2::new(pill_w, pill_h),
        );
        let pill_fill = if selected {
            Color32::from_rgba_unmultiplied(255, 255, 255, 50)
        } else {
            palette.danger
        };
        painter.rect_filled(pill_rect, pill_h * 0.5, pill_fill);
        painter.galley(
            egui::pos2(
                pill_rect.center().x - badge_g.size().x * 0.5,
                pill_rect.center().y - badge_g.size().y * 0.5,
            ),
            badge_g,
            Color32::WHITE,
        );
    }

    resp
}

/// Featured slightly larger card for a Character Friend on top of the right sidebar,
/// showing their avatar (including Horizon Portraits/videos) on the left, gender-colored name,
/// and status / custom status line below.
fn render_featured_friend_card(
    ui: &mut egui::Ui,
    ch: &fchat_protocol::Character,
    rank: Option<(ChannelRank, bool)>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> egui::Response {
    let name_color = if ch.is_ignored {
        palette.text_muted
    } else {
        palette.character_name_color(
            ch.effective_gender(),
            images.effective_name_color_override(&ch.name),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    };

    let rank_icon = if ch.is_chat_op {
        "♦ "
    } else {
        match rank {
            Some((ChannelRank::Owner, _)) => "🔑 ",
            Some((ChannelRank::Op, true)) => "🛡 ",
            Some((ChannelRank::Op, false)) => "★ ",
            _ => "",
        }
    };

    let g_mark = if general.show_gender_markers {
        format!("{} ", gender_marker(ch.effective_gender()))
    } else {
        String::new()
    };

    let card_id = ui.make_persistent_id(("feat_friend_card", &ch.name));
    let was_hov = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
    let fill = if was_hov {
        Color32::from_rgba_unmultiplied(
            palette.panel_bg.r().saturating_add(14),
            palette.panel_bg.g().saturating_add(14),
            palette.panel_bg.b().saturating_add(18),
            255,
        )
    } else {
        palette.panel_bg
    };
    let border_col = if was_hov {
        palette.accent_hover
    } else {
        palette.border
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border_col))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Profile pic on the left with a crisp status dot badge in the corner
                if general.show_avatars {
                    let av_sz = 36.0_f32;
                    let av_rect = if let Some((tex, sz)) =
                        images.get_or_load_avatar(ui.ctx(), &ch.name)
                    {
                        add_avatar_image(ui, &tex, sz, av_sz, 5.0, Sense::hover()).rect
                    } else {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(av_sz), Sense::hover());
                        ui.painter().rect_filled(r, 5.0, palette.body_bg);
                        r
                    };
                    let dot_center = egui::pos2(av_rect.max.x - 3.0, av_rect.max.y - 3.0);
                    ui.painter().circle_filled(dot_center, 5.0, fill);
                    ui.painter()
                        .circle_filled(dot_center, 3.6, palette.status_color(ch.status));
                }

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{rank_icon}{g_mark}{}", ch.name))
                                .strong()
                                .color(name_color)
                                .size((general.font_size * 0.96).max(12.0)),
                        )
                        .truncate()
                        .selectable(false),
                    );
                    let status_sub = if !ch.status_text.is_empty() {
                        let plain = fchat_bbcode::strip_bbcode_for_notification(&ch.status_text);
                        let trimmed = plain.trim();
                        if trimmed.is_empty() {
                            ch.status.display_name().to_string()
                        } else {
                            trimmed.to_string()
                        }
                    } else {
                        ch.status.display_name().to_string()
                    };
                    let sub_col = if ch.status_text.is_empty() {
                        palette.status_color(ch.status)
                    } else {
                        palette.text_muted
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(status_sub)
                                .size((general.font_size * 0.80).max(10.5))
                                .color(sub_col),
                        )
                        .truncate()
                        .selectable(false),
                    );
                });
            });
        });

    let resp = frame_resp.response.interact(Sense::click());
    ui.ctx()
        .data_mut(|d| d.insert_temp(card_id, resp.hovered()));

    attach_user_status_hover(&resp, ch);
    resp
}

/// Sleek compact full-width hoverable row for channel members, friends, and bookmarks,
/// always colored according to the character's gender.
fn render_user_list_row(
    ui: &mut egui::Ui,
    ch: &fchat_protocol::Character,
    rank: Option<(ChannelRank, bool)>,
    show_friend_dot: bool,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> egui::Response {
    let name_color = if ch.is_ignored {
        palette.text_muted
    } else {
        palette.character_name_color(
            ch.effective_gender(),
            images.effective_name_color_override(&ch.name),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    };

    let rank_icon = if ch.is_chat_op {
        "♦ "
    } else {
        match rank {
            Some((ChannelRank::Owner, _)) => "🔑 ",
            Some((ChannelRank::Op, true)) => "🛡 ",
            Some((ChannelRank::Op, false)) => "★ ",
            _ => "",
        }
    };

    let g_mark = if general.show_gender_markers {
        format!("{} ", gender_marker(ch.effective_gender()))
    } else {
        String::new()
    };

    let row_id = ui.make_persistent_id(("user_row", &ch.name));
    let was_hov = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(row_id).unwrap_or(false));
    let fill = if was_hov {
        palette.panel_bg
    } else {
        Color32::TRANSPARENT
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // Crisp painted status dot (cleaner & better aligned than raw Unicode glyph)
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.6, palette.status_color(ch.status));

                let is_friend_or_bm = show_friend_dot && (ch.is_friend || ch.is_bookmarked);
                let name_max_w = (ui.available_width() - if is_friend_or_bm { 14.0 } else { 2.0 }).max(40.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(name_max_w, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!("{rank_icon}{g_mark}{}", ch.name))
                                    .color(name_color)
                                    .size((general.font_size * 0.94).max(11.5)),
                            )
                            .truncate()
                            .selectable(false),
                        );
                    },
                );

                if is_friend_or_bm {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (bm_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(bm_rect.center(), 2.8, palette.bookmark);
                    });
                }
            });
        });

    let resp = frame_resp.response.interact(Sense::click());
    ui.ctx()
        .data_mut(|d| d.insert_temp(row_id, resp.hovered()));

    attach_user_status_hover(&resp, ch);
    resp
}

fn attach_user_status_hover(resp: &egui::Response, ch: &fchat_protocol::Character) {
    if resp.hovered() {
        mark_hovered_character(&resp.ctx, &ch.name);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_character_hover_card(
    ctx: &egui::Context,
    name: &str,
    sess: &ChatSession,
    memos: &HashMap<String, (u64, String)>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
) {
    let ch = sess.get_character(name);
    let display_name = ch.map(|c| c.name.as_str()).unwrap_or(name);
    let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
    let status = ch.map(|c| c.status).unwrap_or(Status::Offline);
    let status_text = ch.map(|c| c.status_text.as_str()).unwrap_or("");
    let is_friend = ch.map(|c| c.is_friend || c.is_character_friend).unwrap_or(false);
    let is_bookmarked = ch.map(|c| c.is_bookmarked).unwrap_or(false);
    let is_chat_op = ch.map(|c| c.is_chat_op).unwrap_or(false);
    let memo_text = memos
        .get(&display_name.to_lowercase())
        .map(|(_, m)| m.trim())
        .filter(|m| !m.is_empty());

    let name_color = palette.character_name_color(
        gender,
        images.effective_name_color_override(display_name),
        general.colorblind_mode,
        general.show_horizon_name_colors,
    );
    let status_col = palette.status_color(status);
    let screen = ctx.screen_rect();
    let card_width = 360.0_f32.min((screen.width() - 24.0).max(240.0));
    let pointer_in_top_left = ctx
        .input(|i| i.pointer.hover_pos())
        .map(|p| p.x < screen.min.x + card_width + 44.0 && p.y < screen.min.y + 320.0)
        .unwrap_or(false);
    let card_pos = if pointer_in_top_left {
        egui::pos2(
            (screen.max.x - card_width - 36.0).max(screen.min.x + 12.0),
            screen.min.y + 42.0,
        )
    } else {
        screen.min + Vec2::new(12.0, 42.0)
    };

    egui::Area::new(egui::Id::new("top_left_character_hover_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_pos)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.5_f32, palette.accent))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 2,
                    color: Color32::from_black_alpha(140),
                })
                .show(ui, |ui| {
                    ui.set_width(card_width);
                    ui.horizontal_top(|ui| {
                        // Left: 76x76 profile pic with corner status indicator
                        let av_sz = 76.0_f32;
                        let (av_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(av_sz), Sense::empty());
                        if let Some((tex, sz)) = images.get_or_load_avatar(ctx, display_name) {
                            let mut av_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
                            add_avatar_image(&mut av_ui, &tex, sz, av_sz, 8.0, Sense::empty());
                        } else {
                            ui.painter().rect_filled(av_rect, 8.0, palette.sidebar_bg);
                        }
                        let dot_center = egui::pos2(av_rect.max.x - 4.0, av_rect.max.y - 4.0);
                        ui.painter().circle_filled(dot_center, 7.0, palette.panel_bg);
                        ui.painter().circle_filled(dot_center, 5.0, status_col);

                        ui.add_space(10.0);

                        // Right: Name, status, gender, badges, memo
                        ui.vertical(|ui| {
                            ui.set_width((card_width - av_sz - 14.0).max(120.0));
                            ui.label(
                                RichText::new(display_name)
                                    .family(bold_font_family())
                                    .size((general.font_size + 2.0).clamp(14.0, 20.0))
                                    .color(name_color),
                            );
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        status_glyph(status),
                                        status.display_name()
                                    ))
                                    .size((general.font_size * 0.90).max(11.5))
                                    .color(status_col),
                                );
                                ui.label(
                                    RichText::new(format!("• {}", gender.as_str()))
                                        .size((general.font_size * 0.90).max(11.5))
                                        .color(palette.text_muted),
                                );
                            });

                            if is_friend || is_bookmarked || is_chat_op {
                                ui.add_space(3.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if is_friend {
                                        ui.label(
                                            RichText::new("★ Friend")
                                                .small()
                                                .color(palette.success),
                                        );
                                    }
                                    if is_bookmarked {
                                        ui.label(
                                            RichText::new("🔖 Bookmark")
                                                .small()
                                                .color(palette.bookmark),
                                        );
                                    }
                                    if is_chat_op {
                                        ui.label(
                                            RichText::new("♦ Chat Op")
                                                .small()
                                                .color(palette.warning),
                                        );
                                    }
                                });
                            }

                            if let Some(memo) = memo_text {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(format!("Memo: {memo}"))
                                        .small()
                                        .italics()
                                        .color(palette.text_muted),
                                );
                            }
                        });
                    });

                    // Status message (full BBCode + optional media thumbnail preview)
                    if !status_text.is_empty() {
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let parser = BBCodeParser::chat()
                            .with_disallowed(general.disallowed_tags.clone());
                        let nodes = parser.parse(status_text);
                        let scope = format!("hovercard:{display_name}");
                        let mut rctx = BBCodeRenderCtx {
                            palette,
                            colorblind: general.colorblind_mode,
                            show_gender_markers: general.show_gender_markers,
                            animated_eicons: general.animated_eicons,
                            base_font_size: (general.font_size * 0.90).max(11.5),
                            characters: &sess.characters,
                            images,
                            revealed_spoilers,
                            scope_id: &scope,
                            hover_preview_links: false,
                            inlines: None,
                            underline_users: false,
                        };
                        let _ = render_bbcode(ui, &nodes, &mut rctx);

                        let urls = extract_urls(&nodes);
                        if let Some(first_url) = urls.first() {
                            if crate::media::looks_like_media_url(first_url) {
                                ui.add_space(4.0);
                                render_hover_media_preview(ui, first_url, palette, images);
                            }
                        }
                    }

                    ui.add_space(5.0);
                    ui.label(
                        RichText::new("Left-click: Profile  •  Right-click: Options")
                            .size(10.5)
                            .color(palette.text_muted),
                    );
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_chat_message_group(
    ui: &mut egui::Ui,
    group: &[&ChatMessage],
    is_dm: bool,
    is_console: bool,
    parser: &BBCodeParser,
    sess: &ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    expanded_ads: &mut HashSet<u64>,
    revealed_spoilers: &mut HashSet<String>,
    collapsed_embeds: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let Some(&first) = group.first() else {
        return;
    };

    let time_fmt = match (general.use_12_hour_time, general.show_seconds) {
        (true, true) => "%I:%M:%S %p",
        (true, false) => "%I:%M %p",
        (false, true) => "%H:%M:%S",
        (false, false) => "%H:%M",
    };
    let first_ts = first.time.with_timezone(&Local).format(time_fmt).to_string();

    let bg = if first.msg_type == LogMessageType::Warn || first.msg_type == LogMessageType::Bcast {
        palette.warn_bg
    } else if first.is_highlight {
        palette.highlight_bg
    } else if first.msg_type == LogMessageType::Ad {
        palette.ad_bg
    } else if first.is_own {
        palette.own_msg_bg
    } else if is_console {
        palette.panel_bg
    } else {
        Color32::TRANSPARENT
    };
    let card_stroke = if is_console {
        Stroke::new(1.0_f32, palette.border)
    } else {
        Stroke::NONE
    };
    let card_margin = if is_console {
        egui::Margin::symmetric(10, 6)
    } else {
        egui::Margin::symmetric(8, 4)
    };

    let allow_dm_embeds = is_dm
        && sess
            .active_conversation()
            .partner
            .as_deref()
            .and_then(|p| sess.get_character(p))
            .map(|c| c.is_friend || c.is_character_friend || c.is_bookmarked)
            .unwrap_or(false);

    let sender_color = if let Some(cc) = images.effective_name_color_override(&first.sender) {
        palette.character_name_color(
            Gender::None,
            Some(cc),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    } else {
        sess.get_character(&first.sender)
            .map(|c| palette.gender_color(c.effective_gender(), general.colorblind_mode))
            .unwrap_or(palette.text_primary)
    };

    egui::Frame::new()
        .fill(bg)
        .stroke(card_stroke)
        .inner_margin(card_margin)
        .corner_radius(5.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            match general.layout_mode {
                ChatLayoutMode::Classic => {
                    for msg in group {
                        let ts = msg.time.with_timezone(&Local).format(time_fmt).to_string();
                        let truncated_ad = if msg.msg_type == LogMessageType::Ad {
                            truncate_bbcode_safe(&msg.text, 240)
                        } else {
                            None
                        };
                        let is_long_ad = truncated_ad.is_some();
                        let is_ad_collapsed = is_long_ad && !expanded_ads.contains(&msg.id);
                        let body_text: String = if is_ad_collapsed {
                            truncated_ad.unwrap()
                        } else {
                            msg.text.clone()
                        };
                        let nodes = parser.parse(&body_text);
                        let scope = format!("m:{}", msg.id);

                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("[{ts}]"))
                                    .small()
                                    .background_color(palette.timestamp_bg)
                                    .color(palette.timestamp_fg),
                            );
                            match msg.msg_type {
                                LogMessageType::Event => {
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size * 0.92,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, actions);
                                    }
                                }
                                LogMessageType::Action => {
                                    let resp = ui.add(
                                        egui::Label::new(
                                            RichText::new(&msg.sender)
                                                .strong()
                                                .italics()
                                                .color(sender_color),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if resp.hovered() {
                                        mark_hovered_character(ui.ctx(), &msg.sender);
                                    }
                                    if resp.clicked() {
                                        actions.push(ModalAction::OpenProfile(msg.sender.clone()));
                                    } else if resp.secondary_clicked() {
                                        actions.push(ModalAction::OpenUserMenu(msg.sender.clone()));
                                    }
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, actions);
                                    }
                                }
                                _ => {
                                    if !msg.sender.is_empty() {
                                        let prefix = match msg.msg_type {
                                            LogMessageType::Ad => "[AD] ",
                                            LogMessageType::Warn => "[WARN] ",
                                            LogMessageType::Roll => "[ROLL] ",
                                            LogMessageType::Bcast => "[BROADCAST] ",
                                            _ => "",
                                        };
                                        if !prefix.is_empty() {
                                            ui.label(
                                                RichText::new(prefix)
                                                    .small()
                                                    .strong()
                                                    .color(palette.warning),
                                            );
                                        }
                                        let resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(format!("{}:", msg.sender))
                                                    .strong()
                                                    .color(sender_color),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if resp.hovered() {
                                            mark_hovered_character(ui.ctx(), &msg.sender);
                                        }
                                        if resp.clicked() {
                                            actions.push(ModalAction::OpenProfile(
                                                msg.sender.clone(),
                                            ));
                                        } else if resp.secondary_clicked() {
                                            actions.push(ModalAction::OpenUserMenu(
                                                msg.sender.clone(),
                                            ));
                                        }
                                    }
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, actions);
                                    }
                                }
                            }
                        });

                        if allow_dm_embeds && msg.msg_type != LogMessageType::Event {
                            let urls = extract_urls(&nodes);
                            if !urls.is_empty() {
                                if let Some(act) = render_dm_media_embeds(
                                    ui,
                                    &urls,
                                    &scope,
                                    palette,
                                    images,
                                    collapsed_embeds,
                                ) {
                                    push_bbcode_action(act, actions);
                                }
                            }
                        }

                        if is_ad_collapsed {
                            if ui.small_button("▼ Expand full ad").clicked() {
                                expanded_ads.insert(msg.id);
                            }
                        } else if is_long_ad {
                            if ui.small_button("▲ Collapse ad").clicked() {
                                expanded_ads.remove(&msg.id);
                            }
                        }
                    }
                }
                ChatLayoutMode::Modern => {
                    if first.msg_type == LogMessageType::Event {
                        let nodes = parser.parse(&first.text);
                        let scope = format!("m:{}", first.id);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("[{first_ts}]"))
                                    .small()
                                    .color(palette.text_muted),
                            );
                            let mut rctx = BBCodeRenderCtx {
                                palette,
                                colorblind: general.colorblind_mode,
                                show_gender_markers: general.show_gender_markers,
                                animated_eicons: general.animated_eicons,
                                base_font_size: general.font_size * 0.9,
                                characters: &sess.characters,
                                images,
                                revealed_spoilers,
                                scope_id: &scope,
                                hover_preview_links: !allow_dm_embeds,
                                inlines: None,
                                underline_users: !is_console,
                            };
                            if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                push_bbcode_action(act, actions);
                            }
                        });
                    } else {
                        ui.horizontal_top(|ui| {
                            if general.show_avatars && !first.sender.is_empty() {
                                if let Some((tex, sz)) =
                                    images.get_or_load_avatar(ui.ctx(), &first.sender)
                                {
                                    let resp = add_avatar_image(
                                        ui,
                                        &tex,
                                        sz,
                                        36.0,
                                        5.0,
                                        Sense::click(),
                                    );
                                    if resp.hovered() {
                                        mark_hovered_character(ui.ctx(), &first.sender);
                                    }
                                    if resp.clicked() {
                                        actions.push(ModalAction::OpenProfile(first.sender.clone()));
                                    } else if resp.secondary_clicked() {
                                        actions.push(ModalAction::OpenUserMenu(first.sender.clone()));
                                    }
                                } else {
                                    ui.add_space(36.0);
                                }
                            }

                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());

                                // Header rendered once for the whole fused card
                                if !first.sender.is_empty() {
                                    ui.horizontal(|ui| {
                                        let resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(&first.sender)
                                                    .strong()
                                                    .color(sender_color),
                                            )
                                            .sense(Sense::click()),
                                        );
                                        if resp.hovered() {
                                            mark_hovered_character(ui.ctx(), &first.sender);
                                        }
                                        if resp.clicked() {
                                            actions
                                                .push(ModalAction::OpenProfile(first.sender.clone()));
                                        } else if resp.secondary_clicked() {
                                            actions.push(ModalAction::OpenUserMenu(
                                                first.sender.clone(),
                                            ));
                                        }
                                        let tag = match first.msg_type {
                                            LogMessageType::Ad => "AD",
                                            LogMessageType::Warn => "WARN",
                                            LogMessageType::Roll => "ROLL",
                                            LogMessageType::Bcast => "BROADCAST",
                                            LogMessageType::Action => "ACTION",
                                            _ => "",
                                        };
                                        if !tag.is_empty() {
                                            ui.label(
                                                RichText::new(format!("[{tag}]"))
                                                    .small()
                                                    .color(palette.warning),
                                            );
                                        }
                                        ui.label(
                                            RichText::new(&first_ts)
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                    });
                                }

                                // Every consecutive message from this sender fused into the same card
                                for (idx, msg) in group.iter().enumerate() {
                                    if idx > 0 {
                                        ui.add_space(2.0);
                                        let prev_ts_secs = group[idx - 1].time.timestamp();
                                        if (msg.time.timestamp() - prev_ts_secs).abs() >= 300 {
                                            let sub_ts = msg
                                                .time
                                                .with_timezone(&Local)
                                                .format(time_fmt)
                                                .to_string();
                                            ui.label(
                                                RichText::new(sub_ts)
                                                    .small()
                                                    .color(palette.text_muted),
                                            );
                                        }
                                    }

                                    let truncated_ad = if msg.msg_type == LogMessageType::Ad {
                                        truncate_bbcode_safe(&msg.text, 240)
                                    } else {
                                        None
                                    };
                                    let is_long_ad = truncated_ad.is_some();
                                    let is_ad_collapsed =
                                        is_long_ad && !expanded_ads.contains(&msg.id);
                                    let body_text: String = if is_ad_collapsed {
                                        truncated_ad.unwrap()
                                    } else {
                                        msg.text.clone()
                                    };
                                    let nodes = parser.parse(&body_text);
                                    let scope = format!("m:{}", msg.id);

                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size,
                                        characters: &sess.characters,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, actions);
                                    }

                                    if allow_dm_embeds && msg.msg_type != LogMessageType::Event {
                                        let urls = extract_urls(&nodes);
                                        if !urls.is_empty() {
                                            if let Some(act) = render_dm_media_embeds(
                                                ui,
                                                &urls,
                                                &scope,
                                                palette,
                                                images,
                                                collapsed_embeds,
                                            ) {
                                                push_bbcode_action(act, actions);
                                            }
                                        }
                                    }

                                    if is_ad_collapsed {
                                        if ui.small_button("▼ Expand full ad").clicked() {
                                            expanded_ads.insert(msg.id);
                                        }
                                    } else if is_long_ad {
                                        if ui.small_button("▲ Collapse ad").clicked() {
                                            expanded_ads.remove(&msg.id);
                                        }
                                    }
                                }
                            });
                        });
                    }
                }
            }
        });
    if is_console {
        ui.add_space(3.0);
    }
}

fn push_bbcode_action(act: BBCodeAction, actions: &mut Vec<ModalAction>) {
    match act {
        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
        BBCodeAction::JoinChannel(cid) => actions.push(ModalAction::JoinChannel(cid)),
        BBCodeAction::OpenUrl(url) => actions.push(ModalAction::OpenUrl(url)),
        BBCodeAction::OpenMediaLightbox(url) => actions.push(ModalAction::OpenMediaLightbox(url)),
    }
}
