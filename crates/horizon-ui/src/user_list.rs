//! Right-sidebar user lists (Online Friends & Bookmarks, All Friends & Bookmarks,
//! featured character-friend cards, and compact gender-colored member rows).

use crate::hover_card::check_character_hover;
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::ModalAction;
use crate::theme::{gender_marker, ThemePalette};
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_core::ChatSession;
use fchat_protocol::{ChannelRank, Character, Status};
use fchat_storage::GeneralSettings;

/// Render the right-sidebar "Friends" tab (currently online Character Friends, Other Friends, and Bookmarks).
pub fn render_online_friends_tab(
    ui: &mut egui::Ui,
    sess: &ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    actions: &mut Vec<ModalAction>,
) {
    ScrollArea::vertical()
        .id_salt("right_friends_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let chars = sess.characters_read();
            let mut online_char_friends: Vec<&Character> = chars
                .values()
                .filter(|c| {
                    !general.is_vanished(&c.name)
                        && sess.is_character_friend(&c.name)
                        && c.status != Status::Offline
                })
                .collect();
            online_char_friends.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

            let mut online_friends: Vec<&Character> = chars
                .values()
                .filter(|c| {
                    !general.is_vanished(&c.name)
                        && c.is_friend
                        && !sess.is_character_friend(&c.name)
                        && c.status != Status::Offline
                })
                .collect();
            online_friends.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

            let mut online_bookmarks: Vec<&Character> = chars
                .values()
                .filter(|c| {
                    !general.is_vanished(&c.name)
                        && c.is_bookmarked
                        && !c.is_friend
                        && !sess.is_character_friend(&c.name)
                        && c.status != Status::Offline
                })
                .collect();
            online_bookmarks.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));

            render_categorized_sections(
                ui,
                &online_char_friends,
                &online_friends,
                &online_bookmarks,
                general,
                palette,
                images,
                actions,
            );
        });
}

/// Render the right-sidebar "All Friends" tab (both online & offline),
/// cleanly separated into Character Friends, Other Friends, and Bookmarks.
pub fn render_all_friends_tab(
    ui: &mut egui::Ui,
    sess: &ChatSession,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    actions: &mut Vec<ModalAction>,
) {
    ScrollArea::vertical()
        .id_salt("right_all_friends_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let online_then_alpha = |a: &&Character, b: &&Character| {
                let ao = a.status != Status::Offline;
                let bo = b.status != Status::Offline;
                bo.cmp(&ao)
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            };

            let chars = sess.characters_read();
            let mut char_friends: Vec<&Character> = chars
                .values()
                .filter(|c| !general.is_vanished(&c.name) && sess.is_character_friend(&c.name))
                .collect();
            char_friends.sort_by(online_then_alpha);

            let mut other_friends: Vec<&Character> = chars
                .values()
                .filter(|c| {
                    !general.is_vanished(&c.name)
                        && c.is_friend
                        && !sess.is_character_friend(&c.name)
                })
                .collect();
            other_friends.sort_by(online_then_alpha);

            let mut bookmarks: Vec<&Character> = chars
                .values()
                .filter(|c| {
                    !general.is_vanished(&c.name)
                        && c.is_bookmarked
                        && !c.is_friend
                        && !sess.is_character_friend(&c.name)
                })
                .collect();
            bookmarks.sort_by(online_then_alpha);

            render_categorized_sections(
                ui,
                &char_friends,
                &other_friends,
                &bookmarks,
                general,
                palette,
                images,
                actions,
            );
        });
}

