//! Floating chat feed overlays (typing indicator pill, scroll-to-bottom button)
//! and per-tab conversation-switch scroll/focus helpers.

use crate::theme::ThemePalette;
use egui::{Color32, Rect, RichText, Sense, Stroke, Vec2};
use fchat_core::ConversationKind;
use fchat_protocol::TypingStatus;

/// Track conversation switches for a tab.
/// When switching into a DM or channel, schedules scrolling to the most recent message and focusing the chat input.
pub fn track_conversation_switch(
    ctx: &egui::Context,
    own_character: &str,
    conv_key: &str,
    conv_kind: ConversationKind,
) {
    let last_key_id = egui::Id::new(("chat_last_conv_key", own_character));
    let prev: Option<String> = ctx.data(|d| d.get_temp(last_key_id));
    if prev.as_deref() != Some(conv_key) {
        ctx.data_mut(|d| d.insert_temp(last_key_id, conv_key.to_string()));
        if matches!(
            conv_kind,
            ConversationKind::Private | ConversationKind::Channel
        ) {
            request_scroll_to_bottom(ctx, own_character, conv_key, 2);
            let focus_id = egui::Id::new(("chat_pending_input_focus", own_character));
            ctx.data_mut(|d| d.insert_temp(focus_id, conv_key.to_string()));
        }
    }
}

/// Request that the chat feed `ScrollArea` snap to the bottom for the next `frames` frames.
pub fn request_scroll_to_bottom(
    ctx: &egui::Context,
    own_character: &str,
    conv_key: &str,
    frames: u8,
) {
    let id = egui::Id::new(("chat_scroll_bottom_frames", own_character, conv_key));
    ctx.data_mut(|d| d.insert_temp(id, frames));
    ctx.request_repaint();
}

/// Consume one frame of a pending scroll-to-bottom request, returning `true` if this frame should snap.
pub fn take_scroll_to_bottom(
    ctx: &egui::Context,
    own_character: &str,
    conv_key: &str,
) -> bool {
    let id = egui::Id::new(("chat_scroll_bottom_frames", own_character, conv_key));
    let remaining: u8 = ctx.data(|d| d.get_temp(id).unwrap_or(0));
    if remaining > 0 {
        let next = remaining - 1;
        ctx.data_mut(|d| {
            if next == 0 {
                d.remove::<u8>(id);
            } else {
                d.insert_temp(id, next);
            }
        });
        if next > 0 {
            ctx.request_repaint();
        }
        true
    } else {
        false
    }
}

/// If a DM or channel was just opened/switched to and no modal is blocking input, focus its chat input box.
pub fn apply_pending_input_focus(
    ctx: &egui::Context,
    own_character: &str,
    conv_key: &str,
    conv_kind: ConversationKind,
    modal_open: bool,
    text_edit_id: egui::Id,
) {
    if modal_open
        || !matches!(
            conv_kind,
            ConversationKind::Private | ConversationKind::Channel
        )
    {
        return;
    }
    let focus_id = egui::Id::new(("chat_pending_input_focus", own_character));
    let pending: Option<String> = ctx.data(|d| d.get_temp(focus_id));
    if pending.as_deref() == Some(conv_key) {
        ctx.memory_mut(|m| m.request_focus(text_edit_id));
        ctx.data_mut(|d| d.remove::<String>(focus_id));
    }
}

/// Render a floating "Scroll to bottom" button in the bottom-right corner of the chat viewport
/// whenever the user is scrolled up away from the newest message.
/// Returns `true` if the user clicked the button.
pub fn render_scroll_to_bottom_button(
    ctx: &egui::Context,
    own_character: &str,
    conv_key: &str,
    chat_rect: Rect,
    dist_from_bottom: f32,
    modal_open: bool,
    palette: &ThemePalette,
) -> bool {
    let show = !modal_open && dist_from_bottom > 40.0;
    let fade_id = egui::Id::new(("scroll_bottom_btn_fade", own_character, conv_key));
    let fade = ctx.animate_bool_with_time(fade_id, show, 0.16);
    if fade <= 0.01 {
        return false;
    }

    let mut clicked = false;
    let btn_w = 36.0_f32;
    let btn_h = 36.0_f32;
    let slide_y = (1.0 - fade) * 8.0;
    // Inset 20px from the right edge so it never collides with the vertical scrollbar
    let anchor = egui::pos2(
        chat_rect.max.x - btn_w - 20.0,
        chat_rect.max.y - btn_h - 10.0 + slide_y,
    );

    egui::Area::new(egui::Id::new((
        "scroll_bottom_btn_area",
        own_character,
        conv_key,
    )))
    .order(egui::Order::Foreground)
    .fixed_pos(anchor)
    .show(ctx, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(btn_w, btn_h), Sense::click());
        let hov = resp.hovered();
        let down = resp.is_pointer_button_down_on();

        let base_col = if down {
            palette.accent
        } else if hov {
            palette.accent_hover
        } else {
            palette.panel_bg
        };
        let fill = Color32::from_rgba_unmultiplied(
            base_col.r(),
            base_col.g(),
            base_col.b(),
            (238.0 * fade) as u8,
        );
        let border_col = Color32::from_rgba_unmultiplied(
            palette.accent.r(),
            palette.accent.g(),
            palette.accent.b(),
            (if hov { 240.0 } else { 170.0 } * fade) as u8,
        );
        let icon_col = if hov || down {
            Color32::from_rgba_unmultiplied(255, 255, 255, (250.0 * fade) as u8)
        } else {
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                (245.0 * fade) as u8,
            )
        };

        let painter = ui.painter();
        let shadow_rect = rect.translate(Vec2::new(0.0, 2.0));
        painter.circle_filled(
            shadow_rect.center(),
            btn_w * 0.5,
            Color32::from_black_alpha((90.0 * fade) as u8),
        );
        painter.circle(
            rect.center(),
            btn_w * 0.5,
            fill,
            Stroke::new(1.2_f32, border_col),
        );

        // Crisp downward arrow chevron + stem
        let c = rect.center();
        let stroke = Stroke::new(2.0_f32, icon_col);
        painter.line_segment(
            [egui::pos2(c.x, c.y - 6.0), egui::pos2(c.x, c.y + 5.0)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x - 5.0, c.y + 0.5), egui::pos2(c.x, c.y + 5.5)],
            stroke,
        );
        painter.line_segment(
            [egui::pos2(c.x + 5.0, c.y + 0.5), egui::pos2(c.x, c.y + 5.5)],
            stroke,
        );

        let resp = resp.on_hover_text("Scroll to bottom");
        if resp.clicked() {
            clicked = true;
        }
    });

    clicked
}

