use crate::media::{
    add_avatar_image, fit_media_size, looks_like_media_url, ImageCache, MediaStatus,
};
use crate::theme::{gender_marker, ThemePalette};
use egui::{Color32, RichText, Sense, Stroke, Ui, Vec2};
use fchat_bbcode::{BBCodeColor, BBCodeNode};
use fchat_protocol::{eicon_url, inline_image_url, Character, ProfileInlineImage};
use fchat_storage::ColorblindMode;
use std::collections::{HashMap, HashSet};

const HOVERED_CHAR_KEY: &str = "fchat_rs_hovered_character_card";

/// Clear the hovered character for the current frame.
pub fn clear_hovered_character(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(HOVERED_CHAR_KEY), None::<String>));
}

/// Mark a character name as hovered so the top-left character preview card displays them.
pub fn mark_hovered_character(ctx: &egui::Context, name: &str) {
    if !name.is_empty() {
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new(HOVERED_CHAR_KEY), Some(name.to_string()));
        });
    }
}

/// Read the character currently hovered this frame (if any).
pub fn get_hovered_character(ctx: &egui::Context) -> Option<String> {
    ctx.data(|d| d.get_temp::<Option<String>>(egui::Id::new(HOVERED_CHAR_KEY)))
        .flatten()
}

#[derive(Debug, Clone)]
pub enum BBCodeAction {
    LeftClickUser(String),
    RightClickUser(String),
    JoinChannel(String),
    OpenUrl(String),
}

#[derive(Debug, Clone, Copy)]
struct TextStyleState {
    bold: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    color: Option<BBCodeColor>,
    scale: f32,
}

impl Default for TextStyleState {
    fn default() -> Self {
        Self {
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            color: None,
            scale: 1.0,
        }
    }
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
            | BBCodeNode::Spoiler(c)
            | BBCodeNode::Color { children: c, .. }
            | BBCodeNode::Collapse { children: c, .. } => collect_urls(c, out, seen),
            _ => {}
        }
    }
}

/// Render inline embedded image & video cards below a DM message.
pub fn render_dm_media_embeds(
    ui: &mut Ui,
    urls: &[String],
    scope_id: &str,
    palette: &ThemePalette,
    images: &mut ImageCache,
    collapsed_embeds: &mut HashSet<String>,
) -> Option<BBCodeAction> {
    let mut action = None;
    for (idx, href) in urls.iter().enumerate() {
        let embed_key = format!("{scope_id}:emb:{idx}");
        if collapsed_embeds.contains(&embed_key) {
            if ui
                .small_button(RichText::new(format!("▶ Show embed ({})", short_url_label(href))).color(palette.text_muted))
                .clicked()
            {
                collapsed_embeds.remove(&embed_key);
            }
            continue;
        }

        match images.get_or_load_media(ui.ctx(), href) {
            MediaStatus::NotMedia => {}
            MediaStatus::Loading => {
                if looks_like_media_url(href) {
                    egui::Frame::new()
                        .fill(palette.panel_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(8, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(
                                    RichText::new(format!("Loading media preview ({})...", short_url_label(href)))
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                        });
                }
            }
            MediaStatus::Ready {
                texture,
                size,
                is_video,
            } => {
                let disp = fit_media_size(size, 380.0, 280.0);
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let badge = if is_video { "▶ VIDEO" } else { "🖼 IMAGE" };
                            ui.label(
                                RichText::new(format!("{badge}  {}×{}", size[0], size[1]))
                                    .small()
                                    .color(if is_video { palette.warning } else { palette.text_muted }),
                            );
                            if ui.small_button("Open").on_hover_text(href).clicked() {
                                action = Some(BBCodeAction::OpenUrl(href.clone()));
                            }
                            if ui.small_button("Hide").clicked() {
                                collapsed_embeds.insert(embed_key.clone());
                            }
                        });
                        let resp = ui
                            .add(
                                egui::Image::new((texture.id(), disp))
                                    .corner_radius(4.0)
                                    .sense(Sense::click()),
                            )
                            .on_hover_text(if is_video {
                                format!("Click to open full video in browser\n{href}")
                            } else {
                                format!("Click to open full image in browser\n{href}")
                            });
                        if resp.clicked() {
                            action = Some(BBCodeAction::OpenUrl(href.clone()));
                        }
                    });
            }
        }
    }
    action
}

