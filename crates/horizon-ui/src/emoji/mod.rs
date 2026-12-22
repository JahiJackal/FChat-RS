//! Modular inline emoji detection, CDN/disk caching, and rendering for Feather.
//! Supports Microsoft Fluent (Flat & 3D), Twemoji, Google Noto Color, OpenMoji (Color & Black),
//! and bundled monochrome Noto Emoji.

pub mod cache;
pub mod render;

use fchat_storage::EmojiStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOrEmoji<'a> {
    Text(&'a str),
    Emoji(&'a str),
}

fn is_regional_indicator(c: char) -> bool {
    ('\u{1F1E6}'..='\u{1F1FF}').contains(&c)
}

fn is_skin_tone_modifier(c: char) -> bool {
    ('\u{1F3FB}'..='\u{1F3FF}').contains(&c)
}

fn is_keycap_base(c: char) -> bool {
    matches!(c, '#' | '*' | '0'..='9')
}

/// True for Unicode codepoints that default to pictographic emoji presentation
/// (excluding Feather's monochrome UI chrome symbols like `★`, `●`, `◌`, `⚙`, `✎`, `♂`, `♀`, `♦`).
fn is_default_emoji_char(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        0x1F004
            | 0x1F0CF
            | 0x1F18E
            | 0x1F191..=0x1F19A
            | 0x1F201..=0x1F202
            | 0x1F21A
            | 0x1F22F
            | 0x1F232..=0x1F23A
            | 0x1F250..=0x1F251
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F7E0..=0x1F7EB
            | 0x1F7F0
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
            | 0x231A..=0x231B
            | 0x23E9..=0x23F3
            | 0x23F8..=0x23FA
            | 0x25FD..=0x25FE
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267F
            | 0x2693
            | 0x26A1
            | 0x26AA..=0x26AB
            | 0x26BD..=0x26BE
            | 0x26C4..=0x26C5
            | 0x26CE
            | 0x26D4
            | 0x26EA
            | 0x26F2..=0x26F3
            | 0x26F5
            | 0x26FA
            | 0x26FD
            | 0x2705
            | 0x270A..=0x270B
            | 0x2728
            | 0x274C
            | 0x274E
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27B0
            | 0x27BF
            | 0x2B1B..=0x2B1C
            | 0x2B50
            | 0x2B55
    )
}

/// True for codepoints that become pictographic emojis when followed by `U+FE0F` (VS16).
fn is_vs16_emoji_base(c: char) -> bool {
    let cp = c as u32;
    matches!(
        cp,
        0x00A9
            | 0x00AE
            | 0x203C
            | 0x2049
            | 0x2122
            | 0x2139
            | 0x2194..=0x2199
            | 0x21A9..=0x21AA
            | 0x2328
            | 0x23CF
            | 0x24C2
            | 0x25AA..=0x25AB
            | 0x25B6
            | 0x25C0
            | 0x25FB..=0x25FC
            | 0x2600..=0x27BF
            | 0x2934..=0x2935
            | 0x2B05..=0x2B07
            | 0x3030
            | 0x303D
            | 0x3297
            | 0x3299
    )
}

/// Fast check whether a string contains any pictographic emoji sequence.
pub fn contains_emoji(input: &str) -> bool {
    if input.is_ascii() {
        return false;
    }
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if is_default_emoji_char(c) || is_regional_indicator(c) {
            return true;
        }
        if let Some(&next) = chars.peek() {
            if next == '\u{FE0F}' && is_vs16_emoji_base(c) {
                return true;
            }
            if next == '\u{20E3}' && is_keycap_base(c) {
                return true;
            }
        }
    }
    false
}