/// Floating frosted Typing Indicator Overlay rendered above the bottom-left of a DM chat feed.
pub fn render_typing_indicator_overlay(
    ctx: &egui::Context,
    conv_key: &str,
    conv_name: &str,
    typing_state: TypingStatus,
    chat_rect: Rect,
    modal_open: bool,
    palette: &ThemePalette,
) {
    let is_active = !modal_open && typing_state != TypingStatus::Clear;
    let fade_id = egui::Id::new(("typing_overlay_fade", conv_key));
    let last_label_id = egui::Id::new(("typing_overlay_last_lbl", conv_key));
    let fade = ctx.animate_bool_with_time(fade_id, is_active, 0.22);

    if is_active {
        let lbl = match typing_state {
            TypingStatus::Typing => format!("{conv_name} is typing"),
            TypingStatus::Paused => format!("{conv_name} has entered text"),
            TypingStatus::Clear => String::new(),
        };
        ctx.data_mut(|d| d.insert_temp(last_label_id, (lbl, typing_state == TypingStatus::Typing)));
    }

    if fade <= 0.01 {
        return;
    }

    let (label_text, animate_dots) = ctx
        .data(|d| d.get_temp::<(String, bool)>(last_label_id))
        .unwrap_or_else(|| (format!("{conv_name} is typing"), true));
    let slide_y = (1.0 - fade) * 6.0;
    let anchor = egui::pos2(chat_rect.min.x + 12.0, chat_rect.max.y - 34.0 + slide_y);

    let bg_a = (228.0 * fade) as u8;
    let border_a = (150.0 * fade) as u8;
    let text_a = (240.0 * fade) as u8;
    let shadow_a = (115.0 * fade) as u8;
    let bg_col = Color32::from_rgba_unmultiplied(
        palette.panel_bg.r(),
        palette.panel_bg.g(),
        palette.panel_bg.b(),
        bg_a,
    );
    let border_col = Color32::from_rgba_unmultiplied(
        palette.accent.r(),
        palette.accent.g(),
        palette.accent.b(),
        border_a,
    );
    let text_col = Color32::from_rgba_unmultiplied(
        palette.text_primary.r(),
        palette.text_primary.g(),
        palette.text_primary.b(),
        text_a,
    );
    let dot_col = Color32::from_rgba_unmultiplied(
        palette.accent_hover.r(),
        palette.accent_hover.g(),
        palette.accent_hover.b(),
        text_a,
    );

    egui::Area::new(egui::Id::new(("typing_overlay_area", conv_key)))
        .order(egui::Order::Foreground)
        .fixed_pos(anchor)
        .interactable(false)
        .sense(Sense::empty())
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(bg_col)
                .stroke(Stroke::new(1.0_f32, border_col))
                .corner_radius(13.0)
                .inner_margin(egui::Margin::symmetric(11, 5))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 4],
                    blur: 14,
                    spread: 1,
                    color: Color32::from_black_alpha(shadow_a),
                })
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let (dots_rect, _) =
                            ui.allocate_exact_size(Vec2::new(22.0, 14.0), Sense::empty());
                        let t = ctx.input(|i| i.time) as f32;
                        for i in 0..3 {
                            let bob = if animate_dots {
                                ((t * 6.5 - i as f32 * 0.9).sin().max(0.0)) * 3.5
                            } else {
                                0.0
                            };
                            let cx = dots_rect.min.x + 4.0 + i as f32 * 7.0;
                            let cy = dots_rect.center().y + 1.5 - bob;
                            ui.painter()
                                .circle_filled(egui::pos2(cx, cy), 2.4, dot_col);
                        }
                        if animate_dots {
                            ctx.request_repaint();
                        }
                        ui.label(
                            RichText::new(label_text)
                                .small()
                                .italics()
                                .color(text_col),
                        );
                    });
                });
        });
}
