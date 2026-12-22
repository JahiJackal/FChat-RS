use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BBCodeColor {
    Red,
    Blue,
    White,
    Yellow,
    Pink,
    Gray,
    Green,
    Orange,
    Purple,
    Black,
    Brown,
    Cyan,
}

impl BBCodeColor {
    pub const ALL: [BBCodeColor; 12] = [
        BBCodeColor::Red,
        BBCodeColor::Orange,
        BBCodeColor::Yellow,
        BBCodeColor::Green,
        BBCodeColor::Cyan,
        BBCodeColor::Blue,
        BBCodeColor::Purple,
        BBCodeColor::Pink,
        BBCodeColor::Brown,
        BBCodeColor::White,
        BBCodeColor::Gray,
        BBCodeColor::Black,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "red" => Some(Self::Red),
            "blue" => Some(Self::Blue),
            "white" => Some(Self::White),
            "yellow" => Some(Self::Yellow),
            "pink" => Some(Self::Pink),
            "gray" => Some(Self::Gray),
            "green" => Some(Self::Green),
            "orange" => Some(Self::Orange),
            "purple" => Some(Self::Purple),
            "black" => Some(Self::Black),
            "brown" => Some(Self::Brown),
            "cyan" => Some(Self::Cyan),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Blue => "blue",
            Self::White => "white",
            Self::Yellow => "yellow",
            Self::Pink => "pink",
            Self::Gray => "gray",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Purple => "purple",
            Self::Black => "black",
            Self::Brown => "brown",
            Self::Cyan => "cyan",
        }
    }

    /// RGB colors matching Horizon's `_flist_derived.scss` & `_default_derived.scss`.
    pub fn rgb(&self, dark_theme: bool) -> (u8, u8, u8) {
        match self {
            Self::Red => (0xff, 0x33, 0x33),
            Self::Blue => (0x33, 0x88, 0xff),
            Self::White => {
                if dark_theme {
                    (0xff, 0xff, 0xff)
                } else {
                    (0x44, 0x44, 0x44)
                }
            }
            Self::Yellow => (0xff, 0xe8, 0x33),
            Self::Pink => (0xff, 0x99, 0xcc),
            Self::Gray => (0x9e, 0x9e, 0xbe),
            Self::Green => (0x33, 0xdd, 0x55),
            Self::Orange => (0xff, 0x77, 0x22),
            Self::Purple => (0xaa, 0x55, 0xff),
            Self::Black => {
                if dark_theme {
                    (0x78, 0x78, 0x96)
                } else {
                    (0x11, 0x11, 0x11)
                }
            }
            Self::Brown => (0xb5, 0x88, 0x52),
            Self::Cyan => (0x33, 0xee, 0xff),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BBCodeNode {
    Text(String),
    Bold(Vec<BBCodeNode>),
    Italic(Vec<BBCodeNode>),
    Underline(Vec<BBCodeNode>),
    Strikethrough(Vec<BBCodeNode>),
    Sub(Vec<BBCodeNode>),
    Sup(Vec<BBCodeNode>),
    Big(Vec<BBCodeNode>),
    Small(Vec<BBCodeNode>),
    Heading(Vec<BBCodeNode>),
    Quote(Vec<BBCodeNode>),
    Center(Vec<BBCodeNode>),
    Right(Vec<BBCodeNode>),
    Indent(Vec<BBCodeNode>),
    Hr,
    Collapse {
        title: String,
        children: Vec<BBCodeNode>,
    },
    Color {
        color: BBCodeColor,
        children: Vec<BBCodeNode>,
    },
    Spoiler(Vec<BBCodeNode>),
    Url {
        href: String,
        label: String,
        domain: String,
    },
    User(String),
    Icon(String),
    EIcon(String),
    InlineImage {
        id: String,
        alt: String,
    },
    Channel {
        id: String,
        title: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParserMode {
    Chat,
    Standard,
}

#[derive(Debug, Clone)]
pub struct BBCodeParser {
    pub mode: ParserMode,
    pub make_links_clickable: bool,
    pub disallowed_tags: HashSet<String>,
}

impl Default for BBCodeParser {
    fn default() -> Self {
        Self::chat()
    }
}

impl BBCodeParser {
    pub fn chat() -> Self {
        Self {
            mode: ParserMode::Chat,
            make_links_clickable: true,
            disallowed_tags: HashSet::new(),
        }
    }

    pub fn standard() -> Self {
        Self {
            mode: ParserMode::Standard,
            make_links_clickable: true,
            disallowed_tags: HashSet::new(),
        }
    }

    pub fn with_disallowed(mut self, tags: impl IntoIterator<Item = String>) -> Self {
        self.disallowed_tags = tags.into_iter().map(|t| t.to_lowercase()).collect();
        self
    }

    pub fn parse(&self, input: &str) -> Vec<BBCodeNode> {
        if input.is_empty() {
            return Vec::new();
        }
        let preprocessed = if self.make_links_clickable {
            autolink_urls(input)
        } else {
            input.to_string()
        };
        let (nodes, _) = self.parse_inner(&preprocessed, 0, None, None, 0);
        coalesce_text(nodes)
    }

    fn is_tag_supported(&self, tag: &str) -> bool {
        if self.disallowed_tags.contains(tag) {
            return false;
        }
        match tag {
            "b" | "i" | "u" | "s" | "sub" | "sup" | "color" | "noparse" | "spoiler" | "url"
            | "user" | "icon" | "eicon" | "channel" | "session" => true,
            "hr" | "quote" | "heading" | "big" | "small" | "collapse" | "left" | "right"
            | "center" | "justify" | "indent" | "img" => self.mode == ParserMode::Standard,
            _ => false,
        }
    }

    fn is_text_only_tag(tag: &str) -> bool {
        matches!(
            tag,
            "noparse" | "url" | "user" | "icon" | "eicon" | "channel" | "session" | "img"
        )
    }

    fn is_self_closing(tag: &str) -> bool {
        tag == "hr"
    }

    fn child_restriction(tag: &str) -> Option<&'static [&'static str]> {
        match tag {
            "sub" | "sup" => Some(&["b", "i", "u", "s", "color"]),
            "big" | "small" => Some(&[
                "url", "i", "u", "b", "color", "s", "hr", "eicon", "icon", "user", "sup", "sub",
            ]),
            _ => None,
        }
    }

    fn parse_inner(
        &self,
        input: &str,
        start: usize,
        closing_tag: Option<&str>,
        allowed_filter: Option<&[&str]>,
        depth: usize,
    ) -> (Vec<BBCodeNode>, usize) {
        let mut nodes = Vec::new();
        let mut pos = start;
        let bytes = input.as_bytes();
        let len = bytes.len();

        while pos < len {
            let Some(rel_open) = input[pos..].find('[') else {
                nodes.push(BBCodeNode::Text(input[pos..].to_string()));
                return (nodes, len);
            };
            let open_idx = pos + rel_open;
            if open_idx > pos {
                nodes.push(BBCodeNode::Text(input[pos..open_idx].to_string()));
            }

            // Find matching ']'
            let Some(rel_close) = input[open_idx + 1..].find(']') else {
                nodes.push(BBCodeNode::Text(input[open_idx..].to_string()));
                return (nodes, len);
            };
            let close_idx = open_idx + 1 + rel_close;
            let raw_tag = &input[open_idx + 1..close_idx];

            // Closing tag `[/tag]`
            if let Some(end_name) = raw_tag.strip_prefix('/') {
                let end_lower = end_name.trim().to_lowercase();
                if let Some(expected) = closing_tag {
                    if end_lower == expected {
                        return (nodes, close_idx + 1);
                    }
                }
                nodes.push(BBCodeNode::Text(input[open_idx..=close_idx].to_string()));
                pos = close_idx + 1;
                continue;
            }

            // Opening tag `[name]` or `[name=param]`
            let (tag_name_raw, param) = match raw_tag.find('=') {
                Some(eq) => (&raw_tag[..eq], Some(&raw_tag[eq + 1..])),
                None => (raw_tag, None),
            };
            let tag_name = tag_name_raw.trim().to_lowercase();

            let allowed = self.is_tag_supported(&tag_name)
                && depth < 100
                && allowed_filter
                    .map(|list| list.contains(&tag_name.as_str()))
                    .unwrap_or(true);

            if !allowed {
                nodes.push(BBCodeNode::Text(input[open_idx..=close_idx].to_string()));
                pos = close_idx + 1;
                continue;
            }

            // Self-closing tag `[hr]`
            if Self::is_self_closing(&tag_name) {
                nodes.push(BBCodeNode::Hr);
                pos = close_idx + 1;
                continue;
            }

            // Raw-text tags (`noparse`, `url`, `user`, `icon`, `eicon`, `channel`, `session`)
            if Self::is_text_only_tag(&tag_name) {
                let close_needle = format!("[/{tag_name}]");
                let after_open = close_idx + 1;
                let end_match = find_ascii_case_insensitive(&input[after_open..], &close_needle);
                let (inner_raw, next_pos) = match end_match {
                    Some(rel) => (
                        &input[after_open..after_open + rel],
                        after_open + rel + close_needle.len(),
                    ),
                    None => (&input[after_open..], len),
                };

                if let Some(node) = build_text_tag(&tag_name, param, inner_raw) {
                    nodes.push(node);
                } else if !inner_raw.is_empty() {
                    // Tag could not be rendered (e.g. invalid URL/image param): hide the tags and show inner text
                    nodes.push(BBCodeNode::Text(inner_raw.to_string()));
                }
                pos = next_pos;
                continue;
            }

            // Container tags
            let next_filter = Self::child_restriction(&tag_name).or(allowed_filter);
            let (children, next_pos) =
                self.parse_inner(input, close_idx + 1, Some(&tag_name), next_filter, depth + 1);

            let node = match tag_name.as_str() {
                "b" => BBCodeNode::Bold(children),
                "i" => BBCodeNode::Italic(children),
                "u" => BBCodeNode::Underline(children),
                "s" => BBCodeNode::Strikethrough(children),
                "sub" => BBCodeNode::Sub(children),
                "sup" => BBCodeNode::Sup(children),
                "big" => BBCodeNode::Big(children),
                "small" => BBCodeNode::Small(children),
                "heading" => BBCodeNode::Heading(children),
                "quote" => BBCodeNode::Quote(children),
                "spoiler" => BBCodeNode::Spoiler(children),
                "collapse" => BBCodeNode::Collapse {
                    title: param.unwrap_or("Details").trim().to_string(),
                    children,
                },
                "color" => {
                    if let Some(color) = param.and_then(|p| BBCodeColor::parse(p.trim())) {
                        BBCodeNode::Color { color, children }
                    } else {
                        // Unaccepted color (e.g. hex `#D6E4EF`): hide the BBCode tags and render children plainly
                        nodes.extend(children);
                        pos = next_pos;
                        continue;
                    }
                }
                "center" => BBCodeNode::Center(children),
                "right" => BBCodeNode::Right(children),
                "indent" => BBCodeNode::Indent(children),
                // Left/justify alignment tags in Standard mode render their children cleanly
                "left" | "justify" => {
                    nodes.extend(children);
                    pos = next_pos;
                    continue;
                }
                _ => {
                    nodes.extend(children);
                    pos = next_pos;
                    continue;
                }
            };
            nodes.push(node);
            pos = next_pos;
        }

        (nodes, len)
    }
}

fn find_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    'outer: for i in 0..=h.len() - n.len() {
        for j in 0..n.len() {
            if h[i + j].to_ascii_lowercase() != n[j] {
                continue 'outer;
            }
        }
        return Some(i);
    }
    None
}

fn is_valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ' ')
}

