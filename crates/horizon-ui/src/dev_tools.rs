//! Local-only Dev Tools & live memory inspector.
//! Compiled ONLY in debug builds (`cfg(debug_assertions)`) or when `--features dev-tools` is enabled.
//! Stripped completely from public release builds.

use crate::fonts::bold_font_family;
use crate::media::ImageCacheStats;
use crate::theme::ThemePalette;
use egui::{Color32, RichText, Stroke};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct ProcMemSnapshot {
    pub rss_kb: u64,
    pub pss_kb: u64,
    pub rss_anon_kb: u64,
    pub rss_file_kb: u64,
    pub shared_clean_kb: u64,
    pub threads: u32,
    pub available: bool,
}

#[derive(Debug, Clone, Default)]
pub struct AppMemSummary {
    pub open_tabs: usize,
    pub connected_tabs: usize,
    pub open_pms: usize,
    pub open_channels: usize,
    pub total_messages_in_ram: usize,
    pub shared_online_chars: usize,
    pub shared_user_ads: usize,
    pub cached_profiles: usize,
    pub eicon_index_len: usize,
}

pub struct DevToolsState {
    pub open: bool,
    last_sample_at: Option<Instant>,
    proc_mem: ProcMemSnapshot,
    image_stats: ImageCacheStats,
}

impl Default for DevToolsState {
    fn default() -> Self {
        Self {
            open: false,
            last_sample_at: None,
            proc_mem: ProcMemSnapshot::default(),
            image_stats: ImageCacheStats::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevToolsAction {
    None,
    ClearImageCache,
}

impl DevToolsState {
    pub fn refresh_if_due(&mut self, force: bool, image_stats_fn: impl FnOnce() -> ImageCacheStats) {
        let due = force
            || self
                .last_sample_at
                .map(|t| t.elapsed() >= Duration::from_secs(1))
                .unwrap_or(true);
        if due {
            self.proc_mem = sample_proc_memory();
            self.image_stats = image_stats_fn();
            self.last_sample_at = Some(Instant::now());
        }
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        summary: &AppMemSummary,
        palette: &ThemePalette,
    ) -> DevToolsAction {
        if !self.open {
            return DevToolsAction::None;
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        let mut action = DevToolsAction::None;
        let mut open = self.open;

        egui::Window::new("Feather Dev Tools (F12)")
            .id(egui::Id::new("feather_dev_tools_window"))
            .open(&mut open)
            .resizable(true)
            .default_size([460.0, 520.0])
            .min_size([360.0, 320.0])
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("feather_dev_tools_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        // ── Process Memory ───────────────────────────────────
                        section_header(ui, "Process Memory", palette);
                        if self.proc_mem.available {
                            egui::Grid::new("dev_proc_mem_grid")
                                .num_columns(2)
                                .spacing([16.0, 4.0])
                                .show(ui, |ui| {
                                    metric_row(ui, "Total RSS", &fmt_kb(self.proc_mem.rss_kb), palette.accent_hover, palette);
                                    metric_row(ui, "PSS (proportional)", &fmt_kb(self.proc_mem.pss_kb), palette.text_primary, palette);
                                    metric_row(ui, "Private Heap (RssAnon)", &fmt_kb(self.proc_mem.rss_anon_kb), palette.warning, palette);
                                    metric_row(ui, "Shared Libs (Shared_Clean)", &fmt_kb(self.proc_mem.shared_clean_kb), palette.text_muted, palette);
                                    metric_row(ui, "File-backed (RssFile)", &fmt_kb(self.proc_mem.rss_file_kb), palette.text_muted, palette);
                                    metric_row(ui, "Threads", &self.proc_mem.threads.to_string(), palette.text_muted, palette);
                                });
                        } else {
                            ui.label(
                                RichText::new("Process RSS/PSS sampling is available on Linux (/proc/self).")
                                    .small()
                                    .color(palette.text_muted),
                            );
                        }

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);

                        // ── Image & Texture Cache ────────────────────────────
                        section_header(ui, "Image & Texture Cache (Decoded RGBA)", palette);
                        let st = &self.image_stats;
                        egui::Grid::new("dev_img_cache_grid")
                            .num_columns(2)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                metric_row(
                                    ui,
                                    "Total Loaded",
                                    &format!("{} textures ({})", st.total_count, fmt_bytes(st.total_bytes)),
                                    palette.accent_hover,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Avatars",
                                    &format!("{} ({})", st.avatar_count, fmt_bytes(st.avatar_bytes)),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "EIcons",
                                    &format!("{} ({})", st.eicon_count, fmt_bytes(st.eicon_bytes)),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Embeds / Portraits",
                                    &format!("{} ({})", st.external_count, fmt_bytes(st.external_bytes)),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Animated (multi-frame)",
                                    &format!("{} ({} frames, {})", st.animated_count, st.animated_frames, fmt_bytes(st.animated_bytes)),
                                    palette.warning,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "In-flight / Queued / Failed",
                                    &format!("{} / {} / {}", st.in_flight, st.pending_fetches, st.failed_count),
                                    palette.text_muted,
                                    palette,
                                );
                            });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Purge Texture Cache").clicked() {
                                action = DevToolsAction::ClearImageCache;
                                self.last_sample_at = None;
                            }
                            if ui.button("Refresh Now").clicked() {
                                self.last_sample_at = None;
                            }
                        });

