//! Horizontal drag-and-drop reordering for top-bar character tabs.

use crate::theme::ThemePalette;
use egui::{Color32, Pos2, Rect, RichText, Stroke, Vec2};

const TAB_DRAG_STATE_ID: &str = "fchat_rs_top_tab_drag_state";
const TAB_DRAG_ACTIVATE_DIST: f32 = 5.0;

#[derive(Debug, Clone)]
struct TabDragState {
    from_idx: usize,
    label: String,
    origin: Pos2,
    active: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabReorderOp {
    pub from_idx: usize,
    pub to_idx: usize,
    pub insert_after: bool,
}

/// Frame-scoped drag-and-drop tracker for the top character tab bar.
pub struct TopTabDragTracker {
    state: Option<TabDragState>,
    hovered_drop: Option<(usize, bool, Rect)>,
    pointer_pos: Option<Pos2>,
    primary_down: bool,
    escape_pressed: bool,
}

impl TopTabDragTracker {
    pub fn begin(ctx: &egui::Context) -> Self {
        let mut state: Option<TabDragState> =
            ctx.data(|d| d.get_temp::<TabDragState>(egui::Id::new(TAB_DRAG_STATE_ID)));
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
            if !st.active && pos.distance(st.origin) >= TAB_DRAG_ACTIVATE_DIST {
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

    pub fn is_dragging_source(&self, idx: usize) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.active && s.from_idx == idx)
    }

    /// Observe a tab's pointer interaction and rect. Returns `Some(insert_after)` when this tab is
    /// the current drop target so the caller can paint the vertical insertion line.
    pub fn track_tab(
        &mut self,
        idx: usize,
        label: &str,
        tab_rect: Rect,
        tab_resp: &egui::Response,
        sub_button_down: bool,
    ) -> Option<bool> {
        if self.state.is_none()
            && !sub_button_down
            && tab_resp.drag_started_by(egui::PointerButton::Primary)
        {
            if let Some(pos) = self.pointer_pos {
                self.state = Some(TabDragState {
                    from_idx: idx,
                    label: label.to_string(),
                    origin: pos,
                    active: false,
                });
            }
        }

        let Some(st) = &self.state else {
            return None;
        };
        if !st.active || st.from_idx == idx {
            return None;
        }
        let pos = self.pointer_pos?;
        // Expand horizontally across the 6px inter-tab gap so dragging feels seamless
        let hit_rect = tab_rect.expand2(Vec2::new(4.0, 2.0));
        if hit_rect.contains(pos) {
            let insert_after = pos.x >= tab_rect.center().x;
            self.hovered_drop = Some((idx, insert_after, tab_rect));
            return Some(insert_after);
        }
        None
    }

    /// Finish the frame: paint the floating drag ghost pill, persist or clear drag state, and
    /// return a `TabReorderOp` if released over a valid target tab.
    pub fn finish(self, ctx: &egui::Context, palette: &ThemePalette) -> Option<TabReorderOp> {
        let mut op = None;
        if let Some(st) = self.state {
            if self.escape_pressed {
                ctx.data_mut(|d| d.remove::<TabDragState>(egui::Id::new(TAB_DRAG_STATE_ID)));
                return None;
            }
            if !self.primary_down {
                if st.active {
                    if let Some((to_idx, insert_after, _)) = self.hovered_drop {
                        if to_idx != st.from_idx {
                            op = Some(TabReorderOp {
                                from_idx: st.from_idx,
                                to_idx,
                                insert_after,
                            });
                        }
                    }
                }
                ctx.data_mut(|d| d.remove::<TabDragState>(egui::Id::new(TAB_DRAG_STATE_ID)));
            } else {
                if st.active {
                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                    if let Some(pos) = self.pointer_pos {
                        egui::Area::new(egui::Id::new("fchat_rs_top_tab_drag_ghost"))
                            .order(egui::Order::Tooltip)
                            .interactable(false)
                            .fixed_pos(pos + Vec2::new(12.0, 12.0))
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
                                    .inner_margin(egui::Margin::symmetric(10, 4))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("↔ {}", st.label))
                                                .small()
                                                .strong()
                                                .color(palette.text_primary),
                                        );
                                    });
                            });
                    }
                }
                ctx.data_mut(|d| d.insert_temp(egui::Id::new(TAB_DRAG_STATE_ID), st));
            }
        }
        op
    }
}

