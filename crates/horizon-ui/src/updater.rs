//! GitHub Releases update checker & Changelog notification modal.

use crate::fonts::bold_font_family;
use crate::modals::show_centered_modal;
use crate::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Stroke, Vec2};
use fchat_protocol::CLIENT_VERSION;
use serde::Deserialize;

const GITHUB_OWNER: &str = "JahiJackal";
const GITHUB_REPO: &str = "FChat-RS";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub title: String,
    pub changelog: String,
    pub html_url: String,
    pub published_date: Option<String>,
}

#[derive(Debug, Default)]
pub struct UpdateCheckerState {
    pub checking: bool,
    pub available: Option<ReleaseInfo>,
    pub modal_open: bool,
    /// Feedback shown in Settings after a manual check ("You're up to date!" or error).
    pub manual_status: Option<(String, bool)>,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
}

/// Parse a semver string like `"v0.7.0"` or `"0.6.1-beta"` into `(major, minor, patch)`.
pub fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let clean = s.trim().trim_start_matches(|c| c == 'v' || c == 'V');
    let core = clean.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    Some((major, minor, patch))
}

/// Returns `true` if `latest_tag` is strictly newer than `current_version`.
pub fn is_newer_version(current_version: &str, latest_tag: &str) -> bool {
    match (parse_semver(current_version), parse_semver(latest_tag)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Extract the matching `## [x.y.z]` section from a Keep-a-Changelog `CHANGELOG.md`.
pub fn extract_changelog_section(changelog_md: &str, tag_name: &str) -> Option<String> {
    let ver = tag_name.trim().trim_start_matches(|c| c == 'v' || c == 'V');
    let needle = format!("## [{ver}]");
    let mut collecting = false;
    let mut lines = Vec::new();
    for line in changelog_md.lines() {
        let trimmed = line.trim();
        if !collecting {
            if trimmed.starts_with(&needle) {
                collecting = true;
            }
        } else if trimmed.starts_with("## [") || trimmed == "---" {
            break;
        } else {
            lines.push(line);
        }
    }
    let body = lines.join("\n").trim().to_string();
    if body.is_empty() {
        None
    } else {
        Some(body)
    }
}

/// Query GitHub Releases for the latest release of `JahiJackal/FChat-RS`.
/// Returns `Ok(Some(ReleaseInfo))` if a newer version exists, or `Ok(None)` if already up to date.
pub async fn check_latest_github_release() -> Result<Option<ReleaseInfo>, String> {
    let client = reqwest::Client::builder()
        .user_agent(format!("F-Chat-RS/{CLIENT_VERSION}"))
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))?;

    let url = format!("https://api.github.com/repos/{GITHUB_OWNER}/{GITHUB_REPO}/releases/latest");
    let resp = client
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub returned HTTP {}", resp.status()));
    }

    let gh: GhRelease = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse GitHub release: {e}"))?;

    if !is_newer_version(CLIENT_VERSION, &gh.tag_name) {
        return Ok(None);
    }

    // Prefer the curated CHANGELOG.md section from the release tag; fall back to GitHub release body
    let raw_changelog_url = format!(
        "https://raw.githubusercontent.com/{GITHUB_OWNER}/{GITHUB_REPO}/{}/CHANGELOG.md",
        gh.tag_name
    );
    let curated = match client.get(&raw_changelog_url).send().await {
        Ok(r) if r.status().is_success() => r
            .text()
            .await
            .ok()
            .and_then(|md| extract_changelog_section(&md, &gh.tag_name)),
        _ => None,
    };

    let changelog = curated
        .or_else(|| {
            gh.body
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty())
        })
        .unwrap_or_else(|| "See the GitHub release page for full release notes.".to_string());

    let published_date = gh
        .published_at
        .as_deref()
        .and_then(|s| s.split('T').next())
        .map(String::from);

    let title = gh
        .name
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("F-Chat RS {}", gh.tag_name));

    Ok(Some(ReleaseInfo {
        tag_name: gh.tag_name,
        title,
        changelog,
        html_url: gh.html_url,
        published_date,
    }))
}

pub enum UpdateModalAction {
    None,
    OpenUrl(String),
    SkipVersion(String),
}

