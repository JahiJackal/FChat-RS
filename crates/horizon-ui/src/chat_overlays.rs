//! Floating chat feed overlays (typing indicator pill, scroll-to-bottom button)
//! and per-tab conversation-switch scroll/focus helpers.

use crate::theme::ThemePalette;
use chrono::{DateTime, Datelike, Local, NaiveDate};
use egui::{Color32, Rect, RichText, Sense, Stroke, Vec2};
use fchat_core::ConversationKind;
use fchat_protocol::TypingStatus;

#[derive(Clone, Copy)]
struct SavedScrollAnchor {
    msg_id: u64,
    rel_y: f32,
}

/// Pixel-locked scroll anchoring for chat feeds (like CSS `overflow-anchor: auto`).
/// When the user is scrolled up reading older messages/ads, compensates `ScrollArea` offset
/// whenever content above the viewport changes height (e.g. BBCode/eicons finishing layout
/// or old messages rolling off the ring buffer) so the visible message stays rock-solid in place.
pub struct ScrollAnchorTracker {
    key: egui::Id,
    prev: Option<SavedScrollAnchor>,
    content_origin_y: f32,
    anchor_delta: Option<f32>,
    next_anchor: Option<SavedScrollAnchor>,
    viewport_top_y: f32,
}

impl ScrollAnchorTracker {
    pub fn begin(
        ctx: &egui::Context,
        own_character: &str,
        conv_key: &str,
        content_origin_y: f32,
        viewport_top_y: f32,
    ) -> Self {
        let key = egui::Id::new(("chat_scroll_anchor", own_character, conv_key));
        let prev = ctx.data(|d| d.get_temp::<SavedScrollAnchor>(key));
        Self {
            key,
            prev,
            content_origin_y,
            anchor_delta: None,
            next_anchor: None,
            viewport_top_y,
        }
    }

    /// Call around each rendered message group with its first message ID and screen-space top/bottom Y.
    pub fn observe_group(&mut self, msg_id: u64, top_y: f32, bottom_y: f32) {
        let rel_y = top_y - self.content_origin_y;
        if let Some(prev) = self.prev {
            if prev.msg_id == msg_id {
                self.anchor_delta = Some(rel_y - prev.rel_y);
            }
        }
        // Pick the first group intersecting or below the top edge of the viewport as next frame's anchor
        if self.next_anchor.is_none() && bottom_y > self.viewport_top_y + 2.0 {
            self.next_anchor = Some(SavedScrollAnchor { msg_id, rel_y });
        }
    }

    /// Apply any needed scroll compensation and persist next frame's anchor when scrolled up.
    pub fn finish(
        self,
        ctx: &egui::Context,
        scroll_id: egui::Id,
        mut state: egui::scroll_area::State,
        dist_from_bottom: f32,
        force_scroll_bottom: bool,
    ) {
        let scrolled_up = !force_scroll_bottom && dist_from_bottom > 24.0;
        if !scrolled_up {
            ctx.data_mut(|d| d.remove::<SavedScrollAnchor>(self.key));
            return;
        }
        if let Some(delta) = self.anchor_delta {
            if delta.abs() > 0.5 {
                state.offset.y = (state.offset.y + delta).max(0.0);
                state.store(ctx, scroll_id);
                // Discard the jumped pass and re-run immediately in the same frame so the
                // compensated scroll position is presented with zero 1-frame flicker/jump.
                ctx.request_discard("scroll anchor compensation");
                // Keep anchored to the same message at its new relative Y
                if let Some(prev) = self.prev {
                    ctx.data_mut(|d| {
                        d.insert_temp(
                            self.key,
                            SavedScrollAnchor {
                                msg_id: prev.msg_id,
                                rel_y: prev.rel_y + delta,
                            },
                        )
                    });
                    return;
                }
            }
        }
        if let Some(next) = self.next_anchor {
            ctx.data_mut(|d| d.insert_temp(self.key, next));
        } else {
            ctx.data_mut(|d| d.remove::<SavedScrollAnchor>(self.key));
        }
    }
}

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

