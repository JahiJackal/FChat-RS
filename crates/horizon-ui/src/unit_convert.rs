//! Imperial <-> Metric measurement detection and hover conversion tooltips
//! for chat messages, BBCode profiles, and profile Info fields.

use crate::theme::ThemePalette;
use egui::text::CCursor;
use egui::{Galley, Pos2, RichText, Stroke, Ui};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub struct MeasurementMatch {
    pub byte_start: usize,
    pub byte_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub original: String,
    pub converted: String,
    /// Exact length in centimeters (Some for length measurements, None for weights).
    pub length_cm: Option<f64>,
}

fn fmt_trimmed(val: f64, decimals: usize) -> String {
    let s = format!("{val:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

fn format_inches_to_metric(total_inches: f64) -> String {
    let cm = total_inches * 2.54;
    if cm < 1.0 {
        let mm = cm * 10.0;
        format!("{} mm ({} cm)", fmt_trimmed(mm, 1), fmt_trimmed(cm, 2))
    } else if cm >= 100.0 {
        let m = cm / 100.0;
        format!("{} cm ({:.2} m)", fmt_trimmed(cm, 1), m)
    } else {
        format!("{} cm", fmt_trimmed(cm, 1))
    }
}

fn format_cm_to_imperial(cm: f64) -> String {
    let total_in = cm / 2.54;
    if total_in >= 12.0 {
        let mut feet = (total_in / 12.0).floor() as u64;
        let mut rem_in = total_in - (feet as f64) * 12.0;
        // Avoid displaying 5'12.0" due to rounding
        if (rem_in * 10.0).round() >= 120.0 {
            feet += 1;
            rem_in = 0.0;
        }
        format!(
            "{feet}'{}\" ({} in)",
            fmt_trimmed(rem_in, 1),
            fmt_trimmed(total_in, 1)
        )
    } else if total_in < 1.0 {
        format!("{}\" ({} in)", fmt_trimmed(total_in, 2), fmt_trimmed(total_in, 2))
    } else {
        format!("{}\" ({} in)", fmt_trimmed(total_in, 1), fmt_trimmed(total_in, 1))
    }
}

struct UnitRegexes {
    /// Compound feet + inches with quote marks: 1'6", 5' 10", 5'10, 5’10.5”, 5′10″, 5'10''
    ft_in_sym: Regex,
    /// Compound feet + inches with words: 1 foot 6 inches, 5 ft 10 in, 5 feet, 10 inches, 5 feet and 10 inches
    ft_in_words: Regex,
    /// Standalone feet: 6 feet, 1 foot, 5.5 ft, 6ft, 6 ft.
    feet_only: Regex,
    /// Standalone inches with quote marks: 8", 8.5”, 8.5″, 8''
    in_sym: Regex,
    /// Standalone inches with words: 8 inches, 1 inch, 8.5 in, 8in, 8 in.
    in_words: Regex,
    /// Compound meters + cm: 1m50cm, 1m 50cm, 1m50, 2 meters 10 cm
    m_cm: Regex,
    /// Centimeters: 180 cm, 180cm, 18.5 centimeters, 1 centimetre
    cm: Regex,
    /// Meters: 1.80 m, 1.8m, 2 meters, 1 metre
    meters: Regex,
    /// Millimeters: 25 mm, 25mm, 25 millimeters
    mm: Regex,
    /// Pounds: 150 lbs, 150lb, 150 pounds, 1 pound
    lbs: Regex,
    /// Kilograms: 70 kg, 70kg, 70 kilograms, 70 kilos
    kg: Regex,
}

fn regexes() -> &'static UnitRegexes {
    static CELL: OnceLock<UnitRegexes> = OnceLock::new();
    CELL.get_or_init(|| UnitRegexes {
        ft_in_sym: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*['’′]\s*(\d+(?:\.\d+)?)\s*(?:["”″]|'')?"#,
        )
        .unwrap(),
        ft_in_words: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:feet|foot|ft\.?)\s*(?:,?\s*(?:and\s+)?)?(\d+(?:\.\d+)?)\s*(?:inches|inch|in\.?|["”″]|'')(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        feet_only: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:feet|foot|ft\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        in_sym: Regex::new(
            r#"(?:^|[^\w.'’′])(\d+(?:\.\d+)?)\s*(?:["”″]|'')"#,
        )
        .unwrap(),
        in_words: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(inches|inch|in\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        m_cm: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+)\s*(?:meters|metres|meter|metre|m)\s*(\d+(?:\.\d+)?)\s*(?:centimeters|centimetres|centimeter|centimetre|cm\.?)?(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        cm: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:centimeters|centimetres|centimeter|centimetre|cm\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        meters: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:meters|metres|meter|metre|m)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        mm: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:millimeters|millimetres|millimeter|millimetre|mm\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        lbs: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:pounds|pound|lbs\.?|lb\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
        kg: Regex::new(
            r#"(?i)(?:^|[^\w.])(\d+(?:\.\d+)?)\s*(?:kilograms|kilogram|kilos|kilo|kgs\.?|kg\.?)(?:\b|[^\w]|$)"#,
        )
        .unwrap(),
    })
}

fn trim_match_bounds(text: &str, m_start: usize, m_end: usize, num_start: usize) -> (usize, usize) {
    let start = num_start.max(m_start);
    let mut end = m_end;
    // Trim trailing non-unit boundary character captured by `(?:[^\w]|$)` (keep quote/inch marks and `.` only if part of unit)
    while end > start {
        let prev = text[start..end].chars().next_back().unwrap();
        if prev.is_alphanumeric()
            || matches!(prev, '"' | '”' | '″' | '\'' | '’' | '′')
        {
            break;
        }
        end -= prev.len_utf8();
    }
    (start, end)
}

fn overlaps(existing: &[(usize, usize, String, Option<f64>)], start: usize, end: usize) -> bool {
    existing.iter().any(|&(s, e, _, _)| start < e && end > s)
}

/// Find all non-overlapping Imperial and Metric measurements in `text` with their conversions.
pub fn find_measurements(text: &str) -> Vec<MeasurementMatch> {
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return Vec::new();
    }

    let rx = regexes();
    let mut raw: Vec<(usize, usize, String, Option<f64>)> = Vec::new();

    // 1. Compound feet + inches (quote syntax: 1'6", 5' 10", 5'10)
    for cap in rx.ft_in_sym.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_ft = cap.get(1).unwrap();
        let g_in = cap.get(2).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_ft.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let (Ok(ft), Ok(inc)) = (g_ft.as_str().parse::<f64>(), g_in.as_str().parse::<f64>()) {
            if ft >= 0.0 && ft <= 1000.0 && inc >= 0.0 && inc < 120.0 {
                let total_in = ft * 12.0 + inc;
                if total_in > 0.0 {
                    raw.push((
                        start,
                        end,
                        format_inches_to_metric(total_in),
                        Some(total_in * 2.54),
                    ));
                }
            }
        }
    }

    // 2. Compound feet + inches (word syntax: 1 foot 6 inches, 5 ft 10 in)
    for cap in rx.ft_in_words.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_ft = cap.get(1).unwrap();
        let g_in = cap.get(2).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_ft.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let (Ok(ft), Ok(inc)) = (g_ft.as_str().parse::<f64>(), g_in.as_str().parse::<f64>()) {
            if ft >= 0.0 && ft <= 1000.0 && inc >= 0.0 && inc < 120.0 {
                let total_in = ft * 12.0 + inc;
                if total_in > 0.0 {
                    raw.push((
                        start,
                        end,
                        format_inches_to_metric(total_in),
                        Some(total_in * 2.54),
                    ));
                }
            }
        }
    }

    // 3. Standalone feet (6 feet, 5.5 ft, 1 foot)
    for cap in rx.feet_only.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_ft = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_ft.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(ft) = g_ft.as_str().parse::<f64>() {
            if ft > 0.0 && ft <= 10000.0 {
                let total_in = ft * 12.0;
                raw.push((
                    start,
                    end,
                    format_inches_to_metric(total_in),
                    Some(total_in * 2.54),
                ));
            }
        }
    }

    // 4. Standalone inches (quote syntax: 8", 8.5", 8'')
    for cap in rx.in_sym.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_in = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_in.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(inc) = g_in.as_str().parse::<f64>() {
            if inc > 0.0 && inc <= 10000.0 {
                raw.push((
                    start,
                    end,
                    format_inches_to_metric(inc),
                    Some(inc * 2.54),
                ));
            }
        }
    }

    // 5. Standalone inches (word syntax: 8 inches, 8.5 in, 1 inch)
    for cap in rx.in_words.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_in = cap.get(1).unwrap();
        let g_unit = cap.get(2).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_in.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        // Guard against ratios/phrases like "1 in 10" or "2 in 3" when using bare "in"
        if g_unit.as_str().eq_ignore_ascii_case("in") {
            let after = text[end..].trim_start();
            if after.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                continue;
            }
        }
        if let Ok(inc) = g_in.as_str().parse::<f64>() {
            if inc > 0.0 && inc <= 10000.0 {
                raw.push((
                    start,
                    end,
                    format_inches_to_metric(inc),
                    Some(inc * 2.54),
                ));
            }
        }
    }

    // 5b. Compound meters + cm (1m50cm, 1m 50cm, 1m50, 2 meters 10 cm)
    for cap in rx.m_cm.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_m = cap.get(1).unwrap();
        let g_cm = cap.get(2).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_m.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let (Ok(m), Ok(cm_rem)) = (g_m.as_str().parse::<f64>(), g_cm.as_str().parse::<f64>()) {
            if m >= 0.0 && m <= 1000.0 && cm_rem >= 0.0 && cm_rem < 100.0 {
                let total_cm = m * 100.0 + cm_rem;
                if total_cm > 0.0 {
                    raw.push((start, end, format_cm_to_imperial(total_cm), Some(total_cm)));
                }
            }
        }
    }

    // 6. Centimeters (180 cm, 18.5cm, 180 centimeters)
    for cap in rx.cm.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_cm = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_cm.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(cm) = g_cm.as_str().parse::<f64>() {
            if cm > 0.0 && cm <= 100_000.0 {
                raw.push((start, end, format_cm_to_imperial(cm), Some(cm)));
            }
        }
    }

    // 7. Millimeters (25 mm, 25mm)
    for cap in rx.mm.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_mm = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_mm.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(mm) = g_mm.as_str().parse::<f64>() {
            if mm > 0.0 && mm <= 1_000_000.0 {
                let cm = mm / 10.0;
                raw.push((start, end, format_cm_to_imperial(cm), Some(cm)));
            }
        }
    }

    // 8. Meters (1.80 m, 1.8m, 2 meters)
    for cap in rx.meters.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_m = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_m.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(m) = g_m.as_str().parse::<f64>() {
            if m > 0.0 && m <= 10_000.0 {
                let cm = m * 100.0;
                raw.push((start, end, format_cm_to_imperial(cm), Some(cm)));
            }
        }
    }

    // 9. Pounds (150 lbs, 150 pounds)
    for cap in rx.lbs.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_lb = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_lb.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(lb) = g_lb.as_str().parse::<f64>() {
            if lb > 0.0 && lb <= 100_000.0 {
                let kg = lb * 0.45359237;
                raw.push((start, end, format!("{} kg", fmt_trimmed(kg, 1)), None));
            }
        }
    }

    // 10. Kilograms (70 kg, 70 kilograms)
    for cap in rx.kg.captures_iter(text) {
        let full = cap.get(0).unwrap();
        let g_kg = cap.get(1).unwrap();
        let (start, end) = trim_match_bounds(text, full.start(), full.end(), g_kg.start());
        if overlaps(&raw, start, end) {
            continue;
        }
        if let Ok(kg) = g_kg.as_str().parse::<f64>() {
            if kg > 0.0 && kg <= 100_000.0 {
                let lb = kg * 2.20462262;
                raw.push((start, end, format!("{} lbs", fmt_trimmed(lb, 1)), None));
            }
        }
    }

    if raw.is_empty() {
        return Vec::new();
    }

    raw.sort_by_key(|(s, _, _, _)| *s);

    // Precompute byte -> char mapping once
    let mut byte_to_char = vec![0usize; text.len() + 1];
    let mut ci = 0usize;
    for (bi, ch) in text.char_indices() {
        byte_to_char[bi] = ci;
        ci += 1;
        for k in (bi + 1)..(bi + ch.len_utf8()) {
            byte_to_char[k] = ci;
        }
    }
    byte_to_char[text.len()] = ci;

    raw.into_iter()
        .map(|(byte_start, byte_end, converted, length_cm)| MeasurementMatch {
            byte_start,
            byte_end,
            char_start: byte_to_char[byte_start],
            char_end: byte_to_char[byte_end],
            original: text[byte_start..byte_end].to_string(),
            converted,
            length_cm,
        })
        .collect()
}