#[allow(clippy::too_many_arguments)]
fn render_categorized_sections(
    ui: &mut egui::Ui,
    char_friends: &[&Character],
    other_friends: &[&Character],
    bookmarks: &[&Character],
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    actions: &mut Vec<ModalAction>,
) {
    let mut left_clicked_user: Option<String> = None;
    let mut right_clicked_user: Option<String> = None;

    if !char_friends.is_empty() {
        ui.label(
            RichText::new(format!("CHARACTER FRIENDS ({})", char_friends.len()))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(3.0);
        for &c in char_friends {
            let resp = if c.status != Status::Offline {
                let r = render_featured_friend_card(ui, c, None, general, palette, images);
                ui.add_space(3.0);
                r
            } else {
                render_user_list_row(ui, c, None, false, general, palette, images)
            };
            if resp.clicked() {
                left_clicked_user = Some(c.name.clone());
            } else if resp.secondary_clicked() {
                right_clicked_user = Some(c.name.clone());
            }
        }
        ui.add_space(6.0);
    }

    if !other_friends.is_empty() {
        ui.label(
            RichText::new(format!("OTHER FRIENDS ({})", other_friends.len()))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(2.0);
        for &c in other_friends {
            let resp = render_user_list_row(ui, c, None, false, general, palette, images);
            if resp.clicked() {
                left_clicked_user = Some(c.name.clone());
            } else if resp.secondary_clicked() {
                right_clicked_user = Some(c.name.clone());
            }
        }
        ui.add_space(6.0);
    }

    if !bookmarks.is_empty() {
        ui.label(
            RichText::new(format!("BOOKMARKS ({})", bookmarks.len()))
                .small()
                .strong()
                .color(palette.text_muted),
        );
        ui.add_space(2.0);
        for &c in bookmarks {
            let resp = render_user_list_row(ui, c, None, false, general, palette, images);
            if resp.clicked() {
                left_clicked_user = Some(c.name.clone());
            } else if resp.secondary_clicked() {
                right_clicked_user = Some(c.name.clone());
            }
        }
    }

    if let Some(u) = left_clicked_user {
        actions.push(ModalAction::OpenProfile(u));
    } else if let Some(u) = right_clicked_user {
        actions.push(ModalAction::OpenUserMenu(u));
    }
}

/// Featured slightly larger card for a Character Friend on top of the right sidebar,
/// showing their avatar (including Horizon Portraits/videos) on the left, gender-colored name,
/// and status / custom status line below.
pub fn render_featured_friend_card(
    ui: &mut egui::Ui,
    ch: &Character,
    rank: Option<(ChannelRank, bool)>,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> egui::Response {
    let name_color = if ch.is_ignored {
        palette.text_muted
    } else {
        palette.character_name_color(
            ch.effective_gender(),
            images.effective_name_color_override(&ch.name),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    };

    let rank_icon = if ch.is_chat_op {
        "♦ "
    } else {
        match rank {
            Some((ChannelRank::Owner, _)) => "🔑 ",
            Some((ChannelRank::Op, true)) => "🛡 ",
            Some((ChannelRank::Op, false)) => "★ ",
            _ => "",
        }
    };

    let g_mark = if general.show_gender_markers {
        format!("{} ", gender_marker(ch.effective_gender()))
    } else {
        String::new()
    };

    let card_id = ui.make_persistent_id(("feat_friend_card", &ch.name));
    let was_hov = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(card_id).unwrap_or(false));
    let fill = if was_hov {
        Color32::from_rgba_unmultiplied(
            palette.panel_bg.r().saturating_add(14),
            palette.panel_bg.g().saturating_add(14),
            palette.panel_bg.b().saturating_add(18),
            255,
        )
    } else {
        palette.panel_bg
    };
    let border_col = if was_hov {
        palette.accent_hover
    } else {
        palette.border
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border_col))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;

                // Profile pic on the left with a crisp status dot badge in the corner
                if general.show_avatars {
                    let av_sz = 36.0_f32;
                    let av_rect = if let Some((tex, sz)) =
                        images.get_or_load_avatar(ui.ctx(), &ch.name)
                    {
                        add_avatar_image(ui, &tex, sz, av_sz, 5.0, Sense::hover()).rect
                    } else {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(av_sz), Sense::hover());
                        ui.painter().rect_filled(r, 5.0, palette.body_bg);
                        r
                    };
                    let dot_center = egui::pos2(av_rect.max.x - 3.0, av_rect.max.y - 3.0);
                    ui.painter().circle_filled(dot_center, 5.0, fill);
                    ui.painter()
                        .circle_filled(dot_center, 3.6, palette.status_color(ch.status));
                }

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let leading = format!("{rank_icon}{g_mark}");
                    ui.add(
                        egui::Label::new(crate::theme::character_name_layout_job(
                            &leading,
                            &ch.name,
                            "",
                            false,
                            general.character_prefix(&ch.name),
                            name_color,
                            (general.font_size * 0.96).max(12.0),
                            false,
                            false,
                        ))
                        .truncate()
                        .selectable(false),
                    );
                    let status_sub = if !ch.status_text.is_empty() {
                        let plain = fchat_bbcode::strip_bbcode_for_notification(&ch.status_text);
                        let trimmed = plain.trim();
                        if trimmed.is_empty() {
                            ch.status.display_name().to_string()
                        } else {
                            trimmed.to_string()
                        }
                    } else {
                        ch.status.display_name().to_string()
                    };
                    let sub_col = if ch.status_text.is_empty() {
                        palette.status_color(ch.status)
                    } else {
                        palette.text_muted
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(status_sub)
                                .size((general.font_size * 0.80).max(10.5))
                                .color(sub_col),
                        )
                        .truncate()
                        .selectable(false),
                    );
                });
            });
        });

    let resp = frame_resp.response.interact(Sense::click());
    ui.ctx()
        .data_mut(|d| d.insert_temp(card_id, resp.hovered()));

    check_character_hover(ui, &resp, &ch.name);
    resp
}