/// Format a chat message timestamp in local time, automatically prepending the date whenever
/// the message is not from `today`.
pub fn format_message_timestamp(
    local_dt: DateTime<Local>,
    today: NaiveDate,
    use_12_hour_time: bool,
    show_seconds: bool,
) -> String {
    let time_fmt = match (use_12_hour_time, show_seconds) {
        (true, true) => "%I:%M:%S %p",
        (true, false) => "%I:%M %p",
        (false, true) => "%H:%M:%S",
        (false, false) => "%H:%M",
    };
    let msg_date = local_dt.date_naive();
    if msg_date == today {
        local_dt.format(time_fmt).to_string()
    } else if msg_date.year() == today.year() {
        format!("{} {}", local_dt.format("%b %-d,"), local_dt.format(time_fmt))
    } else {
        format!(
            "{} {}",
            local_dt.format("%b %-d, %Y"),
            local_dt.format(time_fmt)
        )
    }
}

/// Format a human-friendly label for a chat date divider line.
pub fn format_date_divider_label(date: NaiveDate, today: NaiveDate) -> String {
    if date == today {
        format!("Today — {}", date.format("%b %-d, %Y"))
    } else if today.pred_opt() == Some(date) {
        format!("Yesterday — {}", date.format("%b %-d, %Y"))
    } else {
        date.format("%B %-d, %Y").to_string()
    }
}

/// Render a full-width horizontal date divider line with a centered date pill in a chat feed.
pub fn render_date_divider(
    ui: &mut egui::Ui,
    date: NaiveDate,
    today: NaiveDate,
    palette: &ThemePalette,
) {
    let label = format_date_divider_label(date, today);
    let avail_w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail_w, 26.0), Sense::empty());
    let painter = ui.painter();

    let font = egui::FontId::proportional(11.5);
    let galley = painter.layout_no_wrap(label, font, palette.text_muted);
    let pill_w = galley.size().x + 20.0;
    let pill_h = (galley.size().y + 6.0).max(20.0);
    let pill_rect = Rect::from_center_size(rect.center(), Vec2::new(pill_w, pill_h));

    let line_y = rect.center().y;
    let line_stroke = Stroke::new(1.0_f32, palette.border);
    if pill_rect.min.x > rect.min.x + 8.0 {
        painter.line_segment(
            [
                egui::pos2(rect.min.x + 4.0, line_y),
                egui::pos2(pill_rect.min.x - 8.0, line_y),
            ],
            line_stroke,
        );
    }
    if rect.max.x > pill_rect.max.x + 8.0 {
        painter.line_segment(
            [
                egui::pos2(pill_rect.max.x + 8.0, line_y),
                egui::pos2(rect.max.x - 4.0, line_y),
            ],
            line_stroke,
        );
    }

    painter.rect(
        pill_rect,
        pill_h * 0.5,
        palette.panel_bg,
        Stroke::new(1.0_f32, palette.border),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        egui::pos2(
            pill_rect.center().x - galley.size().x * 0.5,
            pill_rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        palette.text_muted,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn test_date_divider_and_timestamp_formatting() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 19).unwrap();
        let yesterday = NaiveDate::from_ymd_opt(2026, 12, 18).unwrap();
        let older = NaiveDate::from_ymd_opt(2025, 11, 5).unwrap();

        assert_eq!(
            format_date_divider_label(today, today),
            "Today — Dec 19, 2026"
        );
        assert_eq!(
            format_date_divider_label(yesterday, today),
            "Yesterday — Dec 18, 2026"
        );
        assert_eq!(
            format_date_divider_label(older, today),
            "November 5, 2025"
        );

        let dt_today = Local
            .with_ymd_and_hms(2026, 12, 19, 14, 30, 0)
            .single()
            .unwrap();
        let dt_yest = Local
            .with_ymd_and_hms(2026, 12, 18, 9, 5, 0)
            .single()
            .unwrap();
        let dt_old = Local
            .with_ymd_and_hms(2025, 11, 5, 21, 15, 0)
            .single()
            .unwrap();

        assert_eq!(
            format_message_timestamp(dt_today, today, false, false),
            "14:30"
        );
        assert_eq!(
            format_message_timestamp(dt_yest, today, false, false),
            "Dec 18, 09:05"
        );
        assert_eq!(
            format_message_timestamp(dt_old, today, false, false),
            "Nov 5, 2025 21:15"
        );
    }
}
