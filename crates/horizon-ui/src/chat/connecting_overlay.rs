//! Full-workspace darkened overlay shown while a character tab is connecting,
//! reconnecting after a failure (with warning + live countdown), or disconnected.

use crate::fonts::bold_font_family;
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use fchat_core::{ChatSession, ConnectionStatus};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionOverlayAction {
    None,
    RetryNow,
    BackToCharacters,
}

/// Draw a smooth animated loading arc ring.
fn paint_loading_spinner(ui: &mut egui::Ui, radius: f32, accent: Color32, track: Color32) {
    let size = Vec2::splat(radius * 2.0 + 8.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let center = rect.center();
    let painter = ui.painter();

    // Subtle background ring
    painter.circle_stroke(center, radius, Stroke::new(3.5_f32, track));

    // Smoothly rotating & breathing arc
    let t = ui.input(|i| i.time) as f32;
    let start_angle = t * 3.8;
    let sweep = PI * (0.65 + 0.35 * (t * 2.1).sin());
    let segments = 28usize;
    let points: Vec<Pos2> = (0..=segments)
        .map(|i| {
            let a = start_angle + sweep * (i as f32 / segments as f32);
            Pos2::new(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(3.5_f32, accent)));

    // Small glowing dot at the leading tip
    let tip_angle = start_angle + sweep;
    let tip = Pos2::new(
        center.x + radius * tip_angle.cos(),
        center.y + radius * tip_angle.sin(),
    );
    painter.circle_filled(tip, 2.6, Color32::WHITE);

    // Keep animation smooth
    ui.ctx().request_repaint();
}

/// Render a darkened scrim and centered status card over `overlay_rect` whenever `sess`
/// is not connected. Leaves the top tab bar above `overlay_rect` fully interactive.
pub fn render_connection_overlay(
    ctx: &egui::Context,
    overlay_rect: Rect,
    sess: &ChatSession,
    palette: &ThemePalette,
) -> ConnectionOverlayAction {
    if sess.status == ConnectionStatus::Connected {
        return ConnectionOverlayAction::None;
    }

    let mut action = ConnectionOverlayAction::None;

    egui::Area::new(egui::Id::new(("connection_overlay", &sess.own_character)))
        .order(egui::Order::Middle)
        .fixed_pos(overlay_rect.min)
        .show(ctx, |ui| {
            // Darken the chat workspace and absorb clicks so the disconnected UI can't be poked
            let _ = ui.allocate_rect(overlay_rect, Sense::click());
            ui.painter().rect_filled(
                overlay_rect,
                0.0,
                Color32::from_rgba_unmultiplied(4, 6, 12, 192),
            );

            let card_w = 400.0_f32.min((overlay_rect.width() - 32.0).max(260.0));
            let card_h = match &sess.status {
                ConnectionStatus::Connecting => 180.0,
                ConnectionStatus::Reconnecting { .. } => 255.0,
                ConnectionStatus::FatalError(_) => 235.0,
                ConnectionStatus::Disconnected => 185.0,
                ConnectionStatus::Connected => 0.0,
            };
            let card_rect = Rect::from_center_size(overlay_rect.center(), Vec2::new(card_w, card_h));

            // Soft drop shadow + themed card
            ui.painter().rect_filled(
                card_rect.translate(Vec2::new(0.0, 8.0)),
                12.0,
                Color32::from_black_alpha(140),
            );
            let border_col = match &sess.status {
                ConnectionStatus::Reconnecting { .. } => palette.warning,
                ConnectionStatus::FatalError(_) => palette.danger,
                _ => palette.border,
            };
            ui.painter().rect(
                card_rect,
                10.0,
                palette.body_bg,
                Stroke::new(1.5_f32, border_col),
                egui::StrokeKind::Inside,
            );

            let inner = card_rect.shrink(20.0);
            let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner));
            card_ui.set_clip_rect(inner.expand(2.0));

            card_ui.vertical_centered(|ui| {
                match &sess.status {
                    ConnectionStatus::Connecting => {
                        ui.add_space(6.0);
                        paint_loading_spinner(ui, 22.0, palette.accent_hover, palette.panel_bg);
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(format!("Connecting as {}...", sess.own_character))
                                .family(bold_font_family())
                                .size(16.0)
                                .color(palette.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Signing in and syncing with F-Chat...")
                                .small()
                                .color(palette.text_muted),
                        );
                    }
                    ConnectionStatus::Reconnecting { attempt, wait_secs } => {
                        let remaining = sess.reconnect_remaining_secs();
                        let total = (*wait_secs).max(1) as f32;
                        let progress = (1.0 - (remaining as f32 / total)).clamp(0.0, 1.0);

                        ui.label(
                            RichText::new("⚠ Connection Failed")
                                .family(bold_font_family())
                                .size(17.0)
                                .color(palette.warning),
                        );
                        ui.add_space(6.0);

                        if let Some(err) = &sess.last_connection_error {
                            let preview: String = err.chars().take(140).collect();
                            egui::Frame::new()
                                .fill(palette.sidebar_bg)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(egui::Margin::symmetric(10, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(
                                        RichText::new(preview)
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                });
                            ui.add_space(8.0);
                        }

                        ui.label(
                            RichText::new(format!(
                                "Retrying in {}s... (attempt {})",
                                remaining, attempt
                            ))
                            .family(bold_font_family())
                            .color(palette.text_primary),
                        );
                        ui.add_space(6.0);

                        // Countdown progress bar
                        let bar_w = (ui.available_width() - 24.0).max(120.0);
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(bar_w, 6.0), Sense::hover());
                        ui.painter()
                            .rect_filled(bar_rect, 3.0, palette.panel_bg);
                        let fill_rect = Rect::from_min_size(
                            bar_rect.min,
                            Vec2::new(bar_rect.width() * progress, bar_rect.height()),
                        );
                        ui.painter()
                            .rect_filled(fill_rect, 3.0, palette.warning);

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let btns_w = 216.0_f32;
                            let pad = ((ui.available_width() - btns_w) * 0.5).max(0.0);
                            if pad > 0.0 {
                                ui.add_space(pad);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("↻ Retry Now")
                                            .family(bold_font_family())
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                action = ConnectionOverlayAction::RetryNow;
                            }
                            if ui.button("Characters").clicked() {
                                action = ConnectionOverlayAction::BackToCharacters;
                            }
                        });

                        // Tick countdown smoothly while waiting
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    ConnectionStatus::FatalError(err) => {
                        ui.label(
                            RichText::new("⚠ Connection Error")
                                .family(bold_font_family())
                                .size(17.0)
                                .color(palette.danger),
                        );
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .fill(palette.sidebar_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(err)
                                        .small()
                                        .color(palette.text_primary),
                                );
                            });
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let btns_w = 216.0_f32;
                            let pad = ((ui.available_width() - btns_w) * 0.5).max(0.0);
                            if pad > 0.0 {
                                ui.add_space(pad);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("↻ Retry")
                                            .family(bold_font_family())
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                action = ConnectionOverlayAction::RetryNow;
                            }
                            if ui.button("Characters").clicked() {
                                action = ConnectionOverlayAction::BackToCharacters;
                            }
                        });
                    }
                    ConnectionStatus::Disconnected => {
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Disconnected")
                                .family(bold_font_family())
                                .size(17.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!("{} is not connected to F-Chat.", sess.own_character))
                                .small()
                                .color(palette.text_muted),
                        );
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            let btns_w = 216.0_f32;
                            let pad = ((ui.available_width() - btns_w) * 0.5).max(0.0);
                            if pad > 0.0 {
                                ui.add_space(pad);
                            }
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("↻ Reconnect")
                                            .family(bold_font_family())
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .corner_radius(CornerRadius::same(6)),
                                )
                                .clicked()
                            {
                                action = ConnectionOverlayAction::RetryNow;
                            }
                            if ui.button("Characters").clicked() {
                                action = ConnectionOverlayAction::BackToCharacters;
                            }
                        });
                    }
                    ConnectionStatus::Connected => {}
                }
            });
        });

    action
}
