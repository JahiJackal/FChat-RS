//! Sidebar conversation list cards (Private Messages & Channels) with drag-and-drop reordering.

use crate::hover_card::{check_character_hover_rect_with_hint, HoverActionHint};
use crate::icons::{paint_icon, IconKind};
use crate::media::{add_avatar_image, ImageCache};
use crate::theme::ThemePalette;
use egui::{Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use fchat_core::UnreadState;
use fchat_protocol::{Gender, Status, TypingStatus};
use fchat_storage::{ChannelGroup, GeneralSettings};

const DRAG_STATE_ID: &str = "fchat_rs_sidebar_drag_state";
const DRAG_ACTIVATE_DIST: f32 = 5.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarDragKind {
    /// `None` = ungrouped PMs, `Some(group_id)` = PMs inside that folder.
    Private(Option<String>),
    /// Reordering PM folders themselves.
    PrivateFolder,
    /// `None` = ungrouped channels, `Some(group_id)` = channels inside that folder.
    Channel(Option<String>),
    /// Reordering channel folders themselves.
    ChannelFolder,
}

#[derive(Debug, Clone)]
struct SidebarDragState {
    kind: SidebarDragKind,
    source_key: String,
    label: String,
    origin: Pos2,
    active: bool,
}

#[derive(Debug, Clone)]
pub enum SidebarReorderOp {
    Reorder {
        kind: SidebarDragKind,
        from_key: String,
        to_key: String,
        insert_after: bool,
        target_group: Option<String>,
    },
    MoveIntoFolder {
        is_pm: bool,
        from_key: String,
        folder_id: String,
    },
}

#[derive(Debug, Clone)]
enum HoveredDrop {
    Reorder {
        to_key: String,
        insert_after: bool,
        target_group: Option<String>,
    },
    IntoFolder {
        folder_id: String,
    },
}

/// Frame-scoped drag-and-drop tracker for the left sidebar's PM and Channel lists.
pub struct SidebarDragTracker {
    state: Option<SidebarDragState>,
    hovered_drop: Option<HoveredDrop>,
    pointer_pos: Option<Pos2>,
    primary_down: bool,
    escape_pressed: bool,
}

impl SidebarDragTracker {
    pub fn begin(ctx: &egui::Context) -> Self {
        let mut state: Option<SidebarDragState> =
            ctx.data(|d| d.get_temp::<SidebarDragState>(egui::Id::new(DRAG_STATE_ID)));
        let (pointer_pos, primary_down, escape_pressed) = ctx.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if escape_pressed {
            state = None;
        }
        if let (Some(st), Some(pos)) = (state.as_mut(), pointer_pos) {
            if !st.active && pos.distance(st.origin) >= DRAG_ACTIVATE_DIST {
                st.active = true;
            }
        }
        Self {
            state,
            hovered_drop: None,
            pointer_pos,
            primary_down,
            escape_pressed,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.active)
    }

    pub fn is_dragging_source(&self, kind: &SidebarDragKind, key: &str) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.active && &s.kind == kind && s.source_key == key)
    }

    /// Observe a row's pointer interaction & rect. Returns `Some(insert_after)` if this row is the
    /// active drop target right now (so the caller can paint the insertion indicator).
    pub fn track_row(
        &mut self,
        kind: SidebarDragKind,
        key: &str,
        label: &str,
        row_rect: Rect,
        row_resp: &egui::Response,
        sub_button_down: bool,
    ) -> Option<bool> {
        // Start tracking a potential drag when the user presses & begins dragging the row body
        if self.state.is_none()
            && !sub_button_down
            && row_resp.drag_started_by(egui::PointerButton::Primary)
        {
            if let Some(pos) = self.pointer_pos {
                self.state = Some(SidebarDragState {
                    kind: kind.clone(),
                    source_key: key.to_string(),
                    label: label.to_string(),
                    origin: pos,
                    active: false,
                });
            }
        }

        let Some(st) = &self.state else {
            return None;
        };
        if !st.active || st.source_key == key {
            return None;
        }
        let compatible = matches!(
            (&st.kind, &kind),
            (SidebarDragKind::Private(_), SidebarDragKind::Private(_))
                | (SidebarDragKind::PrivateFolder, SidebarDragKind::PrivateFolder)
                | (SidebarDragKind::Channel(_), SidebarDragKind::Channel(_))
                | (SidebarDragKind::ChannelFolder, SidebarDragKind::ChannelFolder)
        );
        if !compatible {
            return None;
        }
        let target_group = match &kind {
            SidebarDragKind::Private(g) | SidebarDragKind::Channel(g) => g.clone(),
            SidebarDragKind::PrivateFolder | SidebarDragKind::ChannelFolder => None,
        };
        let pos = self.pointer_pos?;
        // Slightly expanded vertical hit zone (covers the 3px gap between cards cleanly)
        let hit_rect = row_rect.expand2(Vec2::new(2.0, 2.5));
        if hit_rect.contains(pos) {
            let insert_after = pos.y >= row_rect.center().y;
            self.hovered_drop = Some(HoveredDrop::Reorder {
                to_key: key.to_string(),
                insert_after,
                target_group,
            });
            return Some(insert_after);
        }
        None
    }

    /// Check if an actively dragged conversation (PM or Channel) is hovering over a compatible
    /// folder header. Returns `true` when the folder header should highlight as a drop target.
    pub fn track_folder_drop(&mut self, is_pm: bool, folder_id: &str, row_rect: Rect) -> bool {
        let Some(st) = &self.state else {
            return false;
        };
        if !st.active {
            return false;
        }
        let already_in_folder = match (&st.kind, is_pm) {
            (SidebarDragKind::Private(src_grp), true) => src_grp.as_deref() == Some(folder_id),
            (SidebarDragKind::Channel(src_grp), false) => src_grp.as_deref() == Some(folder_id),
            _ => return false,
        };
        if already_in_folder {
            return false;
        }
        let Some(pos) = self.pointer_pos else {
            return false;
        };
        let hit_rect = row_rect.expand2(Vec2::new(2.0, 2.0));
        if hit_rect.contains(pos) {
            self.hovered_drop = Some(HoveredDrop::IntoFolder {
                folder_id: folder_id.to_string(),
            });
            return true;
        }
        false
    }

    /// Finish the frame: paint the floating drag ghost pill, persist or clear drag state, and
    /// return a `SidebarReorderOp` if the user just released on a valid drop target.
    pub fn finish(self, ctx: &egui::Context, palette: &ThemePalette) -> Option<SidebarReorderOp> {
        let mut op = None;
        if let Some(st) = self.state {
            if self.escape_pressed {
                ctx.data_mut(|d| d.remove::<SidebarDragState>(egui::Id::new(DRAG_STATE_ID)));
                return None;
            }
            if !self.primary_down {
                if st.active {
                    match self.hovered_drop {
                        Some(HoveredDrop::Reorder {
                            to_key,
                            insert_after,
                            target_group,
                        }) if to_key != st.source_key => {
                            op = Some(SidebarReorderOp::Reorder {
                                kind: st.kind,
                                from_key: st.source_key,
                                to_key,
                                insert_after,
                                target_group,
                            });
                        }
                        Some(HoveredDrop::IntoFolder { folder_id }) => {
                            let is_pm = matches!(st.kind, SidebarDragKind::Private(_));
                            op = Some(SidebarReorderOp::MoveIntoFolder {
                                is_pm,
                                from_key: st.source_key,
                                folder_id,
                            });
                        }
                        _ => {}
                    }
                }
                ctx.data_mut(|d| d.remove::<SidebarDragState>(egui::Id::new(DRAG_STATE_ID)));
            } else {
                if st.active {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(pos) = self.pointer_pos {
                        egui::Area::new(egui::Id::new("fchat_rs_sidebar_drag_ghost"))
                            .order(egui::Order::Tooltip)
                            .interactable(false)
                            .fixed_pos(pos + Vec2::new(14.0, 10.0))
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(Color32::from_rgba_unmultiplied(
                                        palette.panel_bg.r(),
                                        palette.panel_bg.g(),
                                        palette.panel_bg.b(),
                                        235,
                                    ))
                                    .stroke(Stroke::new(1.2_f32, palette.accent))
                                    .corner_radius(6.0)
                                    .inner_margin(egui::Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("↕ {}", st.label))
                                                .small()
                                                .strong()
                                                .color(palette.text_primary),
                                        );
                                    });
                            });
                    }
                }
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(DRAG_STATE_ID), st));
            }
        }
        op
    }
}