fn url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"^((?:https?|ftps?|irc)://[^\s/$.?#"']+\.[^\s"]+)$"#).expect("valid url regex")
    })
}

fn find_url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(\[url[=\]]\s*)?((?:https?|ftps?|irc)://[^\s/$.?#"']+\.[^\s"\[\]]+)"#)
            .expect("valid find url regex")
    })
}

fn build_text_tag(tag: &str, param: Option<&str>, content: &str) -> Option<BBCodeNode> {
    match tag {
        "noparse" => Some(BBCodeNode::Text(content.to_string())),
        "user" => {
            let clean = content.replace(['\r', '\n'], "").trim().to_string();
            if is_valid_name(&clean) {
                Some(BBCodeNode::User(clean))
            } else {
                None
            }
        }
        "icon" => {
            let clean = content.replace(['\r', '\n'], "").trim().to_string();
            if is_valid_name(&clean) {
                Some(BBCodeNode::Icon(clean))
            } else {
                None
            }
        }
        "eicon" => {
            let clean = content.replace(['\r', '\n'], "").trim().to_string();
            if is_valid_name(&clean) {
                Some(BBCodeNode::EIcon(clean))
            } else {
                None
            }
        }
        "channel" => {
            let clean = content.trim().to_string();
            if clean.is_empty() {
                None
            } else {
                Some(BBCodeNode::Channel {
                    id: clean.clone(),
                    title: clean,
                })
            }
        }
        "session" => {
            let id = content.trim().to_string();
            let title = param.unwrap_or(content).trim().to_string();
            if id.is_empty() {
                None
            } else {
                Some(BBCodeNode::Channel { id, title })
            }
        }
        "img" => {
            let id = param.unwrap_or("").trim();
            if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) {
                Some(BBCodeNode::InlineImage {
                    id: id.to_string(),
                    alt: content.trim().to_string(),
                })
            } else {
                None
            }
        }
        "url" => {
            let (raw_url, label) = match param {
                Some(p) if !p.trim().is_empty() => (p.trim(), content.trim()),
                _ => (content.trim(), content.trim()),
            };
            let mut href = raw_url.replace(' ', "%20");
            if href.to_ascii_lowercase().starts_with("www.") {
                href = format!("https://{href}");
            }
            if !url_regex().is_match(&href) {
                return Some(BBCodeNode::Text(format!("[BAD URL] {raw_url}")));
            }
            let domain = extract_domain(&href);
            let display_label = if label.is_empty() {
                href.clone()
            } else {
                label.to_string()
            };
            Some(BBCodeNode::Url {
                href,
                label: display_label,
                domain,
            })
        }
        _ => None,
    }
}

