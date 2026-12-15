use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Search,
    Megaphone,
    Settings,
    LogOut,
    ScrollLogs,
    ImportBox,
    Pin,
    Close,
    Bell,
    Mail,
    Hash,
    EditNote,
    AlertTriangle,
    ChevronDown,
    ChevronUp,
    Sliders,
    Home,
    History,
    Plus,
    ArrowUpDown,
    FolderPlus,
    CheckCheck,
    // BBCode editor toolbar icons
    Eyedropper,
    Link,
    User,
    UserCircle,
    Smile,
    EyeSlash,
    Ban,
    Eye,
    HelpCircle,
    ImageUpload,
}

/// Paint a crisp, minimalist Lucide-style 24x24 vector icon centered exactly on `center`.
pub fn paint_icon(painter: &Painter, center: Pos2, size: f32, kind: IconKind, color: Color32) {
    let s = size / 24.0;
    let origin = Pos2::new(center.x - size * 0.5, center.y - size * 0.5);
    let pt = |x: f32, y: f32| Pos2::new(origin.x + x * s, origin.y + y * s);
    let stroke = Stroke::new((1.75_f32 * (size / 18.0)).clamp(1.4, 2.2), color);

    match kind {
        IconKind::Search => {
            painter.circle_stroke(pt(10.5, 10.5), 6.5 * s, stroke);
            painter.line_segment([pt(15.4, 15.4), pt(20.5, 20.5)], stroke);
        }
        IconKind::Megaphone => {
            // Sleek speaker/megaphone body
            let body = vec![
                pt(3.5, 10.0),
                pt(17.5, 5.0),
                pt(17.5, 17.0),
                pt(3.5, 13.5),
                pt(3.5, 10.0),
            ];
            painter.add(egui::Shape::line(body, stroke));
            // Handle
            painter.line_segment([pt(6.5, 14.2), pt(8.5, 19.5)], stroke);
            // Broadcast sound wave ticks
            painter.line_segment([pt(20.5, 8.5), pt(21.5, 7.5)], stroke);
            painter.line_segment([pt(20.5, 11.2), pt(22.0, 11.2)], stroke);
            painter.line_segment([pt(20.5, 13.9), pt(21.5, 14.9)], stroke);
        }
        IconKind::Settings => {
            // Crisp geometric gear: inner hub + outer ring + 8 symmetric teeth
            let c = pt(12.0, 12.0);
            painter.circle_stroke(c, 3.0 * s, stroke);
            painter.circle_stroke(c, 6.2 * s, stroke);
            for i in 0..8 {
                let angle = (i as f32) * std::f32::consts::FRAC_PI_4;
                let (sin_a, cos_a) = angle.sin_cos();
                let p0 = Pos2::new(c.x + cos_a * 6.4 * s, c.y + sin_a * 6.4 * s);
                let p1 = Pos2::new(c.x + cos_a * 9.0 * s, c.y + sin_a * 9.0 * s);
                painter.line_segment([p0, p1], stroke);
            }
        }
        IconKind::LogOut => {
            // Door frame on left
            let door = vec![pt(9.5, 4.0), pt(5.0, 4.0), pt(5.0, 20.0), pt(9.5, 20.0)];
            painter.add(egui::Shape::line(door, stroke));
            // Arrow exiting right
            painter.line_segment([pt(10.0, 12.0), pt(20.0, 12.0)], stroke);
            let head = vec![pt(16.0, 8.0), pt(20.0, 12.0), pt(16.0, 16.0)];
            painter.add(egui::Shape::line(head, stroke));
        }
        IconKind::ScrollLogs => {
            let rect = Rect::from_min_max(pt(5.0, 3.5), pt(19.0, 20.5));
            painter.rect_stroke(rect, 2.5 * s, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pt(8.5, 8.5), pt(15.5, 8.5)], stroke);
            painter.line_segment([pt(8.5, 12.0), pt(15.5, 12.0)], stroke);
            painter.line_segment([pt(8.5, 15.5), pt(13.0, 15.5)], stroke);
        }
        IconKind::ImportBox => {
            // Tray on bottom
            let tray = vec![pt(4.5, 14.0), pt(4.5, 19.5), pt(19.5, 19.5), pt(19.5, 14.0)];
            painter.add(egui::Shape::line(tray, stroke));
            // Downward import arrow
            painter.line_segment([pt(12.0, 4.0), pt(12.0, 14.5)], stroke);
            let head = vec![pt(8.0, 10.5), pt(12.0, 14.5), pt(16.0, 10.5)];
            painter.add(egui::Shape::line(head, stroke));
        }
        IconKind::Pin => {
            // Minimalist upright/tilted thumbtack pin
            painter.line_segment([pt(8.0, 4.5), pt(16.0, 4.5)], stroke);
            let body = vec![
                pt(9.5, 4.5),
                pt(9.5, 11.0),
                pt(6.5, 14.0),
                pt(17.5, 14.0),
                pt(14.5, 11.0),
                pt(14.5, 4.5),
            ];
            painter.add(egui::Shape::line(body, stroke));
            painter.line_segment([pt(12.0, 14.0), pt(12.0, 20.5)], stroke);
        }
        IconKind::Close => {
            painter.line_segment([pt(6.5, 6.5), pt(17.5, 17.5)], stroke);
            painter.line_segment([pt(17.5, 6.5), pt(6.5, 17.5)], stroke);
        }
        IconKind::Bell => {
            // Minimalist bell dome + brim + clapper
            let dome = vec![
                pt(5.0, 16.5),
                pt(6.5, 14.5),
                pt(6.5, 10.5),
                pt(7.8, 7.2),
                pt(10.0, 5.5),
                pt(12.0, 5.0),
                pt(14.0, 5.5),
                pt(16.2, 7.2),
                pt(17.5, 10.5),
                pt(17.5, 14.5),
                pt(19.0, 16.5),
                pt(5.0, 16.5),
            ];
            painter.add(egui::Shape::line(dome, stroke));
            // Top loop & bottom clapper
            painter.line_segment([pt(12.0, 3.2), pt(12.0, 5.0)], stroke);
            let clapper = vec![pt(10.0, 18.8), pt(11.0, 20.0), pt(13.0, 20.0), pt(14.0, 18.8)];
            painter.add(egui::Shape::line(clapper, stroke));
        }
        IconKind::Mail => {
            // Crisp envelope rectangle + V flap
            let rect = Rect::from_min_max(pt(3.5, 5.5), pt(20.5, 18.5));
            painter.rect_stroke(rect, 2.2 * s, stroke, egui::StrokeKind::Middle);
            let flap = vec![pt(4.2, 6.8), pt(12.0, 12.8), pt(19.8, 6.8)];
            painter.add(egui::Shape::line(flap, stroke));
        }
        IconKind::Hash => {
            // Crisp # channels grid
            painter.line_segment([pt(4.5, 9.0), pt(19.5, 9.0)], stroke);
            painter.line_segment([pt(4.5, 15.0), pt(19.5, 15.0)], stroke);
            painter.line_segment([pt(10.0, 4.5), pt(8.0, 19.5)], stroke);
            painter.line_segment([pt(16.0, 4.5), pt(14.0, 19.5)], stroke);
        }
        IconKind::EditNote => {
            // Open square pad + diagonal pen nib
            let pad = vec![
                pt(11.5, 4.5),
                pt(5.5, 4.5),
                pt(4.5, 5.5),
                pt(4.5, 18.5),
                pt(5.5, 19.5),
                pt(18.5, 19.5),
                pt(19.5, 18.5),
                pt(19.5, 12.5),
            ];
            painter.add(egui::Shape::line(pad, stroke));
            let pen = vec![
                pt(18.5, 3.8),
                pt(20.2, 5.5),
                pt(12.0, 13.7),
                pt(9.3, 14.7),
                pt(10.3, 12.0),
                pt(18.5, 3.8),
            ];
            painter.add(egui::Shape::line(pen, stroke));
        }
        IconKind::AlertTriangle => {
            // Clean warning triangle + exclamation mark
            let tri = vec![
                pt(12.0, 4.0),
                pt(20.5, 19.0),
                pt(3.5, 19.0),
                pt(12.0, 4.0),
            ];
            painter.add(egui::Shape::line(tri, stroke));
            painter.line_segment([pt(12.0, 9.5), pt(12.0, 13.8)], stroke);
            painter.circle_filled(pt(12.0, 16.5), 1.15 * s, color);
        }
        IconKind::ChevronDown => {
            let v = vec![pt(6.0, 9.0), pt(12.0, 15.0), pt(18.0, 9.0)];
            painter.add(egui::Shape::line(v, stroke));
        }
        IconKind::ChevronUp => {
            let v = vec![pt(6.0, 15.0), pt(12.0, 9.0), pt(18.0, 15.0)];
            painter.add(egui::Shape::line(v, stroke));
        }
        IconKind::Sliders => {
            // Three horizontal slider tracks with knobs (Manage Channel)
            painter.line_segment([pt(4.0, 6.5), pt(20.0, 6.5)], stroke);
            painter.circle_filled(pt(9.0, 6.5), 2.3 * s, color);
            painter.line_segment([pt(4.0, 12.0), pt(20.0, 12.0)], stroke);
            painter.circle_filled(pt(15.5, 12.0), 2.3 * s, color);
            painter.line_segment([pt(4.0, 17.5), pt(20.0, 17.5)], stroke);
            painter.circle_filled(pt(10.5, 17.5), 2.3 * s, color);
        }
        IconKind::Home => {
            // Clean minimalist house outline for Console
            let roof = vec![pt(3.5, 11.0), pt(12.0, 4.0), pt(20.5, 11.0)];
            painter.add(egui::Shape::line(roof, stroke));
            let walls = vec![
                pt(6.0, 9.5),
                pt(6.0, 19.5),
                pt(18.0, 19.5),
                pt(18.0, 9.5),
            ];
            painter.add(egui::Shape::line(walls, stroke));
            let door = vec![pt(10.0, 19.5), pt(10.0, 14.0), pt(14.0, 14.0), pt(14.0, 19.5)];
            painter.add(egui::Shape::line(door, stroke));
        }
        IconKind::History => {
            // Clock-rewind circle with arrow + clock hands (Recent Conversations)
            let mut arc = Vec::with_capacity(14);
            // Arc from ~150 deg clockwise to 360+90 deg (leave opening top-left for arrow)
            let c = pt(12.5, 12.0);
            let r = 7.8 * s;
            for step in 0..=14 {
                let deg = -140.0_f32 + (step as f32) * (295.0 / 14.0);
                let rad = deg.to_radians();
                arc.push(Pos2::new(c.x + rad.cos() * r, c.y + rad.sin() * r));
            }
            painter.add(egui::Shape::line(arc, stroke));
            // Rewind arrowhead on top-left
            let arrow = vec![pt(4.0, 6.2), pt(4.5, 10.2), pt(8.4, 9.4)];
            painter.add(egui::Shape::line(arrow, stroke));
            // Clock hands
            painter.line_segment([c, pt(12.5, 7.8)], stroke);
            painter.line_segment([c, pt(15.8, 13.8)], stroke);
        }
        IconKind::Plus => {
            painter.line_segment([pt(12.0, 5.0), pt(12.0, 19.0)], stroke);
            painter.line_segment([pt(5.0, 12.0), pt(19.0, 12.0)], stroke);
        }
        IconKind::ArrowUpDown => {
            // Up arrow on left, down arrow on right (Quick Jump)
            painter.line_segment([pt(8.0, 5.0), pt(8.0, 19.0)], stroke);
            let up = vec![pt(4.8, 8.2), pt(8.0, 5.0), pt(11.2, 8.2)];
            painter.add(egui::Shape::line(up, stroke));
            painter.line_segment([pt(16.0, 5.0), pt(16.0, 19.0)], stroke);
            let dn = vec![pt(12.8, 15.8), pt(16.0, 19.0), pt(19.2, 15.8)];
            painter.add(egui::Shape::line(dn, stroke));
        }
        IconKind::FolderPlus => {
            // Minimalist folder outline + tiny plus
            let folder = vec![
                pt(3.5, 6.5),
                pt(9.5, 6.5),
                pt(11.5, 9.0),
                pt(20.5, 9.0),
                pt(20.5, 18.5),
                pt(3.5, 18.5),
                pt(3.5, 6.5),
            ];
            painter.add(egui::Shape::line(folder, stroke));
            painter.line_segment([pt(12.0, 11.5), pt(12.0, 16.0)], stroke);
            painter.line_segment([pt(9.8, 13.8), pt(14.2, 13.8)], stroke);
        }
        IconKind::CheckCheck => {
            // Double checkmark (Mark All Read)
            let c1 = vec![pt(3.5, 12.5), pt(7.5, 16.5), pt(15.0, 7.5)];
            painter.add(egui::Shape::line(c1, stroke));
            let c2 = vec![pt(9.5, 13.0), pt(13.0, 16.5), pt(20.5, 7.5)];
            painter.add(egui::Shape::line(c2, stroke));
        }
        IconKind::Eyedropper => {
            // Pipette body & bulb (angled 45 deg)
            let body = vec![
                pt(5.0, 19.0),
                pt(7.5, 13.5),
                pt(14.5, 6.5),
                pt(17.5, 9.5),
                pt(10.5, 16.5),
                pt(5.0, 19.0),
            ];
            painter.add(egui::Shape::line(body, stroke));
            // Collar & top bulb
            painter.line_segment([pt(13.0, 5.0), pt(19.0, 11.0)], stroke);
            painter.circle_stroke(pt(18.0, 6.0), 2.3 * s, stroke);
        }
        IconKind::Link => {
            // Two interlocking diagonal link loops
            let a = vec![
                pt(10.5, 13.5),
                pt(7.5, 16.5),
                pt(5.5, 16.5),
                pt(5.0, 14.5),
                pt(8.0, 11.5),
                pt(10.5, 11.5),
            ];
            let b = vec![
                pt(13.5, 10.5),
                pt(16.5, 7.5),
                pt(18.5, 7.5),
                pt(19.0, 9.5),
                pt(16.0, 12.5),
                pt(13.5, 12.5),
            ];
            painter.add(egui::Shape::line(a, stroke));
            painter.add(egui::Shape::line(b, stroke));
            painter.line_segment([pt(9.5, 14.5), pt(14.5, 9.5)], stroke);
        }
        IconKind::User => {
            painter.circle_stroke(pt(12.0, 8.0), 3.6 * s, stroke);
            let shoulders = vec![
                pt(5.0, 19.5),
                pt(6.2, 16.0),
                pt(9.0, 14.5),
                pt(15.0, 14.5),
                pt(17.8, 16.0),
                pt(19.0, 19.5),
            ];
            painter.add(egui::Shape::line(shoulders, stroke));
        }
        IconKind::UserCircle => {
            painter.circle_stroke(pt(12.0, 12.0), 8.5 * s, stroke);
            painter.circle_stroke(pt(12.0, 9.5), 2.6 * s, stroke);
            let arc = vec![
                pt(7.2, 17.8),
                pt(9.0, 15.2),
                pt(15.0, 15.2),
                pt(16.8, 17.8),
            ];
            painter.add(egui::Shape::line(arc, stroke));
        }
        IconKind::Smile => {
            painter.circle_stroke(pt(12.0, 12.0), 8.5 * s, stroke);
            painter.circle_filled(pt(9.2, 9.8), 1.2 * s, color);
            painter.circle_filled(pt(14.8, 9.8), 1.2 * s, color);
            let mouth = vec![
                pt(8.2, 14.2),
                pt(10.0, 16.2),
                pt(14.0, 16.2),
                pt(15.8, 14.2),
            ];
            painter.add(egui::Shape::line(mouth, stroke));
        }
        IconKind::Eye => {
            let top = vec![
                pt(3.0, 12.0),
                pt(7.0, 7.0),
                pt(12.0, 6.0),
                pt(17.0, 7.0),
                pt(21.0, 12.0),
            ];
            let bot = vec![
                pt(3.0, 12.0),
                pt(7.0, 17.0),
                pt(12.0, 18.0),
                pt(17.0, 17.0),
                pt(21.0, 12.0),
            ];
            painter.add(egui::Shape::line(top, stroke));
            painter.add(egui::Shape::line(bot, stroke));
            painter.circle_stroke(pt(12.0, 12.0), 2.8 * s, stroke);
        }
        IconKind::EyeSlash => {
            let top = vec![
                pt(3.0, 12.0),
                pt(7.0, 7.2),
                pt(12.0, 6.2),
                pt(17.0, 7.2),
                pt(21.0, 12.0),
            ];
            let bot = vec![
                pt(3.0, 12.0),
                pt(7.0, 16.8),
                pt(12.0, 17.8),
                pt(17.0, 16.8),
                pt(21.0, 12.0),
            ];
            painter.add(egui::Shape::line(top, stroke));
            painter.add(egui::Shape::line(bot, stroke));
            painter.circle_stroke(pt(12.0, 12.0), 2.4 * s, stroke);
            painter.line_segment([pt(4.5, 4.5), pt(19.5, 19.5)], stroke);
        }
        IconKind::Ban => {
            painter.circle_stroke(pt(12.0, 12.0), 8.2 * s, stroke);
            painter.line_segment([pt(6.2, 6.2), pt(17.8, 17.8)], stroke);
        }
        IconKind::HelpCircle => {
            painter.circle_stroke(pt(12.0, 12.0), 8.5 * s, stroke);
            let q = vec![
                pt(9.5, 9.2),
                pt(10.5, 7.5),
                pt(13.2, 7.5),
                pt(14.5, 9.0),
                pt(14.0, 11.0),
                pt(12.0, 12.2),
                pt(12.0, 13.8),
            ];
            painter.add(egui::Shape::line(q, stroke));
            painter.circle_filled(pt(12.0, 16.8), 1.15 * s, color);
        }
        IconKind::ImageUpload => {
            let rect = Rect::from_min_max(pt(3.5, 4.5), pt(20.5, 19.5));
            painter.rect_stroke(rect, 2.5 * s, stroke, egui::StrokeKind::Inside);
            painter.circle_filled(pt(8.5, 9.5), 1.5 * s, color);
            painter.add(egui::Shape::line(
                vec![pt(4.5, 17.5), pt(9.5, 13.0), pt(13.0, 16.0), pt(16.5, 12.0), pt(19.5, 16.5)],
                stroke,
            ));
        }
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { ((x as f32) + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn paint_animated_button_bg(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    hover_t: f32,
    fill: Color32,
    active: bool,
) -> Rect {
    let draw_rect = rect.expand(hover_t * 0.8);
    if hover_t > 0.02 || active {
        let shadow_alpha = ((hover_t.max(if active { 0.8 } else { 0.0 })) * 85.0) as u8;
        let shadow = egui::epaint::Shadow {
            offset: [0, 2],
            blur: 6,
            spread: 0,
            color: Color32::from_black_alpha(shadow_alpha),
        };
        painter.add(shadow.as_shape(draw_rect, radius));
        painter.rect_filled(draw_rect, radius, fill);
    }
    draw_rect
}

/// Compact 26x26 icon button for the BBCode formatting toolbar with smooth hover animation & shadow.
pub fn toolbar_icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    tooltip: &str,
    active: bool,
    rest_col: Color32,
    hover_bg: Color32,
    active_bg: Color32,
    hover_col: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let hover_t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    let bg = if active {
        active_bg
    } else {
        lerp_color(Color32::TRANSPARENT, hover_bg, hover_t)
    };
    let draw_rect = paint_animated_button_bg(ui.painter(), rect, 7.0, hover_t, bg, active);
    let col = if active {
        Color32::WHITE
    } else {
        lerp_color(rest_col, hover_col, hover_t)
    };
    paint_icon(ui.painter(), draw_rect.center(), 15.0, icon, col);
    resp
}

/// Compact 26x26 typographic glyph button (for B / I / U / S / x² / x₂) matching `toolbar_icon_button`.
pub fn toolbar_glyph_button(
    ui: &mut egui::Ui,
    text: egui::RichText,
    tooltip: &str,
    hover_bg: Color32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let hover_t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    let bg = lerp_color(Color32::TRANSPARENT, hover_bg, hover_t);
    let draw_rect = paint_animated_button_bg(ui.painter(), rect, 7.0, hover_t, bg, false);
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(draw_rect)
            .layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)),
    );
    child_ui.add(egui::Label::new(text).selectable(false));
    resp
}