/// Render the centered "Update Available & Changelog" modal.
pub fn render_update_modal(
    ctx: &egui::Context,
    state: &mut UpdateCheckerState,
    palette: &ThemePalette,
) -> UpdateModalAction {
    if !state.modal_open {
        return UpdateModalAction::None;
    }
    let Some(rel) = state.available.clone() else {
        state.modal_open = false;
        return UpdateModalAction::None;
    };

    let mut action = UpdateModalAction::None;
    let mut open = true;
    let mut close_clicked = false;
    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.72).clamp(520.0, 680.0);
    let modal_h = (screen.height() * 0.76).clamp(420.0, 580.0);

    show_centered_modal(
        ctx,
        "fchat_rs_update_modal",
        format!("Update Available — {}", rel.title),
        [modal_w, modal_h],
        palette,
        &mut open,
        |ui| {
            // Version badge header
            egui::Frame::new()
                .fill(Color32::from_rgba_unmultiplied(
                    palette.success.r(),
                    palette.success.g(),
                    palette.success.b(),
                    26,
                ))
                .stroke(Stroke::new(1.0_f32, palette.success))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(format!("v{CLIENT_VERSION}  →  {}", rel.tag_name))
                                .family(bold_font_family())
                                .size(14.5)
                                .color(palette.success),
                        );
                        if let Some(date) = &rel.published_date {
                            ui.label(
                                RichText::new(format!("•  Released {date}"))
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }
                    });
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new("What's New (Changelog)")
                    .family(bold_font_family())
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);

            let scroll_h = (ui.available_height() - 48.0).max(160.0);
            let scroll_reserve = ui.spacing().scroll.bar_width
                + ui.spacing().scroll.bar_inner_margin
                + ui.spacing().scroll.bar_outer_margin
                + 8.0;
            let body_w = (ui.available_width() - scroll_reserve).max(260.0);

            egui::Frame::new()
                .fill(palette.sidebar_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ScrollArea::vertical()
                        .id_salt("update_changelog_scroll")
                        .max_height(scroll_h)
                        .show(ui, |ui| {
                            ui.set_width(body_w);
                            render_markdown_changelog(ui, &rel.changelog, palette);
                        });
                });

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("🌐 Open Release Page")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent)
                        .min_size(Vec2::new(165.0, 30.0)),
                    )
                    .clicked()
                {
                    action = UpdateModalAction::OpenUrl(rel.html_url.clone());
                }

                if ui.button("Remind Me Later").clicked() {
                    close_clicked = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(
                            RichText::new("Skip This Version")
                                .small()
                                .color(palette.text_muted),
                        )
                        .clicked()
                    {
                        action = UpdateModalAction::SkipVersion(rel.tag_name.clone());
                        close_clicked = true;
                    }
                });
            });
        },
    );

    if !open || close_clicked || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.modal_open = false;
    }

    action
}

/// Clean lightweight markdown renderer for GitHub / Keep-a-Changelog release notes.
fn render_markdown_changelog(ui: &mut egui::Ui, md: &str, palette: &ThemePalette) {
    ui.spacing_mut().item_spacing.y = 4.0;
    for raw_line in md.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            ui.add_space(3.0);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            ui.add_space(4.0);
            ui.label(
                RichText::new(h)
                    .family(bold_font_family())
                    .size(13.5)
                    .color(palette.accent_hover),
            );
        } else if let Some(h) = trimmed.strip_prefix("## ") {
            ui.add_space(4.0);
            ui.label(
                RichText::new(h)
                    .family(bold_font_family())
                    .size(14.5)
                    .color(palette.text_primary),
            );
        } else if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            let indent = if raw_line.starts_with("  ") { 16.0 } else { 4.0 };
            ui.horizontal_top(|ui| {
                ui.add_space(indent);
                ui.label(RichText::new("•").color(palette.accent_hover));
                render_inline_bold_text(ui, item, palette);
            });
        } else {
            render_inline_bold_text(ui, trimmed, palette);
        }
    }
}

fn render_inline_bold_text(ui: &mut egui::Ui, line: &str, palette: &ThemePalette) {
    let mut job = egui::text::LayoutJob::default();
    let normal_fmt = egui::TextFormat {
        font_id: egui::FontId::proportional(13.0),
        color: palette.text_primary,
        ..Default::default()
    };
    let bold_fmt = egui::TextFormat {
        font_id: egui::FontId::new(13.0, bold_font_family()),
        color: palette.text_primary,
        ..Default::default()
    };
    let code_fmt = egui::TextFormat {
        font_id: egui::FontId::monospace(12.0),
        color: palette.accent_hover,
        ..Default::default()
    };

    let mut bold = false;
    for part in line.split("**") {
        if bold {
            job.append(part, 0.0, bold_fmt.clone());
        } else {
            let mut in_code = false;
            for cpart in part.split('`') {
                job.append(
                    cpart,
                    0.0,
                    if in_code {
                        code_fmt.clone()
                    } else {
                        normal_fmt.clone()
                    },
                );
                in_code = !in_code;
            }
        }
        bold = !bold;
    }
    ui.add(egui::Label::new(job).wrap());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("0.6.0", "v0.7.0"));
        assert!(is_newer_version("0.6.0", "v0.6.1"));
        assert!(is_newer_version("0.6.0", "1.0.0"));
        assert!(!is_newer_version("0.6.0", "v0.6.0"));
        assert!(!is_newer_version("0.6.0", "v0.5.9"));
    }

    #[test]
    fn test_extract_changelog_section() {
        let md = "# Changelog\n\n## [0.7.0] - 2026-12-18\n\n### Added\n- Cool feature\n\n---\n\n## [0.6.0] - 2026-12-17\n- Old\n";
        let sec = extract_changelog_section(md, "v0.7.0").unwrap();
        assert!(sec.contains("Cool feature"));
        assert!(!sec.contains("Old"));
    }
}
