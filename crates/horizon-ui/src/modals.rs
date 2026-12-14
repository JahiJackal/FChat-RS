use crate::audio;
use crate::bbcode_render::{
    intercept_bbcode_url_paste, mark_hovered_character, render_bbcode, BBCodeAction,
    BBCodeRenderCtx,
};
use crate::fonts::{bold_font_family, font_label_for_path, SystemFont};
use crate::media::{add_avatar_image, fit_media_size, ImageCache, MediaStatus};
use crate::theme::{gender_marker, status_glyph, ThemePalette};
use chrono::Local;
use egui::{Color32, RichText, ScrollArea, Vec2};
use fchat_bbcode::BBCodeParser;
use fchat_core::{
    channel_conv_key, ChatSession, ConversationKind, SoundId, UnreadState, COMMAND_HELP,
    CONSOLE_KEY,
};
use fchat_protocol::{
    eicon_url, gallery_image_url, gallery_thumb_url, profile_url, ChannelMode, CharacterImage,
    CharacterProfile, ClientCommand, FksRequest, Gender, MappingList, Status,
};
use fchat_storage::{
    format_day_number, AdEntry, BackupImportOptions, BackupImportReport, BackupInspection,
    ChatLayoutMode, ColorblindMode, ConversationSettings, GalleryMode, GeneralSettings, LogRecord,
    LogStore, SavedSearch, ThemeKind, TriState,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModal {
    None,
    ChannelBrowser,
    CharacterSearch,
    ProfileViewer,
    LogViewer,
    ImportBackup,
    AdCenter,
    AdLauncher,
    StatusSwitcher,
    Settings,
    QuickJump,
    CommandHelp,
    EIconPicker,
    ManageChannel,
    ReportDialog,
    AddPmPartner,
    UserMenu,
    ConversationSettings,
    UserAds,
    SharedChannels,
    UserMemo,
    RecentConversations,
}

#[derive(Default)]
pub struct ModalStates {
    pub active: ActiveModal,

    // Channel browser
    pub chan_tab_private: bool,
    pub chan_filter: String,
    pub chan_sort_count: bool,
    pub new_room_name: String,

    // Character search
    pub search_genders: HashSet<String>,
    pub search_orientations: HashSet<String>,
    pub search_languages: HashSet<String>,
    pub search_furryprefs: HashSet<String>,
    pub search_roles: HashSet<String>,
    pub search_positions: HashSet<String>,
    pub search_kink_query: String,
    pub search_selected_kinks: Vec<(u64, String)>,
    pub search_filter_queries: [String; 6],
    pub search_show_results: bool,
    pub search_show_history: bool,
    pub search_results_filter: String,
    pub search_looking_only: bool,
    pub search_mappings_requested: bool,

    // Profile viewer
    pub profile_target: String,
    pub profile_history: Vec<String>,
    pub profile_history_idx: usize,
    pub profile_tab: usize, // 0=Overview, 1=Info, 2=Images
    pub profile_memo_draft: String,
    pub profile_memo_loaded_for: String,
    pub expanded_kinks: HashSet<String>,
    pub expand_all_kinks: bool,
    pub gallery_lightbox_idx: Option<usize>,
    pub gallery_lightbox_zoom: Option<f32>,
    /// Inline friend-request status message for the currently open profile: `(target_low, msg, is_error)`.
    pub profile_friend_status: Option<(String, String, bool)>,

    // Log viewer
    pub log_char: String,
    pub log_conv_key: String,
    pub log_day: Option<u16>,
    pub log_search: String,
    pub log_records: Vec<LogRecord>,
    pub log_days: Vec<u16>,
    pub log_loaded_key: String,

    // Status switcher
    pub status_draft: Status,
    pub status_msg_draft: String,

    // Quick jump
    pub quick_jump_query: String,
    pub quick_jump_focus_req: bool,

    // Ad center / launcher
    pub ad_edit_id: Option<String>,
    pub ad_edit_tags: String,
    pub ad_edit_content: String,
    pub launcher_tags: HashSet<String>,
    pub launcher_channels: HashSet<String>,
    pub launcher_random: bool,
    pub launcher_timeout_mins: u64,
    pub launcher_interval_mins: u64,

    // Settings
    pub settings_tab: usize,
    pub hl_words_buf: String,
    pub hl_users_buf: String,
    pub disallowed_tags_buf: String,
    pub custom_log_dir_buf: String,
    pub detected_horizon_dirs: Vec<PathBuf>,
    pub font_search: String,
    pub show_all_fonts: bool,
    pub system_fonts: Vec<SystemFont>,
    pub font_error: Option<String>,
    pub sxcu_paste_buf: String,
    pub sxcu_status: Option<(String, bool)>,
    pub uploader_test_busy: bool,
    pub uploader_test_result: Option<Result<String, String>>,

    // Horizon backup import
    pub backup_path_input: String,
    pub backup_inspection: Option<BackupInspection>,
    pub backup_options: Option<BackupImportOptions>,
    pub backup_error: Option<String>,
    pub backup_in_progress: bool,
    pub backup_report: Option<BackupImportReport>,

    // Eicon picker
    pub eicon_tab: usize, // 0=Pinned, 1=Search
    pub eicon_query: String,
    pub eicon_pinned_filter: String,
    pub eicon_custom_input: String,

    // Manage channel
    pub manage_desc_draft: String,
    pub manage_target_user: String,
    pub manage_timeout_mins: u32,
    pub manage_loaded_chan: String,

    // Report dialog
    pub report_user: String,
    pub report_text: String,

    // Add PM partner
    pub pm_partner_input: String,

    // User menu
    pub user_menu_target: String,
    pub user_menu_timeout_mins: u32,
    pub user_menu_pos: Option<egui::Pos2>,
    pub user_menu_opened_frame: u64,

    // Per-conversation settings
    pub conv_settings_key: String,
    pub conv_settings_hl_words: String,
    pub conv_settings_hl_users: String,

    // DM helper modals: Ads, Shared Channels, Memo
    pub user_ads_target: String,
    pub shared_channels_target: String,
    pub memo_target: String,
    pub memo_draft: String,
    pub memo_loaded_for: String,
    pub memo_error: Option<String>,

    // Recent conversations modal
    pub recent_tab: usize, // 0=Private Messages, 1=Channels
    pub recent_filter: String,
}

impl Default for ActiveModal {
    fn default() -> Self {
        ActiveModal::None
    }
}

/// Actions emitted by modals to be executed by `HorizonApp`.
#[derive(Debug, Clone)]
pub enum ModalAction {
    FetchProfile(String),
    FetchMemo(String),
    SaveMemo {
        target_name: String,
        target_id: u64,
        note: String,
    },
    ToggleBookmark { name: String, add: bool },
    SendFriendRequest { target_name: String, target_id: u64 },
    RemoveFriend { target_name: String, target_id: u64 },
    SubmitReport { character: String, report_text: String, channel: String, report_user: Option<String> },
    InsertIntoInput(String),
    SaveGeneralSettings,
    FetchMappings,
    OpenProfile(String),
    OpenUserMenu(String),
    JoinChannel(String),
    OpenUrl(String),
    PickBackupFile,
    InspectBackup(PathBuf),
    RunBackupImport {
        path: PathBuf,
        options: BackupImportOptions,
    },
    PickLogDir,
    PickFontFile,
    PickSxcuFile,
    TestImageUploader(Option<String>),
    PickImageToUpload(String),
}

pub fn render_modals(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    session: Option<&mut ChatSession>,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    profiles: &HashMap<String, CharacterProfile>,
    loading_profiles: &HashSet<String>,
    memos: &HashMap<String, (u64, String)>,
    loading_memos: &HashSet<String>,
    mappings: Option<&MappingList>,
    eicon_index: &[String],
    eicon_syncing: bool,
    log_store: &LogStore,
    revealed_spoilers: &mut HashSet<String>,
) -> Vec<ModalAction> {
    let mut actions = Vec::new();
    if modals.active == ActiveModal::None {
        return actions;
    }

    // Close lightbox first, otherwise close active modal on Escape
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        if modals.gallery_lightbox_idx.is_some() {
            modals.gallery_lightbox_idx = None;
        } else {
            modals.active = ActiveModal::None;
        }
        return actions;
    }

    match modals.active {
        ActiveModal::None => {}
        ActiveModal::ChannelBrowser => {
            if let Some(sess) = session {
                show_channel_browser(ctx, modals, sess, palette);
            }
        }
        ActiveModal::CharacterSearch => {
            if let Some(sess) = session {
                show_character_search(
                    ctx,
                    modals,
                    sess,
                    general,
                    mappings,
                    palette,
                    images,
                    revealed_spoilers,
                    &mut actions,
                );
            }
        }
        ActiveModal::ProfileViewer => {
            show_profile_viewer(
                ctx,
                modals,
                session,
                general,
                palette,
                images,
                profiles,
                loading_profiles,
                mappings,
                revealed_spoilers,
                &mut actions,
            );
        }
        ActiveModal::LogViewer => {
            show_log_viewer(ctx, modals, log_store, general, palette);
        }
        ActiveModal::ImportBackup => {
            show_import_backup(ctx, modals, palette, &mut actions);
        }
        ActiveModal::AdCenter => {
            if let Some(sess) = session {
                show_ad_center(ctx, modals, sess, palette);
            }
        }
        ActiveModal::AdLauncher => {
            if let Some(sess) = session {
                show_ad_launcher(ctx, modals, sess, palette);
            }
        }
        ActiveModal::StatusSwitcher => {
            if let Some(sess) = session {
                show_status_switcher(ctx, modals, sess, palette);
            }
        }
        ActiveModal::Settings => {
            show_settings(ctx, modals, general, palette, &mut actions);
        }
        ActiveModal::QuickJump => {
            if let Some(sess) = session {
                show_quick_jump(ctx, modals, sess, palette);
            }
        }
        ActiveModal::CommandHelp => {
            show_command_help(ctx, modals, palette);
        }
        ActiveModal::EIconPicker => {
            show_eicon_picker(
                ctx,
                modals,
                session,
                general,
                palette,
                images,
                eicon_index,
                eicon_syncing,
                &mut actions,
            );
        }
        ActiveModal::ManageChannel => {
            if let Some(sess) = session {
                show_manage_channel(ctx, modals, sess, palette);
            }
        }
        ActiveModal::ReportDialog => {
            if let Some(sess) = session {
                show_report_dialog(ctx, modals, sess, palette, &mut actions);
            }
        }
        ActiveModal::AddPmPartner => {
            if let Some(sess) = session {
                show_add_pm(ctx, modals, sess, palette);
            }
        }
        ActiveModal::UserMenu => {
            if let Some(sess) = session {
                show_user_menu(
                    ctx,
                    modals,
                    sess,
                    general,
                    palette,
                    images,
                    revealed_spoilers,
                    &mut actions,
                );
            }
        }
        ActiveModal::ConversationSettings => {
            if let Some(sess) = session {
                show_conversation_settings(ctx, modals, sess, palette);
            }
        }
        ActiveModal::UserAds => {
            if let Some(sess) = session {
                show_user_ads(
                    ctx,
                    modals,
                    sess,
                    general,
                    palette,
                    images,
                    revealed_spoilers,
                    &mut actions,
                );
            }
        }
        ActiveModal::SharedChannels => {
            if let Some(sess) = session {
                show_shared_channels(ctx, modals, sess, palette);
            }
        }
        ActiveModal::UserMemo => {
            show_user_memo(ctx, modals, palette, memos, loading_memos, &mut actions);
        }
        ActiveModal::RecentConversations => {
            if let Some(sess) = session {
                show_recent_conversations(ctx, modals, sess, general, palette, images);
            }
        }
    }

    actions
}

/// Render an unmovable, viewport-clamped, centered modal overlay with a dimmed backdrop,
/// header bar (title + ✕ close button), and click-outside-to-close (matching the Profile modal).
fn show_centered_modal(
    ctx: &egui::Context,
    id_salt: &str,
    title: impl Into<String>,
    desired_size: [f32; 2],
    palette: &ThemePalette,
    open: &mut bool,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let screen = ctx.screen_rect();
    let max_w = (screen.width() * 0.92)
        .min(screen.width() - 32.0)
        .max(280.0);
    let max_h = (screen.height() * 0.92)
        .min(screen.height() - 32.0)
        .max(180.0);
    let modal_w = desired_size[0].min(max_w).max(280.0);
    let modal_h = desired_size[1].min(max_h).max(140.0);
    let modal_rect = egui::Rect::from_center_size(screen.center(), Vec2::new(modal_w, modal_h));
    let title_str = title.into();

    egui::Area::new(egui::Id::new(("horizon_centered_modal", id_salt)))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop_resp = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(6, 8, 16, 175),
            );
            let clicked_outside = backdrop_resp.clicked()
                && ctx
                    .input(|i| i.pointer.interact_pos())
                    .map(|p| !modal_rect.contains(p))
                    .unwrap_or(false);
            if clicked_outside {
                *open = false;
            }

            let mut modal_ui = ui.new_child(egui::UiBuilder::new().max_rect(modal_rect));
            modal_ui.set_clip_rect(modal_rect);

            egui::Frame::new()
                .fill(palette.body_bg)
                .stroke(egui::Stroke::new(1.5_f32, palette.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(12))
                .show(&mut modal_ui, |ui| {
                    let inner_size = Vec2::new(
                        (modal_rect.width() - 24.0).max(200.0),
                        (modal_rect.height() - 24.0).max(100.0),
                    );
                    ui.set_min_size(inner_size);
                    ui.set_max_size(inner_size);

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&title_str)
                                .strong()
                                .size(15.5)
                                .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(RichText::new("✕").strong())
                                .on_hover_text("Close (Esc)")
                                .clicked()
                            {
                                *open = false;
                            }
                        });
                    });
                    ui.separator();

                    let body_h = ui.available_height().max(40.0);
                    ui.allocate_ui_with_layout(
                        Vec2::new(inner_size.x, body_h),
                        egui::Layout::top_down(egui::Align::LEFT),
                        |ui| {
                            ui.set_max_width(inner_size.x);
                            ui.set_max_height(body_h);
                            add_contents(ui);
                        },
                    );
                });
        });
}

