use crate::bbcode::inline_layout::{
    flatten_inline_items, render_styled_text_run, InlineItem, TextStyleState,
};
use crate::bbcode_select::{active_selection_bbcode, finish_bbcode_selection, SelectableAtom};
use crate::hover_card::check_character_hover;
use crate::media::{add_avatar_image, fit_media_size, ImageCache, MediaStatus};
pub use crate::media_ui::{render_dm_media_embeds, render_hover_media_preview};
use crate::theme::{gender_marker, ThemePalette};
use egui::{Color32, RichText, Sense, Stroke, Ui, Vec2};
use fchat_bbcode::BBCodeNode;
use fchat_protocol::{eicon_url, inline_image_url, Character, ProfileInlineImage};
use fchat_storage::ColorblindMode;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub enum BBCodeAction {
    LeftClickUser(String),
    RightClickUser(String),
    JoinChannel(String),
    OpenUrl(String),
    OpenMediaLightbox(String),
    TogglePinEIcon {
        name: String,
        global: bool,
    },
    VisualizeMeasurement {
        label: String,
        cm: f64,
        image_url: Option<String>,
    },
}

pub struct BBCodeRenderCtx<'a> {
    pub palette: &'a ThemePalette,
    pub colorblind: ColorblindMode,
    pub show_gender_markers: bool,
    pub animated_eicons: bool,
    pub base_font_size: f32,
    pub characters: &'a HashMap<String, Character>,
    pub images: &'a mut ImageCache,
    pub revealed_spoilers: &'a mut HashSet<String>,
    pub scope_id: &'a str,
    /// When true (channels, statuses, profiles), hovering any link previews its image/video.
    /// When false (DMs where links are already embedded inline), hovering just shows the URL.
    pub hover_preview_links: bool,
    /// Optional profile inline images map for rendering `[img=id]alt[/img]` on character profiles.
    pub inlines: Option<&'a HashMap<String, ProfileInlineImage>>,
    /// Whether `[user]` character mentions are underlined (false on Console, where names are bold only).
    pub underline_users: bool,
    /// Currently pinned eicons (for right-click Pin / Unpin on any `[eicon]`).
    pub pinned_eicons: &'a [String],
    pub char_pinned_eicons: &'a [String],
}

/// Extract all unique URLs from a parsed BBCode AST (preserving order).
pub fn extract_urls(nodes: &[BBCodeNode]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    collect_urls(nodes, &mut out, &mut seen);
    out
}

fn collect_urls(nodes: &[BBCodeNode], out: &mut Vec<String>, seen: &mut HashSet<String>) {
    for node in nodes {
        match node {
            BBCodeNode::Url { href, .. } => {
                if seen.insert(href.clone()) {
                    out.push(href.clone());
                }
            }
            BBCodeNode::Bold(c)
            | BBCodeNode::Italic(c)
            | BBCodeNode::Underline(c)
            | BBCodeNode::Strikethrough(c)
            | BBCodeNode::Sub(c)
            | BBCodeNode::Sup(c)
            | BBCodeNode::Big(c)
            | BBCodeNode::Small(c)
            | BBCodeNode::Heading(c)
            | BBCodeNode::Quote(c)
            | BBCodeNode::Center(c)
            | BBCodeNode::Right(c)
            | BBCodeNode::Indent(c)
            | BBCodeNode::Spoiler(c)
            | BBCodeNode::Color { children: c, .. }
            | BBCodeNode::Collapse { children: c, .. } => collect_urls(c, out, seen),
            _ => {}
        }
    }
}

/// Returns true if a pasted string is a single valid URL (`http(s)://`, `ftp(s)://`, `irc://`).
pub fn is_pasteable_url(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) || trimmed.contains('"') {
        return false;
    }
    let low = trimmed.to_ascii_lowercase();
    let after = if let Some(r) = low.strip_prefix("https://") {
        r
    } else if let Some(r) = low.strip_prefix("http://") {
        r
    } else if let Some(r) = low.strip_prefix("ftps://") {
        r
    } else if let Some(r) = low.strip_prefix("ftp://") {
        r
    } else if let Some(r) = low.strip_prefix("irc://") {
        r
    } else {
        return false;
    };
    let host = after.split('/').next().unwrap_or("");
    host.contains('.') && !host.starts_with('.') && !host.ends_with('.')
}

