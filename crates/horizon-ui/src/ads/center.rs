//! Modernized Ad Center modal (`ActiveModal::AdCenter`):
//! - Left panel: filterable saved ad cards with full rendered BBCode, tag chips,
//!   Active/Disabled status pills, duplicate, and delete controls.
//! - Right panel: BBCode editor with full formatting toolbar, inline color picker,
//!   keyboard shortcuts, spellcheck + right-click menu, byte counter, and live BBCode preview.

use super::forward_bbcode_action;
use super::toolbar::render_ad_bbcode_toolbar;
use crate::bbcode_render::{intercept_bbcode_url_paste, render_bbcode, BBCodeRenderCtx};
use crate::fonts::bold_font_family;
use crate::media::ImageCache;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, RichText, ScrollArea, Stroke, Vec2};
use fchat_bbcode::{truncate_bbcode_safe, BBCodeParser};
use fchat_core::ChatSession;
use fchat_storage::{AdEntry, GeneralSettings};
use std::collections::HashSet;
use uuid::Uuid;

const AD_COLOR_PICKER_OPEN_ID: &str = "ad_center_color_picker_open";
const AD_COLOR_PICKER_BUF_ID: &str = "ad_center_color_picker_buf";
const AD_SHOW_PREVIEW_ID: &str = "ad_center_show_preview";
const AD_FILTER_ID: &str = "ad_center_filter_text";
const AD_SAVED_UNTIL_ID: &str = "ad_center_saved_until";

fn parse_tags(raw: &str) -> Vec<String> {
    let mut tags: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if tags.is_empty() {
        tags.push("default".into());
    }
    tags
}