/// Find the measurement covering `char_idx` inside `text`, if any.
pub fn find_measurement_at_char(text: &str, char_idx: usize) -> Option<MeasurementMatch> {
    find_measurements(text)
        .into_iter()
        .find(|m| char_idx >= m.char_start && char_idx <= m.char_end)
}

/// Paint a subtle accent underline under the hovered measurement inside `galley` and show a
/// conversion tooltip at the mouse pointer. Only parses when `resp.hovered()` is true.
pub fn show_measurement_hover_on_galley(
    ui: &Ui,
    resp: &egui::Response,
    galley_pos: Pos2,
    galley: &Galley,
    text: &str,
    palette: &ThemePalette,
) {
    if !resp.hovered() || !text.bytes().any(|b| b.is_ascii_digit()) {
        return;
    }
    let Some(hover_pos) = ui.ctx().input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let local = hover_pos - galley_pos;
    let char_idx = galley
        .cursor_from_pos(local)
        .ccursor
        .index
        .min(text.chars().count());
    let Some(m) = find_measurement_at_char(text, char_idx) else {
        return;
    };

    // Subtle underline on the hovered measurement span so it's clear what's being converted
    let min_c = galley.from_ccursor(CCursor::new(m.char_start));
    let max_c = galley.from_ccursor(CCursor::new(m.char_end));
    let r_start = min_c.rcursor.row.min(galley.rows.len().saturating_sub(1));
    let r_end = max_c.rcursor.row.min(galley.rows.len().saturating_sub(1));
    let stroke = Stroke::new(1.4_f32, palette.accent_hover);
    for r in r_start..=r_end {
        let row = &galley.rows[r];
        let x0 = if r == r_start {
            row.x_offset(min_c.rcursor.column)
        } else {
            row.rect.min.x
        };
        let x1 = if r == r_end {
            row.x_offset(max_c.rcursor.column)
        } else {
            row.rect.max.x
        };
        if x1 > x0 {
            let y = galley_pos.y + row.rect.max.y;
            ui.painter()
                .line_segment([Pos2::new(galley_pos.x + x0, y), Pos2::new(galley_pos.x + x1, y)], stroke);
        }
    }

    egui::show_tooltip_at_pointer(
        ui.ctx(),
        ui.layer_id(),
        egui::Id::new("fchat_rs_unit_convert_tooltip"),
        |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("📏").color(palette.accent_hover));
                ui.label(
                    RichText::new(&m.original)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.label(RichText::new("→").color(palette.text_muted));
                ui.label(
                    RichText::new(&m.converted)
                        .strong()
                        .color(palette.accent_hover),
                );
            });
        },
    );
}

