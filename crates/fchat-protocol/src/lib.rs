pub mod api;
pub mod commands;
pub mod site_session;
pub mod types;

pub use api::*;
pub use commands::*;
pub use site_session::*;
pub use types::*;

pub const DEFAULT_WS_URL: &str = "wss://chat.f-list.net/chat2";
pub const SITE_BASE_URL: &str = "https://www.f-list.net/";
pub const JSON_BASE_URL: &str = "https://www.f-list.net/json/";
pub const API_BASE_URL: &str = "https://www.f-list.net/json/api/";
pub const STATIC_BASE_URL: &str = "https://static.f-list.net/";
pub const EICON_BASE_URL: &str = "https://xariah.net/eicons/Home/EiconsDataBase/base.doc";
pub const EICON_DELTA_URL: &str = "https://xariah.net/eicons/Home/EiconsDataDeltaSince/";

pub const CLIENT_NAME: &str = "F-Chat RS";
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Validate an F-List character or eicon name (`^[a-zA-Z0-9_\-\s]+$`).
pub fn is_valid_flist_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c.is_ascii_whitespace())
}

/// Build the F-List avatar URL for a character.
pub fn avatar_url(name: &str) -> String {
    let encoded: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' { "%20".to_string() } else { c.to_string() })
        .collect();
    format!("{STATIC_BASE_URL}images/avatar/{encoded}.png")
}

/// Build the F-List eicon URL (`.gif` if animated, `.png` if static).
pub fn eicon_url(name: &str, animated: bool) -> String {
    let encoded: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c == ' ' { "%20".to_string() } else { c.to_string() })
        .collect();
    let ext = if animated { "gif" } else { "png" };
    format!("{STATIC_BASE_URL}images/eicon/{encoded}.{ext}")
}

/// Build the public character profile page URL.
pub fn profile_url(name: &str) -> String {
    let encoded: String = name
        .chars()
        .map(|c| if c == ' ' { "%20".to_string() } else { c.to_string() })
        .collect();
    format!("{SITE_BASE_URL}c/{encoded}")
}

/// Build the character gallery thumbnail URL.
pub fn gallery_thumb_url(id: u64, ext: &str) -> String {
    format!("{STATIC_BASE_URL}images/charthumb/{id}.{ext}")
}

/// Build the full-resolution character gallery image URL.
pub fn gallery_image_url(id: u64, ext: &str) -> String {
    format!("{STATIC_BASE_URL}images/charimage/{id}.{ext}")
}

/// Build the character profile inline `[img=id]` URL (`images/charinline/{h[0..2]}/{h[2..4]}/{h}.{ext}`).
pub fn inline_image_url(hash: &str, ext: &str) -> String {
    if hash.len() >= 4 {
        let p1 = &hash[0..2];
        let p2 = &hash[2..4];
        format!("{STATIC_BASE_URL}images/charinline/{p1}/{p2}/{hash}.{ext}")
    } else {
        format!("{STATIC_BASE_URL}images/charinline/{hash}.{ext}")
    }
}

/// Build the SFC report log URL.
pub fn report_log_url(log_id: u64) -> String {
    format!("{SITE_BASE_URL}fchat/getLog.php?log={log_id}")
}