/// Render a clean modern icon + label button (used in the top bar) with smooth hover animation & shadow.
pub fn icon_text_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    label: &str,
    rest_col: Color32,
    hover_bg: Color32,
    hover_col: Color32,
) -> egui::Response {
    let font_id = egui::FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, rest_col);
    let pad_x = 9.0_f32;
    let icon_sz = 14.0_f32;
    let gap = 5.0_f32;
    let total_w = pad_x * 2.0 + icon_sz + gap + galley.size().x;
    let total_h = 24.0_f32;

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, total_h), egui::Sense::click());
    let hover_t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());
    let bg = lerp_color(Color32::TRANSPARENT, hover_bg, hover_t);
    let draw_rect = paint_animated_button_bg(ui.painter(), rect, 7.0, hover_t, bg, false);
    let col = lerp_color(rest_col, hover_col, hover_t);
    let icon_center = Pos2::new(draw_rect.min.x + pad_x + icon_sz * 0.5, draw_rect.center().y);
    paint_icon(ui.painter(), icon_center, icon_sz, icon, col);

    let text_pos = Pos2::new(
        draw_rect.min.x + pad_x + icon_sz + gap,
        draw_rect.center().y - galley.size().y * 0.5,
    );
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), egui::FontId::proportional(13.0), col);
    ui.painter().galley(text_pos, galley, col);
    resp
}

