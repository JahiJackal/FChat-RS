//! Pure-Rust Hunspell spellchecking (`spellbook`) with BBCode-aware word highlighting
//! and classic Cut / Copy / Paste / Select All + spelling suggestions right-click context menus.

use crate::bbcode_render::is_pasteable_url;
use crate::theme::ThemePalette;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat};
use egui::{Color32, FontId, RichText, Stroke};
use fchat_storage::SpellcheckLanguage;
use spellbook::Dictionary;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

const EN_US_AFF: &str = include_str!("../../../assets/dict/en_US.aff");
const EN_US_DIC: &str = include_str!("../../../assets/dict/en_US.dic");

/// Official LibreOffice Hunspell dictionaries repository where users can download `.dic` + `.aff` files.
pub const DICTIONARIES_DOWNLOAD_URL: &str = "https://github.com/LibreOffice/dictionaries";

#[derive(Default)]
struct SpellcheckEngine {
    en_us: Option<Arc<Dictionary>>,
    en_us_enabled: bool,
    extra: Vec<(String, Arc<Dictionary>)>,
    last_en_us_sig: Option<bool>,
    last_langs_sig: Vec<(String, PathBuf, PathBuf, bool)>,
    en_us_loading: bool,
}

static ENGINE_CELL: OnceLock<RwLock<SpellcheckEngine>> = OnceLock::new();

fn engine() -> &'static RwLock<SpellcheckEngine> {
    ENGINE_CELL.get_or_init(|| RwLock::new(SpellcheckEngine::default()))
}

/// Synchronize active Hunspell dictionaries with user settings on a background thread.
/// Safe to call every frame — returns immediately if the language configuration has not changed.
pub fn sync_dictionaries(
    en_us_enabled: bool,
    languages: &[SpellcheckLanguage],
    repaint_ctx: Option<egui::Context>,
) {
    let sig: Vec<(String, PathBuf, PathBuf, bool)> = languages
        .iter()
        .map(|l| (l.code.clone(), l.dic_path.clone(), l.aff_path.clone(), l.enabled))
        .collect();

    let (need_en_us, need_extra) = {
        let Ok(mut guard) = engine().write() else {
            return;
        };
        if guard.last_en_us_sig == Some(en_us_enabled) && guard.last_langs_sig == sig {
            return;
        }
        guard.en_us_enabled = en_us_enabled;
        guard.last_en_us_sig = Some(en_us_enabled);
        guard.last_langs_sig = sig.clone();

        let load_en = en_us_enabled && guard.en_us.is_none() && !guard.en_us_loading;
        if load_en {
            guard.en_us_loading = true;
        }
        let enabled_extras: Vec<SpellcheckLanguage> = languages
            .iter()
            .filter(|l| l.enabled)
            .cloned()
            .collect();
        if enabled_extras.is_empty() {
            guard.extra.clear();
        }
        (load_en, enabled_extras)
    };

    if need_en_us || !need_extra.is_empty() {
        std::thread::Builder::new()
            .name("fchat-spellcheck-load".into())
            .spawn(move || {
                let loaded_en = if need_en_us {
                    Dictionary::new(EN_US_AFF, EN_US_DIC).ok().map(Arc::new)
                } else {
                    None
                };

                let mut loaded_extras = Vec::new();
                for lang in &need_extra {
                    if let (Ok(aff), Ok(dic)) = (
                        read_hunspell_text(&lang.aff_path),
                        read_hunspell_text(&lang.dic_path),
                    ) {
                        if let Ok(dict) = Dictionary::new(&aff, &dic) {
                            loaded_extras.push((lang.code.clone(), Arc::new(dict)));
                        }
                    }
                }

                if let Ok(mut guard) = engine().write() {
                    if need_en_us {
                        if let Some(d) = loaded_en {
                            guard.en_us = Some(d);
                        }
                        guard.en_us_loading = false;
                    }
                    // Only commit extras if settings haven't changed while loading
                    if guard.last_langs_sig == sig {
                        guard.extra = loaded_extras;
                    }
                }
                if let Some(ctx) = repaint_ctx {
                    ctx.request_repaint();
                }
            })
            .ok();
    }
}

/// Read a Hunspell `.aff` or `.dic` file, supporting both UTF-8 (with optional BOM) and ISO-8859-1.
fn read_hunspell_text(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => err.into_bytes().into_iter().map(|b| b as char).collect(),
    };
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

