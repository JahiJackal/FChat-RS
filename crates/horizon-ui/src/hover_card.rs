//! Top-left floating Character Hover Preview Card (always rendered above UI, completely ignoring mouse).

use crate::bbcode_render::{
    extract_urls, render_bbcode, render_hover_media_preview, BBCodeRenderCtx,
};
use crate::fonts::bold_font_family;
use crate::media::{add_avatar_image, ImageCache};
use crate::theme::{status_glyph, ThemePalette};
use egui::{Color32, Order, Rect, RichText, Sense, Stroke, Vec2};
use fchat_bbcode::BBCodeParser;
use fchat_core::ChatSession;
use fchat_protocol::{Gender, Status};
use fchat_storage::GeneralSettings;
use std::collections::{HashMap, HashSet};

const HOVERED_CHAR_KEY: &str = "fchat_rs_hovered_character_card";
const HOVER_CARD_OVERLAY_KEY: &str = "fchat_rs_hover_card_overlay_state";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HoverActionHint {
    Profile,
    Conversation,
}

impl HoverActionHint {
    fn footer_text(self) -> &'static str {
        match self {
            Self::Profile => "Left-click: Profile  •  Right-click: Options",
            Self::Conversation => "Left-click: Open Conversation  •  Middle-click: Close  •  Drag: Reorder",
        }
    }
}

#[derive(Clone, Copy)]
struct HoverCardOverlayState {
    rect: Rect,
    source_order: Order,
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

/// Clear the recorded hover-card screen rect when the hover card is not visible.
pub fn clear_hover_card_overlay(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<HoverCardOverlayState>(egui::Id::new(HOVER_CARD_OVERLAY_KEY)));
}

/// Check if a character widget is hovered—either normally via `resp.hovered()`, or geometrically
/// through the top-left hover card if the card is currently covering the pointer (since egui 0.31's
/// `hit_test` blocks `resp.hovered()` behind any `Area` containing widgets).
pub fn check_character_hover(ui: &egui::Ui, resp: &egui::Response, name: &str) {
    check_character_hover_rect_with_hint(ui, resp.hovered(), resp.rect, name, HoverActionHint::Profile);
}

/// Same as `check_character_hover` for custom-painted rows with an explicit hover flag, rect, and footer hint.
pub fn check_character_hover_rect_with_hint(
    ui: &egui::Ui,
    hovered: bool,
    rect: Rect,
    name: &str,
    hint: HoverActionHint,
) {
    if name.is_empty() {
        return;
    }
    let order = ui.layer_id().order;
    let ctx = ui.ctx();
    if hovered {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::new(HOVERED_CHAR_KEY),
                Some((name.to_string(), order, hint)),
            );
        });
        return;
    }
    if let Some(overlay) =
        ctx.data(|d| d.get_temp::<HoverCardOverlayState>(egui::Id::new(HOVER_CARD_OVERLAY_KEY)))
    {
        if overlay.source_order == order {
            if let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) {
                if overlay.rect.contains(pos) {
                    let visible = rect.intersect(ui.clip_rect());
                    if visible.is_positive() && visible.contains(pos) {
                        ctx.data_mut(|d| {
                            d.insert_temp(
                                egui::Id::new(HOVERED_CHAR_KEY),
                                Some((name.to_string(), order, hint)),
                            );
                        });
                    }
                }
            }
        }
    }
}

/// Read the character currently hovered this frame along with its layer order and action hint (if any).
pub fn get_hovered_character(ctx: &egui::Context) -> Option<(String, Order, HoverActionHint)> {
    ctx.data(|d| {
        d.get_temp::<Option<(String, Order, HoverActionHint)>>(egui::Id::new(HOVERED_CHAR_KEY))
    })
    .flatten()
}

