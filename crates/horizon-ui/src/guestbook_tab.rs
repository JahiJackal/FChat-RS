//! Profile Guestbook tab (`profile_tab == 3`), modeled after Horizon's `guestbook.vue`.

use crate::bbcode_render::{render_bbcode, BBCodeAction, BBCodeRenderCtx};
use crate::hover_card::check_character_hover;
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::ModalAction;
use crate::theme::ThemePalette;
use chrono::{Local, TimeZone};
use egui::{RichText, Sense, Stroke, Vec2};
use fchat_bbcode::BBCodeParser;
use fchat_core::ChatSession;
use fchat_protocol::{CharacterProfile, Gender, GuestbookPage};
use fchat_storage::GeneralSettings;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct ProfileGuestbookState {
    pub character_id: u64,
    pub page: u32,
    pub loading: bool,
    pub loaded_for: Option<(u64, u32)>,
    pub data: Option<GuestbookPage>,
    pub error: Option<String>,
}

impl ProfileGuestbookState {
    pub fn reset_for_character(&mut self, character_id: u64) {
        if self.character_id != character_id {
            self.character_id = character_id;
            self.page = 0;
            self.loading = false;
            self.loaded_for = None;
            self.data = None;
            self.error = None;
        }
    }

    pub fn invalidate(&mut self) {
        self.loaded_for = None;
        self.error = None;
    }
}

fn format_gb_date(ts: Option<i64>) -> String {
    let Some(secs) = ts.filter(|&t| t > 0) else {
        return String::new();
    };
    Local
        .timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%b %-d, %Y at %H:%M").to_string())
        .unwrap_or_default()
}