fn show_channel_browser(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "channel_browser",
        "Channel Browser",
        [640.0, 560.0],
        palette,
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut modals.chan_tab_private, false, format!("Official Public ({})", sess.official_channels.len()));
                ui.selectable_value(&mut modals.chan_tab_private, true, format!("Open Private Rooms ({})", sess.open_rooms.len()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("↻ Refresh").clicked() {
                        sess.send_protocol(ClientCommand::Cha);
                        sess.send_protocol(ClientCommand::Ors);
                    }
                    let sort_lbl = if modals.chan_sort_count { "Sort: Users" } else { "Sort: A-Z" };
                    if ui.button(sort_lbl).clicked() {
                        modals.chan_sort_count = !modals.chan_sort_count;
                    }
                });
            });
            ui.add(egui::TextEdit::singleline(&mut modals.chan_filter).hint_text("Filter channels...").desired_width(f32::INFINITY));
            ui.separator();

            let filter_low = modals.chan_filter.to_lowercase();
            let joined: HashSet<String> = sess
                .channel_convs
                .iter()
                .filter_map(|c| c.channel_id.as_ref().map(|id| id.to_lowercase()))
                .collect();

            ScrollArea::vertical().max_height(350.0).show(ui, |ui| {
                if !modals.chan_tab_private {
                    let mut rows = sess.official_channels.clone();
                    if !filter_low.is_empty() {
                        rows.retain(|c| c.name.to_lowercase().contains(&filter_low));
                    }
                    if modals.chan_sort_count {
                        rows.sort_by(|a, b| b.characters.cmp(&a.characters).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                    } else {
                        rows.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
                    }
                    for ch in rows {
                        let is_joined = joined.contains(&ch.name.to_lowercase());
                        let mut checked = is_joined;
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    sess.send_protocol(ClientCommand::Jch { channel: ch.name.clone() });
                                } else {
                                    sess.close_conversation(&channel_conv_key(&ch.name));
                                }
                            }
                            ui.label(RichText::new(&ch.name).strong());
                            ui.label(RichText::new(format!("({}) [{}]", ch.characters, ch.mode.as_str())).small().color(palette.text_muted));
                        });
                    }
                } else {
                    let mut rows = sess.open_rooms.clone();
                    if !filter_low.is_empty() {
                        rows.retain(|c| c.title.to_lowercase().contains(&filter_low) || c.id.to_lowercase().contains(&filter_low));
                    }
                    if modals.chan_sort_count {
                        rows.sort_by(|a, b| b.characters.cmp(&a.characters).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())));
                    } else {
                        rows.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
                    }
                    for rm in rows {
                        let is_joined = joined.contains(&rm.id.to_lowercase());
                        let mut checked = is_joined;
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, "").changed() {
                                if checked {
                                    sess.send_protocol(ClientCommand::Jch { channel: rm.id.clone() });
                                } else {
                                    sess.close_conversation(&channel_conv_key(&rm.id));
                                }
                            }
                            ui.label(RichText::new(&rm.title).strong());
                            ui.label(RichText::new(format!("({})", rm.characters)).small().color(palette.text_muted));
                        });
                    }
                }
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Create private room:");
                let resp = ui.text_edit_singleline(&mut modals.new_room_name);
                if (ui.button("Create").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                    && !modals.new_room_name.trim().is_empty()
                {
                    sess.send_protocol(ClientCommand::Ccr {
                        channel: modals.new_room_name.trim().to_string(),
                    });
                    modals.new_room_name.clear();
                }
            });
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_character_search(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &mut GeneralSettings,
    mappings: Option<&MappingList>,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    if mappings.is_none() && !modals.search_mappings_requested {
        modals.search_mappings_requested = true;
        actions.push(ModalAction::FetchMappings);
    }

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.86).clamp(760.0, 1020.0);
    let modal_h = (screen.height() * 0.86).clamp(560.0, 780.0);

    let mut open = true;
    show_centered_modal(
        ctx,
        "character_search",
        "Character Search",
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            // Top tab strip
            ui.horizontal(|ui| {
                ui.selectable_value(&mut modals.search_show_results, false, "Search Filters");
                let res_label = if sess.search_in_progress {
                    "Results (Searching...)".to_string()
                } else {
                    format!("Results ({})", sess.search_results.len())
                };
                ui.selectable_value(&mut modals.search_show_results, true, res_label);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !modals.search_show_results {
                        let hist_lbl = if general.search_history.is_empty() {
                            "History".to_string()
                        } else {
                            format!("History ({})", general.search_history.len())
                        };
                        if ui
                            .selectable_label(modals.search_show_history, hist_lbl)
                            .clicked()
                        {
                            modals.search_show_history = !modals.search_show_history;
                        }
                    } else if ui.button("← Search Again").clicked() {
                        modals.search_show_results = false;
                    }
                    if mappings.is_none() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Loading F-List filters...")
                                    .small()
                                    .color(palette.text_muted),
                            );
                        });
                    }
                });
            });
            ui.separator();

            let body_h = (modal_h - 148.0).max(320.0);

            if !modals.search_show_results {
                // Optional collapsible Search History drawer (like Horizon's CharacterSearchHistory.vue)
                if modals.search_show_history {
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Recent Searches")
                                        .family(bold_font_family())
                                        .color(palette.text_primary),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Close").clicked() {
                                            modals.search_show_history = false;
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            if general.search_history.is_empty() {
                                ui.label(
                                    RichText::new("No saved searches yet. Run a search to save it to history.")
                                        .small()
                                        .italics()
                                        .color(palette.text_muted),
                                );
                            } else {
                                let mut load_idx: Option<usize> = None;
                                let mut remove_idx: Option<usize> = None;
                                ScrollArea::vertical()
                                    .id_salt("search_history_scroll")
                                    .max_height(140.0)
                                    .show(ui, |ui| {
                                        for (idx, entry) in
                                            general.search_history.iter().enumerate()
                                        {
                                            ui.horizontal(|ui| {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(entry.summary())
                                                                .small()
                                                                .color(palette.text_primary),
                                                        )
                                                        .fill(palette.panel_bg),
                                                    )
                                                    .clicked()
                                                {
                                                    load_idx = Some(idx);
                                                }
                                                if ui
                                                    .small_button("×")
                                                    .on_hover_text("Remove from history")
                                                    .clicked()
                                                {
                                                    remove_idx = Some(idx);
                                                }
                                            });
                                        }
                                    });
                                if let Some(idx) = load_idx {
                                    if let Some(saved) = general.search_history.get(idx).cloned() {
                                        modals.search_selected_kinks = saved.kinks;
                                        modals.search_genders = saved.genders.into_iter().collect();
                                        modals.search_orientations =
                                            saved.orientations.into_iter().collect();
                                        modals.search_languages =
                                            saved.languages.into_iter().collect();
                                        modals.search_furryprefs =
                                            saved.furryprefs.into_iter().collect();
                                        modals.search_roles = saved.roles.into_iter().collect();
                                        modals.search_positions =
                                            saved.positions.into_iter().collect();
                                        modals.search_show_history = false;
                                    }
                                }
                                if let Some(idx) = remove_idx {
                                    general.search_history.remove(idx);
                                }
                            }
                        });
                    ui.add_space(6.0);
                }

                // Build option lists from F-List mapping-list.php (using Horizon's exact listitem keys)
                let gender_opts: Vec<String> = mappings
                    .map(|m| mapping_list_values(m, "gender"))
                    .filter(|v| !v.is_empty())
                    .unwrap_or_else(|| Gender::ALL.iter().map(|g| g.as_str().to_string()).collect());
                let orientation_opts = mappings
                    .map(|m| mapping_list_values(m, "orientation"))
                    .unwrap_or_default();
                let language_opts = mappings
                    .map(|m| mapping_list_values(m, "languagepreference"))
                    .unwrap_or_default();
                let furrypref_opts = mappings
                    .map(|m| mapping_list_values(m, "furrypref"))
                    .unwrap_or_default();
                let role_opts = mappings
                    .map(|m| mapping_list_values(m, "subdom"))
                    .unwrap_or_default();
                let position_opts = mappings
                    .map(|m| mapping_list_values(m, "position"))
                    .unwrap_or_default();

                // Single-column vertical list of search filter categories (options hidden until searched)
                let list_h = (body_h - 62.0).max(240.0);
                ScrollArea::vertical()
                    .id_salt("search_filters_scroll")
                    .max_height(list_h)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;

                        // 1. Kinks (max 5)
                        render_kink_filter_card(
                            ui,
                            mappings,
                            &mut modals.search_kink_query,
                            &mut modals.search_selected_kinks,
                            palette,
                        );
                        // 2. Genders
                        render_filterable_select_card(
                            ui,
                            "sf_genders",
                            "Genders",
                            &gender_opts,
                            &mut modals.search_filter_queries[0],
                            &mut modals.search_genders,
                            palette,
                        );
                        // 3. Orientations
                        render_filterable_select_card(
                            ui,
                            "sf_orientations",
                            "Orientations",
                            &orientation_opts,
                            &mut modals.search_filter_queries[1],
                            &mut modals.search_orientations,
                            palette,
                        );
                        // 4. Languages
                        render_filterable_select_card(
                            ui,
                            "sf_languages",
                            "Languages",
                            &language_opts,
                            &mut modals.search_filter_queries[2],
                            &mut modals.search_languages,
                            palette,
                        );
                        // 5. Furry Preferences
                        render_filterable_select_card(
                            ui,
                            "sf_furryprefs",
                            "Furry Preferences",
                            &furrypref_opts,
                            &mut modals.search_filter_queries[3],
                            &mut modals.search_furryprefs,
                            palette,
                        );
                        // 6. Roles (Dom/Sub)
                        render_filterable_select_card(
                            ui,
                            "sf_roles",
                            "Roles",
                            &role_opts,
                            &mut modals.search_filter_queries[4],
                            &mut modals.search_roles,
                            palette,
                        );
                        // 7. Positions
                        render_filterable_select_card(
                            ui,
                            "sf_positions",
                            "Positions",
                            &position_opts,
                            &mut modals.search_filter_queries[5],
                            &mut modals.search_positions,
                            palette,
                        );
                    });

                // Active filter summary chips ("Searching for ...")
                let has_any_filter = !modals.search_selected_kinks.is_empty()
                    || !modals.search_genders.is_empty()
                    || !modals.search_orientations.is_empty()
                    || !modals.search_languages.is_empty()
                    || !modals.search_furryprefs.is_empty()
                    || !modals.search_roles.is_empty()
                    || !modals.search_positions.is_empty();
                if has_any_filter {
                    ui.add_space(4.0);
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .corner_radius(5.0)
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                                ui.label(
                                    RichText::new("Searching for:")
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                );
                                let mut rem_kink: Option<usize> = None;
                                for (i, (_, name)) in modals.search_selected_kinks.iter().enumerate() {
                                    if ui
                                        .small_button(
                                            RichText::new(format!("{name} ×"))
                                                .color(palette.accent_hover),
                                        )
                                        .clicked()
                                    {
                                        rem_kink = Some(i);
                                    }
                                }
                                if let Some(i) = rem_kink {
                                    modals.search_selected_kinks.remove(i);
                                }
                                render_removable_chips(ui, &mut modals.search_genders, palette);
                                render_removable_chips(ui, &mut modals.search_orientations, palette);
                                render_removable_chips(ui, &mut modals.search_languages, palette);
                                render_removable_chips(ui, &mut modals.search_furryprefs, palette);
                                render_removable_chips(ui, &mut modals.search_roles, palette);
                                render_removable_chips(ui, &mut modals.search_positions, palette);
                            });
                        });
                }

                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Search Online Characters")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(palette.accent)
                            .min_size(Vec2::new(190.0, 30.0)),
                        )
                        .clicked()
                    {
                        let mut genders: Vec<String> = modals.search_genders.iter().cloned().collect();
                        let mut orientations: Vec<String> = modals.search_orientations.iter().cloned().collect();
                        let mut languages: Vec<String> = modals.search_languages.iter().cloned().collect();
                        let mut furryprefs: Vec<String> = modals.search_furryprefs.iter().cloned().collect();
                        let mut roles: Vec<String> = modals.search_roles.iter().cloned().collect();
                        let mut positions: Vec<String> = modals.search_positions.iter().cloned().collect();
                        genders.sort();
                        orientations.sort();
                        languages.sort();
                        furryprefs.sort();
                        roles.sort();
                        positions.sort();

                        let saved = SavedSearch {
                            kinks: modals.search_selected_kinks.clone(),
                            genders: genders.clone(),
                            orientations: orientations.clone(),
                            languages: languages.clone(),
                            furryprefs: furryprefs.clone(),
                            roles: roles.clone(),
                            positions: positions.clone(),
                        };
                        if !saved.is_empty() {
                            general.search_history.retain(|h| h != &saved);
                            general.search_history.insert(0, saved);
                            general.search_history.truncate(20);
                        }

                        sess.search_in_progress = true;
                        sess.search_error = None;
                        sess.search_results.clear();
                        let req = FksRequest {
                            kinks: modals.search_selected_kinks.iter().map(|(id, _)| *id).collect(),
                            genders,
                            orientations,
                            languages,
                            furryprefs,
                            roles,
                            positions,
                        };
                        sess.send_protocol(ClientCommand::Fks(req));
                        modals.search_results_filter.clear();
                        modals.search_show_results = true;
                    }

                    if ui.button("Reset").clicked() {
                        modals.search_genders.clear();
                        modals.search_orientations.clear();
                        modals.search_languages.clear();
                        modals.search_furryprefs.clear();
                        modals.search_roles.clear();
                        modals.search_positions.clear();
                        modals.search_selected_kinks.clear();
                        modals.search_kink_query.clear();
                        for q in &mut modals.search_filter_queries {
                            q.clear();
                        }
                    }
                });
            } else {
                // ─── RESULTS VIEW (Friends-list style: Looking = big cards, Others = single lines) ───
                if sess.search_in_progress {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Searching F-Chat...");
                    });
                }
                if let Some(err) = &sess.search_error {
                    ui.colored_label(palette.danger, err);
                }

                let fq = modals.search_results_filter.trim().to_lowercase();
                let mut looking_results: Vec<String> = Vec::new();
                let mut other_results: Vec<String> = Vec::new();
                for name in &sess.search_results {
                    let ch = sess.get_character(name);
                    let status = ch.map(|c| c.status).unwrap_or(Status::Online);
                    if !fq.is_empty() {
                        let name_match = name.to_lowercase().contains(&fq);
                        let status_match = ch
                            .map(|c| c.status_text.to_lowercase().contains(&fq))
                            .unwrap_or(false);
                        if !name_match && !status_match {
                            continue;
                        }
                    }
                    if status == Status::Looking {
                        looking_results.push(name.clone());
                    } else if !modals.search_looking_only {
                        other_results.push(name.clone());
                    }
                }
                looking_results.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
                other_results.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} Results — {} Looking • {} Others",
                            looking_results.len() + other_results.len(),
                            looking_results.len(),
                            other_results.len()
                        ))
                        .family(bold_font_family())
                        .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.checkbox(&mut modals.search_looking_only, "Looking only");
                        ui.add(
                            egui::TextEdit::singleline(&mut modals.search_results_filter)
                                .hint_text("Filter results by name or status...")
                                .desired_width(220.0),
                        );
                    });
                });
                ui.add_space(4.0);

                let mut open_pm_for: Option<String> = None;
                let bb_parser =
                    BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());

                ScrollArea::vertical()
                    .id_salt("search_results_scroll")
                    .max_height((body_h - 32.0).max(260.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        if !sess.search_in_progress
                            && looking_results.is_empty()
                            && other_results.is_empty()
                        {
                            ui.add_space(16.0);
                            ui.label(
                                RichText::new("No matching characters found.")
                                    .italics()
                                    .color(palette.text_muted),
                            );
                            return;
                        }

                        // Section 1: LOOKING — Bigger Friends-style cards with 56px avatars & full BBCode status text
                        if !looking_results.is_empty() {
                            ui.label(
                                RichText::new(format!(
                                    "LOOKING FOR RP ({})",
                                    looking_results.len()
                                ))
                                .small()
                                .strong()
                                .color(palette.status_color(Status::Looking)),
                            );
                            ui.add_space(4.0);

                            for name in &looking_results {
                                let ch = sess.get_character(name);
                                let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
                                let status_txt = ch.map(|c| c.status_text.as_str()).unwrap_or("");
                                let is_friend =
                                    ch.map(|c| c.is_friend || c.is_character_friend).unwrap_or(false);
                                let is_bm = ch.map(|c| c.is_bookmarked).unwrap_or(false);
                                let name_col = palette.character_name_color(
                                    gender,
                                    images.effective_name_color_override(name),
                                    general.colorblind_mode,
                                    general.show_horizon_name_colors,
                                );
                                let card_id = ui.make_persistent_id(("search_looking_card", name));
                                let was_hov = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));

                                let frame_resp = egui::Frame::new()
                                    .fill(if was_hov {
                                        palette.sidebar_bg
                                    } else {
                                        palette.panel_bg
                                    })
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        if was_hov {
                                            palette.accent_hover
                                        } else {
                                            palette.border
                                        },
                                    ))
                                    .corner_radius(7.0)
                                    .inner_margin(egui::Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal_top(|ui| {
                                            // Bigger 56x56 profile pic with corner Looking dot
                                            if general.show_avatars {
                                                let av_sz = 56.0_f32;
                                                let (av_rect, _) = ui.allocate_exact_size(
                                                    Vec2::splat(av_sz),
                                                    egui::Sense::hover(),
                                                );
                                                if let Some((tex, sz)) =
                                                    images.get_or_load_avatar(ui.ctx(), name)
                                                {
                                                    let mut av_ui = ui.new_child(
                                                        egui::UiBuilder::new().max_rect(av_rect),
                                                    );
                                                    add_avatar_image(
                                                        &mut av_ui,
                                                        &tex,
                                                        sz,
                                                        av_sz,
                                                        6.0,
                                                        egui::Sense::hover(),
                                                    );
                                                } else {
                                                    ui.painter().rect_filled(
                                                        av_rect,
                                                        6.0,
                                                        palette.body_bg,
                                                    );
                                                }
                                                let dot_center = egui::pos2(
                                                    av_rect.max.x - 3.5,
                                                    av_rect.max.y - 3.5,
                                                );
                                                ui.painter().circle_filled(
                                                    dot_center,
                                                    6.0,
                                                    palette.panel_bg,
                                                );
                                                ui.painter().circle_filled(
                                                    dot_center,
                                                    4.2,
                                                    palette.status_color(Status::Looking),
                                                );
                                                ui.add_space(10.0);
                                            }

                                            ui.vertical(|ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.colored_label(
                                                        palette.status_color(Status::Looking),
                                                        status_glyph(Status::Looking),
                                                    );
                                                    let g_mark = if general.show_gender_markers {
                                                        format!("{} ", gender_marker(gender))
                                                    } else {
                                                        String::new()
                                                    };
                                                    let nr = ui.add(
                                                        egui::Label::new(
                                                            RichText::new(format!("{g_mark}{name}"))
                                                                .family(bold_font_family())
                                                                .size((general.font_size + 1.0).max(14.0))
                                                                .color(name_col),
                                                        )
                                                        .sense(egui::Sense::click()),
                                                    );
                                                    if nr.clicked() {
                                                        actions.push(ModalAction::OpenProfile(
                                                            name.clone(),
                                                        ));
                                                    } else if nr.secondary_clicked() {
                                                        actions.push(ModalAction::OpenUserMenu(
                                                            name.clone(),
                                                        ));
                                                    }
                                                    ui.label(
                                                        RichText::new(gender.as_str())
                                                            .small()
                                                            .color(palette.text_muted),
                                                    );
                                                    if is_friend {
                                                        ui.label(
                                                            RichText::new("★ Friend")
                                                                .small()
                                                                .color(palette.success),
                                                        );
                                                    } else if is_bm {
                                                        ui.label(
                                                            RichText::new("🔖")
                                                                .small()
                                                                .color(palette.bookmark),
                                                        );
                                                    }
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui.small_button("PM").clicked() {
                                                                open_pm_for = Some(name.clone());
                                                            }
                                                        },
                                                    );
                                                });

                                                if !status_txt.is_empty() {
                                                    ui.add_space(3.0);
                                                    let nodes = bb_parser.parse(status_txt);
                                                    let scope = format!("srch:{name}");
                                                    let mut rctx = BBCodeRenderCtx {
                                                        palette,
                                                        colorblind: general.colorblind_mode,
                                                        show_gender_markers: general
                                                            .show_gender_markers,
                                                        animated_eicons: general.animated_eicons,
                                                        base_font_size: (general.font_size * 0.90)
                                                            .max(11.5),
                                                        characters: &sess.characters,
                                                        images,
                                                        revealed_spoilers,
                                                        scope_id: &scope,
                                                        hover_preview_links: true,
                                                        inlines: None,
                                                        underline_users: false,
                                                    };
                                                    if let Some(act) =
                                                        render_bbcode(ui, &nodes, &mut rctx)
                                                    {
                                                        match act {
                                                            BBCodeAction::LeftClickUser(u) => {
                                                                actions.push(
                                                                    ModalAction::OpenProfile(u),
                                                                );
                                                            }
                                                            BBCodeAction::RightClickUser(u) => {
                                                                actions.push(
                                                                    ModalAction::OpenUserMenu(u),
                                                                );
                                                            }
                                                            BBCodeAction::JoinChannel(ch) => {
                                                                actions.push(
                                                                    ModalAction::JoinChannel(ch),
                                                                );
                                                            }
                                                            BBCodeAction::OpenUrl(url) => {
                                                                actions
                                                                    .push(ModalAction::OpenUrl(url));
                                                            }
                                                        }
                                                    }
                                                } else {
                                                    ui.label(
                                                        RichText::new("Looking for RP")
                                                            .small()
                                                            .italics()
                                                            .color(palette.text_muted),
                                                    );
                                                }
                                            });
                                        });
                                    });

                                let card_resp = frame_resp.response.interact(egui::Sense::click());
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(card_id, card_resp.hovered());
                                });
                                if card_resp.hovered() {
                                    mark_hovered_character(ui.ctx(), name);
                                }
                                if card_resp.clicked() && open_pm_for.is_none() {
                                    actions.push(ModalAction::OpenProfile(name.clone()));
                                } else if card_resp.secondary_clicked() {
                                    actions.push(ModalAction::OpenUserMenu(name.clone()));
                                }
                                ui.add_space(4.0);
                            }
                        }

                        // Section 2: OTHER STATUSES — Clean compact single-line rows (like Friends/Members list)
                        if !other_results.is_empty() {
                            if !looking_results.is_empty() {
                                ui.add_space(8.0);
                            }
                            ui.label(
                                RichText::new(format!(
                                    "OTHER STATUSES ({})",
                                    other_results.len()
                                ))
                                .small()
                                .strong()
                                .color(palette.text_muted),
                            );
                            ui.add_space(3.0);

                            for name in &other_results {
                                let ch = sess.get_character(name);
                                let status = ch.map(|c| c.status).unwrap_or(Status::Online);
                                let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
                                let is_friend_or_bm = ch
                                    .map(|c| {
                                        c.is_friend || c.is_character_friend || c.is_bookmarked
                                    })
                                    .unwrap_or(false);
                                let name_col = palette.character_name_color(
                                    gender,
                                    images.effective_name_color_override(name),
                                    general.colorblind_mode,
                                    general.show_horizon_name_colors,
                                );
                                let row_id = ui.make_persistent_id(("search_compact_row", name));
                                let was_hov = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<bool>(row_id).unwrap_or(false));

                                let frame_resp = egui::Frame::new()
                                    .fill(if was_hov {
                                        palette.panel_bg
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .corner_radius(5.0)
                                    .inner_margin(egui::Margin::symmetric(8, 3))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 7.0;
                                            let (dot_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(10.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dot_rect.center(),
                                                3.8,
                                                palette.status_color(status),
                                            );
                                            let g_mark = if general.show_gender_markers {
                                                format!("{} ", gender_marker(gender))
                                            } else {
                                                String::new()
                                            };
                                            let nr = ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("{g_mark}{name}"))
                                                        .family(bold_font_family())
                                                        .color(name_col),
                                                )
                                                .sense(egui::Sense::click()),
                                            );
                                            if nr.clicked() {
                                                actions.push(ModalAction::OpenProfile(name.clone()));
                                            } else if nr.secondary_clicked() {
                                                actions.push(ModalAction::OpenUserMenu(name.clone()));
                                            }
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} • {}",
                                                    status.display_name(),
                                                    gender.as_str()
                                                ))
                                                .small()
                                                .color(palette.text_muted),
                                            );
                                            if is_friend_or_bm {
                                                let (bm_rect, _) = ui.allocate_exact_size(
                                                    Vec2::splat(8.0),
                                                    egui::Sense::hover(),
                                                );
                                                ui.painter().circle_filled(
                                                    bm_rect.center(),
                                                    3.0,
                                                    palette.bookmark,
                                                );
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("PM").clicked() {
                                                        open_pm_for = Some(name.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });

                                let row_resp = frame_resp.response.interact(egui::Sense::click());
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(row_id, row_resp.hovered());
                                });
                                if row_resp.hovered() {
                                    mark_hovered_character(ui.ctx(), name);
                                }
                                if row_resp.clicked() && open_pm_for.is_none() {
                                    actions.push(ModalAction::OpenProfile(name.clone()));
                                } else if row_resp.secondary_clicked() {
                                    actions.push(ModalAction::OpenUserMenu(name.clone()));
                                }
                            }
                        }
                    });

                if let Some(target) = open_pm_for {
                    let k = sess.ensure_private_conversation(&target);
                    sess.select_conversation(&k);
                    modals.active = ActiveModal::None;
                }
            }
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn mapping_list_values(map: &MappingList, list_name: &str) -> Vec<String> {
    let mut items: Vec<String> = map
        .listitems
        .values()
        .filter(|li| li.name == list_name)
        .map(|li| li.value.clone())
        .collect();
    items.sort();
    items.dedup();
    items
}

fn render_removable_chips(
    ui: &mut egui::Ui,
    set: &mut HashSet<String>,
    palette: &ThemePalette,
) {
    let mut vals: Vec<String> = set.iter().cloned().collect();
    vals.sort();
    for v in vals {
        if ui
            .small_button(RichText::new(format!("{v} ×")).color(palette.text_primary))
            .clicked()
        {
            set.remove(&v);
        }
    }
}

fn render_kink_filter_card(
    ui: &mut egui::Ui,
    mappings: Option<&MappingList>,
    query: &mut String,
    selected: &mut Vec<(u64, String)>,
    palette: &ThemePalette,
) {
    egui::Frame::new()
        .fill(palette.panel_bg)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(150.0, 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(format!("Kinks ({}/5)", selected.len()))
                                .family(bold_font_family())
                                .color(if selected.is_empty() {
                                    palette.text_primary
                                } else {
                                    palette.accent_hover
                                }),
                        );
                    },
                );
                ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text("Type to search kinks (max 5)...")
                        .desired_width(ui.available_width()),
                );
            });

            if !selected.is_empty() {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    let mut remove_idx: Option<usize> = None;
                    for (i, (_, name)) in selected.iter().enumerate() {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("{name} ×"))
                                        .small()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            )
                            .clicked()
                        {
                            remove_idx = Some(i);
                        }
                    }
                    if let Some(i) = remove_idx {
                        selected.remove(i);
                    }
                });
            }

            let q = query.trim().to_lowercase();
            if !q.is_empty() {
                ui.add_space(5.0);
                if selected.len() >= 5 {
                    ui.label(
                        RichText::new("Maximum of 5 kinks selected.")
                            .small()
                            .color(palette.text_muted),
                    );
                } else if let Some(map) = mappings {
                    let mut matches: Vec<(u64, &str)> = map
                        .kinks
                        .iter()
                        .filter(|k| {
                            k.name.to_lowercase().contains(&q)
                                && !selected.iter().any(|(sid, _)| *sid == k.id)
                        })
                        .map(|k| (k.id, k.name.as_str()))
                        .collect();
                    matches.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
                    if matches.is_empty() {
                        ui.label(
                            RichText::new("No matching kinks.")
                                .small()
                                .italics()
                                .color(palette.text_muted),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                            for (id, name) in matches.into_iter().take(24) {
                                if ui.small_button(format!("+ {name}")).clicked() {
                                    selected.push((id, name.to_string()));
                                    query.clear();
                                    break;
                                }
                            }
                        });
                    }
                } else {
                    ui.label(
                        RichText::new("Loading kinks...")
                            .small()
                            .color(palette.text_muted),
                    );
                }
            }
        });
}

