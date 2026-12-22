//! Inline emoji measurement, painting, and egui widget helpers.

use super::cache::{current_emoji_style, lookup_emoji_texture, lookup_emoji_texture_for_style};
use super::{contains_emoji, split_text_and_emojis, TextOrEmoji};
use egui::{Color32, FontId, Pos2, Rect, Sense, Ui, Vec2};
use fchat_storage::EmojiStyle;

/// Compute the pixel square size for an inline emoji at `font_size`.
pub fn emoji_px_for_font(font_size: f32) -> f32 {
    (font_size * 1.15).round().max(12.0)
}

/// Render a single emoji inline in `ui` using the active `EmojiStyle` (falling back to the
/// monochrome font glyph if still loading or using `NotoMono`).
pub fn add_inline_emoji(
    ui: &mut Ui,
    emoji: &str,
    font_id: FontId,
    color: Color32,
) -> egui::Response {
    if let Some((tex, tint_mono)) = lookup_emoji_texture(ui.ctx(), emoji) {
        let px = emoji_px_for_font(font_id.size);
        let tint = if tint_mono { color } else { Color32::WHITE };
        return ui.add(
            egui::Image::new((tex.id(), Vec2::splat(px)))
                .tint(tint)
                .sense(Sense::hover()),
        );
    }
    ui.add(
        egui::Label::new(egui::RichText::new(emoji).font(font_id).color(color)).selectable(false),
    )
}

/// Render a single emoji for an explicit `EmojiStyle` (used in the Settings preview strip).
pub fn add_inline_emoji_for_style(
    ui: &mut Ui,
    style: EmojiStyle,
    emoji: &str,
    size_px: f32,
    color: Color32,
) {
    if let Some((tex, tint_mono)) = lookup_emoji_texture_for_style(ui.ctx(), style, emoji) {
        let tint = if tint_mono { color } else { Color32::WHITE };
        ui.add(egui::Image::new((tex.id(), Vec2::splat(size_px))).tint(tint));
    } else {
        ui.add(
            egui::Label::new(
                egui::RichText::new(emoji)
                    .size(size_px * 0.85)
                    .color(color),
            )
            .selectable(false),
        );
    }
}

/// Measure a single-line string containing optional inline emojis.
pub fn measure_single_line_with_emojis(
    ctx: &egui::Context,
    text: &str,
    font_id: &FontId,
    color: Color32,
    italics: bool,
) -> Vec2 {
    let style = current_emoji_style(ctx);
    if style.uses_font_only() || !contains_emoji(text) {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.0,
            egui::text::TextFormat {
                font_id: font_id.clone(),
                color,
                italics,
                ..Default::default()
            },
        );
        let g = ctx.fonts(|f| f.layout_job(job));
        return g.size();
    }

    let emoji_px = emoji_px_for_font(font_id.size);
    let mut total_w = 0.0_f32;
    let mut max_h = emoji_px;
    for part in split_text_and_emojis(text) {
        match part {
            TextOrEmoji::Text(t) => {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    t,
                    0.0,
                    egui::text::TextFormat {
                        font_id: font_id.clone(),
                        color,
                        italics,
                        ..Default::default()
                    },
                );
                let g = ctx.fonts(|f| f.layout_job(job));
                total_w += g.size().x;
                max_h = max_h.max(g.size().y);
            }
            TextOrEmoji::Emoji(em) => {
                if lookup_emoji_texture(ctx, em).is_some() {
                    total_w += emoji_px + 1.0;
                } else {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        em,
                        0.0,
                        egui::text::TextFormat {
                            font_id: font_id.clone(),
                            color,
                            italics,
                            ..Default::default()
                        },
                    );
                    let g = ctx.fonts(|f| f.layout_job(job));
                    total_w += g.size().x;
                    max_h = max_h.max(g.size().y);
                }
            }
        }
    }
    Vec2::new(total_w, max_h)
}

