//! Modern, focused F-List login screen (`TabMode::Login`).

use crate::fonts::bold_font_family;
use crate::theme::ThemePalette;
use egui::{Color32, RichText, Stroke, Vec2};
use fchat_protocol::DEFAULT_WS_URL;

pub(crate) struct LoginForm {
    pub account: String,
    pub password: String,
    pub host: String,
    pub save_login: bool,
    pub auto_login: bool,
    pub logging_in: bool,
    pub error: Option<String>,
}

/// Render the centered login card. Returns `true` when the user submits the form.
pub(crate) fn render_login_view(
    ui: &mut egui::Ui,
    form: &mut LoginForm,
    palette: &ThemePalette,
) -> bool {
    let mut submit = false;
    let avail = ui.available_size();
    let card_inner_w = 350.0_f32.min((avail.x - 72.0).max(240.0));
    let estimated_card_h = 350.0_f32;
    let top_pad = ((avail.y - estimated_card_h) * 0.44).max(28.0);

    ui.vertical_centered(|ui| {
        ui.add_space(top_pad);

        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(12.0)
            .inner_margin(egui::Margin::same(28))
            .shadow(egui::epaint::Shadow {
                offset: [0, 8],
                blur: 24,
                spread: 0,
                color: Color32::from_black_alpha(if palette.dark { 110 } else { 32 }),
            })
            .show(ui, |ui| {
                ui.set_width(card_inner_w);
                ui.with_layout(egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    // Header
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("F-Chat RS")
                                .family(bold_font_family())
                                .size(22.0)
                                .color(palette.text_primary),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Sign in with your F-List account")
                                .size(13.0)
                                .color(palette.text_muted),
                        );
                    });

                    ui.add_space(20.0);

                    // Account field
                    ui.label(
                        RichText::new("Account")
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.add_space(3.0);
                    let acc_resp = ui.add_enabled(
                        !form.logging_in,
                        egui::TextEdit::singleline(&mut form.account)
                            .hint_text("F-List username")
                            .margin(egui::Margin::symmetric(10, 8))
                            .desired_width(f32::INFINITY),
                    );
                    if acc_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }

                    ui.add_space(12.0);

                    // Password field
                    ui.label(
                        RichText::new("Password")
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.add_space(3.0);
                    let pw_resp = ui.add_enabled(
                        !form.logging_in,
                        egui::TextEdit::singleline(&mut form.password)
                            .password(true)
                            .hint_text("Password")
                            .margin(egui::Margin::symmetric(10, 8))
                            .desired_width(f32::INFINITY),
                    );
                    if pw_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }

                    ui.add_space(12.0);

                    // Remember / Auto-login options
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 16.0;
                        ui.add_enabled(
                            !form.logging_in,
                            egui::Checkbox::new(&mut form.save_login, "Save Login"),
                        );
                        ui.add_enabled(
                            !form.logging_in,
                            egui::Checkbox::new(&mut form.auto_login, "Auto-Login"),
                        );
                    });

                    if let Some(err) = &form.error {
                        ui.add_space(12.0);
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(
                                palette.danger.r(),
                                palette.danger.g(),
                                palette.danger.b(),
                                if palette.dark { 36 } else { 22 },
                            ))
                            .stroke(Stroke::new(1.0_f32, palette.danger))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(err).small().color(palette.danger));
                            });
                    }

                    ui.add_space(18.0);

                    // Full-width primary Sign In button
                    if form.logging_in {
                        ui.horizontal_centered(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Authenticating with F-List...")
                                    .color(palette.text_muted),
                            );
                        });
                    } else {
                        let sign_in_btn = egui::Button::new(
                            RichText::new("Sign In")
                                .family(bold_font_family())
                                .size(14.0)
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent)
                        .stroke(Stroke::new(1.0_f32, palette.accent_hover))
                        .corner_radius(8.0)
                        .min_size(Vec2::new(card_inner_w, 36.0));
                        if ui.add(sign_in_btn).clicked() {
                            submit = true;
                        }
                    }

                    ui.add_space(12.0);

                    // Subtle collapsible server override tucked below the main action
                    ui.collapsing(
                        RichText::new("Server Settings")
                            .small()
                            .color(palette.text_muted),
                        |ui| {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("WebSocket Server URL")
                                    .small()
                                    .color(palette.text_muted),
                            );
                            ui.horizontal(|ui| {
                                let url_w = (ui.available_width() - 62.0).max(160.0);
                                ui.add_enabled(
                                    !form.logging_in,
                                    egui::TextEdit::singleline(&mut form.host)
                                        .desired_width(url_w),
                                );
                                if ui
                                    .add_enabled(!form.logging_in, egui::Button::new("Reset"))
                                    .clicked()
                                {
                                    form.host = DEFAULT_WS_URL.to_string();
                                }
                            });
                        },
                    );
                });
            });
    });

    submit
}