fn render_filterable_select_card(
    ui: &mut egui::Ui,
    id_salt: &str,
    title: &str,
    options: &[String],
    query: &mut String,
    selected: &mut HashSet<String>,
    palette: &ThemePalette,
) {
    let show_all_id = ui.make_persistent_id((id_salt, "show_all"));
    let mut show_all = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(show_all_id).unwrap_or(false));

    egui::Frame::new()
        .fill(palette.panel_bg)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(150.0, 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let title_text = if selected.is_empty() {
                            title.to_string()
                        } else {
                            format!("{title} ({})", selected.len())
                        };
                        ui.label(
                            RichText::new(title_text)
                                .family(bold_font_family())
                                .color(if selected.is_empty() {
                                    palette.text_primary
                                } else {
                                    palette.accent_hover
                                }),
                        );
                    },
                );
                let input_w = (ui.available_width() - 72.0).max(120.0);
                ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text(format!("Type to search {}...", title.to_lowercase()))
                        .desired_width(input_w),
                );
                if ui
                    .small_button(if show_all { "Hide" } else { "Show all" })
                    .clicked()
                {
                    show_all = !show_all;
                    ui.ctx().data_mut(|d| d.insert_temp(show_all_id, show_all));
                }
            });

            if !selected.is_empty() {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                    let mut sel_sorted: Vec<String> = selected.iter().cloned().collect();
                    sel_sorted.sort();
                    for val in sel_sorted {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("{val} ×"))
                                        .small()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            )
                            .clicked()
                        {
                            selected.remove(&val);
                        }
                    }
                });
            }

            let q = query.trim().to_lowercase();
            if !q.is_empty() || show_all {
                ui.add_space(5.0);
                if options.is_empty() {
                    ui.label(
                        RichText::new("Loading options...")
                            .small()
                            .color(palette.text_muted),
                    );
                } else {
                    let matches: Vec<&String> = options
                        .iter()
                        .filter(|val| {
                            !selected.contains(*val)
                                && (q.is_empty() || val.to_lowercase().contains(&q))
                        })
                        .collect();
                    if matches.is_empty() {
                        ui.label(
                            RichText::new("No matching options.")
                                .small()
                                .italics()
                                .color(palette.text_muted),
                        );
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                            for val in matches {
                                if ui.small_button(format!("+ {val}")).clicked() {
                                    selected.insert(val.clone());
                                    if !q.is_empty() {
                                        query.clear();
                                    }
                                }
                            }
                        });
                    }
                }
            }
        });
}

#[allow(clippy::too_many_arguments)]
fn show_profile_viewer(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    mut session: Option<&mut ChatSession>,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    profiles: &HashMap<String, CharacterProfile>,
    loading_profiles: &HashSet<String>,
    mappings: Option<&MappingList>,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    let target = modals.profile_target.clone();
    let target_low = target.to_lowercase();
    let mut hovered_gallery: Option<(usize, egui::Rect)> = None;

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.92).min(screen.width() - 32.0).max(320.0);
    let modal_h = (screen.height() * 0.92).min(screen.height() - 32.0).max(260.0);
    let modal_rect = egui::Rect::from_center_size(screen.center(), Vec2::new(modal_w, modal_h));

    egui::Area::new(egui::Id::new("horizon_profile_modal_layer"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            // Dimmed fullscreen backdrop (clicking outside the modal closes it)
            let backdrop_resp = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(6, 8, 16, 175),
            );
            let clicked_outside = backdrop_resp.clicked()
                && ctx
                    .input(|i| i.pointer.interact_pos())
                    .map(|p| !modal_rect.contains(p))
                    .unwrap_or(false);
            if clicked_outside && modals.gallery_lightbox_idx.is_none() {
                open = false;
            }

            let mut modal_ui = ui.new_child(egui::UiBuilder::new().max_rect(modal_rect));
            modal_ui.set_clip_rect(modal_rect);

            egui::Frame::new()
                .fill(palette.body_bg)
                .stroke(egui::Stroke::new(1.5_f32, palette.border))
                .corner_radius(8.0)
                .inner_margin(egui::Margin::same(12))
                .show(&mut modal_ui, |ui| {
                    let inner_size = Vec2::new(
                        (modal_rect.width() - 24.0).max(200.0),
                        (modal_rect.height() - 24.0).max(160.0),
                    );
                    ui.set_min_size(inner_size);
                    ui.set_max_size(inner_size);

                    // Top modal title bar (navigation + title + close; character actions live in the left sidebar)
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(modals.profile_history_idx > 0, egui::Button::new("◀"))
                            .on_hover_text("Previous profile")
                            .clicked()
                        {
                            modals.profile_history_idx -= 1;
                            modals.profile_target =
                                modals.profile_history[modals.profile_history_idx].clone();
                            modals.gallery_lightbox_idx = None;
                        }
                        if ui
                            .add_enabled(
                                modals.profile_history_idx + 1 < modals.profile_history.len(),
                                egui::Button::new("▶"),
                            )
                            .on_hover_text("Next profile")
                            .clicked()
                        {
                            modals.profile_history_idx += 1;
                            modals.profile_target =
                                modals.profile_history[modals.profile_history_idx].clone();
                            modals.gallery_lightbox_idx = None;
                        }
                        ui.label(
                            RichText::new(format!("Profile: {target}"))
                                .family(bold_font_family())
                                .size(general.font_size + 2.0)
                                .color(palette.text_primary),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .button(RichText::new("✕").strong())
                                .on_hover_text("Close profile (Esc)")
                                .clicked()
                            {
                                open = false;
                            }
                        });
                    });
                    ui.separator();

                    if loading_profiles.contains(&target_low) {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading profile from F-List...");
                        });
                        return;
                    }

                    let Some(prof) = profiles.get(&target_low) else {
                        ui.label("Profile not loaded yet.");
                        if ui.button("Load Profile").clicked() {
                            actions.push(ModalAction::FetchProfile(target.clone()));
                        }
                        return;
                    };

                    if modals.profile_memo_loaded_for != target_low {
                        modals.profile_memo_loaded_for = target_low.clone();
                        modals.profile_memo_draft = prof.memo.clone().unwrap_or_default();
                    }

                    let total_body_h = ui.available_height().max(160.0);
                    let sidebar_w = 248.0_f32.min((inner_size.x * 0.30).max(200.0));
                    let main_w = (inner_size.x - sidebar_w - 14.0).max(260.0);

                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;

                        // ─── LEFT CHARACTER SIDEBAR (Horizon style) ─────────────────
                        ui.allocate_ui_with_layout(
                            Vec2::new(sidebar_w, total_body_h),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                egui::Frame::new()
                                    .fill(palette.sidebar_bg)
                                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(7.0)
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        let sb_inner_w = (sidebar_w - 20.0).max(160.0);
                                        let sb_inner_h = (total_body_h - 20.0).max(120.0);
                                        ui.set_min_size(Vec2::new(sb_inner_w, sb_inner_h));
                                        ui.set_max_size(Vec2::new(sb_inner_w, sb_inner_h));

                                        ScrollArea::vertical()
                                            .id_salt(("prof_sidebar_scroll", prof.id))
                                            .max_width(sb_inner_w)
                                            .max_height(sb_inner_h)
                                            .auto_shrink([false, false])
                                            .show(ui, |ui| {
                                                let sb_content_w = (sb_inner_w - 12.0).max(140.0);
                                                ui.set_width(sb_content_w);

                                        let online_char = session
                                            .as_deref()
                                            .and_then(|s| s.get_character(&prof.name));
                                        let char_gender = online_char
                                            .map(|c| c.effective_gender())
                                            .unwrap_or(Gender::None);
                                        let char_status = online_char
                                            .map(|c| c.status)
                                            .unwrap_or(Status::Offline);
                                        let name_col = if let Some(cc) =
                                            images.effective_name_color_override(&prof.name)
                                        {
                                            palette.character_name_color(
                                                char_gender,
                                                Some(cc),
                                                general.colorblind_mode,
                                                general.show_horizon_name_colors,
                                            )
                                        } else if char_gender != Gender::None {
                                            palette.gender_color(char_gender, general.colorblind_mode)
                                        } else {
                                            palette.text_primary
                                        };

                                        // Centered 104x104 avatar with corner status dot
                                        ui.vertical_centered(|ui| {
                                            let av_sz = 104.0_f32;
                                            let (av_rect, _) = ui.allocate_exact_size(
                                                Vec2::splat(av_sz),
                                                egui::Sense::empty(),
                                            );
                                            if let Some((tex, sz)) =
                                                images.get_or_load_avatar(ui.ctx(), &prof.name)
                                            {
                                                let mut av_ui = ui.new_child(
                                                    egui::UiBuilder::new().max_rect(av_rect),
                                                );
                                                add_avatar_image(
                                                    &mut av_ui,
                                                    &tex,
                                                    sz,
                                                    av_sz,
                                                    8.0,
                                                    egui::Sense::empty(),
                                                );
                                            } else {
                                                ui.painter().rect_filled(
                                                    av_rect,
                                                    8.0,
                                                    palette.panel_bg,
                                                );
                                            }
                                            if char_status != Status::Offline {
                                                let dot_center = egui::pos2(
                                                    av_rect.max.x - 5.0,
                                                    av_rect.max.y - 5.0,
                                                );
                                                ui.painter().circle_filled(
                                                    dot_center,
                                                    7.5,
                                                    palette.sidebar_bg,
                                                );
                                                ui.painter().circle_filled(
                                                    dot_center,
                                                    5.2,
                                                    palette.status_color(char_status),
                                                );
                                            }
                                            ui.add_space(6.0);
                                            ui.label(
                                                RichText::new(&prof.name)
                                                    .family(bold_font_family())
                                                    .size((general.font_size + 2.5).clamp(15.0, 22.0))
                                                    .color(name_col),
                                            );
                                            if !prof.custom_title.is_empty() {
                                                ui.label(
                                                    RichText::new(&prof.custom_title)
                                                        .small()
                                                        .italics()
                                                        .color(palette.text_muted),
                                                );
                                            }
                                            if char_status != Status::Offline {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        status_glyph(char_status),
                                                        char_status.display_name()
                                                    ))
                                                    .small()
                                                    .color(palette.status_color(char_status)),
                                                );
                                            }
                                        });

                                        ui.add_space(8.0);

                                        // Action buttons below avatar (Horizon sidebar style)
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                            if ui.button("💬 PM").clicked() {
                                                if let Some(sess) = session.as_deref_mut() {
                                                    let k = sess.ensure_private_conversation(&target);
                                                    sess.select_conversation(&k);
                                                    modals.gallery_lightbox_idx = None;
                                                    modals.active = ActiveModal::None;
                                                }
                                            }
                                            if ui
                                                .button("↻ Reload")
                                                .on_hover_text("Reload profile from F-List")
                                                .clicked()
                                            {
                                                actions.push(ModalAction::FetchProfile(target.clone()));
                                            }
                                            if ui
                                                .button("🌐 F-List")
                                                .on_hover_text("Open profile in web browser")
                                                .clicked()
                                            {
                                                actions.push(ModalAction::OpenUrl(profile_url(&target)));
                                            }
                                            if let Some(sess) = session.as_deref() {
                                                let is_bm = sess
                                                    .get_character(&target)
                                                    .map(|c| c.is_bookmarked)
                                                    .unwrap_or(false);
                                                if ui
                                                    .button(if is_bm {
                                                        "★ Unbookmark"
                                                    } else {
                                                        "☆ Bookmark"
                                                    })
                                                    .clicked()
                                                {
                                                    actions.push(ModalAction::ToggleBookmark {
                                                        name: target.clone(),
                                                        add: !is_bm,
                                                    });
                                                }
                                                if !prof.is_self
                                                    && !target
                                                        .eq_ignore_ascii_case(&sess.own_character)
                                                    && prof.id > 0
                                                {
                                                    let is_char_friend = sess
                                                        .get_character(&target)
                                                        .map(|c| c.is_character_friend)
                                                        .unwrap_or(false);
                                                    if is_char_friend {
                                                        if ui
                                                            .button("✕ Remove Friend")
                                                            .on_hover_text(format!(
                                                                "Remove {target} from {}'s friends",
                                                                sess.own_character
                                                            ))
                                                            .clicked()
                                                        {
                                                            modals.profile_friend_status = Some((
                                                                target_low.clone(),
                                                                "Removing friend...".into(),
                                                                false,
                                                            ));
                                                            actions.push(ModalAction::RemoveFriend {
                                                                target_name: target.clone(),
                                                                target_id: prof.id,
                                                            });
                                                        }
                                                    } else if ui
                                                        .button("➕ Add Friend")
                                                        .on_hover_text(format!(
                                                            "Send friend request to {target} from {}",
                                                            sess.own_character
                                                        ))
                                                        .clicked()
                                                    {
                                                        modals.profile_friend_status = Some((
                                                            target_low.clone(),
                                                            "Sending friend request...".into(),
                                                            false,
                                                        ));
                                                        actions.push(
                                                            ModalAction::SendFriendRequest {
                                                                target_name: target.clone(),
                                                                target_id: prof.id,
                                                            },
                                                        );
                                                    }
                                                }
                                            }
                                        });

                                        if let Some((ref st_target, ref st_msg, is_err)) =
                                            modals.profile_friend_status
                                        {
                                            if st_target == &target_low {
                                                ui.add_space(4.0);
                                                ui.colored_label(
                                                    if is_err {
                                                        palette.danger
                                                    } else {
                                                        palette.success
                                                    },
                                                    RichText::new(st_msg).small().strong(),
                                                );
                                            }
                                        }

                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(4.0);

                                        // Quick Info block (Horizon sidebar quickInfoIds + timestamps)
                                        // IDs: 1=Age, 3=Gender, 2=Orientation, 15=Dom/Sub Role, 41=Position,
                                        //      9=Species, 29=Furry Pref, 49=Language, 25=Desired RP Length
                                        const QUICK_INFO_IDS: [u64; 9] =
                                            [1, 3, 2, 15, 41, 9, 29, 49, 25];
                                        for id in QUICK_INFO_IDS {
                                            if let Some(raw_val) = prof.infotags.get(&id.to_string()) {
                                                let label = mappings
                                                    .and_then(|m| m.infotags.get(&id))
                                                    .map(|it| it.name.as_str())
                                                    .unwrap_or(match id {
                                                        1 => "Age",
                                                        3 => "Gender",
                                                        2 => "Orientation",
                                                        15 => "Dom/Sub Role",
                                                        41 => "Position",
                                                        9 => "Species",
                                                        29 => "Furry Preference",
                                                        49 => "Language",
                                                        _ => "Info",
                                                    });
                                                let val = resolve_infotag_value(Some(id), raw_val, mappings);
                                                if !val.trim().is_empty() {
                                                    render_sidebar_quick_info(
                                                        ui, label, &val, palette,
                                                    );
                                                }
                                            }
                                        }
                                        if prof.created_at > 0 {
                                            render_sidebar_quick_info(
                                                ui,
                                                "Created",
                                                &format_unix_date(prof.created_at),
                                                palette,
                                            );
                                        }
                                        if prof.updated_at > 0 {
                                            render_sidebar_quick_info(
                                                ui,
                                                "Last Updated",
                                                &format_unix_date(prof.updated_at),
                                                palette,
                                            );
                                        }
                                        if let Some(last_on) = prof.last_online_at {
                                            render_sidebar_quick_info(
                                                ui,
                                                "Last Online",
                                                &format_unix_date(last_on),
                                                palette,
                                            );
                                        }
                                        render_sidebar_quick_info(
                                            ui,
                                            "Views",
                                            &prof.views.to_string(),
                                            palette,
                                        );
                                        if let Some(tz) = prof.timezone {
                                            let tz_str = if tz > 0 {
                                                format!("UTC+{tz}")
                                            } else if tz < 0 {
                                                format!("UTC{tz}")
                                            } else {
                                                "UTC".to_string()
                                            };
                                            render_sidebar_quick_info(
                                                ui, "Timezone", &tz_str, palette,
                                            );
                                        }

                                        // Inline Memo editor
                                        ui.add_space(6.0);
                                        ui.separator();
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new("Memo")
                                                .small()
                                                .family(bold_font_family())
                                                .color(palette.text_muted),
                                        );
                                        ui.add(
                                            egui::TextEdit::multiline(&mut modals.profile_memo_draft)
                                                .desired_rows(2)
                                                .desired_width(f32::INFINITY)
                                                .hint_text("Personal note about this character..."),
                                        );
                                        if ui.small_button("Save Memo").clicked() {
                                            actions.push(ModalAction::SaveMemo {
                                                target_name: target.clone(),
                                                target_id: prof.id,
                                                note: modals.profile_memo_draft.clone(),
                                            });
                                        }

                                        // Character List (Alts)
                                        if !prof.character_list.is_empty() {
                                            ui.add_space(8.0);
                                            ui.separator();
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(format!(
                                                    "CHARACTERS ({})",
                                                    prof.character_list.len()
                                                ))
                                                .small()
                                                .family(bold_font_family())
                                                .color(palette.text_muted),
                                            );
                                            ui.add_space(4.0);
                                            for alt in &prof.character_list {
                                                let alt_col = if let Some(cc) =
                                                    images.effective_name_color_override(alt)
                                                {
                                                    palette.character_name_color(
                                                        Gender::None,
                                                        Some(cc),
                                                        general.colorblind_mode,
                                                        general.show_horizon_name_colors,
                                                    )
                                                } else {
                                                    session
                                                        .as_deref()
                                                        .and_then(|s| s.get_character(alt))
                                                        .map(|c| {
                                                            palette.gender_color(
                                                                c.effective_gender(),
                                                                general.colorblind_mode,
                                                            )
                                                        })
                                                        .unwrap_or(palette.text_primary)
                                                };
                                                let row_resp = ui
                                                    .horizontal(|ui| {
                                                        if let Some((tex, sz)) = images
                                                            .get_or_load_avatar(ui.ctx(), alt)
                                                        {
                                                            add_avatar_image(
                                                                ui,
                                                                &tex,
                                                                sz,
                                                                22.0,
                                                                3.0,
                                                                egui::Sense::empty(),
                                                            );
                                                        }
                                                        ui.add(
                                                            egui::Label::new(
                                                                RichText::new(alt)
                                                                    .small()
                                                                    .color(alt_col),
                                                            )
                                                            .truncate()
                                                            .sense(egui::Sense::click()),
                                                        )
                                                    })
                                                    .inner;
                                                if row_resp.clicked() {
                                                    actions
                                                        .push(ModalAction::OpenProfile(alt.clone()));
                                                } else if row_resp.secondary_clicked() {
                                                    actions.push(ModalAction::OpenUserMenu(
                                                        alt.clone(),
                                                    ));
                                                }
                                            }
                                        }
                                    });
                                });
                            },
                        );

                        // ─── RIGHT MAIN CONTENT AREA (Tabs: Overview / Info / Images) ───
                        ui.vertical(|ui| {
                            ui.set_width(main_w);
                            ui.horizontal(|ui| {
                                ui.selectable_value(&mut modals.profile_tab, 0, "Overview");
                                ui.selectable_value(
                                    &mut modals.profile_tab,
                                    1,
                                    format!("Info ({})", prof.infotags.len()),
                                );
                                ui.selectable_value(
                                    &mut modals.profile_tab,
                                    2,
                                    format!("Images ({})", prof.images.len()),
                                );
                            });
                            ui.separator();

                            let body_h = (total_body_h - 36.0).max(80.0);
                            ScrollArea::vertical()
                                .id_salt(("prof_body_scroll", prof.id, modals.profile_tab))
                                .max_width(main_w)
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| match modals.profile_tab {
                0 => {
                    let parser = BBCodeParser::standard();
                    let nodes = parser.parse(&prof.description);
                    let empty_chars = HashMap::new();
                    let chars_ref = session.as_deref().map(|s| &s.characters).unwrap_or(&empty_chars);
                    let mut rctx = BBCodeRenderCtx {
                        palette,
                        colorblind: general.colorblind_mode,
                        show_gender_markers: general.show_gender_markers,
                        animated_eicons: general.animated_eicons,
                        base_font_size: general.font_size,
                        characters: chars_ref,
                        images,
                        revealed_spoilers,
                        scope_id: &format!("prof:{}", prof.id),
                        hover_preview_links: true,
                        inlines: Some(&prof.inlines),
                        underline_users: true,
                    };
                    if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                        match act {
                            BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
                            BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
                            BBCodeAction::JoinChannel(ch) => actions.push(ModalAction::JoinChannel(ch)),
                            BBCodeAction::OpenUrl(url) => actions.push(ModalAction::OpenUrl(url)),
                        }
                    }

                    // Kinks directly below the profile description in 4 discrete columns
                    if !prof.kinks.is_empty() || !prof.custom_kinks.is_empty() {
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            ui.heading(format!(
                                "Kinks ({})",
                                prof.kinks.len() + prof.custom_kinks.len()
                            ));
                            ui.add_space(8.0);
                            let toggle_label = if modals.expand_all_kinks {
                                "▲ Collapse All Kinks"
                            } else {
                                "▼ Expand All Kinks"
                            };
                            if ui.button(toggle_label).clicked() {
                                modals.expand_all_kinks = !modals.expand_all_kinks;
                                modals.expanded_kinks.clear();
                            }
                        });
                        ui.add_space(6.0);

                        let kink_cols = [
                            ("fave", "★ Favorites", Color32::from_rgb(0x66, 0xcc, 0xff)),
                            ("yes", "✓ Yes", palette.success),
                            ("maybe", "? Maybe", palette.warning),
                            ("no", "✗ No", palette.danger),
                        ];

                        ui.columns(4, |cols| {
                            for (col_idx, (choice, title, color)) in kink_cols.iter().enumerate() {
                                let ui = &mut cols[col_idx];
                                let mut customs: Vec<(String, &str, &str)> = prof
                                    .custom_kinks
                                    .iter()
                                    .filter(|k| k.choice == *choice)
                                    .map(|k| {
                                        (
                                            format!("{}:c:{}", prof.id, k.id),
                                            k.name.as_str(),
                                            k.description.as_str(),
                                        )
                                    })
                                    .collect();
                                customs.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));

                                let mut stocks: Vec<(String, String, String)> = prof
                                    .kinks
                                    .iter()
                                    .filter(|(_, v)| v.as_str() == *choice)
                                    .map(|(kid, _)| {
                                        let key = format!("{}:s:{kid}", prof.id);
                                        if let Some(mk) = kid
                                            .parse::<u64>()
                                            .ok()
                                            .and_then(|id| mappings.and_then(|m| m.kinks.iter().find(|k| k.id == id)))
                                        {
                                            (key, mk.name.clone(), mk.description.clone())
                                        } else {
                                            (key, format!("Kink #{kid}"), String::new())
                                        }
                                    })
                                    .collect();
                                stocks.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));

                                let count = customs.len() + stocks.len();
                                egui::Frame::new()
                                    .fill(palette.sidebar_bg)
                                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(
                                            RichText::new(format!("{title} ({count})"))
                                                .strong()
                                                .color(*color),
                                        );
                                        ui.separator();

                                        for (key, name, desc) in customs {
                                            render_kink_card(
                                                ui,
                                                &key,
                                                name,
                                                desc,
                                                true,
                                                modals.expand_all_kinks,
                                                &mut modals.expanded_kinks,
                                                palette,
                                            );
                                        }

                                        for (key, name, desc) in stocks {
                                            render_kink_card(
                                                ui,
                                                &key,
                                                &name,
                                                &desc,
                                                false,
                                                modals.expand_all_kinks,
                                                &mut modals.expanded_kinks,
                                                palette,
                                            );
                                        }

                                        if count == 0 {
                                            ui.label(
                                                RichText::new("(none)")
                                                    .small()
                                                    .color(palette.text_muted),
                                            );
                                        }
                                    });
                            }
                        });
                    }
                }
                1 => {
                    // Categorized multi-column Info layout (matching Horizon's infotags.vue)
                    let mut grouped: std::collections::BTreeMap<u64, (String, Vec<(String, String)>)> =
                        std::collections::BTreeMap::new();
                    for (k, v) in &prof.infotags {
                        let tag_id = k.parse::<u64>().ok();
                        let meta = tag_id.and_then(|id| mappings.and_then(|m| m.infotags.get(&id)));
                        let group_id = meta.map(|it| it.group_id).unwrap_or(u64::MAX);
                        let group_name = mappings
                            .and_then(|m| m.infotag_groups.get(&group_id))
                            .cloned()
                            .unwrap_or_else(|| "Other Details".to_string());
                        let label = meta
                            .map(|it| it.name.clone())
                            .unwrap_or_else(|| format!("Tag #{k}"));
                        let val = resolve_infotag_value(tag_id, v, mappings);
                        if val.trim().is_empty() {
                            continue;
                        }
                        grouped
                            .entry(group_id)
                            .or_insert_with(|| (group_name, Vec::new()))
                            .1
                            .push((label, val));
                    }

                    if grouped.is_empty() {
                        ui.label(
                            RichText::new("No profile info fields set.")
                                .italics()
                                .color(palette.text_muted),
                        );
                    } else {
                        let mut groups: Vec<(String, Vec<(String, String)>)> = grouped
                            .into_values()
                            .map(|(gname, mut items)| {
                                items.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
                                (gname, items)
                            })
                            .collect();
                        let cols_count = if main_w >= 860.0 {
                            groups.len().clamp(1, 4)
                        } else if main_w >= 540.0 {
                            groups.len().clamp(1, 2)
                        } else {
                            1
                        };

                        // Distribute groups across discrete columns cleanly
                        let mut col_buckets: Vec<Vec<(String, Vec<(String, String)>)>> =
                            vec![Vec::new(); cols_count];
                        for (idx, g) in groups.drain(..).enumerate() {
                            col_buckets[idx % cols_count].push(g);
                        }

                        ui.columns(cols_count, |cols| {
                            for (c_idx, bucket) in col_buckets.into_iter().enumerate() {
                                let ui = &mut cols[c_idx];
                                for (group_name, items) in bucket {
                                    egui::Frame::new()
                                        .fill(palette.panel_bg)
                                        .stroke(egui::Stroke::new(1.0_f32, palette.border))
                                        .corner_radius(6.0)
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new(&group_name)
                                                    .family(bold_font_family())
                                                    .size((general.font_size + 0.5).max(13.5))
                                                    .color(palette.accent_hover),
                                            );
                                            ui.separator();
                                            ui.add_space(2.0);
                                            for (label, val) in items {
                                                ui.label(
                                                    RichText::new(&label)
                                                        .small()
                                                        .family(bold_font_family())
                                                        .color(palette.text_muted),
                                                );
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(&val)
                                                            .color(palette.text_primary),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.add_space(5.0);
                                            }
                                        });
                                    ui.add_space(8.0);
                                }
                            }
                        });
                    }
                }
                2 => {
                    hovered_gallery = render_profile_gallery(
                        ui,
                        main_w,
                        &prof.images,
                        general,
                        palette,
                        images,
                        modals,
                        actions,
                    );
                }
                _ => {}
            });
                        });
                    });
                });
        });

    if let Some(prof) = profiles.get(&target_low) {
        if modals.profile_tab == 2 && !prof.images.is_empty() {
            if let Some((idx, card_rect)) = hovered_gallery {
                if modals.gallery_lightbox_idx.is_none() {
                    if let Some(img) = prof.images.get(idx) {
                        render_gallery_hover_preview(ctx, img, card_rect, palette, images);
                    }
                }
            }
            if let Some(idx) = modals.gallery_lightbox_idx {
                if idx < prof.images.len() {
                    render_gallery_lightbox(ctx, &prof.images, idx, palette, images, modals, actions);
                } else {
                    modals.gallery_lightbox_idx = None;
                }
            }
        }
    }

    if !open {
        modals.gallery_lightbox_idx = None;
        modals.active = ActiveModal::None;
    }
}

