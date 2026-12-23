use crate::audio;
use crate::bbcode_render::{
    extract_urls, intercept_bbcode_url_paste, render_bbcode, render_dm_media_embeds,
    wrap_selection_with_bbcode, BBCodeAction, BBCodeRenderCtx,
};
use crate::char_select::{render_character_select, CharSelectAction, CharacterSelectState};
use crate::fonts::{apply_fonts, bold_font_family, discover_system_fonts};
use crate::hover_card::{
    check_character_hover, clear_hover_card_overlay, clear_hovered_character,
    get_hovered_character, render_character_hover_card,
};
use crate::icons::{
    header_icon_button, icon_text_button, paint_icon, toolbar_glyph_button, toolbar_icon_button,
    IconKind,
};
use crate::login_view::{render_login_view, LoginForm};
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::{render_modals, ActiveModal, ModalAction, ModalStates};
use crate::sidebar_list::{
    render_channel_row, render_pm_card, ChannelRowEvent, PmRowEvent, SidebarDragKind,
    SidebarDragTracker,
};
use crate::theme::{status_glyph, ThemePalette};
use crate::uploader::{self, ImageUploadManager, UploadPhase};
use crate::user_list::{
    render_all_friends_tab, render_featured_friend_card, render_online_friends_tab,
    render_user_list_row,
};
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
    CharacterProfile, ClientCommand, EIconIndexData, Gender, MappingList, Status, DEFAULT_WS_URL,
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
    GuestbookLoaded {
        character_id: u64,
        page: u32,
        result: Result<fchat_protocol::GuestbookPage, String>,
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
    ImportedSpellcheckDict(Result<fchat_storage::SpellcheckLanguage, String>),
    BackupInventoryLoaded {
        inventory: fchat_storage::LocalBackupInventory,
        existing_backups: Vec<fchat_storage::BackupArchiveEntry>,
    },
    PickedExportBackupDest {
        path: PathBuf,
        options: fchat_storage::BackupExportOptions,
    },
    BackupExported(Result<fchat_storage::BackupExportReport, String>),
    PickedAutoBackupDir(PathBuf),
    AutoBackupFinished {
        result: Result<fchat_storage::BackupExportReport, String>,
        manual: bool,
    },
    PickedImageToUpload {
        conv_key: String,
        path: PathBuf,
    },
    BackupInspected(Result<BackupInspection, String>),
    BackupImported {
        result: Result<BackupImportReport, String>,
        updated_general: GeneralSettings,
    },
    CharacterFriendsLoaded {
        target_name: String,
        target_id: u64,
        status_msg: Option<String>,
        result: Result<(fchat_protocol::CharacterFriendsData, Vec<(String, u64)>), String>,
    },
    UpdateCheckDone {
        manual: bool,
        result: Result<Option<crate::updater::ReleaseInfo>, String>,
    },
    UpdateInstallProgress(crate::updater::UpdateInstallPhase),
    SiteCountsLoaded(Result<fchat_protocol::SiteNoteCounts, String>),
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
    /// Shared per-host server state (`characters` & `user_ads`) reused across all character tabs.
    shared_servers: HashMap<String, fchat_core::SharedServerState>,
    images: ImageCache,
    emoji_cache: std::sync::Arc<crate::emoji::cache::EmojiCache>,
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
    right_tab: usize, // 0=Friends, 1=Members/AllFriends
    member_filter: String,
    member_sort: MemberSortMode,
    member_filter_statuses: HashSet<Status>,
    member_filter_genders: HashSet<Gender>,
    show_member_filter_panel: bool,
    new_group_name: String,
    show_new_group_input: bool,
    new_pm_group_name: String,
    show_new_pm_group_input: bool,
    expanded_ads: HashSet<u64>,
    revealed_spoilers: HashSet<String>,
    collapsed_embeds: HashSet<String>,
    #[cfg(any(debug_assertions, feature = "dev-tools"))]
    dev_tools: crate::dev_tools::DevToolsState,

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
    site_counts_syncing: bool,
    site_counts_next_sync: Option<Instant>,
    last_site_counts: Option<fchat_protocol::SiteNoteCounts>,

    bg_tx: mpsc::UnboundedSender<BgResult>,
    bg_rx: mpsc::UnboundedReceiver<BgResult>,
    egui_ctx: egui::Context,
    auto_login_triggered: bool,
    last_theme: Option<(fchat_storage::ThemeKind, u32)>,
    last_font_path: Option<Option<PathBuf>>,
    last_saved_general_json: String,
    ime_preedit_active: bool,
    last_auto_backup_check: Instant,
    attention_requested: bool,
    last_window_title: String,
}