/// Paints a vertical insertion indicator to the left or right of `tab_rect`.
pub fn paint_tab_drop_indicator(
    painter: &egui::Painter,
    tab_rect: Rect,
    insert_after: bool,
    col: Color32,
) {
    let x = if insert_after {
        tab_rect.max.x + 3.0
    } else {
        tab_rect.min.x - 3.0
    };
    let top = egui::pos2(x, tab_rect.min.y + 1.0);
    let bottom = egui::pos2(x, tab_rect.max.y - 1.0);
    painter.line_segment([top, bottom], Stroke::new(2.5_f32, col));
    painter.circle_filled(top, 3.0, col);
    painter.circle_filled(bottom, 3.0, col);
}

/// Moves `tabs[from_idx]` before or after `tabs[to_idx]` and updates `active_idx` so the same
/// tab remains selected. Returns `true` if the order changed.
pub fn reorder_tabs<T>(
    tabs: &mut Vec<T>,
    active_idx: &mut usize,
    from_idx: usize,
    to_idx: usize,
    insert_after: bool,
) -> bool {
    let len = tabs.len();
    if from_idx >= len || to_idx >= len || from_idx == to_idx {
        return false;
    }
    let mut target = if insert_after { to_idx + 1 } else { to_idx };
    if from_idx < target {
        target -= 1;
    }
    if target == from_idx {
        return false;
    }
    let moved = tabs.remove(from_idx);
    tabs.insert(target, moved);

    if *active_idx == from_idx {
        *active_idx = target;
    } else if from_idx < *active_idx && target >= *active_idx {
        *active_idx -= 1;
    } else if from_idx > *active_idx && target <= *active_idx {
        *active_idx += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reorder_tabs_tracks_active_tab_when_active_moves() {
        let mut tabs = vec!["A", "B", "C"];
        let mut active = 0;
        assert!(reorder_tabs(&mut tabs, &mut active, 0, 2, true));
        assert_eq!(tabs, vec!["B", "C", "A"]);
        assert_eq!(active, 2);

        assert!(reorder_tabs(&mut tabs, &mut active, 2, 0, false));
        assert_eq!(tabs, vec!["A", "B", "C"]);
        assert_eq!(active, 0);
    }

    #[test]
    fn reorder_tabs_keeps_active_stable_when_other_tab_moves() {
        let mut tabs = vec!["A", "B", "C"];
        let mut active = 1; // "B"
        // Move "A" after "C" -> ["B", "C", "A"], active should now be 0 ("B")
        assert!(reorder_tabs(&mut tabs, &mut active, 0, 2, true));
        assert_eq!(tabs, vec!["B", "C", "A"]);
        assert_eq!(tabs[active], "B");

        // Move "A" before "B" -> ["A", "B", "C"], active should now be 1 ("B")
        assert!(reorder_tabs(&mut tabs, &mut active, 2, 0, false));
        assert_eq!(tabs, vec!["A", "B", "C"]);
        assert_eq!(tabs[active], "B");
    }

    #[test]
    fn reorder_tabs_ignores_noop_and_oob() {
        let mut tabs = vec!["A", "B", "C"];
        let mut active = 1;
        // Moving "A" before "B" is already its current position
        assert!(!reorder_tabs(&mut tabs, &mut active, 0, 1, false));
        assert!(!reorder_tabs(&mut tabs, &mut active, 1, 1, true));
        assert!(!reorder_tabs(&mut tabs, &mut active, 5, 0, false));
        assert_eq!(tabs, vec!["A", "B", "C"]);
        assert_eq!(active, 1);
    }
}
