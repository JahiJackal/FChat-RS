//! F-List web session helper (matching Horizon's `site-session.ts` + `note-checker.ts`).
//! Logs into `https://www.f-list.net/` with a cookie jar to fetch the true site-wide
//! unread Notifications (`NavigationMessages`) and Notes (`NavigationNotecount`) counts.

use crate::api::ApiError;
use crate::{CLIENT_VERSION, SITE_BASE_URL};
use regex::Regex;
use reqwest::header::{HeaderMap, COOKIE, SET_COOKIE};
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SiteNoteCounts {
    /// Unread site notifications ("Messages" / Bell icon on F-List).
    pub unread_messages: usize,
    /// Unread site notes ("Notes" / Mail icon on F-List).
    pub unread_notes: usize,
}

fn collect_cookies(headers: &HeaderMap, jar: &mut HashMap<String, String>) {
    for val in headers.get_all(SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(pair) = s.split(';').next() {
                if let Some((k, v)) = pair.split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    if !k.is_empty() {
                        jar.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }
}

fn format_cookie_header(jar: &HashMap<String, String>) -> String {
    jar.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Extract the login `csrf_token` from F-List's homepage HTML (matching Horizon's `site-session.ts`).
pub fn parse_csrf_token(html: &str) -> Option<String> {
    static INPUT_RE: OnceLock<Regex> = OnceLock::new();
    static VAL_RE: OnceLock<Regex> = OnceLock::new();
    let input_re = INPUT_RE.get_or_init(|| Regex::new(r#"(?is)<input[^>]*csrf_token[^>]*>"#).unwrap());
    let val_re = VAL_RE.get_or_init(|| Regex::new(r#"value=["']([a-zA-Z0-9]+)["']"#).unwrap());

    let tag = input_re.find(html)?.as_str();
    let caps = val_re.captures(tag)?;
    Some(caps.get(1)?.as_str().to_string())
}

/// Extract unread Notifications (`NavigationMessages`) and Notes (`NavigationNotecount`)
/// from an authenticated F-List homepage HTML response (matching Horizon's `note-checker.ts`).
pub fn parse_site_note_counts(html: &str) -> SiteNoteCounts {
    static MSG_RE: OnceLock<Regex> = OnceLock::new();
    static NOTE_RE: OnceLock<Regex> = OnceLock::new();
    let msg_re = MSG_RE
        .get_or_init(|| Regex::new(r#"(?is)NavigationMessages.*?([0-9]+)\s+Messages?"#).unwrap());
    let note_re = NOTE_RE
        .get_or_init(|| Regex::new(r#"(?is)NavigationNotecount.*?([0-9]+)\s+Notes?"#).unwrap());

    let unread_messages = msg_re
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<usize>().ok())
        .unwrap_or(0);
    let unread_notes = note_re
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<usize>().ok())
        .unwrap_or(0);

    SiteNoteCounts {
        unread_messages,
        unread_notes,
    }
}

/// Authenticate to F-List's website and scrape the current unread Notifications & Notes counts.
pub async fn fetch_site_note_counts(
    account: &str,
    password: &str,
) -> Result<SiteNoteCounts, ApiError> {
    if account.trim().is_empty() || password.is_empty() {
        return Err(ApiError::Server("Missing F-List credentials".into()));
    }

    let client = reqwest::Client::builder()
        .user_agent(format!("F-Chat-RS/{CLIENT_VERSION}"))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;

    let mut jar: HashMap<String, String> = HashMap::new();

    // 1. GET / to obtain initial session cookie & CSRF token
    let init_resp = client.get(SITE_BASE_URL).send().await?;
    collect_cookies(init_resp.headers(), &mut jar);
    let init_body = init_resp.text().await?;
    let csrf = parse_csrf_token(&init_body)
        .ok_or_else(|| ApiError::Server("Missing F-List csrf_token on homepage".into()))?;

    // 2. POST /action/script_login.php with credentials + CSRF token (expects 302 redirect)
    let login_url = format!("{SITE_BASE_URL}action/script_login.php");
    let mut login_req = client
        .post(&login_url)
        .form(&[
            ("username", account),
            ("password", password),
            ("csrf_token", csrf.as_str()),
        ]);
    let cookie_hdr = format_cookie_header(&jar);
    if !cookie_hdr.is_empty() {
        login_req = login_req.header(COOKIE, cookie_hdr);
    }
    let login_resp = login_req.send().await?;
    collect_cookies(login_resp.headers(), &mut jar);
    if !login_resp.status().is_redirection() && !login_resp.status().is_success() {
        return Err(ApiError::Server(format!(
            "F-List web login returned HTTP {}",
            login_resp.status()
        )));
    }

    // 3. GET / authenticated to read NavigationMessages and NavigationNotecount
    let mut home_req = client.get(SITE_BASE_URL);
    let cookie_hdr2 = format_cookie_header(&jar);
    if !cookie_hdr2.is_empty() {
        home_req = home_req.header(COOKIE, cookie_hdr2);
    }
    let home_resp = home_req.send().await?;
    let home_body = home_resp.text().await?;
    Ok(parse_site_note_counts(&home_body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_csrf_token() {
        let html = r#"<form><input type="hidden" name="csrf_token" value="AbC123XyZ9" /></form>"#;
        assert_eq!(parse_csrf_token(html).as_deref(), Some("AbC123XyZ9"));
    }

    #[test]
    fn test_parse_site_note_counts() {
        let html = r#"
            <a id="NavigationMessages" href="/messages.php"><span>14 Messages</span></a>
            <a id="NavigationNotecount" href="/read_notes.php"><span>2 Notes</span></a>
        "#;
        let counts = parse_site_note_counts(html);
        assert_eq!(
            counts,
            SiteNoteCounts {
                unread_messages: 14,
                unread_notes: 2
            }
        );

        let singular = r#"<a id="NavigationMessages">1 Message</a><a id="NavigationNotecount">1 Note</a>"#;
        assert_eq!(
            parse_site_note_counts(singular),
            SiteNoteCounts {
                unread_messages: 1,
                unread_notes: 1
            }
        );
    }
}