fn resolve_infotag_value(
    tag_id: Option<u64>,
    raw: &str,
    mappings: Option<&MappingList>,
) -> String {
    let is_list = tag_id
        .and_then(|id| mappings.and_then(|m| m.infotags.get(&id)))
        .map(|it| it.kind == "list")
        .unwrap_or(false);
    if is_list {
        if let Some(val) = raw
            .parse::<u64>()
            .ok()
            .and_then(|id| mappings.and_then(|m| m.listitems.get(&id)))
            .map(|li| li.value.clone())
        {
            return val;
        }
    }
    raw.to_string()
}

fn format_unix_date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|dt| dt.with_timezone(&Local).format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| ts.to_string())
}

fn render_sidebar_quick_info(
    ui: &mut egui::Ui,
    label: &str,
    value: &str,
    palette: &ThemePalette,
) {
    ui.label(
        RichText::new(label)
            .small()
            .family(bold_font_family())
            .color(palette.text_muted),
    );
    ui.add(egui::Label::new(RichText::new(value).small().color(palette.text_primary)).wrap());
    ui.add_space(4.0);
}

#[allow(clippy::too_many_arguments)]
fn render_profile_gallery(
    ui: &mut egui::Ui,
    max_content_w: f32,
    prof_images: &[CharacterImage],
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    modals: &mut ModalStates,
    actions: &mut Vec<ModalAction>,
) -> Option<(usize, egui::Rect)> {
    // Strictly reserve space for the vertical scrollbar based on the fixed modal interior width
    let scroll_reserve = ui.spacing().scroll.bar_width
        + ui.spacing().scroll.bar_inner_margin
        + ui.spacing().scroll.bar_outer_margin
        + 10.0;
    let usable_w = (max_content_w - scroll_reserve).max(180.0).floor();

    // Mode switcher & density bar
    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(egui::Stroke::new(1.0_f32, palette.border))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let bar_inner_w = (usable_w - 18.0).max(160.0);
            ui.set_width(bar_inner_w);
            ui.set_max_width(bar_inner_w);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("View:").small().strong().color(palette.text_muted));
                for mode in [GalleryMode::HoverGrid, GalleryMode::Thumbnails, GalleryMode::FullView]
                {
                    ui.selectable_value(&mut general.gallery_mode, mode, mode.label());
                }

                if general.gallery_mode != GalleryMode::FullView {
                    ui.separator();
                    ui.label(RichText::new("Size:").small().color(palette.text_muted));
                    ui.add(
                        egui::Slider::new(&mut general.gallery_thumb_size, 110.0..=260.0)
                            .show_value(false),
                    );
                }

                ui.separator();
                let hint = match general.gallery_mode {
                    GalleryMode::HoverGrid | GalleryMode::Thumbnails => {
                        "Hover for full-res • Click for lightbox"
                    }
                    GalleryMode::FullView => "Click any image for lightbox",
                };
                ui.label(RichText::new(hint).small().color(palette.text_muted));
            });
        });

    ui.add_space(8.0);

    if prof_images.is_empty() {
        ui.label(
            RichText::new("This character has no gallery images.")
                .italics()
                .color(palette.text_muted),
        );
        return None;
    }

    let mut hovered: Option<(usize, egui::Rect)> = None;

    match general.gallery_mode {
        GalleryMode::HoverGrid | GalleryMode::Thumbnails => {
            let show_captions = general.gallery_mode == GalleryMode::Thumbnails;
            let target_w = general.gallery_thumb_size.clamp(110.0, 260.0);
            let spacing = 8.0_f32;

            // Snap column count & card size strictly inside usable_w so no card can ever clip
            let cols = (((usable_w + spacing) / (target_w + spacing)).floor() as usize).max(1);
            let card_outer_w = ((usable_w - spacing * (cols.saturating_sub(1) as f32))
                / cols as f32)
                .floor()
                .max(72.0);
            let pad = 6.0_f32;
            let img_box_w = (card_outer_w - pad * 2.0).max(48.0);
            let img_box_h = if show_captions {
                (img_box_w * 0.88).round().max(48.0)
            } else {
                img_box_w
            };
            let caption_h = if show_captions { 22.0_f32 } else { 0.0 };
            let card_outer_h = pad * 2.0 + img_box_h + caption_h;

            for (row_idx, row) in prof_images.chunks(cols).enumerate() {
                // Allocate the exact row strip so egui layout never drifts horizontally
                let (row_rect, _) =
                    ui.allocate_exact_size(Vec2::new(usable_w, card_outer_h), egui::Sense::hover());

                for (col_idx, img) in row.iter().enumerate() {
                    let global_idx = row_idx * cols + col_idx;
                    let thumb_url = gallery_thumb_url(img.id, &img.extension);
                    let thumb_status = images.get_or_load_media(ui.ctx(), &thumb_url);

                    let x0 = row_rect.min.x + (col_idx as f32) * (card_outer_w + spacing);
                    let card_rect = egui::Rect::from_min_size(
                        egui::pos2(x0, row_rect.min.y),
                        Vec2::new(card_outer_w, card_outer_h),
                    );
                    let resp = ui.interact(
                        card_rect,
                        ui.id().with(("gal_card", img.id, global_idx)),
                        egui::Sense::click(),
                    );
                    let is_hov = resp.hovered();

                    // Paint card background & inside stroke strictly within card_rect
                    ui.painter()
                        .rect_filled(card_rect, 6.0, palette.sidebar_bg);
                    ui.painter().rect_stroke(
                        card_rect,
                        6.0,
                        egui::Stroke::new(
                            if is_hov { 1.5_f32 } else { 1.0_f32 },
                            if is_hov {
                                palette.accent_hover
                            } else {
                                palette.border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );

                    // Paint aspect-ratio-preserving thumbnail centered in the image slot
                    let slot_rect = egui::Rect::from_min_size(
                        egui::pos2(card_rect.min.x + pad, card_rect.min.y + pad),
                        Vec2::new(img_box_w, img_box_h),
                    );
                    match thumb_status {
                        MediaStatus::Ready { texture, size, .. } => {
                            let disp = fit_media_size(size, img_box_w, img_box_h);
                            let img_rect =
                                egui::Rect::from_center_size(slot_rect.center(), disp);
                            egui::Image::new((texture.id(), disp))
                                .corner_radius(4.0)
                                .paint_at(ui, img_rect);
                        }
                        MediaStatus::Loading => {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(slot_rect));
                            child.centered_and_justified(|ui| {
                                ui.spinner();
                            });
                        }
                        MediaStatus::NotMedia => {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(slot_rect));
                            child.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new("Failed")
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                        }
                    }

                    // Optional bottom caption clipped strictly inside the card
                    if show_captions {
                        let cap_rect = egui::Rect::from_min_size(
                            egui::pos2(card_rect.min.x + pad, slot_rect.max.y + 4.0),
                            Vec2::new(img_box_w, (caption_h - 4.0).max(14.0)),
                        );
                        let caption = if !img.description.trim().is_empty() {
                            img.description.trim().to_string()
                        } else if img.width > 0 && img.height > 0 {
                            format!("{} × {}", img.width, img.height)
                        } else {
                            format!("#{}", img.id)
                        };
                        let mut cap_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(cap_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        cap_ui.set_clip_rect(ui.clip_rect().intersect(cap_rect));
                        cap_ui.add(
                            egui::Label::new(
                                RichText::new(caption)
                                    .small()
                                    .color(palette.text_muted),
                            )
                            .truncate(),
                        );
                    }

                    if is_hov {
                        hovered = Some((global_idx, card_rect));
                    }
                    if resp.clicked() {
                        modals.gallery_lightbox_idx = Some(global_idx);
                        modals.gallery_lightbox_zoom = None;
                    }
                }
                ui.add_space(spacing);
            }
        }
        GalleryMode::FullView => {
            let card_inner_w = (usable_w - 22.0).max(160.0);
            let max_w = card_inner_w.min(960.0);
            let max_h = 680.0_f32;

            for (idx, img) in prof_images.iter().enumerate() {
                let full_url = gallery_image_url(img.id, &img.extension);
                let thumb_url = gallery_thumb_url(img.id, &img.extension);
                let full_status = images.get_or_load_media(ui.ctx(), &full_url);

                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.set_max_width(card_inner_w);
                        ui.vertical_centered(|ui| match full_status {
                            MediaStatus::Ready { texture, size, .. } => {
                                let disp = fit_media_size(size, max_w, max_h);
                                let resp = ui
                                    .add(
                                        egui::Image::new((texture.id(), disp))
                                            .corner_radius(4.0)
                                            .sense(egui::Sense::click()),
                                    )
                                    .on_hover_text("Click to open in lightbox");
                                if resp.clicked() {
                                    modals.gallery_lightbox_idx = Some(idx);
                                    modals.gallery_lightbox_zoom = None;
                                }
                            }
                            MediaStatus::Loading => {
                                if let MediaStatus::Ready { texture, size, .. } =
                                    images.get_or_load_media(ui.ctx(), &thumb_url)
                                {
                                    let disp = fit_media_size(size, max_w.min(260.0), 220.0);
                                    ui.add(egui::Image::new((texture.id(), disp)).corner_radius(4.0));
                                }
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Loading full resolution...")
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                });
                            }
                            MediaStatus::NotMedia => {
                                ui.label(
                                    RichText::new("Could not load full image.")
                                        .small()
                                        .color(palette.danger),
                                );
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if !img.description.trim().is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(img.description.trim())
                                            .color(palette.text_primary),
                                    )
                                    .wrap(),
                                );
                            } else if img.width > 0 && img.height > 0 {
                                ui.label(
                                    RichText::new(format!("{} × {}", img.width, img.height))
                                        .small()
                                        .color(palette.text_muted),
                                );
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("🌐 Browser").clicked() {
                                    actions.push(ModalAction::OpenUrl(full_url.clone()));
                                }
                                if ui.small_button("🔍 Lightbox").clicked() {
                                    modals.gallery_lightbox_idx = Some(idx);
                                    modals.gallery_lightbox_zoom = None;
                                }
                            });
                        });
                    });
                ui.add_space(10.0);
            }
        }
    }

    hovered
}

fn render_gallery_hover_preview(
    ctx: &egui::Context,
    img: &CharacterImage,
    card_rect: egui::Rect,
    palette: &ThemePalette,
    images: &mut ImageCache,
) {
    let full_url = gallery_image_url(img.id, &img.extension);
    let thumb_url = gallery_thumb_url(img.id, &img.extension);
    let full_status = images.get_or_load_media(ctx, &full_url);

    let screen = ctx.screen_rect();
    let pad = 16.0_f32;
    let footer_h = if img.description.trim().is_empty() { 26.0 } else { 54.0 };
    let max_preview_h = (screen.height() - pad * 2.0 - footer_h - 16.0).max(240.0);

    // Choose whichever side of the hovered card has more room, while allowing large previews
    let space_right = (screen.max.x - card_rect.max.x - pad * 2.0).max(0.0);
    let space_left = (card_rect.min.x - screen.min.x - pad * 2.0).max(0.0);
    let side_max_w = space_right.max(space_left);
    let use_side = side_max_w >= 340.0;
    let max_preview_w = if use_side {
        (side_max_w - 16.0).min(screen.width() * 0.68)
    } else {
        (screen.width() * 0.65).max(320.0)
    };

    // Determine target image size so we can anchor the floating panel smoothly without clipping
    let (nat_size, tex_and_loading): ([u32; 2], Option<(egui::TextureHandle, bool)>) =
        match full_status {
            MediaStatus::Ready { texture, size, .. } => (size, Some((texture, false))),
            MediaStatus::Loading => {
                let fallback_dims = if img.width > 0 && img.height > 0 {
                    [img.width, img.height]
                } else {
                    [420, 420]
                };
                match images.get_or_load_media(ctx, &thumb_url) {
                    MediaStatus::Ready { texture, size, .. } => {
                        let dims = if img.width > 0 && img.height > 0 {
                            [img.width, img.height]
                        } else {
                            size
                        };
                        (dims, Some((texture, true)))
                    }
                    _ => (fallback_dims, None),
                }
            }
            MediaStatus::NotMedia => ([240, 120], None),
        };

    let disp_size = fit_media_size(nat_size, max_preview_w, max_preview_h);
    let box_w = disp_size.x + 16.0;
    let box_h = disp_size.y + footer_h + 16.0;

    let pos_x = if use_side {
        if space_right >= space_left {
            (card_rect.max.x + 12.0).min(screen.max.x - box_w - pad)
        } else {
            (card_rect.min.x - 12.0 - box_w).max(screen.min.x + pad)
        }
    } else if card_rect.center().x > screen.center().x {
        screen.min.x + pad
    } else {
        (screen.max.x - box_w - pad).max(screen.min.x + pad)
    };
    let pos_y = (card_rect.center().y - box_h * 0.5)
        .clamp(screen.min.y + pad, (screen.max.y - box_h - pad).max(screen.min.y + pad));

    egui::Area::new(egui::Id::new("horizon_gallery_hover_preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(palette.panel_bg)
                .stroke(egui::Stroke::new(1.5_f32, palette.accent_hover))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_max_width(disp_size.x.max(220.0));
                    if let Some((tex, is_loading_full)) = tex_and_loading {
                        ui.add(egui::Image::new((tex.id(), disp_size)).corner_radius(4.0));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if is_loading_full {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Loading full resolution...")
                                        .small()
                                        .color(palette.text_muted),
                                );
                            } else {
                                let w = if img.width > 0 { img.width } else { nat_size[0] };
                                let h = if img.height > 0 { img.height } else { nat_size[1] };
                                ui.label(
                                    RichText::new(format!("{w} × {h}"))
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                );
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading full resolution...");
                        });
                    }

                    if !img.description.trim().is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(img.description.trim())
                                    .small()
                                    .color(palette.text_primary),
                            )
                            .wrap(),
                        );
                    }
                });
        });
}

