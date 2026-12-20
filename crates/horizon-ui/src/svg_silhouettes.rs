//! Smooth SVG silhouette definitions and a pure-Rust anti-aliased SVG `<path>` rasterizer
//! (even-odd scanline fill with 4x4 supersampling) for the Measurement Visualiser.

use egui::{Color32, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;

/// Parse an SVG path `d` attribute supporting `M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `Q/q`, `Z/z`
/// into flattened closed polygon contours (in SVG viewBox coordinates).
pub fn parse_svg_path(d: &str) -> Vec<Vec<[f32; 2]>> {
    let tokens = tokenize_svg_path(d);
    let mut contours: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut cur_contour: Vec<[f32; 2]> = Vec::new();
    let mut cur = [0.0_f32, 0.0_f32];
    let mut start = [0.0_f32, 0.0_f32];
    let mut last_cubic_ctrl: Option<[f32; 2]> = None;
    let mut last_quad_ctrl: Option<[f32; 2]> = None;
    let mut i = 0usize;
    let mut cmd = b'M';

    let next_f32 = |idx: &mut usize| -> Option<f32> {
        let v = tokens.get(*idx)?.parse::<f32>().ok()?;
        *idx += 1;
        Some(v)
    };

    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.len() == 1 && tok.as_bytes()[0].is_ascii_alphabetic() {
            cmd = tok.as_bytes()[0];
            i += 1;
            if cmd == b'Z' || cmd == b'z' {
                if cur_contour.len() >= 3 {
                    contours.push(std::mem::take(&mut cur_contour));
                } else {
                    cur_contour.clear();
                }
                cur = start;
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                continue;
            }
        }

        match cmd {
            b'M' | b'm' => {
                let (Some(x), Some(y)) = (next_f32(&mut i), next_f32(&mut i)) else {
                    break;
                };
                if cur_contour.len() >= 3 {
                    contours.push(std::mem::take(&mut cur_contour));
                } else {
                    cur_contour.clear();
                }
                if cmd == b'm' {
                    cur = [cur[0] + x, cur[1] + y];
                } else {
                    cur = [x, y];
                }
                start = cur;
                cur_contour.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
                // Subsequent coordinate pairs after M/m are implicit L/l
                cmd = if cmd == b'm' { b'l' } else { b'L' };
            }
            b'L' | b'l' => {
                let (Some(x), Some(y)) = (next_f32(&mut i), next_f32(&mut i)) else {
                    break;
                };
                cur = if cmd == b'l' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                cur_contour.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'H' | b'h' => {
                let Some(x) = next_f32(&mut i) else { break };
                cur[0] = if cmd == b'h' { cur[0] + x } else { x };
                cur_contour.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'V' | b'v' => {
                let Some(y) = next_f32(&mut i) else { break };
                cur[1] = if cmd == b'v' { cur[1] + y } else { y };
                cur_contour.push(cur);
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            b'C' | b'c' => {
                let (Some(x1), Some(y1), Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                ) else {
                    break;
                };
                let (p0, p1, p2, p3) = if cmd == b'c' {
                    (
                        cur,
                        [cur[0] + x1, cur[1] + y1],
                        [cur[0] + x2, cur[1] + y2],
                        [cur[0] + x, cur[1] + y],
                    )
                } else {
                    (cur, [x1, y1], [x2, y2], [x, y])
                };
                flatten_cubic(&mut cur_contour, p0, p1, p2, p3);
                cur = p3;
                last_cubic_ctrl = Some(p2);
                last_quad_ctrl = None;
            }
            b'S' | b's' => {
                let (Some(x2), Some(y2), Some(x), Some(y)) = (
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                ) else {
                    break;
                };
                let p1 = match last_cubic_ctrl {
                    Some(prev) => [2.0 * cur[0] - prev[0], 2.0 * cur[1] - prev[1]],
                    None => cur,
                };
                let (p2, p3) = if cmd == b's' {
                    ([cur[0] + x2, cur[1] + y2], [cur[0] + x, cur[1] + y])
                } else {
                    ([x2, y2], [x, y])
                };
                flatten_cubic(&mut cur_contour, cur, p1, p2, p3);
                cur = p3;
                last_cubic_ctrl = Some(p2);
                last_quad_ctrl = None;
            }
            b'Q' | b'q' => {
                let (Some(x1), Some(y1), Some(x), Some(y)) = (
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                ) else {
                    break;
                };
                let (p0, p1, p2) = if cmd == b'q' {
                    (cur, [cur[0] + x1, cur[1] + y1], [cur[0] + x, cur[1] + y])
                } else {
                    (cur, [x1, y1], [x, y])
                };
                flatten_quad(&mut cur_contour, p0, p1, p2);
                cur = p2;
                last_quad_ctrl = Some(p1);
                last_cubic_ctrl = None;
            }
            b'T' | b't' => {
                let (Some(x), Some(y)) = (next_f32(&mut i), next_f32(&mut i)) else {
                    break;
                };
                let p1 = match last_quad_ctrl {
                    Some(prev) => [2.0 * cur[0] - prev[0], 2.0 * cur[1] - prev[1]],
                    None => cur,
                };
                let p2 = if cmd == b't' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                flatten_quad(&mut cur_contour, cur, p1, p2);
                cur = p2;
                last_quad_ctrl = Some(p1);
                last_cubic_ctrl = None;
            }
            b'A' | b'a' => {
                let (
                    Some(rx),
                    Some(ry),
                    Some(x_rot),
                    Some(large_arc),
                    Some(sweep),
                    Some(x),
                    Some(y),
                ) = (
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                    next_f32(&mut i),
                )
                else {
                    break;
                };
                let end = if cmd == b'a' {
                    [cur[0] + x, cur[1] + y]
                } else {
                    [x, y]
                };
                flatten_arc(
                    &mut cur_contour,
                    cur,
                    end,
                    rx,
                    ry,
                    x_rot,
                    large_arc != 0.0,
                    sweep != 0.0,
                );
                cur = end;
                last_cubic_ctrl = None;
                last_quad_ctrl = None;
            }
            _ => {
                i += 1;
            }
        }
    }

    if cur_contour.len() >= 3 {
        contours.push(cur_contour);
    }
    contours
}

fn flatten_cubic(out: &mut Vec<[f32; 2]>, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2], p3: [f32; 2]) {
    const STEPS: usize = 16;
    for s in 1..=STEPS {
        let t = s as f32 / STEPS as f32;
        let mt = 1.0 - t;
        let px = mt * mt * mt * p0[0]
            + 3.0 * mt * mt * t * p1[0]
            + 3.0 * mt * t * t * p2[0]
            + t * t * t * p3[0];
        let py = mt * mt * mt * p0[1]
            + 3.0 * mt * mt * t * p1[1]
            + 3.0 * mt * t * t * p2[1]
            + t * t * t * p3[1];
        out.push([px, py]);
    }
}

fn flatten_quad(out: &mut Vec<[f32; 2]>, p0: [f32; 2], p1: [f32; 2], p2: [f32; 2]) {
    const STEPS: usize = 12;
    for s in 1..=STEPS {
        let t = s as f32 / STEPS as f32;
        let mt = 1.0 - t;
        let px = mt * mt * p0[0] + 2.0 * mt * t * p1[0] + t * t * p2[0];
        let py = mt * mt * p0[1] + 2.0 * mt * t * p1[1] + t * t * p2[1];
        out.push([px, py]);
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_arc(
    out: &mut Vec<[f32; 2]>,
    p0: [f32; 2],
    p1: [f32; 2],
    rx_in: f32,
    ry_in: f32,
    x_rot_deg: f32,
    large_arc: bool,
    sweep: bool,
) {
    let mut rx = rx_in.abs();
    let mut ry = ry_in.abs();
    if rx < 1e-4 || ry < 1e-4 || ((p0[0] - p1[0]).abs() < 1e-5 && (p0[1] - p1[1]).abs() < 1e-5) {
        out.push(p1);
        return;
    }
    let phi = x_rot_deg.to_radians();
    let (sin_p, cos_p) = phi.sin_cos();
    let dx2 = (p0[0] - p1[0]) * 0.5;
    let dy2 = (p0[1] - p1[1]) * 0.5;
    let x1p = cos_p * dx2 + sin_p * dy2;
    let y1p = -sin_p * dx2 + cos_p * dy2;

    let lam = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if lam > 1.0 {
        let s = lam.sqrt();
        rx *= s;
        ry *= s;
    }

    let rx2 = rx * rx;
    let ry2 = ry * ry;
    let num = (rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p).max(0.0);
    let den = (rx2 * y1p * y1p + ry2 * x1p * x1p).max(1e-9);
    let coef = (num / den).sqrt() * if large_arc == sweep { -1.0 } else { 1.0 };
    let cxp = coef * (rx * y1p / ry);
    let cyp = coef * (-ry * x1p / rx);

    let cx = cos_p * cxp - sin_p * cyp + (p0[0] + p1[0]) * 0.5;
    let cy = sin_p * cxp + cos_p * cyp + (p0[1] + p1[1]) * 0.5;

    let angle = |ux: f32, uy: f32, vx: f32, vy: f32| -> f32 {
        let dot = ux * vx + uy * vy;
        let len = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt().max(1e-9);
        let a = (dot / len).clamp(-1.0, 1.0).acos();
        if ux * vy - uy * vx < 0.0 { -a } else { a }
    };

    let ux = (x1p - cxp) / rx;
    let uy = (y1p - cyp) / ry;
    let vx = (-x1p - cxp) / rx;
    let vy = (-y1p - cyp) / ry;
    let theta1 = angle(1.0, 0.0, ux, uy);
    let mut dtheta = angle(ux, uy, vx, vy);
    if !sweep && dtheta > 0.0 {
        dtheta -= std::f32::consts::TAU;
    } else if sweep && dtheta < 0.0 {
        dtheta += std::f32::consts::TAU;
    }

    let steps = ((dtheta.abs() / (std::f32::consts::PI / 12.0)).ceil() as usize).clamp(4, 48);
    for s in 1..=steps {
        let a = theta1 + dtheta * (s as f32 / steps as f32);
        let (sa, ca) = a.sin_cos();
        let px = cx + cos_p * rx * ca - sin_p * ry * sa;
        let py = cy + sin_p * rx * ca + cos_p * ry * sa;
        out.push([px, py]);
    }
}

fn tokenize_svg_path(d: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = d.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    while i < len {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b',' {
            i += 1;
        } else if b.is_ascii_alphabetic() {
            out.push((b as char).to_string());
            i += 1;
        } else if b == b'-' || b == b'+' || b == b'.' || b.is_ascii_digit() {
            let start = i;
            if b == b'-' || b == b'+' {
                i += 1;
            }
            let mut seen_dot = false;
            while i < len {
                let c = bytes[i];
                if c.is_ascii_digit() {
                    i += 1;
                } else if c == b'.' && !seen_dot {
                    seen_dot = true;
                    i += 1;
                } else {
                    break;
                }
            }
            // Optional scientific notation exponent (e.g. 1.2e-4)
            if i < len && (bytes[i] == b'e' || bytes[i] == b'E') {
                let exp_start = i;
                i += 1;
                if i < len && (bytes[i] == b'+' || bytes[i] == b'-') {
                    i += 1;
                }
                let digits_start = i;
                while i < len && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i == digits_start {
                    i = exp_start;
                }
            }
            out.push(d[start..i].to_string());
        } else {
            i += 1;
        }
    }
    out
}

/// Rasterize an SVG path with viewBox `(0, 0, vb_w, vb_h)` into an anti-aliased `ColorImage`
/// (4x4 supersampled even-odd fill) with solid `ink` color and transparent background.
pub fn rasterize_svg_silhouette(
    path_d: &str,
    vb_w: f32,
    vb_h: f32,
    target_px_h: usize,
    ink: Color32,
) -> ColorImage {
    let contours = parse_svg_path(path_d);
    rasterize_contours(&contours, 0.0, 0.0, vb_w, vb_h, target_px_h, ink)
}

/// Rasterize a full user-supplied `.svg` document (extracting `<path>`, `<rect>`, `<circle>`,
/// `<ellipse>`, `<polygon>` elements) tightly cropped to its contour bounds so its height
/// matches the configured preset measurement accurately.
pub fn rasterize_svg_document(
    svg_text: &str,
    target_px_h: usize,
    ink: Color32,
) -> Result<ColorImage, String> {
    let mut contours: Vec<Vec<[f32; 2]>> = Vec::new();
    let bytes = svg_text.as_bytes();
    let mut pos = 0usize;

    while let Some(rel_lt) = svg_text[pos..].find('<') {
        let tag_start = pos + rel_lt;
        let Some(rel_gt) = svg_text[tag_start..].find('>') else {
            break;
        };
        let tag_end = tag_start + rel_gt;
        let tag_body = svg_text[tag_start + 1..tag_end].trim();
        pos = tag_end + 1;

        if tag_body.starts_with('/') || tag_body.starts_with('!') || tag_body.starts_with('?') {
            continue;
        }
        let name_end = tag_body
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag_body.len());
        let tag_name = tag_body[..name_end].to_ascii_lowercase();
        let attrs = &tag_body[name_end..];

        match tag_name.as_str() {
            "path" => {
                if let Some(d) = extract_xml_attr(attrs, "d") {
                    contours.extend(parse_svg_path(&d));
                }
            }
            "rect" => {
                let x = extract_xml_attr(attrs, "x").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                let y = extract_xml_attr(attrs, "y").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                if let (Some(w), Some(h)) = (
                    extract_xml_attr(attrs, "width").and_then(|s| parse_svg_num(&s)),
                    extract_xml_attr(attrs, "height").and_then(|s| parse_svg_num(&s)),
                ) {
                    if w > 0.0 && h > 0.0 {
                        contours.push(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]);
                    }
                }
            }
            "circle" => {
                let cx = extract_xml_attr(attrs, "cx").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                let cy = extract_xml_attr(attrs, "cy").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                if let Some(r) = extract_xml_attr(attrs, "r").and_then(|s| parse_svg_num(&s)) {
                    if r > 0.0 {
                        contours.push(make_ellipse_contour(cx, cy, r, r, 40));
                    }
                }
            }
            "ellipse" => {
                let cx = extract_xml_attr(attrs, "cx").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                let cy = extract_xml_attr(attrs, "cy").and_then(|s| parse_svg_num(&s)).unwrap_or(0.0);
                if let (Some(rx), Some(ry)) = (
                    extract_xml_attr(attrs, "rx").and_then(|s| parse_svg_num(&s)),
                    extract_xml_attr(attrs, "ry").and_then(|s| parse_svg_num(&s)),
                ) {
                    if rx > 0.0 && ry > 0.0 {
                        contours.push(make_ellipse_contour(cx, cy, rx, ry, 40));
                    }
                }
            }
            "polygon" | "polyline" => {
                if let Some(pts_str) = extract_xml_attr(attrs, "points") {
                    let nums: Vec<f32> = tokenize_svg_path(&pts_str)
                        .into_iter()
                        .filter_map(|t| t.parse::<f32>().ok())
                        .collect();
                    let pts: Vec<[f32; 2]> = nums.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
                    if pts.len() >= 3 {
                        contours.push(pts);
                    }
                }
            }
            _ => {}
        }
        let _ = bytes;
    }

    if contours.is_empty() {
        return Err("No supported SVG shapes (<path>, <rect>, <circle>, <ellipse>, <polygon>) found.".into());
    }

    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for c in &contours {
        for &[x, y] in c {
            if x.is_finite() && y.is_finite() {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    let bw = max_x - min_x;
    let bh = max_y - min_y;
    if !bw.is_finite() || !bh.is_finite() || bw <= 1e-4 || bh <= 1e-4 {
        return Err("SVG geometry has zero width or height.".into());
    }

    Ok(rasterize_contours(&contours, min_x, min_y, bw, bh, target_px_h, ink))
}

fn make_ellipse_contour(cx: f32, cy: f32, rx: f32, ry: f32, segs: usize) -> Vec<[f32; 2]> {
    (0..segs)
        .map(|i| {
            let a = std::f32::consts::TAU * (i as f32 / segs as f32);
            [cx + rx * a.cos(), cy + ry * a.sin()]
        })
        .collect()
}

fn parse_svg_num(s: &str) -> Option<f32> {
    let trimmed = s
        .trim()
        .trim_end_matches("px")
        .trim_end_matches("pt")
        .trim_end_matches('%');
    trimmed.parse::<f32>().ok()
}

fn extract_xml_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let name_bytes = name.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
        {
            i += 1;
        }
        let key = &bytes[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            continue;
        }
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let quote = bytes[i];
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let val_end = i;
        if i < bytes.len() {
            i += 1;
        }
        if key.eq_ignore_ascii_case(name_bytes) {
            return Some(attrs[val_start..val_end].to_string());
        }
    }
    None
}

fn rasterize_contours(
    contours: &[Vec<[f32; 2]>],
    min_x: f32,
    min_y: f32,
    vb_w: f32,
    vb_h: f32,
    target_px_h: usize,
    ink: Color32,
) -> ColorImage {
    let h = target_px_h.max(32);
    let w = ((h as f32) * (vb_w / vb_h)).round().clamp(16.0, 1536.0) as usize;
    let sx = w as f32 / vb_w;
    let sy = h as f32 / vb_h;

    let mut edges: Vec<(f32, f32, f32, f32)> = Vec::new();
    for contour in contours {
        let n = contour.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let a = contour[i];
            let b = contour[(i + 1) % n];
            let (x0, y0) = ((a[0] - min_x) * sx, (a[1] - min_y) * sy);
            let (x1, y1) = ((b[0] - min_x) * sx, (b[1] - min_y) * sy);
            if (y0 - y1).abs() > 1e-5 {
                if y0 < y1 {
                    edges.push((x0, y0, x1, y1));
                } else {
                    edges.push((x1, y1, x0, y0));
                }
            }
        }
    }

    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    let mut row_cov = vec![0u8; w];
    let mut xs: Vec<f32> = Vec::with_capacity(32);

    // 4x4 supersampling for smooth anti-aliased curves
    const SUB: usize = 4;
    let sub_f = SUB as f32;

    for py in 0..h {
        row_cov.fill(0);
        for sy_sub in 0..SUB {
            let sample_y = py as f32 + (sy_sub as f32 + 0.5) / sub_f;
            xs.clear();
            for &(x0, y0, x1, y1) in &edges {
                if sample_y >= y0 && sample_y < y1 {
                    let t = (sample_y - y0) / (y1 - y0);
                    xs.push(x0 + t * (x1 - x0));
                }
            }
            if xs.len() < 2 {
                continue;
            }
            xs.sort_unstable_by(|a, b| a.total_cmp(b));
            for pair in xs.chunks_exact(2) {
                let x_start = pair[0].max(0.0);
                let x_end = pair[1].min(w as f32);
                if x_end <= x_start {
                    continue;
                }
                let px_min = x_start.floor() as usize;
                let px_max = (x_end.ceil() as usize).min(w);
                for px in px_min..px_max {
                    for sx_sub in 0..SUB {
                        let sample_x = px as f32 + (sx_sub as f32 + 0.5) / sub_f;
                        if sample_x >= x_start && sample_x < x_end {
                            row_cov[px] = row_cov[px].saturating_add(1);
                        }
                    }
                }
            }
        }

        let row_offset = py * w;
        for px in 0..w {
            let cov = row_cov[px];
            if cov > 0 {
                let alpha = ((cov as u32 * 255 + 8) / 16).min(255) as u8;
                pixels[row_offset + px] =
                    Color32::from_rgba_unmultiplied(ink.r(), ink.g(), ink.b(), alpha);
            }
        }
    }

    ColorImage {
        size: [w, h],
        pixels,
    }
}

/// Definition of a smooth SVG silhouette with its viewBox dimensions.
#[derive(Debug, Clone, Copy)]
pub struct SvgSilhouetteDef {
    pub key: &'static str,
    pub vb_w: f32,
    pub vb_h: f32,
    pub path_d: &'static str,
}

impl SvgSilhouetteDef {
    pub fn aspect(&self) -> f32 {
        self.vb_w / self.vb_h
    }
}

/// Get or lazily rasterize & upload a cached `TextureHandle` for an `SvgSilhouetteDef`.
pub fn get_or_rasterize_silhouette(
    ctx: &egui::Context,
    def: SvgSilhouetteDef,
) -> TextureHandle {
    let cache_id = egui::Id::new("fchat_rs_svg_silhouette_tex_cache");
    if let Some(existing) = ctx.data(|d| {
        d.get_temp::<HashMap<&'static str, TextureHandle>>(cache_id)
            .and_then(|m| m.get(def.key).cloned())
    }) {
        return existing;
    }

    let ink = Color32::from_rgb(18, 20, 26);
    let img = rasterize_svg_silhouette(def.path_d, def.vb_w, def.vb_h, 384, ink);
    let handle = ctx.load_texture(
        format!("svg_sil:{}", def.key),
        img,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| {
        let map = d.get_temp_mut_or_default::<HashMap<&'static str, TextureHandle>>(cache_id);
        map.insert(def.key, handle.clone());
    });
    handle
}

// ─── Smooth Organic SVG Silhouettes (all anchored cleanly at y = vb_h) ──────

pub const SVG_HUMAN_MALE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "human_male",
    vb_w: 100.0,
    vb_h: 280.0,
    path_d: "\
M 50 4 \
C 59 4 64 11 64 20 \
C 64 28 60 34 55 37 \
L 55 44 \
C 64 46 77 49 82 57 \
C 87 65 88 94 87 122 \
C 86 135 84 146 80 148 \
C 76 149 74 143 75 130 \
C 76 112 75 88 73 75 \
C 71 74 70 76 69 83 \
C 68 100 66 118 67 134 \
C 69 148 70 162 68 184 \
C 67 205 64 232 63 256 \
C 63 264 64 268 70 272 \
C 73 274 74 278 70 280 \
L 55 280 \
C 53 278 53 272 54 264 \
C 55 240 54 206 53 178 \
C 52 164 51 156 50 156 \
C 49 156 48 164 47 178 \
C 46 206 45 240 46 264 \
C 47 272 47 278 45 280 \
L 30 280 \
C 26 278 27 274 30 272 \
C 36 268 37 264 37 256 \
C 36 232 33 205 32 184 \
C 30 162 31 148 33 134 \
C 34 118 32 100 31 83 \
C 30 76 29 74 27 75 \
C 25 88 24 112 25 130 \
C 26 143 24 149 20 148 \
C 16 146 14 135 13 122 \
C 12 94 13 65 18 57 \
C 23 49 36 46 45 44 \
L 45 37 \
C 40 34 36 28 36 20 \
C 36 11 41 4 50 4 Z",
};

pub const SVG_HUMAN_FEMALE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "human_female",
    vb_w: 100.0,
    vb_h: 280.0,
    path_d: "\
M 50 4 \
C 60 4 67 12 67 24 \
C 67 35 64 43 61 48 \
C 69 51 77 56 80 65 \
C 84 78 85 106 84 132 \
C 83 142 81 147 78 147 \
C 75 146 74 139 74 128 \
C 74 110 72 88 69 77 \
C 67 76 66 80 65 87 \
C 63 99 61 110 61 118 \
C 61 127 71 139 71 154 \
C 71 168 66 190 64 214 \
C 62 234 61 254 61 266 \
C 61 271 65 275 68 277 \
C 70 279 68 280 65 280 \
L 54 280 \
C 52 277 52 270 53 260 \
C 54 236 53 200 52 174 \
C 51 162 50.8 158 50 158 \
C 49.2 158 49 162 48 174 \
C 47 200 46 236 47 260 \
C 48 270 48 277 46 280 \
L 35 280 \
C 32 280 30 279 32 277 \
C 35 275 39 271 39 266 \
C 39 254 38 234 36 214 \
C 34 190 29 168 29 154 \
C 29 139 39 127 39 118 \
C 39 110 37 99 35 87 \
C 34 80 33 76 31 77 \
C 28 88 26 110 26 128 \
C 26 139 25 146 22 147 \
C 19 147 17 142 16 132 \
C 15 106 16 78 20 65 \
C 23 56 31 51 39 48 \
C 36 43 33 35 33 24 \
C 33 12 40 4 50 4 Z",
};

