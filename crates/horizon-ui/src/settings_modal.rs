//! Modernized Settings modal with a wider layout and left-hand category sidebar.

use crate::audio;
use crate::fonts::{bold_font_family, font_label_for_path};
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_core::SoundId;
use fchat_protocol::CLIENT_VERSION;
use fchat_storage::{
    ChatLayoutMode, ColorblindMode, EmojiStyle, GeneralSettings, MediaEmbedPolicy, ThemeKind,
};
use std::path::PathBuf;

const SETTINGS_CATEGORIES: [(usize, &str); 6] = [
    (0, "Appearance"),
    (1, "Chat & BBCode"),
    (2, "Notifications & Pings"),
    (3, "Logging & Idle"),
    (4, "Image Uploader"),
    (5, "Visualiser"),
];

pub fn show_settings(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.84).clamp(780.0, 960.0);
    let modal_h = (screen.height() * 0.82).clamp(520.0, 660.0);

    let mut open = true;
    let mut done_clicked = false;
    show_centered_modal(
        ctx,
        "settings",
        "Feather Settings",
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            let body_h = (ui.available_height() - 48.0).max(260.0);
            let total_w = ui.available_width();
            let sidebar_w = 195.0_f32;
            let gap = 12.0_f32;
            let right_w = (total_w - sidebar_w - gap).max(340.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // ─── LEFT CATEGORY SIDEBAR ─────────────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_w, body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.sidebar_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(sidebar_w - 16.0);
                                ui.set_min_height(body_h - 16.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for (idx, label) in SETTINGS_CATEGORIES {
                                        let active = modals.settings_tab == idx;
                                        let btn_w = ui.available_width();
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(btn_w, 34.0),
                                            Sense::click(),
                                        );
                                        let fill = if active {
                                            palette.accent
                                        } else if resp.hovered() {
                                            palette.panel_bg
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        if fill != Color32::TRANSPARENT {
                                            ui.painter().rect_filled(rect, 7.0, fill);
                                        }
                                        if active {
                                            ui.painter().rect_stroke(
                                                rect,
                                                7.0,
                                                Stroke::new(1.0_f32, palette.accent_hover),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        let text_col = if active {
                                            Color32::WHITE
                                        } else if resp.hovered() {
                                            palette.text_primary
                                        } else {
                                            palette.text_muted
                                        };
                                        let font = if active {
                                            egui::FontId::new(13.5, bold_font_family())
                                        } else {
                                            egui::FontId::proportional(13.5)
                                        };
                                        let galley = ui.painter().layout_no_wrap(
                                            label.to_string(),
                                            font,
                                            text_col,
                                        );
                                        let text_pos = egui::pos2(
                                            rect.min.x + 12.0,
                                            rect.center().y - galley.size().y * 0.5,
                                        );
                                        ui.painter().galley(text_pos, galley, text_col);
                                        if resp.clicked() {
                                            modals.settings_tab = idx;
                                        }
                                    }

                                    ui.with_layout(
                                        egui::Layout::bottom_up(egui::Align::LEFT),
                                        |ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Feather v{CLIENT_VERSION}"
                                                ))
                                                .small()
                                                .color(palette.text_muted),
                                            );
                                        },
                                    );
                                });
                            });
                    },
                );

                // ─── RIGHT SETTINGS CONTENT PANE ───────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let cat_title = SETTINGS_CATEGORIES
                            .iter()
                            .find(|(i, _)| *i == modals.settings_tab)
                            .map(|(_, l)| *l)
                            .unwrap_or("Settings");
                        ui.label(
                            RichText::new(cat_title)
                                .family(bold_font_family())
                                .size(16.0)
                                .color(palette.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        let scroll_reserve = ui.spacing().scroll.bar_width
                            + ui.spacing().scroll.bar_inner_margin
                            + ui.spacing().scroll.bar_outer_margin
                            + 6.0;
                        let content_w = (right_w - scroll_reserve).max(300.0);
                        let scroll_h = (body_h - 38.0).max(200.0);

                        ScrollArea::vertical()
                            .id_salt(("settings_content_scroll", modals.settings_tab))
                            .max_height(scroll_h)
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                ui.spacing_mut().item_spacing.y = 5.0;
                                match modals.settings_tab {
                                    0 => render_appearance_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    1 => render_chat_bbcode_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    2 => render_notifications_tab(ui, modals, general),
                                    3 => render_logging_idle_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    4 => render_image_uploader_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    5 => crate::visualize_presets::render_visualiser_settings_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    _ => {}
                                }
                            });
                    },
                );
            });

            ui.add_space(6.0);
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("✓ Done").strong().color(Color32::WHITE))
                            .fill(palette.accent)
                            .min_size(Vec2::new(96.0, 28.0)),
                    )
                    .clicked()
                {
                    done_clicked = true;
                }
                ui.label(
                    RichText::new("Changes are saved automatically.")
                        .small()
                        .color(palette.text_muted),
                );
            });
        },
    );

    if !open || done_clicked {
        general.highlight_words = split_csv(&modals.hl_words_buf);
        general.highlight_users = split_csv(&modals.hl_users_buf);
        general.disallowed_tags = split_csv(&modals.disallowed_tags_buf);
        let dir_trimmed = modals.custom_log_dir_buf.trim();
        general.custom_log_dir = if dir_trimmed.is_empty() {
            None
        } else {
            Some(PathBuf::from(dir_trimmed))
        };
        actions.push(ModalAction::SaveGeneralSettings);
        modals.active = ActiveModal::None;
    }
}

