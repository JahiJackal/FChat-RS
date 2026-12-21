//! Unified EIcon Picker modal:
//! - Single search bar (no separate "by name" box or redundant tabs)
//! - Shows Pinned eicons by default when the search bar is empty
//! - Searches immediately as you type (exact match first, including unindexed names)
//! - Left-click inserts and closes; Shift+Left-click inserts and keeps the picker open
//! - Right-click pins or unpins any eicon

use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::media::ImageCache;
use crate::theme::ThemePalette;
use egui::{RichText, ScrollArea, Vec2};
use fchat_core::ChatSession;
use fchat_protocol::eicon_url;
use fchat_storage::GeneralSettings;
use std::collections::HashSet;

const MAX_SEARCH_RESULTS: usize = 96;

/// Build the ordered list of eicon names to display for `query`.
///
/// - Empty query: returns `pinned` eicons in their saved order.
/// - Non-empty query: prioritizes:
///   1. Exact match (always included even if not yet in `eicon_index`, so typing any exact name works)
///   2. Matching pinned eicons
///   3. Prefix matches from `eicon_index`
///   4. Substring matches from `eicon_index`
pub fn build_eicon_search_results(
    query: &str,
    pinned: &[String],
    eicon_index: &[String],
    limit: usize,
) -> Vec<String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return pinned.to_vec();
    }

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

    // 1. Exact match (prefer canonical casing from pinned/index, or fall back to typed name)
    if let Some(exact) = pinned
        .iter()
        .find(|n| n.eq_ignore_ascii_case(&q))
        .or_else(|| eicon_index.iter().find(|n| n.eq_ignore_ascii_case(&q)))
    {
        push_unique(exact.clone());
    } else {
        push_unique(q.clone());
    }

    // 2. Pinned substring matches
    for name in pinned {
        if name.to_lowercase().contains(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    // 3. Prefix matches from index
    for name in eicon_index {
        if name.starts_with(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    // 4. Remaining substring matches from index
    for name in eicon_index {
        if name.contains(&q) && !push_unique(name.clone()) {
            return out;
        }
    }

    out
}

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
    let mut open = true;
    let mut picked_eicon: Option<(String, bool)> = None;
    let mut toggle_pin: Option<String> = None;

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
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    enter_pressed = true;
                    shift_held_on_enter = ui.input(|i| i.modifiers.shift);
                }
                if !modals.eicon_query.is_empty() && ui.small_button("×").on_hover_text("Clear search").clicked() {
                    modals.eicon_query.clear();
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
                        ui.label(
                            RichText::new("Offline")
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                });
            });

            ui.add_space(4.0);
            let is_searching = !modals.eicon_query.trim().is_empty();
            let list = build_eicon_search_results(
                &modals.eicon_query,
                &general.pinned_eicons,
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
                    format!("📌 Pinned ({})", general.pinned_eicons.len())
                };
                ui.label(RichText::new(section_lbl).small().strong().color(palette.text_primary));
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
                        "No pinned eicons yet. Type in the search bar above to find eicons, then right-click any eicon to pin it here.",
                    )
                    .color(palette.text_muted),
                );
            } else {
                ScrollArea::vertical()
                    .id_salt("eicon_picker_scroll")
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
                                    format!(
                                        "{name} (Pinned)\nClick: Insert • Shift+Click: Keep open • Right-click: Unpin"
                                    )
                                } else {
                                    format!(
                                        "{name}\nClick: Insert • Shift+Click: Keep open • Right-click: Pin"
                                    )
                                };

                                let resp = if let Some(tex) = images.get_or_load(ui.ctx(), &url) {
                                    let r = ui
                                        .add(
                                            egui::Image::new((tex.id(), Vec2::splat(50.0)))
                                                .corner_radius(0.0)
                                                .sense(egui::Sense::click()),
                                        )
                                        .on_hover_text(&tooltip);
                                    if is_searching && is_pinned {
                                        ui.painter().rect_stroke(
                                            r.rect,
                                            0.0,
                                            egui::Stroke::new(2.0_f32, palette.accent),
                                            egui::StrokeKind::Inside,
                                        );
                                    }
                                    r
                                } else {
                                    let btn_lbl = if is_searching && is_pinned {
                                        format!("📌 :{name}:")
                                    } else {
                                        format!(":{name}:")
                                    };
                                    ui.button(btn_lbl).on_hover_text(&tooltip)
                                };

                                if resp.clicked() {
                                    let keep_open = ui.input(|i| i.modifiers.shift);
                                    picked_eicon = Some((name, keep_open));
                                } else if resp.secondary_clicked() {
                                    toggle_pin = Some(name);
                                }
                            }
                        });
                    });
            }
        },
    );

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
        actions.push(ModalAction::SaveGeneralSettings);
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
    fn test_empty_query_returns_pinned_eicons() {
        let pinned = vec!["smile".to_string(), "wave".to_string()];
        let index = vec!["apple".to_string(), "banana".to_string(), "smile".to_string()];
        assert_eq!(build_eicon_search_results("", &pinned, &index, 64), pinned);
        assert_eq!(build_eicon_search_results("   ", &pinned, &index, 64), pinned);
    }

    #[test]
    fn test_search_prioritizes_exact_then_pinned_then_prefix_then_substring() {
        let pinned = vec!["mycat".to_string(), "dog".to_string()];
        let index = vec![
            "bobcat".to_string(),
            "catnip".to_string(),
            "cat".to_string(),
            "mycat".to_string(),
        ];
        let res = build_eicon_search_results("cat", &pinned, &index, 64);
        assert_eq!(res, vec!["cat", "mycat", "catnip", "bobcat"]);
    }

    #[test]
    fn test_search_includes_unindexed_exact_name() {
        let pinned = vec!["smile".to_string()];
        let index = vec!["smile".to_string(), "wave".to_string()];
        let res = build_eicon_search_results("brandneweicon", &pinned, &index, 64);
        assert_eq!(res, vec!["brandneweicon"]);
    }
}