pub const SVG_CYLINDER: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "cylinder",
    vb_w: 64.0,
    vb_h: 240.0,
    path_d: "\
M 32 0 \
C 50 0 60 12 60 30 \
L 60 226 \
C 60 235 52 240 42 240 \
L 22 240 \
C 12 240 4 235 4 226 \
L 4 30 \
C 4 12 14 0 32 0 Z",
};

pub const SVG_BOX_PILLAR: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "box_pillar",
    vb_w: 72.0,
    vb_h: 240.0,
    path_d: "\
M 8 0 L 64 0 C 69 0 72 3 72 8 L 72 240 L 0 240 L 0 8 C 0 3 3 0 8 0 Z",
};

pub const SVG_SPHERE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "sphere",
    vb_w: 200.0,
    vb_h: 200.0,
    path_d: "\
M 100 0 \
C 155.2 0 200 44.8 200 100 \
C 200 155.2 155.2 200 100 200 \
C 44.8 200 0 155.2 0 100 \
C 0 44.8 44.8 0 100 0 Z",
};

pub const SVG_SODA_CAN: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "soda_can",
    vb_w: 110.0,
    vb_h: 200.0,
    path_d: "\
M 20 0 L 90 0 \
C 94 0 96 3 95 7 \
L 93 11 \
C 99 17 106 25 106 34 \
L 106 176 \
C 106 184 100 191 93 196 \
L 91 200 L 19 200 L 17 196 \
C 10 191 4 184 4 176 \
L 4 34 \
C 4 25 11 17 17 11 \
L 15 7 \
C 14 3 16 0 20 0 Z",
};

