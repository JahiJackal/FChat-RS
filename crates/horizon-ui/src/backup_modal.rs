//! Dedicated Import, Export & Automated Backup modal (`ActiveModal::ImportBackup`).

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::theme::ThemePalette;
use chrono::{Local, TimeZone};
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Vec2};
use fchat_storage::{
    default_data_dir, AutoBackupFrequency, BackupExportOptions, GeneralSettings,
};
use std::path::PathBuf;

const BACKUP_CATEGORIES: &[(usize, &str)] = &[
    (0, "Import"),
    (1, "Export"),
    (2, "Automated Backups"),
];

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn format_unix_local(ts: i64) -> String {
    Local
        .timestamp_opt(ts, 0)
        .single()
        .map(|dt| dt.format("%b %-d, %Y at %H:%M").to_string())
        .unwrap_or_else(|| "Unknown".to_string())
}

pub fn show_backup_center_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    // Lazily scan local export inventory & existing auto-backups on first open
    if !modals.backup_inventory_loaded {
        modals.backup_inventory_loaded = true;
        actions.push(ModalAction::RefreshBackupInventory);
    }

    let mut open = true;
    show_centered_modal(
        ctx,
        "backup_center_modal",
        "Backups",
        [820.0, 580.0],
        palette,
        &mut open,
        |ui| {
            let total_w = ui.available_width();
            let total_h = ui.available_height();
            let body_h = (total_h - 6.0).max(260.0);
            let sidebar_w = 195.0_f32.min(total_w * 0.28).max(150.0);
            let gap = 12.0_f32;
            let right_w = (total_w - sidebar_w - gap).max(340.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // ─── LEFT CATEGORY SIDEBAR (matches Settings modal) ────────
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_w, body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.sidebar_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(8))
                            .show(ui, |ui| {
                                ui.set_width(sidebar_w - 16.0);
                                ui.set_min_height(body_h - 16.0);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for &(idx, label) in BACKUP_CATEGORIES {
                                        let active = modals.backup_tab == idx;
                                        let btn_w = ui.available_width();
                                        let (rect, resp) = ui.allocate_exact_size(
                                            Vec2::new(btn_w, 34.0),
                                            Sense::click(),
                                        );
                                        let fill = if active {
                                            palette.accent
                                        } else if resp.hovered() {
                                            palette.panel_bg
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        if fill != Color32::TRANSPARENT {
                                            ui.painter().rect_filled(rect, 7.0, fill);
                                        }
                                        if active {
                                            ui.painter().rect_stroke(
                                                rect,
                                                7.0,
                                                Stroke::new(1.0_f32, palette.accent_hover),
                                                egui::StrokeKind::Inside,
                                            );
                                        }
                                        let text_col = if active {
                                            Color32::WHITE
                                        } else if resp.hovered() {
                                            palette.text_primary
                                        } else {
                                            palette.text_muted
                                        };
                                        let font = if active {
                                            egui::FontId::new(13.5, bold_font_family())
                                        } else {
                                            egui::FontId::proportional(13.5)
                                        };
                                        let galley = ui.painter().layout_no_wrap(
                                            label.to_string(),
                                            font,
                                            text_col,
                                        );
                                        let text_pos = egui::pos2(
                                            rect.min.x + 12.0,
                                            rect.center().y - galley.size().y * 0.5,
                                        );
                                        ui.painter().galley(text_pos, galley, text_col);
                                        if resp.clicked() {
                                            modals.backup_tab = idx;
                                            if idx == 1 || idx == 2 {
                                                actions.push(ModalAction::RefreshBackupInventory);
                                            }
                                        }
                                    }

                                    ui.with_layout(
                                        egui::Layout::bottom_up(egui::Align::LEFT),
                                        |ui| {
                                            ui.label(
                                                RichText::new("Horizon v2 compatible")
                                                    .small()
                                                    .color(palette.text_muted),
                                            );
                                        },
                                    );
                                });
                            });
                    },
                );

                // ─── RIGHT CONTENT PANE ────────────────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(right_w, body_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        let cat_title = BACKUP_CATEGORIES
                            .iter()
                            .find(|(i, _)| *i == modals.backup_tab)
                            .map(|(_, l)| *l)
                            .unwrap_or("Backups");
                        ui.label(
                            RichText::new(cat_title)
                                .family(bold_font_family())
                                .size(16.0)
                                .color(palette.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        let scroll_reserve = ui.spacing().scroll.bar_width
                            + ui.spacing().scroll.bar_inner_margin
                            + ui.spacing().scroll.bar_outer_margin
                            + 6.0;
                        let content_w = (right_w - scroll_reserve).max(300.0);
                        let scroll_h = (body_h - 38.0).max(200.0);

                        ScrollArea::vertical()
                            .id_salt(("backup_content_scroll", modals.backup_tab))
                            .max_height(scroll_h)
                            .show(ui, |ui| {
                                ui.set_width(content_w);
                                ui.spacing_mut().item_spacing.y = 5.0;
                                match modals.backup_tab {
                                    0 => render_import_tab(ui, modals, palette, actions),
                                    1 => render_export_tab(ui, modals, palette, actions),
                                    2 => render_auto_backup_tab(
                                        ui, modals, general, palette, actions,
                                    ),
                                    _ => {}
                                }
                            });
                    },
                );
            });
        },
    );

    if !open {
        modals.active = ActiveModal::None;
    }
}