#[allow(clippy::too_many_arguments)]
fn render_gallery_lightbox(
    ctx: &egui::Context,
    prof_images: &[CharacterImage],
    idx: usize,
    palette: &ThemePalette,
    images: &mut ImageCache,
    modals: &mut ModalStates,
    actions: &mut Vec<ModalAction>,
) {
    let total = prof_images.len();
    if total == 0 {
        modals.gallery_lightbox_idx = None;
        return;
    }

    // Keyboard navigation while lightbox is open
    if total > 1 {
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            modals.gallery_lightbox_idx = Some(if idx == 0 { total - 1 } else { idx - 1 });
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            modals.gallery_lightbox_idx = Some((idx + 1) % total);
            return;
        }
    }

    let img = &prof_images[idx];
    let full_url = gallery_image_url(img.id, &img.extension);
    let thumb_url = gallery_thumb_url(img.id, &img.extension);
    let full_status = images.get_or_load_media(ctx, &full_url);

    let screen = ctx.screen_rect();
    let mut close_lightbox = false;
    let mut next_idx: Option<usize> = None;

    egui::Area::new(egui::Id::new("horizon_gallery_lightbox"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            // Dimmed fullscreen backdrop
            let backdrop_resp = ui.allocate_rect(screen, egui::Sense::click());
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(8, 10, 18, 228),
            );
            if backdrop_resp.clicked() {
                close_lightbox = true;
            }

            let margin = 24.0_f32;
            let content_rect = screen.shrink(margin);
            let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));

            content_ui.vertical(|ui| {
                // Top controls bar
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if total > 1 {
                                if ui.button("◀ Prev").clicked() {
                                    next_idx = Some(if idx == 0 { total - 1 } else { idx - 1 });
                                }
                                ui.label(
                                    RichText::new(format!("{} / {}", idx + 1, total))
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                if ui.button("Next ▶").clicked() {
                                    next_idx = Some((idx + 1) % total);
                                }
                                ui.separator();
                            }

                            if img.width > 0 && img.height > 0 {
                                ui.label(
                                    RichText::new(format!("{} × {}", img.width, img.height))
                                        .small()
                                        .color(palette.text_muted),
                                );
                                ui.separator();
                            }

                            ui.selectable_value(&mut modals.gallery_lightbox_zoom, None, "Fit");
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(1.0),
                                "100%",
                            );
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(1.5),
                                "150%",
                            );
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(2.0),
                                "200%",
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("✕ Close").clicked() {
                                        close_lightbox = true;
                                    }
                                    if ui.button("🌐 Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(full_url.clone()));
                                    }
                                    if ui.button("📋 Copy URL").clicked() {
                                        ui.ctx().copy_text(full_url.clone());
                                    }
                                },
                            );
                        });
                    });

                ui.add_space(8.0);

                // Main full-resolution stage
                let caption_h = if img.description.trim().is_empty() {
                    0.0
                } else {
                    58.0
                };
                let stage_h = (ui.available_height() - caption_h - 8.0).max(200.0);
                let stage_w = ui.available_width().max(240.0);

                ScrollArea::both()
                    .id_salt(("lightbox_scroll", img.id))
                    .max_height(stage_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| match full_status {
                            MediaStatus::Ready { texture, size, .. } => {
                                let disp = match modals.gallery_lightbox_zoom {
                                    None => fit_media_size(size, stage_w - 16.0, stage_h - 16.0),
                                    Some(z) => {
                                        Vec2::new((size[0] as f32) * z, (size[1] as f32) * z)
                                    }
                                };
                                ui.add(egui::Image::new((texture.id(), disp)).corner_radius(4.0));
                            }
                            MediaStatus::Loading => {
                                if let MediaStatus::Ready { texture, size, .. } =
                                    images.get_or_load_media(ui.ctx(), &thumb_url)
                                {
                                    let disp = fit_media_size(size, 300.0, 300.0);
                                    ui.add(
                                        egui::Image::new((texture.id(), disp)).corner_radius(4.0),
                                    );
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Loading full-resolution image...");
                                });
                            }
                            MediaStatus::NotMedia => {
                                ui.colored_label(
                                    palette.danger,
                                    "Could not load full-resolution image.",
                                );
                            }
                        });
                    });

                if !img.description.trim().is_empty() {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(palette.panel_bg)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical().max_height(44.0).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(img.description.trim())
                                            .color(palette.text_primary),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
            });
        });

    if let Some(ni) = next_idx {
        modals.gallery_lightbox_idx = Some(ni);
    }
    if close_lightbox {
        modals.gallery_lightbox_idx = None;
    }
}

fn show_log_viewer(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    log_store: &LogStore,
    general: &GeneralSettings,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "log_viewer",
        "Log Viewer (Horizon-Compatible Binary Logs)",
        [860.0, 620.0],
        palette,
        &mut open,
        |ui| {
            let chars = log_store.list_characters();
            if modals.log_char.is_empty() && !chars.is_empty() {
                modals.log_char = chars[0].clone();
            }

            ui.horizontal(|ui| {
                ui.label("Character:");
                egui::ComboBox::from_id_salt("log_char_cb")
                    .selected_text(if modals.log_char.is_empty() { "(none)" } else { &modals.log_char })
                    .show_ui(ui, |ui| {
                        for c in &chars {
                            if ui.selectable_value(&mut modals.log_char, c.clone(), c).clicked() {
                                modals.log_conv_key.clear();
                                modals.log_day = None;
                                modals.log_loaded_key.clear();
                            }
                        }
                    });

                let convs = if !modals.log_char.is_empty() {
                    log_store.list_conversations(&modals.log_char)
                } else {
                    Vec::new()
                };
                if modals.log_conv_key.is_empty() && !convs.is_empty() {
                    modals.log_conv_key = convs[0].key.clone();
                }

                ui.label("Conversation:");
                let selected_conv_name = convs
                    .iter()
                    .find(|c| c.key == modals.log_conv_key)
                    .map(|c| c.name.as_str())
                    .unwrap_or("(none)");
                egui::ComboBox::from_id_salt("log_conv_cb")
                    .selected_text(selected_conv_name)
                    .show_ui(ui, |ui| {
                        for c in &convs {
                            if ui
                                .selectable_value(&mut modals.log_conv_key, c.key.clone(), &c.name)
                                .clicked()
                            {
                                modals.log_day = None;
                                modals.log_loaded_key.clear();
                            }
                        }
                    });

                let reload_sig = format!("{}:{}:{:?}", modals.log_char, modals.log_conv_key, modals.log_day);
                if reload_sig != modals.log_loaded_key && !modals.log_char.is_empty() && !modals.log_conv_key.is_empty() {
                    modals.log_loaded_key = reload_sig;
                    modals.log_days = log_store
                        .read_index(&modals.log_char, &modals.log_conv_key)
                        .map(|(_, e)| e.into_iter().map(|d| d.day_number).collect())
                        .unwrap_or_default();
                    modals.log_records = log_store
                        .get_logs_for_day(&modals.log_char, &modals.log_conv_key, modals.log_day)
                        .unwrap_or_default();
                }

                ui.label("Date:");
                let day_lbl = modals
                    .log_day
                    .map(format_day_number)
                    .unwrap_or_else(|| "All Dates".into());
                egui::ComboBox::from_id_salt("log_day_cb")
                    .selected_text(day_lbl)
                    .show_ui(ui, |ui| {
                        if ui.selectable_value(&mut modals.log_day, None, "All Dates").clicked() {
                            modals.log_loaded_key.clear();
                        }
                        for &d in &modals.log_days {
                            if ui
                                .selectable_value(&mut modals.log_day, Some(d), format_day_number(d))
                                .clicked()
                            {
                                modals.log_loaded_key.clear();
                            }
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(egui::TextEdit::singleline(&mut modals.log_search).desired_width(300.0));
                ui.label(RichText::new(format!("{} records", modals.log_records.len())).small().color(palette.text_muted));
                if ui.button("📋 Copy Filtered").clicked() {
                    let q = modals.log_search.to_lowercase();
                    let dump: String = modals
                        .log_records
                        .iter()
                        .filter(|r| q.is_empty() || r.text.to_lowercase().contains(&q) || r.sender.to_lowercase().contains(&q))
                        .map(|r| {
                            let ts = r.time.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S");
                            if r.sender.is_empty() {
                                format!("[{ts}] {}", r.text)
                            } else {
                                format!("[{ts}] {}: {}", r.sender, r.text)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(dump);
                }
                if ui.button("📦 Import Horizon Backup").clicked() {
                    modals.active = ActiveModal::ImportBackup;
                }
            });
            ui.separator();

            let q = modals.log_search.to_lowercase();
            let time_fmt = if general.use_12_hour_time {
                "%Y-%m-%d %I:%M %p"
            } else {
                "%Y-%m-%d %H:%M"
            };
            ScrollArea::vertical().show(ui, |ui| {
                for rec in &modals.log_records {
                    if !q.is_empty()
                        && !rec.text.to_lowercase().contains(&q)
                        && !rec.sender.to_lowercase().contains(&q)
                    {
                        continue;
                    }
                    let ts = rec.time.with_timezone(&Local).format(time_fmt).to_string();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("[{ts}]")).small().color(palette.text_muted));
                        if !rec.sender.is_empty() {
                            ui.label(RichText::new(format!("{}:", rec.sender)).strong());
                        }
                        ui.label(&rec.text);
                    });
                }
            });
        });

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_ad_center(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "ad_center",
        "Ad Center",
        [740.0, 560.0],
        palette,
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                if ui.button("+ New Ad").clicked() {
                    let id = Uuid::new_v4().to_string();
                    sess.char_settings.ads.push(AdEntry {
                        id: id.clone(),
                        disabled: false,
                        tags: vec!["default".into()],
                        content: String::new(),
                    });
                    modals.ad_edit_id = Some(id);
                    modals.ad_edit_tags = "default".into();
                    modals.ad_edit_content.clear();
                    sess.save_char_settings();
                }
                if ui.button("🚀 Open Ad Launcher").clicked() {
                    modals.active = ActiveModal::AdLauncher;
                }
            });
            ui.separator();

            ui.columns(2, |cols| {
                ScrollArea::vertical().max_height(430.0).show(&mut cols[0], |ui| {
                    let mut remove_idx = None;
                    for (idx, ad) in sess.char_settings.ads.iter_mut().enumerate() {
                        let selected = modals.ad_edit_id.as_deref() == Some(ad.id.as_str());
                        egui::Frame::new()
                            .fill(if selected { palette.accent } else { palette.panel_bg })
                            .inner_margin(egui::Margin::symmetric(8, 6))
                            .corner_radius(4.0)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut ad.disabled, "Off");
                                    let preview = ad.content.chars().take(40).collect::<String>();
                                    let label = if preview.is_empty() { "(empty ad)".into() } else { preview };
                                    if ui.selectable_label(selected, label).clicked() {
                                        modals.ad_edit_id = Some(ad.id.clone());
                                        modals.ad_edit_tags = ad.tags.join(", ");
                                        modals.ad_edit_content = ad.content.clone();
                                    }
                                    if ui.small_button("🗑").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                });
                                ui.label(RichText::new(format!("Tags: {}", ad.tags.join(", "))).small().color(palette.text_muted));
                            });
                        ui.add_space(4.0);
                    }
                    if let Some(i) = remove_idx {
                        sess.char_settings.ads.remove(i);
                        modals.ad_edit_id = None;
                        sess.save_char_settings();
                    }
                });

                cols[1].vertical(|ui| {
                    if let Some(edit_id) = modals.ad_edit_id.clone() {
                        ui.label("Tags (comma-separated):");
                        ui.add(egui::TextEdit::singleline(&mut modals.ad_edit_tags).desired_width(f32::INFINITY));
                        ui.label(format!("Ad BBCode ({} / {} bytes):", modals.ad_edit_content.len(), sess.vars.lfrp_max));
                        let ad_edit_id = egui::Id::new("ad_center_bbcode_input");
                        intercept_bbcode_url_paste(ui.ctx(), ad_edit_id, &mut modals.ad_edit_content);
                        ui.add(
                            egui::TextEdit::multiline(&mut modals.ad_edit_content)
                                .id(ad_edit_id)
                                .desired_rows(12)
                                .desired_width(f32::INFINITY),
                        );
                        if ui.button("💾 Save Ad").clicked() {
                            if let Some(ad) = sess.char_settings.ads.iter_mut().find(|a| a.id == edit_id) {
                                let tags: Vec<String> = modals
                                    .ad_edit_tags
                                    .split(',')
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                ad.tags = if tags.is_empty() { vec!["default".into()] } else { tags };
                                ad.content = modals.ad_edit_content.clone();
                                sess.save_char_settings();
                            }
                        }
                    } else {
                        ui.label(RichText::new("Select an ad on the left or click '+ New Ad'.").color(palette.text_muted));
                    }
                });
            });
        });

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_ad_launcher(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "ad_launcher",
        "Ad Launcher",
        [620.0, 500.0],
        palette,
        &mut open,
        |ui| {
            let mut all_tags: Vec<String> = sess
                .char_settings
                .ads
                .iter()
                .filter(|a| !a.disabled)
                .flat_map(|a| a.tags.iter().cloned())
                .collect();
            all_tags.sort();
            all_tags.dedup();

            ui.label(RichText::new("1. Select Ad Tags (empty = all enabled ads):").strong());
            ui.horizontal_wrapped(|ui| {
                for t in &all_tags {
                    let mut sel = modals.launcher_tags.contains(t);
                    if ui.checkbox(&mut sel, t).changed() {
                        if sel {
                            modals.launcher_tags.insert(t.clone());
                        } else {
                            modals.launcher_tags.remove(t);
                        }
                    }
                }
            });
            ui.add_space(6.0);

            ui.label(RichText::new("2. Select Target Channels:").strong());
            ScrollArea::vertical().max_height(150.0).show(ui, |ui| {
                for conv in &sess.channel_convs {
                    if let Some(cid) = &conv.channel_id {
                        let mut sel = modals.launcher_channels.contains(cid);
                        if ui.checkbox(&mut sel, &conv.name).changed() {
                            if sel {
                                modals.launcher_channels.insert(cid.clone());
                            } else {
                                modals.launcher_channels.remove(cid);
                            }
                        }
                    }
                }
            });

            ui.separator();
            ui.checkbox(&mut modals.launcher_random, "Randomize ad rotation order");
            if modals.launcher_timeout_mins == 0 {
                modals.launcher_timeout_mins = 180;
            }
            if modals.launcher_interval_mins == 0 {
                modals.launcher_interval_mins = 10;
            }
            ui.horizontal(|ui| {
                ui.label("Campaign duration (mins):");
                ui.add(egui::Slider::new(&mut modals.launcher_timeout_mins, 30..=180));
            });
            ui.horizontal(|ui| {
                ui.label("Min post interval (mins):");
                ui.add(egui::Slider::new(&mut modals.launcher_interval_mins, 10..=60));
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("▶ Start Ad Campaign").clicked() {
                    let tags: Vec<String> = modals.launcher_tags.iter().cloned().collect();
                    let chans: Vec<String> = modals.launcher_channels.iter().cloned().collect();
                    sess.launch_ad_campaign(
                        &tags,
                        &chans,
                        modals.launcher_random,
                        modals.launcher_timeout_mins,
                        modals.launcher_interval_mins,
                    );
                    modals.active = ActiveModal::None;
                }
                if sess.has_active_ads() && ui.button(RichText::new("⏹ Stop All Ads").color(palette.danger)).clicked() {
                    sess.stop_all_ads();
                }
                if ui.button("Edit Ads (Ad Center)").clicked() {
                    modals.active = ActiveModal::AdCenter;
                }
            });
        });

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_status_switcher(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "change_status",
        "Change Status",
        [480.0, 400.0],
        palette,
        &mut open,
        |ui| {
            ui.horizontal_wrapped(|ui| {
                for st in Status::USER_SELECTABLE {
                    ui.selectable_value(
                        &mut modals.status_draft,
                        st,
                        RichText::new(format!("{} {}", status_glyph(st), st.display_name()))
                            .color(palette.status_color(st)),
                    );
                }
            });
            ui.add_space(6.0);
            ui.label(format!("Status Message ({} / 255 bytes):", modals.status_msg_draft.len()));
            let st_edit_id = egui::Id::new("status_switcher_bbcode_input");
            intercept_bbcode_url_paste(ui.ctx(), st_edit_id, &mut modals.status_msg_draft);
            ui.add(
                egui::TextEdit::multiline(&mut modals.status_msg_draft)
                    .id(st_edit_id)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                if ui.button("Update Status").clicked() && modals.status_msg_draft.len() <= 255 {
                    sess.own_status = modals.status_draft;
                    sess.own_status_msg = modals.status_msg_draft.clone();
                    sess.send_protocol(ClientCommand::Sta {
                        status: modals.status_draft,
                        statusmsg: modals.status_msg_draft.clone(),
                    });
                    if !modals.status_msg_draft.trim().is_empty()
                        && !sess.char_settings.status_history.contains(&modals.status_msg_draft)
                    {
                        sess.char_settings
                            .status_history
                            .insert(0, modals.status_msg_draft.clone());
                        sess.char_settings.status_history.truncate(20);
                        sess.save_char_settings();
                    }
                    modals.active = ActiveModal::None;
                }
                if ui.button("Clear Message").clicked() {
                    modals.status_msg_draft.clear();
                }
            });

            if !sess.char_settings.status_history.is_empty() {
                ui.separator();
                ui.label(RichText::new("Recent Status Messages:").small().color(palette.text_muted));
                ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                    for hist in &sess.char_settings.status_history {
                        if ui.button(hist).clicked() {
                            modals.status_msg_draft = hist.clone();
                        }
                    }
                });
            }
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_settings(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    let mut done_clicked = false;
    show_centered_modal(
        ctx,
        "settings",
        "F-Chat RS Settings",
        [680.0, 560.0],
        palette,
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut modals.settings_tab, 0, "Appearance");
                ui.selectable_value(&mut modals.settings_tab, 1, "Chat & BBCode");
                ui.selectable_value(&mut modals.settings_tab, 2, "Notifications & Pings");
                ui.selectable_value(&mut modals.settings_tab, 3, "Logging & Idle");
                ui.selectable_value(&mut modals.settings_tab, 4, "Image Uploader");
            });
            ui.separator();

            ScrollArea::vertical().max_height(370.0).show(ui, |ui| match modals.settings_tab {
                0 => {
                    ui.horizontal(|ui| {
                        ui.label("Theme:");
                        egui::ComboBox::from_id_salt("set_theme_cb")
                            .selected_text(general.theme.label())
                            .show_ui(ui, |ui| {
                                for t in ThemeKind::ALL {
                                    ui.selectable_value(&mut general.theme, t, t.label());
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Colorblind Mode:");
                        egui::ComboBox::from_id_salt("set_cb_cb")
                            .selected_text(general.colorblind_mode.label())
                            .show_ui(ui, |ui| {
                                for cb in ColorblindMode::ALL {
                                    ui.selectable_value(&mut general.colorblind_mode, cb, cb.label());
                                }
                            });
                    });
                    ui.horizontal(|ui| {
                        ui.label("Message Layout:");
                        ui.selectable_value(&mut general.layout_mode, ChatLayoutMode::Modern, "Modern");
                        ui.selectable_value(&mut general.layout_mode, ChatLayoutMode::Classic, "Classic");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Font Size:");
                        ui.add(egui::Slider::new(&mut general.font_size, 11.0..=20.0));
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("UI Font:");
                        ui.label(
                            RichText::new(font_label_for_path(general.custom_font_path.as_deref()))
                                .strong()
                                .color(palette.accent_hover),
                        );
                        if ui.small_button("📂 Browse .ttf/.otf...").clicked() {
                            actions.push(ModalAction::PickFontFile);
                        }
                        if general.custom_font_path.is_some() && ui.small_button("Reset").clicked() {
                            general.custom_font_path = None;
                        }
                    });
                    if let Some(err) = &modals.font_error {
                        ui.colored_label(palette.danger, err);
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut modals.font_search)
                                .hint_text("Search installed system fonts (e.g. Noto, Fira, Open Sans, Inter)...")
                                .desired_width(360.0),
                        );
                        ui.checkbox(&mut modals.show_all_fonts, "Show all");
                    });
                    let fq = modals.font_search.to_lowercase();
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .inner_margin(egui::Margin::same(6))
                        .corner_radius(4.0)
                        .show(ui, |ui| {
                            ScrollArea::vertical()
                                .id_salt("font_picker_scroll")
                                .max_height(130.0)
                                .show(ui, |ui| {
                                    let is_default = general.custom_font_path.is_none();
                                    if fq.is_empty() || "roboto regular built-in default".contains(&fq) {
                                        if ui
                                            .selectable_label(is_default, "★ Roboto Regular (Built-in Default)")
                                            .clicked()
                                        {
                                            general.custom_font_path = None;
                                        }
                                    }
                                    let mut shown = 0usize;
                                    for f in &modals.system_fonts {
                                        if !fq.is_empty() {
                                            if !f.display_name.to_lowercase().contains(&fq) {
                                                continue;
                                            }
                                        } else if !modals.show_all_fonts && !f.recommended {
                                            continue;
                                        }
                                        let selected = general.custom_font_path.as_deref()
                                            == Some(f.path.as_path());
                                        let label = if f.recommended {
                                            format!("★ {}", f.display_name)
                                        } else {
                                            f.display_name.clone()
                                        };
                                        if ui
                                            .selectable_label(selected, label)
                                            .on_hover_text(f.path.to_string_lossy())
                                            .clicked()
                                        {
                                            general.custom_font_path = Some(f.path.clone());
                                        }
                                        shown += 1;
                                        if shown >= 150 {
                                            break;
                                        }
                                    }
                                    if shown == 0 && !fq.is_empty() {
                                        ui.label(
                                            RichText::new("No matching fonts found. Try another search or click Browse.")
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                    }
                                });
                        });
                    ui.add_space(4.0);
                    ui.checkbox(&mut general.message_grouping, "Group consecutive messages (Modern layout)");
                    ui.checkbox(&mut general.show_avatars, "Show character avatars");
                    ui.checkbox(
                        &mut general.show_horizon_portraits,
                        "Show Horizon / Rising custom portraits (images & videos)",
                    );
                    ui.checkbox(
                        &mut general.show_horizon_name_colors,
                        "Show Horizon custom name colors ([color=...]Horizon Color[/color])",
                    );
                    ui.checkbox(&mut general.animated_eicons, "Animate [eicon] GIFs");
                    ui.checkbox(&mut general.show_gender_markers, "Show gender symbols next to names");
                }
                1 => {
                    ui.checkbox(&mut general.enter_send, "Press Enter to send (Shift+Enter for newline)");
                    ui.checkbox(&mut general.use_12_hour_time, "Use 12-hour clock");
                    ui.checkbox(&mut general.show_seconds, "Show seconds in timestamps");
                    ui.checkbox(&mut general.event_messages_in_active_tab, "Mirror Console events to active conversation");
                    ui.checkbox(&mut general.show_signin_notifications, "Show friend/bookmark sign-in & status updates");
                    ui.checkbox(&mut general.show_join_messages, "Show channel join/leave messages");
                    ui.add_space(6.0);
                    ui.label("Disallowed BBCode tags (comma-separated, e.g. eicon,color):");
                    ui.add(egui::TextEdit::singleline(&mut modals.disallowed_tags_buf).desired_width(f32::INFINITY));
                }
                2 => {
                    ui.checkbox(&mut general.play_sound, "Play notification sounds");
                    ui.horizontal(|ui| {
                        ui.label("Volume:");
                        ui.add(egui::Slider::new(&mut general.sound_volume, 0.0..=1.0));
                        if ui.button("🔊 Test").clicked() {
                            audio::play_sound(SoundId::Attention, general.sound_volume);
                        }
                    });
                    ui.checkbox(&mut general.desktop_notifications, "Show OS desktop notifications");
                    ui.checkbox(&mut general.always_notify, "Notify even when window & tab are focused");
                    ui.checkbox(&mut general.highlight_self, "Highlight messages mentioning own character name");
                    ui.add_space(6.0);
                    ui.label("Global Highlight Words (comma-separated):");
                    ui.add(egui::TextEdit::singleline(&mut modals.hl_words_buf).desired_width(f32::INFINITY));
                    ui.label("Watched/Highlighted Users (comma-separated):");
                    ui.add(egui::TextEdit::singleline(&mut modals.hl_users_buf).desired_width(f32::INFINITY));
                }
                3 => {
                    ui.checkbox(&mut general.log_messages, "Log Private Messages & Console");
                    ui.checkbox(&mut general.log_channels, "Log Channel Messages");
                    ui.checkbox(&mut general.log_ads, "Log Channel RP Ads");
                    ui.horizontal(|ui| {
                        ui.label("Auto-idle timer (minutes, 0 = disabled):");
                        ui.add(egui::DragValue::new(&mut general.idle_timer_minutes).range(0..=1440));
                    });
                    ui.separator();
                    ui.label(RichText::new("Log Directory (leave empty for default F-Chat RS data folder):").strong());
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut modals.custom_log_dir_buf)
                                .hint_text("Default (~/.local/share/fchat-rs)")
                                .desired_width(360.0),
                        );
                        if ui.button("📂 Browse...").clicked() {
                            actions.push(ModalAction::PickLogDir);
                        }
                        if ui.button("Reset").clicked() {
                            modals.custom_log_dir_buf.clear();
                        }
                    });
                    if !modals.detected_horizon_dirs.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Detected Horizon folders:").small().color(palette.text_muted));
                            for dir in modals.detected_horizon_dirs.clone() {
                                let label = dir.to_string_lossy().into_owned();
                                if ui.small_button(&label).on_hover_text("Use this Horizon data folder directly").clicked() {
                                    modals.custom_log_dir_buf = label;
                                }
                            }
                        });
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("📦 Import Horizon Backup (.zip)...").clicked() {
                            modals.active = ActiveModal::ImportBackup;
                        }
                    });
                    ui.label(
                        RichText::new("Logs are saved in Horizon's exact binary <key> + <key>.idx format.")
                            .small()
                            .color(palette.text_muted),
                    );
                }
                4 => {
                    let up = &mut general.image_uploader;
                    ui.checkbox(
                        &mut up.enabled,
                        "Enable drag-and-drop & Ctrl+V image uploading in conversations",
                    );
                    ui.add_space(4.0);

                    let active_label = match up.active_provider.as_str() {
                        "catbox" => "Catbox (catbox.moe)".to_string(),
                        "imgchest" => "ImgChest (api.imgchest.com)".to_string(),
                        other => format!(
                            "ShareX: {}",
                            other.strip_prefix("sharex:").unwrap_or(other)
                        ),
                    };
                    ui.horizontal(|ui| {
                        ui.label("Active Uploader:");
                        egui::ComboBox::from_id_salt("img_uploader_provider_cb")
                            .width(280.0)
                            .selected_text(active_label)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut up.active_provider,
                                    "catbox".to_string(),
                                    "Catbox (catbox.moe)",
                                );
                                ui.selectable_value(
                                    &mut up.active_provider,
                                    "imgchest".to_string(),
                                    "ImgChest (api.imgchest.com)",
                                );
                                for sx in &up.sharex_uploaders {
                                    let name = sx.display_name();
                                    let key = format!("sharex:{name}");
                                    ui.selectable_value(
                                        &mut up.active_provider,
                                        key,
                                        format!("ShareX: {name}"),
                                    );
                                }
                            });
                        if ui
                            .add_enabled(
                                !modals.uploader_test_busy,
                                egui::Button::new("Test Active"),
                            )
                            .clicked()
                        {
                            actions.push(ModalAction::TestImageUploader(None));
                        }
                    });

                    if modals.uploader_test_busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Uploading test image...")
                                    .small()
                                    .color(palette.text_muted),
                            );
                        });
                    } else if let Some(res) = &modals.uploader_test_result {
                        match res {
                            Ok(url) => {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("✓ Test succeeded:")
                                            .small()
                                            .color(palette.success),
                                    );
                                    if ui
                                        .link(RichText::new(url).small())
                                        .clicked()
                                    {
                                        actions.push(ModalAction::OpenUrl(url.clone()));
                                    }
                                });
                            }
                            Err(err) => {
                                ui.label(
                                    RichText::new(format!("✗ Test failed: {err}"))
                                        .small()
                                        .color(palette.danger),
                                );
                            }
                        }
                    }

                    ui.separator();
                    ui.label(RichText::new("Built-in Providers").strong());
                    ui.horizontal(|ui| {
                        ui.label("Catbox Userhash (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut up.catbox_userhash)
                                .hint_text("Leave empty for anonymous Catbox uploads")
                                .desired_width(280.0),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("ImgChest API Key:");
                        ui.add(
                            egui::TextEdit::singleline(&mut up.imgchest_api_key)
                                .password(true)
                                .hint_text("Bearer token from imgchest.com")
                                .desired_width(280.0),
                        );
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("ShareX Custom Uploaders (.sxcu)").strong());
                        if ui.button("📂 Import .sxcu File...").clicked() {
                            actions.push(ModalAction::PickSxcuFile);
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Supports ShareX .sxcu JSON configs with RequestMethod, RequestURL, Headers, Arguments, FileFormName, and $json:...$ / {json:...} URL patterns.",
                        )
                        .small()
                        .color(palette.text_muted),
                    );
                    if let Some((msg, is_err)) = &modals.sxcu_status {
                        ui.label(
                            RichText::new(msg)
                                .small()
                                .color(if *is_err {
                                    palette.danger
                                } else {
                                    palette.success
                                }),
                        );
                    }

                    let mut remove_idx: Option<usize> = None;
                    let mut activate_key: Option<String> = None;
                    let mut test_key: Option<String> = None;
                    if up.sharex_uploaders.is_empty() {
                        ui.label(
                            RichText::new("No custom ShareX uploaders imported yet.")
                                .small()
                                .color(palette.text_muted),
                        );
                    } else {
                        for (idx, sx) in up.sharex_uploaders.iter().enumerate() {
                            let name = sx.display_name();
                            let key = format!("sharex:{name}");
                            let is_active = up.active_provider == key;
                            egui::Frame::new()
                                .fill(palette.sidebar_bg)
                                .stroke(egui::Stroke::new(
                                    1.0_f32,
                                    if is_active {
                                        palette.accent
                                    } else {
                                        palette.border
                                    },
                                ))
                                .inner_margin(egui::Margin::symmetric(8, 5))
                                .corner_radius(4.0)
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&name)
                                                    .strong()
                                                    .color(if is_active {
                                                        palette.accent_hover
                                                    } else {
                                                        palette.text_primary
                                                    }),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}",
                                                    sx.request_method, sx.request_url
                                                ))
                                                .small()
                                                .color(palette.text_muted),
                                            );
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("Remove").clicked() {
                                                    remove_idx = Some(idx);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        !modals.uploader_test_busy,
                                                        egui::Button::new("Test").small(),
                                                    )
                                                    .clicked()
                                                {
                                                    test_key = Some(key.clone());
                                                }
                                                if !is_active && ui.small_button("Use").clicked() {
                                                    activate_key = Some(key.clone());
                                                }
                                            },
                                        );
                                    });
                                });
                        }
                    }
                    if let Some(k) = activate_key {
                        up.active_provider = k;
                    }
                    if let Some(k) = test_key {
                        actions.push(ModalAction::TestImageUploader(Some(k)));
                    }
                    if let Some(idx) = remove_idx {
                        let removed_key = format!("sharex:{}", up.sharex_uploaders[idx].display_name());
                        up.sharex_uploaders.remove(idx);
                        if up.active_provider == removed_key {
                            up.active_provider = "catbox".into();
                        }
                    }

                    egui::CollapsingHeader::new("Paste .sxcu JSON manually")
                        .default_open(false)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut modals.sxcu_paste_buf)
                                    .desired_rows(5)
                                    .desired_width(f32::INFINITY)
                                    .code_editor()
                                    .hint_text("Paste contents of a ShareX .sxcu file here..."),
                            );
                            if ui.button("Add Custom Uploader").clicked() {
                                match crate::uploader::parse_sxcu(&modals.sxcu_paste_buf) {
                                    Ok(cfg) => {
                                        let name = cfg.display_name();
                                        up.sharex_uploaders
                                            .retain(|u| !u.display_name().eq_ignore_ascii_case(&name));
                                        up.sharex_uploaders.push(cfg);
                                        up.active_provider = format!("sharex:{name}");
                                        modals.sxcu_paste_buf.clear();
                                        modals.sxcu_status =
                                            Some((format!("Imported ShareX uploader '{name}'."), false));
                                    }
                                    Err(err) => {
                                        modals.sxcu_status = Some((err, true));
                                    }
                                }
                            }
                        });

                    ui.separator();
                    ui.label(RichText::new("Image Optimization & Link Format").strong());
                    ui.checkbox(
                        &mut up.optimize_images,
                        "Smart optimize before upload (resize large images, opaque PNG → JPEG, preserve GIFs & alpha)",
                    );
                    if up.optimize_images {
                        ui.horizontal(|ui| {
                            ui.label("Max dimension (px):");
                            ui.add(egui::DragValue::new(&mut up.max_dimension).range(256..=8192).speed(16));
                            ui.add_space(12.0);
                            ui.label("JPEG Quality:");
                            ui.add(egui::Slider::new(&mut up.jpeg_quality, 50..=100));
                        });
                    }
                    ui.checkbox(
                        &mut up.wrap_in_url_tag,
                        "Wrap uploaded link in [url=...]Image[/url] BBCode tag",
                    );
                }
                _ => {}
            });

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("✓ Done").clicked() {
                    done_clicked = true;
                }
                ui.label(
                    RichText::new("Changes are saved automatically.")
                        .small()
                        .color(palette.text_muted),
                );
            });
        });

    if !open || done_clicked {
        general.highlight_words = split_csv(&modals.hl_words_buf);
        general.highlight_users = split_csv(&modals.hl_users_buf);
        general.disallowed_tags = split_csv(&modals.disallowed_tags_buf);
        let dir_trimmed = modals.custom_log_dir_buf.trim();
        general.custom_log_dir = if dir_trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(dir_trimmed))
        };
        actions.push(ModalAction::SaveGeneralSettings);
        modals.active = ActiveModal::None;
    }
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .collect()
}