fn push_gb_bbcode_action(act: BBCodeAction, actions: &mut Vec<ModalAction>) {
    match act {
        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
        BBCodeAction::JoinChannel(c) => actions.push(ModalAction::JoinChannel(c)),
        BBCodeAction::OpenUrl(u) => actions.push(ModalAction::OpenUrl(u)),
        BBCodeAction::OpenMediaLightbox(u) => actions.push(ModalAction::OpenMediaLightbox(u)),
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

fn render_pager(
    ui: &mut egui::Ui,
    state: &mut ProfileGuestbookState,
    character_id: u64,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let has_prev = state.page > 0;
    let has_next = state.data.as_ref().map(|d| d.next_page).unwrap_or(false);

    ui.horizontal(|ui| {
        if ui
            .add_enabled(has_prev && !state.loading, egui::Button::new("◀ Previous"))
            .clicked()
        {
            state.page = state.page.saturating_sub(1);
            state.loaded_for = None;
            state.error = None;
            state.loading = true;
            actions.push(ModalAction::FetchGuestbook {
                character_id,
                page: state.page,
            });
        }
        ui.label(
            RichText::new(format!("Page {}", state.page + 1))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        if ui
            .add_enabled(has_next && !state.loading, egui::Button::new("Next ▶"))
            .clicked()
        {
            state.page = state.page.saturating_add(1);
            state.loaded_for = None;
            state.error = None;
            state.loading = true;
            actions.push(ModalAction::FetchGuestbook {
                character_id,
                page: state.page,
            });
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!state.loading, egui::Button::new("↻ Refresh"))
                .clicked()
            {
                state.loaded_for = None;
                state.error = None;
                state.loading = true;
                actions.push(ModalAction::FetchGuestbook {
                    character_id,
                    page: state.page,
                });
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_guestbook_tab(
    ui: &mut egui::Ui,
    prof: &CharacterProfile,
    state: &mut ProfileGuestbookState,
    session: Option<&ChatSession>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    state.reset_for_character(prof.id);

    // Lazily fetch the current page when entering the Guestbook tab
    if prof.id > 0
        && state.loaded_for != Some((prof.id, state.page))
        && !state.loading
        && state.error.is_none()
    {
        state.loading = true;
        actions.push(ModalAction::FetchGuestbook {
            character_id: prof.id,
            page: state.page,
        });
    }

    render_pager(ui, state, prof.id, palette, actions);
    ui.add_space(6.0);

    if state.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Loading guestbook posts...").color(palette.text_muted),
            );
        });
        return;
    }

    if let Some(err) = &state.error {
        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.danger))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(err).color(palette.danger));
            });
        return;
    }

    let Some(gb) = state.data.clone() else {
        return;
    };

    if gb.posts.is_empty() {
        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("No guestbook posts yet.")
                        .italics()
                        .color(palette.text_muted),
                );
            });
        return;
    }

    let parser = BBCodeParser::standard();
    let empty_chars = HashMap::new();
    let chars_guard = session.map(|s| s.characters_read());
    let chars_ref = chars_guard.as_deref().unwrap_or(&empty_chars);

    for post in &gb.posts {
        let poster_name = if post.character.name.is_empty() {
            "Unknown".to_string()
        } else {
            post.character.name.clone()
        };
        let poster_col = if let Some(cc) = images.effective_name_color_override(&poster_name) {
            palette.character_name_color(
                Gender::None,
                Some(cc),
                general.colorblind_mode,
                general.show_horizon_name_colors,
            )
        } else {
            chars_ref
                .get(&poster_name.to_lowercase())
                .map(|c| palette.gender_color(c.effective_gender(), general.colorblind_mode))
                .unwrap_or(palette.text_primary)
        };

        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(7.0)
            .inner_margin(egui::Margin::same(12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                // Header: Avatar + Poster Name + Timestamp + Private/Unapproved badges
                ui.horizontal_top(|ui| {
                    if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), &poster_name) {
                        let resp = add_avatar_image(ui, &tex, sz, 40.0, 5.0, Sense::click());
                        check_character_hover(ui, &resp, &poster_name);
                        if resp.clicked() {
                            actions.push(ModalAction::OpenProfile(poster_name.clone()));
                        } else if resp.secondary_clicked() {
                            actions.push(ModalAction::OpenUserMenu(poster_name.clone()));
                        }
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
                        ui.painter().rect_filled(rect, 5.0, palette.sidebar_bg);
                    }

                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            let poster_vanished = general.is_vanished(&poster_name);
                            let poster_display_col = if poster_vanished {
                                palette.vanished_name_color()
                            } else {
                                poster_col
                            };
                            let name_resp = ui.add(
                                egui::Label::new(crate::theme::character_name_layout_job(
                                    "",
                                    &poster_name,
                                    "",
                                    poster_vanished,
                                    general.character_prefix(&poster_name),
                                    poster_display_col,
                                    general.font_size + 1.0,
                                    true,
                                    false,
                                ))
                                .selectable(false)
                                .sense(Sense::click()),
                            );
                            check_character_hover(ui, &name_resp, &poster_name);
                            if name_resp.clicked() {
                                actions.push(ModalAction::OpenProfile(poster_name.clone()));
                            } else if name_resp.secondary_clicked() {
                                actions.push(ModalAction::OpenUserMenu(poster_name.clone()));
                            }

                            let date_str = format_gb_date(post.posted_at);
                            if !date_str.is_empty() {
                                ui.label(
                                    RichText::new(format!("posted {date_str}"))
                                        .small()
                                        .color(palette.text_muted),
                                );
                            }
                            if post.private {
                                ui.label(
                                    RichText::new("(Private)")
                                        .small()
                                        .strong()
                                        .color(palette.warning),
                                );
                            }
                            if !post.approved {
                                ui.label(
                                    RichText::new("(Unapproved)")
                                        .small()
                                        .strong()
                                        .color(palette.danger),
                                );
                            }
                        });
                    });
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                // Post BBCode body
                let nodes = parser.parse(&post.message);
                let scope = format!("gb:{}:{}", prof.id, post.id);
                let mut rctx = BBCodeRenderCtx {
                    palette,
                    colorblind: general.colorblind_mode,
                    show_gender_markers: general.show_gender_markers,
                    animated_eicons: general.animated_eicons,
                    base_font_size: general.font_size,
                    characters: chars_ref,
                    images,
                    revealed_spoilers,
                    scope_id: &scope,
                    hover_preview_links: true,
                    inlines: Some(&prof.inlines),
                    underline_users: true,
                    pinned_eicons: &general.pinned_eicons,
                    char_pinned_eicons: session
                        .map(|s| s.char_settings.favorite_eicons.as_slice())
                        .unwrap_or(&[]),
                };
                if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                    push_gb_bbcode_action(act, actions);
                }

                // Optional character owner's reply card
                if let Some(reply_text) = &post.reply {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, palette.accent))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("↳ {} replied", prof.name))
                                        .small()
                                        .strong()
                                        .color(palette.accent_hover),
                                );
                                let rep_date = format_gb_date(post.replied_at);
                                if !rep_date.is_empty() {
                                    ui.label(
                                        RichText::new(rep_date)
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                            });
                            ui.add_space(3.0);
                            let rep_nodes = parser.parse(reply_text);
                            let rep_scope = format!("gb:{}:{}:reply", prof.id, post.id);
                            let mut rep_rctx = BBCodeRenderCtx {
                                palette,
                                colorblind: general.colorblind_mode,
                                show_gender_markers: general.show_gender_markers,
                                animated_eicons: general.animated_eicons,
                                base_font_size: general.font_size * 0.95,
                                characters: chars_ref,
                                images,
                                revealed_spoilers,
                                scope_id: &rep_scope,
                                hover_preview_links: true,
                                inlines: Some(&prof.inlines),
                                underline_users: true,
                                pinned_eicons: &general.pinned_eicons,
                    char_pinned_eicons: session
                        .map(|s| s.char_settings.favorite_eicons.as_slice())
                        .unwrap_or(&[]),
                            };
                            if let Some(act) = render_bbcode(ui, &rep_nodes, &mut rep_rctx) {
                                push_gb_bbcode_action(act, actions);
                            }
                        });
                }
            });
        ui.add_space(8.0);
    }

    if gb.posts.len() >= 3 || gb.next_page || state.page > 0 {
        render_pager(ui, state, prof.id, palette, actions);
    }
}