/// Capture any length measurement right-clicked inside `galley` so the context menu can offer
/// a "Visualise" option even after the mouse moves into the popup menu.
pub fn capture_rclick_length_measurement(
    ui: &Ui,
    resp: &egui::Response,
    galley_pos: Pos2,
    galley: &Galley,
    text: &str,
) {
    if !resp.secondary_clicked() {
        return;
    }
    let key = resp.id.with("unit_rclick_len");
    let found = ui
        .ctx()
        .input(|i| i.pointer.interact_pos())
        .and_then(|pos| {
            let local = pos - galley_pos;
            let char_idx = galley
                .cursor_from_pos(local)
                .ccursor
                .index
                .min(text.chars().count());
            find_measurement_at_char(text, char_idx)
        })
        .and_then(|m| m.length_cm.map(|cm| (m.original, cm)));

    ui.ctx().data_mut(|d| {
        if let Some(pair) = found {
            d.insert_temp(key, pair);
        } else {
            d.remove_temp::<(String, f64)>(key);
        }
    });
}

/// Read the length measurement `(label, cm)` captured when `resp` was right-clicked.
pub fn get_rclick_length_measurement(ctx: &egui::Context, id: egui::Id) -> Option<(String, f64)> {
    ctx.data(|d| d.get_temp::<(String, f64)>(id.with("unit_rclick_len")))
}

