//! Modal for editing a global custom bold prefix for a character's name
//! (`ActiveModal::EditCharacterPrefix`).

use crate::fonts::bold_font_family;
use crate::media::ImageCache;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, RichText, Stroke};
use fchat_core::ChatSession;
use fchat_protocol::Gender;
use fchat_storage::{sanitize_character_prefix, GeneralSettings};

const QUICK_EMOJIS: &[&str] = &["⭐", "❤️", "👑", "🔥", "✨", "💎", "🌙", "⚡", "🎀", "🐾"];

pub fn show_character_prefix_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    session: Option<&ChatSession>,
    general: &mut GeneralSettings,
    images: &ImageCache,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let target = modals.prefix_target.clone();
    if target.is_empty() {
        modals.active = ActiveModal::None;
        return;
    }

    let existing = general.character_prefix(&target).map(str::to_string);
    let is_vanished = general.is_vanished(&target);
    let preview_color = if is_vanished {
        palette.vanished_name_color()
    } else if let Some(cc) = images.effective_name_color_override(&target) {
        palette.character_name_color(
            Gender::None,
            Some(cc),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    } else {
        session
            .and_then(|s| {
                s.with_character(&target, |c| {
                    palette.gender_color(c.effective_gender(), general.colorblind_mode)
                })
            })
            .unwrap_or(palette.text_primary)
    };

    let mut open = true;
    let mut save_now = false;
    let mut clear_now = false;
    let mut cancelled = false;

    show_centered_modal(
        ctx,
        "edit_character_prefix",
        format!("Mark {target}"),
        [480.0, 340.0],
        palette,
        &mut open,
        |ui| {
            let footer_h = 38.0;
            let body_h = (ui.available_height() - footer_h).max(120.0);

            egui::ScrollArea::vertical()
                .id_salt("edit_prefix_scroll")
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Add a bold prefix mark to \"{target}\"'s name everywhere across all of your characters."
                        ))
                        .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new("Unicode text and emojis are supported. Eicons ([eicon]…[/eicon]) are not allowed.")
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.add_space(8.0);

                    let input_id = ui.make_persistent_id("char_prefix_input");
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut modals.prefix_input)
                            .id(input_id)
                            .desired_width(f32::INFINITY)
                            .hint_text("e.g. ★, 👑, [VIP], RP..."),
                    );
                    if modals.prefix_focus_requested {
                        resp.request_focus();
                        modals.prefix_focus_requested = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        save_now = true;
                    }

                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(RichText::new("Quick emoji:").small().color(palette.text_muted));
                        for &em in QUICK_EMOJIS {
                            let clicked = if let Some((tex, tint_mono)) =
                                crate::emoji::cache::lookup_emoji_texture(ui.ctx(), em)
                            {
                                let tint = if tint_mono {
                                    palette.text_primary
                                } else {
                                    Color32::WHITE
                                };
                                ui.add(
                                    egui::Button::image(
                                        egui::Image::new((tex.id(), egui::Vec2::splat(16.0)))
                                            .tint(tint),
                                    )
                                    .min_size(egui::Vec2::new(26.0, 24.0))
                                    .corner_radius(CornerRadius::same(5)),
                                )
                                .clicked()
                            } else {
                                ui.small_button(em).clicked()
                            };
                            if clicked {
                                modals.prefix_input.push_str(em);
                            }
                        }
                    });

                    let has_eicon_syntax = modals.prefix_input.to_ascii_lowercase().contains("[eicon]")
                        || modals.prefix_input.to_ascii_lowercase().contains("[icon]");
                    if has_eicon_syntax {
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Note: [eicon] / [icon] tags will be stripped automatically.")
                                .small()
                                .color(palette.warning),
                        );
                    }

                    ui.add_space(8.0);
                    let sanitized = sanitize_character_prefix(&modals.prefix_input);
                    let preview_opt = (!sanitized.is_empty()).then_some(sanitized.as_str());

                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Preview:")
                                        .small()
                                        .color(palette.text_muted),
                                );
                                crate::emoji::render::add_character_name_with_emojis(
                                    ui,
                                    "",
                                    &target,
                                    "",
                                    is_vanished,
                                    preview_opt,
                                    preview_color,
                                    general.font_size,
                                    false,
                                    false,
                                    egui::Sense::hover(),
                                );
                            });
                        });
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Save Mark")
                                .family(bold_font_family())
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    save_now = true;
                }
                if existing.is_some()
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Clear Mark").color(palette.danger),
                            )
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                {
                    clear_now = true;
                }
                if ui.button("Cancel").clicked() {
                    cancelled = true;
                }
            });
        },
    );

    if clear_now {
        if general.remove_character_prefix(&target) {
            actions.push(ModalAction::SaveGeneralSettings);
        }
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    } else if save_now {
        if general.set_character_prefix(&target, &modals.prefix_input) {
            actions.push(ModalAction::SaveGeneralSettings);
        }
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    } else if !open || cancelled {
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    }
}