/// Render a hover media preview widget inside an `on_hover_ui` tooltip.
pub fn render_hover_media_preview(
    ui: &mut Ui,
    href: &str,
    palette: &ThemePalette,
    images: &mut ImageCache,
) {
    match images.get_or_load_media(ui.ctx(), href) {
        MediaStatus::Ready {
            texture,
            size,
            is_video,
        } => {
            let disp = fit_media_size(size, 360.0, 280.0);
            if is_video {
                ui.label(
                    RichText::new(format!("▶ VIDEO PREVIEW ({}×{})", size[0], size[1]))
                        .small()
                        .strong()
                        .color(palette.warning),
                );
            }
            ui.add(egui::Image::new((texture.id(), disp)).corner_radius(4.0));
            ui.label(RichText::new(short_url_label(href)).small().color(palette.text_muted));
        }
        MediaStatus::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Loading preview...").small().color(palette.text_muted));
            });
            ui.label(RichText::new(href).small().color(palette.text_muted));
        }
        MediaStatus::NotMedia => {
            ui.label(RichText::new(href).small().color(palette.text_primary));
        }
    }
}

fn short_url_label(url: &str) -> String {
    if url.len() <= 54 {
        url.to_string()
    } else {
        format!("{}…", &url[..53])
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

/// Render parsed BBCode AST inline with wrapping, clickable users/channels/URLs, spoilers, and eicons/avatars.
pub fn render_bbcode(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    rctx: &mut BBCodeRenderCtx<'_>,
) -> Option<BBCodeAction> {
    let mut action = None;
    let mut spoiler_counter = 0usize;
    let has_eicon = contains_eicon(nodes);
    let lines = split_ast_lines(nodes);

    ui.vertical(|ui| {
        if has_eicon {
            // Zero vertical spacing so multi-row [eicon] mosaics stitch seamlessly into one image
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        for line_nodes in &lines {
            if line_nodes.is_empty() {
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
                    render_nodes(
                        ui,
                        line_nodes,
                        TextStyleState::default(),
                        rctx,
                        &mut spoiler_counter,
                        &mut action,
                    );
                });
            });
        }
    });
    action
}

fn apply_style(
    text: &str,
    style: TextStyleState,
    palette: &ThemePalette,
    base_size: f32,
) -> RichText {
    let mut rt = RichText::new(text).size((base_size * style.scale).max(9.0));
    if style.bold {
        rt = rt.family(crate::fonts::bold_font_family());
    }
    if style.italic {
        rt = rt.italics();
    }
    if style.underline {
        rt = rt.underline();
    }
    if style.strikethrough {
        rt = rt.strikethrough();
    }
    if let Some(c) = style.color {
        let (r, g, b) = c.rgb(palette.dark);
        rt = rt.color(Color32::from_rgb(r, g, b));
    }
    rt
}