fn render_appearance_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.horizontal(|ui| {
        ui.label("Theme:");
        egui::ComboBox::from_id_salt("set_theme_cb")
            .selected_text(general.theme.label())
            .show_ui(ui, |ui| {
                for t in ThemeKind::ALL {
                    ui.selectable_value(&mut general.theme, t, t.label());
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label("Emoji Style:");
        egui::ComboBox::from_id_salt("set_emoji_style_cb")
            .selected_text(general.emoji_style.label())
            .show_ui(ui, |ui| {
                for style in EmojiStyle::ALL {
                    ui.selectable_value(&mut general.emoji_style, style, style.label());
                }
            });
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(
            RichText::new("Preview:")
                .small()
                .color(palette.text_muted),
        );
        for em in ["👑", "🔥", "✨", "💎", "🌙", "⚡", "🎀", "🐾", "😍", "🦊", "🐺", "💜"] {
            crate::emoji::render::add_inline_emoji_for_style(
                ui,
                general.emoji_style,
                em,
                20.0,
                palette.text_primary,
            );
        }
    });
    ui.horizontal(|ui| {
        ui.label("Colorblind Mode:");
        egui::ComboBox::from_id_salt("set_cb_cb")
            .selected_text(general.colorblind_mode.label())
            .show_ui(ui, |ui| {
                for cb in ColorblindMode::ALL {
                    ui.selectable_value(&mut general.colorblind_mode, cb, cb.label());
                }
            });
    });
    ui.horizontal(|ui| {
        ui.label("Message Layout:");
        ui.selectable_value(&mut general.layout_mode, ChatLayoutMode::Modern, "Modern");
        ui.selectable_value(&mut general.layout_mode, ChatLayoutMode::Classic, "Classic");
    });
    ui.horizontal(|ui| {
        ui.label("Font Size:");
        ui.add(egui::Slider::new(&mut general.font_size, 11.0..=20.0));
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("UI Font:");
        ui.label(
            RichText::new(font_label_for_path(general.custom_font_path.as_deref()))
                .strong()
                .color(palette.accent_hover),
        );
        if ui.small_button("📂 Browse .ttf/.otf...").clicked() {
            actions.push(ModalAction::PickFontFile);
        }
        if general.custom_font_path.is_some() && ui.small_button("Reset").clicked() {
            general.custom_font_path = None;
        }
    });
    if let Some(err) = &modals.font_error {
        ui.colored_label(palette.danger, err);
    }
    ui.horizontal(|ui| {
        let search_w = (ui.available_width() - 95.0).max(200.0);
        ui.add(
            egui::TextEdit::singleline(&mut modals.font_search)
                .hint_text("Search installed system fonts (e.g. Noto, Fira, Open Sans, Inter)...")
                .desired_width(search_w),
        );
        ui.checkbox(&mut modals.show_all_fonts, "Show all");
    });
    let fq = modals.font_search.to_lowercase();
    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .inner_margin(egui::Margin::same(6))
        .corner_radius(6.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ScrollArea::vertical()
                .id_salt("font_picker_scroll")
                .max_height(130.0)
                .show(ui, |ui| {
                    let is_default = general.custom_font_path.is_none();
                    if fq.is_empty() || "roboto regular built-in default".contains(&fq) {
                        if ui
                            .selectable_label(is_default, "★ Roboto Regular (Built-in Default)")
                            .clicked()
                        {
                            general.custom_font_path = None;
                        }
                    }
                    let mut shown = 0usize;
                    for f in &modals.system_fonts {
                        if !fq.is_empty() {
                            if !f.display_name.to_lowercase().contains(&fq) {
                                continue;
                            }
                        } else if !modals.show_all_fonts && !f.recommended {
                            continue;
                        }
                        let selected = general.custom_font_path.as_deref() == Some(f.path.as_path());
                        let label = if f.recommended {
                            format!("★ {}", f.display_name)
                        } else {
                            f.display_name.clone()
                        };
                        if ui
                            .selectable_label(selected, label)
                            .on_hover_text(f.path.to_string_lossy())
                            .clicked()
                        {
                            general.custom_font_path = Some(f.path.clone());
                        }
                        shown += 1;
                        if shown >= 150 {
                            break;
                        }
                    }
                    if shown == 0 && !fq.is_empty() {
                        ui.label(
                            RichText::new(
                                "No matching fonts found. Try another search or click Browse.",
                            )
                            .small()
                            .color(palette.text_muted),
                        );
                    }
                });
        });
    ui.add_space(4.0);
    ui.checkbox(
        &mut general.message_grouping,
        "Group consecutive messages (Modern layout)",
    );
    ui.checkbox(
        &mut general.show_user_message_dividers,
        "Show divider line between messages from different users",
    );
    ui.checkbox(&mut general.show_avatars, "Show character avatars");
    ui.checkbox(
        &mut general.show_horizon_portraits,
        "Show Horizon / Rising custom portraits (images & videos)",
    );
    ui.checkbox(
        &mut general.show_horizon_name_colors,
        "Show Horizon custom name colors ([color=...]Horizon Color[/color])",
    );
    ui.checkbox(&mut general.animated_eicons, "Animate [eicon] GIFs");
    ui.checkbox(
        &mut general.show_gender_markers,
        "Show gender symbols next to names",
    );
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);
    ui.checkbox(
        &mut general.check_for_updates,
        "Check for new versions on GitHub at startup",
    );
    ui.horizontal(|ui| {
        let checking = modals.update_checker.checking;
        if ui
            .add_enabled(
                !checking,
                egui::Button::new(if checking {
                    "Checking GitHub..."
                } else {
                    "Check for Updates Now"
                }),
            )
            .clicked()
        {
            actions.push(ModalAction::CheckForUpdates);
        }
        if let Some((msg, is_err)) = &modals.update_checker.manual_status {
            ui.label(
                RichText::new(msg).small().color(if *is_err {
                    palette.danger
                } else {
                    palette.success
                }),
            );
        }
    });
}