pub const SVG_SMARTPHONE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "smartphone",
    vb_w: 100.0,
    vb_h: 204.0,
    path_d: "\
M 16 0 L 84 0 C 93 0 100 7 100 16 L 100 188 C 100 197 93 204 84 204 \
L 16 204 C 7 204 0 197 0 188 L 0 16 C 0 7 7 0 16 0 Z \
M 38 11 L 62 11 C 64 11 65 12 65 14 C 65 16 64 17 62 17 L 38 17 \
C 36 17 35 16 35 14 C 35 12 36 11 38 11 Z",
};

pub const SVG_SODA_BOTTLE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "soda_bottle",
    vb_w: 84.0,
    vb_h: 240.0,
    path_d: "\
M 30 0 L 54 0 C 57 0 58 2 58 5 L 58 16 C 58 18 56 19 54 20 \
L 54 34 \
C 54 46 66 58 74 74 \
C 79 84 81 94 81 106 \
C 81 122 73 136 73 150 \
C 73 164 81 176 81 196 \
L 81 224 \
C 81 233 74 240 65 240 \
L 19 240 \
C 10 240 3 233 3 224 \
L 3 196 \
C 3 176 11 164 11 150 \
C 11 136 3 122 3 106 \
C 3 94 5 84 10 74 \
C 18 58 30 46 30 34 \
L 30 20 C 28 19 26 18 26 16 L 26 5 C 26 2 27 0 30 0 Z",
};