fn render_nodes(
    ui: &mut Ui,
    nodes: &[BBCodeNode],
    style: TextStyleState,
    rctx: &mut BBCodeRenderCtx<'_>,
    spoiler_counter: &mut usize,
    action: &mut Option<BBCodeAction>,
) {
    for node in nodes {
        match node {
            BBCodeNode::Text(s) => {
                let mut parts = s.split('\n').peekable();
                while let Some(raw_part) = parts.next() {
                    let part = raw_part.trim_end_matches('\r');
                    if !part.is_empty() {
                        ui.label(apply_style(part, style, rctx.palette, rctx.base_font_size));
                    }
                    if parts.peek().is_some() {
                        ui.end_row();
                    }
                }
            }
            BBCodeNode::Bold(c) => {
                let mut s = style;
                s.bold = true;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Italic(c) => {
                let mut s = style;
                s.italic = true;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Underline(c) => {
                let mut s = style;
                s.underline = true;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Strikethrough(c) => {
                let mut s = style;
                s.strikethrough = true;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Sub(c) | BBCodeNode::Sup(c) | BBCodeNode::Small(c) => {
                let mut s = style;
                s.scale *= 0.8;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Big(c) => {
                let mut s = style;
                s.scale *= 1.25;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Heading(c) => {
                ui.end_row();
                let mut s = style;
                s.bold = true;
                s.scale *= 1.3;
                render_nodes(ui, c, s, rctx, spoiler_counter, action);
                ui.end_row();
            }
            BBCodeNode::Quote(c) => {
                ui.end_row();
                egui::Frame::new()
                    .fill(rctx.palette.panel_bg)
                    .inner_margin(egui::Margin::symmetric(8, 4))
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        render_nodes(ui, c, style, rctx, spoiler_counter, action);
                    });
                ui.end_row();
            }
            BBCodeNode::Hr => {
                ui.end_row();
                ui.separator();
                ui.end_row();
            }
            BBCodeNode::Collapse { title, children } => {
                ui.end_row();
                let cid = format!("{}:col:{}", rctx.scope_id, *spoiler_counter);
                *spoiler_counter += 1;
                egui::CollapsingHeader::new(title)
                    .id_salt(cid)
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            render_nodes(ui, children, style, rctx, spoiler_counter, action);
                        });
                    });
                ui.end_row();
            }
            BBCodeNode::Color { color, children } => {
                let mut s = style;
                s.color = Some(*color);
                render_nodes(ui, children, s, rctx, spoiler_counter, action);
            }
            BBCodeNode::Spoiler(children) => {
                let sid = format!("{}:sp:{}", rctx.scope_id, *spoiler_counter);
                *spoiler_counter += 1;
                let revealed = rctx.revealed_spoilers.contains(&sid);
                if revealed {
                    egui::Frame::new()
                        .fill(rctx.palette.panel_bg)
                        .inner_margin(egui::Margin::symmetric(4, 1))
                        .corner_radius(3.0)
                        .show(ui, |ui| {
                            render_nodes(ui, children, style, rctx, spoiler_counter, action);
                        });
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
                let text = format!("{label} [{domain}]");
                let resp = ui.link(
                    RichText::new(text)
                        .size(rctx.base_font_size * style.scale)
                        .color(Color32::from_rgb(0x5c, 0xa8, 0xff)),
                );
                if resp.clicked() {
                    *action = Some(BBCodeAction::OpenUrl(href.clone()));
                }
                if rctx.hover_preview_links {
                    let palette = rctx.palette;
                    resp.on_hover_ui(|ui| {
                        render_hover_media_preview(ui, href, palette, rctx.images);
                    });
                } else {
                    resp.on_hover_text(href);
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
                let display = if rctx.show_gender_markers {
                    if let Some(c) = ch {
                        format!("{} {}", gender_marker(c.effective_gender()), name)
                    } else {
                        name.clone()
                    }
                } else {
                    name.clone()
                };
                let mut rt = RichText::new(display)
                    .family(crate::fonts::bold_font_family())
                    .size(rctx.base_font_size)
                    .color(color);
                if rctx.underline_users {
                    rt = rt.underline();
                }
                let resp = ui.add(egui::Label::new(rt).sense(Sense::click()));
                if resp.hovered() {
                    mark_hovered_character(ui.ctx(), name);
                }
                if resp.clicked() {
                    *action = Some(BBCodeAction::LeftClickUser(name.clone()));
                } else if resp.secondary_clicked() {
                    *action = Some(BBCodeAction::RightClickUser(name.clone()));
                }
            }
            BBCodeNode::Channel { id, title } => {
                let label = format!(" #{title} ");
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
                if resp.clicked() {
                    *action = Some(BBCodeAction::JoinChannel(id.clone()));
                }
            }
            BBCodeNode::Icon(name) => {
                if let Some((tex, sz)) = rctx.images.get_or_load_avatar(ui.ctx(), name) {
                    let resp = add_avatar_image(ui, &tex, sz, 40.0, 4.0, Sense::click());
                    if resp.hovered() {
                        mark_hovered_character(ui.ctx(), name);
                    }
                    if resp.clicked() {
                        *action = Some(BBCodeAction::LeftClickUser(name.clone()));
                    } else if resp.secondary_clicked() {
                        *action = Some(BBCodeAction::RightClickUser(name.clone()));
                    }
                } else {
                    ui.label(
                        RichText::new(format!("[icon:{name}]"))
                            .small()
                            .color(rctx.palette.text_muted),
                    );
                }
            }
            BBCodeNode::EIcon(name) => {
                let url = eicon_url(name, rctx.animated_eicons);
                if let Some(tex) = rctx.images.get_or_load(ui.ctx(), &url) {
                    ui.add(egui::Image::new((tex.id(), Vec2::splat(50.0))).corner_radius(0.0))
                        .on_hover_text(format!(":{name}:"));
                } else {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(50.0), Sense::hover());
                    ui.painter().rect_filled(rect, 0.0, rctx.palette.panel_bg);
                    resp.on_hover_text(format!("Loading :{name}:"));
                }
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
                                .on_hover_text(hover);
                            if resp.clicked() {
                                *action = Some(BBCodeAction::OpenUrl(url));
                            }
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
        }
    }
}
