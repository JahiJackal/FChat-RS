//! Cross-span & eicon drag-selection with exact BBCode reconstruction for `render_bbcode`.

use crate::theme::ThemePalette;
use egui::text::CCursor;
use egui::{Color32, Galley, Pos2, Rect, Stroke, Ui};
use fchat_bbcode::BBCodeColor;
use std::sync::Arc;

/// Active BBCode formatting tags around a text span (used to reconstruct exact BBCode on copy).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StyleTags {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub sub: bool,
    pub sup: bool,
    pub big: bool,
    pub small: bool,
    pub heading: bool,
    pub quote: bool,
    pub spoiler: bool,
    pub color: Option<BBCodeColor>,
}

impl StyleTags {
    fn open_tags(&self) -> String {
        let mut s = String::new();
        if self.quote {
            s.push_str("[quote]");
        }
        if self.spoiler {
            s.push_str("[spoiler]");
        }
        if self.heading {
            s.push_str("[heading]");
        }
        if let Some(c) = self.color {
            s.push_str(&format!("[color={}]", c.as_str()));
        }
        if self.big {
            s.push_str("[big]");
        }
        if self.small {
            s.push_str("[small]");
        }
        if self.sup {
            s.push_str("[sup]");
        }
        if self.sub {
            s.push_str("[sub]");
        }
        if self.bold {
            s.push_str("[b]");
        }
        if self.italic {
            s.push_str("[i]");
        }
        if self.underline {
            s.push_str("[u]");
        }
        if self.strikethrough {
            s.push_str("[s]");
        }
        s
    }

    fn close_tags(&self) -> String {
        let mut s = String::new();
        if self.strikethrough {
            s.push_str("[/s]");
        }
        if self.underline {
            s.push_str("[/u]");
        }
        if self.italic {
            s.push_str("[/i]");
        }
        if self.bold {
            s.push_str("[/b]");
        }
        if self.sub {
            s.push_str("[/sub]");
        }
        if self.sup {
            s.push_str("[/sup]");
        }
        if self.small {
            s.push_str("[/small]");
        }
        if self.big {
            s.push_str("[/big]");
        }
        if self.color.is_some() {
            s.push_str("[/color]");
        }
        if self.heading {
            s.push_str("[/heading]");
        }
        if self.spoiler {
            s.push_str("[/spoiler]");
        }
        if self.quote {
            s.push_str("[/quote]");
        }
        s
    }
}

/// A single rendered unit inside a `render_bbcode` scope in reading order.
pub enum SelectableAtom {
    #[cfg_attr(not(test), allow(dead_code))]
    Text {
        rect: Rect,
        galley_pos: Pos2,
        galley: Option<Arc<Galley>>,
        text: String,
        tags: StyleTags,
    },
    /// Multi-style inline text run laid out in a single `LayoutJob` so closing tags like `[/b]`
    /// never force a line break while still preserving exact per-span BBCode on copy.
    RichText {
        rect: Rect,
        galley_pos: Pos2,
        galley: Option<Arc<Galley>>,
        text: String,
        spans: Vec<(usize, usize, StyleTags)>,
    },
    /// Non-splittable inline element (`[eicon]`, `[icon]`, `[user]`, `[url]`, `[session]`, `[hr]`).
    Atomic {
        rect: Rect,
        bbcode: String,
    },
    Newline,
}