pub const SVG_SODA_BOTTLE_2L: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "soda_bottle_2l",
    vb_w: 94.0,
    vb_h: 260.0,
    path_d: "\
M 35 0 L 59 0 C 61 0 63 2 63 5 L 63 15 C 63 18 61 19 59 20 \
L 59 32 \
C 59 44 76 58 84 78 \
C 89 90 91 102 91 116 \
L 91 140 \
C 91 148 85 154 85 162 \
C 85 170 91 176 91 184 \
L 91 242 \
C 91 252 84 260 74 260 \
L 20 260 \
C 10 260 3 252 3 242 \
L 3 184 \
C 3 176 9 170 9 162 \
C 9 154 3 148 3 140 \
L 3 116 \
C 3 102 5 90 10 78 \
C 18 58 35 44 35 32 \
L 35 20 C 33 19 31 18 31 15 L 31 5 C 31 2 33 0 35 0 Z",
};

pub const SVG_HOUSE_CAT: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "house_cat",
    vb_w: 200.0,
    vb_h: 190.0,
    path_d: "\
M 42 12 \
L 54 34 \
C 60 32 68 32 74 34 \
L 86 12 \
C 90 22 92 35 90 46 \
C 96 54 96 68 88 78 \
C 104 82 124 84 140 94 \
C 150 100 156 112 158 124 \
C 164 102 166 74 174 52 \
C 178 40 188 38 192 46 \
C 196 54 188 64 184 74 \
C 176 96 174 134 162 158 \
C 156 170 152 180 150 190 \
L 130 190 \
C 129 178 130 168 126 158 \
C 110 160 88 158 76 154 \
C 74 166 72 178 72 190 \
L 52 190 \
C 50 176 48 162 48 148 \
C 40 136 34 114 38 92 \
C 40 80 42 74 36 66 \
C 30 56 32 42 38 34 \
C 36 24 38 16 42 12 Z",
};

