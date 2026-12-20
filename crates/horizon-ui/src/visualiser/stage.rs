//! White comparison stage renderer for the Measurement Visualiser.
//!
//! Guarantees that every SVG silhouette and custom/linked image preserves its exact natural
//! aspect ratio (`draw_w / draw_h == aspect`) while keeping all heights 100% proportional
//! to the dual Metric/Imperial ruler on the left.

use crate::fonts::bold_font_family;
use egui::{Color32, Pos2, Rect, Stroke, TextureHandle};

pub struct StageItem {
    pub title: String,
    pub subtitle: String,
    pub top_cap: Option<String>,
    pub height_cm: f64,
    pub texture: TextureHandle,
    pub aspect: f32,
    pub is_target: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct ComputedSlot {
    pub cx: f32,
    pub draw_w: f32,
    pub draw_h: f32,
}

#[derive(Debug, Clone)]
pub struct StageLayout {
    pub px_per_cm: f64,
    pub scale_max_cm: f64,
    pub slots: Vec<ComputedSlot>,
}

/// Compute aspect-ratio-preserving sizes and horizontal positions for all items on the stage.
/// If the combined natural widths exceed `plot_w`, `px_per_cm` is scaled down uniformly for
/// every item (and the ruler) so nothing is ever horizontally squished or clipped.
pub fn compute_stage_layout(
    item_specs: &[(f64, f32)], // (height_cm, aspect)
    plot_left: f32,
    plot_w: f32,
    plot_h: f32,
) -> StageLayout {
    if item_specs.is_empty() {
        return StageLayout {
            px_per_cm: (plot_h as f64) / 100.0,
            scale_max_cm: 100.0,
            slots: Vec::new(),
        };
    }

    let max_cm = item_specs
        .iter()
        .map(|&(cm, _)| cm)
        .fold(1.0_f64, f64::max);
    let mut scale_max_cm = (max_cm * 1.14).max(1.0);
    let mut px_per_cm = (plot_h as f64) / scale_max_cm;

    let gap = 20.0_f32;
    let total_gaps = (item_specs.len() as f32 + 1.0) * gap;
    let avail_img_w = (plot_w - total_gaps).max(40.0);

    let sum_nat_w: f32 = item_specs
        .iter()
        .map(|&(cm, aspect)| {
            let h = ((cm * px_per_cm) as f32).max(2.0);
            h * aspect.max(0.05)
        })
        .sum();

    if sum_nat_w > avail_img_w && sum_nat_w > 0.0 {
        let shrink = (avail_img_w / sum_nat_w) as f64;
        px_per_cm *= shrink;
        scale_max_cm = (plot_h as f64) / px_per_cm.max(1e-9);
    }

    let dims: Vec<(f32, f32)> = item_specs
        .iter()
        .map(|&(cm, aspect)| {
            let draw_h = ((cm * px_per_cm) as f32).max(2.0);
            let draw_w = (draw_h * aspect.max(0.05)).max(1.0);
            (draw_w, draw_h)
        })
        .collect();

    let sum_w: f32 = dims.iter().map(|&(w, _)| w).sum();
    let free_w = (plot_w - sum_w).max(0.0);
    let slot_gap = free_w / (dims.len() as f32 + 1.0);

    let mut x = plot_left + slot_gap;
    let mut slots = Vec::with_capacity(dims.len());
    for (draw_w, draw_h) in dims {
        let cx = x + draw_w * 0.5;
        slots.push(ComputedSlot { cx, draw_w, draw_h });
        x += draw_w + slot_gap;
    }

    StageLayout {
        px_per_cm,
        scale_max_cm,
        slots,
    }
}

pub fn format_short_metric(cm: f64) -> String {
    if cm >= 10_000.0 {
        format!("{:.0} m", cm / 100.0)
    } else if cm >= 100.0 {
        format!("{:.2} m", cm / 100.0)
    } else {
        format!("{:.1} cm", cm)
    }
}

pub fn format_short_imperial(cm: f64) -> String {
    let total_in = cm / 2.54;
    if total_in >= 1200.0 {
        format!("{:.0} ft", total_in / 12.0)
    } else if total_in >= 12.0 {
        let mut ft = (total_in / 12.0).floor() as u64;
        let mut rem = total_in - (ft as f64) * 12.0;
        if (rem * 10.0).round() >= 120.0 {
            ft += 1;
            rem = 0.0;
        }
        if rem < 0.05 {
            format!("{ft}'")
        } else {
            format!("{ft}'{rem:.1}\"")
        }
    } else {
        format!("{total_in:.1}\"")
    }
}

/// Pick a clean human-friendly ruler step in cm so the vertical axis has ~5–9 tick lines.
fn nice_grid_step_cm(max_cm: f64) -> f64 {
    const STEPS: &[f64] = &[
        1.0, 2.0, 5.0, 10.0, 20.0, 25.0, 50.0, 100.0, 200.0, 250.0, 500.0, 1_000.0, 2_000.0,
        5_000.0, 10_000.0, 20_000.0, 25_000.0, 50_000.0, 100_000.0,
    ];
    let target_step = max_cm / 6.5;
    for &s in STEPS {
        if s >= target_step {
            return s;
        }
    }
    (max_cm / 6.0).max(1.0)
}

/// Paint the white comparison canvas, Metric/Imperial ruler, dashed target height guide,
/// and all aspect-ratio-preserved silhouettes with captions.
pub fn paint_comparison_stage(
    painter: &egui::Painter,
    stage_rect: Rect,
    target_cm: f64,
    items: &[StageItem],
) {
    let white_bg = Color32::from_rgb(252, 252, 253);
    let grid_col = Color32::from_rgb(224, 228, 235);
    let axis_col = Color32::from_rgb(130, 138, 150);
    let ink_col = Color32::from_rgb(18, 20, 26);
    let sub_ink = Color32::from_rgb(82, 90, 104);
    let target_accent = Color32::from_rgb(38, 118, 232);

    painter.rect(
        stage_rect,
        8.0,
        white_bg,
        Stroke::new(1.0_f32, Color32::from_rgb(200, 205, 214)),
        egui::StrokeKind::Inside,
    );

    let ruler_w = 108.0_f32;
    let pad_top = 26.0_f32;
    let pad_right = 20.0_f32;
    let pad_bottom = 56.0_f32;

    let plot_left = stage_rect.min.x + ruler_w;
    let plot_right = stage_rect.max.x - pad_right;
    let plot_top = stage_rect.min.y + pad_top;
    let ground_y = stage_rect.max.y - pad_bottom;
    let plot_h = (ground_y - plot_top).max(60.0);
    let plot_w = (plot_right - plot_left).max(80.0);

    let specs: Vec<(f64, f32)> = items.iter().map(|i| (i.height_cm, i.aspect)).collect();
    let layout = compute_stage_layout(&specs, plot_left, plot_w, plot_h);
    let px_per_cm = layout.px_per_cm;
    let scale_max_cm = layout.scale_max_cm;

    // Horizontal scale markings (Metric + Imperial)
    let step_cm = nice_grid_step_cm(scale_max_cm);
    let mut cur_cm = 0.0_f64;
    while cur_cm <= scale_max_cm + step_cm * 0.01 {
        let y = ground_y - (cur_cm * px_per_cm) as f32;
        if y >= plot_top - 4.0 && y <= ground_y + 1.0 {
            let is_ground = cur_cm <= 0.0001;
            painter.line_segment(
                [Pos2::new(plot_left - 6.0, y), Pos2::new(plot_right, y)],
                Stroke::new(
                    if is_ground { 1.6_f32 } else { 1.0_f32 },
                    if is_ground { ink_col } else { grid_col },
                ),
            );
            let tick_lbl = if is_ground {
                "0".to_string()
            } else {
                format!(
                    "{} / {}",
                    format_short_metric(cur_cm),
                    format_short_imperial(cur_cm)
                )
            };
            let g = painter.layout_no_wrap(
                tick_lbl,
                egui::FontId::proportional(10.5),
                if is_ground { ink_col } else { sub_ink },
            );
            painter.galley(
                Pos2::new(
                    (plot_left - 10.0 - g.size().x).max(stage_rect.min.x + 6.0),
                    y - g.size().y * 0.5,
                ),
                g,
                sub_ink,
            );
        }
        cur_cm += step_cm;
    }

    // Vertical ruler spine
    painter.line_segment(
        [Pos2::new(plot_left, plot_top), Pos2::new(plot_left, ground_y)],
        Stroke::new(1.0_f32, axis_col),
    );

    // Horizontal dashed guide line at the target measurement's exact top height
    let target_h_px = ((target_cm * px_per_cm) as f32).max(2.0);
    let target_top_y = ground_y - target_h_px;
    let mut dx = plot_left;
    while dx < plot_right {
        let seg_end = (dx + 6.0).min(plot_right);
        painter.line_segment(
            [Pos2::new(dx, target_top_y), Pos2::new(seg_end, target_top_y)],
            Stroke::new(1.2_f32, target_accent),
        );
        dx += 11.0;
    }

    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    for (item, slot) in items.iter().zip(layout.slots.iter()) {
        let img_rect = Rect::from_min_max(
            Pos2::new(slot.cx - slot.draw_w * 0.5, ground_y - slot.draw_h),
            Pos2::new(slot.cx + slot.draw_w * 0.5, ground_y),
        );
        painter.image(item.texture.id(), img_rect, uv, Color32::WHITE);

        if let Some(cap_lbl) = &item.top_cap {
            let cap_g = painter.layout_no_wrap(
                cap_lbl.clone(),
                egui::FontId::new(11.5, bold_font_family()),
                target_accent,
            );
            painter.galley(
                Pos2::new(
                    slot.cx - cap_g.size().x * 0.5,
                    (ground_y - slot.draw_h - cap_g.size().y - 3.0).max(stage_rect.min.y + 4.0),
                ),
                cap_g,
                target_accent,
            );
        }

        let title_col = if item.is_target { target_accent } else { ink_col };
        let name_g = painter.layout_no_wrap(
            item.title.clone(),
            egui::FontId::new(if item.is_target { 11.5 } else { 11.0 }, bold_font_family()),
            title_col,
        );
        painter.galley(
            Pos2::new(slot.cx - name_g.size().x * 0.5, ground_y + 7.0),
            name_g,
            title_col,
        );

        let dim_g = painter.layout_no_wrap(
            item.subtitle.clone(),
            egui::FontId::proportional(10.0),
            sub_ink,
        );
        painter.galley(
            Pos2::new(slot.cx - dim_g.size().x * 0.5, ground_y + 23.0),
            dim_g,
            sub_ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stage_layout_preserves_exact_aspect_ratio_even_for_wide_items() {
        // Wide landscape image (3.2:1) alongside a tall human (0.35:1) and a sedan (2.6:1)
        let specs = [(180.0, 3.2), (177.0, 0.35), (145.0, 2.6)];
        let layout = compute_stage_layout(&specs, 100.0, 700.0, 450.0);
        assert_eq!(layout.slots.len(), 3);

        for ((_, expected_aspect), slot) in specs.iter().zip(layout.slots.iter()) {
            let actual_aspect = slot.draw_w / slot.draw_h;
            assert!(
                (actual_aspect - expected_aspect).abs() < 1e-3,
                "aspect ratio distorted: expected {expected_aspect}, got {actual_aspect}"
            );
        }

        // All items must stay within [100.0, 800.0] with zero horizontal overlap
        for i in 0..layout.slots.len() {
            let left = layout.slots[i].cx - layout.slots[i].draw_w * 0.5;
            let right = layout.slots[i].cx + layout.slots[i].draw_w * 0.5;
            assert!(left >= 99.5, "clipped left edge: {left}");
            assert!(right <= 800.5, "clipped right edge: {right}");
            if i + 1 < layout.slots.len() {
                let next_left = layout.slots[i + 1].cx - layout.slots[i + 1].draw_w * 0.5;
                assert!(right <= next_left + 0.1, "items {i} and {} overlapped", i + 1);
            }
        }
    }
}