fn render_chat_bbcode_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.checkbox(
        &mut general.enter_send,
        "Press Enter to send (Shift+Enter for newline)",
    );
    ui.checkbox(
        &mut general.spellcheck_enabled,
        "Enable spellcheck & red underlines in text inputs",
    );

    if general.spellcheck_enabled {
        egui::Frame::new()
            .fill(palette.sidebar_bg)
            .stroke(egui::Stroke::new(1.0_f32, palette.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("Spellcheck Languages")
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(2.0);
                ui.checkbox(
                    &mut general.spellcheck_en_us_enabled,
                    "English (US) — Built-in",
                );

                let mut remove_idx: Option<usize> = None;
                for (idx, lang) in general.spellcheck_languages.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut lang.enabled, &lang.code);
                        if ui
                            .small_button("×")
                            .on_hover_text("Remove dictionary")
                            .clicked()
                        {
                            remove_idx = Some(idx);
                        }
                    });
                }
                if let Some(idx) = remove_idx {
                    let removed = general.spellcheck_languages.remove(idx);
                    modals.spellcheck_status = Some((
                        format!("Removed dictionary '{}'.", removed.code),
                        false,
                    ));
                }

                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("+ Add Dictionary (.dic / .aff)...")
                        .on_hover_text(
                            "Select a downloaded Hunspell .dic or .aff file (its matching pair must be in the same folder)",
                        )
                        .clicked()
                    {
                        actions.push(ModalAction::PickSpellcheckDict);
                    }
                    if ui
                        .link(
                            RichText::new("Download more languages ↗")
                                .color(palette.accent_hover),
                        )
                        .on_hover_text(crate::spellcheck::DICTIONARIES_DOWNLOAD_URL)
                        .clicked()
                    {
                        actions.push(ModalAction::OpenUrl(
                            crate::spellcheck::DICTIONARIES_DOWNLOAD_URL.to_string(),
                        ));
                    }
                });
                ui.label(
                    RichText::new(
                        "Download both the .dic and .aff files for a language into the same folder, then select either file.",
                    )
                    .small()
                    .color(palette.text_muted),
                );
                if let Some((msg, is_err)) = &modals.spellcheck_status {
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new(msg)
                            .small()
                            .color(if *is_err {
                                palette.danger
                            } else {
                                palette.success
                            }),
                    );
                }
            });
        ui.add_space(4.0);
    }
    ui.checkbox(&mut general.use_12_hour_time, "Use 12-hour clock");
    ui.checkbox(&mut general.show_seconds, "Show seconds in timestamps");
    ui.checkbox(
        &mut general.event_messages_in_active_tab,
        "Mirror Console events to active conversation",
    );
    ui.checkbox(
        &mut general.show_signin_notifications,
        "Show friend/bookmark sign-in & status updates on Console",
    );
    ui.checkbox(
        &mut general.pm_status_messages,
        "Show status, sign-in & sign-out messages in PM conversations (not logged)",
    );
    ui.checkbox(
        &mut general.show_join_messages,
        "Show channel join/leave messages",
    );
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label("Inline media embeds:");
        egui::ComboBox::from_id_salt("media_embed_policy_combo")
            .selected_text(general.media_embed_policy.label())
            .width(230.0)
            .show_ui(ui, |ui| {
                for policy in MediaEmbedPolicy::ALL {
                    ui.selectable_value(&mut general.media_embed_policy, policy, policy.label());
                }
            });
    });
    ui.label(
        RichText::new(
            "Controls when image & GIF links auto-embed in chat. Can still be overridden per conversation.",
        )
        .small()
        .color(palette.text_muted),
    );
    ui.add_space(6.0);
    ui.label("Disallowed BBCode tags (comma-separated, e.g. eicon,color):");
    ui.add(
        egui::TextEdit::singleline(&mut modals.disallowed_tags_buf).desired_width(f32::INFINITY),
    );
}