fn char_idx_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// Intercepts `Ctrl+V` paste of a URL inside a focused BBCode `TextEdit` and wraps it in
/// `[url=<url>]<selected>[/url]` (holding Shift pastes the raw URL instead, matching Horizon).
pub fn intercept_bbcode_url_paste(
    ctx: &egui::Context,
    text_edit_id: egui::Id,
    buf: &mut String,
) -> bool {
    if !ctx.memory(|m| m.has_focus(text_edit_id)) {
        return false;
    }
    let shift_held = ctx.input(|i| i.modifiers.shift);
    if shift_held {
        return false;
    }

    // Peek for a paste event containing a single URL
    let pasted_url: Option<String> = ctx.input(|i| {
        i.events.iter().find_map(|ev| match ev {
            egui::Event::Paste(text) if is_pasteable_url(text) => Some(text.trim().to_string()),
            _ => None,
        })
    });
    let Some(raw_url) = pasted_url else {
        return false;
    };

    let mut state = egui::TextEdit::load_state(ctx, text_edit_id).unwrap_or_default();
    let total_chars = buf.chars().count();
    let (sel_start_ch, sel_end_ch) = if let Some(range) = state.cursor.char_range() {
        let a = range.primary.index.min(total_chars);
        let b = range.secondary.index.min(total_chars);
        (a.min(b), a.max(b))
    } else {
        (total_chars, total_chars)
    };

    let start_b = char_idx_to_byte_idx(buf, sel_start_ch);
    let end_b = char_idx_to_byte_idx(buf, sel_end_ch);

    // Don't double-wrap if cursor is directly after `[url=` with no selection
    if sel_start_ch == sel_end_ch {
        let before_low = buf[..start_b].to_ascii_lowercase();
        if before_low.ends_with("[url=") {
            return false;
        }
    }

    // Consume the Paste event so egui doesn't also insert the raw URL
    ctx.input_mut(|i| {
        i.events.retain(|ev| !matches!(ev, egui::Event::Paste(_)));
    });

    let escaped = raw_url.replace('[', "%5B").replace(']', "%5D");
    let open_tag = format!("[url={escaped}]");
    let close_tag = "[/url]";
    let selected_text = buf[start_b..end_b].to_string();
    let replacement = format!("{open_tag}{selected_text}{close_tag}");

    let new_cursor_ch = if selected_text.is_empty() {
        // Place cursor right between `]` and `[/url]` so user can type optional link text immediately
        sel_start_ch + open_tag.chars().count()
    } else {
        // Place cursor right after `[/url]`
        sel_start_ch + replacement.chars().count()
    };

    buf.replace_range(start_b..end_b, &replacement);
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(new_cursor_ch),
        )));
    egui::TextEdit::store_state(ctx, text_edit_id, state);
    true
}

/// Wrap the current selection (or insert at cursor) inside a BBCode `TextEdit`,
/// placing the cursor cleanly between open/close tags if nothing was selected (or after close tag if wrapped).
pub fn wrap_selection_with_bbcode(
    ctx: &egui::Context,
    text_edit_id: egui::Id,
    buf: &mut String,
    open_tag: &str,
    close_tag: &str,
) {
    let mut state = egui::TextEdit::load_state(ctx, text_edit_id).unwrap_or_default();
    let total_chars = buf.chars().count();
    let (sel_start_ch, sel_end_ch) = if let Some(range) = state.cursor.char_range() {
        let a = range.primary.index.min(total_chars);
        let b = range.secondary.index.min(total_chars);
        (a.min(b), a.max(b))
    } else {
        (total_chars, total_chars)
    };

    let start_b = char_idx_to_byte_idx(buf, sel_start_ch);
    let end_b = char_idx_to_byte_idx(buf, sel_end_ch);
    let selected = buf[start_b..end_b].to_string();
    let replacement = format!("{open_tag}{selected}{close_tag}");

    let new_cursor_ch = if open_tag == "[url=]" && !selected.is_empty() {
        // Place cursor right after `=` in `[url=|]selected[/url]`
        sel_start_ch + 5
    } else if selected.is_empty() {
        // Place cursor right inside `[tag]|[/tag]`
        sel_start_ch + open_tag.chars().count()
    } else {
        // Place cursor right after `[/tag]`
        sel_start_ch + replacement.chars().count()
    };

    buf.replace_range(start_b..end_b, &replacement);
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(new_cursor_ch),
        )));
    egui::TextEdit::store_state(ctx, text_edit_id, state);
    ctx.memory_mut(|m| m.request_focus(text_edit_id));
}

fn contains_eicon(nodes: &[BBCodeNode]) -> bool {
    nodes.iter().any(|n| match n {
        BBCodeNode::EIcon(_) => true,
        BBCodeNode::Bold(c)
        | BBCodeNode::Italic(c)
        | BBCodeNode::Underline(c)
        | BBCodeNode::Strikethrough(c)
        | BBCodeNode::Sub(c)
        | BBCodeNode::Sup(c)
        | BBCodeNode::Big(c)
        | BBCodeNode::Small(c)
        | BBCodeNode::Heading(c)
        | BBCodeNode::Quote(c)
        | BBCodeNode::Center(c)
        | BBCodeNode::Right(c)
        | BBCodeNode::Indent(c)
        | BBCodeNode::Spoiler(c)
        | BBCodeNode::Color { children: c, .. }
        | BBCodeNode::Collapse { children: c, .. } => contains_eicon(c),
        _ => false,
    })
}

fn max_inline_icon_height(nodes: &[BBCodeNode]) -> f32 {
    let mut max_h = 0.0_f32;
    for n in nodes {
        let h = match n {
            BBCodeNode::EIcon(_) => 50.0,
            BBCodeNode::Icon(_) => 40.0,
            BBCodeNode::Bold(c)
            | BBCodeNode::Italic(c)
            | BBCodeNode::Underline(c)
            | BBCodeNode::Strikethrough(c)
            | BBCodeNode::Sub(c)
            | BBCodeNode::Sup(c)
            | BBCodeNode::Big(c)
            | BBCodeNode::Small(c)
            | BBCodeNode::Spoiler(c)
            | BBCodeNode::Color { children: c, .. } => max_inline_icon_height(c),
            _ => 0.0,
        };
        if h > max_h {
            max_h = h;
        }
    }
    max_h
}