pub(crate) fn paint_drop_indicator(painter: &egui::Painter, row_rect: Rect, insert_after: bool, col: Color32) {
    let y = if insert_after {
        row_rect.max.y + 1.5
    } else {
        row_rect.min.y - 1.5
    };
    let left = egui::pos2(row_rect.min.x + 2.0, y);
    let right = egui::pos2(row_rect.max.x - 2.0, y);
    painter.line_segment([left, right], Stroke::new(2.5_f32, col));
    painter.circle_filled(left, 3.2, col);
    painter.circle_filled(right, 3.2, col);
}

pub enum ChannelRowEvent {
    None,
    Select,
    Close,
    TogglePin,
    MoveToGroup(String),
    RemoveFromGroup,
}

#[allow(clippy::too_many_arguments)]
pub fn render_channel_row(
    ui: &mut egui::Ui,
    conv_key: &str,
    name: &str,
    selected: bool,
    is_pinned: bool,
    unread: UnreadState,
    unread_count: usize,
    ads_active: bool,
    palette: &ThemePalette,
    groups: &[ChannelGroup],
    group_id: Option<String>,
    drag: &mut SidebarDragTracker,
) -> ChannelRowEvent {
    let mut event = ChannelRowEvent::None;
    let font_size = ui.style().text_styles[&egui::TextStyle::Body].size * 0.94;
    let row_h = (font_size * 1.65 + 10.0).max(30.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click_and_drag());

    // Sub-rects: [26px Pin] [Flexible Name] [26px Close]
    let btn_w = 26.0_f32;
    let pin_rect = Rect::from_min_size(row_rect.min, Vec2::new(btn_w, row_h));
    let close_rect = Rect::from_min_size(
        egui::pos2(row_rect.max.x - btn_w, row_rect.min.y),
        Vec2::new(btn_w, row_h),
    );

    let pin_resp = ui
        .interact(pin_rect, row_resp.id.with("pin"), Sense::click())
        .on_hover_text(if is_pinned {
            "Unpin channel"
        } else {
            "Pin channel (auto-join)"
        });
    let close_resp = ui
        .interact(close_rect, row_resp.id.with("close"), Sense::click())
        .on_hover_text("Leave channel");

    let drag_kind = SidebarDragKind::Channel(group_id.clone());
    let sub_down = pin_resp.is_pointer_button_down_on() || close_resp.is_pointer_button_down_on();
    let drop_hint = drag.track_row(
        drag_kind.clone(),
        conv_key,
        name,
        row_rect,
        &row_resp,
        sub_down,
    );
    let is_being_dragged = drag.is_dragging_source(&drag_kind, conv_key);

    let row_hovered =
        !drag.is_dragging() && (row_resp.hovered() || pin_resp.hovered() || close_resp.hovered());
    let unread_fill = if palette.dark {
        if row_hovered {
            Color32::from_rgb(0x6e, 0x1b, 0x22)
        } else {
            Color32::from_rgb(0x54, 0x14, 0x1a)
        }
    } else if row_hovered {
        Color32::from_rgb(0xf4, 0xc2, 0xc7)
    } else {
        Color32::from_rgb(0xf8, 0xd4, 0xd8)
    };

    let fill = if selected {
        palette.accent
    } else {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => unread_fill,
            UnreadState::None => {
                if row_hovered {
                    palette.border
                } else {
                    palette.panel_bg
                }
            }
        }
    };
    let border_col = if is_being_dragged {
        palette.accent
    } else if selected {
        palette.accent_hover
    } else if unread == UnreadState::Unread {
        palette.danger
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        row_rect,
        4.0,
        fill,
        Stroke::new(if is_being_dragged { 1.5_f32 } else { 1.0_f32 }, border_col),
        egui::StrokeKind::Inside,
    );

    // Left Pin button
    if pin_resp.hovered() && !drag.is_dragging() {
        painter.rect_filled(
            pin_rect.shrink(3.0),
            4.0,
            Color32::from_rgba_unmultiplied(255, 255, 255, 24),
        );
    }
    let pin_col = if is_pinned {
        if selected {
            Color32::WHITE
        } else if unread == UnreadState::Mention {
            Color32::BLACK
        } else {
            Color32::from_rgb(0xf2, 0xcd, 0x00)
        }
    } else if pin_resp.hovered() && !drag.is_dragging() {
        if selected {
            Color32::WHITE
        } else {
            palette.text_primary
        }
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 130)
    } else if unread == UnreadState::Mention {
        Color32::from_rgba_unmultiplied(0, 0, 0, 120)
    } else {
        palette.text_muted
    };
    paint_icon(painter, pin_rect.center(), 13.0, IconKind::Pin, pin_col);

    // Right Close button
    if close_resp.hovered() && !drag.is_dragging() {
        painter.rect_filled(
            close_rect.shrink(3.0),
            4.0,
            Color32::from_rgba_unmultiplied(220, 50, 50, 55),
        );
    }
    let close_col = if close_resp.hovered() && !drag.is_dragging() {
        palette.danger
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 180)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(40, 40, 40)
    } else {
        palette.text_muted
    };
    paint_icon(painter, close_rect.center(), 12.0, IconKind::Close, close_col);

    // Middle Channel Name + Unread Badge + Active Ad Indicator (clipped cleanly between Pin and Close)
    let text_col = if selected {
        Color32::WHITE
    } else if unread == UnreadState::Mention {
        Color32::BLACK
    } else {
        palette.text_primary
    };
    let mut label = name.to_string();
    if unread_count > 0 {
        label.push_str(&format!(" ({unread_count})"));
    }
    let text_left = pin_rect.max.x + 2.0;
    let text_right = close_rect.min.x - if ads_active { 12.0 } else { 4.0 };
    let text_rect = Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y),
        egui::pos2(text_right.max(text_left + 8.0), row_rect.max.y),
    );
    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(font_size), text_col);
    let text_pos = egui::pos2(text_rect.min.x, text_rect.center().y - galley.size().y * 0.5);
    painter
        .with_clip_rect(text_rect)
        .galley(text_pos, galley, text_col);

    if ads_active {
        painter.circle_filled(
            egui::pos2(close_rect.min.x - 6.0, row_rect.center().y),
            3.5,
            palette.success,
        );
    }

    if is_being_dragged {
        painter.rect_filled(
            row_rect,
            4.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.dark { 105 } else { 45 }),
        );
    }
    if let Some(insert_after) = drop_hint {
        paint_drop_indicator(painter, row_rect, insert_after, palette.accent_hover);
    }

    // Event dispatch (specific sub-buttons take priority over row click; suppress click during drag)
    if !drag.is_dragging() {
        if pin_resp.clicked() {
            event = ChannelRowEvent::TogglePin;
        } else if close_resp.clicked() || row_resp.middle_clicked() {
            event = ChannelRowEvent::Close;
        } else if row_resp.clicked() {
            event = ChannelRowEvent::Select;
        }
    }

    row_resp.context_menu(|ui| {
        if ui
            .button(if is_pinned {
                "Unpin Channel"
            } else {
                "Pin Channel (Auto-Join)"
            })
            .clicked()
        {
            event = ChannelRowEvent::TogglePin;
            ui.close_menu();
        }
        for g in groups {
            if group_id.as_deref() == Some(g.id.as_str()) {
                continue;
            }
            if ui.button(format!("Move to folder '{}'", g.name)).clicked() {
                event = ChannelRowEvent::MoveToGroup(g.id.clone());
                ui.close_menu();
            }
        }
        if group_id.is_some() && ui.button("Remove from folder").clicked() {
            event = ChannelRowEvent::RemoveFromGroup;
            ui.close_menu();
        }
        if ui.button("Leave Channel").clicked() {
            event = ChannelRowEvent::Close;
            ui.close_menu();
        }
    });

    ui.add_space(3.0);
    event
}