/// Split `input` into contiguous `Text` and `Emoji` slices without allocating copies of text.
pub fn split_text_and_emojis(input: &str) -> Vec<TextOrEmoji<'_>> {
    if !contains_emoji(input) {
        return if input.is_empty() {
            Vec::new()
        } else {
            vec![TextOrEmoji::Text(input)]
        };
    }

    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let len = chars.len();
    let mut text_start = 0usize;
    let mut i = 0usize;

    while i < len {
        let (byte_idx, c) = chars[i];
        let mut emoji_end_idx: Option<usize> = None;

        // 1. Keycap sequence: [0-9#*] + optional FE0F + 20E3
        if is_keycap_base(c) {
            if i + 2 < len && chars[i + 1].1 == '\u{FE0F}' && chars[i + 2].1 == '\u{20E3}' {
                emoji_end_idx = Some(i + 3);
            } else if i + 1 < len && chars[i + 1].1 == '\u{20E3}' {
                emoji_end_idx = Some(i + 2);
            }
        }
        // 2. Regional indicator flag pair (e.g. 🇺🇸)
        else if is_regional_indicator(c) && i + 1 < len && is_regional_indicator(chars[i + 1].1) {
            emoji_end_idx = Some(i + 2);
        }
        // 3. Standard emoji or VS16-promoted symbol, plus modifiers & ZWJ chains
        else if is_default_emoji_char(c)
            || (is_vs16_emoji_base(c) && i + 1 < len && chars[i + 1].1 == '\u{FE0F}')
        {
            let mut j = i + 1;
            loop {
                while j < len
                    && (chars[j].1 == '\u{FE0F}'
                        || is_skin_tone_modifier(chars[j].1)
                        || ('\u{E0020}'..='\u{E007F}').contains(&chars[j].1))
                {
                    j += 1;
                }
                // ZWJ joiner followed by another emoji component
                if j + 1 < len && chars[j].1 == '\u{200D}' {
                    let next_c = chars[j + 1].1;
                    if is_default_emoji_char(next_c) || is_vs16_emoji_base(next_c) {
                        j += 2;
                        continue;
                    }
                }
                break;
            }
            emoji_end_idx = Some(j);
        }

        if let Some(end_i) = emoji_end_idx {
            if text_start < byte_idx {
                out.push(TextOrEmoji::Text(&input[text_start..byte_idx]));
            }
            let end_byte = if end_i < len {
                chars[end_i].0
            } else {
                input.len()
            };
            out.push(TextOrEmoji::Emoji(&input[byte_idx..end_byte]));
            text_start = end_byte;
            i = end_i;
        } else {
            i += 1;
        }
    }

    if text_start < input.len() {
        out.push(TextOrEmoji::Text(&input[text_start..]));
    }
    out
}

/// Format an emoji sequence as lowercase hex codepoints joined by `sep`.
pub fn emoji_to_hex(emoji: &str, sep: &str, strip_fe0f: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    for ch in emoji.chars() {
        if strip_fe0f && ch == '\u{FE0F}' {
            continue;
        }
        parts.push(format!("{:x}", ch as u32));
    }
    parts.join(sep)
}