fn render_import_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.label(
        RichText::new(
            "Restore a Feather backup (.zip) or migrate from a Horizon / F-Chat RS backup archive (.zip). Supports v2 JSON logs and v1 binary logs.",
        )
        .small()
        .color(palette.text_muted),
    );
    ui.add_space(6.0);

    ui.horizontal(|ui| {
        let input_w = (ui.available_width() - 170.0).max(200.0);
        ui.add_enabled(
            !modals.backup_in_progress,
            egui::TextEdit::singleline(&mut modals.backup_path_input)
                .hint_text("/path/to/feather-backup.zip or horizon-export.zip")
                .desired_width(input_w),
        );
        if ui
            .add_enabled(!modals.backup_in_progress, egui::Button::new("📂 Browse..."))
            .clicked()
        {
            actions.push(ModalAction::PickBackupFile);
        }
        if ui
            .add_enabled(
                !modals.backup_in_progress && !modals.backup_path_input.trim().is_empty(),
                egui::Button::new("Inspect"),
            )
            .clicked()
        {
            let p = PathBuf::from(modals.backup_path_input.trim());
            actions.push(ModalAction::InspectBackup(p));
        }
    });

    if let Some(err) = &modals.backup_error {
        ui.add_space(6.0);
        ui.colored_label(palette.danger, err);
    }

    if modals.backup_in_progress {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Importing backup archive...");
        });
        return;
    }

    if let Some(rep) = &modals.backup_report {
        ui.add_space(8.0);
        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.success))
            .inner_margin(egui::Margin::same(10))
            .corner_radius(6.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("✓ Backup Import Complete!")
                        .strong()
                        .color(palette.success),
                );
                ui.label(format!("Characters imported: {}", rep.characters_imported));
                ui.label(format!(
                    "Log conversations imported: {} ({} total messages)",
                    rep.log_conversations_imported, rep.log_messages_imported
                ));
                ui.label(format!(
                    "Character settings files imported: {}",
                    rep.settings_updated
                ));
                if rep.general_settings_imported {
                    ui.label("General / global settings updated.");
                }
                if !rep.warnings.is_empty() {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Warnings ({}):", rep.warnings.len()))
                            .small()
                            .color(palette.warning),
                    );
                    for w in rep.warnings.iter().take(5) {
                        ui.label(RichText::new(w).small().color(palette.text_muted));
                    }
                }
                ui.add_space(6.0);
                if ui.button("📜 Open Log Viewer").clicked() {
                    modals.log_loaded_key.clear();
                    modals.log_char.clear();
                    modals.log_conv_key.clear();
                    modals.active = ActiveModal::LogViewer;
                }
            });
    }

    if let (Some(insp), Some(opts)) = (&modals.backup_inspection, &mut modals.backup_options) {
        ui.add_space(6.0);
        egui::Frame::new()
            .fill(palette.sidebar_bg)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let summary = if let Some(m) = &insp.manifest {
                    let source = if m.app == "feather" || m.app == "fchat-rs" {
                        "Feather Backup"
                    } else {
                        "Horizon Backup"
                    };
                    format!(
                        "{source} v{} • Created {} • {} files in archive",
                        m.version, m.created_at, insp.total_entries
                    )
                } else {
                    format!(
                        "Legacy Horizon Backup (no manifest) • {} files in archive",
                        insp.total_entries
                    )
                };
                ui.label(RichText::new(summary).small().strong().color(palette.accent_hover));
            });

        ui.add_space(6.0);
        ui.label(RichText::new("Data Categories to Import:").strong());
        ui.horizontal_wrapped(|ui| {
            if insp.has_general_settings || insp.has_global_char_settings {
                ui.checkbox(&mut opts.include_general_settings, "General / Global Settings");
            }
            if insp.characters.iter().any(|c| c.has_logs) {
                ui.checkbox(&mut opts.include_logs, "Chat Logs");
            }
            if insp.characters.iter().any(|c| c.has_pinned) {
                ui.checkbox(&mut opts.include_pinned, "Pinned Channels & PMs");
            }
            if insp.characters.iter().any(|c| c.has_ads) {
                ui.checkbox(&mut opts.include_ads, "Ad Center Ads");
            }
            if insp.characters.iter().any(|c| c.has_eicons) {
                ui.checkbox(&mut opts.include_eicons, "Favorite EIcons");
            }
            if insp.characters.iter().any(|c| c.has_recents) {
                ui.checkbox(&mut opts.include_recents, "Recent Conversations");
            }
            if insp.characters.iter().any(|c| c.has_hidden) {
                ui.checkbox(&mut opts.include_hidden, "Hidden Users");
            }
            if insp.characters.iter().any(|c| c.has_settings) {
                ui.checkbox(&mut opts.include_character_settings, "Character Settings & Groups");
            }
        });

        if opts.include_logs {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Existing logs:").small().color(palette.text_muted));
                ui.radio_value(
                    &mut opts.merge_logs,
                    true,
                    "Merge & deduplicate chronologically (Recommended)",
                );
                ui.radio_value(&mut opts.merge_logs, false, "Overwrite existing");
            });
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Characters ({}):", insp.characters.len())).strong(),
            );
            if ui.small_button("Select All").clicked() {
                opts.selected_characters =
                    insp.characters.iter().map(|c| c.name.clone()).collect();
            }
            if ui.small_button("Select None").clicked() {
                opts.selected_characters.clear();
            }
        });

        ScrollArea::vertical()
            .id_salt("backup_import_chars")
            .max_height(165.0)
            .show(ui, |ui| {
                for ch in &insp.characters {
                    let mut sel = opts.selected_characters.contains(&ch.name);
                    ui.horizontal(|ui| {
                        if ui
                            .checkbox(&mut sel, RichText::new(&ch.name).strong())
                            .changed()
                        {
                            if sel {
                                opts.selected_characters.insert(ch.name.clone());
                            } else {
                                opts.selected_characters.remove(&ch.name);
                            }
                        }
                        let mut badges = Vec::new();
                        if ch.has_logs {
                            badges.push(format!("Logs ({})", ch.log_file_count));
                        }
                        if ch.has_pinned {
                            badges.push("Pinned".into());
                        }
                        if ch.has_ads {
                            badges.push("Ads".into());
                        }
                        if ch.has_eicons {
                            badges.push("EIcons".into());
                        }
                        if ch.has_settings {
                            badges.push("Settings".into());
                        }
                        ui.label(
                            RichText::new(badges.join(" • "))
                                .small()
                                .color(palette.text_muted),
                        );
                    });
                }
            });

        ui.add_space(4.0);
        ui.separator();
        let can_run = !opts.selected_characters.is_empty() || opts.include_general_settings;
        if ui
            .add_enabled(
                can_run,
                egui::Button::new(RichText::new("📥 Start Import").strong().color(Color32::WHITE))
                    .fill(palette.accent)
                    .min_size(Vec2::new(140.0, 30.0)),
            )
            .clicked()
        {
            actions.push(ModalAction::RunBackupImport {
                path: insp.zip_path.clone(),
                options: opts.clone(),
            });
        }
    }
}

