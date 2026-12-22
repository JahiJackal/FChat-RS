//! Top-left floating Character Hover Preview Card.
//! Painted purely via `ctx.layer_painter(LayerId::new(Order::Tooltip, ...))` with zero `egui::Area`
//! or `Ui` widgets so it is 100% transparent to BOTH mouse hover AND mouse clicks.

use crate::bbcode::inline_layout::{flatten_inline_items, InlineItem, TextStyleState};
use crate::bbcode_render::extract_urls;
use crate::fonts::bold_font_family;
use crate::media::{fit_media_size, ImageCache, MediaStatus};
use crate::theme::{status_glyph, ThemePalette};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontFamily, FontId, LayerId, Order, Pos2, Rect, Stroke, Vec2};
use fchat_bbcode::{BBCodeNode, BBCodeParser};
use fchat_core::ChatSession;
use fchat_protocol::{eicon_url, Gender, Status};
use fchat_storage::GeneralSettings;
use std::collections::{HashMap, HashSet};

const HOVERED_CHAR_KEY: &str = "fchat_rs_hovered_character_card";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HoverActionHint {
    Profile,
    Conversation,
}

impl HoverActionHint {
    fn footer_text(self) -> &'static str {
        match self {
            Self::Profile => "Left-click: Profile  •  Right-click: Options",
            Self::Conversation => {
                "Left-click: Open Conversation  •  Middle-click: Close  •  Drag: Reorder"
            }
        }
    }
}

/// Clear the hovered character for the current frame (called once at start of each frame).
pub fn clear_hovered_character(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(HOVERED_CHAR_KEY),
            None::<(String, Order, HoverActionHint)>,
        )
    });
}

/// Kept for API compatibility; pure `layer_painter` rendering requires no overlay rect tracking.
pub fn clear_hover_card_overlay(_ctx: &egui::Context) {}

/// Record a hovered character widget for the top-left preview card.
pub fn check_character_hover(ui: &egui::Ui, resp: &egui::Response, name: &str) {
    check_character_hover_rect_with_hint(
        ui,
        resp.hovered(),
        resp.rect,
        name,
        HoverActionHint::Profile,
    );
}

/// Record a custom-painted hovered row for the top-left preview card with an explicit footer hint.
pub fn check_character_hover_rect_with_hint(
    ui: &egui::Ui,
    hovered: bool,
    _rect: Rect,
    name: &str,
    hint: HoverActionHint,
) {
    if !hovered || name.is_empty() {
        return;
    }
    let order = ui.layer_id().order;
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::new(HOVERED_CHAR_KEY),
            Some((name.to_string(), order, hint)),
        );
    });
}

/// Read the character currently hovered this frame along with its layer order and action hint.
pub fn get_hovered_character(ctx: &egui::Context) -> Option<(String, Order, HoverActionHint)> {
    ctx.data(|d| {
        d.get_temp::<Option<(String, Order, HoverActionHint)>>(egui::Id::new(HOVERED_CHAR_KEY))
    })
    .flatten()
}

fn layout_wrapped_line(
    ctx: &egui::Context,
    text: &str,
    font_id: FontId,
    color: Color32,
    italics: bool,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(40.0);
    job.append(
        text,
        0.0,
        TextFormat {
            font_id,
            color,
            italics,
            ..Default::default()
        },
    );
    ctx.fonts(|f| f.layout_job(job))
}

