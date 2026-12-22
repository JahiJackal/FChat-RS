//! Character Search modal: filterable search categories, search history, and friends-style results.

use crate::bbcode_render::{render_bbcode, BBCodeAction, BBCodeRenderCtx};
use crate::fonts::bold_font_family;
use crate::hover_card::check_character_hover;
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::{gender_marker, status_glyph, ThemePalette};
use egui::{Color32, RichText, ScrollArea, Vec2};
use fchat_bbcode::BBCodeParser;
use fchat_core::ChatSession;
use fchat_protocol::{ClientCommand, FksRequest, Gender, MappingList, Status};
use fchat_storage::{GeneralSettings, SavedSearch};
use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub fn show_character_search(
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
                render_search_filters_view(ui, modals, sess, general, mappings, palette, body_h);
            } else {
                render_search_results_view(
                    ui,
                    modals,
                    sess,
                    general,
                    palette,
                    images,
                    revealed_spoilers,
                    actions,
                    body_h,
                );
            }
        },
    );
    if !open {
        modals.active = ActiveModal::None;
    }
}

fn render_search_filters_view(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &mut GeneralSettings,
    mappings: Option<&MappingList>,
    palette: &ThemePalette,
    body_h: f32,
) {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Close").clicked() {
                            modals.search_show_history = false;
                        }
                    });
                });
                ui.add_space(4.0);
                if general.search_history.is_empty() {
                    ui.label(
                        RichText::new(
                            "No saved searches yet. Run a search to save it to history.",
                        )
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
                            for (idx, entry) in general.search_history.iter().enumerate() {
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
                            modals.search_orientations = saved.orientations.into_iter().collect();
                            modals.search_languages = saved.languages.into_iter().collect();
                            modals.search_furryprefs = saved.furryprefs.into_iter().collect();
                            modals.search_roles = saved.roles.into_iter().collect();
                            modals.search_positions = saved.positions.into_iter().collect();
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

    // Reserve scrollbar width explicitly so filter cards and right-side "Show all" buttons never clip
    let scroll_reserve = ui.spacing().scroll.bar_width
        + ui.spacing().scroll.bar_inner_margin
        + ui.spacing().scroll.bar_outer_margin
        + 6.0;
    let card_list_w = (ui.available_width() - scroll_reserve).max(320.0);

    // Single-column vertical list of search filter categories (options hidden until searched)
    let list_h = (body_h - 62.0).max(240.0);
    ScrollArea::vertical()
        .id_salt("search_filters_scroll")
        .max_height(list_h)
        .show(ui, |ui| {
            ui.set_width(card_list_w);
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
                                RichText::new(format!("{name} ×")).color(palette.accent_hover),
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
                kinks: modals
                    .search_selected_kinks
                    .iter()
                    .map(|(id, _)| *id)
                    .collect(),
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
}

#[allow(clippy::too_many_arguments)]
fn render_search_results_view(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
    body_h: f32,
) {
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
    let chars = sess.characters_read();
    for name in &sess.search_results {
        if general.is_vanished(name) {
            continue;
        }
        let ch = chars.get(&name.to_lowercase());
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
    let bb_parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());

    let scroll_reserve = ui.spacing().scroll.bar_width
        + ui.spacing().scroll.bar_inner_margin
        + ui.spacing().scroll.bar_outer_margin
        + 6.0;
    let results_w = (ui.available_width() - scroll_reserve).max(320.0);

    ScrollArea::vertical()
        .id_salt("search_results_scroll")
        .max_height((body_h - 32.0).max(260.0))
        .show(ui, |ui| {
            ui.set_width(results_w);

            if !sess.search_in_progress && looking_results.is_empty() && other_results.is_empty() {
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
                    RichText::new(format!("LOOKING FOR RP ({})", looking_results.len()))
                        .small()
                        .strong()
                        .color(palette.status_color(Status::Looking)),
                );
                ui.add_space(4.0);

                for name in &looking_results {
                    let ch = chars.get(&name.to_lowercase());
                    let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
                    let status_txt = ch.map(|c| c.status_text.as_str()).unwrap_or("");
                    let is_friend = sess.is_character_friend(name)
                        || ch.map(|c| c.is_friend).unwrap_or(false);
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
                                        ui.painter().rect_filled(av_rect, 6.0, palette.body_bg);
                                    }
                                    let dot_center =
                                        egui::pos2(av_rect.max.x - 3.5, av_rect.max.y - 3.5);
                                    ui.painter().circle_filled(dot_center, 6.0, palette.panel_bg);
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
                                                crate::theme::character_name_layout_job(
                                                    &g_mark,
                                                    name,
                                                    "",
                                                    false,
                                                    general.character_prefix(name),
                                                    name_col,
                                                    (general.font_size + 1.0).max(14.0),
                                                    true,
                                                    false,
                                                ),
                                            )
                                            .sense(egui::Sense::click()),
                                        );
                                        if nr.clicked() {
                                            actions.push(ModalAction::OpenProfile(name.clone()));
                                        } else if nr.secondary_clicked() {
                                            actions.push(ModalAction::OpenUserMenu(name.clone()));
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
                                            egui::Layout::right_to_left(egui::Align::Center),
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
                                            show_gender_markers: general.show_gender_markers,
                                            animated_eicons: general.animated_eicons,
                                            base_font_size: (general.font_size * 0.90).max(11.5),
                                            characters: &chars,
                                            images,
                                            revealed_spoilers,
                                            scope_id: &scope,
                                            hover_preview_links: true,
                                            inlines: None,
                                            underline_users: false,
                                            pinned_eicons: &general.pinned_eicons,
                                            char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                        };
                                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                            match act {
                                                BBCodeAction::LeftClickUser(u) => {
                                                    actions.push(ModalAction::OpenProfile(u));
                                                }
                                                BBCodeAction::RightClickUser(u) => {
                                                    actions.push(ModalAction::OpenUserMenu(u));
                                                }
                                                BBCodeAction::JoinChannel(ch) => {
                                                    actions.push(ModalAction::JoinChannel(ch));
                                                }
                                                BBCodeAction::OpenUrl(url) => {
                                                    actions.push(ModalAction::OpenUrl(url));
                                                }
                                                BBCodeAction::OpenMediaLightbox(url) => {
                                                    actions
                                                        .push(ModalAction::OpenMediaLightbox(url));
                                                }
                                                BBCodeAction::TogglePinEIcon { name, global } => {
                                                    actions.push(ModalAction::TogglePinEIcon {
                                                        name,
                                                        global,
                                                    });
                                                }
                                                BBCodeAction::VisualizeMeasurement {
                                                    label,
                                                    cm,
                                                    image_url,
                                                } => {
                                                    actions.push(
                                                        ModalAction::VisualizeMeasurement {
                                                            label,
                                                            cm,
                                                            subject: Some(name.clone()),
                                                            preferred_shape: None,
                                                            image_url,
                                                        },
                                                    );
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
                    if card_resp.clicked() && open_pm_for.is_none() {
                        actions.push(ModalAction::OpenProfile(name.clone()));
                    } else if card_resp.secondary_clicked() {
                        actions.push(ModalAction::OpenUserMenu(name.clone()));
                    }
                    ui.add_space(4.0);
                }
            }

            // Section 2: OTHER STATUSES — Compact single-line rows with smaller 28x28 profile pics
            if !other_results.is_empty() {
                if !looking_results.is_empty() {
                    ui.add_space(8.0);
                }
                ui.label(
                    RichText::new(format!("OTHER STATUSES ({})", other_results.len()))
                        .small()
                        .strong()
                        .color(palette.text_muted),
                );
                ui.add_space(3.0);

                for name in &other_results {
                    let ch = chars.get(&name.to_lowercase());
                    let status = ch.map(|c| c.status).unwrap_or(Status::Online);
                    let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
                    let is_friend_or_bm = sess.is_character_friend(name)
                        || ch.map(|c| c.is_friend || c.is_bookmarked).unwrap_or(false);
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

                    let row_fill = if was_hov {
                        palette.panel_bg
                    } else {
                        Color32::TRANSPARENT
                    };
                    let dot_bg = if was_hov {
                        palette.panel_bg
                    } else {
                        palette.body_bg
                    };

                    let frame_resp = egui::Frame::new()
                        .fill(row_fill)
                        .corner_radius(5.0)
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 7.0;
                                // Smaller 28x28 avatar with corner status dot for non-looking results
                                if general.show_avatars {
                                    let av_sz = 28.0_f32;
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
                                            4.0,
                                            egui::Sense::hover(),
                                        );
                                    } else {
                                        ui.painter().rect_filled(av_rect, 4.0, palette.body_bg);
                                    }
                                    let dot_center =
                                        egui::pos2(av_rect.max.x - 2.0, av_rect.max.y - 2.0);
                                    ui.painter().circle_filled(dot_center, 4.4, dot_bg);
                                    ui.painter().circle_filled(
                                        dot_center,
                                        3.1,
                                        palette.status_color(status),
                                    );
                                } else {
                                    let (dot_rect, _) = ui.allocate_exact_size(
                                        Vec2::splat(10.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot_rect.center(),
                                        3.8,
                                        palette.status_color(status),
                                    );
                                }
                                let g_mark = if general.show_gender_markers {
                                    format!("{} ", gender_marker(gender))
                                } else {
                                    String::new()
                                };
                                let nr = ui.add(
                                    egui::Label::new(
                                        crate::theme::character_name_layout_job(
                                            &g_mark,
                                            name,
                                            "",
                                            false,
                                            general.character_prefix(name),
                                            name_col,
                                            general.font_size,
                                            true,
                                            false,
                                        ),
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
                    check_character_hover(ui, &row_resp, name);
                    if row_resp.clicked() && open_pm_for.is_none() {
                        actions.push(ModalAction::OpenProfile(name.clone()));
                    } else if row_resp.secondary_clicked() {
                        actions.push(ModalAction::OpenUserMenu(name.clone()));
                    }
                }
            }
        });

    drop(chars);
    if let Some(target) = open_pm_for {
        let k = sess.ensure_private_conversation(&target);
        sess.select_conversation(&k);
        modals.return_to_modal = None;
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

fn render_removable_chips(ui: &mut egui::Ui, set: &mut HashSet<String>, palette: &ThemePalette) {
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
            let label_w = (ui.text_style_height(&egui::TextStyle::Body) * 10.5).clamp(150.0, 210.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 24.0),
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
                let input_w = (ui.available_width() - 4.0).max(120.0);
                ui.add(
                    egui::TextEdit::singleline(query)
                        .hint_text("Type to search kinks (max 5)...")
                        .desired_width(input_w),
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
            let label_w = (ui.text_style_height(&egui::TextStyle::Body) * 10.5).clamp(150.0, 210.0);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(label_w, 24.0),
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
                // Place "Show all"/"Hide" button first from the right edge so it can NEVER clip
                // regardless of font size or window width; the TextEdit fills the exact remainder.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(if show_all { "Hide" } else { "Show all" })
                        .clicked()
                    {
                        show_all = !show_all;
                        ui.ctx().data_mut(|d| d.insert_temp(show_all_id, show_all));
                    }
                    let input_w = (ui.available_width() - 6.0).max(100.0);
                    ui.add(
                        egui::TextEdit::singleline(query)
                            .hint_text(format!("Type to search {}...", title.to_lowercase()))
                            .desired_width(input_w),
                    );
                });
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