fn render_export_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(
                "Create a compressed .zip backup of your settings, character data, and chat logs.",
            )
            .small()
            .color(palette.text_muted),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button("🔄 Refresh").clicked() {
                actions.push(ModalAction::RefreshBackupInventory);
            }
        });
    });
    ui.add_space(6.0);

    if modals.export_in_progress {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Exporting backup archive...");
        });
        return;
    }

    if let Some(err) = &modals.export_error {
        ui.colored_label(palette.danger, err);
        ui.add_space(4.0);
    }

    if let Some(rep) = &modals.export_report {
        egui::Frame::new()
            .fill(palette.panel_bg)
            .stroke(Stroke::new(1.0_f32, palette.success))
            .inner_margin(egui::Margin::same(10))
            .corner_radius(6.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new("✓ Backup Export Complete!")
                        .strong()
                        .color(palette.success),
                );
                ui.label(
                    RichText::new(format!("Saved to: {}", rep.zip_path.display()))
                        .small()
                        .color(palette.text_primary),
                );
                ui.label(
                    RichText::new(format!(
                        "{} characters • {} log conversations • {} files ({})",
                        rep.characters_exported,
                        rep.log_files_exported,
                        rep.total_files,
                        format_bytes(rep.archive_bytes)
                    ))
                    .small()
                    .color(palette.text_muted),
                );
            });
        ui.add_space(6.0);
    }

    let Some(inv) = modals.local_backup_inventory.clone() else {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Scanning local Feather data...");
        });
        return;
    };

    let opts = modals
        .export_options
        .get_or_insert_with(|| BackupExportOptions::all_from_inventory(&inv));

    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!(
                    "Local Data Found: {} character(s) • {} log conversation(s) • {} total logs",
                    inv.characters.len(),
                    inv.total_log_files,
                    format_bytes(inv.total_log_bytes)
                ))
                .small()
                .strong()
                .color(palette.accent_hover),
            );
        });

    ui.add_space(6.0);
    ui.label(RichText::new("What to Include:").strong());
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut opts.include_general_settings,
            "General & App Settings",
        );
        ui.checkbox(&mut opts.include_logs, "Chat Logs");
        ui.checkbox(
            &mut opts.include_character_settings,
            "Character Settings (Pinned, Ads, EIcons, Groups)",
        );
    });

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("Characters ({}):", inv.characters.len())).strong(),
        );
        if ui.small_button("Select All").clicked() {
            opts.selected_characters = inv.characters.iter().map(|c| c.name.clone()).collect();
        }
        if ui.small_button("Select None").clicked() {
            opts.selected_characters.clear();
        }
    });

    ScrollArea::vertical()
        .id_salt("backup_export_chars")
        .max_height(190.0)
        .show(ui, |ui| {
            if inv.characters.is_empty() {
                ui.label(
                    RichText::new("No local character data found yet.")
                        .small()
                        .italics()
                        .color(palette.text_muted),
                );
            }
            for ch in &inv.characters {
                let mut sel = opts.selected_characters.contains(&ch.name);
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(&mut sel, RichText::new(&ch.name).strong())
                        .changed()
                    {
                        if sel {
                            opts.selected_characters.insert(ch.name.clone());
                        } else {
                            opts.selected_characters.remove(&ch.name);
                        }
                    }
                    let mut badges = Vec::new();
                    if ch.log_file_count > 0 {
                        badges.push(format!(
                            "{} logs ({})",
                            ch.log_file_count,
                            format_bytes(ch.log_bytes)
                        ));
                    }
                    if ch.has_settings {
                        badges.push("Settings".into());
                    }
                    ui.label(
                        RichText::new(badges.join(" • "))
                            .small()
                            .color(palette.text_muted),
                    );
                });
            }
        });

    ui.add_space(6.0);
    ui.separator();
    let can_export = opts.include_general_settings
        || (!opts.selected_characters.is_empty()
            && (opts.include_logs || opts.include_character_settings));
    if ui
        .add_enabled(
            can_export,
            egui::Button::new(
                RichText::new("📤 Export Backup (.zip)...")
                    .strong()
                    .color(Color32::WHITE),
            )
            .fill(palette.accent)
            .min_size(Vec2::new(190.0, 30.0)),
        )
        .clicked()
    {
        actions.push(ModalAction::PickExportBackupDest(opts.clone()));
    }
}