/// Import a user-selected `.dic` or `.aff` Hunspell dictionary file by locating its sibling pair
/// in the same directory, validating it with `spellbook`, and copying both into `dict_dir`.
pub fn import_dictionary_file(
    picked_path: &Path,
    dict_dir: &Path,
) -> Result<SpellcheckLanguage, String> {
    let ext = picked_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    let (dic_src, aff_src) = match ext.as_str() {
        "dic" => (picked_path.to_path_buf(), picked_path.with_extension("aff")),
        "aff" => (picked_path.with_extension("dic"), picked_path.to_path_buf()),
        _ => {
            return Err("Please select a Hunspell .dic or .aff dictionary file.".into());
        }
    };

    if !dic_src.is_file() {
        return Err(format!(
            "Matching .dic file not found next to {} (expected {}). Download both .dic and .aff into the same folder.",
            picked_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file"),
            dic_src
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(".dic")
        ));
    }
    if !aff_src.is_file() {
        return Err(format!(
            "Matching .aff file not found next to {} (expected {}). Download both .dic and .aff into the same folder.",
            picked_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file"),
            aff_src
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(".aff")
        ));
    }

    let aff_text = read_hunspell_text(&aff_src)?;
    let dic_text = read_hunspell_text(&dic_src)?;
    Dictionary::new(&aff_text, &dic_text)
        .map_err(|e| format!("Failed to parse Hunspell dictionary: {e}"))?;

    // Derive a clean language label (if filename is generic "index.dic" like wooorm/dictionaries, use parent folder name)
    let raw_stem = dic_src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("custom")
        .trim();
    let code = if raw_stem.eq_ignore_ascii_case("index") {
        dic_src
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("custom")
            .to_string()
    } else {
        raw_stem.to_string()
    };

    let safe_file_stem: String = code
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let safe_file_stem = if safe_file_stem.is_empty() {
        "custom".to_string()
    } else {
        safe_file_stem
    };

    std::fs::create_dir_all(dict_dir)
        .map_err(|e| format!("Could not create dictionaries folder: {e}"))?;
    let dic_dst = dict_dir.join(format!("{safe_file_stem}.dic"));
    let aff_dst = dict_dir.join(format!("{safe_file_stem}.aff"));
    std::fs::copy(&dic_src, &dic_dst)
        .map_err(|e| format!("Could not copy .dic file: {e}"))?;
    std::fs::copy(&aff_src, &aff_dst)
        .map_err(|e| format!("Could not copy .aff file: {e}"))?;

    Ok(SpellcheckLanguage {
        code,
        dic_path: dic_dst,
        aff_path: aff_dst,
        enabled: true,
    })
}

fn active_dictionaries() -> Vec<Arc<Dictionary>> {
    let Ok(guard) = engine().read() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if guard.en_us_enabled {
        if let Some(d) = &guard.en_us {
            out.push(d.clone());
        }
    }
    for (_, d) in &guard.extra {
        out.push(d.clone());
    }
    out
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

/// Check if a single word is spelled correctly according to any enabled dictionary or user dictionary.
pub fn is_word_correct(word: &str, custom_dict: &[String]) -> bool {
    let normalized = word.replace('\u{2019}', "'");
    if custom_dict
        .iter()
        .any(|w| w.eq_ignore_ascii_case(&normalized))
    {
        return true;
    }
    let dicts = active_dictionaries();
    if dicts.is_empty() {
        // While dictionaries are still loading or none are enabled, don't flag words red
        return true;
    }
    let lower = normalized.to_lowercase();
    for dict in &dicts {
        if dict.check(&normalized) {
            return true;
        }
        if lower != normalized && dict.check(&lower) {
            return true;
        }
    }
    false
}

/// Generate up to `max_count` spelling suggestions for a misspelled word across all enabled
/// dictionaries, preserving capitalization.
pub fn suggest_corrections(word: &str, max_count: usize) -> Vec<String> {
    let dicts = active_dictionaries();
    if dicts.is_empty() {
        return Vec::new();
    }
    let normalized = word.replace('\u{2019}', "'");
    let first_upper = normalized
        .chars()
        .next()
        .map(|c| c.is_uppercase())
        .unwrap_or(false);
    let mut out = Vec::with_capacity(max_count);
    for dict in &dicts {
        let mut raw = Vec::new();
        dict.suggest(&normalized, &mut raw);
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
                    return out;
                }
            }
        }
    }
    out
}

