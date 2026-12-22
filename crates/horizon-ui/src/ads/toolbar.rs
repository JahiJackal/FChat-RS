//! BBCode formatting toolbar, inline color picker, and keyboard shortcuts for the Ad Center.

use crate::bbcode_render::wrap_selection_with_bbcode;
use crate::icons::{toolbar_glyph_button, toolbar_icon_button, IconKind};
use crate::theme::ThemePalette;
use egui::{Color32, CornerRadius, RichText, Stroke, Ui, Vec2};
use fchat_bbcode::BBCodeColor;

/// Render the Ad Center's BBCode formatting toolbar, color picker strip, and handle shortcuts.
/// Returns `true` if `Ctrl+Enter` was pressed to save the ad.
#[allow(clippy::too_many_arguments)]
pub fn render_ad_bbcode_toolbar(
    ui: &mut Ui,
    ad_edit_id: egui::Id,
    content: &mut String,
    show_color_picker: &mut bool,
    color_buf: &mut String,
    show_preview: &mut bool,
    palette: &ThemePalette,
) -> bool {
    let ctx = ui.ctx().clone();
    let mut wrap_tag: Option<(&'static str, &'static str)> = None;
    let mut apply_color_choice: Option<BBCodeColor> = None;
    let mut save_now = false;

    // Color picker keyboard autocomplete when open
    if *show_color_picker {
        let mut close_picker = false;
        let mut backspace = false;
        let mut enter_pick = false;
        let mut typed_chars = Vec::new();
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                close_picker = true;
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Backspace) {
                backspace = true;
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                enter_pick = true;
            }
            i.events.retain(|ev| {
                if let egui::Event::Text(s) = ev {
                    for ch in s.chars() {
                        if ch.is_ascii_alphabetic() {
                            typed_chars.push(ch);
                        }
                    }
                    false
                } else {
                    true
                }
            });
        });
        if close_picker {
            *show_color_picker = false;
            color_buf.clear();
            ctx.memory_mut(|m| m.request_focus(ad_edit_id));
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
                *show_color_picker = false;
                color_buf.clear();
            } else if !q.is_empty() && matches.len() == 1 {
                apply_color_choice = Some(matches[0]);
                *show_color_picker = false;
                color_buf.clear();
            }
        }
    }

    // BBCode keyboard shortcuts when ad editor is focused
    if ctx.memory(|m| m.has_focus(ad_edit_id)) && !*show_color_picker {
        ctx.input_mut(|i| {
            let cmd = i.modifiers.command_only();
            if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter) {
                save_now = true;
            } else if cmd && i.consume_key(egui::Modifiers::COMMAND, egui::Key::D) {
                *show_color_picker = true;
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

    // Inline Color Picker Strip (when active)
    if *show_color_picker {
        let q = color_buf.to_ascii_lowercase();
        egui::Frame::new()
            .fill(palette.sidebar_bg)
            .stroke(Stroke::new(1.0_f32, palette.accent))
            .corner_radius(CornerRadius::same(6))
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").clicked() {
                            *show_color_picker = false;
                            color_buf.clear();
                        }
                    });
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
                            *show_color_picker = false;
                            color_buf.clear();
                        }
                    }
                });
            });
        ui.add_space(4.0);
    }

    // Formatting Toolbar Row
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let rest = palette.text_muted;
        let hov_bg = palette.sidebar_bg;
        let hov_fg = palette.text_primary;

        if toolbar_glyph_button(ui, RichText::new("B").strong().size(14.0).color(hov_fg), "Bold (Ctrl+B)", hov_bg).clicked() {
            wrap_tag = Some(("[b]", "[/b]"));
        }
        if toolbar_glyph_button(ui, RichText::new("I").italics().size(14.0).color(hov_fg), "Italic (Ctrl+I)", hov_bg).clicked() {
            wrap_tag = Some(("[i]", "[/i]"));
        }
        if toolbar_glyph_button(ui, RichText::new("U").underline().size(13.5).color(hov_fg), "Underline (Ctrl+U)", hov_bg).clicked() {
            wrap_tag = Some(("[u]", "[/u]"));
        }
        if toolbar_glyph_button(ui, RichText::new("S").strikethrough().size(13.5).color(hov_fg), "Strikethrough (Ctrl+S)", hov_bg).clicked() {
            wrap_tag = Some(("[s]", "[/s]"));
        }
        if toolbar_icon_button(ui, IconKind::Eyedropper, "Text Color (Ctrl+D)", *show_color_picker, rest, hov_bg, palette.accent, hov_fg).clicked() {
            *show_color_picker = !*show_color_picker;
            color_buf.clear();
        }
        if toolbar_glyph_button(ui, RichText::new("A+").size(12.5).color(rest), "Big Text [big]", hov_bg).clicked() {
            wrap_tag = Some(("[big]", "[/big]"));
        }
        if toolbar_glyph_button(ui, RichText::new("A-").size(12.5).color(rest), "Small Text [small]", hov_bg).clicked() {
            wrap_tag = Some(("[small]", "[/small]"));
        }
        if toolbar_glyph_button(ui, RichText::new("x²").size(12.5).color(rest), "Superscript (Ctrl+Up)", hov_bg).clicked() {
            wrap_tag = Some(("[sup]", "[/sup]"));
        }
        if toolbar_glyph_button(ui, RichText::new("x₂").size(12.5).color(rest), "Subscript (Ctrl+Down)", hov_bg).clicked() {
            wrap_tag = Some(("[sub]", "[/sub]"));
        }
        ui.separator();
        if toolbar_icon_button(ui, IconKind::Link, "Insert URL (Ctrl+L)", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[url=]", "[/url]"));
        }
        if toolbar_icon_button(ui, IconKind::User, "Character Link [user] (Ctrl+R)", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[user]", "[/user]"));
        }
        if toolbar_icon_button(ui, IconKind::UserCircle, "Character Avatar [icon] (Ctrl+O)", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[icon]", "[/icon]"));
        }
        if toolbar_icon_button(ui, IconKind::Smile, "Insert [eicon]", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[eicon]", "[/eicon]"));
        }
        if toolbar_icon_button(ui, IconKind::EyeSlash, "Spoiler (Ctrl+K)", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[spoiler]", "[/spoiler]"));
        }
        if toolbar_icon_button(ui, IconKind::Ban, "NoParse (Ctrl+N)", false, rest, hov_bg, palette.accent, hov_fg).clicked() {
            wrap_tag = Some(("[noparse]", "[/noparse]"));
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if toolbar_icon_button(ui, IconKind::Eye, "Toggle Live BBCode Preview", *show_preview, rest, hov_bg, palette.accent, hov_fg).clicked() {
                *show_preview = !*show_preview;
            }
        });
    });

    if let Some(col) = apply_color_choice {
        let open_tag = format!("[color={}]", col.as_str());
        wrap_selection_with_bbcode(&ctx, ad_edit_id, content, &open_tag, "[/color]");
    }
    if let Some((open_t, close_t)) = wrap_tag {
        wrap_selection_with_bbcode(&ctx, ad_edit_id, content, open_t, close_t);
    }

    save_now
}
