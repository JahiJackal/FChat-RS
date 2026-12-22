use crate::bbcode_render::BBCodeAction;
use crate::media::{fit_media_size, looks_like_media_url, ImageCache, MediaStatus};
use crate::modals::{ModalAction, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};
use fchat_protocol::{gallery_image_url, gallery_thumb_url, CharacterImage};
use fchat_storage::{GalleryMode, GeneralSettings};
use std::collections::HashSet;

pub fn short_url_label(url: &str) -> String {
    if url.len() <= 54 {
        url.to_string()
    } else {
        format!("{}…", &url[..53])
    }
}

/// Attach a consistent right-click context menu to any clickable link (`Copy Link`, `Open in Browser`).
pub fn attach_link_context_menu(
    resp: &egui::Response,
    url: &str,
    action: &mut Option<BBCodeAction>,
) {
    resp.context_menu(|ui| {
        if ui.button("📋 Copy Link").clicked() {
            ui.ctx().copy_text(url.to_string());
            ui.close_menu();
        }
        if ui.button("🌐 Open in Browser").clicked() {
            *action = Some(BBCodeAction::OpenUrl(url.to_string()));
            ui.close_menu();
        }
    });
}

/// Render inline embedded image & video cards below a DM message.
/// Left-clicking an embed expands it in the in-app lightbox; right-clicking offers Copy Link / Open in Browser.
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
                .small_button(
                    RichText::new(format!("▶ Show embed ({})", short_url_label(href)))
                        .color(palette.text_muted),
                )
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
                                    RichText::new(format!(
                                        "Loading media preview ({})...",
                                        short_url_label(href)
                                    ))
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
                let max_w = (ui.available_width() - 8.0).clamp(240.0, 560.0);
                let disp = fit_media_size(size, max_w, 460.0);
                let card_id = ui.make_persistent_id(("dm_embed_card", &embed_key));

                let mut overlay_clicked = false;
                let mut open_browser = false;
                let mut hide_embed = false;

                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(8.0)
                    .inner_margin(egui::Margin::ZERO)
                    .show(ui, |ui| {
                        let resp = ui
                            .add(
                                egui::Image::new((texture.id(), disp))
                                    .corner_radius(7.0)
                                    .sense(Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        let img_rect = resp.rect;

                        let is_hovered = ui
                            .ctx()
                            .pointer_hover_pos()
                            .map(|p| img_rect.contains(p))
                            .unwrap_or(false);
                        let hov_t = ui.ctx().animate_bool_with_time(
                            card_id.with("hov"),
                            is_hovered,
                            0.12,
                        );

                        // Subtle bottom-left badge (always visible for videos; shown on hover for images)
                        if is_video || hov_t > 0.05 {
                            let alpha = if is_video {
                                210u8
                            } else {
                                (195.0 * hov_t) as u8
                            };
                            let badge_txt = if is_video {
                                format!("▶ VIDEO  {}×{}", size[0], size[1])
                            } else {
                                format!("{}×{}", size[0], size[1])
                            };
                            let galley = ui.fonts(|f| {
                                f.layout_no_wrap(
                                    badge_txt,
                                    egui::FontId::proportional(11.0),
                                    Color32::from_rgba_unmultiplied(245, 247, 255, alpha.max(180)),
                                )
                            });
                            let pad = Vec2::new(7.0, 3.0);
                            let pill_sz = galley.size() + pad * 2.0;
                            let pill_rect = egui::Rect::from_min_size(
                                egui::pos2(img_rect.min.x + 8.0, img_rect.max.y - pill_sz.y - 8.0),
                                pill_sz,
                            );
                            ui.painter().rect_filled(
                                pill_rect,
                                5.0,
                                Color32::from_rgba_unmultiplied(10, 12, 20, alpha),
                            );
                            ui.painter().galley(
                                pill_rect.min + pad,
                                galley,
                                Color32::WHITE,
                            );
                        }

                        // Hover-only top-right floating icon buttons (Open in Browser & Hide)
                        if hov_t > 0.05 {
                            let btn_sz = Vec2::splat(26.0);
                            let gap = 5.0_f32;
                            let margin = 8.0_f32;
                            let hide_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    img_rect.max.x - margin - btn_sz.x,
                                    img_rect.min.y + margin,
                                ),
                                btn_sz,
                            );
                            let browser_rect = egui::Rect::from_min_size(
                                egui::pos2(hide_rect.min.x - gap - btn_sz.x, hide_rect.min.y),
                                btn_sz,
                            );

                            let draw_icon_btn = |ui: &mut Ui,
                                                 rect: egui::Rect,
                                                 id_suffix: &str,
                                                 icon: &str,
                                                 tooltip: &str|
                             -> bool {
                                let b_resp = ui
                                    .interact(rect, card_id.with(id_suffix), Sense::click())
                                    .on_hover_text(tooltip)
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                let bg_a = if b_resp.hovered() {
                                    (235.0 * hov_t) as u8
                                } else {
                                    (185.0 * hov_t) as u8
                                };
                                let stroke_a = (120.0 * hov_t) as u8;
                                ui.painter().rect(
                                    rect,
                                    6.0,
                                    Color32::from_rgba_unmultiplied(14, 16, 26, bg_a),
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, stroke_a),
                                    ),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    icon,
                                    egui::FontId::proportional(13.5),
                                    Color32::from_rgba_unmultiplied(
                                        245,
                                        247,
                                        255,
                                        (255.0 * hov_t) as u8,
                                    ),
                                );
                                b_resp.clicked()
                            };

                            if draw_icon_btn(
                                ui,
                                browser_rect,
                                "open_browser",
                                "↗",
                                "Open in browser",
                            ) {
                                open_browser = true;
                                overlay_clicked = true;
                            }
                            if draw_icon_btn(ui, hide_rect, "hide_embed", "✕", "Hide embed") {
                                hide_embed = true;
                                overlay_clicked = true;
                            }
                        }

                        if open_browser {
                            action = Some(BBCodeAction::OpenUrl(href.clone()));
                        } else if hide_embed {
                            collapsed_embeds.insert(embed_key.clone());
                        } else if resp.clicked() && !overlay_clicked {
                            action = Some(BBCodeAction::OpenMediaLightbox(href.clone()));
                        }

                        resp.context_menu(|ui| {
                            if ui.button("📋 Copy Link").clicked() {
                                ui.ctx().copy_text(href.clone());
                                ui.close_menu();
                            }
                            if ui.button("🔍 View Full Size").clicked() {
                                action = Some(BBCodeAction::OpenMediaLightbox(href.clone()));
                                ui.close_menu();
                            }
                            if ui.button("🌐 Open in Browser").clicked() {
                                action = Some(BBCodeAction::OpenUrl(href.clone()));
                                ui.close_menu();
                            }
                            if ui.button("✕ Hide Embed").clicked() {
                                collapsed_embeds.insert(embed_key.clone());
                                ui.close_menu();
                            }
                        });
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
            ui.label(
                RichText::new(short_url_label(href))
                    .small()
                    .color(palette.text_muted),
            );
        }
        MediaStatus::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Loading preview...")
                        .small()
                        .color(palette.text_muted),
                );
            });
            ui.label(RichText::new(href).small().color(palette.text_muted));
        }
        MediaStatus::NotMedia => {
            ui.label(RichText::new(href).small().color(palette.text_primary));
        }
    }
}