/// Decode PHP `htmlspecialchars(ENT_QUOTES)` entities returned by F-Chat/F-List.
pub fn decode_html(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let rest = &input[i..];
            if rest.starts_with("&lt;") {
                out.push('<');
                i += 4;
                continue;
            } else if rest.starts_with("&gt;") {
                out.push('>');
                i += 4;
                continue;
            } else if rest.starts_with("&quot;") {
                out.push('"');
                i += 6;
                continue;
            } else if rest.starts_with("&apos;") {
                out.push('\'');
                i += 6;
                continue;
            } else if rest.starts_with("&amp;") {
                out.push('&');
                i += 5;
                continue;
            } else if rest.starts_with("&#") {
                if let Some(semi) = rest[2..].find(';') {
                    let digits = &rest[2..2 + semi];
                    let stripped = digits.trim_start_matches('0');
                    if stripped == "39" {
                        out.push('\'');
                        i += 2 + semi + 1;
                        continue;
                    } else if let Ok(code) = digits.parse::<u32>() {
                        if let Some(ch) = char::from_u32(code) {
                            out.push(ch);
                            i += 2 + semi + 1;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Extract a Horizon/Rising custom portrait URL from a character's profile description BBCode:
/// `[url=https://...]Horizon Portrait[/url]` or `[url=https://...]Rising Portrait[/url]`.
pub fn extract_horizon_portrait_url(description: &str) -> Option<String> {
    let lower = description.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel) = lower[search_from..].find("[url=") {
        let start = search_from + rel;
        let url_start = start + 5;
        let Some(close_bracket_rel) = lower[url_start..].find(']') else {
            break;
        };
        let url_end = url_start + close_bracket_rel;
        let label_start = url_end + 1;
        let Some(end_tag_rel) = lower[label_start..].find("[/url]") else {
            break;
        };
        let label_end = label_start + end_tag_rel;
        let label_trimmed = lower[label_start..label_end].trim();
        let is_portrait_label = if let Some(rest) = label_trimmed.strip_prefix("horizon") {
            rest.trim() == "portrait"
        } else if let Some(rest) = label_trimmed.strip_prefix("rising") {
            rest.trim() == "portrait"
        } else {
            false
        };
        if is_portrait_label {
            let candidate = description[url_start..url_end].trim();
            if !candidate.is_empty() {
                return Some(candidate.to_string());
            }
        }
        search_from = label_end + 6;
    }
    None
}

/// Validate that a Horizon/Rising custom portrait URL comes from one of Horizon's allowed media hosts
/// (`static.f-list.net`, `freeimage.host`, `iili.io`, `redgifs.com`, `e621.net`, `imgchest.com`, `toyhou.se`).
pub fn is_safe_horizon_portrait_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if !matches!(parsed.scheme(), "http" | "https") {
        return false;
    }
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    if host == "static.f-list.net" {
        return true;
    }
    let allowed_domains = [
        "freeimage.host",
        "iili.io",
        "redgifs.com",
        "e621.net",
        "imgchest.com",
        "toyhou.se",
    ];
    allowed_domains
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// Extract and validate a safe Horizon/Rising custom portrait URL from a profile description.
pub fn extract_safe_horizon_portrait_url(description: &str) -> Option<String> {
    let url = extract_horizon_portrait_url(description)?;
    if is_safe_horizon_portrait_url(&url) {
        Some(url)
    } else {
        None
    }
}

/// Extract a Horizon custom character name color from a profile description:
/// `[color=<name>]Horizon Color[/color]` (case-insensitive, matching Horizon's `ProfileCache.extractCharacterNameColor`).
pub fn extract_horizon_name_color(description: &str) -> Option<CharacterColor> {
    let lower = description.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel_open) = lower[search_from..].find("[color=") {
        let open_idx = search_from + rel_open;
        let val_start = open_idx + "[color=".len();
        let Some(rel_bracket) = lower[val_start..].find(']') else {
            break;
        };
        let bracket_idx = val_start + rel_bracket;
        let color_raw = &lower[val_start..bracket_idx];
        let body_start = bracket_idx + 1;
        let Some(rel_close) = lower[body_start..].find("[/color]") else {
            break;
        };
        let close_idx = body_start + rel_close;
        let body = &lower[body_start..close_idx];
        let compact: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        if compact == "horizoncolor" {
            if let Some(color) = CharacterColor::from_str_opt(color_raw) {
                return Some(color);
            }
        }
        search_from = close_idx + "[/color]".len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_decode_html() {
        assert_eq!(
            decode_html("&lt;b&gt;Hello &amp; &#039;world&#39; &quot;test&quot;&lt;/b&gt;"),
            "<b>Hello & 'world' \"test\"</b>"
        );
        assert_eq!(decode_html("plain text"), "plain text");
    }

    #[test]
    fn test_urls() {
        assert_eq!(
            avatar_url("Test User"),
            "https://static.f-list.net/images/avatar/test%20user.png"
        );
        assert_eq!(
            eicon_url("My Icon", true),
            "https://static.f-list.net/images/eicon/my%20icon.gif"
        );
        assert_eq!(
            eicon_url("My Icon", false),
            "https://static.f-list.net/images/eicon/my%20icon.png"
        );
    }

    #[test]
    fn test_horizon_portrait_extraction_and_validation() {
        let desc1 = "Hello! [url=https://iili.io/abc123.png]Horizon Portrait[/url] bye";
        assert_eq!(
            extract_safe_horizon_portrait_url(desc1).as_deref(),
            Some("https://iili.io/abc123.png")
        );

        let desc2 = "[url=https://www.redgifs.com/watch/coolclip]  Rising  Portrait [/url]";
        assert_eq!(
            extract_safe_horizon_portrait_url(desc2).as_deref(),
            Some("https://www.redgifs.com/watch/coolclip")
        );

        let desc3 = "[url=https://static1.e621.net/data/ab/cd/test.webm]horizonportrait[/url]";
        assert_eq!(
            extract_safe_horizon_portrait_url(desc3).as_deref(),
            Some("https://static1.e621.net/data/ab/cd/test.webm")
        );

        let desc_unsafe = "[url=https://evil.example.com/pic.png]Horizon Portrait[/url]";
        assert_eq!(extract_safe_horizon_portrait_url(desc_unsafe), None);

        let desc_imgur = "[url=https://i.imgur.com/abc.png]Rising Portrait[/url]";
        assert_eq!(extract_safe_horizon_portrait_url(desc_imgur), None);
    }

    #[test]
    fn test_horizon_name_color_extraction() {
        assert_eq!(
            extract_horizon_name_color("Welcome! [color=purple]Horizon Color[/color]"),
            Some(CharacterColor::Purple)
        );
        assert_eq!(
            extract_horizon_name_color("[color=CYAN]  horizon   color [/color]"),
            Some(CharacterColor::Cyan)
        );
        assert_eq!(
            extract_horizon_name_color("[color=magenta]Horizon Color[/color]"),
            None
        );
        assert_eq!(
            extract_horizon_name_color("[color=red]Not a horizon color[/color]"),
            None
        );
    }
}