pub const SVG_RULER: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "ruler_1ft",
    vb_w: 38.0,
    vb_h: 260.0,
    path_d: "\
M 4 0 L 34 0 C 36 0 38 2 38 4 L 38 260 L 0 260 L 0 4 C 0 2 2 0 4 0 Z \
M 20 22 L 38 22 L 38 25 L 20 25 Z \
M 26 43 L 38 43 L 38 46 L 26 46 Z \
M 14 65 L 38 65 L 38 68 L 14 68 Z \
M 26 87 L 38 87 L 38 90 L 26 90 Z \
M 20 108 L 38 108 L 38 111 L 20 111 Z \
M 12 130 L 38 130 L 38 134 L 12 134 Z \
M 20 152 L 38 152 L 38 155 L 20 155 Z \
M 26 173 L 38 173 L 38 176 L 26 176 Z \
M 14 195 L 38 195 L 38 198 L 14 198 Z \
M 26 217 L 38 217 L 38 220 L 26 220 Z \
M 20 238 L 38 238 L 38 241 L 20 241 Z",
};

pub const SVG_BASEBALL_BAT: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "baseball_bat",
    vb_w: 40.0,
    vb_h: 280.0,
    path_d: "\
M 20 0 \
C 31 0 36 8 36 22 \
L 36 96 \
C 36 132 28 164 26 206 \
L 25 264 \
C 30 266 32 270 32 274 \
C 32 278 27 280 20 280 \
C 13 280 8 278 8 274 \
C 8 270 10 266 15 264 \
L 14 206 \
C 12 164 4 132 4 96 \
L 4 22 \
C 4 8 9 0 20 0 Z",
};