/// Fullscreen-ish lightbox overlay for expanding a clicked DM embed (image, GIF, or video preview).
pub fn render_media_lightbox(
    ctx: &egui::Context,
    url: &str,
    zoom: &mut Option<f32>,
    palette: &ThemePalette,
    images: &mut ImageCache,
    actions: &mut Vec<ModalAction>,
) -> bool {
    let mut close_lightbox = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let status = images.get_or_load_media(ctx, url);
    let screen = ctx.screen_rect();

    egui::Area::new(egui::Id::new("horizon_embed_lightbox"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop_resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(8, 10, 18, 228),
            );
            if backdrop_resp.clicked() {
                close_lightbox = true;
            }

            let margin = 24.0_f32;
            let content_rect = screen.shrink(margin);
            let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));

            content_ui.vertical(|ui| {
                // Top controls bar
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(7.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if let MediaStatus::Ready { size, is_video, .. } = &status {
                                let badge = if *is_video { "▶ VIDEO" } else { "🖼 IMAGE" };
                                ui.label(
                                    RichText::new(format!("{badge}  {} × {}", size[0], size[1]))
                                        .small()
                                        .color(if *is_video {
                                            palette.warning
                                        } else {
                                            palette.text_muted
                                        }),
                                );
                                ui.separator();
                            }

                            ui.selectable_value(zoom, None, "Fit");
                            ui.selectable_value(zoom, Some(1.0), "100%");
                            ui.selectable_value(zoom, Some(1.5), "150%");
                            ui.selectable_value(zoom, Some(2.0), "200%");

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("✕ Close").clicked() {
                                        close_lightbox = true;
                                    }
                                    if ui.button("🌐 Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(url.to_string()));
                                    }
                                    if ui.button("📋 Copy Link").clicked() {
                                        ui.ctx().copy_text(url.to_string());
                                    }
                                },
                            );
                        });
                    });

                ui.add_space(8.0);

                let stage_h = (ui.available_height() - 32.0).max(200.0);
                let stage_w = ui.available_width().max(240.0);

                ScrollArea::both()
                    .id_salt(("embed_lightbox_scroll", url))
                    .max_height(stage_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| match status {
                            MediaStatus::Ready { texture, size, .. } => {
                                let disp = match *zoom {
                                    None => fit_media_size(size, stage_w - 16.0, stage_h - 16.0),
                                    Some(z) => {
                                        Vec2::new((size[0] as f32) * z, (size[1] as f32) * z)
                                    }
                                };
                                let img_resp = ui.add(
                                    egui::Image::new((texture.id(), disp))
                                        .corner_radius(6.0)
                                        .sense(Sense::click()),
                                );
                                img_resp.context_menu(|ui| {
                                    if ui.button("📋 Copy Link").clicked() {
                                        ui.ctx().copy_text(url.to_string());
                                        ui.close_menu();
                                    }
                                    if ui.button("🌐 Open in Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(url.to_string()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            MediaStatus::Loading => {
                                ui.add_space(24.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Loading media...");
                                });
                            }
                            MediaStatus::NotMedia => {
                                ui.colored_label(palette.danger, "Could not load media.");
                            }
                        });
                    });

                ui.add_space(4.0);
                ui.label(
                    RichText::new(url)
                        .small()
                        .color(palette.text_muted),
                );
            });
        });

    close_lightbox
}

