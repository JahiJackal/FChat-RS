//! Modernized Status Switcher modal: full BBCode formatting toolbar & shortcuts,
//! live BBCode preview, pinned statuses, and rendered BBCode status history.

use crate::bbcode_render::{
    intercept_bbcode_url_paste, render_bbcode, wrap_selection_with_bbcode, BBCodeAction,
    BBCodeRenderCtx,
};
use crate::fonts::bold_font_family;
use crate::icons::{toolbar_glyph_button, toolbar_icon_button, IconKind};
use crate::media::ImageCache;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::{status_glyph, ThemePalette};
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_bbcode::{BBCodeColor, BBCodeParser};
use fchat_core::ChatSession;
use fchat_protocol::{ClientCommand, Status};
use fchat_storage::GeneralSettings;
use std::collections::HashSet;

const STATUS_INPUT_ID: &str = "status_switcher_bbcode_input";
const STATUS_COLOR_PICKER_OPEN_ID: &str = "status_switcher_color_picker_open";
const STATUS_COLOR_PICKER_BUF_ID: &str = "status_switcher_color_picker_buf";
const STATUS_SHOW_PREVIEW_ID: &str = "status_switcher_show_preview";

#[allow(clippy::too_many_arguments)]
pub fn show_status_switcher(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    sess: &mut ChatSession,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
) {
    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.72).clamp(620.0, 780.0);
    let modal_h = (screen.height() * 0.80).clamp(540.0, 700.0);

    let mut show_color_picker: bool = ctx
        .data(|d| d.get_temp(egui::Id::new(STATUS_COLOR_PICKER_OPEN_ID)))
        .unwrap_or(false);
    let mut color_buf: String = ctx
        .data(|d| d.get_temp(egui::Id::new(STATUS_COLOR_PICKER_BUF_ID)))
        .unwrap_or_default();
    let mut show_preview: bool = ctx
        .data(|d| d.get_temp(egui::Id::new(STATUS_SHOW_PREVIEW_ID)))
        .unwrap_or(true);

    let mut open = true;
    let mut submit_status = false;

    show_centered_modal(
        ctx,
        "change_status",
        "Change Status",
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            let st_edit_id = egui::Id::new(STATUS_INPUT_ID);
            let mut apply_color_choice: Option<BBCodeColor> = None;
            let mut wrap_tag: Option<(&str, &str)> = None;

            // 1. Modern Status Selector Pill Bar
            ui.label(
                RichText::new("Status")
                    .small()
                    .strong()
                    .color(palette.text_muted),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for st in Status::USER_SELECTABLE {
                    let selected = modals.status_draft == st;
                    let st_col = palette.status_color(st);
                    let fill = if selected {
                        Color32::from_rgba_unmultiplied(st_col.r(), st_col.g(), st_col.b(), 42)
                    } else {
                        palette.panel_bg
                    };
                    let stroke = Stroke::new(
                        if selected { 1.6_f32 } else { 1.0_f32 },
                        if selected { st_col } else { palette.border },
                    );
                    let btn = ui.add(
                        egui::Button::new(
                            RichText::new(format!("{}  {}", status_glyph(st), st.display_name()))
                                .family(if selected {
                                    bold_font_family()
                                } else {
                                    egui::FontFamily::Proportional
                                })
                                .color(if selected { st_col } else { palette.text_primary }),
                        )
                        .fill(fill)
                        .stroke(stroke)
                        .min_size(Vec2::new(92.0, 30.0)),
                    );
                    if btn.clicked() {
                        modals.status_draft = st;
                    }
                }
            });

            ui.add_space(10.0);

            // 2. Ctrl+D Color Picker keyboard handler (mirrors chat conversation input)
            if show_color_picker {
                let mut close_picker = false;
                let mut enter_pick = false;
                let mut typed_chars = Vec::new();
                let mut backspace = false;

                ctx.input_mut(|i| {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                        close_picker = true;
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                        backspace = true;
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                        enter_pick = true;
                    }
                    i.events.retain(|ev| match ev {
                        egui::Event::Text(s) => {
                            for ch in s.chars() {
                                if ch.is_ascii_alphabetic() {
                                    typed_chars.push(ch.to_ascii_lowercase());
                                }
                            }
                            false
                        }
                        _ => true,
                    });
                });

                if close_picker {
                    show_color_picker = false;
                    color_buf.clear();
                    ctx.memory_mut(|m| m.request_focus(st_edit_id));
                } else {
                    if backspace {
                        color_buf.pop();
                    }
                    for ch in typed_chars {
                        color_buf.push(ch);
                    }
                    let q = color_buf.to_ascii_lowercase();
                    let matches: Vec<BBCodeColor> = BBCodeColor::ALL
                        .iter()
                        .copied()
                        .filter(|c| c.as_str().starts_with(&q))
                        .collect();
                    if enter_pick {
                        if let Some(&first) = matches.first() {
                            apply_color_choice = Some(first);
                        }
                        show_color_picker = false;
                        color_buf.clear();
                    } else if !q.is_empty() && matches.len() == 1 {
                        apply_color_choice = Some(matches[0]);
                        show_color_picker = false;
                        color_buf.clear();
                    }
                }
            }

            // 3. Keyboard Shortcuts (when status input is focused)
            if ctx.memory(|m| m.has_focus(st_edit_id)) && !show_color_picker {
                ctx.input_mut(|i| {
                    let cmd = i.modifiers.command_only();
                    if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter) {
                        submit_status = true;
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::D) {
                        show_color_picker = true;
                        color_buf.clear();
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::B) {
                        wrap_tag = Some(("[b]", "[/b]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::I) {
                        wrap_tag = Some(("[i]", "[/i]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::U) {
                        wrap_tag = Some(("[u]", "[/u]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::S) {
                        wrap_tag = Some(("[s]", "[/s]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::L) {
                        wrap_tag = Some(("[url=]", "[/url]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::R) {
                        wrap_tag = Some(("[user]", "[/user]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::O) {
                        wrap_tag = Some(("[icon]", "[/icon]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::K) {
                        wrap_tag = Some(("[spoiler]", "[/spoiler]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::N) {
                        wrap_tag = Some(("[noparse]", "[/noparse]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowUp) {
                        wrap_tag = Some(("[sup]", "[/sup]"));
                    } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::ArrowDown) {
                        wrap_tag = Some(("[sub]", "[/sub]"));
                    }
                });
            }

            // 4. Inline Color Picker Strip (when Ctrl+D or Eyedropper is active)
            if show_color_picker {
                let q = color_buf.to_ascii_lowercase();
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, palette.accent))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Color (type name or click):")
                                    .small()
                                    .strong()
                                    .color(palette.accent_hover),
                            );
                            if !color_buf.is_empty() {
                                ui.label(
                                    RichText::new(format!("'{color_buf}'"))
                                        .small()
                                        .strong()
                                        .color(palette.text_primary),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("×").clicked() {
                                        show_color_picker = false;
                                        color_buf.clear();
                                    }
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            for col in BBCodeColor::ALL {
                                let matches_q = q.is_empty() || col.as_str().starts_with(&q);
                                let (r, g, b) = col.rgb(palette.dark);
                                let rgb = Color32::from_rgb(r, g, b);
                                let lbl = RichText::new(col.as_str()).small().color(if matches_q {
                                    rgb
                                } else {
                                    palette.text_muted
                                });
                                if ui.small_button(lbl).clicked() {
                                    apply_color_choice = Some(col);
                                    show_color_picker = false;
                                    color_buf.clear();
                                }
                            }
                        });
                    });
                ui.add_space(4.0);
            }

            // 5. Chat-Style BBCode Icon Formatting Toolbar
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let rest = palette.text_muted;
                let hov_bg = palette.panel_bg;
                let hov_fg = palette.text_primary;

                if toolbar_glyph_button(
                    ui,
                    RichText::new("B").strong().size(14.5).color(hov_fg),
                    "Bold (Ctrl+B)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[b]", "[/b]"));
                }
                if toolbar_glyph_button(
                    ui,
                    RichText::new("I").italics().size(14.5).color(hov_fg),
                    "Italic (Ctrl+I)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[i]", "[/i]"));
                }
                if toolbar_glyph_button(
                    ui,
                    RichText::new("U").underline().size(14.0).color(hov_fg),
                    "Underline (Ctrl+U)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[u]", "[/u]"));
                }
                if toolbar_glyph_button(
                    ui,
                    RichText::new("S").strikethrough().size(14.0).color(hov_fg),
                    "Strikethrough (Ctrl+S)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[s]", "[/s]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::Eyedropper,
                    "Text Color (Ctrl+D — type to autocomplete)",
                    show_color_picker,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    show_color_picker = !show_color_picker;
                    color_buf.clear();
                }
                if toolbar_glyph_button(
                    ui,
                    RichText::new("x²").size(13.0).color(rest),
                    "Superscript (Ctrl+Up)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[sup]", "[/sup]"));
                }
                if toolbar_glyph_button(
                    ui,
                    RichText::new("x₂").size(13.0).color(rest),
                    "Subscript (Ctrl+Down)",
                    hov_bg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[sub]", "[/sub]"));
                }

                ui.separator();

                if toolbar_icon_button(
                    ui,
                    IconKind::Link,
                    "Insert URL (Ctrl+L)",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[url=]", "[/url]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::User,
                    "Character Link [user] (Ctrl+R)",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[user]", "[/user]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::UserCircle,
                    "Character Avatar [icon] (Ctrl+O)",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[icon]", "[/icon]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::Smile,
                    "Insert [eicon] tag",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[eicon]", "[/eicon]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::EyeSlash,
                    "Spoiler (Ctrl+K)",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[spoiler]", "[/spoiler]"));
                }
                if toolbar_icon_button(
                    ui,
                    IconKind::Ban,
                    "NoParse (Ctrl+N)",
                    false,
                    rest,
                    hov_bg,
                    palette.accent,
                    hov_fg,
                )
                .clicked()
                {
                    wrap_tag = Some(("[noparse]", "[/noparse]"));
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if toolbar_icon_button(
                        ui,
                        IconKind::Eye,
                        "Toggle Live BBCode Preview",
                        show_preview,
                        rest,
                        hov_bg,
                        palette.accent,
                        hov_fg,
                    )
                    .clicked()
                    {
                        show_preview = !show_preview;
                    }
                });
            });

            if let Some(col) = apply_color_choice {
                let open_tag = format!("[color={}]", col.as_str());
                wrap_selection_with_bbcode(
                    ctx,
                    st_edit_id,
                    &mut modals.status_msg_draft,
                    &open_tag,
                    "[/color]",
                );
            }
            if let Some((open_t, close_t)) = wrap_tag {
                wrap_selection_with_bbcode(
                    ctx,
                    st_edit_id,
                    &mut modals.status_msg_draft,
                    open_t,
                    close_t,
                );
            }

            // 6. BBCode Multiline Input with Spellcheck Highlighting, Right-Click Menu & Byte Counter Overlay
            intercept_bbcode_url_paste(ctx, st_edit_id, &mut modals.status_msg_draft);
            let spellcheck_on = general.spellcheck_enabled;
            let custom_dict_snap = general.custom_dictionary.clone();
            let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                let active_cursor =
                    crate::spellcheck::active_edit_cursor(ui.ctx(), st_edit_id, text);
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
            let te_output = egui::TextEdit::multiline(&mut modals.status_msg_draft)
                .id(st_edit_id)
                .hint_text("Write your status message (BBCode supported, Ctrl+Enter to update)...")
                .desired_rows(4)
                .desired_width(f32::INFINITY)
                .layouter(&mut layouter)
                .show(ui);
            crate::spellcheck::attach_text_edit_context_menu(
                ctx,
                &te_output,
                &mut modals.status_msg_draft,
                spellcheck_on,
                &mut general.custom_dictionary,
                true,
            );
            let te_resp = te_output.response;
            let byte_len = modals.status_msg_draft.len();
            let over_limit = byte_len > 255;
            let counter_col = if over_limit {
                palette.danger
            } else if byte_len > 220 {
                palette.warning
            } else {
                Color32::from_rgba_unmultiplied(
                    palette.text_muted.r(),
                    palette.text_muted.g(),
                    palette.text_muted.b(),
                    195,
                )
            };
            let counter_galley = ui.painter().layout_no_wrap(
                format!("{byte_len} / 255"),
                egui::FontId::proportional(11.0),
                counter_col,
            );
            let counter_pos = egui::pos2(
                te_resp.rect.max.x - counter_galley.size().x - 8.0,
                te_resp.rect.max.y - counter_galley.size().y - 5.0,
            );
            ui.painter()
                .galley(counter_pos, counter_galley, counter_col);

            // 7. Live BBCode Preview
            let bb_parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
            if show_preview && !modals.status_msg_draft.trim().is_empty() {
                ui.add_space(6.0);
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new("Preview")
                                .size(10.5)
                                .strong()
                                .color(palette.text_muted),
                        );
                        ui.add_space(2.0);
                        let nodes = bb_parser.parse(&modals.status_msg_draft);
                        let chars = sess.characters_read();
                        let mut rctx = BBCodeRenderCtx {
                            palette,
                            colorblind: general.colorblind_mode,
                            show_gender_markers: general.show_gender_markers,
                            animated_eicons: general.animated_eicons,
                            base_font_size: (general.font_size * 0.94).max(12.0),
                            characters: &chars,
                            images,
                            revealed_spoilers,
                            scope_id: "status_draft_preview",
                            hover_preview_links: true,
                            inlines: None,
                            underline_users: false,
                            pinned_eicons: &general.pinned_eicons,
                            char_pinned_eicons: &sess.char_settings.favorite_eicons,
                        };
                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                            forward_bbcode_action(act, actions);
                        }
                    });
            }

            // 8. Action Buttons Row
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_submit = !over_limit;
                let update_btn = ui.add_enabled(
                    can_submit,
                    egui::Button::new(
                        RichText::new("Update Status")
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(if can_submit {
                        palette.accent
                    } else {
                        palette.panel_bg
                    })
                    .min_size(Vec2::new(130.0, 30.0)),
                );
                if update_btn.clicked() {
                    submit_status = true;
                }

                if ui.button("Clear Message").clicked() {
                    modals.status_msg_draft.clear();
                }

                let draft_trimmed = modals.status_msg_draft.trim();
                let is_draft_pinned = !draft_trimmed.is_empty()
                    && sess
                        .char_settings
                        .status_pins
                        .iter()
                        .any(|p| p == &modals.status_msg_draft);
                if !draft_trimmed.is_empty()
                    && ui
                        .button(if is_draft_pinned {
                            "📌 Unpin Draft"
                        } else {
                            "📌 Pin Draft"
                        })
                        .clicked()
                {
                    if is_draft_pinned {
                        sess.char_settings
                            .status_pins
                            .retain(|p| p != &modals.status_msg_draft);
                    } else {
                        sess.char_settings
                            .status_pins
                            .insert(0, modals.status_msg_draft.clone());
                    }
                    sess.save_char_settings();
                }

                if over_limit {
                    ui.label(
                        RichText::new("Status exceeds 255 byte limit")
                            .small()
                            .color(palette.danger),
                    );
                }
            });

            if submit_status && !over_limit {
                sess.own_status = modals.status_draft;
                sess.own_status_msg = modals.status_msg_draft.clone();
                sess.send_protocol(ClientCommand::Sta {
                    status: modals.status_draft,
                    statusmsg: modals.status_msg_draft.clone(),
                });
                if !modals.status_msg_draft.trim().is_empty() {
                    sess.char_settings
                        .status_history
                        .retain(|h| h != &modals.status_msg_draft);
                    sess.char_settings
                        .status_history
                        .insert(0, modals.status_msg_draft.clone());
                    sess.char_settings.status_history.truncate(25);
                    sess.save_char_settings();
                }
                modals.active = ActiveModal::None;
                return;
            }

            // 9. Pinned & Recent Status Messages (rendered with full BBCode)
            let has_pins = !sess.char_settings.status_pins.is_empty();
            let has_hist = !sess.char_settings.status_history.is_empty();
            if has_pins || has_hist {
                ui.add_space(6.0);
                ui.separator();
                ui.add_space(4.0);

                let scroll_reserve = ui.spacing().scroll.bar_width
                    + ui.spacing().scroll.bar_inner_margin
                    + ui.spacing().scroll.bar_outer_margin
                    + 6.0;
                let list_w = (ui.available_width() - scroll_reserve).max(260.0);
                let list_h = ui.available_height().max(120.0);

                let pins_snap = sess.char_settings.status_pins.clone();
                let hist_snap: Vec<String> = sess
                    .char_settings
                    .status_history
                    .iter()
                    .filter(|h| !pins_snap.contains(*h))
                    .cloned()
                    .collect();

                let mut pick_status: Option<String> = None;
                let mut toggle_pin_status: Option<String> = None;
                let mut remove_history_status: Option<String> = None;

                ScrollArea::vertical()
                    .id_salt("status_history_scroll")
                    .max_height(list_h)
                    .show(ui, |ui| {
                        ui.set_width(list_w);
                        ui.spacing_mut().item_spacing.y = 5.0;

                        if !pins_snap.is_empty() {
                            ui.label(
                                RichText::new(format!("PINNED STATUSES ({})", pins_snap.len()))
                                    .size(11.0)
                                    .strong()
                                    .color(palette.accent_hover),
                            );
                            for (idx, entry) in pins_snap.iter().enumerate() {
                                render_status_history_card(
                                    ui,
                                    &format!("st_pin:{idx}"),
                                    entry,
                                    true,
                                    &bb_parser,
                                    sess,
                                    general,
                                    palette,
                                    images,
                                    revealed_spoilers,
                                    actions,
                                    &mut pick_status,
                                    &mut toggle_pin_status,
                                    &mut remove_history_status,
                                );
                            }
                            if !hist_snap.is_empty() {
                                ui.add_space(6.0);
                            }
                        }

                        if !hist_snap.is_empty() {
                            ui.label(
                                RichText::new(format!("RECENT STATUSES ({})", hist_snap.len()))
                                    .size(11.0)
                                    .strong()
                                    .color(palette.text_muted),
                            );
                            for (idx, entry) in hist_snap.iter().enumerate() {
                                render_status_history_card(
                                    ui,
                                    &format!("st_hist:{idx}"),
                                    entry,
                                    false,
                                    &bb_parser,
                                    sess,
                                    general,
                                    palette,
                                    images,
                                    revealed_spoilers,
                                    actions,
                                    &mut pick_status,
                                    &mut toggle_pin_status,
                                    &mut remove_history_status,
                                );
                            }
                        }
                    });

                if let Some(chosen) = pick_status {
                    modals.status_msg_draft = chosen;
                }
                if let Some(target) = toggle_pin_status {
                    if sess.char_settings.status_pins.contains(&target) {
                        sess.char_settings.status_pins.retain(|p| p != &target);
                    } else {
                        sess.char_settings.status_pins.insert(0, target);
                    }
                    sess.save_char_settings();
                }
                if let Some(target) = remove_history_status {
                    sess.char_settings.status_history.retain(|h| h != &target);
                    sess.char_settings.status_pins.retain(|p| p != &target);
                    sess.save_char_settings();
                }
            }
        },
    );

    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new(STATUS_COLOR_PICKER_OPEN_ID), show_color_picker);
        d.insert_temp(egui::Id::new(STATUS_COLOR_PICKER_BUF_ID), color_buf);
        d.insert_temp(egui::Id::new(STATUS_SHOW_PREVIEW_ID), show_preview);
    });

    if !open {
        modals.active = ActiveModal::None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_status_history_card(
    ui: &mut egui::Ui,
    scope_id: &str,
    entry: &str,
    is_pinned: bool,
    bb_parser: &BBCodeParser,
    sess: &ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
    actions: &mut Vec<ModalAction>,
    pick_status: &mut Option<String>,
    toggle_pin_status: &mut Option<String>,
    remove_history_status: &mut Option<String>,
) {
    let card_id = ui.make_persistent_id(("status_hist_card", scope_id));
    let was_hov = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));

    let mut sub_clicked = false;
    let frame_resp = egui::Frame::new()
        .fill(if was_hov {
            palette.sidebar_bg
        } else {
            palette.panel_bg
        })
        .stroke(Stroke::new(
            1.0_f32,
            if was_hov {
                palette.accent_hover
            } else {
                palette.border
            },
        ))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                // Reserve right side for Pin + Delete buttons so BBCode wraps cleanly inside the left
                let content_w = (ui.available_width() - 60.0).max(140.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(content_w, 0.0),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let nodes = bb_parser.parse(entry);
                        let chars = sess.characters_read();
                        let mut rctx = BBCodeRenderCtx {
                            palette,
                            colorblind: general.colorblind_mode,
                            show_gender_markers: general.show_gender_markers,
                            animated_eicons: general.animated_eicons,
                            base_font_size: (general.font_size * 0.92).max(11.5),
                            characters: &chars,
                            images,
                            revealed_spoilers,
                            scope_id,
                            hover_preview_links: true,
                            inlines: None,
                            underline_users: false,
                            pinned_eicons: &general.pinned_eicons,
                            char_pinned_eicons: &sess.char_settings.favorite_eicons,
                        };
                        if let Some(act) = render_bbcode(ui, &nodes, &mut rctx) {
                            forward_bbcode_action(act, actions);
                            sub_clicked = true;
                        }
                    },
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = 3.0;
                    if ui
                        .small_button("×")
                        .on_hover_text("Remove from history")
                        .clicked()
                    {
                        *remove_history_status = Some(entry.to_string());
                        sub_clicked = true;
                    }
                    if ui
                        .small_button(RichText::new("📌").color(if is_pinned {
                            palette.accent_hover
                        } else {
                            palette.text_muted
                        }))
                        .on_hover_text(if is_pinned {
                            "Unpin status"
                        } else {
                            "Pin status"
                        })
                        .clicked()
                    {
                        *toggle_pin_status = Some(entry.to_string());
                        sub_clicked = true;
                    }
                });
            });
        });

    let card_resp = frame_resp
        .response
        .interact(Sense::click())
        .on_hover_text("Click to load into status editor");
    ui.ctx()
        .data_mut(|d| d.insert_temp(card_id, card_resp.hovered()));
    if card_resp.clicked() && !sub_clicked {
        *pick_status = Some(entry.to_string());
    }
}

fn forward_bbcode_action(act: BBCodeAction, actions: &mut Vec<ModalAction>) {
    match act {
        BBCodeAction::LeftClickUser(u) => actions.push(ModalAction::OpenProfile(u)),
        BBCodeAction::RightClickUser(u) => actions.push(ModalAction::OpenUserMenu(u)),
        BBCodeAction::JoinChannel(cid) => actions.push(ModalAction::JoinChannel(cid)),
        BBCodeAction::OpenUrl(url) => actions.push(ModalAction::OpenUrl(url)),
        BBCodeAction::OpenMediaLightbox(url) => actions.push(ModalAction::OpenMediaLightbox(url)),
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