impl SelectableAtom {
    fn char_len(&self) -> usize {
        match self {
            Self::Text { text, .. } | Self::RichText { text, .. } => text.chars().count(),
            Self::Atomic { .. } => 1,
            Self::Newline => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct SelPoint {
    atom: usize,
    offset: usize,
}

#[derive(Debug, Clone, Default)]
struct GlobalBBCodeSelection {
    scope_id: String,
    anchor: SelPoint,
    focus: SelPoint,
    dragging: bool,
    press_pos: Pos2,
    active: bool,
    cached_bbcode: String,
    cached_full_bbcode: String,
}

fn sel_state_id() -> egui::Id {
    egui::Id::new("fchat_rs_global_bbcode_selection")
}

/// Return the currently selected BBCode text if `scope_id` holds an active non-empty selection.
pub fn active_selection_bbcode(ctx: &egui::Context, scope_id: &str) -> Option<String> {
    ctx.data(|d| {
        let st = d.get_temp::<GlobalBBCodeSelection>(sel_state_id())?;
        if st.active && st.scope_id == scope_id && !st.cached_bbcode.is_empty() {
            Some(st.cached_bbcode)
        } else {
            None
        }
    })
}

/// Return the full reconstructed BBCode for `scope_id` (cached from the previous frame).
pub fn cached_full_bbcode(ctx: &egui::Context, scope_id: &str) -> Option<String> {
    ctx.data(|d| {
        let st = d.get_temp::<GlobalBBCodeSelection>(sel_state_id())?;
        if st.scope_id == scope_id && !st.cached_full_bbcode.is_empty() {
            Some(st.cached_full_bbcode)
        } else {
            None
        }
    })
}

fn char_slice(s: &str, start_ch: usize, end_ch: usize) -> &str {
    let mut start_b = s.len();
    let mut end_b = s.len();
    for (ci, (bi, _)) in s.char_indices().enumerate() {
        if ci == start_ch {
            start_b = bi;
        }
        if ci == end_ch {
            end_b = bi;
            break;
        }
    }
    if start_ch == 0 {
        start_b = 0;
    }
    if start_b > end_b {
        ""
    } else {
        &s[start_b..end_b]
    }
}

/// Reconstruct exact BBCode for the slice between `start` and `end`, coalescing adjacent
/// text spans with identical `StyleTags` so the output stays clean and minimal.
fn serialize_atoms_range(atoms: &[SelectableAtom], a: SelPoint, b: SelPoint) -> String {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if start == end || atoms.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    let mut pending_tags: Option<StyleTags> = None;
    let mut pending_text = String::new();

    let flush_text = |out: &mut String, pt: &mut Option<StyleTags>, buf: &mut String| {
        if !buf.is_empty() {
            if let Some(tags) = *pt {
                out.push_str(&tags.open_tags());
                out.push_str(buf);
                out.push_str(&tags.close_tags());
            } else {
                out.push_str(buf);
            }
            buf.clear();
        }
        *pt = None;
    };

    let last_atom = end.atom.min(atoms.len().saturating_sub(1));
    for (idx, atom) in atoms.iter().enumerate().take(last_atom + 1).skip(start.atom) {
        let local_start = if idx == start.atom { start.offset } else { 0 };
        let local_end = if idx == end.atom {
            end.offset.min(atom.char_len())
        } else {
            atom.char_len()
        };
        if local_start >= local_end {
            continue;
        }

        match atom {
            SelectableAtom::Text { text, tags, .. } => {
                let slice = char_slice(text, local_start, local_end);
                if slice.is_empty() {
                    continue;
                }
                if pending_tags == Some(*tags) {
                    pending_text.push_str(slice);
                } else {
                    flush_text(&mut out, &mut pending_tags, &mut pending_text);
                    pending_tags = Some(*tags);
                    pending_text.push_str(slice);
                }
            }
            SelectableAtom::RichText { text, spans, .. } => {
                for &(sp_start, sp_end, tags) in spans {
                    let s0 = sp_start.max(local_start);
                    let s1 = sp_end.min(local_end);
                    if s0 >= s1 {
                        continue;
                    }
                    let slice = char_slice(text, s0, s1);
                    if slice.is_empty() {
                        continue;
                    }
                    if pending_tags == Some(tags) {
                        pending_text.push_str(slice);
                    } else {
                        flush_text(&mut out, &mut pending_tags, &mut pending_text);
                        pending_tags = Some(tags);
                        pending_text.push_str(slice);
                    }
                }
            }
            SelectableAtom::Atomic { bbcode, .. } => {
                flush_text(&mut out, &mut pending_tags, &mut pending_text);
                out.push_str(bbcode);
            }
            SelectableAtom::Newline => {
                flush_text(&mut out, &mut pending_tags, &mut pending_text);
                out.push('\n');
            }
        }
    }
    flush_text(&mut out, &mut pending_tags, &mut pending_text);
    out
}

/// Reconstruct the complete BBCode of all recorded atoms in reading order.
pub fn serialize_all_atoms(atoms: &[SelectableAtom]) -> String {
    if atoms.is_empty() {
        return String::new();
    }
    let last = atoms.len() - 1;
    serialize_atoms_range(
        atoms,
        SelPoint { atom: 0, offset: 0 },
        SelPoint {
            atom: last,
            offset: atoms[last].char_len(),
        },
    )
}

/// Map a screen pointer position to the nearest `(atom_idx, char_offset)` in `atoms`.
fn hit_test_atoms(atoms: &[SelectableAtom], pos: Pos2) -> Option<SelPoint> {
    let mut best: Option<(f32, SelPoint)> = None;

    for (idx, atom) in atoms.iter().enumerate() {
        match atom {
            SelectableAtom::Text {
                rect,
                galley_pos,
                galley,
                text,
                ..
            }
            | SelectableAtom::RichText {
                rect,
                galley_pos,
                galley,
                text,
                ..
            } => {
                let dx = if pos.x < rect.min.x {
                    rect.min.x - pos.x
                } else if pos.x > rect.max.x {
                    pos.x - rect.max.x
                } else {
                    0.0
                };
                let dy = if pos.y < rect.min.y {
                    rect.min.y - pos.y
                } else if pos.y > rect.max.y {
                    pos.y - rect.max.y
                } else {
                    0.0
                };
                // Weight vertical distance higher so dragging horizontally on a row stays on that row
                let dist = dy * 4.0 + dx;
                let char_idx = if pos.y < rect.min.y {
                    0
                } else if pos.y > rect.max.y {
                    text.chars().count()
                } else if let Some(g) = galley {
                    let local = pos - *galley_pos;
                    g.cursor_from_pos(local)
                        .ccursor
                        .index
                        .min(text.chars().count())
                } else {
                    0
                };
                let pt = SelPoint {
                    atom: idx,
                    offset: char_idx,
                };
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, pt));
                }
            }
            SelectableAtom::Atomic { rect, .. } => {
                let dx = if pos.x < rect.min.x {
                    rect.min.x - pos.x
                } else if pos.x > rect.max.x {
                    pos.x - rect.max.x
                } else {
                    0.0
                };
                let dy = if pos.y < rect.min.y {
                    rect.min.y - pos.y
                } else if pos.y > rect.max.y {
                    pos.y - rect.max.y
                } else {
                    0.0
                };
                let dist = dy * 4.0 + dx;
                let offset = if pos.y > rect.max.y || (pos.y >= rect.min.y && pos.x >= rect.center().x) {
                    1
                } else {
                    0
                };
                let pt = SelPoint { atom: idx, offset };
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, pt));
                }
            }
            SelectableAtom::Newline => {}
        }
    }

    best.map(|(_, pt)| pt)
}