#[allow(clippy::too_many_arguments)]
pub fn render_profile_gallery(
    ui: &mut egui::Ui,
    max_content_w: f32,
    prof_images: &[CharacterImage],
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    images: &mut ImageCache,
    modals: &mut ModalStates,
    actions: &mut Vec<ModalAction>,
) -> Option<(usize, egui::Rect)> {
    // Strictly reserve space for the vertical scrollbar based on the fixed modal interior width
    let scroll_reserve = ui.spacing().scroll.bar_width
        + ui.spacing().scroll.bar_inner_margin
        + ui.spacing().scroll.bar_outer_margin
        + 10.0;
    let usable_w = (max_content_w - scroll_reserve).max(180.0).floor();

    // Mode switcher & density bar
    egui::Frame::new()
        .fill(palette.sidebar_bg)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(5.0)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let bar_inner_w = (usable_w - 18.0).max(160.0);
            ui.set_width(bar_inner_w);
            ui.set_max_width(bar_inner_w);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("View:")
                        .small()
                        .strong()
                        .color(palette.text_muted),
                );
                for mode in [
                    GalleryMode::HoverGrid,
                    GalleryMode::Thumbnails,
                    GalleryMode::FullView,
                ] {
                    ui.selectable_value(&mut general.gallery_mode, mode, mode.label());
                }

                if general.gallery_mode != GalleryMode::FullView {
                    ui.separator();
                    ui.label(RichText::new("Size:").small().color(palette.text_muted));
                    ui.add(
                        egui::Slider::new(&mut general.gallery_thumb_size, 110.0..=260.0)
                            .show_value(false),
                    );
                }

                ui.separator();
                let hint = match general.gallery_mode {
                    GalleryMode::HoverGrid | GalleryMode::Thumbnails => {
                        "Hover: Full-res • Click: Lightbox • Right-click: Copy link"
                    }
                    GalleryMode::FullView => "Click: Lightbox • Right-click: Copy link",
                };
                ui.label(RichText::new(hint).small().color(palette.text_muted));
            });
        });

    ui.add_space(8.0);

    if prof_images.is_empty() {
        ui.label(
            RichText::new("This character has no gallery images.")
                .italics()
                .color(palette.text_muted),
        );
        return None;
    }

    let mut hovered: Option<(usize, egui::Rect)> = None;

    match general.gallery_mode {
        GalleryMode::HoverGrid | GalleryMode::Thumbnails => {
            let show_captions = general.gallery_mode == GalleryMode::Thumbnails;
            let target_w = general.gallery_thumb_size.clamp(110.0, 260.0);
            let spacing = 8.0_f32;

            // Snap column count & card size strictly inside usable_w so no card can ever clip
            let cols = (((usable_w + spacing) / (target_w + spacing)).floor() as usize).max(1);
            let card_outer_w = ((usable_w - spacing * (cols.saturating_sub(1) as f32))
                / cols as f32)
                .floor()
                .max(72.0);
            let pad = 6.0_f32;
            let img_box_w = (card_outer_w - pad * 2.0).max(48.0);
            let img_box_h = if show_captions {
                (img_box_w * 0.88).round().max(48.0)
            } else {
                img_box_w
            };
            let caption_h = if show_captions { 22.0_f32 } else { 0.0 };
            let card_outer_h = pad * 2.0 + img_box_h + caption_h;

            for (row_idx, row) in prof_images.chunks(cols).enumerate() {
                let (row_rect, _) =
                    ui.allocate_exact_size(Vec2::new(usable_w, card_outer_h), Sense::hover());

                for (col_idx, img) in row.iter().enumerate() {
                    let global_idx = row_idx * cols + col_idx;
                    let thumb_url = gallery_thumb_url(img.id, &img.extension);
                    let full_url = gallery_image_url(img.id, &img.extension);
                    let thumb_status = images.get_or_load_media(ui.ctx(), &thumb_url);

                    let x0 = row_rect.min.x + (col_idx as f32) * (card_outer_w + spacing);
                    let card_rect = egui::Rect::from_min_size(
                        egui::pos2(x0, row_rect.min.y),
                        Vec2::new(card_outer_w, card_outer_h),
                    );
                    let resp = ui.interact(
                        card_rect,
                        ui.id().with(("gal_card", img.id, global_idx)),
                        Sense::click(),
                    );
                    let is_hov = resp.hovered();

                    ui.painter()
                        .rect_filled(card_rect, 6.0, palette.sidebar_bg);
                    ui.painter().rect_stroke(
                        card_rect,
                        6.0,
                        Stroke::new(
                            if is_hov { 1.5_f32 } else { 1.0_f32 },
                            if is_hov {
                                palette.accent_hover
                            } else {
                                palette.border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );

                    let slot_rect = egui::Rect::from_min_size(
                        egui::pos2(card_rect.min.x + pad, card_rect.min.y + pad),
                        Vec2::new(img_box_w, img_box_h),
                    );
                    match thumb_status {
                        MediaStatus::Ready { texture, size, .. } => {
                            let disp = fit_media_size(size, img_box_w, img_box_h);
                            let img_rect =
                                egui::Rect::from_center_size(slot_rect.center(), disp);
                            egui::Image::new((texture.id(), disp))
                                .corner_radius(4.0)
                                .paint_at(ui, img_rect);
                        }
                        MediaStatus::Loading => {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(slot_rect));
                            child.centered_and_justified(|ui| {
                                ui.spinner();
                            });
                        }
                        MediaStatus::NotMedia => {
                            let mut child =
                                ui.new_child(egui::UiBuilder::new().max_rect(slot_rect));
                            child.centered_and_justified(|ui| {
                                ui.label(
                                    RichText::new("Failed")
                                        .small()
                                        .color(palette.text_muted),
                                );
                            });
                        }
                    }

                    if show_captions {
                        let cap_rect = egui::Rect::from_min_size(
                            egui::pos2(card_rect.min.x + pad, slot_rect.max.y + 4.0),
                            Vec2::new(img_box_w, (caption_h - 4.0).max(14.0)),
                        );
                        let caption = if !img.description.trim().is_empty() {
                            img.description.trim().to_string()
                        } else if img.width > 0 && img.height > 0 {
                            format!("{} × {}", img.width, img.height)
                        } else {
                            format!("#{}", img.id)
                        };
                        let mut cap_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(cap_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        cap_ui.set_clip_rect(ui.clip_rect().intersect(cap_rect));
                        cap_ui.add(
                            egui::Label::new(
                                RichText::new(caption)
                                    .small()
                                    .color(palette.text_muted),
                            )
                            .truncate(),
                        );
                    }

                    if is_hov {
                        hovered = Some((global_idx, card_rect));
                    }
                    if resp.clicked() {
                        modals.gallery_lightbox_idx = Some(global_idx);
                        modals.gallery_lightbox_zoom = None;
                    }
                    resp.context_menu(|ui| {
                        if ui.button("📋 Copy Image Link").clicked() {
                            ui.ctx().copy_text(full_url.clone());
                            ui.close_menu();
                        }
                        if ui.button("🔍 View in Lightbox").clicked() {
                            modals.gallery_lightbox_idx = Some(global_idx);
                            modals.gallery_lightbox_zoom = None;
                            ui.close_menu();
                        }
                        if ui.button("🌐 Open in Browser").clicked() {
                            actions.push(ModalAction::OpenUrl(full_url.clone()));
                            ui.close_menu();
                        }
                    });
                }
                ui.add_space(spacing);
            }
        }
        GalleryMode::FullView => {
            let card_inner_w = (usable_w - 22.0).max(160.0);
            let max_w = card_inner_w.min(960.0);
            let max_h = 680.0_f32;

            for (idx, img) in prof_images.iter().enumerate() {
                let full_url = gallery_image_url(img.id, &img.extension);
                let thumb_url = gallery_thumb_url(img.id, &img.extension);
                let full_status = images.get_or_load_media(ui.ctx(), &full_url);

                egui::Frame::new()
                    .fill(palette.sidebar_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(card_inner_w);
                        ui.set_max_width(card_inner_w);
                        ui.vertical_centered(|ui| match full_status {
                            MediaStatus::Ready { texture, size, .. } => {
                                let disp = fit_media_size(size, max_w, max_h);
                                let resp = ui
                                    .add(
                                        egui::Image::new((texture.id(), disp))
                                            .corner_radius(4.0)
                                            .sense(Sense::click()),
                                    )
                                    .on_hover_text("Left-click: Lightbox • Right-click: Copy link");
                                if resp.clicked() {
                                    modals.gallery_lightbox_idx = Some(idx);
                                    modals.gallery_lightbox_zoom = None;
                                }
                                resp.context_menu(|ui| {
                                    if ui.button("📋 Copy Image Link").clicked() {
                                        ui.ctx().copy_text(full_url.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("🔍 View in Lightbox").clicked() {
                                        modals.gallery_lightbox_idx = Some(idx);
                                        modals.gallery_lightbox_zoom = None;
                                        ui.close_menu();
                                    }
                                    if ui.button("🌐 Open in Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(full_url.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            MediaStatus::Loading => {
                                if let MediaStatus::Ready { texture, size, .. } =
                                    images.get_or_load_media(ui.ctx(), &thumb_url)
                                {
                                    let disp = fit_media_size(size, max_w.min(260.0), 220.0);
                                    ui.add(
                                        egui::Image::new((texture.id(), disp)).corner_radius(4.0),
                                    );
                                }
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Loading full resolution...")
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                });
                            }
                            MediaStatus::NotMedia => {
                                ui.label(
                                    RichText::new("Could not load full image.")
                                        .small()
                                        .color(palette.danger),
                                );
                            }
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if !img.description.trim().is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(img.description.trim())
                                            .color(palette.text_primary),
                                    )
                                    .wrap(),
                                );
                            } else if img.width > 0 && img.height > 0 {
                                ui.label(
                                    RichText::new(format!("{} × {}", img.width, img.height))
                                        .small()
                                        .color(palette.text_muted),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("🌐 Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(full_url.clone()));
                                    }
                                    if ui.small_button("📋 Copy Link").clicked() {
                                        ui.ctx().copy_text(full_url.clone());
                                    }
                                    if ui.small_button("🔍 Lightbox").clicked() {
                                        modals.gallery_lightbox_idx = Some(idx);
                                        modals.gallery_lightbox_zoom = None;
                                    }
                                },
                            );
                        });
                    });
                ui.add_space(10.0);
            }
        }
    }

    hovered
}