/// Split a BBCode AST into logical lines on `\n` (preserving inline formatting wrappers across splits)
/// so each line knows ahead of time whether it contains a 50px `[eicon]` or 40px `[icon]`, ensuring
/// text before AND after an icon share the exact same vertical centering.
fn split_ast_lines(nodes: &[BBCodeNode]) -> Vec<Vec<BBCodeNode>> {
    let mut lines: Vec<Vec<BBCodeNode>> = vec![Vec::new()];

    fn wrap_like(template: &BBCodeNode, children: Vec<BBCodeNode>) -> BBCodeNode {
        match template {
            BBCodeNode::Bold(_) => BBCodeNode::Bold(children),
            BBCodeNode::Italic(_) => BBCodeNode::Italic(children),
            BBCodeNode::Underline(_) => BBCodeNode::Underline(children),
            BBCodeNode::Strikethrough(_) => BBCodeNode::Strikethrough(children),
            BBCodeNode::Sub(_) => BBCodeNode::Sub(children),
            BBCodeNode::Sup(_) => BBCodeNode::Sup(children),
            BBCodeNode::Big(_) => BBCodeNode::Big(children),
            BBCodeNode::Small(_) => BBCodeNode::Small(children),
            BBCodeNode::Color { color, .. } => BBCodeNode::Color {
                color: *color,
                children,
            },
            other => other.clone(),
        }
    }

    for node in nodes {
        match node {
            BBCodeNode::Text(s) => {
                let mut parts = s.split('\n').peekable();
                while let Some(raw) = parts.next() {
                    let part = raw.trim_end_matches('\r');
                    if !part.is_empty() {
                        lines.last_mut().unwrap().push(BBCodeNode::Text(part.to_string()));
                    }
                    if parts.peek().is_some() {
                        lines.push(Vec::new());
                    }
                }
            }
            BBCodeNode::Bold(c)
            | BBCodeNode::Italic(c)
            | BBCodeNode::Underline(c)
            | BBCodeNode::Strikethrough(c)
            | BBCodeNode::Sub(c)
            | BBCodeNode::Sup(c)
            | BBCodeNode::Big(c)
            | BBCodeNode::Small(c)
            | BBCodeNode::Color { children: c, .. } => {
                let sub_lines = split_ast_lines(c);
                for (i, sub) in sub_lines.into_iter().enumerate() {
                    if i > 0 {
                        lines.push(Vec::new());
                    }
                    if !sub.is_empty() {
                        lines.last_mut().unwrap().push(wrap_like(node, sub));
                    }
                }
            }
            BBCodeNode::Heading(_)
            | BBCodeNode::Quote(_)
            | BBCodeNode::Center(_)
            | BBCodeNode::Right(_)
            | BBCodeNode::Indent(_)
            | BBCodeNode::Hr
            | BBCodeNode::Collapse { .. }
            | BBCodeNode::InlineImage { .. } => {
                if !lines.last().unwrap().is_empty() {
                    lines.push(Vec::new());
                }
                lines.last_mut().unwrap().push(node.clone());
                lines.push(Vec::new());
            }
            _ => {
                lines.last_mut().unwrap().push(node.clone());
            }
        }
    }
    lines
}

/// Render parsed BBCode AST inline with wrapping, clickable users/channels/URLs, spoilers,
/// collapse cards, eicons/avatars, and cross-span + eicon BBCode-preserving drag-selection.
pub fn render_bbcode(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    rctx: &mut BBCodeRenderCtx<'_>,
) -> Option<BBCodeAction> {
    render_bbcode_inner(ui, nodes, rctx, None, false, true)
}

/// Render a `/me` action message with `<sender>` prepended inline in bold italic `sender_color`,
/// flowing seamlessly into the italicized action body inside the same wrapped `LayoutJob`.
pub fn render_action_bbcode(
    ui: &mut Ui,
    sender: &str,
    sender_color: Color32,
    raw_body: &str,
    nodes: &[BBCodeNode],
    rctx: &mut BBCodeRenderCtx<'_>,
) -> Option<BBCodeAction> {
    let prefix = if sender.is_empty() {
        None
    } else {
        Some((
            crate::chat::widgets::format_action_sender_prefix(sender, raw_body),
            sender_color,
        ))
    };
    render_bbcode_inner(
        ui,
        nodes,
        rctx,
        prefix.as_ref().map(|(p, c)| (p.as_str(), *c)),
        true,
        true,
    )
}