fn build_status_layout_job(
    nodes: &[BBCodeNode],
    palette: &ThemePalette,
    base_size: f32,
    max_width: f32,
) -> (LayoutJob, Vec<String>) {
    let mut items = Vec::new();
    flatten_inline_items(nodes, TextStyleState::default(), &mut items);

    let mut job = LayoutJob::default();
    job.wrap.max_width = max_width.max(40.0);
    let mut eicons = Vec::new();

    for item in items {
        match item {
            InlineItem::TextSpan { text, style } => {
                let size = (base_size * style.scale).max(9.0);
                let family = if style.tags.bold || style.tags.heading {
                    bold_font_family()
                } else {
                    FontFamily::Proportional
                };
                let color = if let Some(c) = style.tags.color {
                    let (r, g, b) = c.rgb(palette.dark);
                    Color32::from_rgb(r, g, b)
                } else {
                    palette.text_primary
                };
                job.append(
                    text,
                    0.0,
                    TextFormat {
                        font_id: FontId::new(size, family),
                        color,
                        italics: style.tags.italic,
                        underline: if style.tags.underline {
                            Stroke::new(1.0_f32, color)
                        } else {
                            Stroke::NONE
                        },
                        strikethrough: if style.tags.strikethrough {
                            Stroke::new(1.0_f32, color)
                        } else {
                            Stroke::NONE
                        },
                        valign: if style.tags.sup {
                            Align::TOP
                        } else {
                            Align::BOTTOM
                        },
                        ..Default::default()
                    },
                );
            }
            InlineItem::Newline => {
                job.append(
                    "\n",
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(base_size),
                        color: palette.text_primary,
                        ..Default::default()
                    },
                );
            }
            InlineItem::Widget { node, style } => match node {
                BBCodeNode::Url { label, domain, .. } => {
                    let col = Color32::from_rgb(0x5c, 0xa8, 0xff);
                    job.append(
                        &format!("{label} [{domain}]"),
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional((base_size * style.scale).max(9.0)),
                            color: col,
                            underline: Stroke::new(1.0_f32, col),
                            ..Default::default()
                        },
                    );
                }
                BBCodeNode::User(u) => {
                    job.append(
                        u,
                        0.0,
                        TextFormat {
                            font_id: FontId::new(base_size, bold_font_family()),
                            color: palette.accent_hover,
                            ..Default::default()
                        },
                    );
                }
                BBCodeNode::Channel { title, .. } => {
                    job.append(
                        &format!("#{title}"),
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(base_size * 0.94),
                            color: Color32::from_rgb(0x88, 0xc8, 0xff),
                            ..Default::default()
                        },
                    );
                }
                BBCodeNode::EIcon(name) => {
                    if eicons.len() < 8 {
                        eicons.push(name.clone());
                    }
                }
                BBCodeNode::Spoiler(_) => {
                    job.append(
                        "[spoiler]",
                        0.0,
                        TextFormat {
                            font_id: FontId::proportional(base_size * 0.9),
                            color: palette.warning,
                            ..Default::default()
                        },
                    );
                }
                _ => {}
            },
        }
    }

    (job, eicons)
}