fn extract_domain(url: &str) -> String {
    let after_scheme = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(url);
    let host = after_scheme.split('/').next().unwrap_or(after_scheme);
    let host_no_port = host.split(':').next().unwrap_or(host);
    host_no_port.to_string()
}

/// Pre-pass matching Horizon's `CoreBBCodeParser.parseEverything`: wraps bare URLs in `[url]...[/url]`
/// while skipping segments inside `[noparse]...[/noparse]`.
fn autolink_urls(input: &str) -> String {
    if !input.contains("://") {
        return input.to_string();
    }
    let mut result = String::with_capacity(input.len() + 16);
    let mut pos = 0;
    while pos < input.len() {
        if let Some(rel) = find_ascii_case_insensitive(&input[pos..], "[noparse]") {
            let segment = &input[pos..pos + rel];
            result.push_str(&autolink_segment(segment));
            let np_start = pos + rel;
            let after_open = np_start + "[noparse]".len();
            if let Some(end_rel) = find_ascii_case_insensitive(&input[after_open..], "[/noparse]") {
                let np_end = after_open + end_rel + "[/noparse]".len();
                result.push_str(&input[np_start..np_end]);
                pos = np_end;
            } else {
                result.push_str(&input[np_start..]);
                return result;
            }
        } else {
            result.push_str(&autolink_segment(&input[pos..]));
            break;
        }
    }
    result
}