fn render_auto_backup_tab(
    ui: &mut egui::Ui,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let default_dir = default_data_dir().join("backups");
    let effective_dir = general
        .auto_backup
        .backup_dir
        .clone()
        .unwrap_or_else(|| default_dir.clone());

    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Automated Backup Schedule")
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label("Backup frequency:");
                egui::ComboBox::from_id_salt("auto_backup_freq_combo")
                    .selected_text(general.auto_backup.frequency.label())
                    .width(190.0)
                    .show_ui(ui, |ui| {
                        for &freq in AutoBackupFrequency::ALL {
                            ui.selectable_value(
                                &mut general.auto_backup.frequency,
                                freq,
                                freq.label(),
                            );
                        }
                    });
                ui.add_space(12.0);
                ui.label("Keep last:");
                ui.add(
                    egui::DragValue::new(&mut general.auto_backup.max_backups_to_keep)
                        .range(1..=50)
                        .suffix(" backups"),
                );
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Backup folder:");
                ui.label(
                    RichText::new(effective_dir.to_string_lossy().as_ref())
                        .small()
                        .color(palette.accent_hover),
                );
            });
            ui.horizontal(|ui| {
                if ui.small_button("📂 Choose Folder...").clicked() {
                    actions.push(ModalAction::PickAutoBackupDir);
                }
                if general.auto_backup.backup_dir.is_some()
                    && ui.small_button("Reset to Default").clicked()
                {
                    general.auto_backup.backup_dir = None;
                    actions.push(ModalAction::RefreshBackupInventory);
                }
                if ui.small_button("🗂 Open Folder").clicked() {
                    let _ = std::fs::create_dir_all(&effective_dir);
                    actions.push(ModalAction::OpenUrl(
                        effective_dir.to_string_lossy().into_owned(),
                    ));
                }
            });

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Include:").small().color(palette.text_muted));
                ui.checkbox(
                    &mut general.auto_backup.include_general_settings,
                    "General Settings",
                );
                ui.checkbox(&mut general.auto_backup.include_logs, "Chat Logs");
                ui.checkbox(
                    &mut general.auto_backup.include_character_settings,
                    "Character Settings",
                );
            });
        });

    ui.add_space(6.0);

    // Status + Manual "Back Up Now" bar
    egui::Frame::new()
        .fill(palette.panel_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let last_str = general
                        .auto_backup
                        .last_backup_unix
                        .map(format_unix_local)
                        .unwrap_or_else(|| "Never".to_string());
                    ui.label(
                        RichText::new(format!("Last automatic backup: {last_str}"))
                            .small()
                            .color(palette.text_primary),
                    );
                    let next_str = match (
                        general.auto_backup.frequency.interval_secs(),
                        general.auto_backup.last_backup_unix,
                    ) {
                        (None, _) => "Disabled".to_string(),
                        (Some(_), None) => "Will run shortly while app is open".to_string(),
                        (Some(secs), Some(last)) => {
                            let next_ts = last.saturating_add(secs);
                            if next_ts <= chrono::Utc::now().timestamp() {
                                "Due now".to_string()
                            } else {
                                format_unix_local(next_ts)
                            }
                        }
                    };
                    ui.label(
                        RichText::new(format!("Next scheduled backup: {next_str}"))
                            .small()
                            .color(palette.text_muted),
                    );
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if modals.auto_backup_in_progress {
                        ui.spinner();
                        ui.label(RichText::new("Backing up...").small());
                    } else if ui
                        .add(
                            egui::Button::new(
                                RichText::new("⏱ Back Up Now").strong().color(Color32::WHITE),
                            )
                            .fill(palette.accent)
                            .min_size(Vec2::new(125.0, 28.0)),
                        )
                        .clicked()
                    {
                        actions.push(ModalAction::RunAutoBackupNow);
                    }
                });
            });

            if let Some((msg, is_err)) = &modals.auto_backup_status {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(msg)
                        .small()
                        .color(if *is_err {
                            palette.danger
                        } else {
                            palette.success
                        }),
                );
            }
        });

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!(
                "Backups in Folder ({}):",
                modals.existing_backups.len()
            ))
            .strong(),
        );
        if ui.small_button("🔄 Refresh").clicked() {
            actions.push(ModalAction::RefreshBackupInventory);
        }
    });

    ScrollArea::vertical()
        .id_salt("auto_backup_list")
        .max_height(165.0)
        .show(ui, |ui| {
            if modals.existing_backups.is_empty() {
                ui.label(
                    RichText::new(
                        "No backups in this folder yet. Click 'Back Up Now' or enable a schedule above.",
                    )
                    .small()
                    .italics()
                    .color(palette.text_muted),
                );
            }
            for entry in modals.existing_backups.clone() {
                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&entry.filename)
                                        .small()
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                ui.label(
                                    RichText::new(format!(
                                        "{} • {}",
                                        format_unix_local(entry.modified_unix),
                                        format_bytes(entry.size_bytes)
                                    ))
                                    .small()
                                    .color(palette.text_muted),
                                );
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("📥 Inspect & Restore").clicked() {
                                        modals.backup_tab = 0;
                                        modals.backup_path_input =
                                            entry.path.to_string_lossy().into_owned();
                                        modals.backup_report = None;
                                        modals.backup_error = None;
                                        actions.push(ModalAction::InspectBackup(entry.path));
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(3.0);
            }
        });
}
