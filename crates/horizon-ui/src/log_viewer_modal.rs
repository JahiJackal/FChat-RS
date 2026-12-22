//! Dedicated Log Viewer modal (`ActiveModal::LogViewer`) with full chat-style BBCode rendering.

use crate::bbcode_render::{render_bbcode, BBCodeAction, BBCodeRenderCtx};
use crate::chat_overlays::{format_message_timestamp, render_date_divider};
use crate::hover_card::check_character_hover;
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use chrono::Local;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke};
use fchat_bbcode::BBCodeParser;
use fchat_core::ChatSession;
use fchat_protocol::Gender;
use fchat_storage::{format_day_number, GeneralSettings, LogMessageType, LogStore};
use std::collections::{HashMap, HashSet};

fn push_log_bbcode_action(act: BBCodeAction, actions: &mut Vec<ModalAction>) {
    match act {
        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
        BBCodeAction::JoinChannel(c) => actions.push(ModalAction::JoinChannel(c)),
        BBCodeAction::OpenUrl(u) => actions.push(ModalAction::OpenUrl(u)),
        BBCodeAction::OpenMediaLightbox(u) => actions.push(ModalAction::OpenMediaLightbox(u)),
        BBCodeAction::TogglePinEIcon { name, global } => {
            actions.push(ModalAction::TogglePinEIcon { name, global })
        }
        BBCodeAction::VisualizeMeasurement {
            label,
            cm,
            image_url,
        } => {
            actions.push(ModalAction::VisualizeMeasurement {
                label,
                cm,
                subject: None,
                preferred_shape: None,
                image_url,
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn show_log_viewer_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    session: Option<&ChatSession>,
    log_store: &LogStore,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let mut open = true;
    show_centered_modal(
        ctx,
        "log_viewer",
        "Log Viewer (Horizon-Compatible Binary Logs)",
        [920.0, 640.0],
        palette,
        &mut open,
        |ui| {
            let chars = log_store.list_characters();
            if modals.log_char.is_empty() && !chars.is_empty() {
                modals.log_char = chars[0].clone();
            }

            ui.horizontal(|ui| {
                ui.label("Character:");
                egui::ComboBox::from_id_salt("log_char_cb")
                    .selected_text(if modals.log_char.is_empty() {
                        "(none)"
                    } else {
                        &modals.log_char
                    })
                    .show_ui(ui, |ui| {
                        for c in &chars {
                            if ui
                                .selectable_value(&mut modals.log_char, c.clone(), c)
                                .clicked()
                            {
                                modals.log_conv_key.clear();
                                modals.log_day = None;
                                modals.log_loaded_key.clear();
                            }
                        }
                    });

                let convs = if !modals.log_char.is_empty() {
                    log_store.list_conversations(&modals.log_char)
                } else {
                    Vec::new()
                };
                if modals.log_conv_key.is_empty() && !convs.is_empty() {
                    modals.log_conv_key = convs[0].key.clone();
                }

                ui.label("Conversation:");
                let selected_conv_name = convs
                    .iter()
                    .find(|c| c.key == modals.log_conv_key)
                    .map(|c| c.name.as_str())
                    .unwrap_or("(none)");
                egui::ComboBox::from_id_salt("log_conv_cb")
                    .selected_text(selected_conv_name)
                    .show_ui(ui, |ui| {
                        for c in &convs {
                            if ui
                                .selectable_value(&mut modals.log_conv_key, c.key.clone(), &c.name)
                                .clicked()
                            {
                                modals.log_day = None;
                                modals.log_loaded_key.clear();
                            }
                        }
                    });

                let reload_sig = format!(
                    "{}:{}:{:?}",
                    modals.log_char, modals.log_conv_key, modals.log_day
                );
                if reload_sig != modals.log_loaded_key
                    && !modals.log_char.is_empty()
                    && !modals.log_conv_key.is_empty()
                {
                    modals.log_loaded_key = reload_sig;
                    modals.log_days = log_store
                        .read_index(&modals.log_char, &modals.log_conv_key)
                        .map(|(_, e)| e.into_iter().map(|d| d.day_number).collect())
                        .unwrap_or_default();
                    modals.log_records = log_store
                        .get_logs_for_day(&modals.log_char, &modals.log_conv_key, modals.log_day)
                        .unwrap_or_default();
                }

                ui.label("Date:");
                let day_lbl = modals
                    .log_day
                    .map(format_day_number)
                    .unwrap_or_else(|| "All Dates".into());
                egui::ComboBox::from_id_salt("log_day_cb")
                    .selected_text(day_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_value(&mut modals.log_day, None, "All Dates")
                            .clicked()
                        {
                            modals.log_loaded_key.clear();
                        }
                        for &d in &modals.log_days {
                            if ui
                                .selectable_value(&mut modals.log_day, Some(d), format_day_number(d))
                                .clicked()
                            {
                                modals.log_loaded_key.clear();
                            }
                        }
                    });
            });

            ui.horizontal(|ui| {
                ui.label("Search:");
                ui.add(egui::TextEdit::singleline(&mut modals.log_search).desired_width(300.0));
                ui.label(
                    RichText::new(format!("{} records", modals.log_records.len()))
                        .small()
                        .color(palette.text_muted),
                );
                if ui.button("📋 Copy Filtered").clicked() {
                    let q = modals.log_search.to_lowercase();
                    let dump: String = modals
                        .log_records
                        .iter()
                        .filter(|r| {
                            q.is_empty()
                                || r.text.to_lowercase().contains(&q)
                                || r.sender.to_lowercase().contains(&q)
                        })
                        .map(|r| {
                            let ts = r.time.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S");
                            if r.sender.is_empty() {
                                format!("[{ts}] {}", r.text)
                            } else {
                                format!("[{ts}] {}: {}", r.sender, r.text)
                            }
                        })
                        .collect::<Vec<_>>()
                        .join("\n");
                    ui.ctx().copy_text(dump);
                }
                if ui.button("📦 Backups").clicked() {
                    modals.backup_inventory_loaded = false;
                    modals.active = ActiveModal::ImportBackup;
                }
            });
            ui.separator();

            let q = modals.log_search.to_lowercase();
            let parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
            let today = Local::now().date_naive();
            let empty_chars = HashMap::new();
            let chars_guard = session.map(|s| s.characters_read());
            let chars_ref = chars_guard.as_deref().unwrap_or(&empty_chars);

            let scroll_reserve = ui.spacing().scroll.bar_width
                + ui.spacing().scroll.bar_inner_margin
                + ui.spacing().scroll.bar_outer_margin
                + 6.0;
            let feed_w = (ui.available_width() - scroll_reserve).max(240.0);
            let viewport_top_y = ui.cursor().min.y;
            let viewport_bot_y = viewport_top_y + ui.available_height();

            ScrollArea::vertical()
                .id_salt(("log_viewer_scroll", &modals.log_char, &modals.log_conv_key))
                .drag_to_scroll(false)
                .auto_shrink([false, false])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| {
                    ui.set_min_width(feed_w);
                    ui.set_max_width(feed_w);

                    let mut prev_date: Option<chrono::NaiveDate> = None;
                    for (idx, rec) in modals.log_records.iter().enumerate() {
                        if !q.is_empty()
                            && !rec.text.to_lowercase().contains(&q)
                            && !rec.sender.to_lowercase().contains(&q)
                        {
                            continue;
                        }

                        let local_dt = rec.time.with_timezone(&Local);
                        let rec_date = local_dt.date_naive();
                        if prev_date != Some(rec_date) {
                            render_date_divider(ui, rec_date, today, palette);
                            prev_date = Some(rec_date);
                        }

                        let row_top_y = ui.cursor().min.y;
                        let is_visible = row_top_y >= viewport_top_y - 400.0
                            && row_top_y <= viewport_bot_y + 120.0;
                        images.set_fetch_priority(if is_visible {
                            100_000_u32.saturating_add(idx as u32)
                        } else {
                            idx as u32
                        });

                        let ts = format_message_timestamp(
                            local_dt,
                            today,
                            general.use_12_hour_time,
                            general.show_seconds,
                        );
                        let bg = match rec.msg_type {
                            LogMessageType::Warn | LogMessageType::Bcast => palette.warn_bg,
                            LogMessageType::Ad => palette.ad_bg,
                            _ => Color32::TRANSPARENT,
                        };
                        let sender_color = if let Some(cc) =
                            images.effective_name_color_override(&rec.sender)
                        {
                            palette.character_name_color(
                                Gender::None,
                                Some(cc),
                                general.colorblind_mode,
                                general.show_horizon_name_colors,
                            )
                        } else {
                            chars_ref
                                .get(&rec.sender.to_lowercase())
                                .map(|c| {
                                    palette
                                        .gender_color(c.effective_gender(), general.colorblind_mode)
                                })
                                .unwrap_or(palette.text_primary)
                        };

                        let nodes = parser.parse(&rec.text);
                        let scope = format!(
                            "log:{}:{}:{}",
                            modals.log_char, modals.log_conv_key, idx
                        );

                        egui::Frame::new()
                            .fill(bg)
                            .stroke(Stroke::NONE)
                            .inner_margin(egui::Margin::symmetric(8, 4))
                            .corner_radius(5.0)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                if rec.msg_type == LogMessageType::Event {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(format!("[{ts}]"))
                                                .small()
                                                .color(palette.text_muted),
                                        );
                                        let mut rctx = BBCodeRenderCtx {
                                            palette,
                                            colorblind: general.colorblind_mode,
                                            show_gender_markers: general.show_gender_markers,
                                            animated_eicons: general.animated_eicons,
                                            base_font_size: general.font_size * 0.9,
                                            characters: chars_ref,
                                            images,
                                            revealed_spoilers,
                                            scope_id: &scope,
                                            hover_preview_links: true,
                                            inlines: None,
                                            underline_users: true,
                                            pinned_eicons: &general.pinned_eicons,
                                            char_pinned_eicons: session
                                                .map(|s| s.char_settings.favorite_eicons.as_slice())
                                                .unwrap_or(&[]),
                                        };
                                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                            push_log_bbcode_action(act, actions);
                                        }
                                    });
                                } else {
                                    ui.horizontal_top(|ui| {
                                        if general.show_avatars && !rec.sender.is_empty() {
                                            if let Some((tex, sz)) =
                                                images.get_or_load_avatar(ui.ctx(), &rec.sender)
                                            {
                                                let resp = add_avatar_image(
                                                    ui,
                                                    &tex,
                                                    sz,
                                                    32.0,
                                                    5.0,
                                                    Sense::click(),
                                                );
                                                check_character_hover(ui, &resp, &rec.sender);
                                                if resp.clicked() {
                                                    actions.push(ModalAction::OpenProfile(
                                                        rec.sender.clone(),
                                                    ));
                                                }
                                            } else {
                                                let (rect, _) = ui.allocate_exact_size(
                                                    egui::Vec2::splat(32.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter()
                                                    .rect_filled(rect, 5.0, palette.panel_bg);
                                            }
                                        }
                                        ui.vertical(|ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                if !rec.sender.is_empty() {
                                                    let sender_vanished =
                                                        general.is_vanished(&rec.sender);
                                                    let display_col = if sender_vanished {
                                                        palette.vanished_name_color()
                                                    } else {
                                                        sender_color
                                                    };
                                                    let resp = ui.add(
                                                        egui::Label::new(
                                                            crate::theme::character_name_layout_job(
                                                                "",
                                                                &rec.sender,
                                                                "",
                                                                sender_vanished,
                                                                general.character_prefix(&rec.sender),
                                                                display_col,
                                                                general.font_size,
                                                                false,
                                                                false,
                                                            ),
                                                        )
                                                        .selectable(false)
                                                        .sense(Sense::click()),
                                                    );
                                                    check_character_hover(ui, &resp, &rec.sender);
                                                    if resp.clicked() {
                                                        actions.push(ModalAction::OpenProfile(
                                                            rec.sender.clone(),
                                                        ));
                                                    }
                                                }
                                                let tag = match rec.msg_type {
                                                    LogMessageType::Ad => "AD",
                                                    LogMessageType::Warn => "WARN",
                                                    LogMessageType::Roll => "ROLL",
                                                    LogMessageType::Bcast => "BROADCAST",
                                                    LogMessageType::Action => "ACTION",
                                                    _ => "",
                                                };
                                                if !tag.is_empty() {
                                                    ui.label(
                                                        RichText::new(format!("[{tag}]"))
                                                            .small()
                                                            .color(palette.warning),
                                                    );
                                                }
                                                ui.label(
                                                    RichText::new(&ts)
                                                        .small()
                                                        .color(palette.text_muted),
                                                );
                                            });

                                            let mut rctx = BBCodeRenderCtx {
                                                palette,
                                                colorblind: general.colorblind_mode,
                                                show_gender_markers: general.show_gender_markers,
                                                animated_eicons: general.animated_eicons,
                                                base_font_size: general.font_size,
                                                characters: chars_ref,
                                                images,
                                                revealed_spoilers,
                                                scope_id: &scope,
                                                hover_preview_links: true,
                                                inlines: None,
                                                underline_users: true,
                                                pinned_eicons: &general.pinned_eicons,
                                            char_pinned_eicons: session
                                                .map(|s| s.char_settings.favorite_eicons.as_slice())
                                                .unwrap_or(&[]),
                                            };
                                            if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                                push_log_bbcode_action(act, actions);
                                            }
                                        });
                                    });
                                }
                            });
                    }
                    images.reset_fetch_priority();
                });
        },
    );

    if !open {
        modals.active = ActiveModal::None;
    }
}
