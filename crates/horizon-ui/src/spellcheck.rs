//! Pure-Rust Hunspell spellchecking (`spellbook`) with BBCode-aware word highlighting
//! and classic Cut / Copy / Paste / Select All + spelling suggestions right-click context menus.

use crate::bbcode_render::is_pasteable_url;
use crate::theme::ThemePalette;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Color32, FontId, RichText, Stroke};
use spellbook::Dictionary;
use std::sync::{Arc, OnceLock};

const EN_US_AFF: &str = include_str!("../../../assets/dict/en_US.aff");
const EN_US_DIC: &str = include_str!("../../../assets/dict/en_US.dic");

static DICT_CELL: OnceLock<Arc<Dictionary>> = OnceLock::new();
static DICT_INIT_STARTED: OnceLock<()> = OnceLock::new();

/// Kick off background loading of the bundled English Hunspell dictionary so startup stays instant.
pub fn init_spellchecker() {
    DICT_INIT_STARTED.get_or_init(|| {
        std::thread::Builder::new()
            .name("fchat-spellcheck-init".into())
            .spawn(|| {
                if let Ok(dict) = Dictionary::new(EN_US_AFF, EN_US_DIC) {
                    let _ = DICT_CELL.set(Arc::new(dict));
                }
            })
            .ok();
    });
}

fn get_dict() -> Option<&'static Arc<Dictionary>> {
    init_spellchecker();
    DICT_CELL.get()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
}

/// Extract checkable English words from `text`, skipping BBCode tags, `[eicon]`/`[icon]`/`[user]`/
/// `[url]`/`[noparse]` bodies, raw URLs, leading `/commands`, numbers, and ALL-CAPS acronyms.
pub fn extract_checkable_words(text: &str) -> Vec<WordSpan> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut spans = Vec::new();

    // Precompute byte -> char index mapping for fast, exact char offsets
    let mut byte_to_char = vec![0usize; len + 1];
    let mut cidx = 0usize;
    for (bidx, ch) in text.char_indices() {
        byte_to_char[bidx] = cidx;
        cidx += 1;
        for k in (bidx + 1)..(bidx + ch.len_utf8()) {
            byte_to_char[k] = cidx;
        }
    }
    byte_to_char[len] = cidx;

    // Track skipping inside opaque BBCode tags whose content should never be spellchecked
    let mut skip_until_close: Option<&'static str> = None;
    let mut i = 0usize;

    // Skip leading slash command word (e.g. "/me", "/status", "/roll")
    if text.starts_with('/') {
        while i < len && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }

    while i < len {
        if bytes[i] == b'[' {
            if let Some(rel_end) = text[i..].find(']') {
                let tag_inner = &text[i + 1..i + rel_end];
                let tag_low = tag_inner.trim().to_ascii_lowercase();
                if let Some(close_tag) = skip_until_close {
                    if tag_low == close_tag {
                        skip_until_close = None;
                    }
                } else {
                    let tag_name = tag_low
                        .split(|c: char| c == '=' || c.is_ascii_whitespace())
                        .next()
                        .unwrap_or("");
                    match tag_name {
                        "eicon" => skip_until_close = Some("/eicon"),
                        "icon" => skip_until_close = Some("/icon"),
                        "user" => skip_until_close = Some("/user"),
                        "url" => skip_until_close = Some("/url"),
                        "noparse" => skip_until_close = Some("/noparse"),
                        _ => {}
                    }
                }
                i += rel_end + 1;
                continue;
            }
        }

        if skip_until_close.is_some() {
            let ch = text[i..].chars().next().unwrap();
            i += ch.len_utf8();
            continue;
        }

        // Skip raw URLs (http://, https://, www.)
        let rest = &text[i..];
        if rest.starts_with("http://") || rest.starts_with("https://") || rest.starts_with("www.") {
            while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'[' {
                i += 1;
            }
            continue;
        }

        let ch = rest.chars().next().unwrap();
        if ch.is_alphabetic() {
            let start = i;
            let mut has_digit = false;
            while i < len {
                let c = text[i..].chars().next().unwrap();
                if c.is_alphabetic() || c == '\'' || c == '\u{2019}' {
                    i += c.len_utf8();
                } else if c.is_ascii_digit() {
                    has_digit = true;
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
            // Trim trailing apostrophes (e.g. `'hello'` or `dogs'`)
            let mut end = i;
            while end > start {
                let prev = text[start..end].chars().next_back().unwrap();
                if prev == '\'' || prev == '\u{2019}' {
                    end -= prev.len_utf8();
                } else {
                    break;
                }
            }
            let word = &text[start..end];
            let char_len = word.chars().count();
            let all_caps = char_len >= 2
                && word
                    .chars()
                    .all(|c| !c.is_alphabetic() || c.is_uppercase());
            if char_len >= 2 && !has_digit && !all_caps {
                spans.push(WordSpan {
                    byte_start: start,
                    byte_end: end,
                    char_start: byte_to_char[start],
                    char_end: byte_to_char[end],
                });
            }
        } else {
            i += ch.len_utf8();
        }
    }

    spans
}

/// Check if a single word is spelled correctly according to the bundled dictionary or user dictionary.
pub fn is_word_correct(word: &str, custom_dict: &[String]) -> bool {
    let normalized = word.replace('\u{2019}', "'");
    if custom_dict
        .iter()
        .any(|w| w.eq_ignore_ascii_case(&normalized))
    {
        return true;
    }
    let Some(dict) = get_dict() else {
        // While dictionary is still loading on background thread, don't flag words red
        return true;
    };
    if dict.check(&normalized) {
        return true;
    }
    let lower = normalized.to_lowercase();
    if lower != normalized && dict.check(&lower) {
        return true;
    }
    false
}

/// Generate up to `max_count` spelling suggestions for a misspelled word, preserving capitalization.
pub fn suggest_corrections(word: &str, max_count: usize) -> Vec<String> {
    let Some(dict) = get_dict() else {
        return Vec::new();
    };
    let normalized = word.replace('\u{2019}', "'");
    let mut raw = Vec::new();
    dict.suggest(&normalized, &mut raw);

    let first_upper = normalized
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false);
    let mut out = Vec::with_capacity(max_count);
    for s in raw {
        let candidate = if first_upper
            && s.chars().next().map(|c| c.is_lowercase()).unwrap_or(false)
        {
            let mut chars = s.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => s,
            }
        } else {
            s
        };
        if !out.contains(&candidate) {
            out.push(candidate);
            if out.len() >= max_count {
                break;
            }
        }
    }
    out
}

