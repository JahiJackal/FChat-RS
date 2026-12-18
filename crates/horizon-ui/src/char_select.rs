//! Character Selection grid screen with single-button, zero-shift character cards.

use crate::media::{add_avatar_image, ImageCache};
use crate::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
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
                action = CharSelectAction::Connect(chosen.clone());
            }
        }
        if ui.button("📜 Logs").clicked() {
            action = CharSelectAction::OpenLogs;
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
        let a_pin = general.pinned_characters.iter().any(|p| p == a);
        let b_pin = general.pinned_characters.iter().any(|p| p == b);
        b_def
            .cmp(&a_def)
            .then_with(|| b_pin.cmp(&a_pin))
            .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });

    let card_w = 114.0_f32;
    let card_h = 118.0_f32;
    let gap = 8.0_f32;
    let avail_w = (ui.available_width() - 18.0).max(card_w);
    let cols = (((avail_w + gap) / (card_w + gap)).floor() as usize).max(1);

    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(gap);
            for row in ordered.chunks(cols) {
                ui.horizontal(|ui| {
                    for (name, _) in row {
                        let is_selected = sel.selected.as_deref() == Some(name.as_str());
                        let is_def = sel.default_character.as_deref() == Some(name.as_str());
                        let is_pin = general.pinned_characters.iter().any(|p| p == name);

                        // Allocate exact fixed card rect as ONE single clickable button —
                        // painting inside with StrokeKind::Inside guarantees 0px movement on hover!
                        let (card_rect, resp) =
                            ui.allocate_exact_size(Vec2::new(card_w, card_h), Sense::click());
                        let hovered = resp.hovered();

                        let card_fill = if is_selected {
                            palette.accent
                        } else if hovered {
                            palette.sidebar_bg
                        } else {
                            palette.panel_bg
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
                            7.0,
                            card_fill,
                            card_stroke,
                            egui::StrokeKind::Inside,
                        );

                        // Paint avatar & non-selectable name cleanly inside the card rect
                        let inner_rect = card_rect.shrink(7.0);
                        let mut content_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner_rect)
                                .layout(egui::Layout::top_down(egui::Align::Center)),
                        );
                        content_ui.set_clip_rect(ui.clip_rect().intersect(inner_rect));
                        content_ui.spacing_mut().item_spacing.y = 4.0;

                        if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), name) {
                            add_avatar_image(&mut content_ui, &tex, sz, 64.0, 6.0, Sense::empty());
                        } else {
                            let (av_r, _) =
                                content_ui.allocate_exact_size(Vec2::splat(64.0), Sense::empty());
                            content_ui
                                .painter()
                                .rect_filled(av_r, 6.0, palette.body_bg);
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
                                    general.pinned_characters.retain(|p| p != name);
                                } else {
                                    general.pinned_characters.push(name.clone());
                                }
                                settings_store.save_general(general);
                                ui.close_menu();
                            }
                        });
                    }
                });
            }
        });

    action
}