fn show_quick_jump(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "quick_jump",
        "Quick Jump (Ctrl+T)",
        [480.0, 380.0],
        palette,
        &mut open,
        |ui| {
            let te = ui.add(
                egui::TextEdit::singleline(&mut modals.quick_jump_query)
                    .hint_text("Jump to channel, PM, friend, or type a character name...")
                    .desired_width(f32::INFINITY),
            );
            if modals.quick_jump_focus_req {
                te.request_focus();
                modals.quick_jump_focus_req = false;
            }
            ui.separator();

            let q = modals.quick_jump_query.to_lowercase();
            let mut candidates: Vec<(i32, String, String, bool)> = Vec::new(); // (score, key, label, is_new_pm)

            if q.is_empty() || "console".contains(&q) {
                let s = if sess.console.unread == UnreadState::Mention { 300 } else { 10 };
                candidates.push((s, CONSOLE_KEY.to_string(), "🏠 Console".into(), false));
            }
            for pm in &sess.private_convs {
                if q.is_empty() || pm.name.to_lowercase().contains(&q) {
                    let s = match pm.unread {
                        UnreadState::Mention => 400,
                        UnreadState::Unread => 200,
                        UnreadState::None => 50,
                    };
                    candidates.push((s, pm.key.clone(), format!("💬 {}", pm.name), false));
                }
            }
            for ch in &sess.channel_convs {
                if q.is_empty() || ch.name.to_lowercase().contains(&q) {
                    let s = match ch.unread {
                        UnreadState::Mention => 350,
                        UnreadState::Unread => 180,
                        UnreadState::None => 40,
                    };
                    candidates.push((s, ch.key.clone(), format!("# {}", ch.name), false));
                }
            }
            // Online friends & bookmarks not yet open
            for ch in sess.characters.values() {
                if (ch.is_friend || ch.is_bookmarked) && ch.status != Status::Offline {
                    if q.is_empty() || ch.name.to_lowercase().contains(&q) {
                        let low = ch.name.to_lowercase();
                        if !candidates.iter().any(|(_, k, _, _)| k == &low) {
                            candidates.push((20, ch.name.clone(), format!("★ {} ({})", ch.name, ch.status.display_name()), true));
                        }
                    }
                }
            }
            candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.to_lowercase().cmp(&b.2.to_lowercase())));
            candidates.truncate(12);

            let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter));
            ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                for (idx, (_, key, label, is_new_pm)) in candidates.iter().enumerate() {
                    let clicked = ui.selectable_label(idx == 0, label).clicked() || (idx == 0 && enter_pressed);
                    if clicked {
                        if *is_new_pm {
                            let k = sess.ensure_private_conversation(key);
                            sess.select_conversation(&k);
                        } else {
                            sess.select_conversation(key);
                        }
                        modals.active = ActiveModal::None;
                        return;
                    }
                }
                let trimmed = modals.quick_jump_query.trim().to_string();
                if !trimmed.is_empty() {
                    ui.separator();
                    let clicked = ui
                        .button(RichText::new(format!("Open new PM with '{trimmed}'")).color(palette.accent_hover))
                        .clicked()
                        || (candidates.is_empty() && enter_pressed);
                    if clicked {
                        let k = sess.ensure_private_conversation(&trimmed);
                        sess.select_conversation(&k);
                        modals.active = ActiveModal::None;
                    }
                }
            });
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_command_help(ctx: &egui::Context, modals: &mut ModalStates, palette: &ThemePalette) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "command_help",
        "Slash Commands Reference",
        [680.0, 520.0],
        palette,
        &mut open,
        |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("cmd_help_grid").striped(true).num_columns(3).show(ui, |ui| {
                    ui.label(RichText::new("Command").strong());
                    ui.label(RichText::new("Syntax").strong());
                    ui.label(RichText::new("Description").strong());
                    ui.end_row();
                    for entry in COMMAND_HELP {
                        ui.label(RichText::new(entry.name).strong().color(palette.accent_hover));
                        ui.label(RichText::new(entry.syntax).monospace().small());
                        ui.label(entry.description);
                        ui.end_row();
                    }
                });
            });
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_eicon_picker(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    mut session: Option<&mut ChatSession>,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    eicon_index: &[String],
    eicon_syncing: bool,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    let mut picked_eicon: Option<String> = None;
    let mut toggle_pin: Option<String> = None;

    show_centered_modal(
        ctx,
        "eicon_picker",
        "EIcon Picker",
        [580.0, 500.0],
        palette,
        &mut open,
        |ui| {
            // Top tabs: Pinned (first) & Search (second)
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut modals.eicon_tab,
                    0,
                    format!("📌 Pinned ({})", general.pinned_eicons.len()),
                );
                ui.selectable_value(&mut modals.eicon_tab, 1, "🔍 Search");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("Left-click: Insert • Right-click: Pin / Unpin")
                            .small()
                            .color(palette.text_muted),
                    );
                });
            });
            ui.separator();

            // Quick insert / pin by exact name
            ui.horizontal(|ui| {
                ui.label("By name:");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut modals.eicon_custom_input)
                        .hint_text("eicon name...")
                        .desired_width(220.0),
                );
                let enter_insert =
                    resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let trimmed = modals.eicon_custom_input.trim().to_string();
                if (ui.button("Insert").clicked() || enter_insert) && !trimmed.is_empty() {
                    picked_eicon = Some(trimmed.clone());
                    modals.eicon_custom_input.clear();
                }
                if ui.button("📌 Pin").clicked() && !trimmed.is_empty() {
                    if !general
                        .pinned_eicons
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&trimmed))
                    {
                        general.pinned_eicons.push(trimmed);
                    }
                    modals.eicon_custom_input.clear();
                }
            });
            ui.separator();

            if modals.eicon_tab == 0 {
                // ─── TAB 0: PINNED EICONS ───────────────────────────────────
                if !general.pinned_eicons.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut modals.eicon_pinned_filter)
                                .hint_text("Filter pinned eicons...")
                                .desired_width(260.0),
                        );
                        if !modals.eicon_pinned_filter.is_empty() && ui.small_button("×").clicked()
                        {
                            modals.eicon_pinned_filter.clear();
                        }
                    });
                    ui.add_space(4.0);
                }

                let pf = modals.eicon_pinned_filter.trim().to_lowercase();
                let pinned_list: Vec<String> = general
                    .pinned_eicons
                    .iter()
                    .filter(|n| pf.is_empty() || n.to_lowercase().contains(&pf))
                    .cloned()
                    .collect();

                if general.pinned_eicons.is_empty() {
                    ui.add_space(16.0);
                    ui.label(
                        RichText::new(
                            "No pinned eicons yet. Switch to the Search tab and right-click any eicon (or use 'Pin' above) to pin it here.",
                        )
                        .color(palette.text_muted),
                    );
                    ui.add_space(8.0);
                    if ui.button("🔍 Go to Search").clicked() {
                        modals.eicon_tab = 1;
                    }
                } else if pinned_list.is_empty() {
                    ui.label(
                        RichText::new("No pinned eicons match your filter.")
                            .color(palette.text_muted),
                    );
                } else {
                    ScrollArea::vertical()
                        .id_salt("eicon_pinned_scroll")
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for name in pinned_list {
                                    let url = eicon_url(&name, general.animated_eicons);
                                    let tooltip =
                                        format!("{name}\nLeft-click: Insert • Right-click: Unpin");
                                    if let Some(tex) = images.get_or_load(ui.ctx(), &url) {
                                        let resp = ui
                                            .add(
                                                egui::Image::new((tex.id(), Vec2::splat(50.0)))
                                                    .corner_radius(0.0)
                                                    .sense(egui::Sense::click()),
                                            )
                                            .on_hover_text(&tooltip);
                                        if resp.clicked() {
                                            picked_eicon = Some(name);
                                        } else if resp.secondary_clicked() {
                                            toggle_pin = Some(name);
                                        }
                                    } else {
                                        let resp = ui
                                            .button(format!(":{name}:"))
                                            .on_hover_text(&tooltip);
                                        if resp.clicked() {
                                            picked_eicon = Some(name);
                                        } else if resp.secondary_clicked() {
                                            toggle_pin = Some(name);
                                        }
                                    }
                                }
                            });
                        });
                }
            } else {
                // ─── TAB 1: SEARCH EICON INDEX ──────────────────────────────
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut modals.eicon_query)
                            .hint_text("Search eicon index...")
                            .desired_width(280.0),
                    );
                    if eicon_syncing && eicon_index.is_empty() {
                        ui.spinner();
                        ui.label(
                            RichText::new("Downloading eicon index...")
                                .small()
                                .color(palette.text_muted),
                        );
                    } else if eicon_syncing {
                        ui.spinner();
                        ui.label(
                            RichText::new(format!("{} eicons (refreshing...)", eicon_index.len()))
                                .small()
                                .color(palette.text_muted),
                        );
                    } else if !eicon_index.is_empty() {
                        ui.label(
                            RichText::new(format!("{} eicons", eicon_index.len()))
                                .small()
                                .color(palette.text_muted),
                        );
                    } else {
                        ui.label(
                            RichText::new("Offline — retrying automatically")
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                });

                let q = modals.eicon_query.to_lowercase();
                let list: Vec<String> = if q.is_empty() {
                    if let Some(sess) = &session {
                        sess.char_settings
                            .recent_eicons
                            .iter()
                            .chain(eicon_index.iter())
                            .take(64)
                            .cloned()
                            .collect()
                    } else {
                        eicon_index.iter().take(64).cloned().collect()
                    }
                } else {
                    eicon_index
                        .iter()
                        .filter(|n| n.contains(&q))
                        .take(64)
                        .cloned()
                        .collect()
                };

                ui.add_space(4.0);
                if list.is_empty() {
                    let msg = if eicon_syncing {
                        "Downloading eicon index in the background..."
                    } else if !q.is_empty() && !eicon_index.is_empty() {
                        "No eicons match your search."
                    } else {
                        "EIcon index unavailable right now (will retry automatically). You can still type any eicon name above."
                    };
                    ui.label(RichText::new(msg).color(palette.text_muted));
                } else {
                    ScrollArea::vertical()
                        .id_salt("eicon_search_scroll")
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for name in list {
                                    let is_pinned = general
                                        .pinned_eicons
                                        .iter()
                                        .any(|p| p.eq_ignore_ascii_case(&name));
                                    let url = eicon_url(&name, general.animated_eicons);
                                    let tooltip = if is_pinned {
                                        format!("{name} (Pinned)\nLeft-click: Insert • Right-click: Unpin")
                                    } else {
                                        format!("{name}\nLeft-click: Insert • Right-click: Pin")
                                    };
                                    if let Some(tex) = images.get_or_load(ui.ctx(), &url) {
                                        let resp = ui
                                            .add(
                                                egui::Image::new((tex.id(), Vec2::splat(50.0)))
                                                    .corner_radius(0.0)
                                                    .sense(egui::Sense::click()),
                                            )
                                            .on_hover_text(&tooltip);
                                        if is_pinned {
                                            ui.painter().rect_stroke(
                                                resp.rect,
                                                0.0,
                                                egui::Stroke::new(2.0_f32, palette.accent),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        if resp.clicked() {
                                            picked_eicon = Some(name);
                                        } else if resp.secondary_clicked() {
                                            toggle_pin = Some(name);
                                        }
                                    } else {
                                        let resp = ui
                                            .button(if is_pinned {
                                                format!("📌 :{name}:")
                                            } else {
                                                format!(":{name}:")
                                            })
                                            .on_hover_text(&tooltip);
                                        if resp.clicked() {
                                            picked_eicon = Some(name);
                                        } else if resp.secondary_clicked() {
                                            toggle_pin = Some(name);
                                        }
                                    }
                                }
                            });
                        });
                }
            }
        });

    if let Some(name) = toggle_pin {
        if let Some(pos) = general
            .pinned_eicons
            .iter()
            .position(|p| p.eq_ignore_ascii_case(&name))
        {
            general.pinned_eicons.remove(pos);
        } else {
            general.pinned_eicons.push(name);
        }
    }

    if let Some(name) = picked_eicon {
        actions.push(ModalAction::InsertIntoInput(format!("[eicon]{name}[/eicon]")));
        if let Some(sess) = session.as_deref_mut() {
            sess.char_settings.recent_eicons.retain(|e| e != &name);
            sess.char_settings.recent_eicons.insert(0, name);
            sess.char_settings.recent_eicons.truncate(30);
            sess.save_char_settings();
        }
        modals.active = ActiveModal::None;
        return;
    }

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_manage_channel(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    let active = sess.active_conversation().clone();
    let Some(cid) = active.channel_id.clone() else {
        modals.active = ActiveModal::None;
        return;
    };
    let (desc, mode, is_private, owner, ops) = sess
        .channels
        .get(&cid.to_lowercase())
        .map(|c| (c.description.clone(), c.mode, c.is_private(), c.owner.clone(), c.op_list.clone()))
        .unwrap_or_default();

    if modals.manage_loaded_chan != cid {
        modals.manage_loaded_chan = cid.clone();
        modals.manage_desc_draft = desc;
        modals.manage_timeout_mins = 15;
    }

    show_centered_modal(
        ctx,
        "manage_channel",
        format!("Manage Channel: {}", active.name),
        [600.0, 480.0],
        palette,
        &mut open,
        |ui| {
            ui.label(RichText::new(format!("Owner: {owner} | Ops: {}", if ops.is_empty() { "None".into() } else { ops.join(", ") })).small().color(palette.text_muted));
            ui.separator();

            ui.label("Channel Description (BBCode):");
            ui.add(
                egui::TextEdit::multiline(&mut modals.manage_desc_draft)
                    .desired_rows(6)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                if ui.button("Save Description").clicked() {
                    sess.send_protocol(ClientCommand::Cds {
                        channel: cid.clone(),
                        description: modals.manage_desc_draft.clone(),
                    });
                }
                ui.label("Channel Mode:");
                for m in [ChannelMode::Both, ChannelMode::Chat, ChannelMode::Ads] {
                    if ui.selectable_label(mode == m, m.as_str()).clicked() {
                        sess.send_protocol(ClientCommand::Rmo {
                            channel: cid.clone(),
                            mode: m,
                        });
                    }
                }
                if is_private {
                    if ui.button("Open Room").clicked() {
                        sess.send_protocol(ClientCommand::Rst { channel: cid.clone(), public: true });
                    }
                    if ui.button("Close Room").clicked() {
                        sess.send_protocol(ClientCommand::Rst { channel: cid.clone(), public: false });
                    }
                }
            });

            ui.separator();
            ui.label(RichText::new("Moderation Actions").strong());
            ui.horizontal(|ui| {
                ui.label("Character:");
                ui.text_edit_singleline(&mut modals.manage_target_user);
                ui.label("Mins:");
                ui.add(egui::DragValue::new(&mut modals.manage_timeout_mins).range(1..=90));
            });
            let target = modals.manage_target_user.trim().to_string();
            ui.horizontal_wrapped(|ui| {
                if ui.button("Kick").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Cku { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Ban").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Cbu { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Unban").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Cub { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Timeout").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Ctu { channel: cid.clone(), character: target.clone(), length: modals.manage_timeout_mins });
                }
                if ui.button("Invite").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Ciu { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Op").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Coa { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Deop").clicked() && !target.is_empty() {
                    sess.send_protocol(ClientCommand::Cor { channel: cid.clone(), character: target.clone() });
                }
                if ui.button("Ban List").clicked() {
                    sess.send_protocol(ClientCommand::Cbl { channel: cid.clone() });
                }
            });
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_report_dialog(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    let active_name = sess.active_conversation().name.clone();
    show_centered_modal(
        ctx,
        "report_dialog",
        "Report to Staff (SFC)",
        [480.0, 320.0],
        palette,
        &mut open,
        |ui| {
            ui.label(RichText::new(format!("Reporting from tab: {active_name}")).color(palette.text_muted));
            ui.horizontal(|ui| {
                ui.label("Reported User (optional):");
                ui.text_edit_singleline(&mut modals.report_user);
            });
            ui.label("Reason / Details:");
            ui.add(
                egui::TextEdit::multiline(&mut modals.report_text)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Submit Report").clicked() && !modals.report_text.trim().is_empty() {
                actions.push(ModalAction::SubmitReport {
                    character: sess.own_character.clone(),
                    report_text: modals.report_text.trim().to_string(),
                    channel: active_name,
                    report_user: if modals.report_user.trim().is_empty() {
                        None
                    } else {
                        Some(modals.report_user.trim().to_string())
                    },
                });
                modals.report_text.clear();
                modals.report_user.clear();
                modals.active = ActiveModal::None;
            }
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_add_pm(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "add_pm",
        "Open Private Message",
        [380.0, 150.0],
        palette,
        &mut open,
        |ui| {
            ui.label("Character name:");
            let resp = ui.add(egui::TextEdit::singleline(&mut modals.pm_partner_input).desired_width(f32::INFINITY));
            if (ui.button("Open PM").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                && !modals.pm_partner_input.trim().is_empty()
            {
                let name = modals.pm_partner_input.trim().to_string();
                let key = sess.ensure_private_conversation(&name);
                sess.select_conversation(&key);
                modals.pm_partner_input.clear();
                modals.active = ActiveModal::None;
            }
        });
    if !open {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_user_menu(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let target = modals.user_menu_target.clone();
    let ch = sess.get_character(&target).cloned();
    let active_chan = if sess.active_conversation().kind == ConversationKind::Channel {
        sess.active_conversation().channel_id.clone()
    } else {
        None
    };
    let can_mod = active_chan
        .as_deref()
        .map(|cid| sess.is_op_in_channel(cid, &sess.own_character))
        .unwrap_or(false);

    // Position the context menu right at the click point, clamped inside the viewport
    let screen = ctx.screen_rect();
    let menu_w = 240.0_f32;
    let est_h = if can_mod { 390.0_f32 } else { 290.0_f32 };
    let raw_pos = modals
        .user_menu_pos
        .unwrap_or_else(|| screen.center());
    let clamped_pos = egui::pos2(
        raw_pos.x.min((screen.max.x - menu_w - 12.0).max(screen.min.x + 6.0)),
        raw_pos.y.min((screen.max.y - est_h - 12.0).max(screen.min.y + 6.0)),
    );

    let area_resp = egui::Area::new(egui::Id::new("horizon_user_context_menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(clamped_pos)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(palette.panel_bg)
                .stroke(egui::Stroke::new(1.0_f32, palette.border))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(menu_w);
                    ui.horizontal(|ui| {
                        if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), &target) {
                            let av = add_avatar_image(
                                ui,
                                &tex,
                                sz,
                                40.0,
                                5.0,
                                egui::Sense::click(),
                            )
                            .on_hover_text("Click to view profile");
                            if av.clicked() {
                                actions.push(ModalAction::OpenProfile(target.clone()));
                            }
                        }
                        ui.vertical(|ui| {
                            let gender = ch.as_ref().map(|c| c.effective_gender()).unwrap_or(Gender::None);
                            let status = ch.as_ref().map(|c| c.status).unwrap_or(Status::Offline);
                            ui.label(
                                RichText::new(&target)
                                    .strong()
                                    .color(palette.character_name_color(
                                        gender,
                                        images.effective_name_color_override(&target),
                                        general.colorblind_mode,
                                        general.show_horizon_name_colors,
                                    )),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} {} • {}",
                                    status_glyph(status),
                                    status.display_name(),
                                    gender.as_str()
                                ))
                                .small()
                                .color(palette.status_color(status)),
                            );
                        });
                    });

                    if let Some(c) = &ch {
                        if !c.status_text.is_empty() {
                            ui.separator();
                            ScrollArea::vertical().max_height(56.0).show(ui, |ui| {
                                let parser = BBCodeParser::chat();
                                let nodes = parser.parse(&c.status_text);
                                let mut rctx = BBCodeRenderCtx {
                                    palette,
                                    colorblind: general.colorblind_mode,
                                    show_gender_markers: general.show_gender_markers,
                                    animated_eicons: general.animated_eicons,
                                    base_font_size: general.font_size * 0.88,
                                    characters: &sess.characters,
                                    images,
                                    revealed_spoilers,
                                    scope_id: &format!("umenu:{target}"),
                                    hover_preview_links: true,
                                    inlines: None,
                                    underline_users: true,
                                };
                                if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                    match act {
                                        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
                                        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
                                        BBCodeAction::JoinChannel(cid) => actions.push(ModalAction::JoinChannel(cid)),
                                        BBCodeAction::OpenUrl(url) => actions.push(ModalAction::OpenUrl(url)),
                                    }
                                }
                            });
                        }
                    }

                    ui.separator();
                    let btn_size = Vec2::new(ui.available_width(), 24.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;

                        if ui.add(egui::Button::new("💬 Open Private Message").min_size(btn_size)).clicked() {
                            let key = sess.ensure_private_conversation(&target);
                            sess.select_conversation(&key);
                            modals.active = ActiveModal::None;
                        }
                        if ui.add(egui::Button::new("📄 View Profile").min_size(btn_size)).clicked() {
                            actions.push(ModalAction::OpenProfile(target.clone()));
                        }
                        let is_bm = ch.as_ref().map(|c| c.is_bookmarked).unwrap_or(false);
                        if ui
                            .add(
                                egui::Button::new(if is_bm { "★ Remove Bookmark" } else { "☆ Add Bookmark" })
                                    .min_size(btn_size),
                            )
                            .clicked()
                        {
                            actions.push(ModalAction::ToggleBookmark {
                                name: target.clone(),
                                add: !is_bm,
                            });
                            modals.active = ActiveModal::None;
                        }
                        if ui.add(egui::Button::new("📋 Copy Name").min_size(btn_size)).clicked() {
                            ui.ctx().copy_text(target.clone());
                            modals.active = ActiveModal::None;
                        }
                        let is_ign = sess.is_ignored(&target);
                        if ui
                            .add(
                                egui::Button::new(if is_ign { "✓ Unignore Character" } else { "🚫 Ignore Character" })
                                    .min_size(btn_size),
                            )
                            .clicked()
                        {
                            if is_ign {
                                sess.send_protocol(ClientCommand::IgnDelete { character: target.clone() });
                            } else {
                                sess.send_protocol(ClientCommand::IgnAdd { character: target.clone() });
                            }
                            modals.active = ActiveModal::None;
                        }
                        let is_hidden = sess.char_settings.hidden_users.iter().any(|u| u.eq_ignore_ascii_case(&target));
                        if ui
                            .add(
                                egui::Button::new(if is_hidden { "👁 Unhide Ads" } else { "👁 Hide Ads" })
                                    .min_size(btn_size),
                            )
                            .clicked()
                        {
                            if is_hidden {
                                sess.char_settings.hidden_users.retain(|u| !u.eq_ignore_ascii_case(&target));
                            } else {
                                sess.char_settings.hidden_users.push(target.clone());
                            }
                            sess.save_char_settings();
                            modals.active = ActiveModal::None;
                        }
                        if ui
                            .add(
                                egui::Button::new(RichText::new("⚠ Report Character").color(palette.warning))
                                    .min_size(btn_size),
                            )
                            .clicked()
                        {
                            modals.report_user = target.clone();
                            modals.active = ActiveModal::ReportDialog;
                        }

                        if can_mod {
                            if let Some(cid) = active_chan {
                                ui.separator();
                                ui.label(RichText::new("Channel Moderation").small().strong().color(palette.warning));
                                if ui.add(egui::Button::new("Kick from Channel").min_size(btn_size)).clicked() {
                                    sess.send_protocol(ClientCommand::Cku { channel: cid.clone(), character: target.clone() });
                                    modals.active = ActiveModal::None;
                                }
                                if ui.add(egui::Button::new(RichText::new("Ban from Channel").color(palette.danger)).min_size(btn_size)).clicked() {
                                    sess.send_protocol(ClientCommand::Cbu { channel: cid.clone(), character: target.clone() });
                                    modals.active = ActiveModal::None;
                                }
                                ui.horizontal(|ui| {
                                    if modals.user_menu_timeout_mins == 0 {
                                        modals.user_menu_timeout_mins = 15;
                                    }
                                    ui.add(egui::DragValue::new(&mut modals.user_menu_timeout_mins).range(1..=90).suffix("m"));
                                    if ui.add(egui::Button::new("Timeout").min_size(Vec2::new(ui.available_width(), 24.0))).clicked() {
                                        sess.send_protocol(ClientCommand::Ctu {
                                            channel: cid.clone(),
                                            character: target.clone(),
                                            length: modals.user_menu_timeout_mins,
                                        });
                                        modals.active = ActiveModal::None;
                                    }
                                });
                            }
                        }
                    });
                });
        })
        .response;

    // Dismiss popup when clicking anywhere outside it (after the frame it was opened on)
    let cur_frame = ctx.cumulative_pass_nr();
    if cur_frame > modals.user_menu_opened_frame
        && ctx.input(|i| i.pointer.any_pressed())
    {
        let clicked_outside = ctx
            .pointer_interact_pos()
            .map(|p| !area_resp.rect.contains(p))
            .unwrap_or(true);
        if clicked_outside {
            modals.active = ActiveModal::None;
        }
    }
}


