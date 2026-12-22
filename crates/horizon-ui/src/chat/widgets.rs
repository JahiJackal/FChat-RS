//! Modular chat UI widgets:
//! - Interactive character name label with clear hover feedback (pointer cursor, soft tinted pill,
//!   and animated underline).
//! - Helper for `/me` action sender prefix formatting.
//! - Smooth GPU-gradient typing indicator bar rendered inside the chat feed's bottom dead space.

use crate::fonts::bold_font_family;
use crate::theme::ThemePalette;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use fchat_protocol::TypingStatus;

/// Height of the bottom dead space reserved below the newest chat message,
/// giving light breathing room while letting the gradient feather smoothly behind it.
pub const CHAT_BOTTOM_DEAD_SPACE: f32 = 16.0;

/// Render a clickable character name with unmistakable hover feedback:
/// - Hand pointer cursor on hover
/// - Smoothly animated soft rounded pill highlight tinted with the character's name color
/// - Crisp underline on hover (or always when `always_underline` is true)
pub fn clickable_character_name(
    ui: &mut Ui,
    display_text: &str,
    color: Color32,
    font_size: f32,
    italics: bool,
    always_underline: bool,
) -> egui::Response {
    let font_id = egui::FontId::new(font_size, bold_font_family());
    let text_size = crate::emoji::render::measure_single_line_with_emojis(
        ui.ctx(),
        display_text,
        &font_id,
        color,
        italics,
    );
    let pad = Vec2::new(4.0, 1.5);
    let desired = text_size + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());

    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    let hov_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("char_name_hov"), hovered || pressed, 0.11);

    if hov_t > 0.01 {
        let alpha = if pressed {
            (62.0 * hov_t) as u8
        } else {
            (38.0 * hov_t) as u8
        };
        let pill_fill = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha);
        let pill_stroke = Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            (90.0 * hov_t) as u8,
        );
        ui.painter().rect(
            rect,
            4.5,
            pill_fill,
            Stroke::new(1.0_f32, pill_stroke),
            egui::StrokeKind::Inside,
        );
    }

    let text_pos = Pos2::new(rect.min.x + pad.x, rect.center().y - text_size.y * 0.5);
    let painted_sz = crate::emoji::render::paint_single_line_with_emojis(
        ui.ctx(),
        ui.painter(),
        text_pos,
        display_text,
        &font_id,
        color,
        italics,
    );

    if always_underline || hov_t > 0.05 {
        let u_alpha = if always_underline {
            210u8
        } else {
            (225.0 * hov_t) as u8
        };
        let u_col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), u_alpha);
        let y = (text_pos.y + painted_sz.y - 1.0).min(rect.max.y - 1.0);
        ui.painter().line_segment(
            [
                Pos2::new(text_pos.x, y),
                Pos2::new(text_pos.x + painted_sz.x, y),
            ],
            Stroke::new(1.2_f32, u_col),
        );
    }

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Format the inline sender prefix for a `/me` action message.
/// Handles possessive/punctuation continuations (e.g. `"/me's ears perk up"` -> `"Alice's ears perk up"`)
/// as well as normal actions (`"/me does a big stretch"` -> `"Alice does a big stretch"`).
pub fn format_action_sender_prefix(sender: &str, body: &str) -> String {
    let trimmed = body.trim_start();
    let no_space = trimmed.starts_with('\'')
        || trimmed.starts_with('’')
        || trimmed.starts_with(',')
        || trimmed.starts_with('.')
        || trimmed.starts_with('!')
        || trimmed.starts_with('?');
    if no_space {
        sender.to_string()
    } else {
        format!("{sender} ")
    }
}

