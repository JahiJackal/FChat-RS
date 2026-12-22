//! Inline BBCode text run flattening and `egui::text::LayoutJob` rendering.
//!
//! Batches consecutive inline styled text nodes (`[b]`, `[i]`, `[u]`, `[s]`, `[sub]`, `[sup]`,
//! `[big]`, `[small]`, `[color]`, and plain text) into a single `LayoutJob` so closing an inline
//! tag like `[/b]` never forces a spurious line break when followed by wrapped text.

use crate::bbcode_select::{SelectableAtom, StyleTags};
use crate::theme::ThemePalette;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontFamily, FontId, Sense, Stroke, Ui};
use fchat_bbcode::BBCodeNode;

#[derive(Debug, Clone, Copy)]
pub struct TextStyleState {
    pub tags: StyleTags,
    pub scale: f32,
    pub override_color: Option<Color32>,
    pub halign: Align,
}

impl Default for TextStyleState {
    fn default() -> Self {
        Self {
            tags: StyleTags::default(),
            scale: 1.0,
            override_color: None,
            halign: Align::Min,
        }
    }
}

pub enum InlineItem<'a> {
    TextSpan {
        text: &'a str,
        style: TextStyleState,
    },
    Newline,
    Widget {
        node: &'a BBCodeNode,
        style: TextStyleState,
    },
}