#[allow(clippy::too_many_arguments)]
pub fn render_character_hover_card(
    ctx: &egui::Context,
    name: &str,
    _source_order: Order,
    hint: HoverActionHint,
    sess: &ChatSession,
    memos: &HashMap<String, (u64, String)>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    _revealed_spoilers: &mut HashSet<String>,
) {
    let chars_guard = sess.characters_read();
    let ch = chars_guard.get(&name.to_lowercase());
    let display_name = ch.map(|c| c.name.as_str()).unwrap_or(name);
    let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
    let status = ch.map(|c| c.status).unwrap_or(Status::Offline);
    let status_text = ch.map(|c| c.status_text.as_str()).unwrap_or("");
    let is_char_friend = sess.is_character_friend(display_name);
    let is_friend = is_char_friend || ch.map(|c| c.is_friend).unwrap_or(false);
    let other_friends = sess.other_friend_characters(display_name);
    let is_bookmarked = ch.map(|c| c.is_bookmarked).unwrap_or(false);
    let is_chat_op = ch.map(|c| c.is_chat_op).unwrap_or(false);
    let memo_text = memos
        .get(&display_name.to_lowercase())
        .map(|(_, m)| m.trim())
        .filter(|m| !m.is_empty());

    let is_vanished = general.is_vanished(display_name);
    let name_color = if is_vanished {
        palette.vanished_name_color()
    } else {
        palette.character_name_color(
            gender,
            images.effective_name_color_override(display_name),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    };
    let status_col = palette.status_color(status);
    let screen = ctx.screen_rect();
    let pad = 12.0_f32;
    let card_width = 360.0_f32.min((screen.width() - 48.0).max(240.0));
    let card_min = screen.min + Vec2::new(12.0, 42.0);
    let content_left = card_min.x + pad;
    let content_w = card_width;

    let painter = ctx.layer_painter(LayerId::new(
        Order::Tooltip,
        egui::Id::new("top_left_character_hover_card"),
    ));

    // Reserve placeholder indices for shadow + card background so we can size them exactly
    let shadow_idx = painter.add(egui::Shape::Noop);
    let bg_idx = painter.add(egui::Shape::Noop);

    let av_sz = 76.0_f32;
    let top_y = card_min.y + pad;
    let av_rect = Rect::from_min_size(Pos2::new(content_left, top_y), Vec2::splat(av_sz));

    // Avatar (aspect-preserved contain inside 76x76 box) + status dot
    painter.rect_filled(av_rect, 8.0, palette.sidebar_bg);
    if let Some((tex, sz)) = images.get_or_load_avatar(ctx, display_name) {
        let disp = fit_media_size(sz, av_sz, av_sz);
        let img_rect = Rect::from_center_size(av_rect.center(), disp);
        painter.image(
            tex.id(),
            img_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    let dot_center = Pos2::new(av_rect.max.x - 4.0, av_rect.max.y - 4.0);
    painter.circle_filled(dot_center, 7.0, palette.panel_bg);
    painter.circle_filled(dot_center, 5.0, status_col);

    // Right-hand header column
    let text_x = av_rect.max.x + 12.0;
    let text_w = (content_w - av_sz - 12.0).max(120.0);
    let mut col_y = top_y;

    let formatted_name = crate::theme::format_character_display_name_with_prefix(
        display_name,
        is_vanished,
        general.character_prefix(display_name),
    );
    let name_font = FontId::new((general.font_size + 2.0).clamp(14.0, 20.0), bold_font_family());
    if !crate::emoji::cache::current_emoji_style(ctx).uses_font_only()
        && crate::emoji::contains_emoji(&formatted_name)
    {
        let painted = crate::emoji::render::paint_single_line_with_emojis(
            ctx,
            &painter,
            Pos2::new(text_x, col_y),
            &formatted_name,
            &name_font,
            name_color,
            false,
        );
        col_y += painted.y + 3.0;
    } else {
        let name_g = layout_wrapped_line(ctx, &formatted_name, name_font, name_color, false, text_w);
        painter.galley(Pos2::new(text_x, col_y), name_g.clone(), name_color);
        col_y += name_g.size().y + 3.0;
    }

    // Status + Gender line
    let mut sg_job = LayoutJob::default();
    sg_job.wrap.max_width = text_w;
    let sg_size = (general.font_size * 0.90).max(11.5);
    sg_job.append(
        &format!("{} {}", status_glyph(status), status.display_name()),
        0.0,
        TextFormat {
            font_id: FontId::proportional(sg_size),
            color: status_col,
            ..Default::default()
        },
    );
    sg_job.append(
        &format!("  •  {}", gender.as_str()),
        0.0,
        TextFormat {
            font_id: FontId::proportional(sg_size),
            color: palette.text_muted,
            ..Default::default()
        },
    );
    let sg_g = ctx.fonts(|f| f.layout_job(sg_job));
    painter.galley(Pos2::new(text_x, col_y), sg_g.clone(), status_col);
    col_y += sg_g.size().y + 3.0;

    // Badges (Vanished / Friend / Friend of <chars> / Bookmark / Chat Op)
    if is_vanished || is_friend || !other_friends.is_empty() || is_bookmarked || is_chat_op {
        let mut b_job = LayoutJob::default();
        b_job.wrap.max_width = text_w;
        let b_size = 11.5_f32;
        let mut add_badge = |txt: &str, col: Color32| {
            if !b_job.text.is_empty() {
                b_job.append(
                    "  ",
                    0.0,
                    TextFormat {
                        font_id: FontId::proportional(b_size),
                        color: col,
                        ..Default::default()
                    },
                );
            }
            b_job.append(
                txt,
                0.0,
                TextFormat {
                    font_id: FontId::proportional(b_size),
                    color: col,
                    ..Default::default()
                },
            );
        };
        if is_vanished {
            add_badge("◌ Vanished", palette.vanished_name_color());
        }
        if is_char_friend || (is_friend && other_friends.is_empty()) {
            add_badge("★ Friend", palette.success);
        }
        if !other_friends.is_empty() {
            let list = if other_friends.len() <= 3 {
                other_friends.join(", ")
            } else {
                format!(
                    "{} (+{} more)",
                    other_friends[..3].join(", "),
                    other_friends.len() - 3
                )
            };
            let lbl = if is_char_friend {
                format!("(also Friend of {list})")
            } else {
                format!("★ Friend of {list}")
            };
            add_badge(&lbl, palette.success);
        }
        if is_bookmarked {
            add_badge("🔖 Bookmark", palette.bookmark);
        }
        if is_chat_op {
            add_badge("♦ Chat Op", palette.warning);
        }
        let b_g = ctx.fonts(|f| f.layout_job(b_job));
        painter.galley(Pos2::new(text_x, col_y), b_g.clone(), palette.success);
        col_y += b_g.size().y + 3.0;
    }

    if let Some(memo) = memo_text {
        let memo_g = layout_wrapped_line(
            ctx,
            &format!("Memo: {memo}"),
            FontId::proportional(11.5),
            palette.text_muted,
            true,
            text_w,
        );
        painter.galley(Pos2::new(text_x, col_y), memo_g.clone(), palette.text_muted);
        col_y += memo_g.size().y + 2.0;
    }

    let mut cur_y = col_y.max(av_rect.max.y);

    // Status message BBCode + inline eicons + optional media preview thumbnail
    if !status_text.is_empty() {
        cur_y += 8.0;
        painter.line_segment(
            [
                Pos2::new(content_left, cur_y),
                Pos2::new(content_left + content_w, cur_y),
            ],
            Stroke::new(1.0_f32, palette.border),
        );
        cur_y += 8.0;

        let parser = BBCodeParser::chat().with_disallowed(general.disallowed_tags.clone());
        let nodes = parser.parse(status_text);
        let (st_job, eicons) = build_status_layout_job(
            &nodes,
            palette,
            (general.font_size * 0.90).max(11.5),
            content_w,
        );
        if !st_job.text.trim().is_empty() {
            let st_g = ctx.fonts(|f| f.layout_job(st_job));
            painter.galley(
                Pos2::new(content_left, cur_y),
                st_g.clone(),
                palette.text_primary,
            );
            cur_y += st_g.size().y + 4.0;
        }

        if !eicons.is_empty() {
            let icon_sz = 40.0_f32;
            let mut ex = content_left;
            let mut row_used = false;
            for ename in &eicons {
                if ex + icon_sz > content_left + content_w {
                    ex = content_left;
                    cur_y += icon_sz + 2.0;
                }
                let url = eicon_url(ename, general.animated_eicons);
                let er = Rect::from_min_size(Pos2::new(ex, cur_y), Vec2::splat(icon_sz));
                if let Some(tex) = images.get_or_load(ctx, &url) {
                    painter.image(
                        tex.id(),
                        er,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                } else {
                    painter.rect_filled(er, 3.0, palette.sidebar_bg);
                }
                ex += icon_sz + 2.0;
                row_used = true;
            }
            if row_used {
                cur_y += icon_sz + 4.0;
            }
        }

        let urls = extract_urls(&nodes);
        if let Some(first_url) = urls.first() {
            if crate::media::looks_like_media_url(first_url) {
                if let MediaStatus::Ready { texture, size, .. } =
                    images.get_or_load_media(ctx, first_url)
                {
                    let disp = fit_media_size(size, content_w, 220.0);
                    let img_r = Rect::from_min_size(Pos2::new(content_left, cur_y), disp);
                    painter.image(
                        texture.id(),
                        img_r,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    cur_y += disp.y + 4.0;
                }
            }
        }
    }

    // Footer action hint
    cur_y += 5.0;
    let foot_g = layout_wrapped_line(
        ctx,
        hint.footer_text(),
        FontId::proportional(10.5),
        palette.text_muted,
        false,
        content_w,
    );
    painter.galley(
        Pos2::new(content_left, cur_y),
        foot_g.clone(),
        palette.text_muted,
    );
    cur_y += foot_g.size().y;

    // Finalize card shadow & background behind all painted elements
    let card_rect = Rect::from_min_max(
        card_min,
        Pos2::new(card_min.x + card_width + pad * 2.0, cur_y + pad),
    );
    let shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 2,
        color: Color32::from_black_alpha(140),
    };
    painter.set(shadow_idx, shadow.as_shape(card_rect, 10.0));
    painter.set(
        bg_idx,
        egui::Shape::rect_filled(card_rect, 10.0, palette.panel_bg),
    );
    painter.rect_stroke(
        card_rect,
        10.0,
        Stroke::new(1.5_f32, palette.accent),
        egui::StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_click_passes_through_layer_painter_hover_card() {
        let ctx = egui::Context::default();
        let mut clicked = false;

        let render_frame = |ctx: &egui::Context, clicked: &mut bool| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let resp = ui.add_sized(Vec2::new(200.0, 60.0), egui::Button::new("Target"));
                if resp.clicked() {
                    *clicked = true;
                }
            });
            let painter = ctx.layer_painter(LayerId::new(
                Order::Tooltip,
                egui::Id::new("test_click_through_tooltip"),
            ));
            painter.rect_filled(
                Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(220.0, 80.0)),
                8.0,
                Color32::from_rgb(20, 20, 30),
            );
        };

        let _ = ctx.run(Default::default(), |ctx| render_frame(ctx, &mut clicked));

        let mut hover = egui::RawInput::default();
        hover.events.push(egui::Event::PointerMoved(Pos2::new(50.0, 30.0)));
        let _ = ctx.run(hover, |ctx| render_frame(ctx, &mut clicked));

        let mut press = egui::RawInput::default();
        press.events.push(egui::Event::PointerMoved(Pos2::new(50.0, 30.0)));
        press.events.push(egui::Event::PointerButton {
            pos: Pos2::new(50.0, 30.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(press, |ctx| render_frame(ctx, &mut clicked));

        let mut release = egui::RawInput::default();
        release.events.push(egui::Event::PointerMoved(Pos2::new(50.0, 30.0)));
        release.events.push(egui::Event::PointerButton {
            pos: Pos2::new(50.0, 30.0),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(release, |ctx| render_frame(ctx, &mut clicked));

        assert!(
            clicked,
            "Click through layer_painter hover card should reach the underlying button"
        );
    }
}