fn autolink_segment(seg: &str) -> String {
    find_url_regex()
        .replace_all(seg, |caps: &regex::Captures| {
            if caps.get(1).is_some() {
                caps[0].to_string()
            } else {
                format!("[url]{}[/url]", &caps[2])
            }
        })
        .into_owned()
}

fn coalesce_text(nodes: Vec<BBCodeNode>) -> Vec<BBCodeNode> {
    let mut out: Vec<BBCodeNode> = Vec::with_capacity(nodes.len());
    for node in nodes {
        let node = match node {
            BBCodeNode::Bold(c) => BBCodeNode::Bold(coalesce_text(c)),
            BBCodeNode::Italic(c) => BBCodeNode::Italic(coalesce_text(c)),
            BBCodeNode::Underline(c) => BBCodeNode::Underline(coalesce_text(c)),
            BBCodeNode::Strikethrough(c) => BBCodeNode::Strikethrough(coalesce_text(c)),
            BBCodeNode::Sub(c) => BBCodeNode::Sub(coalesce_text(c)),
            BBCodeNode::Sup(c) => BBCodeNode::Sup(coalesce_text(c)),
            BBCodeNode::Big(c) => BBCodeNode::Big(coalesce_text(c)),
            BBCodeNode::Small(c) => BBCodeNode::Small(coalesce_text(c)),
            BBCodeNode::Heading(c) => BBCodeNode::Heading(coalesce_text(c)),
            BBCodeNode::Quote(c) => BBCodeNode::Quote(coalesce_text(c)),
            BBCodeNode::Center(c) => BBCodeNode::Center(coalesce_text(c)),
            BBCodeNode::Right(c) => BBCodeNode::Right(coalesce_text(c)),
            BBCodeNode::Indent(c) => BBCodeNode::Indent(coalesce_text(c)),
            BBCodeNode::Spoiler(c) => BBCodeNode::Spoiler(coalesce_text(c)),
            BBCodeNode::Color { color, children } => BBCodeNode::Color {
                color,
                children: coalesce_text(children),
            },
            BBCodeNode::Collapse { title, children } => BBCodeNode::Collapse {
                title,
                children: coalesce_text(children),
            },
            other => other,
        };
        match (out.last_mut(), node) {
            (Some(BBCodeNode::Text(prev)), BBCodeNode::Text(next)) => prev.push_str(&next),
            (_, n) => out.push(n),
        }
    }
    out
}

