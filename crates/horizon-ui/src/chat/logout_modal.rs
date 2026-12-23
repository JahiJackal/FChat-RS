//! Confirmation modal before logging out the active character tab (`ActiveModal::ConfirmLogout`).

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, RichText, Stroke};
use fchat_core::ChatSession;

pub fn show_logout_confirm_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    session: Option<&ChatSession>,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let Some(sess) = session else {
        modals.active = ActiveModal::None;
        return;
    };
    let char_name = sess.own_character.clone();

    let mut open = true;
    let mut confirmed = false;
    let mut cancelled = false;

    show_centered_modal(
        ctx,
        "confirm_logout_character",
        "Log Out Character?",
        [400.0, 170.0],
        palette,
        &mut open,
        |ui| {
            let footer_h = 38.0;
            let body_h = (ui.available_height() - footer_h).max(50.0);

            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), body_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Are you sure you want to log out")
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new(&char_name)
                                .family(bold_font_family())
                                .color(palette.accent_hover),
                        );
                        ui.label(RichText::new("?").color(palette.text_primary));
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(
                            "This will disconnect this character tab and return to the login screen.",
                        )
                        .small()
                        .color(palette.text_muted),
                    );
                },
            );

            ui.separator();
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Log Out")
                                    .family(bold_font_family())
                                    .color(Color32::WHITE),
                            )
                            .fill(palette.danger)
                            .stroke(Stroke::NONE)
                            .corner_radius(6.0)
                            .min_size(egui::vec2(96.0, 28.0)),
                        )
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Cancel").color(palette.text_primary))
                                .fill(palette.panel_bg)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .corner_radius(6.0)
                                .min_size(egui::vec2(84.0, 28.0)),
                        )
                        .clicked()
                    {
                        cancelled = true;
                    }
                });
            });
        },
    );

    if confirmed {
        actions.push(ModalAction::ConfirmLogout);
        modals.active = ActiveModal::None;
    } else if cancelled || !open {
        modals.active = ActiveModal::None;
    }
}