#[allow(clippy::too_many_arguments)]
pub fn show_ad_center(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    // Auto-select first ad if none is selected yet and ads exist
    if modals.ad_edit_id.is_none() {
        if let Some(first) = sess.char_settings.ads.first() {
            modals.ad_edit_id = Some(first.id.clone());
            modals.ad_edit_tags = first.tags.join(", ");
            modals.ad_edit_content = first.content.clone();
        }
    }

    let mut open = true;
    let mut show_color_picker = ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new(AD_COLOR_PICKER_OPEN_ID))
            .unwrap_or(false)
    });
    let mut color_buf = ctx.data(|d| {
        d.get_temp::<String>(egui::Id::new(AD_COLOR_PICKER_BUF_ID))
            .unwrap_or_default()
    });
    let mut show_preview = ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new(AD_SHOW_PREVIEW_ID))
            .unwrap_or(true)
    });
    let mut filter_text = ctx.data(|d| {
        d.get_temp::<String>(egui::Id::new(AD_FILTER_ID))
            .unwrap_or_default()
    });
    let mut saved_until = ctx.data(|d| {
        d.get_temp::<f64>(egui::Id::new(AD_SAVED_UNTIL_ID))
            .unwrap_or(0.0)
    });
    let now_secs = ctx.input(|i| i.time);

    let mut open_launcher = false;
    let bb_parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
    let shared_state = sess.shared.clone();
    let chars = shared_state.characters_read();

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.88).clamp(740.0, 1080.0).min(screen.width() - 32.0);
    let modal_h = (screen.height() * 0.86).clamp(560.0, 780.0).min(screen.height() - 32.0);

    show_centered_modal(
        ctx,
        "ad_center",
        format!("Ad Center — {}", sess.own_character),
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            // ─── TOP ACTION BAR ─────────────────────────────────────────
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("+ New Ad").strong().color(Color32::WHITE),
                        )
                        .fill(palette.accent)
                        .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    let id = Uuid::new_v4().to_string();
                    sess.char_settings.ads.push(AdEntry {
                        id: id.clone(),
                        disabled: false,
                        tags: vec!["default".into()],
                        content: String::new(),
                    });
                    modals.ad_edit_id = Some(id);
                    modals.ad_edit_tags = "default".into();
                    modals.ad_edit_content.clear();
                    sess.save_char_settings();
                }

                if ui
                    .add(
                        egui::Button::new(RichText::new("🚀 Open Ad Launcher").strong())
                            .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    open_launcher = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sess.has_active_ads() {
                        let green = Color32::from_rgb(72, 196, 120);
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(72, 196, 120, 32))
                            .stroke(Stroke::new(1.0_f32, green))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(8, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("● Campaign Active")
                                        .small()
                                        .family(bold_font_family())
                                        .color(green),
                                );
                            });
                    }
                    let enabled_cnt = sess.char_settings.ads.iter().filter(|a| !a.disabled).count();
                    ui.label(
                        RichText::new(format!(
                            "{} saved • {} enabled",
                            sess.char_settings.ads.len(),
                            enabled_cnt
                        ))
                        .small()
                        .color(palette.text_muted),
                    );
                });
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            let total_w = ui.available_width();
            let total_h = ui.available_height().max(320.0);
            let list_w = (total_w * 0.38).clamp(270.0, 390.0);
            let gap = 12.0_f32;
            let editor_w = (total_w - list_w - gap).max(320.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // ─── LEFT: SAVED ADS LIST WITH RENDERED BBCODE ──────────
                ui.allocate_ui_with_layout(
                    Vec2::new(list_w, total_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.sidebar_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(list_w - 20.0);
                                ui.set_min_height((total_h - 20.0).max(200.0));

                                ui.horizontal(|ui| {
                                    ui.add(
                                        egui::TextEdit::singleline(&mut filter_text)
                                            .hint_text("Filter ads by tag or text...")
                                            .desired_width((ui.available_width() - 28.0).max(120.0)),
                                    );
                                    if !filter_text.is_empty() && ui.small_button("×").clicked() {
                                        filter_text.clear();
                                    }
                                });
                                ui.add_space(6.0);

                                let fq = filter_text.trim().to_lowercase();
                                let mut select_ad: Option<(String, String, String)> = None;
                                let mut remove_idx: Option<usize> = None;
                                let mut duplicate_idx: Option<usize> = None;
                                let mut toggled_dirty = false;

                                ScrollArea::vertical()
                                    .id_salt("ad_center_saved_list")
                                    .max_height((total_h - 62.0).max(180.0))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        if sess.char_settings.ads.is_empty() {
                                            ui.add_space(16.0);
                                            ui.label(
                                                RichText::new("No saved ads yet.\nClick '+ New Ad' to create one.")
                                                    .color(palette.text_muted),
                                            );
                                            return;
                                        }

                                        let mut shown = 0usize;
                                        for (idx, ad) in sess.char_settings.ads.iter_mut().enumerate() {
                                            if !fq.is_empty() {
                                                let tag_hit = ad
                                                    .tags
                                                    .iter()
                                                    .any(|t| t.to_lowercase().contains(&fq));
                                                let body_hit = ad.content.to_lowercase().contains(&fq);
                                                if !tag_hit && !body_hit {
                                                    continue;
                                                }
                                            }
                                            shown += 1;
                                            let selected =
                                                modals.ad_edit_id.as_deref() == Some(ad.id.as_str());
                                            let stroke = if selected {
                                                Stroke::new(2.0_f32, palette.accent)
                                            } else {
                                                Stroke::new(1.0_f32, palette.border)
                                            };
                                            let fill = if selected {
                                                palette.ad_bg
                                            } else {
                                                palette.panel_bg
                                            };

                                            let mut clicked_ctrl = false;
                                            let card_resp = egui::Frame::new()
                                                .fill(fill)
                                                .stroke(stroke)
                                                .corner_radius(CornerRadius::same(7))
                                                .inner_margin(egui::Margin::same(8))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());

                                                    // Header row: Active/Off toggle pill + tag chips + dup/delete
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                                                        let (pill_lbl, pill_col) = if ad.disabled {
                                                            ("OFF", palette.text_muted)
                                                        } else {
                                                            ("ACTIVE", Color32::from_rgb(72, 196, 120))
                                                        };
                                                        let pill_btn = egui::Button::new(
                                                            RichText::new(pill_lbl)
                                                                .size(10.0)
                                                                .family(bold_font_family())
                                                                .color(pill_col),
                                                        )
                                                        .fill(Color32::from_rgba_unmultiplied(
                                                            pill_col.r(),
                                                            pill_col.g(),
                                                            pill_col.b(),
                                                            32,
                                                        ))
                                                        .stroke(Stroke::new(1.0_f32, pill_col))
                                                        .corner_radius(CornerRadius::same(4));
                                                        if ui
                                                            .add(pill_btn)
                                                            .on_hover_text("Toggle whether this ad is enabled for campaigns")
                                                            .clicked()
                                                        {
                                                            ad.disabled = !ad.disabled;
                                                            toggled_dirty = true;
                                                            clicked_ctrl = true;
                                                        }

                                                        for tag in &ad.tags {
                                                            egui::Frame::new()
                                                                .fill(palette.sidebar_bg)
                                                                .stroke(Stroke::new(1.0_f32, palette.border))
                                                                .corner_radius(CornerRadius::same(4))
                                                                .inner_margin(egui::Margin::symmetric(5, 1))
                                                                .show(ui, |ui| {
                                                                    ui.label(
                                                                        RichText::new(tag)
                                                                            .size(10.5)
                                                                            .color(palette.accent_hover),
                                                                    );
                                                                });
                                                        }

                                                        ui.with_layout(
                                                            egui::Layout::right_to_left(egui::Align::Center),
                                                            |ui| {
                                                                if ui
                                                                    .small_button(
                                                                        RichText::new("×")
                                                                            .color(palette.danger),
                                                                    )
                                                                    .on_hover_text("Delete ad")
                                                                    .clicked()
                                                                {
                                                                    remove_idx = Some(idx);
                                                                    clicked_ctrl = true;
                                                                }
                                                                if ui
                                                                    .small_button("Dup")
                                                                    .on_hover_text("Duplicate ad")
                                                                    .clicked()
                                                                {
                                                                    duplicate_idx = Some(idx);
                                                                    clicked_ctrl = true;
                                                                }
                                                            },
                                                        );
                                                    });

                                                    ui.add_space(4.0);
                                                    if ad.content.trim().is_empty() {
                                                        ui.label(
                                                            RichText::new("(Empty ad — click to edit)")
                                                                .small()
                                                                .italics()
                                                                .color(palette.text_muted),
                                                        );
                                                    } else {
                                                        // Render real BBCode preview (safely truncated for scannability)
                                                        let snippet = truncate_bbcode_safe(&ad.content, 200)
                                                            .unwrap_or_else(|| ad.content.clone());
                                                        let nodes = bb_parser.parse(&snippet);
                                                        let scope = format!("adcard:{}", ad.id);
                                                        let mut rctx = BBCodeRenderCtx {
                                                            palette,
                                                            colorblind: general.colorblind_mode,
                                                            show_gender_markers: general.show_gender_markers,
                                                            animated_eicons: general.animated_eicons,
                                                            base_font_size: (general.font_size * 0.88).max(11.0),
                                                            characters: &chars,
                                                            images,
                                                            revealed_spoilers,
                                                            scope_id: &scope,
                                                            hover_preview_links: false,
                                                            inlines: None,
                                                            underline_users: false,
                                                            pinned_eicons: &general.pinned_eicons,
                                                            char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                                        };
                                                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                                            forward_bbcode_action(act, actions);
                                                            clicked_ctrl = true;
                                                        }
                                                    }
                                                })
                                                .response;

                                            // Select the ad when clicking anywhere on the card body without
                                            // registering an overlapping Sense::click() that would steal hits
                                            // from the ACTIVE/OFF, Dup, and Delete buttons.
                                            let card_clicked = !clicked_ctrl
                                                && ui.rect_contains_pointer(card_resp.rect)
                                                && ui.input(|i| i.pointer.primary_clicked());
                                            if card_clicked {
                                                select_ad = Some((
                                                    ad.id.clone(),
                                                    ad.tags.join(", "),
                                                    ad.content.clone(),
                                                ));
                                            }
                                            ui.add_space(6.0);
                                        }

                                        if shown == 0 {
                                            ui.label(
                                                RichText::new("No ads match your filter.")
                                                    .italics()
                                                    .color(palette.text_muted),
                                            );
                                        }
                                    });

                                if toggled_dirty {
                                    sess.save_char_settings();
                                }
                                if let Some((id, tags, content)) = select_ad {
                                    modals.ad_edit_id = Some(id);
                                    modals.ad_edit_tags = tags;
                                    modals.ad_edit_content = content;
                                }
                                if let Some(idx) = duplicate_idx {
                                    if let Some(orig) = sess.char_settings.ads.get(idx).cloned() {
                                        let new_id = Uuid::new_v4().to_string();
                                        let mut copy = orig;
                                        copy.id = new_id.clone();
                                        modals.ad_edit_id = Some(new_id);
                                        modals.ad_edit_tags = copy.tags.join(", ");
                                        modals.ad_edit_content = copy.content.clone();
                                        sess.char_settings.ads.insert(idx + 1, copy);
                                        sess.save_char_settings();
                                    }
                                }
                                if let Some(idx) = remove_idx {
                                    let removed = sess.char_settings.ads.remove(idx);
                                    if modals.ad_edit_id.as_deref() == Some(removed.id.as_str()) {
                                        if let Some(next) = sess.char_settings.ads.first() {
                                            modals.ad_edit_id = Some(next.id.clone());
                                            modals.ad_edit_tags = next.tags.join(", ");
                                            modals.ad_edit_content = next.content.clone();
                                        } else {
                                            modals.ad_edit_id = None;
                                        }
                                    }
                                    sess.save_char_settings();
                                }
                            });
                    },
                );

                // ─── RIGHT: MODERN BBCODE AD EDITOR + LIVE PREVIEW ──────
                ui.allocate_ui_with_layout(
                    Vec2::new(editor_w, total_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.panel_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(editor_w - 24.0);
                                ui.set_min_height((total_h - 24.0).max(200.0));

                                let Some(edit_id) = modals.ad_edit_id.clone() else {
                                    ui.add_space(24.0);
                                    ui.label(
                                        RichText::new("Select an ad on the left or click '+ New Ad' to start editing.")
                                            .color(palette.text_muted),
                                    );
                                    return;
                                };

                                let ad_edit_id = egui::Id::new("ad_center_bbcode_input");

                                // 1. Tags input row
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new("Tags:")
                                            .family(bold_font_family())
                                            .color(palette.text_primary),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut modals.ad_edit_tags)
                                            .hint_text("default, fantasy, sci-fi...")
                                            .desired_width(ui.available_width()),
                                    );
                                });
                                ui.add_space(6.0);

                                // 2. BBCode Formatting Toolbar, Color Picker & Keyboard Shortcuts
                                let mut save_now = render_ad_bbcode_toolbar(
                                    ui,
                                    ad_edit_id,
                                    &mut modals.ad_edit_content,
                                    &mut show_color_picker,
                                    &mut color_buf,
                                    &mut show_preview,
                                    palette,
                                );

                                // 4. Multiline BBCode editor with spellcheck & context menu
                                intercept_bbcode_url_paste(ctx, ad_edit_id, &mut modals.ad_edit_content);
                                let spellcheck_on = general.spellcheck_enabled;
                                let custom_dict_snap = general.custom_dictionary.clone();
                                let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                                    let active_cursor =
                                        crate::spellcheck::active_edit_cursor(ui.ctx(), ad_edit_id, text);
                                    let job = crate::spellcheck::build_spellcheck_layout_job(
                                        ui,
                                        text,
                                        wrap_width,
                                        palette,
                                        spellcheck_on,
                                        &custom_dict_snap,
                                        active_cursor,
                                    );
                                    ui.fonts(|f| f.layout_job(job))
                                };

                                let editor_rows = if show_preview { 9 } else { 16 };
                                let te_output = egui::TextEdit::multiline(&mut modals.ad_edit_content)
                                    .id(ad_edit_id)
                                    .hint_text("Write your RP ad here (BBCode supported, Ctrl+Enter to save)...")
                                    .desired_rows(editor_rows)
                                    .desired_width(f32::INFINITY)
                                    .layouter(&mut layouter)
                                    .show(ui);
                                crate::spellcheck::attach_text_edit_context_menu(
                                    ctx,
                                    &te_output,
                                    &mut modals.ad_edit_content,
                                    spellcheck_on,
                                    &mut general.custom_dictionary,
                                    true,
                                );

                                // Byte counter + unsaved status
                                let max_bytes = sess.vars.lfrp_max.max(1);
                                let cur_bytes = modals.ad_edit_content.len();
                                let over_limit = cur_bytes > max_bytes;
                                let is_dirty = sess
                                    .char_settings
                                    .ads
                                    .iter()
                                    .find(|a| a.id == edit_id)
                                    .map(|a| {
                                        a.content != modals.ad_edit_content
                                            || a.tags != parse_tags(&modals.ad_edit_tags)
                                    })
                                    .unwrap_or(false);

                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    let cnt_col = if over_limit {
                                        palette.danger
                                    } else if cur_bytes * 10 > max_bytes * 8 {
                                        palette.warning
                                    } else {
                                        palette.text_muted
                                    };
                                    ui.label(
                                        RichText::new(format!("{cur_bytes} / {max_bytes} bytes"))
                                            .small()
                                            .color(cnt_col),
                                    );
                                    if is_dirty {
                                        ui.label(
                                            RichText::new("• Unsaved changes")
                                                .small()
                                                .color(palette.warning),
                                        );
                                    } else if now_secs < saved_until {
                                        ui.label(
                                            RichText::new("✓ Saved")
                                                .small()
                                                .color(Color32::from_rgb(72, 196, 120)),
                                        );
                                    }

                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui
                                            .add_enabled(
                                                !over_limit,
                                                egui::Button::new(
                                                    RichText::new("💾 Save Ad")
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(palette.accent)
                                                .corner_radius(CornerRadius::same(6)),
                                            )
                                            .clicked()
                                        {
                                            save_now = true;
                                        }
                                        if is_dirty && ui.button("Revert").clicked() {
                                            if let Some(ad) =
                                                sess.char_settings.ads.iter().find(|a| a.id == edit_id)
                                            {
                                                modals.ad_edit_tags = ad.tags.join(", ");
                                                modals.ad_edit_content = ad.content.clone();
                                            }
                                        }
                                    });
                                });

                                if save_now && !over_limit {
                                    if let Some(ad) =
                                        sess.char_settings.ads.iter_mut().find(|a| a.id == edit_id)
                                    {
                                        ad.tags = parse_tags(&modals.ad_edit_tags);
                                        ad.content = modals.ad_edit_content.clone();
                                        sess.save_char_settings();
                                        saved_until = now_secs + 3.0;
                                    }
                                }

                                // 5. Live BBCode Preview Card
                                if show_preview {
                                    ui.add_space(6.0);
                                    egui::Frame::new()
                                        .fill(palette.ad_bg)
                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                        .corner_radius(CornerRadius::same(6))
                                        .inner_margin(egui::Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.label(
                                                RichText::new("LIVE PREVIEW")
                                                    .size(10.0)
                                                    .family(bold_font_family())
                                                    .color(palette.text_muted),
                                            );
                                            ui.add_space(3.0);
                                            ScrollArea::vertical()
                                                .id_salt("ad_center_live_preview")
                                                .max_height((ui.available_height()).clamp(90.0, 200.0))
                                                .show(ui, |ui| {
                                                    if modals.ad_edit_content.trim().is_empty() {
                                                        ui.label(
                                                            RichText::new("Start typing above to preview your formatted ad...")
                                                                .small()
                                                                .italics()
                                                                .color(palette.text_muted),
                                                        );
                                                    } else {
                                                        let nodes = bb_parser.parse(&modals.ad_edit_content);
                                                        let mut rctx = BBCodeRenderCtx {
                                                            palette,
                                                            colorblind: general.colorblind_mode,
                                                            show_gender_markers: general.show_gender_markers,
                                                            animated_eicons: general.animated_eicons,
                                                            base_font_size: general.font_size,
                                                            characters: &chars,
                                                            images,
                                                            revealed_spoilers,
                                                            scope_id: "ad_center_preview",
                                                            hover_preview_links: true,
                                                            inlines: None,
                                                            underline_users: false,
                                                            pinned_eicons: &general.pinned_eicons,
                                                            char_pinned_eicons: &sess.char_settings.favorite_eicons,
                                                        };
                                                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                                                            forward_bbcode_action(act, actions);
                                                        }
                                                    }
                                                });
                                        });
                                }
                            });
                    },
                );
            });
        },
    );

    drop(chars);

    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new(AD_COLOR_PICKER_OPEN_ID), show_color_picker);
        d.insert_temp(egui::Id::new(AD_COLOR_PICKER_BUF_ID), color_buf);
        d.insert_temp(egui::Id::new(AD_SHOW_PREVIEW_ID), show_preview);
        d.insert_temp(egui::Id::new(AD_FILTER_ID), filter_text);
        d.insert_temp(egui::Id::new(AD_SAVED_UNTIL_ID), saved_until);
    });

    if open_launcher {
        modals.active = ActiveModal::AdLauncher;
    } else if !open {
        modals.active = ActiveModal::None;
    }
}