/// Sleek compact full-width hoverable row for channel members, friends, and bookmarks,
/// always colored according to the character's gender.
pub fn render_user_list_row(
    ui: &mut egui::Ui,
    ch: &Character,
    rank: Option<(ChannelRank, bool)>,
    show_friend_dot: bool,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
) -> egui::Response {
    let name_color = if ch.is_ignored {
        palette.text_muted
    } else {
        palette.character_name_color(
            ch.effective_gender(),
            images.effective_name_color_override(&ch.name),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    };

    let rank_icon = if ch.is_chat_op {
        "♦ "
    } else {
        match rank {
            Some((ChannelRank::Owner, _)) => "🔑 ",
            Some((ChannelRank::Op, true)) => "🛡 ",
            Some((ChannelRank::Op, false)) => "★ ",
            _ => "",
        }
    };

    let g_mark = if general.show_gender_markers {
        format!("{} ", gender_marker(ch.effective_gender()))
    } else {
        String::new()
    };

    let row_id = ui.make_persistent_id(("user_row", &ch.name));
    let was_hov = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(row_id).unwrap_or(false));
    let fill = if was_hov {
        palette.panel_bg
    } else {
        Color32::TRANSPARENT
    };

    let frame_resp = egui::Frame::new()
        .fill(fill)
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 3.6, palette.status_color(ch.status));

                let is_friend_or_bm = show_friend_dot && (ch.is_friend || ch.is_bookmarked);
                let name_max_w =
                    (ui.available_width() - if is_friend_or_bm { 14.0 } else { 2.0 }).max(40.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(name_max_w, 18.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let leading = format!("{rank_icon}{g_mark}");
                        ui.add(
                            egui::Label::new(crate::theme::character_name_layout_job(
                                &leading,
                                &ch.name,
                                "",
                                false,
                                general.character_prefix(&ch.name),
                                name_color,
                                (general.font_size * 0.94).max(11.5),
                                false,
                                false,
                            ))
                            .truncate()
                            .selectable(false),
                        );
                    },
                );

                if is_friend_or_bm {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (bm_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(bm_rect.center(), 2.8, palette.bookmark);
                    });
                }
            });
        });

    let resp = frame_resp.response.interact(Sense::click());
    ui.ctx()
        .data_mut(|d| d.insert_temp(row_id, resp.hovered()));

    check_character_hover(ui, &resp, &ch.name);
    resp
}