fn render_bbcode_inner(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    rctx: &mut BBCodeRenderCtx<'_>,
    action_prefix: Option<(&str, Color32)>,
    default_italic: bool,
    interactive: bool,
) -> Option<BBCodeAction> {
    let mut action = None;
    let mut spoiler_counter = 0usize;
    let mut atoms: Vec<SelectableAtom> = Vec::new();
    let has_eicon = contains_eicon(nodes);
    let lines = split_ast_lines(nodes);
    let mut base_style = TextStyleState::default();
    if default_italic {
        base_style.tags.italic = true;
    }

    let block_resp = ui.vertical(|ui| {
        if has_eicon {
            // Zero vertical spacing so multi-row [eicon] mosaics stitch seamlessly into one image
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        for (line_idx, line_nodes) in lines.iter().enumerate() {
            if line_idx > 0 {
                atoms.push(SelectableAtom::Newline);
            }
            let line_prefix = if line_idx == 0 { action_prefix } else { None };
            if line_nodes.is_empty() && line_prefix.is_none() {
                // Preserve intentional blank lines
                ui.add_space((rctx.base_font_size * 0.65).max(8.0));
                continue;
            }
            let icon_h = max_inline_icon_height(line_nodes);
            // Set interact_size.y BEFORE entering horizontal_wrapped so egui initializes
            // the row height upfront and vertically centers text BEFORE and AFTER an eicon identically.
            ui.scope(|ui| {
                if icon_h > 0.0 {
                    ui.spacing_mut().interact_size.y = icon_h;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if has_eicon {
                        ui.spacing_mut().item_spacing.y = 0.0;
                    }
                    render_nodes_with_prefix(
                        ui,
                        line_nodes,
                        base_style,
                        line_prefix,
                        rctx,
                        &mut spoiler_counter,
                        &mut atoms,
                        &mut action,
                        interactive,
                    );
                });
            });
        }
    });

    if interactive {
        finish_bbcode_selection(
            ui,
            rctx.scope_id,
            block_resp.response.rect,
            &atoms,
            rctx.palette,
        );
    }
    action
}

fn attach_bbcode_text_context_menu(
    resp: &egui::Response,
    scope_id: &str,
    span_bbcode: String,
    action: &mut Option<BBCodeAction>,
) {
    let resp_id = resp.id;
    resp.context_menu(|ui| {
        if let Some((lbl, cm)) =
            crate::unit_convert::get_rclick_length_measurement(ui.ctx(), resp_id)
        {
            if ui.button(format!("📏 Visualise \"{lbl}\"")).clicked() {
                *action = Some(BBCodeAction::VisualizeMeasurement {
                    label: lbl,
                    cm,
                    image_url: None,
                });
                ui.close_menu();
            }
            ui.separator();
        }
        if let Some(sel_bb) = active_selection_bbcode(ui.ctx(), scope_id) {
            if ui.button("📋 Copy Selection (BBCode)").clicked() {
                ui.ctx().copy_text(sel_bb);
                ui.close_menu();
            }
        }
        if let Some(full_bb) = crate::bbcode_select::cached_full_bbcode(ui.ctx(), scope_id) {
            if ui.button("📋 Copy Full BBCode").clicked() {
                ui.ctx().copy_text(full_bb);
                ui.close_menu();
            }
        } else if ui.button("📋 Copy (BBCode)").clicked() {
            ui.ctx().copy_text(span_bbcode.clone());
            ui.close_menu();
        }
    });
}