/// Build an `egui::text::LayoutJob` for a `TextEdit` that highlights misspelled words with a
/// red underline and subtle red tint while leaving normal text and BBCode crisp and readable.
pub fn build_spellcheck_layout_job(
    ui: &egui::Ui,
    text: &str,
    wrap_width: f32,
    palette: &ThemePalette,
    enabled: bool,
    custom_dict: &[String],
) -> LayoutJob {
    let font_id = ui
        .style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(14.0));
    let normal_fmt = TextFormat {
        font_id: font_id.clone(),
        color: palette.text_primary,
        ..Default::default()
    };

    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;

    if !enabled || text.is_empty() || get_dict().is_none() {
        job.append(text, 0.0, normal_fmt);
        return job;
    }

    let err_fmt = TextFormat {
        font_id,
        color: palette.text_primary,
        underline: Stroke::new(1.6_f32, Color32::from_rgb(0xe8, 0x3b, 0x3b)),
        background: Color32::from_rgba_unmultiplied(235, 55, 55, if palette.dark { 42 } else { 30 }),
        ..Default::default()
    };

    let mut cursor = 0usize;
    for span in extract_checkable_words(text) {
        let word = &text[span.byte_start..span.byte_end];
        if !is_word_correct(word, custom_dict) {
            if span.byte_start > cursor {
                job.append(&text[cursor..span.byte_start], 0.0, normal_fmt.clone());
            }
            job.append(word, 0.0, err_fmt.clone());
            cursor = span.byte_end;
        }
    }
    if cursor < text.len() {
        job.append(&text[cursor..], 0.0, normal_fmt);
    }
    job
}

