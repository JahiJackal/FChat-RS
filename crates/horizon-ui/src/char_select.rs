//! Character Selection grid screen with a centered container card (~75% width,
//! ~12.5% breathing room on each side) and single-button, zero-shift character tiles.

use crate::fonts::bold_font_family;
use crate::media::{add_avatar_image, ImageCache};
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_storage::{GeneralSettings, SettingsStore};

pub struct CharacterSelectState {
    pub account: String,
    pub password: String,
    pub host: String,
    pub characters: Vec<(String, u64)>,
    pub default_character: Option<String>,
    pub filter: String,
    pub selected: Option<String>,
    pub error: Option<String>,
}

pub enum CharSelectAction {
    None,
    Connect(String),
    #[allow(dead_code)]
    OpenLogs,
}

#[allow(clippy::too_many_arguments)]
pub fn render_character_select(
    ui: &mut egui::Ui,
    sel: &mut CharacterSelectState,
    general: &mut GeneralSettings,
    settings_store: &SettingsStore,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> CharSelectAction {
    let mut action = CharSelectAction::None;

    let avail = ui.available_size();
    // Centered ~75% width card (~12.5% breathing room on each side), clamping gracefully on small windows
    let outer_w = (avail.x * 0.75).clamp(440.0, (avail.x - 32.0).max(300.0));
    let outer_h = (avail.y - 44.0).clamp(280.0, 760.0);
    let side_pad = ((avail.x - outer_w) * 0.5).max(0.0);
    let top_pad = ((avail.y - outer_h) * 0.5).max(12.0);

    ui.add_space(top_pad);
    ui.horizontal(|ui| {
        ui.add_space(side_pad);
        ui.allocate_ui_with_layout(
            Vec2::new(outer_w, outer_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(egui::Margin::same(18))
                    .show(ui, |ui| {
                        let inner_w = (outer_w - 36.0).max(260.0);
                        let inner_h = (outer_h - 36.0).max(220.0);
                        ui.set_width(inner_w);
                        ui.set_min_height(inner_h);

                        // ─── CARD HEADER ───────────────────────────────────
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new("Select Character")
                                        .size(20.0)
                                        .family(bold_font_family())
                                        .color(palette.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} • {} characters",
                                        sel.account,
                                        sel.characters.len()
                                    ))
                                    .small()
                                    .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if let Some(chosen) = &sel.selected {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(format!("Connect as {chosen}"))
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(palette.accent)
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .clicked()
                                    {
                                        action = CharSelectAction::Connect(chosen.clone());
                                    }
                                }
                            });
                        });

                        if let Some(err) = &sel.error {
                            ui.add_space(4.0);
                            ui.colored_label(palette.danger, err);
                        }

                        ui.add_space(10.0);
                        // ─── FILTER BAR ────────────────────────────────────
                        ui.horizontal(|ui| {
                            let filter_w = if sel.filter.is_empty() {
                                inner_w
                            } else {
                                (inner_w - 28.0).max(120.0)
                            };
                            ui.add(
                                egui::TextEdit::singleline(&mut sel.filter)
                                    .hint_text("Filter characters...")
                                    .desired_width(filter_w),
                            );
                            if !sel.filter.is_empty() && ui.small_button("×").clicked() {
                                sel.filter.clear();
                            }
                        });

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(10.0);

                        // Order: Default first -> Pinned -> Alphabetical
                        let flt = sel.filter.to_lowercase();
                        let mut ordered = sel.characters.clone();
                        ordered.retain(|(n, _)| flt.is_empty() || n.to_lowercase().contains(&flt));
                        ordered.sort_by(|(a, _), (b, _)| {
                            let a_def = sel.default_character.as_deref() == Some(a.as_str());
                            let b_def = sel.default_character.as_deref() == Some(b.as_str());
                            let a_pin = general.pinned_characters.iter().any(|p| p == a);
                            let b_pin = general.pinned_characters.iter().any(|p| p == b);
                            b_def
                                .cmp(&a_def)
                                .then_with(|| b_pin.cmp(&a_pin))
                                .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
                        });

                        let tile_w = 118.0_f32;
                        let tile_h = 120.0_f32;
                        let gap = 10.0_f32;
                        let scroll_w = (inner_w - 14.0).max(tile_w);
                        let cols = (((scroll_w + gap) / (tile_w + gap)).floor() as usize).max(1);
                        let grid_w = (cols as f32) * tile_w + ((cols.saturating_sub(1)) as f32) * gap;
                        let grid_left_pad = ((scroll_w - grid_w) * 0.5).max(0.0);

                        let list_h = (ui.available_height()).max(160.0);
                        ScrollArea::vertical()
                            .id_salt("char_select_grid_scroll")
                            .max_height(list_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                if ordered.is_empty() {
                                    ui.add_space(24.0);
                                    ui.vertical_centered(|ui| {
                                        ui.label(
                                            RichText::new("No characters match your filter.")
                                                .italics()
                                                .color(palette.text_muted),
                                        );
                                    });
                                    return;
                                }

                                ui.spacing_mut().item_spacing = Vec2::splat(gap);
                                for row in ordered.chunks(cols) {
                                    ui.horizontal(|ui| {
                                        if grid_left_pad > 0.0 {
                                            ui.add_space(grid_left_pad);
                                        }
                                        for (name, _) in row {
                                            let is_selected =
                                                sel.selected.as_deref() == Some(name.as_str());
                                            let is_def = sel.default_character.as_deref()
                                                == Some(name.as_str());
                                            let is_pin =
                                                general.pinned_characters.iter().any(|p| p == name);

                                            // Allocate exact fixed card rect as ONE single clickable button —
                                            // painting inside with StrokeKind::Inside guarantees 0px movement on hover!
                                            let (card_rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(tile_w, tile_h),
                                                Sense::click(),
                                            );
                                            let hovered = resp.hovered();

                                            let card_fill = if is_selected {
                                                palette.accent
                                            } else if hovered {
                                                palette.body_bg
                                            } else {
                                                palette.sidebar_bg
                                            };
                                            let card_stroke = if is_selected {
                                                Stroke::new(1.8_f32, Color32::WHITE)
                                            } else if hovered {
                                                Stroke::new(1.5_f32, palette.accent_hover)
                                            } else {
                                                Stroke::new(1.0_f32, palette.border)
                                            };

                                            ui.painter().rect(
                                                card_rect,
                                                8.0,
                                                card_fill,
                                                card_stroke,
                                                egui::StrokeKind::Inside,
                                            );

                                            // Paint avatar & non-selectable name cleanly inside the tile rect
                                            let inner_rect = card_rect.shrink(7.0);
                                            let mut content_ui = ui.new_child(
                                                egui::UiBuilder::new()
                                                    .max_rect(inner_rect)
                                                    .layout(egui::Layout::top_down(
                                                        egui::Align::Center,
                                                    )),
                                            );
                                            content_ui
                                                .set_clip_rect(ui.clip_rect().intersect(inner_rect));
                                            content_ui.spacing_mut().item_spacing.y = 5.0;

                                            if let Some((tex, sz)) =
                                                images.get_or_load_avatar(ui.ctx(), name)
                                            {
                                                add_avatar_image(
                                                    &mut content_ui,
                                                    &tex,
                                                    sz,
                                                    64.0,
                                                    6.0,
                                                    Sense::empty(),
                                                );
                                            } else {
                                                let (av_r, _) = content_ui.allocate_exact_size(
                                                    Vec2::splat(64.0),
                                                    Sense::empty(),
                                                );
                                                content_ui.painter().rect_filled(
                                                    av_r,
                                                    6.0,
                                                    palette.body_bg,
                                                );
                                            }

                                            let prefix = if is_def {
                                                "★ "
                                            } else if is_pin {
                                                "📌 "
                                            } else {
                                                ""
                                            };
                                            content_ui.add(
                                                egui::Label::new(
                                                    RichText::new(format!("{prefix}{name}"))
                                                        .small()
                                                        .strong()
                                                        .color(if is_selected {
                                                            Color32::WHITE
                                                        } else {
                                                            palette.text_primary
                                                        }),
                                                )
                                                .wrap()
                                                .selectable(false),
                                            );

                                            let resp = resp.on_hover_text(format!(
                                                "{name}\nClick to select • Double-click to connect • Right-click to pin"
                                            ));
                                            if resp.clicked() {
                                                sel.selected = Some(name.clone());
                                            }
                                            if resp.double_clicked() {
                                                action = CharSelectAction::Connect(name.clone());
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
                                                        general
                                                            .pinned_characters
                                                            .retain(|p| p != name);
                                                    } else {
                                                        general
                                                            .pinned_characters
                                                            .push(name.clone());
                                                    }
                                                    settings_store.save_general(general);
                                                    ui.close_menu();
                                                }
                                            });
                                        }
                                    });
                                }
                            });
                    });
            },
        );
    });

    action
}