impl HorizonApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        let data_dir = default_data_dir();
        crate::updater::install::cleanup_old_windows_binary();
        let settings_store = SettingsStore::new(data_dir.clone());
        let general = settings_store.load_general();
        crate::spellcheck::sync_dictionaries(
            general.spellcheck_en_us_enabled,
            &general.spellcheck_languages,
            Some(cc.egui_ctx.clone()),
        );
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
        let emoji_cache = std::sync::Arc::new(crate::emoji::cache::EmojiCache::new(
            data_dir.clone(),
            rt.handle().clone(),
        ));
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
            shared_servers: HashMap::new(),
            images,
            emoji_cache,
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
            new_pm_group_name: String::new(),
            show_new_pm_group_input: false,
            expanded_ads: HashSet::new(),
            revealed_spoilers: HashSet::new(),
            collapsed_embeds: HashSet::new(),
            #[cfg(any(debug_assertions, feature = "dev-tools"))]
            dev_tools: crate::dev_tools::DevToolsState::default(),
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
            site_counts_syncing: false,
            site_counts_next_sync: None,
            last_site_counts: None,
            bg_tx,
            bg_rx,
            egui_ctx: cc.egui_ctx.clone(),
            auto_login_triggered: false,
            last_theme: Some(init_theme_key),
            last_font_path: Some(init_font_path),
            last_saved_general_json: initial_general_json,
            ime_preedit_active: false,
            last_auto_backup_check: Instant::now() - Duration::from_secs(50),
            attention_requested: false,
            last_window_title: "Feather".to_string(),
        };

        // Pre-fetch F-List mapping list and sync eicon index automatically in background
        app.fetch_mappings();
        app.sync_eicon_index();
        if app.general.check_for_updates {
            app.spawn_update_check(false);
        }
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
        let host_key = host.trim().to_lowercase();
        let shared = self
            .shared_servers
            .entry(host_key)
            .or_insert_with(fchat_core::SharedServerState::new)
            .clone();
        let mut session = ChatSession::new(
            account,
            password,
            char_name,
            host,
            self.log_store.clone(),
            self.settings_store.clone(),
            self.ad_coordinator.clone(),
            shared,
        );
        session.connect(self.rt.handle(), self.api.clone());
        if let Some(counts) = self.last_site_counts {
            session.unread_notifications_count = counts.unread_messages;
            session.unread_notes_count = counts.unread_notes;
        }
        tab.mode = TabMode::Connected(Box::new(session));
        // Fetch own profile immediately to apply any Horizon/Rising Portrait override
        self.auto_fetched_profiles.insert(own_char.to_lowercase());
        self.fetch_profile(own_char);
        // Fetch real site-wide Notifications & Notes counts from F-List (matching Horizon's NoteChecker)
        self.sync_site_counts();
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
        if self.modals.active == ActiveModal::CharacterSearch {
            self.modals.return_to_modal = Some(ActiveModal::CharacterSearch);
        } else if self.modals.active != ActiveModal::ProfileViewer
            && self.modals.active != ActiveModal::UserMenu
        {
            self.modals.return_to_modal = None;
        }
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
                BgResult::GuestbookLoaded {
                    character_id,
                    page,
                    result,
                } => {
                    if self.modals.profile_guestbook.character_id == character_id
                        && self.modals.profile_guestbook.page == page
                    {
                        self.modals.profile_guestbook.loading = false;
                        match result {
                            Ok(gb) => {
                                self.modals.profile_guestbook.loaded_for =
                                    Some((character_id, page));
                                self.modals.profile_guestbook.data = Some(gb);
                                self.modals.profile_guestbook.error = None;
                            }
                            Err(err) => {
                                self.modals.profile_guestbook.error = Some(err);
                            }
                        }
                    }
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
                BgResult::ImportedSpellcheckDict(res) => match res {
                    Ok(lang) => {
                        let code = lang.code.clone();
                        self.general
                            .spellcheck_languages
                            .retain(|l| !l.code.eq_ignore_ascii_case(&code));
                        self.general.spellcheck_languages.push(lang);
                        crate::spellcheck::sync_dictionaries(
                            self.general.spellcheck_en_us_enabled,
                            &self.general.spellcheck_languages,
                            Some(ctx.clone()),
                        );
                        self.modals.spellcheck_status =
                            Some((format!("Added dictionary '{code}'."), false));
                    }
                    Err(err) => {
                        self.modals.spellcheck_status = Some((err, true));
                    }
                },
                BgResult::BackupInventoryLoaded {
                    inventory,
                    existing_backups,
                } => {
                    if self.modals.export_options.is_none() {
                        self.modals.export_options =
                            Some(fchat_storage::BackupExportOptions::all_from_inventory(&inventory));
                    }
                    self.modals.local_backup_inventory = Some(inventory);
                    self.modals.existing_backups = existing_backups;
                }
                BgResult::PickedExportBackupDest { path, options } => {
                    self.modals.export_in_progress = true;
                    self.modals.export_error = None;
                    self.modals.export_report = None;
                    let log_store = self.log_store.clone();
                    let settings_store = self.settings_store.clone();
                    let general_clone = self.general.clone();
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn_blocking(move || {
                        let result = fchat_storage::export_backup(
                            &path,
                            &options,
                            &log_store,
                            &settings_store,
                            &general_clone,
                        )
                        .map_err(|e| e.to_string());
                        let _ = tx.send(BgResult::BackupExported(result));
                        ctx.request_repaint();
                    });
                }
                BgResult::BackupExported(res) => {
                    self.modals.export_in_progress = false;
                    match res {
                        Ok(rep) => {
                            self.modals.export_report = Some(rep);
                            self.modals.export_error = None;
                            self.refresh_backup_inventory(ctx);
                        }
                        Err(err) => {
                            self.modals.export_error = Some(err);
                        }
                    }
                }
                BgResult::PickedAutoBackupDir(dir) => {
                    self.general.auto_backup.backup_dir = Some(dir);
                    self.refresh_backup_inventory(ctx);
                }
                BgResult::AutoBackupFinished { result, manual } => {
                    self.modals.auto_backup_in_progress = false;
                    match result {
                        Ok(rep) => {
                            self.general.auto_backup.last_backup_unix =
                                Some(chrono::Utc::now().timestamp());
                            self.settings_store.save_general(&self.general);
                            if manual {
                                self.modals.auto_backup_status = Some((
                                    format!(
                                        "Backup saved: {}",
                                        rep.zip_path
                                            .file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or("backup.zip")
                                    ),
                                    false,
                                ));
                            }
                            self.refresh_backup_inventory(ctx);
                        }
                        Err(err) => {
                            if manual {
                                self.modals.auto_backup_status =
                                    Some((format!("Backup failed: {err}"), true));
                            }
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
                BgResult::CharacterFriendsLoaded {
                    target_name,
                    target_id,
                    status_msg,
                    result,
                } => {
                    if self.modals.friend_modal.target_id == target_id {
                        self.modals.friend_modal.loading = false;
                        self.modals.friend_modal.busy = false;
                    }
                    match result {
                        Ok((data, our_chars)) => {
                            let low = target_name.to_lowercase();
                            let any_friend = !data.existing.is_empty();
                            let mut updated_sources: Vec<String> = data
                                .existing
                                .iter()
                                .map(|f| f.source.name.clone())
                                .collect();
                            updated_sources.sort_by_key(|s| s.to_lowercase());
                            updated_sources.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
                            for tab in &mut self.tabs {
                                if let TabMode::Connected(sess) = &mut tab.mode {
                                    let is_char_f = data.existing.iter().any(|f| {
                                        f.source.name.eq_ignore_ascii_case(&sess.own_character)
                                    });
                                    if updated_sources.is_empty() {
                                        sess.friend_sources.remove(&low);
                                    } else {
                                        sess.friend_sources
                                            .insert(low.clone(), updated_sources.clone());
                                    }
                                    if let Some(ch) = sess.characters_write().get_mut(&low) {
                                        ch.is_friend = any_friend;
                                    }
                                    sess.set_character_friend(&target_name, is_char_f);
                                }
                            }
                            if self.modals.friend_modal.target_id == target_id {
                                self.modals.friend_modal.data = data;
                                self.modals.friend_modal.our_characters = our_chars;
                                self.modals.friend_modal.status_msg =
                                    status_msg.map(|m| (m, false));
                            }
                        }
                        Err(err) => {
                            if self.modals.friend_modal.target_id == target_id {
                                self.modals.friend_modal.status_msg = Some((err, true));
                            }
                        }
                    }
                }
                BgResult::UpdateCheckDone { manual, result } => {
                    self.modals.update_checker.checking = false;
                    self.modals.update_checker.last_checked = Some(Instant::now());
                    match result {
                        Ok(Some(rel)) => {
                            let tag = rel.tag_name.clone();
                            self.modals.update_checker.available = Some(rel);
                            let skipped = !manual
                                && self.general.dismissed_update_version.as_deref()
                                    == Some(tag.as_str());
                            if !skipped {
                                self.modals.update_checker.modal_open = true;
                                if self.general.desktop_notifications {
                                    let _ = notify_rust::Notification::new()
                                        .summary("Feather Update Available")
                                        .body(&format!(
                                            "{tag} is now available on GitHub! Click to view the changelog."
                                        ))
                                        .show();
                                }
                            }
                            if manual {
                                self.modals.update_checker.manual_status =
                                    Some((format!("Update {tag} available!"), false));
                            }
                        }
                        Ok(None) => {
                            if manual {
                                self.modals.update_checker.manual_status = Some((
                                    format!(
                                        "You're up to date (v{}).",
                                        fchat_protocol::CLIENT_VERSION
                                    ),
                                    false,
                                ));
                            }
                        }
                        Err(err) => {
                            if manual {
                                self.modals.update_checker.manual_status = Some((err, true));
                            }
                        }
                    }
                }
                BgResult::UpdateInstallProgress(phase) => {
                    self.modals.update_checker.install_phase = phase;
                }
                BgResult::SiteCountsLoaded(res) => {
                    self.site_counts_syncing = false;
                    // Refresh every 15 minutes (matching Horizon's NoteChecker CHECK_FREQUENCY)
                    self.site_counts_next_sync = Some(Instant::now() + Duration::from_secs(15 * 60));
                    if let Ok(counts) = res {
                        self.last_site_counts = Some(counts);
                        for tab in &mut self.tabs {
                            if let TabMode::Connected(sess) = &mut tab.mode {
                                sess.unread_notifications_count = counts.unread_messages;
                                sess.unread_notes_count = counts.unread_notes;
                            }
                        }
                    }
                }
            }
        }
        if any {
            ctx.request_repaint();
        }
    }

    fn sync_site_counts(&mut self) {
        if self.site_counts_syncing {
            return;
        }
        let Some((account, password)) = self.active_credentials() else {
            return;
        };
        self.site_counts_syncing = true;
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        self.rt.spawn(async move {
            let res = fchat_protocol::fetch_site_note_counts(&account, &password)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::SiteCountsLoaded(res));
            ctx.request_repaint();
        });
    }

    fn spawn_update_check(&mut self, manual: bool) {
        if self.modals.update_checker.checking {
            return;
        }
        self.modals.update_checker.checking = true;
        self.modals.update_checker.last_checked = Some(Instant::now());
        if manual {
            self.modals.update_checker.manual_status = None;
        }
        let tx = self.bg_tx.clone();
        let ctx = self.egui_ctx.clone();
        self.rt.spawn(async move {
            let res = crate::updater::check_latest_github_release().await;
            let _ = tx.send(BgResult::UpdateCheckDone {
                manual,
                result: res,
            });
            ctx.request_repaint();
        });
    }

    fn logout_active_tab(&mut self) {
        let active_idx = self.active_tab_idx;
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

    fn execute_modal_actions(&mut self, ctx: &egui::Context, actions: Vec<ModalAction>) {
        for act in actions {
            match act {
                ModalAction::FetchProfile(name) => self.fetch_profile(name),
                ModalAction::FetchGuestbook { character_id, page } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = ctx.clone();
                        self.rt.spawn(async move {
                            let result = api
                                .get_character_guestbook(&account, &password, character_id, page)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(BgResult::GuestbookLoaded {
                                character_id,
                                page,
                                result,
                            });
                            ctx.request_repaint();
                        });
                    } else {
                        self.modals.profile_guestbook.loading = false;
                        self.modals.profile_guestbook.error =
                            Some("Sign in to view guestbook posts.".to_string());
                    }
                }
                ModalAction::FetchMemo(name) => self.fetch_memo(name),
                ModalAction::OpenProfile(name) => self.open_profile_modal(name),
                ModalAction::OpenUserMenu(name) => {
                    self.modals.user_menu_target = name;
                    self.modals.user_menu_pos = ctx
                        .pointer_interact_pos()
                        .or_else(|| ctx.pointer_latest_pos());
                    self.modals.user_menu_opened_frame = ctx.cumulative_pass_nr();
                    if self.modals.active == ActiveModal::CharacterSearch {
                        self.modals.return_to_modal = Some(ActiveModal::CharacterSearch);
                    }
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
                ModalAction::TogglePinEIcon { name, global } => {
                    let trimmed = name.trim().to_string();
                    if !trimmed.is_empty() {
                        if global {
                            if let Some(pos) = self
                                .general
                                .pinned_eicons
                                .iter()
                                .position(|p| p.eq_ignore_ascii_case(&trimmed))
                            {
                                self.general.pinned_eicons.remove(pos);
                            } else {
                                self.general.pinned_eicons.push(trimmed);
                            }
                            self.settings_store.save_general(&self.general);
                        } else if let Some(TabMode::Connected(sess)) =
                            self.tabs.get_mut(self.active_tab_idx).map(|t| &mut t.mode)
                        {
                            if let Some(pos) = sess
                                .char_settings
                                .favorite_eicons
                                .iter()
                                .position(|p| p.eq_ignore_ascii_case(&trimmed))
                            {
                                sess.char_settings.favorite_eicons.remove(pos);
                            } else {
                                sess.char_settings.favorite_eicons.push(trimmed);
                            }
                            sess.save_char_settings();
                        }
                    }
                }
                ModalAction::VisualizeMeasurement {
                    label,
                    cm,
                    subject,
                    preferred_shape,
                    image_url,
                } => {
                    if self.modals.active != ActiveModal::None
                        && self.modals.active != ActiveModal::VisualizeMeasurement
                    {
                        self.modals.return_to_modal = Some(self.modals.active);
                    }
                    self.modals.visualize.open_for(
                        label,
                        cm,
                        subject,
                        preferred_shape,
                        image_url,
                    );
                    self.modals.active = ActiveModal::VisualizeMeasurement;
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
                ModalAction::ConfirmLogout => {
                    self.logout_active_tab();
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
                ModalAction::PickSpellcheckDict => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    let dict_dir = default_data_dir().join("dictionaries");
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Select Hunspell Dictionary (.dic or .aff)")
                            .add_filter("Hunspell Dictionary", &["dic", "aff"])
                            .pick_file()
                            .await
                        {
                            let picked = file.path().to_path_buf();
                            let res = tokio::task::spawn_blocking(move || {
                                crate::spellcheck::import_dictionary_file(&picked, &dict_dir)
                            })
                            .await
                            .unwrap_or_else(|e| Err(format!("Dictionary import failed: {e}")));
                            let _ = tx.send(BgResult::ImportedSpellcheckDict(res));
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
                ModalAction::CheckForUpdates => {
                    self.spawn_update_check(true);
                }
                ModalAction::RefreshSiteCounts => {
                    self.sync_site_counts();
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
                ModalAction::RefreshBackupInventory => {
                    self.refresh_backup_inventory(ctx);
                }
                ModalAction::PickExportBackupDest(options) => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    let default_name = format!(
                        "feather-backup-{}.zip",
                        Local::now().format("%Y-%m-%d")
                    );
                    self.rt.spawn(async move {
                        if let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Save Feather Backup Archive (.zip)")
                            .set_file_name(&default_name)
                            .add_filter("Feather Backup ZIP", &["zip"])
                            .save_file()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedExportBackupDest {
                                path: file.path().to_path_buf(),
                                options,
                            });
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::PickAutoBackupDir => {
                    let tx = self.bg_tx.clone();
                    let ctx = ctx.clone();
                    self.rt.spawn(async move {
                        if let Some(folder) = rfd::AsyncFileDialog::new()
                            .set_title("Choose Automated Backup Folder")
                            .pick_folder()
                            .await
                        {
                            let _ = tx.send(BgResult::PickedAutoBackupDir(
                                folder.path().to_path_buf(),
                            ));
                            ctx.request_repaint();
                        }
                    });
                }
                ModalAction::RunAutoBackupNow => {
                    self.trigger_auto_backup(ctx, true);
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
                ModalAction::FetchCharacterFriends {
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = api
                                .get_character_friends(&account, &password, target_id)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: None,
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::SendFriendRequestById {
                    source_name,
                    source_id,
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = match api
                                .send_friend_request_by_id(&account, &password, source_id, target_id)
                                .await
                            {
                                Ok(()) => api
                                    .get_character_friends(&account, &password, target_id)
                                    .await
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: Some(format!("Friend request sent from {source_name}!")),
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::RemoveFriendById {
                    source_name,
                    source_id,
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = match api
                                .remove_friend_by_id(&account, &password, source_id, target_id)
                                .await
                            {
                                Ok(()) => api
                                    .get_character_friends(&account, &password, target_id)
                                    .await
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: Some(format!(
                                    "Removed friendship with {source_name}."
                                )),
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::CancelFriendRequest {
                    request_id,
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = match api
                                .cancel_friend_request(&account, &password, request_id)
                                .await
                            {
                                Ok(()) => api
                                    .get_character_friends(&account, &password, target_id)
                                    .await
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: Some("Friend request cancelled.".into()),
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::AcceptFriendRequest {
                    request_id,
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = match api
                                .accept_friend_request(&account, &password, request_id)
                                .await
                            {
                                Ok(()) => api
                                    .get_character_friends(&account, &password, target_id)
                                    .await
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: Some("Friend request accepted!".into()),
                                result: res,
                            });
                            ctx.request_repaint();
                        });
                    }
                }
                ModalAction::DenyFriendRequest {
                    request_id,
                    target_name,
                    target_id,
                } => {
                    if let Some((account, password)) = self.active_credentials() {
                        let api = self.api.clone();
                        let tx = self.bg_tx.clone();
                        let ctx = self.egui_ctx.clone();
                        self.rt.spawn(async move {
                            let res = match api
                                .deny_friend_request(&account, &password, request_id)
                                .await
                            {
                                Ok(()) => api
                                    .get_character_friends(&account, &password, target_id)
                                    .await
                                    .map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(BgResult::CharacterFriendsLoaded {
                                target_name,
                                target_id,
                                status_msg: Some("Friend request ignored.".into()),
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

    fn refresh_backup_inventory(&self, ctx: &egui::Context) {
        let settings_store = self.settings_store.clone();
        let log_store = self.log_store.clone();
        let backup_dir = self
            .general
            .auto_backup
            .backup_dir
            .clone()
            .unwrap_or_else(|| default_data_dir().join("backups"));
        let tx = self.bg_tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn_blocking(move || {
            let inventory = fchat_storage::inspect_local_backup_data(&settings_store, &log_store);
            let existing_backups = fchat_storage::list_existing_backups(&backup_dir);
            let _ = tx.send(BgResult::BackupInventoryLoaded {
                inventory,
                existing_backups,
            });
            ctx.request_repaint();
        });
    }

    fn trigger_auto_backup(&mut self, ctx: &egui::Context, manual: bool) {
        if self.modals.auto_backup_in_progress {
            return;
        }
        self.modals.auto_backup_in_progress = true;
        if manual {
            self.modals.auto_backup_status = None;
        }
        let settings_store = self.settings_store.clone();
        let log_store = self.log_store.clone();
        let general_clone = self.general.clone();
        let backup_dir = self
            .general
            .auto_backup
            .backup_dir
            .clone()
            .unwrap_or_else(|| default_data_dir().join("backups"));
        let tx = self.bg_tx.clone();
        let ctx = ctx.clone();
        self.rt.spawn_blocking(move || {
            let result = fchat_storage::run_auto_backup(
                &settings_store,
                &log_store,
                &general_clone,
                &backup_dir,
            )
            .map_err(|e| e.to_string());
            let _ = tx.send(BgResult::AutoBackupFinished { result, manual });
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
        // Expose custom global character name prefixes and emoji cache/style to UI renderers.
        crate::emoji::cache::install_emoji_context(
            ctx,
            &self.emoji_cache,
            self.general.emoji_style,
        );
        // Periodic background update check (every 4 hours while Feather stays open)
        if self.general.check_for_updates
            && !self.modals.update_checker.checking
            && self
                .modals
                .update_checker
                .last_checked
                .map(|t| t.elapsed() >= Duration::from_secs(crate::updater::PERIODIC_UPDATE_CHECK_SECS))
                .unwrap_or(false)
        {
            self.spawn_update_check(false);
        }
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new("global_char_prefixes"),
                std::sync::Arc::new(self.general.character_prefixes.clone()),
            );
        });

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
        if !self.site_counts_syncing {
            if let Some(next) = self.site_counts_next_sync {
                if Instant::now() >= next {
                    self.sync_site_counts();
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
        if !notifications.is_empty() {
            for notif in &notifications {
                audio::dispatch_notification(notif, &self.general);
            }
            if !window_focused {
                let attention = if notifications.iter().any(|n| n.is_urgent) {
                    egui::UserAttentionType::Critical
                } else {
                    egui::UserAttentionType::Informational
                };
                ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(attention));
                self.attention_requested = true;
            }
        }
        if window_focused && self.attention_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Reset,
            ));
            self.attention_requested = false;
        }
        let total_mentions: usize = self.tabs.iter().map(|t| t.unread_mentions()).sum();
        let any_unread = self.tabs.iter().any(|t| t.has_unread());
        let desired_title = if total_mentions > 0 {
            format!("({total_mentions}) Feather")
        } else if any_unread {
            "• Feather".to_string()
        } else {
            "Feather".to_string()
        };
        if desired_title != self.last_window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(desired_title.clone()));
            self.last_window_title = desired_title;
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

        let tab_bar_bottom = egui::TopBottomPanel::top("horizon_tab_bar")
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
                        RichText::new("Feather")
                            .family(bold_font_family())
                            .color(palette.accent_hover),
                    );
                    ui.separator();

                    let tab_h = 26.0_f32;
                    let mut tab_drag = crate::chat::tab_drag::TopTabDragTracker::begin(ctx);
                    for (idx, tab) in self.tabs.iter().enumerate() {
                        let is_active = idx == self.active_tab_idx;
                        let is_being_dragged = tab_drag.is_dragging_source(idx);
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

                        let text_col = if is_active {
                            Color32::WHITE
                        } else if mentions > 0 {
                            Color32::BLACK
                        } else {
                            palette.text_primary
                        };
                        let tab_label = tab.title();
                        let mut close_rect = egui::Rect::NOTHING;
                        let frame_resp = egui::Frame::new()
                            .fill(fill)
                            .corner_radius(7.0)
                            .inner_margin(egui::Margin::symmetric(8, 0))
                            .stroke(Stroke::new(
                                if is_being_dragged { 1.5_f32 } else { 1.0_f32 },
                                if is_being_dragged {
                                    palette.accent
                                } else if is_active {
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
                                        format!("{tab_label} ({mentions})")
                                    } else {
                                        tab_label.clone()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(title)
                                                .family(bold_font_family())
                                                .size(12.5)
                                                .color(text_col),
                                        )
                                        .selectable(false),
                                    );
                                    let (cr, _) =
                                        ui.allocate_exact_size(Vec2::splat(16.0), Sense::empty());
                                    close_rect = cr;
                                });
                            })
                            .response
                            .interact(Sense::click_and_drag());
                        // Interact with the close button *after* the tab frame so it sits above the tab in hit-testing
                        let close_resp = ui
                            .interact(
                                close_rect,
                                ui.id().with(("top_tab_close", idx)),
                                Sense::click(),
                            )
                            .on_hover_text("Close Tab");
                        let drop_hint = tab_drag.track_tab(
                            idx,
                            &tab_label,
                            frame_resp.rect,
                            &frame_resp,
                            close_resp.is_pointer_button_down_on(),
                        );
                        if close_resp.hovered() && !tab_drag.is_dragging() {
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
                        if is_being_dragged {
                            ui.painter().rect_filled(
                                frame_resp.rect,
                                7.0,
                                Color32::from_rgba_unmultiplied(
                                    0,
                                    0,
                                    0,
                                    if palette.dark { 105 } else { 45 },
                                ),
                            );
                        }
                        if let Some(insert_after) = drop_hint {
                            crate::chat::tab_drag::paint_tab_drop_indicator(
                                ui.painter(),
                                frame_resp.rect,
                                insert_after,
                                palette.accent_hover,
                            );
                        }
                        if !tab_drag.is_dragging() {
                            if close_resp.clicked() {
                                close_tab_req = Some(idx);
                            } else if frame_resp.clicked() {
                                self.active_tab_idx = idx;
                            }
                            if frame_resp.middle_clicked() || close_resp.middle_clicked() {
                                close_tab_req = Some(idx);
                            }
                        }
                    }
                    if let Some(op) = tab_drag.finish(ctx, &palette) {
                        crate::chat::tab_drag::reorder_tabs(
                            &mut self.tabs,
                            &mut self.active_tab_idx,
                            op.from_idx,
                            op.to_idx,
                            op.insert_after,
                        );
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
                        #[cfg(any(debug_assertions, feature = "dev-tools"))]
                        {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Dev")
                                            .small()
                                            .color(if self.dev_tools.open {
                                                Color32::WHITE
                                            } else {
                                                palette.text_muted
                                            }),
                                    )
                                    .fill(if self.dev_tools.open {
                                        palette.accent
                                    } else {
                                        palette.panel_bg
                                    })
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(6.0),
                                )
                                .on_hover_text("Toggle Feather Dev Tools (F12)")
                                .clicked()
                            {
                                self.dev_tools.open = !self.dev_tools.open;
                            }
                        }
                        if let Some(rel) = self.modals.update_checker.available.clone() {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("⬆ Update {}", rel.tag_name))
                                            .small()
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.success),
                                )
                                .on_hover_text("View changelog & download new version")
                                .clicked()
                            {
                                self.modals.update_checker.modal_open = true;
                            }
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
                            "Backups",
                            palette.text_muted,
                            palette.panel_bg,
                            palette.text_primary,
                        )
                        .on_hover_text("Import, Export & Automated Backups")
                        .clicked()
                        {
                            open_import_req = true;
                        }
                    });
                });
            })
            .response
            .rect
            .max
            .y;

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
            self.modals.backup_inventory_loaded = false;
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
                    if render_login_view(ui, form, &palette) {
                        do_login = true;
                    }
                }
            });
        } else if is_char_select {
            egui::CentralPanel::default().show(ctx, |ui| {
                if let TabMode::CharacterSelect(sel) = &mut self.tabs[active_idx].mode {
                    match render_character_select(
                        ui,
                        sel,
                        &mut self.general,
                        &self.settings_store,
                        &palette,
                        &mut self.images,
                    ) {
                        CharSelectAction::Connect(name) => connect_char = Some(name),
                        CharSelectAction::OpenLogs => {
                            self.modals.active = ActiveModal::LogViewer;
                        }
                        CharSelectAction::None => {}
                    }
                }
            });
        } else {
            // Connected 3-column Horizon Chat View!
            if let TabMode::Connected(sess) = &mut self.tabs[active_idx].mode {
                let acts = render_chat_view(
                    ctx,
                    sess,
                    &mut self.general,
                    &palette,
                    &mut self.images,
                    &mut self.uploader,
                    self.rt.handle(),
                    &mut self.modals,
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
                    &mut self.new_pm_group_name,
                    &mut self.show_new_pm_group_input,
                    &mut self.expanded_ads,
                    &mut self.revealed_spoilers,
                    &mut self.collapsed_embeds,
                );
                pending_actions.extend(acts);

                if sess.status != ConnectionStatus::Connected {
                    let screen = ctx.screen_rect();
                    let overlay_rect = egui::Rect::from_min_max(
                        egui::pos2(screen.min.x, tab_bar_bottom),
                        screen.max,
                    );
                    match crate::chat::connecting_overlay::render_connection_overlay(
                        ctx,
                        overlay_rect,
                        sess,
                        &palette,
                    ) {
                        crate::chat::connecting_overlay::ConnectionOverlayAction::RetryNow => {
                            sess.connect(self.rt.handle(), self.api.clone());
                        }
                        crate::chat::connecting_overlay::ConnectionOverlayAction::BackToCharacters => {
                            logout_to_chars = true;
                        }
                        crate::chat::connecting_overlay::ConnectionOverlayAction::None => {}
                    }
                }
            }
        }

        if do_login {
            self.start_login(active_idx);
        }
        if let Some(ch_name) = connect_char {
            self.connect_character(active_idx, ch_name);
        }
        if logout_to_chars {
            self.logout_active_tab();
        }

        // Render active modal window on top
        #[cfg(any(debug_assertions, feature = "dev-tools"))]
        {
            if ctx.input(|i| i.key_pressed(egui::Key::F12)) {
                self.dev_tools.open = !self.dev_tools.open;
            }
            if self.dev_tools.open {
                let mut shared_online_chars = 0usize;
                let mut shared_user_ads = 0usize;
                for shared in self.shared_servers.values() {
                    shared_online_chars += shared.characters_read().len();
                    shared_user_ads += shared.user_ad_sender_count();
                }
                let mut summary = crate::dev_tools::AppMemSummary {
                    open_tabs: self.tabs.len(),
                    cached_profiles: self.profiles.len(),
                    eicon_index_len: self.eicon_index.len(),
                    shared_online_chars,
                    shared_user_ads,
                    ..Default::default()
                };
                for tab in &self.tabs {
                    if let TabMode::Connected(sess) = &tab.mode {
                        if sess.status == ConnectionStatus::Connected {
                            summary.connected_tabs += 1;
                        }
                        summary.open_pms += sess.private_convs.len();
                        summary.open_channels += sess.channel_convs.len();
                        summary.total_messages_in_ram += sess.console.chat_messages.len()
                            + sess.console.ad_messages.len()
                            + sess.console.both_messages.len();
                        for c in &sess.private_convs {
                            summary.total_messages_in_ram +=
                                c.chat_messages.len() + c.ad_messages.len() + c.both_messages.len();
                        }
                        for c in &sess.channel_convs {
                            summary.total_messages_in_ram +=
                                c.chat_messages.len() + c.ad_messages.len() + c.both_messages.len();
                        }
                    }
                }
                self.dev_tools.refresh_if_due(false, || self.images.memory_stats());
                match self.dev_tools.show(ctx, &summary, &palette) {
                    crate::dev_tools::DevToolsAction::ClearImageCache => {
                        self.images.clear_all_textures();
                        self.dev_tools.refresh_if_due(true, || self.images.memory_stats());
                    }
                    crate::dev_tools::DevToolsAction::None => {}
                }
            }
        }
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

        // GitHub Release Update & Changelog Modal
        let connected_chars_count = self
            .tabs
            .iter()
            .filter(|t| {
                matches!(
                    &t.mode,
                    TabMode::Connected(s) if s.status == ConnectionStatus::Connected
                )
            })
            .count();
        match crate::updater::render_update_modal(
            ctx,
            &mut self.modals.update_checker,
            connected_chars_count,
            &palette,
        ) {
            crate::updater::UpdateModalAction::OpenUrl(url) => {
                let _ = open::that(url);
            }
            crate::updater::UpdateModalAction::SkipVersion(tag) => {
                self.general.dismissed_update_version = Some(tag);
            }
            crate::updater::UpdateModalAction::StartSelfUpdate {
                release,
                target,
                asset,
            } => {
                let tx = self.bg_tx.clone();
                let egui_ctx = self.egui_ctx.clone();
                let data_dir = default_data_dir();
                let backup_dir = self.general.auto_backup.backup_dir.clone();
                self.modals.update_checker.install_phase =
                    crate::updater::UpdateInstallPhase::BackingUp;
                self.rt.spawn(async move {
                    crate::updater::install::run_self_update(
                        release,
                        target,
                        asset,
                        data_dir,
                        backup_dir,
                        move |phase| {
                            let _ = tx.send(BgResult::UpdateInstallProgress(phase));
                            egui_ctx.request_repaint();
                        },
                    )
                    .await;
                });
            }
            crate::updater::UpdateModalAction::RestartNow(relaunch_path) => {
                self.settings_store.save_general(&self.general);
                for tab in &mut self.tabs {
                    if let TabMode::Connected(sess) = &mut tab.mode {
                        sess.save_char_settings();
                        sess.disconnect();
                    }
                }
                match crate::updater::install::relaunch_binary(&relaunch_path) {
                    Ok(()) => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(err) => {
                        self.modals.update_checker.install_phase =
                            crate::updater::UpdateInstallPhase::Failed(err);
                    }
                }
            }
            crate::updater::UpdateModalAction::None => {}
        }

        // Top-left floating Character Hover Preview Card (works over main chat and Character Search)
        let mut hover_card_shown = false;
        if self.modals.media_lightbox_url.is_none()
            && matches!(
                self.modals.active,
                ActiveModal::None | ActiveModal::CharacterSearch
            )
        {
            if let Some((hovered_name, source_order, hover_hint)) = get_hovered_character(ctx) {
                if let Some(TabMode::Connected(sess)) =
                    self.tabs.get(self.active_tab_idx).map(|t| &t.mode)
                {
                    render_character_hover_card(
                        ctx,
                        &hovered_name,
                        source_order,
                        hover_hint,
                        sess,
                        &self.memos,
                        &self.general,
                        &palette,
                        &mut self.images,
                        &mut self.revealed_spoilers,
                    );
                    hover_card_shown = true;
                }
            }
        }
        if !hover_card_shown {
            clear_hover_card_overlay(ctx);
        }

        // Dispatch queued media fetches in descending priority order (newest visible messages first)
        self.images.dispatch_pending_fetches(ctx);

        // Periodic automated backup scheduler (checks once per minute)
        if !self.modals.auto_backup_in_progress
            && self.last_auto_backup_check.elapsed() >= Duration::from_secs(60)
        {
            self.last_auto_backup_check = Instant::now();
            if let Some(interval) = self.general.auto_backup.frequency.interval_secs() {
                let now = chrono::Utc::now().timestamp();
                let due = match self.general.auto_backup.last_backup_unix {
                    None => true,
                    Some(last) => now.saturating_sub(last) >= interval,
                };
                if due {
                    self.trigger_auto_backup(ctx, false);
                }
            }
        }

        // Keep active spellcheck dictionaries synced when toggled or removed in Settings
        crate::spellcheck::sync_dictionaries(
            self.general.spellcheck_en_us_enabled,
            &self.general.spellcheck_languages,
            Some(ctx.clone()),
        );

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
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    uploader: &mut ImageUploadManager,
    rt_handle: &tokio::runtime::Handle,
    modals: &mut ModalStates,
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
    new_pm_group_name: &mut String,
    show_new_pm_group_input: &mut bool,
    expanded_ads: &mut HashSet<u64>,
    revealed_spoilers: &mut HashSet<String>,
    collapsed_embeds: &mut HashSet<String>,
) -> Vec<ModalAction> {
    let mut actions = Vec::new();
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
                            3 => modals.active = ActiveModal::ConfirmLogout,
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
                    resp.context_menu(|ui| {
                        if ui.button("↻ Refresh F-List counts").clicked() {
                            actions.push(ModalAction::RefreshSiteCounts);
                            ui.close_menu();
                        }
                    });
                }
            });

            ui.add_space(4.0);
            ui.separator();

            ScrollArea::vertical()
                .drag_to_scroll(false)
                .show(ui, |ui| {
                let mut drag_tracker = SidebarDragTracker::begin(ctx);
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

                ui.add_space(4.0);
                // Centered, evenly spaced global sidebar actions (below Console, above Private Messages)
                let bar_w = ui.available_width();
                ui.allocate_ui_with_layout(
                    Vec2::new(bar_w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let btn_w = 24.0_f32;
                        let gap = 16.0_f32;
                        let group_w = btn_w * 3.0 + gap * 2.0;
                        let left_pad = ((bar_w - group_w) * 0.5).max(0.0);
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if left_pad > 0.0 {
                            ui.add_space(left_pad);
                        }
                        ui.spacing_mut().item_spacing.x = gap;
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
                    },
                );

                ui.add_space(4.0);
                // PMs Header (fixed single-row height; reserves buttons first so label never touches them)
                let pm_hdr_w = ui.available_width();
                ui.allocate_ui_with_layout(
                    Vec2::new(pm_hdr_w, 22.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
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
                            "New Private Message",
                        )
                        .clicked()
                        {
                            modals.active = ActiveModal::AddPmPartner;
                        }
                        if header_icon_button(
                            ui,
                            IconKind::FolderPlus,
                            None,
                            *show_new_pm_group_input,
                            None,
                            palette.text_muted,
                            palette.text_primary,
                            palette.panel_bg,
                            palette.accent,
                            "Create PM Folder",
                        )
                        .clicked()
                        {
                            *show_new_pm_group_input = !*show_new_pm_group_input;
                        }
                        let pm_count = sess.private_convs.len();
                        let pm_title = if ui.available_width() < 130.0 {
                            format!("PMs ({pm_count})")
                        } else {
                            format!("Private Messages ({pm_count})")
                        };
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(pm_title)
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                )
                                .truncate()
                                .selectable(false),
                            )
                            .on_hover_text(format!("Private Messages ({pm_count})"));
                        });
                    },
                );

                if *show_new_pm_group_input {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(new_pm_group_name)
                                .hint_text("Folder name")
                                .desired_width(130.0),
                        );
                        let submit = ui.small_button("Add").clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        if submit && !new_pm_group_name.trim().is_empty() {
                            sess.char_settings.pm_groups.push(ChannelGroup {
                                id: Uuid::new_v4().to_string(),
                                name: new_pm_group_name.trim().to_string(),
                                collapsed: false,
                                channels: Vec::new(),
                            });
                            sess.save_char_settings();
                            new_pm_group_name.clear();
                            *show_new_pm_group_input = false;
                        }
                    });
                }

                let mut select_key: Option<String> = None;
                let mut close_key: Option<String> = None;
                let mut toggle_pin_pm: Option<String> = None;
                let mut assign_pm_group: Option<(Option<String>, String)> = None;
                let mut toggle_pm_folder_collapse: Option<String> = None;
                let mut rename_pm_folder: Option<(String, String)> = None;
                let mut delete_pm_folder: Option<String> = None;
                let mut grouped_pm_partners: HashSet<String> = HashSet::new();
                let pm_groups_snapshot = sess.char_settings.pm_groups.clone();

                let chars_pm = sess.characters_read();
                // PM Folders
                for grp in &pm_groups_snapshot {
                    for pname in &grp.channels {
                        grouped_pm_partners.insert(pname.to_lowercase());
                    }
                    let mut member_count = 0usize;
                    let mut folder_unread = UnreadState::None;
                    let mut folder_unread_count = 0usize;
                    for pm in &sess.private_convs {
                        let partner = pm.partner.as_deref().unwrap_or(&pm.name);
                        if grp.channels.iter().any(|g| g.eq_ignore_ascii_case(partner)) {
                            member_count += 1;
                            folder_unread_count += pm.unread_count;
                            folder_unread = match (folder_unread, pm.unread) {
                                (UnreadState::Mention, _) | (_, UnreadState::Mention) => UnreadState::Mention,
                                (UnreadState::Unread, _) | (_, UnreadState::Unread) => UnreadState::Unread,
                                _ => UnreadState::None,
                            };
                        }
                    }

                    match crate::chat::sidebar_folders::render_sidebar_folder_header(
                        ui,
                        SidebarDragKind::PrivateFolder,
                        &grp.id,
                        &grp.name,
                        grp.collapsed,
                        member_count,
                        folder_unread,
                        folder_unread_count,
                        palette,
                        &mut drag_tracker,
                    ) {
                        crate::chat::sidebar_folders::FolderHeaderEvent::ToggleCollapse => {
                            toggle_pm_folder_collapse = Some(grp.id.clone());
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::Rename(new_name) => {
                            rename_pm_folder = Some((grp.id.clone(), new_name));
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::Delete => {
                            delete_pm_folder = Some(grp.id.clone());
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::None => {}
                    }

                    if !grp.collapsed {
                        ui.scope(|ui| {
                            ui.spacing_mut().indent = 8.0;
                            ui.indent(format!("pm_grp_body:{}", grp.id), |ui| {
                                for pm in &sess.private_convs {
                                    let partner = pm.partner.as_deref().unwrap_or(&pm.name);
                                    if !grp.channels.iter().any(|g| g.eq_ignore_ascii_case(partner)) {
                                        continue;
                                    }
                                    let is_sel = sess.selected_key == pm.key;
                                    let ch_opt = chars_pm.get(&partner.to_lowercase());
                                    let is_pinned = sess
                                        .char_settings
                                        .pinned_private
                                        .iter()
                                        .any(|p| p.eq_ignore_ascii_case(partner));

                                    match render_pm_card(
                                        ui,
                                        &pm.key,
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
                                        &pm_groups_snapshot,
                                        Some(grp.id.clone()),
                                        &mut drag_tracker,
                                    ) {
                                        PmRowEvent::Select => select_key = Some(pm.key.clone()),
                                        PmRowEvent::Close => close_key = Some(pm.key.clone()),
                                        PmRowEvent::TogglePin => toggle_pin_pm = Some(partner.to_string()),
                                        PmRowEvent::OpenProfile => {
                                            actions.push(ModalAction::OpenProfile(partner.to_string()));
                                        }
                                        PmRowEvent::MoveToGroup(gid) => {
                                            assign_pm_group = Some((Some(gid), partner.to_string()));
                                        }
                                        PmRowEvent::RemoveFromGroup => {
                                            assign_pm_group = Some((None, partner.to_string()));
                                        }
                                        PmRowEvent::None => {}
                                    }
                                }
                            });
                        });
                    }
                }

                // Ungrouped PMs
                for pm in &sess.private_convs {
                    let partner = pm.partner.as_deref().unwrap_or(&pm.name);
                    if grouped_pm_partners.contains(&partner.to_lowercase()) {
                        continue;
                    }
                    let is_sel = sess.selected_key == pm.key;
                    let ch_opt = chars_pm.get(&partner.to_lowercase());
                    let is_pinned = sess
                        .char_settings
                        .pinned_private
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(partner));

                    match render_pm_card(
                        ui,
                        &pm.key,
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
                        &pm_groups_snapshot,
                        None,
                        &mut drag_tracker,
                    ) {
                        PmRowEvent::Select => select_key = Some(pm.key.clone()),
                        PmRowEvent::Close => close_key = Some(pm.key.clone()),
                        PmRowEvent::TogglePin => toggle_pin_pm = Some(partner.to_string()),
                        PmRowEvent::OpenProfile => {
                            actions.push(ModalAction::OpenProfile(partner.to_string()));
                        }
                        PmRowEvent::MoveToGroup(gid) => {
                            assign_pm_group = Some((Some(gid), partner.to_string()));
                        }
                        PmRowEvent::RemoveFromGroup => {
                            assign_pm_group = Some((None, partner.to_string()));
                        }
                        PmRowEvent::None => {}
                    }
                }
                drop(chars_pm);

                ui.add_space(8.0);
                // Channels Header (fixed single-row height; reserves buttons first so label never touches them)
                let ch_hdr_w = ui.available_width();
                ui.allocate_ui_with_layout(
                    Vec2::new(ch_hdr_w, 22.0),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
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
                            "Create Channel Folder",
                        )
                        .clicked()
                        {
                            *show_new_group_input = !*show_new_group_input;
                        }
                        let ch_count = sess.channel_convs.len();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!("Channels ({ch_count})"))
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                )
                                .truncate()
                                .selectable(false),
                            )
                            .on_hover_text(format!("Channels ({ch_count})"));
                        });
                    },
                );

                if *show_new_group_input {
                    ui.horizontal(|ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(new_group_name)
                                .hint_text("Folder name")
                                .desired_width(130.0),
                        );
                        let submit = ui.small_button("Add").clicked()
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                        if submit && !new_group_name.trim().is_empty() {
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
                let mut assign_group: Option<(Option<String>, String)> = None;
                let mut toggle_ch_folder_collapse: Option<String> = None;
                let mut rename_ch_folder: Option<(String, String)> = None;
                let mut delete_ch_folder: Option<String> = None;
                let mut grouped_ids: HashSet<String> = HashSet::new();
                let groups_snapshot = sess.char_settings.channel_groups.clone();

                // Channel Folders
                for grp in &groups_snapshot {
                    for cid in &grp.channels {
                        grouped_ids.insert(cid.to_lowercase());
                    }
                    let mut member_count = 0usize;
                    let mut folder_unread = UnreadState::None;
                    let mut folder_unread_count = 0usize;
                    for ch in &sess.channel_convs {
                        let cid = ch.channel_id.as_deref().unwrap_or("");
                        if grp.channels.iter().any(|g| g.eq_ignore_ascii_case(cid)) {
                            member_count += 1;
                            folder_unread_count += ch.unread_count;
                            folder_unread = match (folder_unread, ch.unread) {
                                (UnreadState::Mention, _) | (_, UnreadState::Mention) => UnreadState::Mention,
                                (UnreadState::Unread, _) | (_, UnreadState::Unread) => UnreadState::Unread,
                                _ => UnreadState::None,
                            };
                        }
                    }

                    match crate::chat::sidebar_folders::render_sidebar_folder_header(
                        ui,
                        SidebarDragKind::ChannelFolder,
                        &grp.id,
                        &grp.name,
                        grp.collapsed,
                        member_count,
                        folder_unread,
                        folder_unread_count,
                        palette,
                        &mut drag_tracker,
                    ) {
                        crate::chat::sidebar_folders::FolderHeaderEvent::ToggleCollapse => {
                            toggle_ch_folder_collapse = Some(grp.id.clone());
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::Rename(new_name) => {
                            rename_ch_folder = Some((grp.id.clone(), new_name));
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::Delete => {
                            delete_ch_folder = Some(grp.id.clone());
                        }
                        crate::chat::sidebar_folders::FolderHeaderEvent::None => {}
                    }

                    if !grp.collapsed {
                        ui.scope(|ui| {
                            ui.spacing_mut().indent = 8.0;
                            ui.indent(format!("ch_grp_body:{}", grp.id), |ui| {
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
                                            &ch.key,
                                            &ch.name,
                                            is_sel,
                                            is_pinned,
                                            ch.unread,
                                            ch.unread_count,
                                            ch.ad_runner.active,
                                            palette,
                                            &groups_snapshot,
                                            Some(grp.id.clone()),
                                            &mut drag_tracker,
                                        );
                                        match ev {
                                            ChannelRowEvent::Select => select_key = Some(ch.key.clone()),
                                            ChannelRowEvent::Close => close_key = Some(ch.key.clone()),
                                            ChannelRowEvent::TogglePin => toggle_pin_chan = Some(cid.to_string()),
                                            ChannelRowEvent::MoveToGroup(gid) => assign_group = Some((Some(gid), cid.to_string())),
                                            ChannelRowEvent::RemoveFromGroup => assign_group = Some((None, cid.to_string())),
                                            ChannelRowEvent::None => {}
                                        }
                                    }
                                }
                            });
                        });
                    }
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
                        &ch.key,
                        &ch.name,
                        is_sel,
                        is_pinned,
                        ch.unread,
                        ch.unread_count,
                        ch.ad_runner.active,
                        palette,
                        &groups_snapshot,
                        None,
                        &mut drag_tracker,
                    );
                    match ev {
                        ChannelRowEvent::Select => select_key = Some(ch.key.clone()),
                        ChannelRowEvent::Close => close_key = Some(ch.key.clone()),
                        ChannelRowEvent::TogglePin => toggle_pin_chan = Some(cid.to_string()),
                        ChannelRowEvent::MoveToGroup(gid) => assign_group = Some((Some(gid), cid.to_string())),
                        ChannelRowEvent::RemoveFromGroup => assign_group = Some((None, cid.to_string())),
                        ChannelRowEvent::None => {}
                    }
                }

                if let Some(op) = drag_tracker.finish(ctx, palette) {
                    match op {
                        crate::sidebar_list::SidebarReorderOp::Reorder {
                            kind,
                            from_key,
                            to_key,
                            insert_after,
                            target_group,
                        } => match kind {
                            SidebarDragKind::Private(src_group) => {
                                if src_group != target_group {
                                    if let Some(partner) = sess
                                        .private_convs
                                        .iter()
                                        .find(|p| p.key == from_key)
                                        .map(|p| {
                                            p.partner.as_deref().unwrap_or(&p.name).to_string()
                                        })
                                    {
                                        crate::chat::sidebar_folders::move_item_to_group(
                                            &mut sess.char_settings.pm_groups,
                                            target_group.as_deref(),
                                            &partner,
                                        );
                                        sess.save_char_settings();
                                    }
                                }
                                sess.reorder_private_conversation(
                                    &from_key,
                                    &to_key,
                                    insert_after,
                                );
                            }
                            SidebarDragKind::PrivateFolder => {
                                if crate::chat::sidebar_folders::reorder_groups_vec(
                                    &mut sess.char_settings.pm_groups,
                                    &from_key,
                                    &to_key,
                                    insert_after,
                                ) {
                                    sess.save_char_settings();
                                }
                            }
                            SidebarDragKind::Channel(src_group) => {
                                if src_group != target_group {
                                    if let Some(cid) = sess
                                        .channel_convs
                                        .iter()
                                        .find(|c| c.key == from_key)
                                        .and_then(|c| c.channel_id.clone())
                                    {
                                        crate::chat::sidebar_folders::move_item_to_group(
                                            &mut sess.char_settings.channel_groups,
                                            target_group.as_deref(),
                                            &cid,
                                        );
                                        sess.save_char_settings();
                                    }
                                }
                                sess.reorder_channel_conversation(
                                    &from_key,
                                    &to_key,
                                    insert_after,
                                );
                            }
                            SidebarDragKind::ChannelFolder => {
                                if crate::chat::sidebar_folders::reorder_groups_vec(
                                    &mut sess.char_settings.channel_groups,
                                    &from_key,
                                    &to_key,
                                    insert_after,
                                ) {
                                    sess.save_char_settings();
                                }
                            }
                        },
                        crate::sidebar_list::SidebarReorderOp::MoveIntoFolder {
                            is_pm,
                            from_key,
                            folder_id,
                        } => {
                            if is_pm {
                                if let Some(partner) = sess
                                    .private_convs
                                    .iter()
                                    .find(|p| p.key == from_key)
                                    .map(|p| p.partner.as_deref().unwrap_or(&p.name).to_string())
                                {
                                    crate::chat::sidebar_folders::move_item_to_group(
                                        &mut sess.char_settings.pm_groups,
                                        Some(&folder_id),
                                        &partner,
                                    );
                                    sess.save_char_settings();
                                }
                            } else if let Some(cid) = sess
                                .channel_convs
                                .iter()
                                .find(|c| c.key == from_key)
                                .and_then(|c| c.channel_id.clone())
                            {
                                crate::chat::sidebar_folders::move_item_to_group(
                                    &mut sess.char_settings.channel_groups,
                                    Some(&folder_id),
                                    &cid,
                                );
                                sess.save_char_settings();
                            }
                        }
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
                if let Some(gid) = toggle_pm_folder_collapse {
                    if let Some(g) = sess.char_settings.pm_groups.iter_mut().find(|g| g.id == gid) {
                        g.collapsed = !g.collapsed;
                        sess.save_char_settings();
                    }
                }
                if let Some((gid, new_name)) = rename_pm_folder {
                    if crate::chat::sidebar_folders::rename_group_in_vec(
                        &mut sess.char_settings.pm_groups,
                        &gid,
                        &new_name,
                    ) {
                        sess.save_char_settings();
                    }
                }
                if let Some(gid) = delete_pm_folder {
                    sess.char_settings.pm_groups.retain(|g| g.id != gid);
                    sess.save_char_settings();
                }
                if let Some((gid, partner)) = assign_pm_group {
                    crate::chat::sidebar_folders::move_item_to_group(
                        &mut sess.char_settings.pm_groups,
                        gid.as_deref(),
                        &partner,
                    );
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
                if let Some(gid) = toggle_ch_folder_collapse {
                    if let Some(g) = sess.char_settings.channel_groups.iter_mut().find(|g| g.id == gid) {
                        g.collapsed = !g.collapsed;
                        sess.save_char_settings();
                    }
                }
                if let Some((gid, new_name)) = rename_ch_folder {
                    if crate::chat::sidebar_folders::rename_group_in_vec(
                        &mut sess.char_settings.channel_groups,
                        &gid,
                        &new_name,
                    ) {
                        sess.save_char_settings();
                    }
                }
                if let Some(gid) = delete_ch_folder {
                    sess.char_settings.channel_groups.retain(|g| g.id != gid);
                    sess.save_char_settings();
                }
                if let Some((gid, cid)) = assign_group {
                    crate::chat::sidebar_folders::move_item_to_group(
                        &mut sess.char_settings.channel_groups,
                        gid.as_deref(),
                        &cid,
                    );
                    sess.save_char_settings();
                }
            });
        });

    // ─── RIGHT SIDEBAR (Friends / Members / Inline Profile) ─────────
    let active_kind = sess.active_conversation().kind;
    let active_chan_id = sess.active_conversation().channel_id.clone();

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
                ConversationKind::Private | ConversationKind::Console => "All Friends".into(),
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
                render_online_friends_tab(ui, sess, general, palette, images, &mut actions);
            } else {
                match active_kind {
                    ConversationKind::Channel => {
                        let Some(cid) = active_chan_id.as_deref() else { return };
                        let Some(chan) = sess.channels.get(&cid.to_lowercase()) else { return };

                        let chars = sess.characters_read();
                        let mut names = chan.sorted_member_names(&chars);
                        let total = names.len();

                        // Apply name/status/gender filters (and exclude vanished users from online lists)
                        let flt = member_filter.to_lowercase();
                        names.retain(|n| {
                            if general.is_vanished(n) {
                                return false;
                            }
                            if !flt.is_empty() && !n.to_lowercase().contains(&flt) {
                                return false;
                            }
                            if let Some(c) = chars.get(&n.to_lowercase()) {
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
                                    let sa = chars.get(&a.to_lowercase()).map(|c| c.status.sort_rank()).unwrap_or(9);
                                    let sb = chars.get(&b.to_lowercase()).map(|c| c.status.sort_rank()).unwrap_or(9);
                                    sa.cmp(&sb).then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
                                });
                            }
                            MemberSortMode::Gender => {
                                names.sort_by(|a, b| {
                                    let ga = chars.get(&a.to_lowercase()).map(|c| c.effective_gender().sort_rank()).unwrap_or(9);
                                    let gb = chars.get(&b.to_lowercase()).map(|c| c.effective_gender().sort_rank()).unwrap_or(9);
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
                            names.iter().partition(|n| sess.is_character_friend(n));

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
                                        if let Some(c) = chars.get(&name.to_lowercase()) {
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
                                    let resp = if let Some(c) = chars.get(&name.to_lowercase()) {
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
                    ConversationKind::Private | ConversationKind::Console => {
                        render_all_friends_tab(ui, sess, general, palette, images, &mut actions);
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
                                            check_character_hover(ui, &av, partner);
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
                                            let (gender, st) = sess
                                                .with_character(partner, |c| (c.effective_gender(), c.status))
                                                .unwrap_or((Gender::None, Status::Offline));
                                            ui.colored_label(palette.status_color(st), status_glyph(st));
                                            let partner_vanished = general.is_vanished(partner);
                                            let partner_col = if partner_vanished {
                                                palette.vanished_name_color()
                                            } else {
                                                palette.character_name_color(
                                                    gender,
                                                    images.effective_name_color_override(partner),
                                                    general.colorblind_mode,
                                                    general.show_horizon_name_colors,
                                                )
                                            };
                                            let heading_sz = (general.font_size + 4.0).max(17.0);
                                            let name_resp =
                                                crate::emoji::render::add_character_name_with_emojis(
                                                    ui,
                                                    "",
                                                    partner,
                                                    "",
                                                    partner_vanished,
                                                    general.character_prefix(partner),
                                                    partner_col,
                                                    heading_sz,
                                                    false,
                                                    false,
                                                    Sense::click(),
                                                )
                                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                                            check_character_hover(ui, &name_resp, partner);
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
                                            let ad_count = sess.ad_count_by_character(partner);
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
                                        let status_info = sess.with_character(partner, |c| (c.status, c.status_text.clone()));
                                        if let Some((st, status_txt)) = status_info {
                                            if !status_txt.is_empty() {
                                                let st_parser = BBCodeParser::chat()
                                                    .with_disallowed(general.disallowed_tags.clone());
                                                let st_nodes = st_parser.parse(&status_txt);
                                                let chars = sess.characters_read();
                                                let mut rctx = BBCodeRenderCtx {
                                                    palette,
                                                    colorblind: general.colorblind_mode,
                                                    show_gender_markers: general.show_gender_markers,
                                                    animated_eicons: general.animated_eicons,
                                                    base_font_size: (general.font_size * 0.88).max(11.0),
                                                    characters: &chars,
                                                    images,
                                                    revealed_spoilers,
                                                    scope_id: &format!("pmstat:{partner}"),
                                                    hover_preview_links: true,
                                                    inlines: None,
                                                    underline_users: true,
                                                    pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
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
                                ScrollArea::vertical()
                                    .max_height(150.0)
                                    .drag_to_scroll(false)
                                    .show(ui, |ui| {
                                    let parser = BBCodeParser::chat()
                                        .with_disallowed(general.disallowed_tags.clone());
                                    let nodes = parser.parse(&desc);
                                    let chars = sess.characters_read();
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size * 0.92,
                                        characters: &chars,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &format!("desc:{cid}"),
                                        hover_preview_links: true,
                                        inlines: None,
                                        underline_users: true,
                                        pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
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
            let input_scroll_reserve = ui.spacing().scroll.bar_width
                + ui.spacing().scroll.bar_inner_margin
                + ui.spacing().scroll.bar_outer_margin
                + 4.0;
            let draft_wrap_w = (ui.available_width() - 16.0 - input_scroll_reserve).max(120.0);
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

            crate::chat_overlays::track_conversation_switch(
                ctx,
                &sess.own_character,
                &conv_key,
                conv_kind,
            );
            let force_scroll_bottom = crate::chat_overlays::take_scroll_to_bottom(
                ctx,
                &sess.own_character,
                &conv_key,
            );

            let scroll_reserve = ui.spacing().scroll.bar_width
                + ui.spacing().scroll.bar_inner_margin
                + ui.spacing().scroll.bar_outer_margin
                + 6.0;
            let feed_inner_w = (ui.available_width() - scroll_reserve).max(200.0);
            let viewport_top_y = ui.cursor().min.y;
            let mut anchor_tracker: Option<crate::chat_overlays::ScrollAnchorTracker> = None;

            let scroll_out = ScrollArea::vertical()
                .id_salt(format!("msg_scroll:{}:{conv_key}", sess.own_character))
                .max_height(feed_height)
                .stick_to_bottom(true)
                .drag_to_scroll(false)
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    // Strictly lock inner feed width so BBCode/eicons never cause reflow jitter
                    ui.set_min_width(feed_inner_w);
                    ui.set_max_width(feed_inner_w);

                    let mut tracker = crate::chat_overlays::ScrollAnchorTracker::begin(
                        ctx,
                        &sess.own_character,
                        &conv_key,
                        ui.min_rect().min.y,
                        viewport_top_y,
                    );

                    let mut groups: Vec<Vec<&ChatMessage>> = Vec::new();
                    let can_group_mode =
                        general.layout_mode == ChatLayoutMode::Modern && general.message_grouping;

                    for msg in &messages_snapshot {
                        if msg.msg_type == LogMessageType::Ad && general.is_vanished(&msg.sender) {
                            continue;
                        }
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
                                        && prev.time.with_timezone(&Local).date_naive()
                                            == msg.time.with_timezone(&Local).date_naive()
                                })
                                .unwrap_or(false);

                        if fuse_with_prev {
                            groups.last_mut().unwrap().push(msg);
                        } else {
                            groups.push(vec![msg]);
                        }
                    }

                    let today = Local::now().date_naive();
                    let show_date_dividers = conv_kind != ConversationKind::Console;
                    let mut prev_date: Option<chrono::NaiveDate> = None;
                    let mut prev_sender: Option<&str> = None;
                    let mut just_drew_last_read = false;
                    let viewport_bot_y = viewport_top_y + feed_height;
                    for (group_idx, group) in groups.iter().enumerate() {
                        let mut drew_date_divider = false;
                        if show_date_dividers {
                            if let Some(first) = group.first() {
                                let msg_date = first.time.with_timezone(&Local).date_naive();
                                let crossed_date = prev_date.is_some_and(|d| d != msg_date);
                                let first_non_today = prev_date.is_none() && msg_date != today;
                                if crossed_date || first_non_today {
                                    crate::chat_overlays::render_date_divider(
                                        ui, msg_date, today, palette,
                                    );
                                    drew_date_divider = true;
                                }
                                prev_date = Some(msg_date);
                            }
                        }
                        if let Some(first) = group.first() {
                            let is_user_msg =
                                first.msg_type != LogMessageType::Event && !first.sender.is_empty();
                            if general.show_user_message_dividers
                                && conv_kind != ConversationKind::Console
                                && is_user_msg
                                && !drew_date_divider
                                && !just_drew_last_read
                            {
                                if let Some(prev_s) = prev_sender {
                                    if !prev_s.eq_ignore_ascii_case(&first.sender) {
                                        let w = ui.available_width();
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(w, 6.0),
                                            Sense::hover(),
                                        );
                                        let y = rect.center().y;
                                        let line_col = Color32::from_rgba_unmultiplied(
                                            palette.border.r(),
                                            palette.border.g(),
                                            palette.border.b(),
                                            if palette.dark { 150 } else { 180 },
                                        );
                                        ui.painter().line_segment(
                                            [
                                                egui::pos2(rect.min.x + 8.0, y),
                                                egui::pos2(rect.max.x - 8.0, y),
                                            ],
                                            Stroke::new(1.0_f32, line_col),
                                        );
                                    }
                                }
                            }
                            prev_sender = if is_user_msg {
                                Some(first.sender.as_str())
                            } else {
                                None
                            };
                        }
                        just_drew_last_read = false;

                        let group_top_y = ui.cursor().min.y;
                        let is_visible = group_top_y >= viewport_top_y - 400.0
                            && group_top_y <= viewport_bot_y + 120.0;
                        let prio = if is_visible {
                            100_000_u32.saturating_add(group_idx as u32)
                        } else {
                            group_idx as u32
                        };
                        images.set_fetch_priority(prio);

                        render_chat_message_group(
                            ui,
                            group,
                            today,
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
                        let group_bot_y = ui.cursor().min.y;
                        if let Some(first) = group.first() {
                            tracker.observe_group(first.id, group_top_y, group_bot_y);
                        }

                        if group
                            .last()
                            .map(|m| last_read_id == Some(m.id))
                            .unwrap_or(false)
                        {
                            ui.add(egui::Separator::default().spacing(4.0));
                            just_drew_last_read = true;
                        }
                    }
                    images.reset_fetch_priority();
                    // Reserve bottom dead space below the newest message for breathing room
                    // and the gradient typing indicator bar in DMs.
                    ui.add_space(crate::chat::widgets::CHAT_BOTTOM_DEAD_SPACE);
                    if force_scroll_bottom {
                        ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                    }
                    anchor_tracker = Some(tracker);
                });

            ui.separator();

            // 3. Floating Overlays (Scroll-to-Bottom Button + DM Typing Indicator)
            let modal_open =
                modals.active != ActiveModal::None || modals.media_lightbox_url.is_some();
            let max_scroll_y =
                (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
            let dist_from_bottom = (max_scroll_y - scroll_out.state.offset.y).max(0.0);
            if let Some(tracker) = anchor_tracker {
                tracker.finish(
                    ctx,
                    scroll_out.id,
                    scroll_out.state,
                    max_scroll_y,
                    dist_from_bottom,
                    force_scroll_bottom,
                );
            }
            if crate::chat_overlays::render_scroll_to_bottom_button(
                ctx,
                &sess.own_character,
                &conv_key,
                scroll_out.inner_rect,
                dist_from_bottom,
                modal_open,
                palette,
            ) {
                crate::chat_overlays::request_scroll_to_bottom(
                    ctx,
                    &sess.own_character,
                    &conv_key,
                    2,
                );
            }
            if conv_kind == ConversationKind::Private {
                crate::chat::widgets::render_typing_gradient_bar(
                    ctx,
                    &conv_key,
                    &conv_name,
                    sess.active_conversation().typing_status,
                    scroll_out.inner_rect,
                    modal_open,
                    palette,
                );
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
            crate::chat_overlays::apply_pending_input_focus(
                ctx,
                &sess.own_character,
                &conv_key,
                conv_kind,
                modal_open,
                text_edit_id,
            );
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
                            let chars = sess.characters_read();
                            let mut rctx = BBCodeRenderCtx {
                                palette,
                                colorblind: general.colorblind_mode,
                                show_gender_markers: general.show_gender_markers,
                                animated_eicons: general.animated_eicons,
                                base_font_size: general.font_size,
                                characters: &chars,
                                images,
                                revealed_spoilers,
                                scope_id: "bbcode_preview",
                                hover_preview_links: true,
                                inlines: None,
                                underline_users: true,
                                pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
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
                    // Lock inner text width before ScrollArea so scrollbar visibility never shifts
                    // wrap_width and causes sudden visual line breaks while typing.
                    let input_inner_w = (ui.available_width() - input_scroll_reserve).max(120.0);
                    ScrollArea::vertical()
                        .id_salt(format!("chat_input_scroll:{conv_key}"))
                        .max_height((rem_h - 14.0).max(56.0))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let spellcheck_on =
                                general.spellcheck_enabled && conv_kind != ConversationKind::Console;
                            let custom_dict_snap = general.custom_dictionary.clone();
                            let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                                let active_cursor = crate::spellcheck::active_edit_cursor(
                                    ui.ctx(),
                                    text_edit_id,
                                    text,
                                );
                                let job = crate::spellcheck::build_spellcheck_layout_job(
                                    ui,
                                    text,
                                    wrap_width,
                                    palette,
                                    spellcheck_on,
                                    &custom_dict_snap,
                                    active_cursor,
                                );
                                ui.fonts(|f| f.layout_job(job))
                            };
                            let buf = sess.active_conversation_mut().entered_text_mut();
                            let return_key = if general.enter_send {
                                Some(egui::KeyboardShortcut::new(
                                    egui::Modifiers::SHIFT,
                                    egui::Key::Enter,
                                ))
                            } else {
                                Some(egui::KeyboardShortcut::new(
                                    egui::Modifiers::NONE,
                                    egui::Key::Enter,
                                ))
                            };
                            let output = egui::TextEdit::multiline(buf)
                                .id(text_edit_id)
                                .frame(false)
                                .desired_width(input_inner_w)
                                .min_size(Vec2::new(input_inner_w, (rem_h - 16.0).max(54.0)))
                                .return_key(return_key)
                                .layouter(&mut layouter)
                                .hint_text(if conv_kind == ConversationKind::Console {
                                    "Type a /command (e.g. /join Frontpage, /uptime)..."
                                } else if is_sending_ads {
                                    "Write your Roleplay Ad (LRP)..."
                                } else {
                                    "Type a message or /command..."
                                })
                                .show(ui);

                            if crate::spellcheck::attach_text_edit_context_menu(
                                ctx,
                                &output,
                                buf,
                                spellcheck_on,
                                &mut general.custom_dictionary,
                                true,
                            ) {
                                input_changed = true;
                            }

                            let resp = output.response;
                            if resp.changed() {
                                input_changed = true;
                            }
                            if resp.has_focus() && enter_only {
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

    actions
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

#[allow(clippy::too_many_arguments)]
fn render_chat_message_group(
    ui: &mut egui::Ui,
    group: &[&ChatMessage],
    today: chrono::NaiveDate,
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

    let first_ts = crate::chat_overlays::format_message_timestamp(
        first.time.with_timezone(&Local),
        today,
        general.use_12_hour_time,
        general.show_seconds,
    );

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

    let chars = sess.characters_read();
    let (partner_is_friend, partner_is_bookmarked) = if is_dm {
        sess.active_conversation()
            .partner
            .as_deref()
            .map(|p| {
                let ch = chars.get(&p.to_lowercase());
                let is_friend =
                    sess.is_character_friend(p) || ch.map(|c| c.is_friend).unwrap_or(false);
                let is_bookmarked = ch.map(|c| c.is_bookmarked).unwrap_or(false);
                (is_friend, is_bookmarked)
            })
            .unwrap_or((false, false))
    } else {
        (false, false)
    };
    let default_embeds = general.media_embed_policy.allows_by_default(
        is_dm,
        is_console,
        partner_is_friend,
        partner_is_bookmarked,
    );
    let allow_dm_embeds = sess
        .char_settings
        .conversation_settings
        .get(&sess.active_conversation().key)
        .map(|s| s.media_embeds)
        .unwrap_or(fchat_storage::TriState::Default)
        .resolve(default_embeds);

    // Render in-conversation system/status events as unmistakable, themed status cards
    // (works in both Modern and Classic layouts; Console keeps its own compact log cards).
    if !is_console && first.msg_type == LogMessageType::Event {
        for msg in group {
            let ts = crate::chat_overlays::format_message_timestamp(
                msg.time.with_timezone(&Local),
                today,
                general.use_12_hour_time,
                general.show_seconds,
            );
            if let Some(act) = crate::chat::status_card::render_status_event_card(
                ui,
                msg.id,
                &msg.text,
                &ts,
                &chars,
                general,
                palette,
                images,
                parser,
                revealed_spoilers,
                allow_dm_embeds,
                &sess.char_settings.favorite_eicons,
                actions,
            ) {
                push_bbcode_action(act, actions);
            }
        }
        return;
    }

    let sender_vanished = !first.sender.is_empty() && general.is_vanished(&first.sender);
    let sender_display = crate::theme::format_character_display_name_with_prefix(
        &first.sender,
        sender_vanished,
        if first.sender.is_empty() {
            None
        } else {
            general.character_prefix(&first.sender)
        },
    );
    let sender_color = if sender_vanished {
        palette.vanished_name_color()
    } else if let Some(cc) = images.effective_name_color_override(&first.sender) {
        palette.character_name_color(
            Gender::None,
            Some(cc),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    } else {
        chars
            .get(&first.sender.to_lowercase())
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
                        let ts = crate::chat_overlays::format_message_timestamp(
                            msg.time.with_timezone(&Local),
                            today,
                            general.use_12_hour_time,
                            general.show_seconds,
                        );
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
                                        characters: &chars,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                        pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                    };
                                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                        push_bbcode_action(act, actions);
                                    }
                                }
                                LogMessageType::Action => {
                                    let mut rctx = BBCodeRenderCtx {
                                        palette,
                                        colorblind: general.colorblind_mode,
                                        show_gender_markers: general.show_gender_markers,
                                        animated_eicons: general.animated_eicons,
                                        base_font_size: general.font_size,
                                        characters: &chars,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                        pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                    };
                                    if let Some(act) = crate::bbcode_render::render_action_bbcode(
                                        ui,
                                        &sender_display,
                                        sender_color,
                                        &body_text,
                                        &nodes,
                                        &mut rctx,
                                    ) {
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
                                        let resp = crate::chat::widgets::clickable_character_name(
                                            ui,
                                            &format!("{sender_display}:"),
                                            sender_color,
                                            general.font_size,
                                            false,
                                            false,
                                        );
                                        check_character_hover(ui, &resp, &msg.sender);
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
                                        characters: &chars,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                        pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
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
                                characters: &chars,
                                images,
                                revealed_spoilers,
                                scope_id: &scope,
                                hover_preview_links: !allow_dm_embeds,
                                inlines: None,
                                underline_users: !is_console,
                                pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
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
                                    check_character_hover(ui, &resp, &first.sender);
                                    if resp.clicked() {
                                        actions.push(ModalAction::OpenProfile(first.sender.clone()));
                                    } else if resp.secondary_clicked() {
                                        actions.push(ModalAction::OpenUserMenu(first.sender.clone()));
                                    }
                                } else {
                                    // Reserve exact 36x36 box while loading so short messages never change height
                                    let (rect, resp) =
                                        ui.allocate_exact_size(Vec2::splat(36.0), Sense::click());
                                    ui.painter().rect_filled(rect, 5.0, palette.panel_bg);
                                    check_character_hover(ui, &resp, &first.sender);
                                    if resp.clicked() {
                                        actions.push(ModalAction::OpenProfile(first.sender.clone()));
                                    } else if resp.secondary_clicked() {
                                        actions.push(ModalAction::OpenUserMenu(first.sender.clone()));
                                    }
                                }
                            }

                            ui.vertical(|ui| {
                                ui.set_width(ui.available_width());

                                // Header rendered once for the whole fused card
                                if !first.sender.is_empty() {
                                    ui.horizontal(|ui| {
                                        let resp = crate::chat::widgets::clickable_character_name(
                                            ui,
                                            &sender_display,
                                            sender_color,
                                            general.font_size,
                                            false,
                                            false,
                                        );
                                        check_character_hover(ui, &resp, &first.sender);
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
                                            let sub_ts =
                                                crate::chat_overlays::format_message_timestamp(
                                                    msg.time.with_timezone(&Local),
                                                    today,
                                                    general.use_12_hour_time,
                                                    general.show_seconds,
                                                );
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
                                        characters: &chars,
                                        images,
                                        revealed_spoilers,
                                        scope_id: &scope,
                                        hover_preview_links: !allow_dm_embeds,
                                        inlines: None,
                                        underline_users: !is_console,
                                        pinned_eicons: &general.pinned_eicons,
                                        char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                    };
                                    let act = if msg.msg_type == LogMessageType::Action {
                                        crate::bbcode_render::render_action_bbcode(
                                            ui,
                                            &msg.sender,
                                            sender_color,
                                            &body_text,
                                            &nodes,
                                            &mut rctx,
                                        )
                                    } else {
                                        render_bbcode(ui, &nodes, &mut rctx)
                                    };
                                    if let Some(act) = act {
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
        BBCodeAction::TogglePinEIcon { name, global } => {
            actions.push(ModalAction::TogglePinEIcon { name, global })
        }
        BBCodeAction::VisualizeMeasurement {
            label,
            cm,
            image_url,
        } => {
            actions.push(ModalAction::VisualizeMeasurement {
                label,
                cm,
                subject: None,
                preferred_shape: None,
                image_url,
            });
        }
    }
}