/// Read plain text from the OS clipboard (using `arboard`, with `wl-paste` fallback on Wayland).
pub fn read_clipboard_text() -> Option<String> {
    if let Ok(mut cb) = arboard::Clipboard::new() {
        if let Ok(txt) = cb.get_text() {
            if !txt.is_empty() {
                return Some(txt);
            }
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(out) = std::process::Command::new("wl-paste")
            .arg("--no-newline")
            .output()
        {
            if out.status.success() {
                if let Ok(txt) = String::from_utf8(out.stdout) {
                    if !txt.is_empty() {
                        return Some(txt);
                    }
                }
            }
        }
    }
    None
}

fn char_idx_to_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// Attach a classic Cut / Copy / Paste / Select All + Spellcheck Suggestions right-click context
/// menu to a `TextEditOutput`. Returns `true` if `buf` was modified.
pub fn attach_text_edit_context_menu(
    ctx: &egui::Context,
    output: &egui::text_edit::TextEditOutput,
    buf: &mut String,
    spellcheck_enabled: bool,
    custom_dict: &mut Vec<String>,
    bbcode_url_wrap: bool,
) -> bool {
    let text_edit_id = output.response.id;
    let rclick_idx_key = text_edit_id.with("spellcheck_rclick_char_idx");

    // Capture the exact character index under the cursor on the frame the user right-clicks
    if output.response.secondary_clicked() {
        if let Some(click_pos) = ctx.input(|i| i.pointer.interact_pos()) {
            let local = click_pos - output.galley_pos;
            let ccursor = output.galley.cursor_from_pos(local);
            let char_idx = ccursor.ccursor.index.min(buf.chars().count());
            ctx.data_mut(|d| d.insert_temp(rclick_idx_key, char_idx));
        }
    }

    let mut changed = false;

    output.response.context_menu(|ui| {
        ui.set_min_width(175.0);

        // 1. Spellcheck suggestions if the right-click landed on a misspelled word
        if spellcheck_enabled {
            let click_char: Option<usize> = ctx.data(|d| d.get_temp(rclick_idx_key));
            if let Some(cidx) = click_char {
                let clicked_word = extract_checkable_words(buf)
                    .into_iter()
                    .find(|sp| cidx >= sp.char_start && cidx <= sp.char_end);
                if let Some(span) = clicked_word {
                    let word = buf[span.byte_start..span.byte_end].to_string();
                    if !is_word_correct(&word, custom_dict) {
                        let suggestions = suggest_corrections(&word, 6);
                        if suggestions.is_empty() {
                            ui.label(
                                RichText::new("No spelling suggestions")
                                    .small()
                                    .italics()
                                    .weak(),
                            );
                        } else {
                            for sug in suggestions {
                                if ui
                                    .button(RichText::new(&sug).strong())
                                    .clicked()
                                {
                                    buf.replace_range(span.byte_start..span.byte_end, &sug);
                                    let new_char_pos = span.char_start + sug.chars().count();
                                    let mut state =
                                        egui::TextEdit::load_state(ctx, text_edit_id)
                                            .unwrap_or_default();
                                    state.cursor.set_char_range(Some(CCursorRange::one(
                                        CCursor::new(new_char_pos),
                                    )));
                                    state.store(ctx, text_edit_id);
                                    ctx.memory_mut(|m| m.request_focus(text_edit_id));
                                    changed = true;
                                    ui.close_menu();
                                }
                            }
                        }
                        if ui
                            .button(format!("+ Add \"{word}\" to dictionary"))
                            .clicked()
                        {
                            let norm = word.replace('\u{2019}', "'");
                            if !custom_dict.iter().any(|w| w.eq_ignore_ascii_case(&norm)) {
                                custom_dict.push(norm);
                            }
                            ui.close_menu();
                        }
                        ui.separator();
                    }
                }
            }
        }

        // 2. Classic Cut / Copy / Paste / Select All
        let total_chars = buf.chars().count();
        let sel_range = output.cursor_range.map(|r| {
            let a = r.primary.ccursor.index.min(total_chars);
            let b = r.secondary.ccursor.index.min(total_chars);
            (a.min(b), a.max(b))
        });
        let has_selection = sel_range.is_some_and(|(a, b)| b > a);

        if ui
            .add_enabled(has_selection, egui::Button::new("Cut"))
            .clicked()
        {
            if let Some((a, b)) = sel_range {
                let ba = char_idx_to_byte(buf, a);
                let bb = char_idx_to_byte(buf, b);
                ctx.copy_text(buf[ba..bb].to_string());
                buf.replace_range(ba..bb, "");
                let mut state =
                    egui::TextEdit::load_state(ctx, text_edit_id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(a))));
                state.store(ctx, text_edit_id);
                ctx.memory_mut(|m| m.request_focus(text_edit_id));
                changed = true;
            }
            ui.close_menu();
        }

        if ui
            .add_enabled(has_selection, egui::Button::new("Copy"))
            .clicked()
        {
            if let Some((a, b)) = sel_range {
                let ba = char_idx_to_byte(buf, a);
                let bb = char_idx_to_byte(buf, b);
                ctx.copy_text(buf[ba..bb].to_string());
            }
            ui.close_menu();
        }

        if ui.button("Paste").clicked() {
            if let Some(pasted) = read_clipboard_text() {
                let (a, b) = sel_range.unwrap_or_else(|| {
                    let fallback = ctx
                        .data(|d| d.get_temp::<usize>(rclick_idx_key))
                        .unwrap_or(total_chars)
                        .min(total_chars);
                    (fallback, fallback)
                });
                let ba = char_idx_to_byte(buf, a);
                let bb = char_idx_to_byte(buf, b);
                let insertion = if bbcode_url_wrap && is_pasteable_url(&pasted) {
                    let trimmed = pasted.trim();
                    let selected_text = &buf[ba..bb];
                    if selected_text.is_empty() {
                        format!("[url={trimmed}][/url]")
                    } else {
                        format!("[url={trimmed}]{selected_text}[/url]")
                    }
                } else {
                    pasted
                };
                let new_cursor = if bbcode_url_wrap && insertion.ends_with("[/url]") && a == b {
                    a + insertion.chars().count() - "[/url]".len()
                } else {
                    a + insertion.chars().count()
                };
                buf.replace_range(ba..bb, &insertion);
                let mut state =
                    egui::TextEdit::load_state(ctx, text_edit_id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(CCursorRange::one(CCursor::new(new_cursor))));
                state.store(ctx, text_edit_id);
                ctx.memory_mut(|m| m.request_focus(text_edit_id));
                changed = true;
            }
            ui.close_menu();
        }

        ui.separator();

        if ui
            .add_enabled(total_chars > 0, egui::Button::new("Select All"))
            .clicked()
        {
            let mut state = egui::TextEdit::load_state(ctx, text_edit_id).unwrap_or_default();
            state.cursor.set_char_range(Some(CCursorRange::two(
                CCursor::new(0),
                CCursor::new(total_chars),
            )));
            state.store(ctx, text_edit_id);
            ctx.memory_mut(|m| m.request_focus(text_edit_id));
            ui.close_menu();
        }
    });

    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_checkable_words_skips_bbcode_and_urls() {
        let s = "/me [b]helo[/b] [eicon]waving_hand[/eicon] [user]Alice_99[/user] https://example.com/foo OOC don't!";
        let words: Vec<&str> = extract_checkable_words(s)
            .into_iter()
            .map(|sp| &s[sp.byte_start..sp.byte_end])
            .collect();
        assert_eq!(words, vec!["helo", "don't"]);
    }

    #[test]
    fn test_bundled_en_us_dictionary_check_and_suggest() {
        let dict = Dictionary::new(EN_US_AFF, EN_US_DIC).expect("bundled en_US dictionary loads");
        assert!(dict.check("hello"));
        assert!(dict.check("don't"));
        assert!(!dict.check("helllooo"));
        let mut sugs = Vec::new();
        dict.suggest("recieve", &mut sugs);
        assert!(
            sugs.iter().any(|s| s == "receive"),
            "expected 'receive' in suggestions, got {sugs:?}"
        );
    }
}