#[allow(clippy::too_many_arguments)]
pub fn render_character_hover_card(
    ctx: &egui::Context,
    name: &str,
    source_order: Order,
    hint: HoverActionHint,
    sess: &ChatSession,
    memos: &HashMap<String, (u64, String)>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    revealed_spoilers: &mut HashSet<String>,
) {
    let ch = sess.get_character(name);
    let display_name = ch.map(|c| c.name.as_str()).unwrap_or(name);
    let gender = ch.map(|c| c.effective_gender()).unwrap_or(Gender::None);
    let status = ch.map(|c| c.status).unwrap_or(Status::Offline);
    let status_text = ch.map(|c| c.status_text.as_str()).unwrap_or("");
    let is_char_friend = ch.map(|c| c.is_character_friend).unwrap_or(false);
    let is_friend = ch.map(|c| c.is_friend || c.is_character_friend).unwrap_or(false);
    let other_friends = sess.other_friend_characters(display_name);
    let is_bookmarked = ch.map(|c| c.is_bookmarked).unwrap_or(false);
    let is_chat_op = ch.map(|c| c.is_chat_op).unwrap_or(false);
    let memo_text = memos
        .get(&display_name.to_lowercase())
        .map(|(_, m)| m.trim())
        .filter(|m| !m.is_empty());

    let name_color = palette.character_name_color(
        gender,
        images.effective_name_color_override(display_name),
        general.colorblind_mode,
        general.show_horizon_name_colors,
    );
    let status_col = palette.status_color(status);
    let screen = ctx.screen_rect();
    let card_width = 360.0_f32.min((screen.width() - 24.0).max(240.0));
    let card_pos = screen.min + Vec2::new(12.0, 42.0);

    // Always render above the UI at top-left, completely ignoring mouse hover & clicks so
    // the underlying hovered name stays hovered and clickable even when covered by this card.
    let area_resp = egui::Area::new(egui::Id::new("top_left_character_hover_card"))
        .order(egui::Order::Tooltip)
        .fixed_pos(card_pos)
        .interactable(false)
        .sense(Sense::empty())
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.5_f32, palette.accent))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(12))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 2,
                    color: Color32::from_black_alpha(140),
                })
                .show(ui, |ui| {
                    ui.set_width(card_width);
                    ui.horizontal_top(|ui| {
                        // Left: 76x76 profile pic with corner status indicator
                        let av_sz = 76.0_f32;
                        let (av_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(av_sz), Sense::empty());
                        if let Some((tex, sz)) = images.get_or_load_avatar(ctx, display_name) {
                            let mut av_ui =
                                ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
                            add_avatar_image(&mut av_ui, &tex, sz, av_sz, 8.0, Sense::empty());
                        } else {
                            ui.painter().rect_filled(av_rect, 8.0, palette.sidebar_bg);
                        }
                        let dot_center = egui::pos2(av_rect.max.x - 4.0, av_rect.max.y - 4.0);
                        ui.painter().circle_filled(dot_center, 7.0, palette.panel_bg);
                        ui.painter().circle_filled(dot_center, 5.0, status_col);

                        ui.add_space(10.0);

                        // Right: Name, status, gender, badges, memo
                        ui.vertical(|ui| {
                            ui.set_width((card_width - av_sz - 14.0).max(120.0));
                            ui.label(
                                RichText::new(display_name)
                                    .family(bold_font_family())
                                    .size((general.font_size + 2.0).clamp(14.0, 20.0))
                                    .color(name_color),
                            );
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        status_glyph(status),
                                        status.display_name()
                                    ))
                                    .size((general.font_size * 0.90).max(11.5))
                                    .color(status_col),
                                );
                                ui.label(
                                    RichText::new(format!("• {}", gender.as_str()))
                                        .size((general.font_size * 0.90).max(11.5))
                                        .color(palette.text_muted),
                                );
                            });

                            if is_friend || !other_friends.is_empty() || is_bookmarked || is_chat_op
                            {
                                ui.add_space(3.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if is_char_friend {
                                        ui.label(
                                            RichText::new("★ Friend")
                                                .small()
                                                .color(palette.success),
                                        );
                                    } else if is_friend && other_friends.is_empty() {
                                        ui.label(
                                            RichText::new("★ Friend")
                                                .small()
                                                .color(palette.success),
                                        );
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
                                        ui.label(
                                            RichText::new(lbl)
                                                .small()
                                                .color(palette.success),
                                        );
                                    }
                                    if is_bookmarked {
                                        ui.label(
                                            RichText::new("🔖 Bookmark")
                                                .small()
                                                .color(palette.bookmark),
                                        );
                                    }
                                    if is_chat_op {
                                        ui.label(
                                            RichText::new("♦ Chat Op")
                                                .small()
                                                .color(palette.warning),
                                        );
                                    }
                                });
                            }

                            if let Some(memo) = memo_text {
                                ui.add_space(3.0);
                                ui.label(
                                    RichText::new(format!("Memo: {memo}"))
                                        .small()
                                        .italics()
                                        .color(palette.text_muted),
                                );
                            }
                        });
                    });

                    // Status message (full BBCode + optional media thumbnail preview)
                    if !status_text.is_empty() {
                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);
                        let parser = BBCodeParser::chat()
                            .with_disallowed(general.disallowed_tags.clone());
                        let nodes = parser.parse(status_text);
                        let scope = format!("hovercard:{display_name}");
                        let mut rctx = BBCodeRenderCtx {
                            palette,
                            colorblind: general.colorblind_mode,
                            show_gender_markers: general.show_gender_markers,
                            animated_eicons: general.animated_eicons,
                            base_font_size: (general.font_size * 0.90).max(11.5),
                            characters: &sess.characters,
                            images,
                            revealed_spoilers,
                            scope_id: &scope,
                            hover_preview_links: false,
                            inlines: None,
                            underline_users: false,
                            pinned_eicons: &general.pinned_eicons,
                        };
                        let _ = render_bbcode(ui, &nodes, &mut rctx);

                        let urls = extract_urls(&nodes);
                        if let Some(first_url) = urls.first() {
                            if crate::media::looks_like_media_url(first_url) {
                                ui.add_space(4.0);
                                render_hover_media_preview(ui, first_url, palette, images);
                            }
                        }
                    }

                    ui.add_space(5.0);
                    ui.label(
                        RichText::new(hint.footer_text())
                            .size(10.5)
                            .color(palette.text_muted),
                    );
                });
        });

    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(HOVER_CARD_OVERLAY_KEY),
            HoverCardOverlayState {
                rect: area_resp.response.rect,
                source_order,
            },
        );
    });
}
