//! Modernized Ad Launcher modal (`ActiveModal::AdLauncher`):
//! - Active campaign status banner with one-click Stop All Ads
//! - Toggleable tag pills with live matching ad count
//! - Two-column target channel selector with Ad-channel quick selection & mode badges
//! - Schedule & rotation card

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, RichText, ScrollArea, Stroke, Vec2};
use fchat_core::ChatSession;
use fchat_protocol::ChannelMode;

pub fn show_ad_launcher(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    palette: &ThemePalette,
) {
    let mut open = true;
    let mut close_clicked = false;
    let mut open_center = false;
    let mut start_campaign = false;
    let mut stop_campaign = false;

    if modals.launcher_timeout_mins == 0 {
        modals.launcher_timeout_mins = 180;
    }
    if modals.launcher_interval_mins == 0 {
        modals.launcher_interval_mins = 10;
    }

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.72).clamp(620.0, 780.0).min(screen.width() - 32.0);
    let modal_h = (screen.height() * 0.80).clamp(520.0, 660.0).min(screen.height() - 32.0);

    show_centered_modal(
        ctx,
        "ad_launcher",
        format!("Ad Launcher — {}", sess.own_character),
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            // Active Campaign Banner
            if sess.has_active_ads() {
                let green = Color32::from_rgb(72, 196, 120);
                egui::Frame::new()
                    .fill(Color32::from_rgba_unmultiplied(72, 196, 120, 28))
                    .stroke(Stroke::new(1.0_f32, green))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(egui::Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("● An ad campaign is currently running.")
                                    .family(bold_font_family())
                                    .color(green),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("⏹ Stop All Ads")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(palette.danger)
                                        .corner_radius(CornerRadius::same(5)),
                                    )
                                    .clicked()
                                {
                                    stop_campaign = true;
                                }
                            });
                        });
                    });
                ui.add_space(8.0);
            }

            let enabled_ads: Vec<_> = sess
                .char_settings
                .ads
                .iter()
                .filter(|a| !a.disabled && !a.content.trim().is_empty())
                .collect();

            let mut all_tags: Vec<String> = enabled_ads
                .iter()
                .flat_map(|a| a.tags.iter().cloned())
                .collect();
            all_tags.sort_by_key(|t| t.to_lowercase());
            all_tags.dedup();

            let matching_ads_count = if modals.launcher_tags.is_empty() {
                enabled_ads.len()
            } else {
                enabled_ads
                    .iter()
                    .filter(|a| a.tags.iter().any(|t| modals.launcher_tags.contains(t)))
                    .count()
            };

            // ─── CARD 1: SELECT AD TAGS ─────────────────────────────────
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("1. Select Ad Tags")
                                .family(bold_font_family())
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new(format!(
                                "({matching_ads_count} matching ad{})",
                                if matching_ads_count == 1 { "" } else { "s" }
                            ))
                            .small()
                            .color(if matching_ads_count > 0 {
                                palette.accent_hover
                            } else {
                                palette.warning
                            }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !modals.launcher_tags.is_empty()
                                && ui.small_button("Clear").clicked()
                            {
                                modals.launcher_tags.clear();
                            }
                            if !all_tags.is_empty() && ui.small_button("All").clicked() {
                                modals.launcher_tags = all_tags.iter().cloned().collect();
                            }
                        });
                    });
                    ui.label(
                        RichText::new("Leave empty to rotate through all enabled ads.")
                            .small()
                            .color(palette.text_muted),
                    );
                    ui.add_space(6.0);

                    if all_tags.is_empty() {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("No enabled ads yet.")
                                    .italics()
                                    .color(palette.text_muted),
                            );
                            if ui.small_button("Create ads in Ad Center →").clicked() {
                                open_center = true;
                            }
                        });
                    } else {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for t in &all_tags {
                                let sel = modals.launcher_tags.contains(t);
                                let fill = if sel {
                                    palette.accent
                                } else {
                                    palette.sidebar_bg
                                };
                                let fg = if sel {
                                    Color32::WHITE
                                } else {
                                    palette.text_primary
                                };
                                let stroke = if sel {
                                    Stroke::new(1.0_f32, palette.accent)
                                } else {
                                    Stroke::new(1.0_f32, palette.border)
                                };
                                if ui
                                    .add(
                                        egui::Button::new(RichText::new(t).small().color(fg))
                                            .fill(fill)
                                            .stroke(stroke)
                                            .corner_radius(CornerRadius::same(12)),
                                    )
                                    .clicked()
                                {
                                    if sel {
                                        modals.launcher_tags.remove(t);
                                    } else {
                                        modals.launcher_tags.insert(t.clone());
                                    }
                                }
                            }
                        });
                    }
                });

            ui.add_space(8.0);

            // ─── CARD 2: SELECT TARGET CHANNELS ─────────────────────────
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let joined_chans: Vec<(String, String, ChannelMode)> = sess
                        .channel_convs
                        .iter()
                        .filter_map(|conv| {
                            let cid = conv.channel_id.clone()?;
                            let mode = sess
                                .channels
                                .get(&cid.to_lowercase())
                                .map(|c| c.mode)
                                .unwrap_or(ChannelMode::Both);
                            Some((cid, conv.name.clone(), mode))
                        })
                        .collect();

                    let selected_chan_count = joined_chans
                        .iter()
                        .filter(|(cid, _, _)| modals.launcher_channels.contains(cid))
                        .count();

                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("2. Target Channels")
                                .family(bold_font_family())
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("({selected_chan_count} selected)"))
                                .small()
                                .color(palette.accent_hover),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !modals.launcher_channels.is_empty()
                                && ui.small_button("None").clicked()
                            {
                                modals.launcher_channels.clear();
                            }
                            if !joined_chans.is_empty() && ui.small_button("All").clicked() {
                                modals.launcher_channels = joined_chans
                                    .iter()
                                    .filter(|(_, _, m)| *m != ChannelMode::Chat)
                                    .map(|(cid, _, _)| cid.clone())
                                    .collect();
                            }
                            if ui
                                .small_button("Ad Channels")
                                .on_hover_text("Select all joined channels that allow RP ads")
                                .clicked()
                            {
                                modals.launcher_channels = joined_chans
                                    .iter()
                                    .filter(|(_, _, m)| *m == ChannelMode::Ads || *m == ChannelMode::Both)
                                    .map(|(cid, _, _)| cid.clone())
                                    .collect();
                            }
                        });
                    });
                    ui.add_space(6.0);

                    if joined_chans.is_empty() {
                        ui.label(
                            RichText::new("Join at least one channel first to launch ads.")
                                .italics()
                                .color(palette.text_muted),
                        );
                    } else {
                        ScrollArea::vertical()
                            .id_salt("ad_launcher_channels_scroll")
                            .max_height(175.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.columns(2, |cols| {
                                    for (idx, (cid, cname, mode)) in joined_chans.iter().enumerate() {
                                        let col = &mut cols[idx % 2];
                                        let chat_only = *mode == ChannelMode::Chat;
                                        let mut sel = modals.launcher_channels.contains(cid);
                                        col.horizontal(|ui| {
                                            let resp = ui.add_enabled(
                                                !chat_only,
                                                egui::Checkbox::new(&mut sel, cname),
                                            );
                                            if resp.changed() {
                                                if sel {
                                                    modals.launcher_channels.insert(cid.clone());
                                                } else {
                                                    modals.launcher_channels.remove(cid);
                                                }
                                            }
                                            let (badge, bcol) = match mode {
                                                ChannelMode::Ads => ("ADS", palette.accent_hover),
                                                ChannelMode::Both => ("BOTH", palette.text_muted),
                                                ChannelMode::Chat => ("CHAT ONLY", palette.danger),
                                            };
                                            ui.label(RichText::new(badge).size(9.5).color(bcol));
                                        });
                                    }
                                });
                            });
                    }
                });

            ui.add_space(8.0);

            // ─── CARD 3: SCHEDULE & ROTATION ────────────────────────────
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("3. Schedule & Rotation")
                            .family(bold_font_family())
                            .color(palette.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.checkbox(&mut modals.launcher_random, "Randomize ad rotation order");
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Campaign duration:");
                        ui.add(
                            egui::Slider::new(&mut modals.launcher_timeout_mins, 30..=180)
                                .suffix(" min"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Min post interval:");
                        ui.add(
                            egui::Slider::new(&mut modals.launcher_interval_mins, 10..=60)
                                .suffix(" min"),
                        );
                    });
                });

            ui.add_space(10.0);

            // ─── BOTTOM ACTION BAR ──────────────────────────────────────
            let can_start = matching_ads_count > 0 && !modals.launcher_channels.is_empty();
            ui.horizontal(|ui| {
                let start_btn = egui::Button::new(
                    RichText::new("▶ Start Ad Campaign")
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(palette.accent)
                .corner_radius(CornerRadius::same(6));
                if ui
                    .add_enabled(can_start, start_btn)
                    .on_disabled_hover_text(
                        "Select at least 1 enabled ad and 1 target channel to start.",
                    )
                    .clicked()
                {
                    start_campaign = true;
                }

                if ui
                    .add(
                        egui::Button::new("✎ Edit Ads (Ad Center)")
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    open_center = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        close_clicked = true;
                    }
                });
            });
        },
    );

    if stop_campaign {
        sess.stop_all_ads();
    }
    if start_campaign {
        let tags: Vec<String> = modals.launcher_tags.iter().cloned().collect();
        let chans: Vec<String> = modals.launcher_channels.iter().cloned().collect();
        sess.launch_ad_campaign(
            &tags,
            &chans,
            modals.launcher_random,
            modals.launcher_timeout_mins,
            modals.launcher_interval_mins,
        );
        modals.active = ActiveModal::None;
    } else if open_center {
        modals.active = ActiveModal::AdCenter;
    } else if !open || close_clicked {
        modals.active = ActiveModal::None;
    }
}