/// Paint selection highlight rectangles over selected text ranges and selected eicons/atoms.
fn paint_selection(
    ui: &Ui,
    atoms: &[SelectableAtom],
    a: SelPoint,
    b: SelPoint,
    palette: &ThemePalette,
) {
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if start == end || atoms.is_empty() {
        return;
    }
    let painter = ui.painter();
    let sel_fill = Color32::from_rgba_unmultiplied(
        palette.accent.r(),
        palette.accent.g(),
        palette.accent.b(),
        if palette.dark { 105 } else { 78 },
    );
    let atomic_stroke = Stroke::new(1.5_f32, palette.accent_hover);

    let last_atom = end.atom.min(atoms.len().saturating_sub(1));
    for (idx, atom) in atoms.iter().enumerate().take(last_atom + 1).skip(start.atom) {
        let local_start = if idx == start.atom { start.offset } else { 0 };
        let local_end = if idx == end.atom {
            end.offset.min(atom.char_len())
        } else {
            atom.char_len()
        };
        if local_start >= local_end {
            continue;
        }

        match atom {
            SelectableAtom::Text {
                galley_pos,
                galley: Some(galley),
                ..
            }
            | SelectableAtom::RichText {
                galley_pos,
                galley: Some(galley),
                ..
            } => {
                let min_c = galley.from_ccursor(CCursor::new(local_start));
                let max_c = galley.from_ccursor(CCursor::new(local_end));
                let r_start = min_c.rcursor.row.min(galley.rows.len().saturating_sub(1));
                let r_end = max_c.rcursor.row.min(galley.rows.len().saturating_sub(1));
                for r in r_start..=r_end {
                    let row = &galley.rows[r];
                    let x0 = if r == r_start {
                        row.x_offset(min_c.rcursor.column)
                    } else {
                        row.rect.min.x
                    };
                    let x1 = if r == r_end {
                        row.x_offset(max_c.rcursor.column)
                    } else {
                        row.rect.max.x
                    };
                    if x1 > x0 {
                        let hl = Rect::from_min_max(
                            Pos2::new(galley_pos.x + x0, galley_pos.y + row.rect.min.y),
                            Pos2::new(galley_pos.x + x1, galley_pos.y + row.rect.max.y),
                        );
                        painter.rect_filled(hl, 2.0, sel_fill);
                    }
                }
            }
            SelectableAtom::Atomic { rect, .. } => {
                painter.rect_filled(*rect, 4.0, sel_fill);
                painter.rect_stroke(*rect, 4.0, atomic_stroke, egui::StrokeKind::Inside);
            }
            SelectableAtom::Text { galley: None, .. }
            | SelectableAtom::RichText { galley: None, .. }
            | SelectableAtom::Newline => {}
        }
    }
}

