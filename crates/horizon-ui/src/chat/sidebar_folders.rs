//! Draggable, collapsible sidebar folder headers and reordering helpers
//! for both Private Message folders and Channel folders.

use crate::sidebar_list::{paint_drop_indicator, SidebarDragKind, SidebarDragTracker};
use crate::theme::ThemePalette;
use egui::{Color32, Rect, Sense, Stroke, Vec2};
use fchat_core::UnreadState;
use fchat_storage::ChannelGroup;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderHeaderEvent {
    None,
    ToggleCollapse,
    Delete,
}

/// Renders a compact, draggable, collapsible folder header row in the left sidebar.
///
/// - Left-click toggles collapse/expand.
/// - Primary drag reorders the folder among sibling folders of the same `drag_kind`.
/// - Right-click opens a context menu to expand/collapse or delete the folder.
#[allow(clippy::too_many_arguments)]
pub fn render_sidebar_folder_header(
    ui: &mut egui::Ui,
    drag_kind: SidebarDragKind,
    group_id: &str,
    name: &str,
    collapsed: bool,
    member_count: usize,
    unread: UnreadState,
    unread_count: usize,
    palette: &ThemePalette,
    drag: &mut SidebarDragTracker,
) -> FolderHeaderEvent {
    let mut event = FolderHeaderEvent::None;
    let font_size = (ui.style().text_styles[&egui::TextStyle::Body].size * 0.88).max(11.5);
    let row_h = (font_size * 1.55 + 6.0).max(24.0).ceil();
    let total_w = ui.available_width();
    let (row_rect, row_resp) =
        ui.allocate_exact_size(Vec2::new(total_w, row_h), Sense::click_and_drag());

    let drop_hint = drag.track_row(
        drag_kind.clone(),
        group_id,
        name,
        row_rect,
        &row_resp,
        false,
    );
    let is_being_dragged = drag.is_dragging_source(&drag_kind, group_id);
    let hovered = !drag.is_dragging() && row_resp.hovered();

    let show_unread_badge = collapsed && unread != UnreadState::None;
    let fill = if hovered {
        palette.border
    } else if show_unread_badge {
        if palette.dark {
            Color32::from_rgba_unmultiplied(
                palette.panel_bg.r().saturating_add(10),
                palette.panel_bg.g().saturating_add(6),
                palette.panel_bg.b().saturating_add(8),
                255,
            )
        } else {
            Color32::from_rgb(0xf8, 0xe8, 0xea)
        }
    } else {
        Color32::TRANSPARENT
    };
    let border_col = if is_being_dragged {
        palette.accent
    } else if show_unread_badge {
        match unread {
            UnreadState::Mention => palette.warning,
            UnreadState::Unread => palette.danger,
            UnreadState::None => Color32::TRANSPARENT,
        }
    } else if hovered {
        palette.border
    } else {
        Color32::TRANSPARENT
    };

    let painter = ui.painter();
    if fill != Color32::TRANSPARENT || border_col != Color32::TRANSPARENT {
        painter.rect(
            row_rect,
            4.0,
            fill,
            Stroke::new(if is_being_dragged { 1.5_f32 } else { 1.0_f32 }, border_col),
            egui::StrokeKind::Inside,
        );
    }

    // Disclosure triangle (▾ expanded, ▸ collapsed)
    let tri_cx = row_rect.min.x + 9.0;
    let tri_cy = row_rect.center().y;
    let tri_r = 3.5_f32;
    let tri_col = if hovered {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let tri_pts = if collapsed {
        vec![
            egui::pos2(tri_cx - 2.0, tri_cy - tri_r),
            egui::pos2(tri_cx + tri_r, tri_cy),
            egui::pos2(tri_cx - 2.0, tri_cy + tri_r),
        ]
    } else {
        vec![
            egui::pos2(tri_cx - tri_r, tri_cy - 2.0),
            egui::pos2(tri_cx + tri_r, tri_cy - 2.0),
            egui::pos2(tri_cx, tri_cy + tri_r - 0.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(tri_pts, tri_col, Stroke::NONE));

    // Optional right-side unread badge when folder is collapsed
    let mut text_right = row_rect.max.x - 6.0;
    if show_unread_badge {
        let badge_text = if unread_count > 0 {
            unread_count.to_string()
        } else {
            "•".to_string()
        };
        let (badge_bg, badge_fg) = match unread {
            UnreadState::Mention => (palette.warning, Color32::BLACK),
            UnreadState::Unread => (palette.danger, Color32::WHITE),
            UnreadState::None => (palette.accent, Color32::WHITE),
        };
        let badge_galley = painter.layout_no_wrap(
            badge_text,
            egui::FontId::proportional((font_size * 0.85).max(10.0)),
            badge_fg,
        );
        let bw = (badge_galley.size().x + 10.0).max(16.0);
        let bh = (badge_galley.size().y + 2.0).max(14.0);
        let badge_rect = Rect::from_center_size(
            egui::pos2(row_rect.max.x - bw * 0.5 - 4.0, row_rect.center().y),
            Vec2::new(bw, bh),
        );
        painter.rect_filled(badge_rect, bh * 0.5, badge_bg);
        let bpos = egui::pos2(
            badge_rect.center().x - badge_galley.size().x * 0.5,
            badge_rect.center().y - badge_galley.size().y * 0.5,
        );
        painter.galley(bpos, badge_galley, badge_fg);
        text_right = badge_rect.min.x - 6.0;
    }

    // Folder title + member count
    let label = format!("{name} ({member_count})");
    let text_col = if hovered || show_unread_badge {
        palette.text_primary
    } else {
        palette.text_muted
    };
    let text_left = row_rect.min.x + 18.0;
    let text_rect = Rect::from_min_max(
        egui::pos2(text_left, row_rect.min.y),
        egui::pos2(text_right.max(text_left + 8.0), row_rect.max.y),
    );
    let galley = painter.layout_no_wrap(label, egui::FontId::proportional(font_size), text_col);
    let text_pos = egui::pos2(text_rect.min.x, text_rect.center().y - galley.size().y * 0.5);
    painter
        .with_clip_rect(text_rect)
        .galley(text_pos, galley, text_col);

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

    if !drag.is_dragging() && row_resp.clicked() {
        event = FolderHeaderEvent::ToggleCollapse;
    }

    row_resp.context_menu(|ui| {
        if ui
            .button(if collapsed {
                "Expand Folder"
            } else {
                "Collapse Folder"
            })
            .clicked()
        {
            event = FolderHeaderEvent::ToggleCollapse;
            ui.close_menu();
        }
        if ui.button("Delete Folder").clicked() {
            event = FolderHeaderEvent::Delete;
            ui.close_menu();
        }
    });

    ui.add_space(2.0);
    event
}

/// Reorders a list of `ChannelGroup` folders by moving `from_id` before or after `to_id`.
/// Returns `true` if the list was modified.
pub fn reorder_groups_vec(
    groups: &mut Vec<ChannelGroup>,
    from_id: &str,
    to_id: &str,
    insert_after: bool,
) -> bool {
    if from_id == to_id {
        return false;
    }
    let Some(from_idx) = groups.iter().position(|g| g.id == from_id) else {
        return false;
    };
    if !groups.iter().any(|g| g.id == to_id) {
        return false;
    }
    let moved = groups.remove(from_idx);
    let Some(to_idx) = groups.iter().position(|g| g.id == to_id) else {
        groups.insert(from_idx, moved);
        return false;
    };
    let insert_idx = if insert_after { to_idx + 1 } else { to_idx };
    groups.insert(insert_idx.min(groups.len()), moved);
    true
}

/// Moves an item (channel ID or PM partner name) into `target_group_id`, or removes it from
/// all folders if `target_group_id` is `None`.
pub fn move_item_to_group(
    groups: &mut [ChannelGroup],
    target_group_id: Option<&str>,
    item_id: &str,
) {
    for g in groups.iter_mut() {
        g.channels.retain(|c| !c.eq_ignore_ascii_case(item_id));
        if target_group_id.is_some_and(|gid| g.id == gid) {
            g.channels.push(item_id.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grp(id: &str) -> ChannelGroup {
        ChannelGroup {
            id: id.to_string(),
            name: id.to_string(),
            collapsed: false,
            channels: Vec::new(),
        }
    }

    #[test]
    fn reorder_groups_moves_down_and_up() {
        let mut groups = vec![grp("a"), grp("b"), grp("c")];
        assert!(reorder_groups_vec(&mut groups, "a", "c", true));
        let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a"]);

        assert!(reorder_groups_vec(&mut groups, "a", "b", false));
        let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "c"]);
    }

    #[test]
    fn reorder_groups_ignores_same_or_missing() {
        let mut groups = vec![grp("a"), grp("b")];
        assert!(!reorder_groups_vec(&mut groups, "a", "a", true));
        assert!(!reorder_groups_vec(&mut groups, "missing", "a", false));
        assert!(!reorder_groups_vec(&mut groups, "a", "missing", false));
        let ids: Vec<&str> = groups.iter().map(|g| g.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b"]);
    }

    #[test]
    fn move_item_between_and_out_of_groups() {
        let mut groups = vec![grp("g1"), grp("g2")];
        move_item_to_group(&mut groups, Some("g1"), "Alice");
        assert_eq!(groups[0].channels, vec!["Alice"]);
        assert!(groups[1].channels.is_empty());

        move_item_to_group(&mut groups, Some("g2"), "alice");
        assert!(groups[0].channels.is_empty());
        assert_eq!(groups[1].channels, vec!["alice"]);

        move_item_to_group(&mut groups, None, "ALICE");
        assert!(groups[0].channels.is_empty());
        assert!(groups[1].channels.is_empty());
    }
}