/// Strip BBCode for desktop notifications / plain-text previews (matches Horizon's `electron/notifications.ts`).
pub fn strip_bbcode_for_notification(input: &str) -> String {
    static RE_SPOILER: OnceLock<Regex> = OnceLock::new();
    static RE_EICON: OnceLock<Regex> = OnceLock::new();
    static RE_URL_PARAM: OnceLock<Regex> = OnceLock::new();
    static RE_TAGS: OnceLock<Regex> = OnceLock::new();

    let s = RE_SPOILER
        .get_or_init(|| Regex::new(r"(?is)\[spoiler\].*?\[/spoiler\]").unwrap())
        .replace_all(input, "██████");
    let s = RE_EICON
        .get_or_init(|| Regex::new(r"(?i)\[eicon\]([^\[]+)\[/eicon\]").unwrap())
        .replace_all(&s, ":$1:");
    let s = RE_URL_PARAM
        .get_or_init(|| Regex::new(r"(?i)\[url=([^\]]+)\]\s*\[/url\]").unwrap())
        .replace_all(&s, "$1");
    let s = RE_TAGS
        .get_or_init(|| Regex::new(r"\[/?[a-zA-Z]+(?:=[^\]]*)?\]").unwrap())
        .replace_all(&s, "");
    s.trim().to_string()
}

/// Horizon's `formatEiconMessage` helper: prepends a newline when consecutive lines contain `[eicon]`
/// so multi-row eicon mosaics align cleanly.
pub fn format_eicon_message(input: &str) -> String {
    let lines: Vec<&str> = input.lines().collect();
    if lines.len() < 2 {
        return input.to_string();
    }
    let has_consecutive_eicons = lines
        .windows(2)
        .any(|w| w[0].to_ascii_lowercase().contains("[eicon]") && w[1].to_ascii_lowercase().contains("[eicon]"));
    if !has_consecutive_eicons {
        return input.to_string();
    }
    if input.starts_with("/me ") {
        format!("/me\n{}", &input[4..])
    } else if !input.starts_with('\n') && !input.starts_with('/') {
        format!("\n{input}")
    } else {
        input.to_string()
    }
}