pub const SVG_CAR_SEDAN: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "car_sedan",
    vb_w: 320.0,
    vb_h: 116.0,
    path_d: "\
M 94 6 \
C 130 2 186 2 214 10 \
C 232 16 248 30 262 42 \
C 284 44 306 50 314 60 \
C 318 66 320 76 318 86 \
C 316 92 308 96 296 96 \
L 284 96 \
C 282 108 271 116 258 116 \
C 245 116 234 108 232 96 \
L 98 96 \
C 96 108 85 116 72 116 \
C 59 116 48 108 46 96 \
L 20 96 \
C 10 96 2 90 2 80 \
C 2 66 10 52 26 46 \
C 42 42 56 38 66 28 \
C 76 16 84 8 94 6 Z",
};

pub const SVG_DOORWAY: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "doorway",
    vb_w: 110.0,
    vb_h: 240.0,
    path_d: "\
M 4 0 L 106 0 C 108 0 110 2 110 4 L 110 240 L 0 240 L 0 4 C 0 2 2 0 4 0 Z \
M 16 18 L 94 18 L 94 102 L 16 102 Z \
M 16 126 L 94 126 L 94 222 L 16 222 Z \
M 20 22 L 90 22 L 90 98 L 20 98 Z \
M 20 130 L 90 130 L 90 218 L 20 218 Z \
M 92 110 C 96 110 99 113 99 117 C 99 121 96 124 92 124 C 88 124 85 121 85 117 C 85 113 88 110 92 110 Z",
};