pub fn render_gallery_hover_preview(
    ctx: &egui::Context,
    img: &CharacterImage,
    card_rect: egui::Rect,
    palette: &ThemePalette,
    images: &mut ImageCache,
) {
    let full_url = gallery_image_url(img.id, &img.extension);
    let thumb_url = gallery_thumb_url(img.id, &img.extension);
    let full_status = images.get_or_load_media(ctx, &full_url);

    let screen = ctx.screen_rect();
    let pad = 16.0_f32;
    let footer_h = if img.description.trim().is_empty() {
        26.0
    } else {
        54.0
    };
    let max_preview_h = (screen.height() - pad * 2.0 - footer_h - 16.0).max(240.0);

    let space_right = (screen.max.x - card_rect.max.x - pad * 2.0).max(0.0);
    let space_left = (card_rect.min.x - screen.min.x - pad * 2.0).max(0.0);
    let side_max_w = space_right.max(space_left);
    let use_side = side_max_w >= 340.0;
    let max_preview_w = if use_side {
        (side_max_w - 16.0).min(screen.width() * 0.68)
    } else {
        (screen.width() * 0.65).max(320.0)
    };

    let (nat_size, tex_and_loading): ([u32; 2], Option<(egui::TextureHandle, bool)>) =
        match full_status {
            MediaStatus::Ready { texture, size, .. } => (size, Some((texture, false))),
            MediaStatus::Loading => {
                let fallback_dims = if img.width > 0 && img.height > 0 {
                    [img.width, img.height]
                } else {
                    [420, 420]
                };
                match images.get_or_load_media(ctx, &thumb_url) {
                    MediaStatus::Ready { texture, size, .. } => {
                        let dims = if img.width > 0 && img.height > 0 {
                            [img.width, img.height]
                        } else {
                            size
                        };
                        (dims, Some((texture, true)))
                    }
                    _ => (fallback_dims, None),
                }
            }
            MediaStatus::NotMedia => ([240, 120], None),
        };

    let disp_size = fit_media_size(nat_size, max_preview_w, max_preview_h);
    let box_w = disp_size.x + 16.0;
    let box_h = disp_size.y + footer_h + 16.0;

    let pos_x = if use_side {
        if space_right >= space_left {
            (card_rect.max.x + 12.0).min(screen.max.x - box_w - pad)
        } else {
            (card_rect.min.x - 12.0 - box_w).max(screen.min.x + pad)
        }
    } else if card_rect.center().x > screen.center().x {
        screen.min.x + pad
    } else {
        (screen.max.x - box_w - pad).max(screen.min.x + pad)
    };
    let pos_y = (card_rect.center().y - box_h * 0.5)
        .clamp(screen.min.y + pad, (screen.max.y - box_h - pad).max(screen.min.y + pad));

    egui::Area::new(egui::Id::new("horizon_gallery_hover_preview"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(egui::pos2(pos_x, pos_y))
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style())
                .fill(palette.panel_bg)
                .stroke(Stroke::new(1.5_f32, palette.accent_hover))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    ui.set_max_width(disp_size.x.max(220.0));
                    if let Some((tex, is_loading_full)) = tex_and_loading {
                        ui.add(egui::Image::new((tex.id(), disp_size)).corner_radius(4.0));
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if is_loading_full {
                                ui.spinner();
                                ui.label(
                                    RichText::new("Loading full resolution...")
                                        .small()
                                        .color(palette.text_muted),
                                );
                            } else {
                                let w = if img.width > 0 { img.width } else { nat_size[0] };
                                let h = if img.height > 0 { img.height } else { nat_size[1] };
                                ui.label(
                                    RichText::new(format!("{w} × {h}"))
                                        .small()
                                        .strong()
                                        .color(palette.text_muted),
                                );
                            }
                        });
                    } else {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Loading full resolution...");
                        });
                    }

                    if !img.description.trim().is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(img.description.trim())
                                    .small()
                                    .color(palette.text_primary),
                            )
                            .wrap(),
                        );
                    }
                });
        });
}

