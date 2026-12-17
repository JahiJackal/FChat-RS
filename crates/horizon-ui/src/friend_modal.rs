//! Horizon-style Multi-Character Friend Management Modal.
//! Shows all of your characters who are friends with the target (with avatars),
//! pending outgoing requests (cancellable), incoming requests (accept/ignore),
//! and a character dropdown to send friend requests from additional characters.

use crate::fonts::bold_font_family;
use crate::media::{add_avatar_image, ImageCache};
use crate::modals::ModalAction;
use crate::theme::ThemePalette;
use chrono::{DateTime, Local};
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_protocol::CharacterFriendsData;

#[derive(Default)]
pub struct FriendModalState {
    pub open: bool,
    pub target_name: String,
    pub target_id: u64,
    pub loading: bool,
    pub busy: bool,
    pub data: CharacterFriendsData,
    /// Full list of the user's account characters `(name, id)`, sorted alphabetically.
    pub our_characters: Vec<(String, u64)>,
    /// Selected `(name, id)` in the "Send Friend Request" dropdown.
    pub selected_source: Option<(String, u64)>,
    /// Inline status/error feedback `(message, is_error)`.
    pub status_msg: Option<(String, bool)>,
}

impl FriendModalState {
    pub fn open_for(&mut self, target_name: String, target_id: u64) {
        let same_target = self.target_id == target_id && !self.our_characters.is_empty();
        self.open = true;
        self.target_name = target_name;
        self.target_id = target_id;
        self.loading = !same_target;
        self.busy = false;
        self.status_msg = None;
        if !same_target {
            self.data = CharacterFriendsData::default();
            self.selected_source = None;
        }
    }

    pub fn close(&mut self) {
        self.open = false;
        self.status_msg = None;
    }

    /// Ensure `selected_source` points to a valid character not already friends/pending/incoming.
    pub fn ensure_valid_selection(&mut self, own_character: &str) {
        let available = self.available_characters();
        if let Some((_, sid)) = &self.selected_source {
            if available.iter().any(|(_, id)| id == sid) {
                return;
            }
        }
        // Prefer the currently logged-in character if eligible, otherwise the first available
        self.selected_source = available
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(own_character))
            .or_else(|| available.first())
            .cloned();
    }

    pub fn available_characters(&self) -> Vec<(String, u64)> {
        self.our_characters
            .iter()
            .filter(|(name, id)| {
                let in_existing = self
                    .data
                    .existing
                    .iter()
                    .any(|f| f.source.id == *id || f.source.name.eq_ignore_ascii_case(name));
                let in_pending = self
                    .data
                    .pending
                    .iter()
                    .any(|r| r.source.id == *id || r.source.name.eq_ignore_ascii_case(name));
                let in_incoming = self
                    .data
                    .incoming
                    .iter()
                    .any(|r| r.target.id == *id || r.target.name.eq_ignore_ascii_case(name));
                !in_existing && !in_pending && !in_incoming
            })
            .cloned()
            .collect()
    }
}

fn format_unix_date(ts: Option<i64>) -> Option<String> {
    let secs = ts?;
    if secs <= 0 {
        return None;
    }
    let dt = DateTime::from_timestamp(secs, 0)?.with_timezone(&Local);
    Some(dt.format("%Y-%m-%d").to_string())
}