pub const SVG_SCHOOL_BUS: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "school_bus",
    vb_w: 320.0,
    vb_h: 118.0,
    path_d: "\
M 18 4 L 246 4 C 258 4 264 12 268 24 L 274 44 \
C 292 46 310 52 316 62 \
C 320 70 320 84 316 94 \
L 294 94 \
C 292 108 280 118 266 118 \
C 252 118 240 108 238 94 \
L 106 94 \
C 104 108 92 118 78 118 \
C 64 118 52 108 50 94 \
L 14 94 C 6 94 2 88 2 80 L 2 20 C 2 10 8 4 18 4 Z",
};

pub const SVG_ELEPHANT: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "elephant",
    vb_w: 280.0,
    vb_h: 200.0,
    path_d: "\
M 68 18 \
C 88 14 108 20 124 16 \
C 156 6 206 10 232 36 \
C 248 52 256 76 258 100 \
C 264 110 270 126 268 140 \
C 265 142 262 134 256 118 \
C 254 134 252 164 254 196 \
L 220 196 \
C 218 172 216 146 212 130 \
L 196 132 \
C 194 156 194 178 194 196 \
L 164 196 \
C 162 172 160 148 158 134 \
C 142 136 126 136 114 132 \
C 112 156 112 178 112 196 \
L 82 196 \
C 80 172 78 148 76 130 \
C 68 124 62 114 58 102 \
C 50 118 46 146 52 164 \
C 56 174 48 184 36 180 \
C 20 174 14 150 20 120 \
C 24 98 30 78 36 62 \
C 36 40 48 22 68 18 Z",
};

pub const SVG_GIRAFFE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "giraffe",
    vb_w: 160.0,
    vb_h: 280.0,
    path_d: "\
M 44 2 L 48 12 L 54 10 L 58 2 L 62 14 \
C 66 18 68 24 64 30 \
L 82 126 \
C 102 132 128 140 138 156 \
C 144 166 146 182 150 204 \
L 144 206 C 140 192 138 180 134 172 \
L 132 280 L 120 280 L 116 196 \
L 108 194 L 106 280 L 95 280 L 94 188 \
C 84 186 76 184 70 182 \
L 68 280 L 56 280 L 56 180 \
L 48 280 L 38 280 L 42 162 \
C 42 144 46 134 52 126 \
L 42 36 \
C 34 38 22 36 16 32 \
C 12 28 14 22 22 18 \
C 30 14 38 12 44 12 Z",
};

pub const SVG_TWO_STORY_HOUSE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "two_story_house",
    vb_w: 240.0,
    vb_h: 190.0,
    path_d: "\
M 120 4 L 166 40 L 166 14 L 190 14 L 190 58 L 236 94 L 222 94 L 222 190 \
L 18 190 L 18 94 L 4 94 Z \
M 46 106 L 78 106 L 78 134 L 46 134 Z \
M 162 106 L 194 106 L 194 134 L 162 134 Z \
M 104 138 L 136 138 L 136 190 L 104 190 Z",
};

