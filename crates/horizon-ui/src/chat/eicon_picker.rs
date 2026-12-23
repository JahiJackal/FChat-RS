//! Unified EIcon Picker modal:
//! - Single search bar (no separate "by name" box or redundant tabs)
//! - Shows per-character pinned eicons (`favorite_eicons`, matching Horizon) + global pins
//!   (`general.pinned_eicons`) by default when the search bar is empty
//! - Searches immediately as you type (exact match first, including unindexed names)
//! - Left-click inserts and closes; Shift+Left-click inserts and keeps the picker open
//! - Right-click opens menu: "Pin/Unpin for this character" & "Pin/Unpin for all characters"

use crate::media::ImageCache;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Vec2};
use fchat_core::ChatSession;
use fchat_protocol::eicon_url;
use fchat_storage::GeneralSettings;
use std::collections::HashSet;

const MAX_SEARCH_RESULTS: usize = 96;

/// Build the ordered list of eicon names to display for `query`.
///
/// - Empty query: returns character pins followed by non-duplicate global pins.
/// - Non-empty query: prioritizes:
///   1. Exact match (always included even if not yet in `eicon_index`, so typing any exact name works)
///   2. Matching character-pinned eicons
///   3. Matching global-pinned eicons
///   4. Prefix matches from `eicon_index`
///   5. Substring matches from `eicon_index`
pub fn build_eicon_search_results(
    query: &str,
    char_pinned: &[String],
    global_pinned: &[String],
    eicon_index: &[String],
    limit: usize,
) -> Vec<String> {
    let q = query.trim().to_lowercase();
    let mut out = Vec::with_capacity(limit.min(64));
    let mut seen: HashSet<String> = HashSet::new();

    let mut push_unique = |name: String| -> bool {
        if out.len() >= limit {
            return false;
        }
        let key = name.to_lowercase();
        if seen.insert(key) {
            out.push(name);
        }
        out.len() < limit
    };

    if q.is_empty() {
        for name in char_pinned {
            let _ = push_unique(name.clone());
        }
        for name in global_pinned {
            let _ = push_unique(name.clone());
        }
        return out;
    }

    // 1. Exact match (prefer canonical casing from pins/index, or fall back to typed name)
    if let Some(exact) = char_pinned
        .iter()
        .find(|n| n.eq_ignore_ascii_case(&q))
        .or_else(|| global_pinned.iter().find(|n| n.eq_ignore_ascii_case(&q)))
        .or_else(|| eicon_index.iter().find(|n| n.eq_ignore_ascii_case(&q)))
    {
        push_unique(exact.clone());
    } else {
        push_unique(q.clone());
    }

    // 2. Character-pinned substring matches
    for name in char_pinned {
        if name.to_lowercase().contains(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    // 3. Global-pinned substring matches
    for name in global_pinned {
        if name.to_lowercase().contains(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    // 4. Prefix matches from index
    for name in eicon_index {
        if name.starts_with(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    // 5. Remaining substring matches from index
    for name in eicon_index {
        if name.contains(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn render_eicon_tile(
    ui: &mut egui::Ui,
    name: &str,
    is_char_pinned: bool,
    is_global_pinned: bool,
    show_pin_border: bool,
    has_character: bool,
    animated: bool,
    palette: &ThemePalette,
    images: &mut ImageCache,
    picked_eicon: &mut Option<(String, bool)>,
    toggle_pin: &mut Option<(String, bool)>,
) {
    let url = eicon_url(name, animated);
    let badge_note = match (is_char_pinned, is_global_pinned) {
        (true, true) => " (Character & Global Pin)",
        (true, false) => " (Character Pin)",
        (false, true) => " (Global Pin)",
        (false, false) => "",
    };
    let tooltip = format!(
        "{name}{badge_note}\nClick: Insert • Shift+Click: Keep open • Right-click: Pin options"
    );

    let resp = if let Some(tex) = images.get_or_load(ui.ctx(), &url) {
        let r = ui
            .add(
                egui::Image::new((tex.id(), Vec2::splat(50.0)))
                    .corner_radius(0.0)
                    .sense(egui::Sense::click()),
            )
            .on_hover_text(&tooltip);
        if show_pin_border && (is_char_pinned || is_global_pinned) {
            let stroke_col = if is_char_pinned {
                palette.accent
            } else {
                Color32::from_rgb(235, 190, 75)
            };
            ui.painter().rect_stroke(
                r.rect,
                0.0,
                egui::Stroke::new(2.0_f32, stroke_col),
                egui::StrokeKind::Inside,
            );
        }
        r
    } else {
        let btn_lbl = if show_pin_border && is_char_pinned {
            format!("📌 :{name}:")
        } else if show_pin_border && is_global_pinned {
            format!("🌐 :{name}:")
        } else {
            format!(":{name}:")
        };
        ui.button(btn_lbl).on_hover_text(&tooltip)
    };

    if resp.clicked() {
        let keep_open = ui.input(|i| i.modifiers.shift);
        *picked_eicon = Some((name.to_string(), keep_open));
    }

    resp.context_menu(|ui| {
        if has_character {
            let lbl = if is_char_pinned {
                format!("📌 Unpin {name} for this character")
            } else {
                format!("📌 Pin {name} for this character")
            };
            if ui.button(lbl).clicked() {
                *toggle_pin = Some((name.to_string(), false));
                ui.close_menu();
            }
        }
        let glbl = if is_global_pinned {
            format!("🌐 Unpin {name} for all characters")
        } else {
            format!("🌐 Pin {name} for all characters")
        };
        if ui.button(glbl).clicked() {
            *toggle_pin = Some((name.to_string(), true));
            ui.close_menu();
        }
    });
}

const EICON_PICKER_LAST_FRAME_ID: &str = "fchat_rs_eicon_picker_last_frame";

#[allow(clippy::too_many_arguments)]
pub fn show_eicon_picker(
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
    let cur_frame = ctx.cumulative_pass_nr();
    let last_frame = ctx
        .data(|d| d.get_temp::<u64>(egui::Id::new(EICON_PICKER_LAST_FRAME_ID)))
        .unwrap_or(0);
    let just_opened = last_frame == 0 || cur_frame > last_frame + 1;
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(EICON_PICKER_LAST_FRAME_ID), cur_frame));

    let mut open = true;
    let mut picked_eicon: Option<(String, bool)> = None;
    let mut toggle_pin: Option<(String, bool)> = None;

    let char_name = session
        .as_deref()
        .map(|s| s.own_character.clone())
        .unwrap_or_default();
    let has_character = session.is_some();
    let char_pins: Vec<String> = session
        .as_deref()
        .map(|s| s.char_settings.favorite_eicons.clone())
        .unwrap_or_default();
    let global_pins: Vec<String> = general.pinned_eicons.clone();

    show_centered_modal(
        ctx,
        "eicon_picker",
        "EIcon Picker",
        [580.0, 500.0],
        palette,
        &mut open,
        |ui| {
            // Single unified search bar
            let mut enter_pressed = false;
            let mut shift_held_on_enter = false;
            ui.horizontal(|ui| {
                let search_w = (ui.available_width() - 150.0).max(200.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut modals.eicon_query)
                        .hint_text("Search eicons by name...")
                        .desired_width(search_w),
                );
                if just_opened {
                    resp.request_focus();
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter_pressed = true;
                    shift_held_on_enter = ui.input(|i| i.modifiers.shift);
                }
                if !modals.eicon_query.is_empty()
                    && ui.small_button("×").on_hover_text("Clear search").clicked()
                {
                    modals.eicon_query.clear();
                    resp.request_focus();
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if eicon_syncing && eicon_index.is_empty() {
                        ui.label(
                            RichText::new("Downloading index...")
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.spinner();
                    } else if eicon_syncing {
                        ui.label(
                            RichText::new(format!("{} eicons", eicon_index.len()))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.spinner();
                    } else if !eicon_index.is_empty() {
                        ui.label(
                            RichText::new(format!("{} eicons", eicon_index.len()))
                                .small()
                                .color(palette.text_muted),
                        );
                    } else {
                        ui.label(RichText::new("Offline").small().color(palette.text_muted));
                    }
                });
            });

            ui.add_space(4.0);
            let is_searching = !modals.eicon_query.trim().is_empty();
            let list = build_eicon_search_results(
                &modals.eicon_query,
                &char_pins,
                &global_pins,
                eicon_index,
                MAX_SEARCH_RESULTS,
            );

            if enter_pressed {
                if let Some(first) = list.first() {
                    picked_eicon = Some((first.clone(), shift_held_on_enter));
                }
            }

            // Context header + interaction hint
            ui.horizontal(|ui| {
                let section_lbl = if is_searching {
                    format!("🔍 Search Results ({})", list.len())
                } else {
                    format!("📌 Pinned ({})", list.len())
                };
                ui.label(
                    RichText::new(section_lbl)
                        .small()
                        .strong()
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("Click: Insert • Shift+Click: Keep open • Right-click: Pin")
                            .small()
                            .color(palette.text_muted),
                    );
                });
            });
            ui.separator();

            if !is_searching && list.is_empty() {
                ui.add_space(16.0);
                ui.label(
                    RichText::new(
                        "No pinned eicons yet. Type in the search bar above to find eicons, then right-click any eicon to pin it for this character or for all characters.",
                    )
                    .color(palette.text_muted),
                );
            } else if !is_searching {
                // Default view: show Character Pins section first, then Global Pins section
                ScrollArea::vertical()
                    .id_salt("eicon_picker_scroll")
                    .show(ui, |ui| {
                        if !char_pins.is_empty() {
                            let hdr = if char_name.is_empty() {
                                format!("📌 Character Pins ({})", char_pins.len())
                            } else {
                                format!("📌 {char_name}'s Pins ({})", char_pins.len())
                            };
                            ui.label(
                                RichText::new(hdr)
                                    .small()
                                    .strong()
                                    .color(palette.accent_hover),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for name in &char_pins {
                                    let is_global = global_pins
                                        .iter()
                                        .any(|p| p.eq_ignore_ascii_case(name));
                                    render_eicon_tile(
                                        ui,
                                        name,
                                        true,
                                        is_global,
                                        false,
                                        has_character,
                                        general.animated_eicons,
                                        palette,
                                        images,
                                        &mut picked_eicon,
                                        &mut toggle_pin,
                                    );
                                }
                            });
                            if !global_pins.is_empty() {
                                ui.add_space(10.0);
                                ui.separator();
                                ui.add_space(4.0);
                            }
                        }

                        if !global_pins.is_empty() {
                            ui.label(
                                RichText::new(format!("🌐 All Characters ({})", global_pins.len()))
                                    .small()
                                    .strong()
                                    .color(Color32::from_rgb(235, 190, 75)),
                            );
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                                for name in &global_pins {
                                    let is_char = char_pins
                                        .iter()
                                        .any(|p| p.eq_ignore_ascii_case(name));
                                    render_eicon_tile(
                                        ui,
                                        name,
                                        is_char,
                                        true,
                                        false,
                                        has_character,
                                        general.animated_eicons,
                                        palette,
                                        images,
                                        &mut picked_eicon,
                                        &mut toggle_pin,
                                    );
                                }
                            });
                        }
                    });
            } else {
                ScrollArea::vertical()
                    .id_salt("eicon_picker_scroll")
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for name in &list {
                                let is_char = char_pins
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(name));
                                let is_global = global_pins
                                    .iter()
                                    .any(|p| p.eq_ignore_ascii_case(name));
                                render_eicon_tile(
                                    ui,
                                    name,
                                    is_char,
                                    is_global,
                                    true,
                                    has_character,
                                    general.animated_eicons,
                                    palette,
                                    images,
                                    &mut picked_eicon,
                                    &mut toggle_pin,
                                );
                            }
                        });
                    });
            }
        },
    );

    if let Some((name, global)) = toggle_pin {
        if global {
            if let Some(pos) = general
                .pinned_eicons
                .iter()
                .position(|p| p.eq_ignore_ascii_case(&name))
            {
                general.pinned_eicons.remove(pos);
            } else {
                general.pinned_eicons.push(name);
            }
            actions.push(ModalAction::SaveGeneralSettings);
        } else if let Some(sess) = session.as_deref_mut() {
            if let Some(pos) = sess
                .char_settings
                .favorite_eicons
                .iter()
                .position(|p| p.eq_ignore_ascii_case(&name))
            {
                sess.char_settings.favorite_eicons.remove(pos);
            } else {
                sess.char_settings.favorite_eicons.push(name);
            }
            sess.save_char_settings();
        }
    }

    if let Some((name, keep_open)) = picked_eicon {
        actions.push(ModalAction::InsertIntoInput(format!("[eicon]{name}[/eicon]")));
        if let Some(sess) = session.as_deref_mut() {
            sess.char_settings.recent_eicons.retain(|e| e != &name);
            sess.char_settings.recent_eicons.insert(0, name);
            sess.char_settings.recent_eicons.truncate(30);
            sess.save_char_settings();
        }
        if !keep_open {
            modals.active = ActiveModal::None;
        }
        return;
    }

    if !open {
        modals.active = ActiveModal::None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_query_returns_char_then_global_pinned_eicons() {
        let char_pinned = vec!["smile".to_string(), "wave".to_string()];
        let global_pinned = vec!["wave".to_string(), "party".to_string()];
        let index = vec!["apple".to_string(), "banana".to_string(), "smile".to_string()];
        assert_eq!(
            build_eicon_search_results("", &char_pinned, &global_pinned, &index, 64),
            vec!["smile", "wave", "party"]
        );
        assert_eq!(
            build_eicon_search_results("   ", &char_pinned, &global_pinned, &index, 64),
            vec!["smile", "wave", "party"]
        );
    }

    #[test]
    fn test_search_prioritizes_exact_then_char_pin_then_global_pin_then_prefix_then_substring() {
        let char_pinned = vec!["mycat".to_string()];
        let global_pinned = vec!["supercat".to_string()];
        let index = vec![
            "bobcat".to_string(),
            "catnip".to_string(),
            "cat".to_string(),
            "mycat".to_string(),
        ];
        let res = build_eicon_search_results("cat", &char_pinned, &global_pinned, &index, 64);
        assert_eq!(res, vec!["cat", "mycat", "supercat", "catnip", "bobcat"]);
    }

    #[test]
    fn test_search_includes_unindexed_exact_name() {
        let char_pinned = vec!["smile".to_string()];
        let global_pinned: Vec<String> = Vec::new();
        let index = vec!["smile".to_string(), "wave".to_string()];
        let res = build_eicon_search_results("brandneweicon", &char_pinned, &global_pinned, &index, 64);
        assert_eq!(res, vec!["brandneweicon"]);
    }
}