/// Render the centered Friend Management overlay modal (sits cleanly above the Profile Viewer).
pub fn render_friend_modal(
    ctx: &egui::Context,
    state: &mut FriendModalState,
    own_character: &str,
    palette: &ThemePalette,
    images: &mut ImageCache,
    actions: &mut Vec<ModalAction>,
) {
    if !state.open {
        return;
    }

    state.ensure_valid_selection(own_character);

    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.62).clamp(480.0, 620.0);
    let modal_h = (screen.height() * 0.72).clamp(380.0, 560.0);

    // Darkened click-outside backdrop on Order::Middle (moved to top of Middle, above ProfileViewer,
    // while still strictly below egui::ComboBox's Order::Foreground popup!)
    let mut close_requested = false;
    let backdrop_id = egui::Id::new("friend_modal_backdrop");
    let dialog_id = egui::Id::new("friend_modal_dialog");
    ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, backdrop_id));
    ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, dialog_id));

    egui::Area::new(backdrop_id)
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, 0.0, Color32::from_black_alpha(150));
            if resp.clicked() {
                close_requested = true;
            }
        });

    let center_pos = egui::pos2(
        screen.center().x - modal_w * 0.5,
        screen.center().y - modal_h * 0.5,
    );

    egui::Area::new(dialog_id)
        .order(egui::Order::Middle)
        .fixed_pos(center_pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(palette.body_bg)
                .stroke(Stroke::new(1.5_f32, palette.border))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::same(14))
                .shadow(egui::epaint::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 2,
                    color: Color32::from_black_alpha(150),
                })
                .show(ui, |ui| {
                    ui.set_width(modal_w - 28.0);
                    ui.set_min_height(modal_h - 28.0);
                    ui.set_max_height(modal_h - 28.0);

                    // Header
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("Friends with {}", state.target_name))
                                .family(bold_font_family())
                                .size(16.0)
                                .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×").size(16.0).color(palette.text_muted),
                                    )
                                    .fill(Color32::TRANSPARENT),
                                )
                                .clicked()
                            {
                                close_requested = true;
                            }
                            if ui
                                .small_button("↻")
                                .on_hover_text("Refresh friendships")
                                .clicked()
                                && !state.loading
                            {
                                state.loading = true;
                                state.status_msg = None;
                                actions.push(ModalAction::FetchCharacterFriends {
                                    target_name: state.target_name.clone(),
                                    target_id: state.target_id,
                                });
                            }
                        });
                    });
                    ui.separator();
                    ui.add_space(4.0);

                    // Inline status / error message
                    if let Some((msg, is_err)) = &state.status_msg {
                        let col = if *is_err {
                            palette.danger
                        } else {
                            palette.success
                        };
                        egui::Frame::new()
                            .fill(Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), 28))
                            .stroke(Stroke::new(1.0_f32, col))
                            .corner_radius(6.0)
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(msg).small().color(col));
                            });
                        ui.add_space(6.0);
                    }

                    if state.loading {
                        ui.add_space(20.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(format!(
                                    "Loading friendships for {}...",
                                    state.target_name
                                ))
                                .color(palette.text_muted),
                            );
                        });
                        return;
                    }

                    // Scrollable body for Existing Friends, Pending Outgoing, Incoming Requests
                    let bottom_bar_h = 92.0_f32;
                    let scroll_h = (ui.available_height() - bottom_bar_h).max(120.0);
                    let scroll_reserve = ui.spacing().scroll.bar_width
                        + ui.spacing().scroll.bar_inner_margin
                        + ui.spacing().scroll.bar_outer_margin
                        + 6.0;
                    let list_w = (ui.available_width() - scroll_reserve).max(240.0);

                    let existing_snap = state.data.existing.clone();
                    let pending_snap = state.data.pending.clone();
                    let incoming_snap = state.data.incoming.clone();
                    let target_name = state.target_name.clone();
                    let target_id = state.target_id;

                    ScrollArea::vertical()
                        .id_salt("friend_modal_lists_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.set_width(list_w);
                            ui.spacing_mut().item_spacing.y = 6.0;

                            // 1. Existing Friends
                            if !existing_snap.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "EXISTING FRIENDS ({})",
                                        existing_snap.len()
                                    ))
                                    .size(11.0)
                                    .strong()
                                    .color(palette.success),
                                );
                                for friend in &existing_snap {
                                    let sub = format_unix_date(friend.created_at)
                                        .map(|d| format!("Friends since {d}"))
                                        .unwrap_or_else(|| "Friend".to_string());
                                    render_char_action_card(
                                        ui,
                                        &friend.source.name,
                                        &sub,
                                        palette,
                                        images,
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !state.busy,
                                                    egui::Button::new(
                                                        RichText::new("Remove")
                                                            .small()
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.danger),
                                                )
                                                .clicked()
                                            {
                                                state.busy = true;
                                                state.status_msg = Some((
                                                    format!(
                                                        "Removing {} from {}'s friends...",
                                                        target_name, friend.source.name
                                                    ),
                                                    false,
                                                ));
                                                actions.push(ModalAction::RemoveFriendById {
                                                    source_name: friend.source.name.clone(),
                                                    source_id: friend.source.id,
                                                    target_name: target_name.clone(),
                                                    target_id,
                                                });
                                            }
                                        },
                                    );
                                }
                                ui.add_space(4.0);
                            }

                            // 2. Pending Outgoing Friend Requests (cancellable)
                            if !pending_snap.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "PENDING REQUESTS SENT ({})",
                                        pending_snap.len()
                                    ))
                                    .size(11.0)
                                    .strong()
                                    .color(palette.warning),
                                );
                                for req in &pending_snap {
                                    let sub = format_unix_date(req.created_at)
                                        .map(|d| format!("Sent {d}"))
                                        .unwrap_or_else(|| "Pending request".to_string());
                                    render_char_action_card(
                                        ui,
                                        &req.source.name,
                                        &sub,
                                        palette,
                                        images,
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !state.busy,
                                                    egui::Button::new(
                                                        RichText::new("Cancel")
                                                            .small()
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.danger),
                                                )
                                                .clicked()
                                            {
                                                state.busy = true;
                                                state.status_msg = Some((
                                                    format!(
                                                        "Cancelling request from {}...",
                                                        req.source.name
                                                    ),
                                                    false,
                                                ));
                                                actions.push(ModalAction::CancelFriendRequest {
                                                    request_id: req.id,
                                                    target_name: target_name.clone(),
                                                    target_id,
                                                });
                                            }
                                        },
                                    );
                                }
                                ui.add_space(4.0);
                            }

                            // 3. Incoming Friend Requests (accept / ignore)
                            if !incoming_snap.is_empty() {
                                ui.label(
                                    RichText::new(format!(
                                        "INCOMING REQUESTS ({})",
                                        incoming_snap.len()
                                    ))
                                    .size(11.0)
                                    .strong()
                                    .color(palette.accent_hover),
                                );
                                for req in &incoming_snap {
                                    let sub = format_unix_date(req.created_at)
                                        .map(|d| format!("Requested {d}"))
                                        .unwrap_or_else(|| "Incoming request".to_string());
                                    render_char_action_card(
                                        ui,
                                        &req.target.name,
                                        &sub,
                                        palette,
                                        images,
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    !state.busy,
                                                    egui::Button::new(
                                                        RichText::new("Ignore")
                                                            .small()
                                                            .color(palette.danger),
                                                    )
                                                    .fill(palette.panel_bg)
                                                    .stroke(Stroke::new(1.0_f32, palette.danger)),
                                                )
                                                .clicked()
                                            {
                                                state.busy = true;
                                                state.status_msg = Some((
                                                    "Ignoring friend request...".into(),
                                                    false,
                                                ));
                                                actions.push(ModalAction::DenyFriendRequest {
                                                    request_id: req.id,
                                                    target_name: target_name.clone(),
                                                    target_id,
                                                });
                                            }
                                            if ui
                                                .add_enabled(
                                                    !state.busy,
                                                    egui::Button::new(
                                                        RichText::new("Accept")
                                                            .small()
                                                            .color(Color32::WHITE),
                                                    )
                                                    .fill(palette.success),
                                                )
                                                .clicked()
                                            {
                                                state.busy = true;
                                                state.status_msg = Some((
                                                    format!(
                                                        "Accepting friend request for {}...",
                                                        req.target.name
                                                    ),
                                                    false,
                                                ));
                                                actions.push(ModalAction::AcceptFriendRequest {
                                                    request_id: req.id,
                                                    target_name: target_name.clone(),
                                                    target_id,
                                                });
                                            }
                                        },
                                    );
                                }
                                ui.add_space(4.0);
                            }

                            if existing_snap.is_empty()
                                && pending_snap.is_empty()
                                && incoming_snap.is_empty()
                            {
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format!(
                                        "None of your characters are friends with {} yet.",
                                        state.target_name
                                    ))
                                    .italics()
                                    .color(palette.text_muted),
                                );
                            }
                        });

                    // 4. Bottom "Send Friend Request" bar with Character Dropdown
                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    let available = state.available_characters();
                    ui.label(
                        RichText::new("Add Friend on Character")
                            .small()
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.add_space(4.0);

                    if available.is_empty() {
                        ui.label(
                            RichText::new(
                                "All of your characters are already friends or have a pending request with this user.",
                            )
                            .small()
                            .italics()
                            .color(palette.text_muted),
                        );
                    } else {
                        ui.horizontal(|ui| {
                            let selected_label = state
                                .selected_source
                                .as_ref()
                                .map(|(n, _)| n.as_str())
                                .unwrap_or("Select character...");
                            egui::ComboBox::from_id_salt("friend_modal_char_select")
                                .width((ui.available_width() - 155.0).max(180.0))
                                .selected_text(selected_label)
                                .show_ui(ui, |ui| {
                                    for (cname, cid) in &available {
                                        let is_sel = state
                                            .selected_source
                                            .as_ref()
                                            .is_some_and(|(_, id)| id == cid);
                                        if ui.selectable_label(is_sel, cname).clicked() {
                                            state.selected_source = Some((cname.clone(), *cid));
                                        }
                                    }
                                });

                            let can_send = !state.busy && state.selected_source.is_some();
                            if ui
                                .add_enabled(
                                    can_send,
                                    egui::Button::new(
                                        RichText::new("+ Send Request")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent)
                                    .min_size(Vec2::new(132.0, 28.0)),
                                )
                                .clicked()
                            {
                                if let Some((sname, sid)) = state.selected_source.clone() {
                                    state.busy = true;
                                    state.status_msg = Some((
                                        format!("Sending friend request from {sname}..."),
                                        false,
                                    ));
                                    actions.push(ModalAction::SendFriendRequestById {
                                        source_name: sname,
                                        source_id: sid,
                                        target_name: state.target_name.clone(),
                                        target_id: state.target_id,
                                    });
                                }
                            }
                        });
                    }
                });
        });

    if close_requested {
        state.close();
    }
}

fn render_char_action_card(
    ui: &mut egui::Ui,
    char_name: &str,
    subtitle: &str,
    palette: &ThemePalette,
    images: &mut ImageCache,
    add_buttons: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(palette.panel_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(7.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let av_sz = 36.0_f32;
                let (av_rect, _) = ui.allocate_exact_size(Vec2::splat(av_sz), Sense::hover());
                if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), char_name) {
                    let mut av_ui = ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
                    add_avatar_image(&mut av_ui, &tex, sz, av_sz, 5.0, Sense::hover());
                } else {
                    ui.painter().rect_filled(av_rect, 5.0, palette.body_bg);
                }

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(
                        RichText::new(char_name)
                            .family(bold_font_family())
                            .color(palette.text_primary),
                    );
                    ui.label(RichText::new(subtitle).small().color(palette.text_muted));
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    add_buttons(ui);
                });
            });
        });
}