pub const SVG_STATUE_OF_LIBERTY: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "statue_of_liberty",
    vb_w: 110.0,
    vb_h: 280.0,
    path_d: "\
M 68 0 \
C 73 6 75 14 72 20 \
L 76 22 L 72 28 L 69 28 \
L 66 56 \
C 66 64 62 72 58 76 \
L 62 96 \
C 66 116 68 138 72 158 \
L 80 158 L 80 166 L 76 168 L 84 246 L 94 248 L 96 262 L 104 264 L 106 280 \
L 4 280 L 6 264 L 14 262 L 16 248 L 26 246 L 34 168 L 30 166 L 30 158 L 38 158 \
C 40 134 40 108 36 96 \
C 32 92 32 80 38 74 \
L 44 70 \
C 40 66 38 60 40 54 \
L 34 48 L 42 48 L 40 40 L 47 45 L 50 37 L 53 45 L 60 40 L 58 48 L 62 50 \
L 62 28 L 58 22 L 64 20 \
C 61 14 63 6 68 0 Z",
};

pub const SVG_BIG_BEN: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "big_ben",
    vb_w: 66.0,
    vb_h: 280.0,
    path_d: "\
M 33 0 L 36 22 L 42 46 L 48 72 L 54 80 L 54 118 L 50 122 L 52 280 \
L 14 280 L 16 122 L 12 118 L 12 80 L 18 72 L 24 46 L 30 22 Z \
M 33 84 C 41 84 47 90 47 98 C 47 106 41 112 33 112 C 25 112 19 106 19 98 C 19 90 25 84 33 84 Z",
};

pub const SVG_GREAT_PYRAMID: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "great_pyramid",
    vb_w: 280.0,
    vb_h: 176.0,
    path_d: "M 140 2 L 278 176 L 2 176 Z",
};

pub const SVG_EIFFEL_TOWER: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "eiffel_tower",
    vb_w: 120.0,
    vb_h: 280.0,
    path_d: "\
M 60 0 L 62 26 L 66 32 L 66 44 L 64 46 \
C 66 106 72 152 80 182 \
L 86 182 L 86 190 L 82 192 \
C 90 220 102 252 118 280 \
L 90 280 \
C 84 252 74 236 60 236 \
C 46 236 36 252 30 280 \
L 2 280 \
C 18 252 30 220 38 192 \
L 34 190 L 34 182 L 40 182 \
C 48 152 54 106 56 46 \
L 54 44 L 54 32 L 58 26 Z \
M 47 192 L 73 192 L 79 216 L 41 216 Z",
};

pub const SVG_EMPIRE_STATE: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "empire_state",
    vb_w: 84.0,
    vb_h: 280.0,
    path_d: "\
M 42 0 L 44 48 L 48 54 L 48 70 L 54 74 L 54 88 L 62 92 L 62 196 \
L 72 200 L 72 232 L 82 236 L 82 280 \
L 2 280 L 2 236 L 12 232 L 12 200 L 22 196 L 22 92 L 30 88 L 30 74 L 36 70 L 36 54 L 40 48 Z",
};

pub const SVG_BURJ_KHALIFA: SvgSilhouetteDef = SvgSilhouetteDef {
    key: "burj_khalifa",
    vb_w: 74.0,
    vb_h: 280.0,
    path_d: "\
M 37 0 L 38.5 64 L 41 72 L 41 106 L 45 112 L 45 144 L 50 150 L 50 182 \
L 56 188 L 56 218 L 64 224 L 64 252 L 72 258 L 72 280 \
L 2 280 L 2 258 L 10 252 L 10 224 L 18 218 L 18 188 L 24 182 L 24 150 \
L 29 144 L 29 112 L 33 106 L 33 72 L 35.5 64 Z",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_svg_silhouettes_rasterize_cleanly() {
        let all = [
            SVG_HUMAN_MALE,
            SVG_HUMAN_FEMALE,
            SVG_CYLINDER,
            SVG_BOX_PILLAR,
            SVG_SPHERE,
            SVG_SODA_CAN,
            SVG_SMARTPHONE,
            SVG_SODA_BOTTLE,
            SVG_SODA_BOTTLE_2L,
            SVG_HOUSE_CAT,
            SVG_RULER,
            SVG_BASEBALL_BAT,
            SVG_CAR_SEDAN,
            SVG_DOORWAY,
            SVG_SCHOOL_BUS,
            SVG_ELEPHANT,
            SVG_GIRAFFE,
            SVG_TWO_STORY_HOUSE,
            SVG_STATUE_OF_LIBERTY,
            SVG_BIG_BEN,
            SVG_GREAT_PYRAMID,
            SVG_EIFFEL_TOWER,
            SVG_EMPIRE_STATE,
            SVG_BURJ_KHALIFA,
        ];
        let ink = Color32::from_rgb(18, 20, 26);
        for def in all {
            let img = rasterize_svg_silhouette(def.path_d, def.vb_w, def.vb_h, 96, ink);
            assert!(img.size[0] >= 16 && img.size[1] == 96, "bad size for {}", def.key);
            let opaque = img.pixels.iter().filter(|p| p.a() > 200).count();
            assert!(opaque > 50, "silhouette '{}' rendered empty", def.key);
        }
    }
}