/// Safely truncate BBCode text to at most `max_visible_chars` visible characters without ever
/// cutting inside a `[tag]` or splitting an atomic tag (`[eicon]...[/eicon]`, `[icon]...[/icon]`,
/// `[user]...[/user]`, `[url=...]...[/url]`, `[session=...]...[/session]`, `[channel]...[/channel]`,
/// `[img=...]...[/img]`, `[noparse]...[/noparse]`).
///
/// Automatically closes any still-open formatting tags so the result always parses cleanly.
/// Returns `None` if `input` already fits within `max_visible_chars`.
pub fn truncate_bbcode_safe(input: &str, max_visible_chars: usize) -> Option<String> {
    const ATOMIC_TAGS: &[&str] = &[
        "eicon", "icon", "user", "channel", "session", "url", "img", "noparse",
    ];
    const CONTAINER_TAGS: &[&str] = &[
        "b", "i", "u", "s", "sub", "sup", "big", "small", "color", "spoiler", "quote", "indent",
        "heading", "left", "center", "right", "justify", "collapse",
    ];

    let bytes = input.as_bytes();
    let lower = input.to_ascii_lowercase();
    let mut i = 0usize;
    let mut visible = 0usize;
    let mut truncated = false;
    let mut out = String::with_capacity(input.len().min(max_visible_chars * 2 + 64));
    let mut open_stack: Vec<String> = Vec::new();

    while i < bytes.len() {
        if bytes[i] == b'[' {
            if let Some(close_rel) = input[i..].find(']') {
                let tag_end = i + close_rel + 1;
                let inner = &lower[i + 1..i + close_rel];
                let is_closing = inner.starts_with('/');
                let name_part = if is_closing { &inner[1..] } else { inner };
                let tag_name = name_part.split('=').next().unwrap_or("").trim();

                if !is_closing && ATOMIC_TAGS.contains(&tag_name) {
                    let close_needle = format!("[/{tag_name}]");
                    if let Some(end_rel) = lower[tag_end..].find(&close_needle) {
                        let full_end = tag_end + end_rel + close_needle.len();
                        let cost = if matches!(tag_name, "eicon" | "icon" | "img") {
                            4
                        } else {
                            input[tag_end..tag_end + end_rel].chars().count().max(4)
                        };
                        if visible + cost > max_visible_chars && visible > 0 {
                            truncated = true;
                            break;
                        }
                        out.push_str(&input[i..full_end]);
                        visible += cost;
                        i = full_end;
                        continue;
                    }
                } else if CONTAINER_TAGS.contains(&tag_name) {
                    if is_closing {
                        if let Some(pos) = open_stack.iter().rposition(|t| t == tag_name) {
                            open_stack.remove(pos);
                        }
                    } else {
                        open_stack.push(tag_name.to_string());
                    }
                    out.push_str(&input[i..tag_end]);
                    i = tag_end;
                    continue;
                }
            }
        }

        if visible >= max_visible_chars {
            truncated = true;
            break;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        visible += 1;
        i += ch.len_utf8();
    }

    if !truncated {
        return None;
    }

    // Trim trailing spaces before ellipsis
    while out.ends_with(' ') || out.ends_with('\t') {
        out.pop();
    }
    out.push_str("...");
    for tag in open_stack.into_iter().rev() {
        out.push_str("[/");
        out.push_str(&tag);
        out.push(']');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_formatting_and_colors() {
        let p = BBCodeParser::chat();
        let nodes = p.parse("Hello [b][color=red]world[/color][/b]!");
        assert_eq!(
            nodes,
            vec![
                BBCodeNode::Text("Hello ".into()),
                BBCodeNode::Bold(vec![BBCodeNode::Color {
                    color: BBCodeColor::Red,
                    children: vec![BBCodeNode::Text("world".into())],
                }]),
                BBCodeNode::Text("!".into()),
            ]
        );
    }

    #[test]
    fn test_noparse_and_autolink() {
        let p = BBCodeParser::chat();
        let nodes = p.parse("[noparse][b]raw[/b] https://example.com[/noparse] https://rust-lang.org");
        assert_eq!(
            nodes,
            vec![
                BBCodeNode::Text("[b]raw[/b] https://example.com ".into()),
                BBCodeNode::Url {
                    href: "https://rust-lang.org".into(),
                    label: "https://rust-lang.org".into(),
                    domain: "rust-lang.org".into(),
                },
            ]
        );
    }

    #[test]
    fn test_fchat_tags_and_sub_restrictions() {
        let p = BBCodeParser::chat();
        let nodes = p.parse("[user]Alice[/user] [eicon]wave[/eicon] [session=My Room]adh-123[/session] [sub][b]ok[/b][user]nope[/user][/sub]");
        assert_eq!(
            nodes,
            vec![
                BBCodeNode::User("Alice".into()),
                BBCodeNode::Text(" ".into()),
                BBCodeNode::EIcon("wave".into()),
                BBCodeNode::Text(" ".into()),
                BBCodeNode::Channel {
                    id: "adh-123".into(),
                    title: "My Room".into(),
                },
                BBCodeNode::Text(" ".into()),
                BBCodeNode::Sub(vec![
                    BBCodeNode::Bold(vec![BBCodeNode::Text("ok".into())]),
                    BBCodeNode::Text("[user]nope[/user]".into()),
                ]),
            ]
        );
    }

    #[test]
    fn test_strip_notification() {
        assert_eq!(
            strip_bbcode_for_notification("Hi [b]there[/b] [spoiler]secret[/spoiler] [eicon]wave[/eicon]"),
            "Hi there ██████ :wave:"
        );
    }

    #[test]
    fn test_standard_img_tag() {
        let std_p = BBCodeParser::standard();
        assert_eq!(
            std_p.parse("[img=42]Banner[/img]"),
            vec![BBCodeNode::InlineImage {
                id: "42".into(),
                alt: "Banner".into()
            }]
        );
        let chat_p = BBCodeParser::chat();
        assert_eq!(
            chat_p.parse("[img=42]Banner[/img]"),
            vec![BBCodeNode::Text("[img=42]Banner[/img]".into())]
        );
    }

    #[test]
    fn test_truncate_bbcode_safe_never_splits_eicon_or_tags() {
        let ad = "[b][color=red][eicon]banner_part_one[/eicon][eicon]banner_part_two[/eicon] Hello world this is a long ad![/color][/b]";
        // Fits 1st eicon (4) + 2nd eicon (4) + " He" (3) = 11 -> stops cleanly without cutting eicons
        let t1 = truncate_bbcode_safe(ad, 6).expect("should truncate");
        assert_eq!(
            t1,
            "[b][color=red][eicon]banner_part_one[/eicon]...[/color][/b]"
        );
        // Verify it parses cleanly with zero leaked `[eicon]` raw text!
        let parsed = BBCodeParser::chat().parse(&t1);
        let debug = format!("{parsed:?}");
        assert!(!debug.contains("[eicon]"), "leaked raw bbcode: {debug}");

        // Short ad should not be truncated at all
        let short = "[eicon]long_eicon_name_one[/eicon][eicon]long_eicon_name_two[/eicon] Hi!";
        assert_eq!(truncate_bbcode_safe(short, 240), None);
    }

    #[test]
    fn test_unaccepted_color_and_invalid_tags_hide_markup() {
        let p = BBCodeParser::chat();
        // Hex color (not in F-Chat's accepted color list) hides tags and renders children
        assert_eq!(
            p.parse("[color=#D6E4EF]Hello[/color]"),
            vec![BBCodeNode::Text("Hello".into())]
        );
        // Nested formatting inside unaccepted color still renders
        assert_eq!(
            p.parse("[color=#D6E4EF][b]Hello[/b][/color]"),
            vec![BBCodeNode::Bold(vec![BBCodeNode::Text("Hello".into())])]
        );
        // Empty unaccepted color hides cleanly
        assert_eq!(p.parse("[color=#D6E4EF][/color]"), Vec::<BBCodeNode>::new());
        // Unrenderable img param hides markup and keeps inner alt text
        assert_eq!(
            BBCodeParser::standard().parse("[img=notanumber]Banner[/img]"),
            vec![BBCodeNode::Text("Banner".into())]
        );
    }

    #[test]
    fn test_profile_only_tags_work_in_standard_and_ignored_in_chat() {
        let input = "[center][big]Title[/big][/center][collapse=Bio]Secret[/collapse]";
        let std_nodes = BBCodeParser::standard().parse(input);
        assert_eq!(
            std_nodes,
            vec![
                BBCodeNode::Center(vec![BBCodeNode::Big(vec![BBCodeNode::Text("Title".into())])]),
                BBCodeNode::Collapse {
                    title: "Bio".into(),
                    children: vec![BBCodeNode::Text("Secret".into())],
                },
            ]
        );

        let chat_nodes = BBCodeParser::chat().parse(input);
        assert_eq!(chat_nodes, vec![BBCodeNode::Text(input.into())]);
    }
}