/// Render a wrapped label (used in Profile Info tab & expanded Kinks) that shows Imperial <-> Metric
/// hover tooltips AND a right-click context menu with "Visualise" when a length measurement is clicked.
/// Returns `Some((label, cm))` if the user clicked "Visualise".
pub fn add_label_with_measurement_hover(
    ui: &mut Ui,
    text: &str,
    rt: RichText,
    palette: &ThemePalette,
) -> Option<(String, f64)> {
    let wrap_w = ui.available_width().max(24.0);
    let galley = egui::WidgetText::from(rt).into_galley(
        ui,
        Some(egui::TextWrapMode::Wrap),
        wrap_w,
        egui::TextStyle::Body,
    );
    let (rect, resp) = ui.allocate_exact_size(galley.size(), egui::Sense::click());
    ui.painter()
        .galley(rect.min, galley.clone(), palette.text_primary);
    show_measurement_hover_on_galley(ui, &resp, rect.min, &galley, text, palette);
    capture_rclick_length_measurement(ui, &resp, rect.min, &galley, text);

    let mut visualize_req: Option<(String, f64)> = None;
    let resp_id = resp.id;
    let text_owned = text.to_string();
    resp.context_menu(|ui| {
        if let Some((lbl, cm)) = get_rclick_length_measurement(ui.ctx(), resp_id) {
            if ui.button(format!("📏 Visualise \"{lbl}\"")).clicked() {
                visualize_req = Some((lbl, cm));
                ui.close_menu();
            }
            ui.separator();
        }
        if ui.button("📋 Copy").clicked() {
            ui.ctx().copy_text(text_owned.clone());
            ui.close_menu();
        }
    });
    visualize_req
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_imperial_to_metric_layouts() {
        let m1 = find_measurements("Height is 1'6\" tall");
        assert_eq!(m1.len(), 1);
        assert_eq!(m1[0].original, "1'6\"");
        assert_eq!(m1[0].converted, "45.7 cm");

        let m2 = find_measurements("About 1 foot 6 inches long");
        assert_eq!(m2.len(), 1);
        assert_eq!(m2[0].original, "1 foot 6 inches");
        assert_eq!(m2[0].converted, "45.7 cm");

        let m3 = find_measurements("5' 10\" or 5 feet, 10 inches or 5ft 10in");
        assert_eq!(m3.len(), 3);
        assert_eq!(m3[0].converted, "177.8 cm (1.78 m)");
        assert_eq!(m3[1].converted, "177.8 cm (1.78 m)");
        assert_eq!(m3[2].converted, "177.8 cm (1.78 m)");

        let m4 = find_measurements("8.5\" and 12 inches and 6 feet");
        assert_eq!(m4.len(), 3);
        assert_eq!(m4[0].converted, "21.6 cm");
        assert_eq!(m4[1].converted, "30.5 cm");
        assert_eq!(m4[2].converted, "182.9 cm (1.83 m)");
    }

    #[test]
    fn test_metric_to_imperial_and_weights() {
        let m1 = find_measurements("180 cm tall, 1.75m wide, 25 mm thick");
        assert_eq!(m1.len(), 3);
        assert_eq!(m1[0].converted, "5'10.9\" (70.9 in)");
        assert_eq!(m1[1].converted, "5'8.9\" (68.9 in)");
        assert_eq!(m1[2].converted, "0.98\" (0.98 in)");

        let m2 = find_measurements("18 cm");
        assert_eq!(m2.len(), 1);
        assert_eq!(m2[0].converted, "7.1\" (7.1 in)");

        let m3 = find_measurements("150 lbs / 70 kg");
        assert_eq!(m3.len(), 2);
        assert_eq!(m3[0].converted, "68 kg");
        assert_eq!(m3[1].converted, "154.3 lbs");
    }

    #[test]
    fn test_false_positive_guards() {
        assert!(find_measurements("1 in 10 people like soft left turns in 2026").is_empty());
    }

    #[test]
    fn test_visualiser_link_labels_and_compound_metric() {
        let (lbl1, cm1, _) = parse_visualiser_link_label("Visualiser: 5'2\"").unwrap();
        assert_eq!(lbl1, "5'2\"");
        assert!((cm1 - 157.48).abs() < 0.05);

        let (lbl2, cm2, _) = parse_visualiser_link_label("Visualiser: 1m50cm").unwrap();
        assert_eq!(lbl2, "1m50cm");
        assert!((cm2 - 150.0).abs() < 0.01);

        let (lbl3, cm3, _) = parse_visualiser_link_label("  visualizer:  1m 75  ").unwrap();
        assert_eq!(lbl3, "1m 75");
        assert!((cm3 - 175.0).abs() < 0.01);

        assert!(parse_visualiser_link_label("Regular link").is_none());
        assert!(parse_visualiser_link_label("Visualiser: not a size").is_none());
    }
}

/// Parse a BBCode URL label of the form `"Visualiser: <size>"` (or `"Visualizer: <size>"`,
/// case-insensitive). Returns `(measurement_label, length_cm, converted_tooltip)` when valid.
pub fn parse_visualiser_link_label(label: &str) -> Option<(String, f64, String)> {
    let trimmed = label.trim();
    let low = trimmed.to_ascii_lowercase();
    let rest = if low.starts_with("visualiser:") {
        trimmed["visualiser:".len()..].trim()
    } else if low.starts_with("visualizer:") {
        trimmed["visualizer:".len()..].trim()
    } else {
        return None;
    };
    if rest.is_empty() {
        return None;
    }
    let m = find_measurements(rest)
        .into_iter()
        .find(|m| m.length_cm.is_some())?;
    let cm = m.length_cm?;
    Some((rest.to_string(), cm, m.converted))
}