/// Render a smooth gradient typing indicator bar anchored inside the bottom dead space
/// of a DM chat viewport (`chat_rect`). Uses a vertex-colored `Mesh` for a silky GPU gradient
/// that fades seamlessly into the chat background at the top and glows gently with the theme accent
/// while the partner is typing.
pub fn render_typing_gradient_bar(
    ctx: &egui::Context,
    conv_key: &str,
    conv_name: &str,
    typing_state: TypingStatus,
    chat_rect: Rect,
    modal_open: bool,
    palette: &ThemePalette,
) {
    let is_active = !modal_open && typing_state != TypingStatus::Clear;
    let fade_id = egui::Id::new(("typing_gradient_fade", conv_key));
    let last_label_id = egui::Id::new(("typing_gradient_last_lbl", conv_key));
    let fade = ctx.animate_bool_with_time(fade_id, is_active, 0.24);

    if is_active {
        let lbl = match typing_state {
            TypingStatus::Typing => format!("{conv_name} is typing"),
            TypingStatus::Paused => format!("{conv_name} has entered text"),
            TypingStatus::Clear => String::new(),
        };
        ctx.data_mut(|d| {
            d.insert_temp(last_label_id, (lbl, typing_state == TypingStatus::Typing))
        });
    }

    if fade <= 0.01 {
        return;
    }

    let (label_text, animate_dots) = ctx
        .data(|d| d.get_temp::<(String, bool)>(last_label_id))
        .unwrap_or_else(|| (format!("{conv_name} is typing"), true));

    // Slightly taller than CHAT_BOTTOM_DEAD_SPACE so the soft transparent top edge
    // gently feathers into the bottom of the newest message without obscuring it.
    let band_h = 38.0_f32;
    let band_rect = Rect::from_min_max(
        Pos2::new(chat_rect.min.x, (chat_rect.max.y - band_h).max(chat_rect.min.y)),
        chat_rect.max,
    );

    let t = ctx.input(|i| i.time) as f32;
    let pulse = if animate_dots {
        0.90 + 0.10 * (t * 2.2).sin()
    } else {
        0.82
    };

    let accent = palette.accent;
    let base = palette.sidebar_bg;
    let panel = palette.panel_bg;

    // Subtle theme-harmonized blend (mostly surface tone with a whisper of the theme accent)
    let mix_accent = |a: Color32, b: Color32, ratio: f32, alpha: u8| -> Color32 {
        let r = (a.r() as f32 * (1.0 - ratio) + b.r() as f32 * ratio).round() as u8;
        let g = (a.g() as f32 * (1.0 - ratio) + b.g() as f32 * ratio).round() as u8;
        let bl = (a.b() as f32 * (1.0 - ratio) + b.b() as f32 * ratio).round() as u8;
        Color32::from_rgba_unmultiplied(r, g, bl, alpha)
    };

    let top_left = mix_accent(base, accent, 0.12, 0);
    let top_right = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), 0);
    let mid_left = mix_accent(base, accent, 0.18, (48.0 * fade * pulse) as u8);
    let mid_center = mix_accent(panel, accent, 0.08, (36.0 * fade * pulse) as u8);
    let mid_right = Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), (28.0 * fade) as u8);
    let bot_left = mix_accent(base, accent, 0.24, (190.0 * fade * pulse) as u8);
    let bot_mid = mix_accent(panel, accent, 0.10, (170.0 * fade * pulse) as u8);
    let bot_right = Color32::from_rgba_unmultiplied(
        base.r(),
        base.g(),
        base.b(),
        (140.0 * fade) as u8,
    );

    let text_a = (215.0 * fade) as u8;
    let text_col = Color32::from_rgba_unmultiplied(
        palette.text_muted.r(),
        palette.text_muted.g(),
        palette.text_muted.b(),
        text_a,
    );
    let dot_col = Color32::from_rgba_unmultiplied(
        accent.r(),
        accent.g(),
        accent.b(),
        (200.0 * fade) as u8,
    );

    egui::Area::new(egui::Id::new(("typing_gradient_area", conv_key)))
        .order(egui::Order::Foreground)
        .fixed_pos(band_rect.min)
        .interactable(false)
        .sense(Sense::empty())
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(band_rect.size(), Sense::empty());
            let painter = ui.painter();

            // 9-vertex quadratic-eased GPU gradient mesh so there is no hard Mach-band line at the top
            let mid_x = rect.min.x + rect.width() * 0.42;
            let mid_y = rect.min.y + rect.height() * 0.45;
            let mut mesh = Mesh::default();
            mesh.vertices = vec![
                // Top row (alpha = 0)
                Vertex { pos: Pos2::new(rect.min.x, rect.min.y), uv: WHITE_UV, color: top_left },
                Vertex { pos: Pos2::new(mid_x, rect.min.y), uv: WHITE_UV, color: top_right },
                Vertex { pos: Pos2::new(rect.max.x, rect.min.y), uv: WHITE_UV, color: top_right },
                // Middle row (gentle ease-in)
                Vertex { pos: Pos2::new(rect.min.x, mid_y), uv: WHITE_UV, color: mid_left },
                Vertex { pos: Pos2::new(mid_x, mid_y), uv: WHITE_UV, color: mid_center },
                Vertex { pos: Pos2::new(rect.max.x, mid_y), uv: WHITE_UV, color: mid_right },
                // Bottom row
                Vertex { pos: Pos2::new(rect.min.x, rect.max.y), uv: WHITE_UV, color: bot_left },
                Vertex { pos: Pos2::new(mid_x, rect.max.y), uv: WHITE_UV, color: bot_mid },
                Vertex { pos: Pos2::new(rect.max.x, rect.max.y), uv: WHITE_UV, color: bot_right },
            ];
            mesh.indices = vec![
                0, 1, 3, 1, 4, 3,
                1, 2, 4, 2, 5, 4,
                3, 4, 6, 4, 7, 6,
                4, 5, 7, 5, 8, 7,
            ];
            painter.add(egui::Shape::mesh(mesh));

            // Animated typing dots + subtle italic label tucked cleanly at the bottom
            let slide_y = (1.0 - fade) * 4.0;
            let center_y = rect.max.y - 11.0 + slide_y;
            let dots_start_x = rect.min.x + 14.0;
            for i in 0..3 {
                let bob = if animate_dots {
                    ((t * 6.0 - i as f32 * 0.9).sin().max(0.0)) * 2.8
                } else {
                    0.0
                };
                let cx = dots_start_x + i as f32 * 6.5;
                let cy = center_y + 1.0 - bob;
                painter.circle_filled(Pos2::new(cx, cy), 2.1, dot_col);
            }
            if animate_dots {
                ctx.request_repaint();
            }

            let mut job = egui::text::LayoutJob::default();
            job.append(
                &label_text,
                0.0,
                egui::text::TextFormat {
                    font_id: egui::FontId::proportional(12.0),
                    color: text_col,
                    italics: true,
                    ..Default::default()
                },
            );
            let italic_galley = ui.fonts(|f| f.layout_job(job));
            let label_pos = Pos2::new(dots_start_x + 24.0, center_y - italic_galley.size().y * 0.5);
            painter.galley(label_pos, italic_galley, text_col);
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_action_sender_prefix_spacing() {
        assert_eq!(
            format_action_sender_prefix("Alice", "does a big stretch."),
            "Alice "
        );
        assert_eq!(
            format_action_sender_prefix("Alice", "'s ears perk up!"),
            "Alice"
        );
        assert_eq!(
            format_action_sender_prefix("Alice", ", smiling warmly, waves."),
            "Alice"
        );
    }
}