fn show_import_backup(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "import_backup",
        "Import Horizon Backup (.zip)",
        [660.0, 540.0],
        palette,
        &mut open,
        |ui| {
            ui.label(
                RichText::new(
                    "Import a Horizon export archive (.zip) created via Horizon's Settings → Import/Export. Supports both v2 JSON logs and v1 binary logs.",
                )
                .small()
                .color(palette.text_muted),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_enabled(
                    !modals.backup_in_progress,
                    egui::TextEdit::singleline(&mut modals.backup_path_input)
                        .hint_text("/path/to/horizon-export-....zip")
                        .desired_width(370.0),
                );
                if ui
                    .add_enabled(!modals.backup_in_progress, egui::Button::new("📂 Browse..."))
                    .clicked()
                {
                    actions.push(ModalAction::PickBackupFile);
                }
                if ui
                    .add_enabled(
                        !modals.backup_in_progress && !modals.backup_path_input.trim().is_empty(),
                        egui::Button::new("Inspect"),
                    )
                    .clicked()
                {
                    let p = PathBuf::from(modals.backup_path_input.trim());
                    actions.push(ModalAction::InspectBackup(p));
                }
            });

            if let Some(err) = &modals.backup_error {
                ui.add_space(6.0);
                ui.colored_label(palette.danger, err);
            }

            if modals.backup_in_progress {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Importing Horizon backup archive...");
                });
                return;
            }

            if let Some(rep) = &modals.backup_report {
                ui.add_space(8.0);
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .inner_margin(egui::Margin::same(10))
                    .corner_radius(6.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new("✓ Backup Import Complete!").strong().color(palette.success));
                        ui.label(format!("Characters imported: {}", rep.characters_imported));
                        ui.label(format!(
                            "Log conversations imported: {} ({} total messages)",
                            rep.log_conversations_imported, rep.log_messages_imported
                        ));
                        ui.label(format!("Character settings files imported: {}", rep.settings_updated));
                        if rep.general_settings_imported {
                            ui.label("General / global settings updated.");
                        }
                        if !rep.warnings.is_empty() {
                            ui.add_space(4.0);
                            ui.label(RichText::new(format!("Warnings ({}):", rep.warnings.len())).small().color(palette.warning));
                            for w in rep.warnings.iter().take(5) {
                                ui.label(RichText::new(w).small().color(palette.text_muted));
                            }
                        }
                        ui.add_space(6.0);
                        if ui.button("📜 Open Log Viewer").clicked() {
                            modals.log_loaded_key.clear();
                            modals.log_char.clear();
                            modals.log_conv_key.clear();
                            modals.active = ActiveModal::LogViewer;
                        }
                    });
            }

            if let (Some(insp), Some(opts)) = (&modals.backup_inspection, &mut modals.backup_options) {
                ui.separator();
                if let Some(m) = &insp.manifest {
                    ui.label(
                        RichText::new(format!(
                            "Horizon Backup v{} • Created {} • {} files in archive",
                            m.version, m.created_at, insp.total_entries
                        ))
                        .small()
                        .color(palette.text_muted),
                    );
                } else {
                    ui.label(
                        RichText::new(format!(
                            "Legacy Horizon Backup (no manifest) • {} files in archive",
                            insp.total_entries
                        ))
                        .small()
                        .color(palette.text_muted),
                    );
                }
                ui.add_space(6.0);

                ui.label(RichText::new("Data Categories to Import:").strong());
                ui.horizontal_wrapped(|ui| {
                    if insp.has_general_settings || insp.has_global_char_settings {
                        ui.checkbox(&mut opts.include_general_settings, "General / Global Settings");
                    }
                    if insp.characters.iter().any(|c| c.has_logs) {
                        ui.checkbox(&mut opts.include_logs, "Chat Logs");
                    }
                    if insp.characters.iter().any(|c| c.has_pinned) {
                        ui.checkbox(&mut opts.include_pinned, "Pinned Channels & PMs");
                    }
                    if insp.characters.iter().any(|c| c.has_ads) {
                        ui.checkbox(&mut opts.include_ads, "Ad Center Ads");
                    }
                    if insp.characters.iter().any(|c| c.has_eicons) {
                        ui.checkbox(&mut opts.include_eicons, "Favorite EIcons");
                    }
                    if insp.characters.iter().any(|c| c.has_recents) {
                        ui.checkbox(&mut opts.include_recents, "Recent Conversations");
                    }
                    if insp.characters.iter().any(|c| c.has_hidden) {
                        ui.checkbox(&mut opts.include_hidden, "Hidden Users");
                    }
                    if insp.characters.iter().any(|c| c.has_settings) {
                        ui.checkbox(&mut opts.include_character_settings, "Character Settings & Groups");
                    }
                });

                if opts.include_logs {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Existing logs:").small());
                        ui.radio_value(
                            &mut opts.merge_logs,
                            true,
                            "Merge & deduplicate chronologically (Recommended)",
                        );
                        ui.radio_value(&mut opts.merge_logs, false, "Overwrite existing");
                    });
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Characters ({}):", insp.characters.len())).strong());
                    if ui.small_button("Select All").clicked() {
                        opts.selected_characters =
                            insp.characters.iter().map(|c| c.name.clone()).collect();
                    }
                    if ui.small_button("Select None").clicked() {
                        opts.selected_characters.clear();
                    }
                });

                ScrollArea::vertical().max_height(170.0).show(ui, |ui| {
                    for ch in &insp.characters {
                        let mut sel = opts.selected_characters.contains(&ch.name);
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut sel, RichText::new(&ch.name).strong()).changed() {
                                if sel {
                                    opts.selected_characters.insert(ch.name.clone());
                                } else {
                                    opts.selected_characters.remove(&ch.name);
                                }
                            }
                            let mut badges = Vec::new();
                            if ch.has_logs {
                                badges.push(format!("Logs ({})", ch.log_file_count));
                            }
                            if ch.has_pinned {
                                badges.push("Pinned".into());
                            }
                            if ch.has_ads {
                                badges.push("Ads".into());
                            }
                            if ch.has_eicons {
                                badges.push("EIcons".into());
                            }
                            if ch.has_settings {
                                badges.push("Settings".into());
                            }
                            ui.label(
                                RichText::new(badges.join(" • "))
                                    .small()
                                    .color(palette.text_muted),
                            );
                        });
                    }
                });

                ui.separator();
                let can_run = !opts.selected_characters.is_empty() || opts.include_general_settings;
                if ui
                    .add_enabled(
                        can_run,
                        egui::Button::new(RichText::new("📦 Start Import").strong().color(Color32::WHITE))
                            .fill(palette.accent),
                    )
                    .clicked()
                {
                    actions.push(ModalAction::RunBackupImport {
                        path: insp.zip_path.clone(),
                        options: opts.clone(),
                    });
                }
            }
        });

    if !open {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_kink_card(
    ui: &mut egui::Ui,
    key: &str,
    name: &str,
    desc: &str,
    is_custom: bool,
    expand_all: bool,
    toggled_set: &mut HashSet<String>,
    palette: &ThemePalette,
) {
    // When expand_all is false, toggled_set holds expanded keys.
    // When expand_all is true, toggled_set holds individually collapsed keys.
    let is_expanded = if expand_all {
        !toggled_set.contains(key)
    } else {
        toggled_set.contains(key)
    };
    let has_desc = !desc.trim().is_empty();

    let border_col = if is_custom {
        Color32::from_rgba_unmultiplied(0xf2, 0xcd, 0x00, 0x77)
    } else {
        palette.border
    };
    let name_col = if is_custom {
        Color32::from_rgb(0xf2, 0xcd, 0x00)
    } else {
        palette.text_primary
    };

    let resp = egui::Frame::new()
        .fill(palette.panel_bg)
        .stroke(egui::Stroke::new(1.0_f32, border_col))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let arrow = if !has_desc {
                ""
            } else if is_expanded {
                "▾ "
            } else {
                "▸ "
            };
            let star = if is_custom { "★ " } else { "" };
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{arrow}{star}{name}"))
                        .strong()
                        .color(name_col),
                )
                .wrap(),
            );
            if is_expanded && has_desc {
                ui.add_space(3.0);
                ui.separator();
                ui.add_space(2.0);
                ui.add(
                    egui::Label::new(RichText::new(desc).small().color(palette.text_muted))
                        .wrap(),
                );
            }
        })
        .response
        .interact(egui::Sense::click());

    if has_desc && resp.clicked() {
        if toggled_set.contains(key) {
            toggled_set.remove(key);
        } else {
            toggled_set.insert(key.to_string());
        }
    }
    ui.add_space(4.0);
}