                        if !st.top_heaviest.is_empty() {
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("Top 10 Heaviest Loaded Textures:")
                                    .small()
                                    .family(bold_font_family())
                                    .color(palette.text_muted),
                            );
                            ui.add_space(2.0);
                            for entry in &st.top_heaviest {
                                let short_key = if entry.key.len() > 48 {
                                    format!("{}…", &entry.key[..48])
                                } else {
                                    entry.key.clone()
                                };
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(fmt_bytes(entry.bytes))
                                            .small()
                                            .monospace()
                                            .color(palette.warning),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{}×{} ({}f)  {}",
                                            entry.size[0], entry.size[1], entry.frames, short_key
                                        ))
                                        .small()
                                        .color(palette.text_muted),
                                    )
                                    .on_hover_text(&entry.key);
                                });
                            }
                        }

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);

                        // ── App & Session State ──────────────────────────────
                        section_header(ui, "App & Session State", palette);
                        egui::Grid::new("dev_app_state_grid")
                            .num_columns(2)
                            .spacing([16.0, 4.0])
                            .show(ui, |ui| {
                                metric_row(
                                    ui,
                                    "Character Tabs",
                                    &format!("{} connected / {} open", summary.connected_tabs, summary.open_tabs),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Open Conversations",
                                    &format!("{} PMs, {} Channels", summary.open_pms, summary.open_channels),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Messages in RAM",
                                    &summary.total_messages_in_ram.to_string(),
                                    palette.text_primary,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Shared Online Chars",
                                    &summary.shared_online_chars.to_string(),
                                    palette.text_muted,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Shared User Ads",
                                    &summary.shared_user_ads.to_string(),
                                    palette.text_muted,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "Cached Profiles",
                                    &summary.cached_profiles.to_string(),
                                    palette.text_muted,
                                    palette,
                                );
                                metric_row(
                                    ui,
                                    "EIcon Index Entries",
                                    &summary.eicon_index_len.to_string(),
                                    palette.text_muted,
                                    palette,
                                );
                            });
                    });
            });

        self.open = open;
        action
    }
}

fn section_header(ui: &mut egui::Ui, title: &str, palette: &ThemePalette) {
    ui.label(
        RichText::new(title)
            .family(bold_font_family())
            .color(palette.text_primary),
    );
    ui.add_space(4.0);
}

fn metric_row(ui: &mut egui::Ui, label: &str, value: &str, val_col: Color32, palette: &ThemePalette) {
    ui.label(RichText::new(label).small().color(palette.text_muted));
    ui.label(RichText::new(value).small().monospace().color(val_col));
    ui.end_row();
}

fn fmt_kb(kb: u64) -> String {
    let mb = kb as f64 / 1024.0;
    format!("{mb:.1} MB")
}

fn fmt_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.0} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(target_os = "linux")]
fn sample_proc_memory() -> ProcMemSnapshot {
    let mut snap = ProcMemSnapshot::default();
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        snap.available = true;
        for line in status.lines() {
            if let Some(v) = parse_kb_field(line, "VmRSS:") {
                snap.rss_kb = v;
            } else if let Some(v) = parse_kb_field(line, "RssAnon:") {
                snap.rss_anon_kb = v;
            } else if let Some(v) = parse_kb_field(line, "RssFile:") {
                snap.rss_file_kb = v;
            } else if let Some(rest) = line.strip_prefix("Threads:") {
                snap.threads = rest.trim().parse().unwrap_or(0);
            }
        }
    }
    if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for line in rollup.lines() {
            if let Some(v) = parse_kb_field(line, "Pss:") {
                snap.pss_kb = v;
            } else if let Some(v) = parse_kb_field(line, "Shared_Clean:") {
                snap.shared_clean_kb = v;
            }
        }
    }
    snap
}

#[cfg(not(target_os = "linux"))]
fn sample_proc_memory() -> ProcMemSnapshot {
    ProcMemSnapshot::default()
}

#[cfg(target_os = "linux")]
fn parse_kb_field(line: &str, prefix: &str) -> Option<u64> {
    let rest = line.strip_prefix(prefix)?;
    rest.split_whitespace().next()?.parse().ok()
}