/// Estimate the active caret's character index inside a `TextEdit` during its `layouter` pass,
/// accounting for characters inserted or deleted on the current frame so typing a space or
/// punctuation immediately finalizes the previous word with zero 1-frame lag.
pub fn active_edit_cursor(
    ctx: &egui::Context,
    text_edit_id: egui::Id,
    current_text: &str,
) -> Option<usize> {
    let cur_chars = current_text.chars().count();
    let prev_key = text_edit_id.with("spellcheck_prev_chars");
    let prev_chars: Option<usize> = ctx.data(|d| d.get_temp(prev_key));
    ctx.data_mut(|d| d.insert_temp(prev_key, cur_chars));

    if !ctx.memory(|m| m.has_focus(text_edit_id)) {
        return None;
    }
    let state = egui::TextEdit::load_state(ctx, text_edit_id)?;
    let range = state.cursor.char_range()?;
    if range.primary.index != range.secondary.index {
        return None;
    }
    let base = range.primary.index;
    let adjusted = match prev_chars {
        Some(prev) if cur_chars > prev => base.saturating_add(cur_chars - prev),
        Some(prev) if cur_chars < prev => base.saturating_sub(prev - cur_chars),
        _ => base,
    };
    Some(adjusted.min(cur_chars))
}

/// Return `true` only if a word has been finished (followed by a space, punctuation, newline,
/// or tag) and is not currently being typed/edited at the active caret.
pub fn should_flag_word_span(
    text: &str,
    span: &WordSpan,
    active_cursor_char: Option<usize>,
) -> bool {
    // Word extends to the very end of the buffer with no trailing space or punctuation yet
    if span.byte_end >= text.len() {
        return false;
    }
    // User's caret is currently inside or right at the end of this word
    if let Some(c) = active_cursor_char {
        if c >= span.char_start && c <= span.char_end {
            return false;
        }
    }
    true
}

/// Build an `egui::text::LayoutJob` for a `TextEdit` that highlights misspelled words with a
/// red underline and subtle red tint while leaving normal text, BBCode, and words still being
/// typed crisp and clean.
pub fn build_spellcheck_layout_job(
    ui: &egui::Ui,
    text: &str,
    wrap_width: f32,
    palette: &ThemePalette,
    enabled: bool,
    custom_dict: &[String],
    active_cursor_char: Option<usize>,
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

    if !enabled || text.is_empty() || active_dictionaries().is_empty() {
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
        if !should_flag_word_span(text, &span, active_cursor_char) {
            continue;
        }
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

    #[test]
    fn test_word_completion_skips_unterminated_and_active_cursor_words() {
        // Still typing "helo" at the end with no trailing space/punctuation -> not flagged
        let s1 = "helo";
        let spans1 = extract_checkable_words(s1);
        assert_eq!(spans1.len(), 1);
        assert!(!should_flag_word_span(s1, &spans1[0], Some(4)));
        assert!(!should_flag_word_span(s1, &spans1[0], None));

        // After typing space or punctuation -> flagged immediately
        for finished in ["helo ", "helo.", "helo,", "helo!", "helo?"] {
            let sp = extract_checkable_words(finished);
            assert_eq!(sp.len(), 1);
            assert!(
                should_flag_word_span(finished, &sp[0], Some(finished.len())),
                "expected '{finished}' to be flagged"
            );
        }

        // Editing a word in the middle of a sentence -> suppressed while cursor is on it, flagged once cursor moves away
        let mid = "hello wrld test ";
        let sp = extract_checkable_words(mid);
        assert_eq!(sp.len(), 3);
        let wrld = &sp[1];
        assert!(!should_flag_word_span(mid, wrld, Some(wrld.char_end)));
        assert!(!should_flag_word_span(mid, wrld, Some(wrld.char_start + 2)));
        assert!(should_flag_word_span(mid, wrld, Some(wrld.char_end + 1)));
    }

    #[test]
    fn test_import_dictionary_file_copies_and_validates() {
        let base = std::env::temp_dir().join(format!("fchat_rs_dict_ut_{}", uuid::Uuid::new_v4()));
        let dl_dir = base.join("downloads");
        let app_dir = base.join("dictionaries");
        std::fs::create_dir_all(&dl_dir).unwrap();

        let dic_path = dl_dir.join("pt_BR.dic");
        let aff_path = dl_dir.join("pt_BR.aff");
        std::fs::write(&dic_path, "2\nola\nmundo\n").unwrap();

        // Missing sibling .aff should return a helpful error
        assert!(import_dictionary_file(&dic_path, &app_dir).is_err());

        std::fs::write(&aff_path, "SET UTF-8\n").unwrap();
        let lang = import_dictionary_file(&dic_path, &app_dir).expect("valid dict imports");
        assert_eq!(lang.code, "pt_BR");
        assert!(lang.enabled);
        assert!(lang.dic_path.is_file());
        assert!(lang.aff_path.is_file());

        let _ = std::fs::remove_dir_all(&base);
    }
}