#[allow(clippy::too_many_arguments)]
pub fn render_gallery_lightbox(
    ctx: &egui::Context,
    prof_images: &[CharacterImage],
    idx: usize,
    palette: &ThemePalette,
    images: &mut ImageCache,
    modals: &mut ModalStates,
    actions: &mut Vec<ModalAction>,
) {
    let total = prof_images.len();
    if total == 0 {
        modals.gallery_lightbox_idx = None;
        return;
    }

    if total > 1 {
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
            modals.gallery_lightbox_idx = Some(if idx == 0 { total - 1 } else { idx - 1 });
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
            modals.gallery_lightbox_idx = Some((idx + 1) % total);
            return;
        }
    }

    let img = &prof_images[idx];
    let full_url = gallery_image_url(img.id, &img.extension);
    let thumb_url = gallery_thumb_url(img.id, &img.extension);
    let full_status = images.get_or_load_media(ctx, &full_url);

    let screen = ctx.screen_rect();
    let mut close_lightbox = false;
    let mut next_idx: Option<usize> = None;

    egui::Area::new(egui::Id::new("horizon_gallery_lightbox"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop_resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                0.0,
                Color32::from_rgba_unmultiplied(8, 10, 18, 228),
            );
            if backdrop_resp.clicked() {
                close_lightbox = true;
            }

            let margin = 24.0_f32;
            let content_rect = screen.shrink(margin);
            let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(content_rect));

            content_ui.vertical(|ui| {
                egui::Frame::new()
                    .fill(palette.panel_bg)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(6.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            if total > 1 {
                                if ui.button("◀ Prev").clicked() {
                                    next_idx = Some(if idx == 0 { total - 1 } else { idx - 1 });
                                }
                                ui.label(
                                    RichText::new(format!("{} / {}", idx + 1, total))
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                if ui.button("Next ▶").clicked() {
                                    next_idx = Some((idx + 1) % total);
                                }
                                ui.separator();
                            }

                            if img.width > 0 && img.height > 0 {
                                ui.label(
                                    RichText::new(format!("{} × {}", img.width, img.height))
                                        .small()
                                        .color(palette.text_muted),
                                );
                                ui.separator();
                            }

                            ui.selectable_value(&mut modals.gallery_lightbox_zoom, None, "Fit");
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(1.0),
                                "100%",
                            );
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(1.5),
                                "150%",
                            );
                            ui.selectable_value(
                                &mut modals.gallery_lightbox_zoom,
                                Some(2.0),
                                "200%",
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("✕ Close").clicked() {
                                        close_lightbox = true;
                                    }
                                    if ui.button("🌐 Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(full_url.clone()));
                                    }
                                    if ui.button("📋 Copy URL").clicked() {
                                        ui.ctx().copy_text(full_url.clone());
                                    }
                                },
                            );
                        });
                    });

                ui.add_space(8.0);

                let caption_h = if img.description.trim().is_empty() {
                    0.0
                } else {
                    58.0
                };
                let stage_h = (ui.available_height() - caption_h - 8.0).max(200.0);
                let stage_w = ui.available_width().max(240.0);

                ScrollArea::both()
                    .id_salt(("lightbox_scroll", img.id))
                    .max_height(stage_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| match full_status {
                            MediaStatus::Ready { texture, size, .. } => {
                                let disp = match modals.gallery_lightbox_zoom {
                                    None => fit_media_size(size, stage_w - 16.0, stage_h - 16.0),
                                    Some(z) => {
                                        Vec2::new((size[0] as f32) * z, (size[1] as f32) * z)
                                    }
                                };
                                let img_resp = ui.add(
                                    egui::Image::new((texture.id(), disp))
                                        .corner_radius(4.0)
                                        .sense(Sense::click()),
                                );
                                img_resp.context_menu(|ui| {
                                    if ui.button("📋 Copy Image Link").clicked() {
                                        ui.ctx().copy_text(full_url.clone());
                                        ui.close_menu();
                                    }
                                    if ui.button("🌐 Open in Browser").clicked() {
                                        actions.push(ModalAction::OpenUrl(full_url.clone()));
                                        ui.close_menu();
                                    }
                                });
                            }
                            MediaStatus::Loading => {
                                if let MediaStatus::Ready { texture, size, .. } =
                                    images.get_or_load_media(ui.ctx(), &thumb_url)
                                {
                                    let disp = fit_media_size(size, 300.0, 300.0);
                                    ui.add(
                                        egui::Image::new((texture.id(), disp)).corner_radius(4.0),
                                    );
                                }
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label("Loading full-resolution image...");
                                });
                            }
                            MediaStatus::NotMedia => {
                                ui.colored_label(
                                    palette.danger,
                                    "Could not load full-resolution image.",
                                );
                            }
                        });
                    });

                if !img.description.trim().is_empty() {
                    ui.add_space(8.0);
                    egui::Frame::new()
                        .fill(palette.panel_bg)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(6.0)
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ScrollArea::vertical().max_height(44.0).show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(img.description.trim())
                                            .color(palette.text_primary),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                }
            });
        });

    if let Some(ni) = next_idx {
        modals.gallery_lightbox_idx = Some(ni);
    }
    if close_lightbox {
        modals.gallery_lightbox_idx = None;
    }
}