fn render_nodes(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    style: TextStyleState,
    rctx: &mut BBCodeRenderCtx<'_>,
    spoiler_counter: &mut usize,
    atoms: &mut Vec<SelectableAtom>,
    action: &mut Option<BBCodeAction>,
) {
    render_nodes_with_prefix(
        ui,
        nodes,
        style,
        None,
        rctx,
        spoiler_counter,
        atoms,
        action,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_nodes_with_prefix(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    style: TextStyleState,
    leading_prefix: Option<(&str, Color32)>,
    rctx: &mut BBCodeRenderCtx<'_>,
    spoiler_counter: &mut usize,
    atoms: &mut Vec<SelectableAtom>,
    action: &mut Option<BBCodeAction>,
    interactive: bool,
) {
    let mut items: Vec<InlineItem<'_>> = Vec::with_capacity(nodes.len() + 1);
    if let Some((prefix_text, prefix_col)) = leading_prefix {
        let mut pstyle = style;
        pstyle.tags.bold = true;
        pstyle.tags.italic = true;
        pstyle.override_color = Some(prefix_col);
        items.push(InlineItem::TextSpan {
            text: prefix_text,
            style: pstyle,
        });
    }
    flatten_inline_items(nodes, style, &mut items);

    let mut i = 0usize;
    while i < items.len() {
        match items[i] {
            InlineItem::TextSpan { .. } => {
                let mut run: Vec<(&str, TextStyleState)> = Vec::new();
                while let Some(InlineItem::TextSpan { text, style }) = items.get(i) {
                    run.push((*text, *style));
                    i += 1;
                }
                let lbl_resp = render_styled_text_run(
                    ui,
                    &run,
                    rctx.palette,
                    rctx.base_font_size,
                    atoms,
                    interactive,
                );
                if interactive {
                    let span_bb =
                        crate::bbcode_select::serialize_all_atoms(&atoms[atoms.len() - 1..]);
                    attach_bbcode_text_context_menu(&lbl_resp, rctx.scope_id, span_bb, action);
                }
            }
            InlineItem::Newline => {
                if interactive {
                    atoms.push(SelectableAtom::Newline);
                }
                ui.end_row();
                i += 1;
            }
            InlineItem::Widget { node, style } => {
                i += 1;
                render_widget_node(
                    ui,
                    node,
                    style,
                    rctx,
                    spoiler_counter,
                    atoms,
                    action,
                    interactive,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_widget_node(
    ui: &mut Ui,
    node: &BBCodeNode,
    style: TextStyleState,
    rctx: &mut BBCodeRenderCtx<'_>,
    spoiler_counter: &mut usize,
    atoms: &mut Vec<SelectableAtom>,
    action: &mut Option<BBCodeAction>,
    interactive: bool,
) {
    match node {
            BBCodeNode::Heading(c) => {
                ui.end_row();
                let mut s = style;
                s.tags.heading = true;
                s.scale *= 1.5;
                render_nodes(ui, c, s, rctx, spoiler_counter, atoms, action);
                ui.end_row();
            }
            BBCodeNode::Center(c) => {
                ui.end_row();
                let w = ui.available_width().max(40.0);
                let mut s = style;
                s.halign = egui::Align::Center;
                ui.allocate_ui_with_layout(
                    Vec2::new(w, 0.0),
                    egui::Layout::top_down(egui::Align::Center),
                    |ui| {
                        ui.set_width(w);
                        render_nodes(ui, c, s, rctx, spoiler_counter, atoms, action);
                    },
                );
                ui.end_row();
            }
            BBCodeNode::Right(c) => {
                ui.end_row();
                let w = ui.available_width().max(40.0);
                let mut s = style;
                s.halign = egui::Align::Max;
                ui.allocate_ui_with_layout(
                    Vec2::new(w, 0.0),
                    egui::Layout::top_down(egui::Align::Max),
                    |ui| {
                        ui.set_width(w);
                        render_nodes(ui, c, s, rctx, spoiler_counter, atoms, action);
                    },
                );
                ui.end_row();
            }
            BBCodeNode::Indent(c) => {
                ui.end_row();
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: 24,
                        right: 0,
                        top: 2,
                        bottom: 2,
                    })
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            render_nodes(ui, c, style, rctx, spoiler_counter, atoms, action);
                        });
                    });
                ui.end_row();
            }
            BBCodeNode::Quote(c) => {
                ui.end_row();
                let mut s = style;
                s.tags.quote = true;
                egui::Frame::new()
                    .fill(rctx.palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, rctx.palette.border))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .corner_radius(5.0)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            render_nodes(ui, c, s, rctx, spoiler_counter, atoms, action);
                        });
                    });
                ui.end_row();
            }
            BBCodeNode::Hr => {
                ui.end_row();
                let sep_resp = ui.separator();
                atoms.push(SelectableAtom::Atomic {
                    rect: sep_resp.rect,
                    bbcode: "[hr]".to_string(),
                });
                ui.end_row();
            }
            BBCodeNode::Collapse { title, children } => {
                ui.end_row();
                let cid = egui::Id::new(("bbcode_collapse_card", rctx.scope_id, *spoiler_counter));
                *spoiler_counter += 1;
                let mut is_open = ui.ctx().data(|d| d.get_temp::<bool>(cid).unwrap_or(false));
                let card_w = ui.available_width().max(180.0);

                // Noticeable bordered card for [collapse=Title]...[/collapse]
                let card_stroke = if is_open {
                    Stroke::new(1.2_f32, rctx.palette.accent)
                } else {
                    Stroke::new(1.0_f32, rctx.palette.border)
                };
                egui::Frame::new()
                    .fill(rctx.palette.panel_bg)
                    .stroke(card_stroke)
                    .corner_radius(7.0)
                    .inner_margin(egui::Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_width(card_w);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // Clickable card header strip
                            let (hdr_rect, hdr_resp) =
                                ui.allocate_exact_size(Vec2::new(card_w, 30.0), Sense::click());
                            let hdr_fill = if hdr_resp.hovered() {
                                rctx.palette.panel_bg
                            } else {
                                rctx.palette.sidebar_bg
                            };
                            let corner = if is_open {
                                egui::CornerRadius {
                                    nw: 7,
                                    ne: 7,
                                    sw: 0,
                                    se: 0,
                                }
                            } else {
                                egui::CornerRadius::same(7)
                            };
                            ui.painter().rect_filled(hdr_rect, corner, hdr_fill);

                            let chevron = if is_open { "▾" } else { "▸" };
                            let chev_galley = ui.painter().layout_no_wrap(
                                chevron.to_string(),
                                egui::FontId::proportional(14.0),
                                rctx.palette.accent_hover,
                            );
                            ui.painter().galley(
                                egui::pos2(
                                    hdr_rect.min.x + 10.0,
                                    hdr_rect.center().y - chev_galley.size().y * 0.5,
                                ),
                                chev_galley,
                                rctx.palette.accent_hover,
                            );

                            let title_text = if title.trim().is_empty() {
                                "Details".to_string()
                            } else {
                                title.clone()
                            };
                            let title_galley = ui.painter().layout(
                                title_text,
                                egui::FontId::new(
                                    rctx.base_font_size,
                                    crate::fonts::bold_font_family(),
                                ),
                                rctx.palette.text_primary,
                                (card_w - 34.0).max(80.0),
                            );
                            ui.painter().galley(
                                egui::pos2(
                                    hdr_rect.min.x + 26.0,
                                    hdr_rect.center().y - title_galley.size().y * 0.5,
                                ),
                                title_galley,
                                rctx.palette.text_primary,
                            );

                            if hdr_resp.clicked() {
                                is_open = !is_open;
                                ui.ctx().data_mut(|d| d.insert_temp(cid, is_open));
                            }

                            if is_open {
                                // Hairline divider between header and card body
                                ui.painter().line_segment(
                                    [
                                        egui::pos2(hdr_rect.min.x + 1.0, hdr_rect.max.y),
                                        egui::pos2(hdr_rect.max.x - 1.0, hdr_rect.max.y),
                                    ],
                                    Stroke::new(1.0_f32, rctx.palette.border),
                                );
                                egui::Frame::NONE
                                    .inner_margin(egui::Margin::symmetric(12, 8))
                                    .show(ui, |ui| {
                                        ui.set_width((card_w - 24.0).max(120.0));
                                        let sub_lines = split_ast_lines(children);
                                        let sub_has_eicon = contains_eicon(children);
                                        ui.vertical(|ui| {
                                            if sub_has_eicon {
                                                ui.spacing_mut().item_spacing.y = 0.0;
                                            }
                                            for (li, ln) in sub_lines.iter().enumerate() {
                                                if li > 0 {
                                                    atoms.push(SelectableAtom::Newline);
                                                }
                                                if ln.is_empty() {
                                                    ui.add_space(
                                                        (rctx.base_font_size * 0.65).max(8.0),
                                                    );
                                                    continue;
                                                }
                                                let ih = max_inline_icon_height(ln);
                                                ui.scope(|ui| {
                                                    if ih > 0.0 {
                                                        ui.spacing_mut().interact_size.y = ih;
                                                    }
                                                    ui.horizontal_wrapped(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 0.0;
                                                        if sub_has_eicon {
                                                            ui.spacing_mut().item_spacing.y = 0.0;
                                                        }
                                                        render_nodes(
                                                            ui,
                                                            ln,
                                                            style,
                                                            rctx,
                                                            spoiler_counter,
                                                            atoms,
                                                            action,
                                                        );
                                                    });
                                                });
                                            }
                                        });
                                    });
                            }
                        });
                    });
                ui.add_space(3.0);
                ui.end_row();
            }
            BBCodeNode::Spoiler(children) => {
                let sid = format!("{}:sp:{}", rctx.scope_id, *spoiler_counter);
                *spoiler_counter += 1;
                let revealed = rctx.revealed_spoilers.contains(&sid);
                if revealed {
                    let mut s = style;
                    s.tags.spoiler = true;
                    egui::Frame::new()
                        .fill(rctx.palette.panel_bg)
                        .inner_margin(egui::Margin::symmetric(4, 1))
                        .corner_radius(3.0)
                        .show(ui, |ui| {
                            render_nodes(ui, children, s, rctx, spoiler_counter, atoms, action);
                        });
                } else if !interactive {
                    ui.add(
                        egui::Label::new(
                            RichText::new("[spoiler]")
                                .small()
                                .color(rctx.palette.warning),
                        )
                        .selectable(false),
                    );
                } else {
                    let btn = ui.add(
                        egui::Button::new(
                            RichText::new(" [click to show spoiler] ")
                                .small()
                                .color(rctx.palette.warning),
                        )
                        .fill(rctx.palette.panel_bg),
                    );
                    if btn.clicked() {
                        rctx.revealed_spoilers.insert(sid);
                    }
                }
            }
            BBCodeNode::Url {
                href,
                label,
                domain,
            } => {
                let vis_link = crate::unit_convert::parse_visualiser_link_label(label);
                let text = format!("{label} [{domain}]");
                let link_color = if vis_link.is_some() {
                    Color32::from_rgb(0x4e, 0xc9, 0x9b)
                } else {
                    Color32::from_rgb(0x5c, 0xa8, 0xff)
                };
                if !interactive {
                    ui.add(
                        egui::Label::new(
                            RichText::new(text)
                                .size(rctx.base_font_size * style.scale)
                                .underline()
                                .color(link_color),
                        )
                        .selectable(false),
                    );
                    return;
                }
                let resp = ui.link(
                    RichText::new(text)
                        .size(rctx.base_font_size * style.scale)
                        .color(link_color),
                );
                atoms.push(SelectableAtom::Atomic {
                    rect: resp.rect,
                    bbcode: if label == href {
                        format!("[url]{href}[/url]")
                    } else {
                        format!("[url={href}]{label}[/url]")
                    },
                });
                if resp.clicked() {
                    if let Some((meas_label, cm, _)) = &vis_link {
                        *action = Some(BBCodeAction::VisualizeMeasurement {
                            label: meas_label.clone(),
                            cm: *cm,
                            image_url: Some(href.clone()),
                        });
                    } else {
                        *action = Some(BBCodeAction::OpenUrl(href.clone()));
                    }
                }
                crate::media_ui::attach_link_context_menu(&resp, href, action);
                if let Some((meas_label, _, converted)) = vis_link {
                    let palette = rctx.palette;
                    let show_img = rctx.hover_preview_links;
                    resp.on_hover_ui(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Click to open in Visualiser: {meas_label} ({converted})"
                            ))
                            .strong()
                            .color(palette.accent_hover),
                        );
                        if show_img {
                            render_hover_media_preview(ui, href, palette, rctx.images);
                        } else {
                            ui.label(RichText::new(href).small().color(palette.text_muted));
                        }
                    });
                } else if rctx.hover_preview_links {
                    let palette = rctx.palette;
                    resp.on_hover_ui(|ui| {
                        render_hover_media_preview(ui, href, palette, rctx.images);
                    });
                } else {
                    resp.on_hover_text(format!("{href}\nRight-click to copy link"));
                }
            }
            BBCodeNode::User(name) => {
                let ch = rctx.characters.get(&name.to_lowercase());
                let custom_col = rctx.images.effective_name_color_override(name);
                let color = if let Some(cc) = custom_col {
                    rctx.palette
                        .character_name_color(fchat_protocol::Gender::None, Some(cc), rctx.colorblind, true)
                } else {
                    match ch {
                        Some(c) => rctx.palette.gender_color(c.effective_gender(), rctx.colorblind),
                        None => rctx.palette.text_primary,
                    }
                };
                let custom_prefix: Option<String> = ui.ctx().data(|d| {
                    d.get_temp::<std::sync::Arc<std::collections::BTreeMap<String, String>>>(
                        egui::Id::new("global_char_prefixes"),
                    )
                    .and_then(|map| map.get(&name.to_lowercase()).cloned())
                });
                let base_name = crate::theme::format_character_display_name_with_prefix(
                    name,
                    false,
                    custom_prefix.as_deref(),
                );
                let display = if rctx.show_gender_markers {
                    if let Some(c) = ch {
                        format!("{} {}", gender_marker(c.effective_gender()), base_name)
                    } else {
                        base_name
                    }
                } else {
                    base_name
                };
                if !interactive {
                    ui.add(
                        egui::Label::new(
                            RichText::new(display)
                                .family(crate::fonts::bold_font_family())
                                .size(rctx.base_font_size)
                                .color(color),
                        )
                        .selectable(false),
                    );
                    return;
                }
                let resp = crate::chat::widgets::clickable_character_name(
                    ui,
                    &display,
                    color,
                    rctx.base_font_size,
                    style.tags.italic,
                    rctx.underline_users,
                );
                atoms.push(SelectableAtom::Atomic {
                    rect: resp.rect,
                    bbcode: format!("[user]{name}[/user]"),
                });
                check_character_hover(ui, &resp, name);
                if resp.clicked() {
                    *action = Some(BBCodeAction::LeftClickUser(name.clone()));
                } else if resp.secondary_clicked() {
                    *action = Some(BBCodeAction::RightClickUser(name.clone()));
                }
            }
            BBCodeNode::Channel { id, title } => {
                let label = format!(" #{title} ");
                if !interactive {
                    ui.add(
                        egui::Label::new(
                            RichText::new(label)
                                .size(rctx.base_font_size * 0.92)
                                .color(Color32::from_rgb(0x88, 0xc8, 0xff)),
                        )
                        .selectable(false),
                    );
                    return;
                }
                let resp = ui
                    .add(
                        egui::Button::new(
                            RichText::new(label)
                                .size(rctx.base_font_size * 0.92)
                                .color(Color32::from_rgb(0x88, 0xc8, 0xff)),
                        )
                        .fill(rctx.palette.panel_bg),
                    )
                    .on_hover_text(format!("Click to join channel {id}"));
                atoms.push(SelectableAtom::Atomic {
                    rect: resp.rect,
                    bbcode: if id.eq_ignore_ascii_case(title) {
                        format!("[channel]{id}[/channel]")
                    } else {
                        format!("[session={title}]{id}[/session]")
                    },
                });
                if resp.clicked() {
                    *action = Some(BBCodeAction::JoinChannel(id.clone()));
                }
            }
            BBCodeNode::Icon(name) => {
                if !interactive {
                    if let Some((tex, sz)) = rctx.images.get_or_load_avatar(ui.ctx(), name) {
                        add_avatar_image(ui, &tex, sz, 40.0, 4.0, Sense::empty());
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::empty());
                        ui.painter().rect_filled(rect, 4.0, rctx.palette.panel_bg);
                    }
                    return;
                }
                if let Some((tex, sz)) = rctx.images.get_or_load_avatar(ui.ctx(), name) {
                    let resp = add_avatar_image(ui, &tex, sz, 40.0, 4.0, Sense::click());
                    atoms.push(SelectableAtom::Atomic {
                        rect: resp.rect,
                        bbcode: format!("[icon]{name}[/icon]"),
                    });
                    check_character_hover(ui, &resp, name);
                    if resp.clicked() {
                        *action = Some(BBCodeAction::LeftClickUser(name.clone()));
                    } else if resp.secondary_clicked() {
                        *action = Some(BBCodeAction::RightClickUser(name.clone()));
                    }
                } else {
                    // Reserve exact 40x40 box while loading so the line height & wrap never jump when the icon arrives
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
                    ui.painter().rect_filled(rect, 4.0, rctx.palette.panel_bg);
                    let resp = resp.on_hover_text(format!("Loading [icon]{name}[/icon]"));
                    check_character_hover(ui, &resp, name);
                    if resp.clicked() {
                        *action = Some(BBCodeAction::LeftClickUser(name.clone()));
                    } else if resp.secondary_clicked() {
                        *action = Some(BBCodeAction::RightClickUser(name.clone()));
                    }
                    atoms.push(SelectableAtom::Atomic {
                        rect,
                        bbcode: format!("[icon]{name}[/icon]"),
                    });
                }
            }
            BBCodeNode::EIcon(name) => {
                let url = eicon_url(name, rctx.animated_eicons);
                if !interactive {
                    if let Some(tex) = rctx.images.get_or_load(ui.ctx(), &url) {
                        ui.add(
                            egui::Image::new((tex.id(), Vec2::splat(50.0)))
                                .corner_radius(0.0)
                                .sense(Sense::empty()),
                        );
                    } else {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(50.0), Sense::empty());
                        ui.painter().rect_filled(rect, 0.0, rctx.palette.panel_bg);
                    }
                    return;
                }
                let resp = if let Some(tex) = rctx.images.get_or_load(ui.ctx(), &url) {
                    ui.add(
                        egui::Image::new((tex.id(), Vec2::splat(50.0)))
                            .corner_radius(0.0)
                            .sense(Sense::click()),
                    )
                    .on_hover_text(format!(":{name}:\nRight-click to pin or copy"))
                } else {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(50.0), Sense::click());
                    ui.painter().rect_filled(rect, 0.0, rctx.palette.panel_bg);
                    resp.on_hover_text(format!("Loading :{name}:"))
                };
                atoms.push(SelectableAtom::Atomic {
                    rect: resp.rect,
                    bbcode: format!("[eicon]{name}[/eicon]"),
                });
                let is_char_pinned = rctx
                    .char_pinned_eicons
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(name));
                let is_global_pinned = rctx
                    .pinned_eicons
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(name));
                let scope_id = rctx.scope_id;
                resp.context_menu(|ui| {
                    let char_pin_label = if is_char_pinned {
                        format!("📌 Unpin {name} for this character")
                    } else {
                        format!("📌 Pin {name} for this character")
                    };
                    if ui.button(char_pin_label).clicked() {
                        *action = Some(BBCodeAction::TogglePinEIcon {
                            name: name.clone(),
                            global: false,
                        });
                        ui.close_menu();
                    }
                    let global_pin_label = if is_global_pinned {
                        format!("🌐 Unpin {name} for all characters")
                    } else {
                        format!("🌐 Pin {name} for all characters")
                    };
                    if ui.button(global_pin_label).clicked() {
                        *action = Some(BBCodeAction::TogglePinEIcon {
                            name: name.clone(),
                            global: true,
                        });
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button(format!("📋 Copy [eicon]{name}[/eicon]")).clicked() {
                        ui.ctx().copy_text(format!("[eicon]{name}[/eicon]"));
                        ui.close_menu();
                    }
                    if let Some(sel_bb) = active_selection_bbcode(ui.ctx(), scope_id) {
                        ui.separator();
                        if ui.button("📋 Copy Selection (BBCode)").clicked() {
                            ui.ctx().copy_text(sel_bb);
                            ui.close_menu();
                        }
                    }
                });
            }
            BBCodeNode::InlineImage { id, alt } => {
                if let Some(inl) = rctx.inlines.and_then(|map| map.get(id)) {
                    let url = inline_image_url(&inl.hash, &inl.extension);
                    ui.end_row();
                    match rctx.images.get_or_load_media(ui.ctx(), &url) {
                        MediaStatus::Ready { texture, size, .. } => {
                            let max_w = (ui.available_width() - 16.0).clamp(160.0, 720.0);
                            let disp = fit_media_size(size, max_w, 560.0);
                            let hover = if alt.is_empty() {
                                url.clone()
                            } else {
                                format!("{alt}\n{url}")
                            };
                            let resp = ui
                                .add(
                                    egui::Image::new((texture.id(), disp))
                                        .corner_radius(4.0)
                                        .sense(Sense::click()),
                                )
                                .on_hover_text(format!(
                                    "{hover}\nClick to expand • Right-click to copy link"
                                ));
                            if resp.clicked() {
                                *action = Some(BBCodeAction::OpenMediaLightbox(url.clone()));
                            }
                            resp.context_menu(|ui| {
                                if ui.button("📋 Copy Image Link").clicked() {
                                    ui.ctx().copy_text(url.clone());
                                    ui.close_menu();
                                }
                                if ui.button("🔍 View Full Size").clicked() {
                                    *action = Some(BBCodeAction::OpenMediaLightbox(url.clone()));
                                    ui.close_menu();
                                }
                                if ui.button("🌐 Open in Browser").clicked() {
                                    *action = Some(BBCodeAction::OpenUrl(url.clone()));
                                    ui.close_menu();
                                }
                            });
                        }
                        MediaStatus::Loading => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                let lbl = if alt.is_empty() {
                                    format!("Loading inline image #{id}...")
                                } else {
                                    format!("Loading image '{alt}'...")
                                };
                                ui.label(RichText::new(lbl).small().color(rctx.palette.text_muted));
                            });
                        }
                        MediaStatus::NotMedia => {
                            let lbl = if alt.is_empty() {
                                format!("[Inline image #{id}]")
                            } else {
                                format!("[Image: {alt}]")
                            };
                            if ui.link(lbl).on_hover_text(&url).clicked() {
                                *action = Some(BBCodeAction::OpenUrl(url));
                            }
                        }
                    }
                    ui.end_row();
                }
            }
            _ => {}
    }
}