/// Paint a single-line string containing optional inline emojis at `origin` using `painter`.
/// Returns the painted size `(width, height)`.
pub fn paint_single_line_with_emojis(
    ctx: &egui::Context,
    painter: &egui::Painter,
    origin: Pos2,
    text: &str,
    font_id: &FontId,
    color: Color32,
    italics: bool,
) -> Vec2 {
    let style = current_emoji_style(ctx);
    if style.uses_font_only() || !contains_emoji(text) {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            text,
            0.0,
            egui::text::TextFormat {
                font_id: font_id.clone(),
                color,
                italics,
                ..Default::default()
            },
        );
        let g = ctx.fonts(|f| f.layout_job(job));
        let sz = g.size();
        painter.galley(origin, g, color);
        return sz;
    }

    let total_sz = measure_single_line_with_emojis(ctx, text, font_id, color, italics);
    let emoji_px = emoji_px_for_font(font_id.size);
    let mut x = origin.x;

    for part in split_text_and_emojis(text) {
        match part {
            TextOrEmoji::Text(t) => {
                let mut job = egui::text::LayoutJob::default();
                job.append(
                    t,
                    0.0,
                    egui::text::TextFormat {
                        font_id: font_id.clone(),
                        color,
                        italics,
                        ..Default::default()
                    },
                );
                let g = ctx.fonts(|f| f.layout_job(job));
                let gsz = g.size();
                let y = origin.y + (total_sz.y - gsz.y) * 0.5;
                painter.galley(Pos2::new(x, y), g, color);
                x += gsz.x;
            }
            TextOrEmoji::Emoji(em) => {
                if let Some((tex, tint_mono)) = lookup_emoji_texture(ctx, em) {
                    let y = origin.y + (total_sz.y - emoji_px) * 0.5;
                    let rect = Rect::from_min_size(Pos2::new(x, y), Vec2::splat(emoji_px));
                    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                    let tint = if tint_mono { color } else { Color32::WHITE };
                    painter.image(tex.id(), rect, uv, tint);
                    x += emoji_px + 1.0;
                } else {
                    let mut job = egui::text::LayoutJob::default();
                    job.append(
                        em,
                        0.0,
                        egui::text::TextFormat {
                            font_id: font_id.clone(),
                            color,
                            italics,
                            ..Default::default()
                        },
                    );
                    let g = ctx.fonts(|f| f.layout_job(job));
                    let gsz = g.size();
                    let y = origin.y + (total_sz.y - gsz.y) * 0.5;
                    painter.galley(Pos2::new(x, y), g, color);
                    x += gsz.x;
                }
            }
        }
    }

    total_sz
}

/// Render a character's name with optional vanished symbol and bold custom Mark prefix,
/// automatically drawing any emojis in the Mark prefix using the active `EmojiStyle`.
#[allow(clippy::too_many_arguments)]
pub fn add_character_name_with_emojis(
    ui: &mut Ui,
    leading: &str,
    name: &str,
    trailing: &str,
    is_vanished: bool,
    custom_prefix: Option<&str>,
    color: Color32,
    font_size: f32,
    name_bold: bool,
    italics: bool,
    sense: Sense,
) -> egui::Response {
    let style = current_emoji_style(ui.ctx());
    let prefix_has_emoji = !style.uses_font_only()
        && custom_prefix.map(contains_emoji).unwrap_or(false);

    if !prefix_has_emoji {
        let job = crate::theme::character_name_layout_job(
            leading,
            name,
            trailing,
            is_vanished,
            custom_prefix,
            color,
            font_size,
            name_bold,
            italics,
        );
        return ui.add(
            egui::Label::new(job)
                .truncate()
                .selectable(false)
                .sense(sense),
        );
    }

    let bold_font = FontId::new(font_size, crate::fonts::bold_font_family());
    let name_font = FontId::new(
        font_size,
        if name_bold {
            crate::fonts::bold_font_family()
        } else {
            egui::FontFamily::Proportional
        },
    );

    let mut segments: Vec<(String, FontId)> = Vec::new();
    if !leading.is_empty() {
        segments.push((leading.to_string(), name_font.clone()));
    }
    if is_vanished {
        segments.push((crate::theme::VANISHED_SYMBOL.to_string(), bold_font.clone()));
    }
    if let Some(p) = custom_prefix.map(str::trim).filter(|p| !p.is_empty()) {
        segments.push((p.to_string(), bold_font));
        segments.push((" ".to_string(), name_font.clone()));
    }
    segments.push((format!("{name}{trailing}"), name_font));

    let mut total_w = 0.0_f32;
    let mut max_h = font_size;
    for (seg, fid) in &segments {
        let sz = measure_single_line_with_emojis(ui.ctx(), seg, fid, color, italics);
        total_w += sz.x;
        max_h = max_h.max(sz.y);
    }
    let avail_w = ui.available_width().max(24.0);
    let desired = Vec2::new(total_w.min(avail_w), max_h);
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let painter = ui.painter_at(rect);
    let mut x = rect.min.x;
    for (seg, fid) in &segments {
        if x >= rect.max.x {
            break;
        }
        let sz = paint_single_line_with_emojis(
            ui.ctx(),
            &painter,
            Pos2::new(x, rect.min.y + (rect.height() - max_h) * 0.5),
            seg,
            fid,
            color,
            italics,
        );
        x += sz.x;
    }

    resp
}
