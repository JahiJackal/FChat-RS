//! Confirmation modal for "Vanish this user" (`ActiveModal::ConfirmVanish`).

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::{format_character_display_name, ThemePalette};
use egui::{Color32, CornerRadius, RichText, Stroke};
use fchat_storage::GeneralSettings;

pub fn show_vanish_confirm_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let target = modals.vanish_target.clone();
    if target.is_empty() {
        modals.active = ActiveModal::None;
        return;
    }

    let mut open = true;
    let mut confirmed = false;
    let mut cancelled = false;

    show_centered_modal(
        ctx,
        "confirm_vanish_user",
        format!("Vanish {target}?"),
        [520.0, 420.0],
        palette,
        &mut open,
        |ui| {
            let footer_h = 38.0;
            let body_h = (ui.available_height() - footer_h).max(120.0);

            egui::ScrollArea::vertical()
                .id_salt("vanish_confirm_scroll")
                .max_height(body_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "Vanishing \"{target}\" is a polite soft-ignore that applies across all of your characters:"
                        ))
                        .color(palette.text_primary),
                    );
                    ui.add_space(8.0);

                    egui::Frame::new()
                        .fill(palette.sidebar_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(egui::Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let items = [
                                ("Hidden", "Their RP ads will not appear on any of your characters."),
                                ("Hidden", "They will not appear in online, friends, or channel member lists."),
                                ("Hidden", "They will not appear in Character Search results."),
                                ("Visible", "They can still send you private messages."),
                                ("Visible", "Their regular chat messages remain visible in public channels."),
                            ];
                            for (tag, desc) in items {
                                ui.horizontal_wrapped(|ui| {
                                    let col = if tag == "Hidden" {
                                        palette.warning
                                    } else {
                                        palette.accent_hover
                                    };
                                    ui.label(
                                        RichText::new(format!("• [{tag}]"))
                                            .small()
                                            .family(bold_font_family())
                                            .color(col),
                                    );
                                    ui.label(RichText::new(desc).small().color(palette.text_primary));
                                });
                            }
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("• Their name will appear as:")
                                        .small()
                                        .color(palette.text_muted),
                                );
                                ui.label(
                                    RichText::new(format_character_display_name(&target, true))
                                        .small()
                                        .family(bold_font_family())
                                        .color(palette.vanished_name_color()),
                                );
                            });
                        });

                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("You can unvanish them anytime by right-clicking their name.")
                            .small()
                            .color(palette.text_muted),
                    );
                });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(format!("◌ Vanish {target}"))
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.vanished_name_color())
                        .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    confirmed = true;
                }
                if ui.button("Cancel").clicked() {
                    cancelled = true;
                }
            });
        },
    );

    if confirmed {
        if general.vanish_user(&target) {
            actions.push(ModalAction::SaveGeneralSettings);
        }
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    } else if !open || cancelled {
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    }
}