fn render_notifications_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
) {
    ui.checkbox(&mut general.play_sound, "Play notification sounds");
    ui.horizontal(|ui| {
        ui.label("Volume:");
        ui.add(egui::Slider::new(&mut general.sound_volume, 0.0..=1.0));
        if ui.button("🔊 Test").clicked() {
            audio::play_sound(SoundId::Attention, general.sound_volume);
        }
    });
    ui.checkbox(
        &mut general.desktop_notifications,
        "Show OS desktop notifications",
    );
    ui.checkbox(
        &mut general.always_notify,
        "Notify even when window & tab are focused",
    );
    ui.checkbox(
        &mut general.highlight_self,
        "Highlight messages mentioning own character name",
    );
    ui.add_space(6.0);
    ui.label("Global Highlight Words (comma-separated):");
    ui.add(egui::TextEdit::singleline(&mut modals.hl_words_buf).desired_width(f32::INFINITY));
    ui.label("Watched/Highlighted Users (comma-separated):");
    ui.add(egui::TextEdit::singleline(&mut modals.hl_users_buf).desired_width(f32::INFINITY));
}

fn render_logging_idle_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.checkbox(&mut general.log_messages, "Log Private Messages & Console");
    ui.checkbox(&mut general.log_channels, "Log Channel Messages");
    ui.checkbox(&mut general.log_ads, "Log Channel RP Ads");
    ui.horizontal(|ui| {
        ui.label("Auto-idle timer (minutes, 0 = disabled):");
        ui.add(egui::DragValue::new(&mut general.idle_timer_minutes).range(0..=1440));
    });
    ui.separator();
    ui.label(
        RichText::new("Log Directory (leave empty for default Feather data folder):").strong(),
    );
    ui.horizontal(|ui| {
        let dir_w = (ui.available_width() - 170.0).max(200.0);
        ui.add(
            egui::TextEdit::singleline(&mut modals.custom_log_dir_buf)
                .hint_text("Default (~/.local/share/feather)")
                .desired_width(dir_w),
        );
        if ui.button("📂 Browse...").clicked() {
            actions.push(ModalAction::PickLogDir);
        }
        if ui.button("Reset").clicked() {
            modals.custom_log_dir_buf.clear();
        }
    });
    if !modals.detected_horizon_dirs.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Detected Horizon folders:")
                    .small()
                    .color(palette.text_muted),
            );
            for dir in modals.detected_horizon_dirs.clone() {
                let label = dir.to_string_lossy().into_owned();
                if ui
                    .small_button(&label)
                    .on_hover_text("Use this Horizon data folder directly")
                    .clicked()
                {
                    modals.custom_log_dir_buf = label;
                }
            }
        });
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui.button("📦 Import, Export & Auto-Backups...").clicked() {
            modals.backup_inventory_loaded = false;
            modals.active = ActiveModal::ImportBackup;
        }
    });
    ui.label(
        RichText::new("Logs are saved in Horizon's exact binary <key> + <key>.idx format.")
            .small()
            .color(palette.text_muted),
    );
}