fn show_conversation_settings(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let conv_key = sess.selected_key.clone();
    let conv_name = sess.active_conversation().name.clone();
    let is_channel = sess.active_conversation().kind == ConversationKind::Channel;

    let mut cur = sess
        .char_settings
        .conversation_settings
        .get(&conv_key)
        .cloned()
        .unwrap_or_default();

    if modals.conv_settings_key != conv_key {
        modals.conv_settings_key = conv_key.clone();
        modals.conv_settings_hl_words = cur.highlight_words.join(", ");
        modals.conv_settings_hl_users = cur.highlight_users.join(", ");
    }

    let mut open = true;
    let mut dirty = false;
    let mut done_clicked = false;
    let mut reset_clicked = false;

    show_centered_modal(
        ctx,
        "conversation_settings",
        format!("Conversation Settings — {conv_name}"),
        [500.0, if is_channel { 480.0 } else { 300.0 }],
        palette,
        &mut open,
        |ui| {
            // Mute
            ui.horizontal(|ui| {
                if ui
                    .checkbox(&mut cur.muted, RichText::new("Mute conversation").strong())
                    .changed()
                {
                    dirty = true;
                }
            });
            ui.label(
                RichText::new("Silence notifications and unread indicators for this conversation.")
                    .small()
                    .color(palette.text_muted),
            );
            ui.add_space(6.0);

            // Logging override
            ui.horizontal(|ui| {
                ui.label(RichText::new("Log messages:").strong());
                if ui
                    .selectable_value(&mut cur.log_messages, TriState::Default, "Default")
                    .changed()
                {
                    dirty = true;
                }
                if ui
                    .selectable_value(&mut cur.log_messages, TriState::True, "Always")
                    .changed()
                {
                    dirty = true;
                }
                if ui
                    .selectable_value(&mut cur.log_messages, TriState::False, "Never")
                    .changed()
                {
                    dirty = true;
                }
            });
            ui.label(
                RichText::new("Override global logging settings for this conversation.")
                    .small()
                    .color(palette.text_muted),
            );
            ui.add_space(6.0);

            // Notification override
            ui.horizontal(|ui| {
                ui.label(RichText::new("Notifications:").strong());
                if ui
                    .selectable_value(&mut cur.notify, TriState::Default, "Default")
                    .changed()
                {
                    dirty = true;
                }
                if ui
                    .selectable_value(&mut cur.notify, TriState::True, "Always")
                    .changed()
                {
                    dirty = true;
                }
                if ui
                    .selectable_value(&mut cur.notify, TriState::False, "Never")
                    .changed()
                {
                    dirty = true;
                }
            });
            ui.label(
                RichText::new(if is_channel {
                    "Always: notify on every message. Never: disable notifications even on mentions."
                } else {
                    "Override desktop & sound notification behavior for this DM."
                })
                .small()
                .color(palette.text_muted),
            );

            if is_channel {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Join / leave messages:").strong());
                    if ui
                        .selectable_value(&mut cur.join_messages, TriState::Default, "Default")
                        .changed()
                    {
                        dirty = true;
                    }
                    if ui
                        .selectable_value(&mut cur.join_messages, TriState::True, "Show")
                        .changed()
                    {
                        dirty = true;
                    }
                    if ui
                        .selectable_value(&mut cur.join_messages, TriState::False, "Hide")
                        .changed()
                    {
                        dirty = true;
                    }
                });
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label(RichText::new("Highlight own name:").strong());
                    if ui
                        .selectable_value(&mut cur.highlight, TriState::Default, "Default")
                        .changed()
                    {
                        dirty = true;
                    }
                    if ui
                        .selectable_value(&mut cur.highlight, TriState::True, "Yes")
                        .changed()
                    {
                        dirty = true;
                    }
                    if ui
                        .selectable_value(&mut cur.highlight, TriState::False, "No")
                        .changed()
                    {
                        dirty = true;
                    }
                });
                ui.add_space(4.0);

                if ui
                    .checkbox(&mut cur.default_highlights, "Use global highlight words")
                    .changed()
                {
                    dirty = true;
                }
                ui.add_space(4.0);

                ui.label("Channel highlight words (comma-separated):");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut modals.conv_settings_hl_words)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    cur.highlight_words = modals
                        .conv_settings_hl_words
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    dirty = true;
                }

                ui.label("Channel highlight users (comma-separated):");
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut modals.conv_settings_hl_users)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    cur.highlight_users = modals
                        .conv_settings_hl_users
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    dirty = true;
                }
            }

            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("✓ Done").clicked() {
                    done_clicked = true;
                }
                if ui.button("Reset to Defaults").clicked() {
                    reset_clicked = true;
                }
            });
        });

    if reset_clicked {
        let mut defaults = ConversationSettings::default();
        defaults.ad_settings = cur.ad_settings;
        cur = defaults;
        modals.conv_settings_hl_words.clear();
        modals.conv_settings_hl_users.clear();
        dirty = true;
    }

    if dirty {
        sess.char_settings
            .conversation_settings
            .insert(conv_key, cur);
        sess.save_char_settings();
    }

    if !open || done_clicked {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn show_user_ads(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let target = modals.user_ads_target.clone();
    let ads = sess.ads_by_character(&target).to_vec();
    let mut jump_to_chan: Option<String> = None;
    let mut open = true;

    show_centered_modal(
        ctx,
        "user_ads",
        format!("RP Ads by {target}"),
        [660.0, 500.0],
        palette,
        &mut open,
        |ui| {
            if ads.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "No RP ads have been seen from {target} in your joined channels this session."
                    ))
                    .color(palette.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(format!(
                        "{} ad{} seen this session (newest first):",
                        ads.len(),
                        if ads.len() == 1 { "" } else { "s" }
                    ))
                    .small()
                    .color(palette.text_muted),
                );
                ui.separator();
                let parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
                ScrollArea::vertical().show(ui, |ui| {
                    for (idx, ad) in ads.iter().enumerate() {
                        let ts = ad
                            .time
                            .with_timezone(&Local)
                            .format("%H:%M:%S")
                            .to_string();
                        egui::Frame::new()
                            .fill(palette.ad_bg)
                            .stroke(egui::Stroke::new(1.0_f32, palette.border))
                            .corner_radius(5.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    if ui
                                        .link(
                                            RichText::new(&ad.channel_name)
                                                .strong()
                                                .color(palette.accent_hover),
                                        )
                                        .on_hover_text("Jump to channel")
                                        .clicked()
                                    {
                                        jump_to_chan = Some(ad.channel_id.clone());
                                    }
                                    ui.label(
                                        RichText::new(format!("• {ts}"))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                });
                                ui.add_space(4.0);
                                let nodes = parser.parse(&ad.text);
                                let scope = format!("uad:{target}:{idx}");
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
                                    hover_preview_links: true,
                                    inlines: None,
                                    underline_users: true,
                                };
                                if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                    match act {
                                        BBCodeAction::LeftClickUser(u) => {
                                            actions.push(ModalAction::OpenProfile(u));
                                        }
                                        BBCodeAction::RightClickUser(u) => {
                                            actions.push(ModalAction::OpenUserMenu(u));
                                        }
                                        BBCodeAction::JoinChannel(cid) => {
                                            actions.push(ModalAction::JoinChannel(cid));
                                        }
                                        BBCodeAction::OpenUrl(url) => {
                                            actions.push(ModalAction::OpenUrl(url));
                                        }
                                    }
                                }
                            });
                        ui.add_space(6.0);
                    }
                });
            }
        });

    if let Some(cid) = jump_to_chan {
        let key = channel_conv_key(&cid);
        sess.select_conversation(&key);
        modals.active = ActiveModal::None;
        return;
    }

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_shared_channels(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let target = modals.shared_channels_target.clone();
    let shared = sess.shared_channels_with(&target);
    let mut jump_to_chan: Option<String> = None;
    let mut open = true;

    show_centered_modal(
        ctx,
        "shared_channels",
        format!("Shared Channels with {target}"),
        [440.0, 380.0],
        palette,
        &mut open,
        |ui| {
            if shared.is_empty() {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!(
                        "You do not currently share any joined channels with {target}."
                    ))
                    .color(palette.text_muted),
                );
            } else {
                ui.label(
                    RichText::new(format!(
                        "Sharing {} channel{}:",
                        shared.len(),
                        if shared.len() == 1 { "" } else { "s" }
                    ))
                    .small()
                    .color(palette.text_muted),
                );
                ui.separator();
                ScrollArea::vertical().show(ui, |ui| {
                    for (cid, name, count) in shared {
                        let icon = if cid.starts_with("adh-") { "#" } else { "★" };
                        let btn = egui::Button::new(format!("{icon} {name}  ({count})"))
                            .min_size(Vec2::new(ui.available_width(), 28.0));
                        if ui.add(btn).clicked() {
                            jump_to_chan = Some(cid);
                        }
                    }
                });
            }
        });

    if let Some(cid) = jump_to_chan {
        let key = channel_conv_key(&cid);
        sess.select_conversation(&key);
        modals.active = ActiveModal::None;
        return;
    }

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn show_user_memo(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    palette: &ThemePalette,
    memos: &HashMap<String, (u64, String)>,
    loading_memos: &HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let target = modals.memo_target.clone();
    let low = target.to_lowercase();
    let cached = memos.get(&low).cloned();
    let is_loading = loading_memos.contains(&low);

    if cached.is_none() && !is_loading && modals.memo_error.is_none() && !target.is_empty() {
        actions.push(ModalAction::FetchMemo(target.clone()));
    }

    if let Some((_, ref note)) = cached {
        if modals.memo_loaded_for != low {
            modals.memo_draft = note.clone();
            modals.memo_loaded_for = low.clone();
        }
    }

    let mut open = true;
    let mut close_now = false;

    show_centered_modal(
        ctx,
        "user_memo",
        format!("Memo — {target}"),
        [480.0, 300.0],
        palette,
        &mut open,
        |ui| {
            if let Some((target_id, _)) = cached {
                ui.label(
                    RichText::new("Private F-List memo (synced to your account):")
                        .small()
                        .color(palette.text_muted),
                );
                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::multiline(&mut modals.memo_draft)
                        .desired_rows(7)
                        .desired_width(f32::INFINITY)
                        .hint_text("Write a note about this character..."),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("💾 Save Memo").clicked() {
                        actions.push(ModalAction::SaveMemo {
                            target_name: target.clone(),
                            target_id,
                            note: modals.memo_draft.clone(),
                        });
                        close_now = true;
                    }
                    if !modals.memo_draft.is_empty() && ui.button("Clear").clicked() {
                        modals.memo_draft.clear();
                    }
                    if ui.button("Cancel").clicked() {
                        close_now = true;
                    }
                });
            } else if let Some(err) = modals.memo_error.clone() {
                ui.colored_label(palette.danger, format!("Failed to load memo: {err}"));
                ui.add_space(6.0);
                if ui.button("Retry").clicked() {
                    modals.memo_error = None;
                    actions.push(ModalAction::FetchMemo(target.clone()));
                }
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Loading memo for {target}..."));
                });
            }
        });

    if !open || close_now {
        modals.active = ActiveModal::None;
    }
}

fn show_recent_conversations(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) {
    let mut open = true;
    let mut open_pm: Option<String> = None;
    let mut open_chan: Option<String> = None;
    let mut remove_pm: Option<String> = None;
    let mut remove_chan: Option<String> = None;

    let recent_pms = sess.char_settings.recent_private.clone();
    let recent_chans = sess.char_settings.recent_channels.clone();

    show_centered_modal(
        ctx,
        "recent_conversations",
        "Recent Conversations",
        [520.0, 480.0],
        palette,
        &mut open,
        |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut modals.recent_tab,
                    0,
                    format!("Private Messages ({})", recent_pms.len()),
                );
                ui.selectable_value(
                    &mut modals.recent_tab,
                    1,
                    format!("Channels ({})", recent_chans.len()),
                );
            });
            ui.add_space(4.0);
            ui.add(
                egui::TextEdit::singleline(&mut modals.recent_filter)
                    .hint_text("Filter recent conversations...")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(6.0);

            let q = modals.recent_filter.to_lowercase();
            let list_h = ui.available_height().max(120.0);
            ScrollArea::vertical()
                .id_salt(("recent_conv_scroll", modals.recent_tab))
                .max_height(list_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if modals.recent_tab == 0 {
                        let filtered: Vec<&String> = recent_pms
                            .iter()
                            .filter(|n| q.is_empty() || n.to_lowercase().contains(&q))
                            .collect();
                        if filtered.is_empty() {
                            ui.label(
                                RichText::new("No recent private conversations yet.")
                                    .italics()
                                    .color(palette.text_muted),
                            );
                        } else {
                            for name in filtered {
                                let ch_opt = sess.get_character(name);
                                let st = ch_opt.map(|c| c.status).unwrap_or(Status::Offline);
                                let name_col = if let Some(cc) =
                                    images.effective_name_color_override(name)
                                {
                                    palette.character_name_color(
                                        Gender::None,
                                        Some(cc),
                                        general.colorblind_mode,
                                        general.show_horizon_name_colors,
                                    )
                                } else {
                                    ch_opt
                                        .map(|c| {
                                            palette.gender_color(
                                                c.effective_gender(),
                                                general.colorblind_mode,
                                            )
                                        })
                                        .unwrap_or(palette.text_primary)
                                };
                                let already_open = sess
                                    .private_convs
                                    .iter()
                                    .any(|c| c.key == name.to_lowercase());

                                egui::Frame::new()
                                    .fill(palette.panel_bg)
                                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            if general.show_avatars {
                                                if let Some((tex, sz)) =
                                                    images.get_or_load_avatar(ui.ctx(), name)
                                                {
                                                    add_avatar_image(
                                                        ui,
                                                        &tex,
                                                        sz,
                                                        30.0,
                                                        5.0,
                                                        egui::Sense::hover(),
                                                    );
                                                }
                                            }
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 1.0;
                                                ui.label(
                                                    RichText::new(name)
                                                        .strong()
                                                        .color(name_col),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "{} {}",
                                                        status_glyph(st),
                                                        st.display_name()
                                                    ))
                                                    .small()
                                                    .color(palette.status_color(st)),
                                                );
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text("Remove from recent list")
                                                        .clicked()
                                                    {
                                                        remove_pm = Some(name.clone());
                                                    }
                                                    let lbl = if already_open {
                                                        "Switch to"
                                                    } else {
                                                        "Open PM"
                                                    };
                                                    if ui.button(lbl).clicked() {
                                                        open_pm = Some(name.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    } else {
                        let filtered: Vec<&(String, String)> = recent_chans
                            .iter()
                            .filter(|(id, title)| {
                                q.is_empty()
                                    || title.to_lowercase().contains(&q)
                                    || id.to_lowercase().contains(&q)
                            })
                            .collect();
                        if filtered.is_empty() {
                            ui.label(
                                RichText::new("No recent channels yet.")
                                    .italics()
                                    .color(palette.text_muted),
                            );
                        } else {
                            for (cid, title) in filtered {
                                let icon = if cid.starts_with("adh-") { "#" } else { "★" };
                                let key = channel_conv_key(cid);
                                let already_joined =
                                    sess.channel_convs.iter().any(|c| c.key == key);

                                egui::Frame::new()
                                    .fill(palette.panel_bg)
                                    .stroke(egui::Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("{icon} {title}"))
                                                    .strong()
                                                    .color(palette.text_primary),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .small_button("×")
                                                        .on_hover_text("Remove from recent list")
                                                        .clicked()
                                                    {
                                                        remove_chan = Some(cid.clone());
                                                    }
                                                    let lbl = if already_joined {
                                                        "Switch to"
                                                    } else {
                                                        "Join"
                                                    };
                                                    if ui.button(lbl).clicked() {
                                                        open_chan = Some(cid.clone());
                                                    }
                                                },
                                            );
                                        });
                                    });
                                ui.add_space(4.0);
                            }
                        }
                    }
                });
        },
    );

    if let Some(name) = remove_pm {
        sess.char_settings
            .recent_private
            .retain(|n| !n.eq_ignore_ascii_case(&name));
        sess.save_char_settings();
    }
    if let Some(cid) = remove_chan {
        sess.char_settings
            .recent_channels
            .retain(|(id, _)| !id.eq_ignore_ascii_case(&cid));
        sess.save_char_settings();
    }
    if let Some(name) = open_pm {
        let key = sess.ensure_private_conversation(&name);
        sess.select_conversation(&key);
        modals.active = ActiveModal::None;
        return;
    }
    if let Some(cid) = open_chan {
        let key = channel_conv_key(&cid);
        if sess.channel_convs.iter().any(|c| c.key == key) {
            sess.select_conversation(&key);
        } else {
            sess.send_protocol(ClientCommand::Jch { channel: cid });
        }
        modals.active = ActiveModal::None;
        return;
    }
    if !open {
        modals.active = ActiveModal::None;
    }
}