pub enum PmRowEvent {
    None,
    Select,
    Close,
    TogglePin,
    OpenProfile,
    MoveToGroup(String),
    RemoveFromGroup,
}

#[allow(clippy::too_many_arguments)]
pub fn render_pm_card(
    ui: &mut egui::Ui,
    conv_key: &str,
    partner: &str,
    display_name: &str,
    ch_opt: Option<&fchat_protocol::Character>,
    selected: bool,
    is_pinned: bool,
    unread: UnreadState,
    unread_count: usize,
    typing_status: TypingStatus,
    general: &GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    groups: &[ChannelGroup],
    group_id: Option<String>,
    drag: &mut SidebarDragTracker,
) -> PmRowEvent {
    let mut event = PmRowEvent::None;
    let st = ch_opt.map(|c| c.status).unwrap_or(Status::Offline);

    // Scale card height dynamically with the user's configured font size so status text never clips
    let name_font_sz = (general.font_size * 0.94).max(11.5);
    let sub_font_sz = (general.font_size * 0.80).max(10.5);
    let text_block_h = ((name_font_sz + sub_font_sz) * 1.35 + 4.0).ceil();
    let row_h = (text_block_h + 12.0).max(46.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click_and_drag());

    // Dedicated Close button rect on the right edge, interacted AFTER row_resp so clicks always register
    let close_sz = 24.0_f32;
    let close_rect = Rect::from_center_size(
        egui::pos2(row_rect.max.x - 16.0, row_rect.center().y),
        Vec2::splat(close_sz),
    );
    let close_resp = ui
        .interact(close_rect, row_resp.id.with("pm_close"), Sense::click())
        .on_hover_text("Close PM");

    let drag_kind = SidebarDragKind::Private(group_id.clone());
    let drop_hint = drag.track_row(
        drag_kind.clone(),
        conv_key,
        display_name,
        row_rect,
        &row_resp,
        close_resp.is_pointer_button_down_on(),
    );
    let is_being_dragged = drag.is_dragging_source(&drag_kind, conv_key);

    let row_hovered = !drag.is_dragging() && (row_resp.hovered() || close_resp.hovered());
    let unread_fill = if palette.dark {
        if row_hovered {
            Color32::from_rgb(0x6e, 0x1b, 0x22)
        } else {
            Color32::from_rgb(0x54, 0x14, 0x1a)
        }
    } else if row_hovered {
        Color32::from_rgb(0xf4, 0xc2, 0xc7)
    } else {
        Color32::from_rgb(0xf8, 0xd4, 0xd8)
    };

    let fill = if selected {
        palette.accent
    } else {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => unread_fill,
            UnreadState::None => {
                if row_hovered {
                    Color32::from_rgba_unmultiplied(
                        palette.panel_bg.r().saturating_add(14),
                        palette.panel_bg.g().saturating_add(14),
                        palette.panel_bg.b().saturating_add(18),
                        255,
                    )
                } else {
                    palette.panel_bg
                }
            }
        }
    };
    let border_col = if is_being_dragged {
        palette.accent
    } else if selected {
        palette.accent_hover
    } else if unread == UnreadState::Unread {
        palette.danger
    } else if row_hovered {
        palette.accent_hover
    } else {
        palette.border
    };

    let painter = ui.painter();
    painter.rect(
        row_rect,
        6.0,
        fill,
        Stroke::new(if is_being_dragged { 1.5_f32 } else { 1.0_f32 }, border_col),
        egui::StrokeKind::Inside,
    );

    // Left avatar with corner status dot badge (scales gently with larger card heights)
    let pad_x = 7.0_f32;
    let mut text_left = row_rect.min.x + pad_x;
    if general.show_avatars {
        let av_sz = (row_h - 12.0).clamp(34.0, 44.0);
        let av_rect = Rect::from_center_size(
            egui::pos2(row_rect.min.x + pad_x + av_sz * 0.5, row_rect.center().y),
            Vec2::splat(av_sz),
        );
        if let Some((tex, sz)) = images.get_or_load_avatar(ui.ctx(), partner) {
            let mut av_ui = ui.new_child(egui::UiBuilder::new().max_rect(av_rect));
            add_avatar_image(&mut av_ui, &tex, sz, av_sz, 5.0, Sense::hover());
        } else {
            ui.painter().rect_filled(av_rect, 5.0, palette.body_bg);
        }
        let dot_center = egui::pos2(av_rect.max.x - 2.5, av_rect.max.y - 2.5);
        ui.painter().circle_filled(dot_center, 4.8, fill);
        ui.painter()
            .circle_filled(dot_center, 3.4, palette.status_color(st));
        text_left = av_rect.max.x + 8.0;
    }

    // Middle text block: bold gender-colored name + unread badge on top, status/typing below
    let name_color = if selected {
        Color32::WHITE
    } else if unread == UnreadState::Mention {
        Color32::BLACK
    } else if let Some(cc) = images.effective_name_color_override(partner) {
        palette.character_name_color(
            Gender::None,
            Some(cc),
            general.colorblind_mode,
            general.show_horizon_name_colors,
        )
    } else if let Some(ch) = ch_opt {
        palette.gender_color(ch.effective_gender(), general.colorblind_mode)
    } else {
        palette.text_primary
    };
    let meta_color = if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 215)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(30, 30, 30)
    } else if typing_status != TypingStatus::Clear {
        palette.accent_hover
    } else {
        palette.text_muted
    };

    let text_right = (close_rect.min.x - 4.0).max(text_left + 12.0);
    let text_top = (row_rect.center().y - text_block_h * 0.5).max(row_rect.min.y + 4.0);
    let text_rect = Rect::from_min_max(
        egui::pos2(text_left, text_top),
        egui::pos2(
            text_right,
            (text_top + text_block_h).min(row_rect.max.y - 3.0),
        ),
    );
    let pin_mark = if is_pinned { "📌 " } else { "" };
    let unread_suffix = if unread_count > 0 {
        format!(" ({unread_count})")
    } else {
        String::new()
    };
    let partner_vanished = general.is_vanished(partner);
    let effective_name_color = if !selected && unread != UnreadState::Mention && partner_vanished {
        palette.vanished_name_color()
    } else {
        name_color
    };
    let sub_str = match typing_status {
        TypingStatus::Typing => "✎ Typing...",
        TypingStatus::Paused => "… Entered text",
        TypingStatus::Clear => st.display_name(),
    };

    let mut text_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(text_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    text_ui.set_clip_rect(ui.clip_rect().intersect(text_rect));
    text_ui.spacing_mut().item_spacing.y = 2.0;
    crate::emoji::render::add_character_name_with_emojis(
        &mut text_ui,
        pin_mark,
        display_name,
        &unread_suffix,
        partner_vanished,
        general.character_prefix(partner),
        effective_name_color,
        name_font_sz,
        false,
        false,
        Sense::hover(),
    );
    text_ui.add(
        egui::Label::new(
            RichText::new(sub_str)
                .size(sub_font_sz)
                .color(meta_color),
        )
        .truncate()
        .selectable(false),
    );

    // Right Close icon button
    let painter = ui.painter();
    if close_resp.hovered() && !drag.is_dragging() {
        painter.rect_filled(
            close_rect,
            4.0,
            Color32::from_rgba_unmultiplied(220, 50, 50, 55),
        );
    }
    let close_col = if close_resp.hovered() && !drag.is_dragging() {
        palette.danger
    } else if selected {
        Color32::from_rgba_unmultiplied(255, 255, 255, 190)
    } else if unread == UnreadState::Mention {
        Color32::from_rgb(40, 40, 40)
    } else {
        palette.text_muted
    };
    paint_icon(painter, close_rect.center(), 12.0, IconKind::Close, close_col);

    if is_being_dragged {
        painter.rect_filled(
            row_rect,
            6.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.dark { 105 } else { 45 }),
        );
    }
    if let Some(insert_after) = drop_hint {
        paint_drop_indicator(painter, row_rect, insert_after, palette.accent_hover);
    }

    if !drag.is_dragging() {
        let hover_rect = Rect::from_min_max(
            row_rect.min,
            egui::pos2(close_rect.min.x, row_rect.max.y),
        );
        check_character_hover_rect_with_hint(
            ui,
            row_hovered && !close_resp.hovered(),
            hover_rect,
            partner,
            HoverActionHint::Conversation,
        );
    }

    // Dispatch events (Close button strictly takes precedence over row click; suppress click during drag)
    if !drag.is_dragging() {
        if close_resp.clicked() || row_resp.middle_clicked() {
            event = PmRowEvent::Close;
        } else if row_resp.clicked() {
            event = PmRowEvent::Select;
        }
    }

    row_resp.context_menu(|ui| {
        if ui
            .button(if is_pinned { "Unpin PM" } else { "Pin PM" })
            .clicked()
        {
            event = PmRowEvent::TogglePin;
            ui.close_menu();
        }
        if ui.button("View Profile").clicked() {
            event = PmRowEvent::OpenProfile;
            ui.close_menu();
        }
        for g in groups {
            if group_id.as_deref() == Some(g.id.as_str()) {
                continue;
            }
            if ui.button(format!("Move to folder '{}'", g.name)).clicked() {
                event = PmRowEvent::MoveToGroup(g.id.clone());
                ui.close_menu();
            }
        }
        if group_id.is_some() && ui.button("Remove from folder").clicked() {
            event = PmRowEvent::RemoveFromGroup;
            ui.close_menu();
        }
        if ui.button("Close PM").clicked() {
            event = PmRowEvent::Close;
            ui.close_menu();
        }
    });

    ui.add_space(3.0);
    event
}