/// Build ordered `(url, file_ext)` CDN candidates for a given `EmojiStyle` and emoji sequence.
pub fn emoji_candidate_urls(style: EmojiStyle, emoji: &str) -> Vec<(String, &'static str)> {
    let has_zwj = emoji.contains('\u{200D}');
    let hex_stripped = emoji_to_hex(emoji, "-", true);
    let hex_full = emoji_to_hex(emoji, "-", false);
    let hex_variants: Vec<String> = if hex_stripped == hex_full {
        vec![hex_stripped]
    } else if has_zwj {
        vec![hex_full, hex_stripped]
    } else {
        vec![hex_stripped, hex_full]
    };

    match style {
        EmojiStyle::FluentFlat => hex_variants
            .into_iter()
            .map(|h| {
                (
                    format!(
                        "https://cdn.jsdelivr.net/npm/@lobehub/fluent-emoji-flat@latest/assets/{h}.svg"
                    ),
                    "svg",
                )
            })
            .collect(),
        EmojiStyle::Fluent3d => hex_variants
            .into_iter()
            .map(|h| {
                (
                    format!(
                        "https://cdn.jsdelivr.net/npm/@lobehub/fluent-emoji-3d@latest/assets/{h}.webp"
                    ),
                    "webp",
                )
            })
            .collect(),
        EmojiStyle::Twemoji => hex_variants
            .into_iter()
            .map(|h| {
                (
                    format!("https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/{h}.png"),
                    "png",
                )
            })
            .collect(),
        EmojiStyle::NotoColor => {
            let u_stripped = emoji_to_hex(emoji, "_", true);
            let u_full = emoji_to_hex(emoji, "_", false);
            let mut vars = vec![u_stripped];
            if u_full != vars[0] {
                vars.push(u_full);
            }
            vars.into_iter()
                .map(|h| {
                    (
                        format!(
                            "https://cdn.jsdelivr.net/gh/googlefonts/noto-emoji@main/png/72/emoji_u{h}.png"
                        ),
                        "png",
                    )
                })
                .collect()
        }
        EmojiStyle::OpenMojiColor => hex_variants
            .into_iter()
            .map(|h| {
                let upper = h.to_ascii_uppercase();
                (
                    format!(
                        "https://cdn.jsdelivr.net/gh/hfg-gmuend/openmoji@master/color/72x72/{upper}.png"
                    ),
                    "png",
                )
            })
            .collect(),
        EmojiStyle::OpenMojiBlack => hex_variants
            .into_iter()
            .map(|h| {
                let upper = h.to_ascii_uppercase();
                (
                    format!(
                        "https://cdn.jsdelivr.net/gh/hfg-gmuend/openmoji@master/black/72x72/{upper}.png"
                    ),
                    "png",
                )
            })
            .collect(),
        EmojiStyle::NotoMono => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_text_and_emojis() {
        let parts = split_text_and_emojis("👑 VIP Alice: hi 🔥✨!");
        assert_eq!(
            parts,
            vec![
                TextOrEmoji::Emoji("👑"),
                TextOrEmoji::Text(" VIP Alice: hi "),
                TextOrEmoji::Emoji("🔥"),
                TextOrEmoji::Emoji("✨"),
                TextOrEmoji::Text("!"),
            ]
        );
    }

    #[test]
    fn test_ui_symbols_remain_text_unless_vs16() {
        assert!(!contains_emoji("★ ● ◌ ⚙ ✎ ♂ ♀ ♦"));
        assert!(contains_emoji("❤️"));
        let parts = split_text_and_emojis("★ Friend ❤️");
        assert_eq!(
            parts,
            vec![
                TextOrEmoji::Text("★ Friend "),
                TextOrEmoji::Emoji("❤️"),
            ]
        );
    }

    #[test]
    fn test_emoji_candidate_urls() {
        let flat = emoji_candidate_urls(EmojiStyle::FluentFlat, "👑");
        assert_eq!(
            flat[0].0,
            "https://cdn.jsdelivr.net/npm/@lobehub/fluent-emoji-flat@latest/assets/1f451.svg"
        );
        let d3 = emoji_candidate_urls(EmojiStyle::Fluent3d, "🔥");
        assert_eq!(
            d3[0].0,
            "https://cdn.jsdelivr.net/npm/@lobehub/fluent-emoji-3d@latest/assets/1f525.webp"
        );
        let tw = emoji_candidate_urls(EmojiStyle::Twemoji, "✨");
        assert_eq!(
            tw[0].0,
            "https://cdn.jsdelivr.net/gh/jdecked/twemoji@latest/assets/72x72/2728.png"
        );
        let noto = emoji_candidate_urls(EmojiStyle::NotoColor, "🐾");
        assert_eq!(
            noto[0].0,
            "https://cdn.jsdelivr.net/gh/googlefonts/noto-emoji@main/png/72/emoji_u1f43e.png"
        );
        let om = emoji_candidate_urls(EmojiStyle::OpenMojiBlack, "🦊");
        assert_eq!(
            om[0].0,
            "https://cdn.jsdelivr.net/gh/hfg-gmuend/openmoji@master/black/72x72/1F98A.png"
        );
    }
}