/// Modern rounded vector icon button for the conversation top bar with hover animation & drop shadow.
#[allow(clippy::too_many_arguments)]
pub fn header_icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    badge: Option<&str>,
    active: bool,
    status_dot: Option<Color32>,
    rest_col: Color32,
    hover_col: Color32,
    hover_bg: Color32,
    active_bg: Color32,
    tooltip: &str,
) -> egui::Response {
    let icon_sz = 16.0_f32;
    let h = 28.0_f32;
    let badge_galley = badge.map(|b| {
        ui.painter().layout_no_wrap(
            b.to_string(),
            egui::FontId::proportional(10.5),
            Color32::WHITE,
        )
    });
    let w = if let Some(g) = &badge_galley {
        let pill_w = (g.size().x + 8.0).max(16.0);
        8.0 + icon_sz + 4.0 + pill_w + 6.0
    } else {
        30.0_f32
    };

    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::click());
    let resp = resp.on_hover_text(tooltip);
    let pressed_or_active = resp.is_pointer_button_down_on() || active;
    let hover_t = ui.ctx().animate_bool_responsive(resp.id, resp.hovered());

    let bg = if pressed_or_active {
        active_bg
    } else {
        lerp_color(Color32::TRANSPARENT, hover_bg, hover_t)
    };
    let draw_rect = paint_animated_button_bg(ui.painter(), rect, 8.0, hover_t, bg, pressed_or_active);

    let col = if pressed_or_active {
        Color32::WHITE
    } else {
        lerp_color(rest_col, hover_col, hover_t)
    };

    if let Some(g) = badge_galley {
        let icon_center = Pos2::new(draw_rect.min.x + 8.0 + icon_sz * 0.5, draw_rect.center().y);
        paint_icon(ui.painter(), icon_center, icon_sz, icon, col);

        let pill_w = (g.size().x + 8.0).max(16.0);
        let pill_h = (g.size().y + 3.0).max(14.0);
        let pill_rect = Rect::from_center_size(
            Pos2::new(icon_center.x + icon_sz * 0.5 + 4.0 + pill_w * 0.5, draw_rect.center().y),
            Vec2::new(pill_w, pill_h),
        );
        let pill_fill = if pressed_or_active {
            Color32::from_rgba_unmultiplied(255, 255, 255, 55)
        } else {
            active_bg
        };
        ui.painter().rect_filled(pill_rect, pill_h * 0.5, pill_fill);
        let tpos = Pos2::new(
            pill_rect.center().x - g.size().x * 0.5,
            pill_rect.center().y - g.size().y * 0.5,
        );
        ui.painter().galley(tpos, g, Color32::WHITE);
    } else {
        paint_icon(ui.painter(), draw_rect.center(), icon_sz, icon, col);
        if let Some(dot_col) = status_dot {
            ui.painter().circle_filled(
                Pos2::new(rect.center().x + 8.0, rect.center().y - 7.0),
                3.0,
                dot_col,
            );
        }
    }

    resp
}