/// Flatten a slice of BBCode AST nodes into an ordered stream of styled text spans, explicit
/// newlines, and non-text inline/block widgets while preserving nested `TextStyleState`.
pub fn flatten_inline_items<'a>(
    nodes: &'a [BBCodeNode],
    style: TextStyleState,
    out: &mut Vec<InlineItem<'a>>,
) {
    for node in nodes {
        match node {
            BBCodeNode::Text(s) => {
                let mut parts = s.split('\n').peekable();
                while let Some(raw_part) = parts.next() {
                    let part = raw_part.trim_end_matches('\r');
                    if !part.is_empty() {
                        out.push(InlineItem::TextSpan { text: part, style });
                    }
                    if parts.peek().is_some() {
                        out.push(InlineItem::Newline);
                    }
                }
            }
            BBCodeNode::Bold(c) => {
                let mut s = style;
                s.tags.bold = true;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Italic(c) => {
                let mut s = style;
                s.tags.italic = true;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Underline(c) => {
                let mut s = style;
                s.tags.underline = true;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Strikethrough(c) => {
                let mut s = style;
                s.tags.strikethrough = true;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Sub(c) => {
                let mut s = style;
                s.tags.sub = true;
                s.scale *= 0.8;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Sup(c) => {
                let mut s = style;
                s.tags.sup = true;
                s.scale *= 0.8;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Small(c) => {
                let mut s = style;
                s.tags.small = true;
                s.scale *= 0.8;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Big(c) => {
                let mut s = style;
                s.tags.big = true;
                s.scale *= 1.45;
                flatten_inline_items(c, s, out);
            }
            BBCodeNode::Color { color, children } => {
                let mut s = style;
                s.tags.color = Some(*color);
                flatten_inline_items(children, s, out);
            }
            other => {
                out.push(InlineItem::Widget { node: other, style });
            }
        }
    }
}

fn text_format_for_style(
    style: TextStyleState,
    palette: &ThemePalette,
    base_size: f32,
) -> TextFormat {
    let size = (base_size * style.scale).max(9.0);
    let family = if style.tags.bold || style.tags.heading {
        crate::fonts::bold_font_family()
    } else {
        FontFamily::Proportional
    };
    let color = if let Some(c) = style.override_color {
        c
    } else if let Some(c) = style.tags.color {
        let (r, g, b) = c.rgb(palette.dark);
        Color32::from_rgb(r, g, b)
    } else {
        palette.text_primary
    };
    let valign = if style.tags.sup {
        Align::TOP
    } else {
        Align::BOTTOM
    };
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
        valign,
        ..Default::default()
    }
}

/// Paint a contiguous run of styled inline text spans as a single wrapped `LayoutJob`,
/// returning the `Response` so the caller can attach the BBCode context menu.
/// When `interactive` is `false` (e.g. inside a click-through hover preview card), allocates
/// with `Sense::empty()` so clicks pass straight through to widgets underneath.
pub fn render_styled_text_run(
    ui: &mut Ui,
    run: &[(&str, TextStyleState)],
    palette: &ThemePalette,
    base_font_size: f32,
    atoms: &mut Vec<SelectableAtom>,
    interactive: bool,
) -> egui::Response {
    let uses_inline_emoji = !crate::emoji::cache::current_emoji_style(ui.ctx()).uses_font_only()
        && run.iter().any(|(t, _)| crate::emoji::contains_emoji(t));

    if !uses_inline_emoji {
        return render_plain_styled_text_run(ui, run, palette, base_font_size, atoms, interactive);
    }

    let mut pending_text: Vec<(&str, TextStyleState)> = Vec::new();
    let mut last_resp: Option<egui::Response> = None;

    for &(text, style) in run {
        if text.is_empty() {
            continue;
        }
        for seg in crate::emoji::split_text_and_emojis(text) {
            match seg {
                crate::emoji::TextOrEmoji::Text(t) => {
                    if !t.is_empty() {
                        pending_text.push((t, style));
                    }
                }
                crate::emoji::TextOrEmoji::Emoji(em) => {
                    if !pending_text.is_empty() {
                        let r = render_plain_styled_text_run(
                            ui,
                            &pending_text,
                            palette,
                            base_font_size,
                            atoms,
                            interactive,
                        );
                        last_resp = Some(match last_resp {
                            Some(prev) => prev.union(r),
                            None => r,
                        });
                        pending_text.clear();
                    }
                    let fmt = text_format_for_style(style, palette, base_font_size);
                    let em_resp =
                        crate::emoji::render::add_inline_emoji(ui, em, fmt.font_id, fmt.color);
                    if interactive {
                        atoms.push(SelectableAtom::Atomic {
                            rect: em_resp.rect,
                            bbcode: em.to_string(),
                        });
                    }
                    last_resp = Some(match last_resp {
                        Some(prev) => prev.union(em_resp),
                        None => em_resp,
                    });
                }
            }
        }
    }

    if !pending_text.is_empty() {
        let r = render_plain_styled_text_run(
            ui,
            &pending_text,
            palette,
            base_font_size,
            atoms,
            interactive,
        );
        last_resp = Some(match last_resp {
            Some(prev) => prev.union(r),
            None => r,
        });
    }

    last_resp.unwrap_or_else(|| {
        render_plain_styled_text_run(ui, &[], palette, base_font_size, atoms, interactive)
    })
}

fn render_plain_styled_text_run(
    ui: &mut Ui,
    run: &[(&str, TextStyleState)],
    palette: &ThemePalette,
    base_font_size: f32,
    atoms: &mut Vec<SelectableAtom>,
    interactive: bool,
) -> egui::Response {
    let halign = run.first().map(|(_, s)| s.halign).unwrap_or(Align::Min);
    let avail_w = ui.available_width().max(24.0);
    let mut job = LayoutJob::default();
    job.wrap.max_width = avail_w;
    job.halign = halign;

    let mut combined = String::new();
    let mut spans: Vec<(usize, usize, StyleTags)> = Vec::with_capacity(run.len());
    let mut char_cursor = 0usize;

    for &(text, style) in run {
        if text.is_empty() {
            continue;
        }
        let fmt = text_format_for_style(style, palette, base_font_size);
        job.append(text, 0.0, fmt);
        combined.push_str(text);
        let len_ch = text.chars().count();
        spans.push((char_cursor, char_cursor + len_ch, style.tags));
        char_cursor += len_ch;
    }

    let galley = ui.fonts(|f| f.layout_job(job));
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::empty()
    };
    let alloc_size = match halign {
        egui::Align::Center | egui::Align::Max => {
            egui::vec2(avail_w.max(galley.size().x), galley.size().y)
        }
        egui::Align::Min => galley.size(),
    };
    let (rect, lbl_resp) = ui.allocate_exact_size(alloc_size, sense);
    let galley_pos = match halign {
        egui::Align::Center => egui::pos2(rect.center().x, rect.min.y),
        egui::Align::Max => egui::pos2(rect.max.x, rect.min.y),
        egui::Align::Min => rect.min,
    };
    ui.painter()
        .galley(galley_pos, galley.clone(), palette.text_primary);

    if interactive {
        crate::unit_convert::show_measurement_hover_on_galley(
            ui,
            &lbl_resp,
            galley_pos,
            &galley,
            &combined,
            palette,
        );
        crate::unit_convert::capture_rclick_length_measurement(
            ui,
            &lbl_resp,
            galley_pos,
            &galley,
            &combined,
        );

        atoms.push(SelectableAtom::RichText {
            rect,
            galley_pos,
            galley: Some(galley),
            text: combined,
            spans,
        });
    }

    lbl_resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbcode_select::serialize_all_atoms;

    #[test]
    fn test_bold_followed_by_text_flattens_into_single_contiguous_run() {
        let nodes = vec![
            BBCodeNode::Bold(vec![BBCodeNode::Text("Header:".into())]),
            BBCodeNode::Text(" This long description must stay on the same line.".into()),
        ];
        let mut items = Vec::new();
        flatten_inline_items(&nodes, TextStyleState::default(), &mut items);

        assert_eq!(items.len(), 2);
        match (&items[0], &items[1]) {
            (
                InlineItem::TextSpan { text: t0, style: s0 },
                InlineItem::TextSpan { text: t1, style: s1 },
            ) => {
                assert_eq!(*t0, "Header:");
                assert!(s0.tags.bold);
                assert_eq!(*t1, " This long description must stay on the same line.");
                assert!(!s1.tags.bold);
            }
            _ => panic!("Expected two contiguous TextSpan items with no Newline"),
        }
    }

    #[test]
    fn test_rich_text_atom_reconstructs_exact_bbcode() {
        let mut bold_tags = StyleTags::default();
        bold_tags.bold = true;
        let plain_tags = StyleTags::default();
        let atom = SelectableAtom::RichText {
            rect: egui::Rect::NOTHING,
            galley_pos: egui::Pos2::ZERO,
            galley: None,
            text: "Hello world".to_string(),
            spans: vec![(0, 5, bold_tags), (5, 11, plain_tags)],
        };
        assert_eq!(serialize_all_atoms(&[atom]), "[b]Hello[/b] world");
    }

    #[test]
    fn test_italic_text_italic_wraps_continuously_without_breaking_middle_quote() {
        let input = r#"[i]should get up and leave, but the ridiculous size of that thing annoyed him so much, all while he can't help but think...[/i] "Maybe I can give it a chance" [i]Just the thought going into his head already annoyed him, made it hard to think, that thick[/i]"#;
        let nodes = fchat_bbcode::BBCodeParser::chat().parse(input);
        let mut items = Vec::new();
        flatten_inline_items(&nodes, TextStyleState::default(), &mut items);
        assert_eq!(items.len(), 3, "should be 3 contiguous TextSpans");

        let ctx = egui::Context::default();
        let palette = ThemePalette::for_theme(fchat_storage::ThemeKind::DefaultNavy);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let mut job = LayoutJob::default();
                job.wrap.max_width = 500.0;
                for item in &items {
                    if let InlineItem::TextSpan { text, style } = item {
                        job.append(text, 0.0, text_format_for_style(*style, &palette, 14.0));
                    }
                }
                let galley = ui.fonts(|f| f.layout_job(job));
                let row_texts: Vec<String> = galley.rows.iter().map(|r| r.text().to_string()).collect();
                assert!(
                    !row_texts.iter().any(|r| r.trim() == r#""Maybe I can give it a chance""#),
                    "Middle quote should NOT be isolated on its own line! Rows: {row_texts:?}"
                );
            });
        });
    }
}