fn render_image_uploader_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let up = &mut general.image_uploader;
    ui.checkbox(
        &mut up.enabled,
        "Enable drag-and-drop & Ctrl+V image uploading in conversations",
    );
    ui.add_space(4.0);

    let active_label = match up.active_provider.as_str() {
        "catbox" => "Catbox (catbox.moe)".to_string(),
        "imgchest" => "ImgChest (api.imgchest.com)".to_string(),
        other => format!(
            "ShareX: {}",
            other.strip_prefix("sharex:").unwrap_or(other)
        ),
    };
    ui.horizontal(|ui| {
        ui.label("Active Uploader:");
        egui::ComboBox::from_id_salt("img_uploader_provider_cb")
            .width(280.0)
            .selected_text(active_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut up.active_provider,
                    "catbox".to_string(),
                    "Catbox (catbox.moe)",
                );
                ui.selectable_value(
                    &mut up.active_provider,
                    "imgchest".to_string(),
                    "ImgChest (api.imgchest.com)",
                );
                for sx in &up.sharex_uploaders {
                    let name = sx.display_name();
                    let key = format!("sharex:{name}");
                    ui.selectable_value(
                        &mut up.active_provider,
                        key,
                        format!("ShareX: {name}"),
                    );
                }
            });
        if ui
            .add_enabled(
                !modals.uploader_test_busy,
                egui::Button::new("Test Active"),
            )
            .clicked()
        {
            actions.push(ModalAction::TestImageUploader(None));
        }
    });

    if modals.uploader_test_busy {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Uploading test image...")
                    .small()
                    .color(palette.text_muted),
            );
        });
    } else if let Some(res) = &modals.uploader_test_result {
        match res {
            Ok(url) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("✓ Test succeeded:")
                            .small()
                            .color(palette.success),
                    );
                    if ui.link(RichText::new(url).small()).clicked() {
                        actions.push(ModalAction::OpenUrl(url.clone()));
                    }
                });
            }
            Err(err) => {
                ui.label(
                    RichText::new(format!("✗ Test failed: {err}"))
                        .small()
                        .color(palette.danger),
                );
            }
        }
    }

    ui.separator();
    ui.label(RichText::new("Built-in Providers").strong());
    ui.horizontal(|ui| {
        ui.label("Catbox Userhash (optional):");
        ui.add(
            egui::TextEdit::singleline(&mut up.catbox_userhash)
                .hint_text("Leave empty for anonymous Catbox uploads")
                .desired_width(280.0),
        );
    });
    ui.horizontal(|ui| {
        ui.label("ImgChest API Key:");
        ui.add(
            egui::TextEdit::singleline(&mut up.imgchest_api_key)
                .password(true)
                .hint_text("Bearer token from imgchest.com")
                .desired_width(280.0),
        );
    });

    ui.separator();
    ui.horizontal(|ui| {
        ui.label(RichText::new("ShareX Custom Uploaders (.sxcu)").strong());
        if ui.button("📂 Import .sxcu File...").clicked() {
            actions.push(ModalAction::PickSxcuFile);
        }
    });
    ui.label(
        RichText::new(
            "Supports ShareX .sxcu JSON configs with RequestMethod, RequestURL, Headers, Arguments, FileFormName, and $json:...$ / {json:...} URL patterns.",
        )
        .small()
        .color(palette.text_muted),
    );
    if let Some((msg, is_err)) = &modals.sxcu_status {
        ui.label(
            RichText::new(msg).small().color(if *is_err {
                palette.danger
            } else {
                palette.success
            }),
        );
    }

    let mut remove_idx: Option<usize> = None;
    let mut activate_key: Option<String> = None;
    let mut test_key: Option<String> = None;
    if up.sharex_uploaders.is_empty() {
        ui.label(
            RichText::new("No custom ShareX uploaders imported yet.")
                .small()
                .color(palette.text_muted),
        );
    } else {
        for (idx, sx) in up.sharex_uploaders.iter().enumerate() {
            let name = sx.display_name();
            let key = format!("sharex:{name}");
            let is_active = up.active_provider == key;
            egui::Frame::new()
                .fill(palette.sidebar_bg)
                .stroke(Stroke::new(
                    1.0_f32,
                    if is_active {
                        palette.accent
                    } else {
                        palette.border
                    },
                ))
                .inner_margin(egui::Margin::symmetric(8, 5))
                .corner_radius(6.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&name).strong().color(if is_active {
                                    palette.accent_hover
                                } else {
                                    palette.text_primary
                                }),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    sx.request_method, sx.request_url
                                ))
                                .small()
                                .color(palette.text_muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Remove").clicked() {
                                remove_idx = Some(idx);
                            }
                            if ui
                                .add_enabled(
                                    !modals.uploader_test_busy,
                                    egui::Button::new("Test").small(),
                                )
                                .clicked()
                            {
                                test_key = Some(key.clone());
                            }
                            if !is_active && ui.small_button("Use").clicked() {
                                activate_key = Some(key.clone());
                            }
                        });
                    });
                });
        }
    }
    if let Some(k) = activate_key {
        up.active_provider = k;
    }
    if let Some(k) = test_key {
        actions.push(ModalAction::TestImageUploader(Some(k)));
    }
    if let Some(idx) = remove_idx {
        let removed_key = format!("sharex:{}", up.sharex_uploaders[idx].display_name());
        up.sharex_uploaders.remove(idx);
        if up.active_provider == removed_key {
            up.active_provider = "catbox".into();
        }
    }

    egui::CollapsingHeader::new("Paste .sxcu JSON manually")
        .default_open(false)
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::multiline(&mut modals.sxcu_paste_buf)
                    .desired_rows(5)
                    .desired_width(f32::INFINITY)
                    .code_editor()
                    .hint_text("Paste contents of a ShareX .sxcu file here..."),
            );
            if ui.button("Add Custom Uploader").clicked() {
                match crate::uploader::parse_sxcu(&modals.sxcu_paste_buf) {
                    Ok(cfg) => {
                        let name = cfg.display_name();
                        up.sharex_uploaders
                            .retain(|u| !u.display_name().eq_ignore_ascii_case(&name));
                        up.sharex_uploaders.push(cfg);
                        up.active_provider = format!("sharex:{name}");
                        modals.sxcu_paste_buf.clear();
                        modals.sxcu_status =
                            Some((format!("Imported ShareX uploader '{name}'."), false));
                    }
                    Err(err) => {
                        modals.sxcu_status = Some((err, true));
                    }
                }
            }
        });

    ui.separator();
    ui.label(RichText::new("Image Optimization & Link Format").strong());
    ui.checkbox(
        &mut up.optimize_images,
        "Smart optimize before upload (resize large images, opaque PNG → JPEG, preserve GIFs & alpha)",
    );
    if up.optimize_images {
        ui.horizontal(|ui| {
            ui.label("Max dimension (px):");
            ui.add(
                egui::DragValue::new(&mut up.max_dimension)
                    .range(256..=8192)
                    .speed(16),
            );
            ui.add_space(12.0);
            ui.label("JPEG Quality:");
            ui.add(egui::Slider::new(&mut up.jpeg_quality, 50..=100));
        });
    }
    ui.checkbox(
        &mut up.wrap_in_url_tag,
        "Wrap uploaded link in [url=...]Image[/url] BBCode tag",
    );
}

fn split_csv(s: &str) -> Vec<String> {
    s.split(',')
        .map(|w| w.trim().to_string())
        .filter(|w| !w.is_empty())
        .collect()
}