/// Process mouse drag-selection, highlight painting, and `Ctrl+C` BBCode copy for a rendered
/// `render_bbcode` block.
pub fn finish_bbcode_selection(
    ui: &mut Ui,
    scope_id: &str,
    block_rect: Rect,
    atoms: &[SelectableAtom],
    palette: &ThemePalette,
) {
    if atoms.is_empty() {
        return;
    }

    let ctx = ui.ctx().clone();
    let clip = ui.clip_rect();
    let visible_block = block_rect.intersect(clip);

    let (primary_pressed, primary_down, primary_released, interact_pos, hover_pos, copy_pressed) =
        ctx.input(|i| {
            let copy_ev = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Copy));
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.pointer.hover_pos(),
                copy_ev,
            )
        });

    let mut state: Option<GlobalBBCodeSelection> =
        ctx.data(|d| d.get_temp(sel_state_id()));

    // Start potential drag selection on primary press inside this block
    let popup_open = ctx.memory(|m| m.any_popup_open());
    if primary_pressed {
        if let Some(pos) = interact_pos {
            if visible_block.contains(pos) && !popup_open {
                if let Some(pt) = hit_test_atoms(atoms, pos) {
                    state = Some(GlobalBBCodeSelection {
                        scope_id: scope_id.to_string(),
                        anchor: pt,
                        focus: pt,
                        dragging: true,
                        press_pos: pos,
                        active: false,
                        cached_bbcode: String::new(),
                        cached_full_bbcode: serialize_all_atoms(atoms),
                    });
                }
            } else if let Some(ref st) = state {
                if st.scope_id == scope_id && !popup_open {
                    // Clicked outside this block -> clear our selection
                    state = None;
                }
            }
        }
    }

    // Update drag selection if this scope owns the active drag
    if let Some(ref mut st) = state {
        if st.scope_id == scope_id {
            if st.dragging && primary_down {
                if let Some(pos) = interact_pos.or(hover_pos) {
                    if pos.distance(st.press_pos) > 3.5 {
                        if !st.active {
                            // Surrender focus from any TextEdit so Ctrl+C copies this BBCode selection
                            if let Some(fid) = ctx.memory(|m| m.focused()) {
                                ctx.memory_mut(|m| m.surrender_focus(fid));
                            }
                        }
                        st.active = true;
                    }
                    if st.active {
                        if let Some(pt) = hit_test_atoms(atoms, pos) {
                            st.focus = pt;
                        }
                    }
                }
            }
            if st.dragging && primary_released {
                st.dragging = false;
                if !st.active || st.anchor == st.focus {
                    st.active = false;
                }
            }

            if st.active && st.anchor != st.focus {
                let bbcode = serialize_atoms_range(atoms, st.anchor, st.focus);
                st.cached_bbcode = bbcode;
                paint_selection(ui, atoms, st.anchor, st.focus, palette);

                // Support Ctrl+C / Cmd+C when no TextEdit has keyboard focus
                if copy_pressed && ctx.memory(|m| m.focused().is_none()) && !st.cached_bbcode.is_empty()
                {
                    ctx.copy_text(st.cached_bbcode.clone());
                }
            }
        }
    }

    ctx.data_mut(|d| {
        if let Some(st) = state {
            d.insert_temp(sel_state_id(), st);
        } else {
            d.remove_temp::<GlobalBBCodeSelection>(sel_state_id());
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialize_mixed_bbcode_and_eicons_preserves_formatting() {
        let bold = StyleTags {
            bold: true,
            ..Default::default()
        };
        let red_italic = StyleTags {
            italic: true,
            color: Some(BBCodeColor::Red),
            ..Default::default()
        };

        let atoms = vec![
            SelectableAtom::Text {
                rect: Rect::NOTHING,
                galley_pos: Pos2::ZERO,
                galley: None,
                text: "Hello ".into(),
                tags: StyleTags::default(),
            },
            SelectableAtom::Text {
                rect: Rect::NOTHING,
                galley_pos: Pos2::ZERO,
                galley: None,
                text: "bold ".into(),
                tags: bold,
            },
            SelectableAtom::Text {
                rect: Rect::NOTHING,
                galley_pos: Pos2::ZERO,
                galley: None,
                text: "world".into(),
                tags: bold,
            },
            SelectableAtom::Atomic {
                rect: Rect::NOTHING,
                bbcode: "[eicon]party[/eicon]".into(),
            },
            SelectableAtom::Newline,
            SelectableAtom::Text {
                rect: Rect::NOTHING,
                galley_pos: Pos2::ZERO,
                galley: None,
                text: "fire!".into(),
                tags: red_italic,
            },
        ];

        // Full selection coalesces adjacent identical bold spans and keeps eicon + newline + color+italic
        let full = serialize_all_atoms(&atoms);
        assert_eq!(
            full,
            "Hello [b]bold world[/b][eicon]party[/eicon]\n[color=red][i]fire![/i][/color]"
        );

        // Partial slice starting mid-"Hello " through mid-"fire!"
        let partial = serialize_atoms_range(
            &atoms,
            SelPoint { atom: 0, offset: 3 },
            SelPoint { atom: 5, offset: 4 },
        );
        assert_eq!(
            partial,
            "lo [b]bold world[/b][eicon]party[/eicon]\n[color=red][i]fire[/i][/color]"
        );
    }
}
