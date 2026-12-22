use egui::{Color32, Stroke, Visuals};
use fchat_protocol::{CharacterColor, Gender, Status};
use fchat_storage::{ColorblindMode, ThemeKind};

/// Symbol prepended to vanished users' names so they are immediately recognizable.
pub const VANISHED_SYMBOL: &str = "◌ ";

/// Format a character's display name, prepending `VANISHED_SYMBOL` when vanished.
pub fn format_character_display_name(name: &str, is_vanished: bool) -> String {
    format_character_display_name_with_prefix(name, is_vanished, None)
}

/// Format a character's plain-text display name with optional vanished symbol and custom prefix.
pub fn format_character_display_name_with_prefix(
    name: &str,
    is_vanished: bool,
    custom_prefix: Option<&str>,
) -> String {
    let prefix = custom_prefix.map(str::trim).filter(|p| !p.is_empty());
    match (is_vanished, prefix) {
        (true, Some(p)) => format!("{VANISHED_SYMBOL}{p} {name}"),
        (true, None) => format!("{VANISHED_SYMBOL}{name}"),
        (false, Some(p)) => format!("{p} {name}"),
        (false, None) => name.to_string(),
    }
}

/// Build an `egui::text::LayoutJob` for a character's display name where any custom prefix
/// is always rendered in `bold_font_family()` (with full emoji/symbol fallback), while the
/// character name itself uses `bold_font_family()` when `name_bold` is true or proportional
/// font otherwise.
#[allow(clippy::too_many_arguments)]
pub fn character_name_layout_job(
    leading: &str,
    name: &str,
    trailing: &str,
    is_vanished: bool,
    custom_prefix: Option<&str>,
    color: Color32,
    font_size: f32,
    name_bold: bool,
    italics: bool,
) -> egui::text::LayoutJob {
    let bold_family = crate::fonts::bold_font_family();
    let name_family = if name_bold {
        bold_family.clone()
    } else {
        egui::FontFamily::Proportional
    };
    let name_fmt = egui::text::TextFormat {
        font_id: egui::FontId::new(font_size, name_family),
        color,
        italics,
        ..Default::default()
    };
    let bold_fmt = egui::text::TextFormat {
        font_id: egui::FontId::new(font_size, bold_family),
        color,
        italics,
        ..Default::default()
    };

    let mut job = egui::text::LayoutJob::default();
    if !leading.is_empty() {
        job.append(leading, 0.0, name_fmt.clone());
    }
    if is_vanished {
        job.append(VANISHED_SYMBOL, 0.0, bold_fmt.clone());
    }
    if let Some(prefix) = custom_prefix.map(str::trim).filter(|p| !p.is_empty()) {
        job.append(prefix, 0.0, bold_fmt);
        job.append(" ", 0.0, name_fmt.clone());
    }
    job.append(name, 0.0, name_fmt.clone());
    if !trailing.is_empty() {
        job.append(trailing, 0.0, name_fmt);
    }
    job
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub dark: bool,
    pub body_bg: Color32,
    pub sidebar_bg: Color32,
    pub panel_bg: Color32,
    pub input_bg: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub own_msg_bg: Color32,
    pub highlight_bg: Color32,
    pub warn_bg: Color32,
    pub ad_bg: Color32,
    pub timestamp_bg: Color32,
    pub timestamp_fg: Color32,
    pub bookmark: Color32,
}

impl ThemePalette {
    pub fn for_theme(kind: ThemeKind) -> Self {
        match kind {
            // Exact Horizon default deep-navy palette (`_default_variables.scss`)
            ThemeKind::DefaultNavy => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x18, 0x18, 0x30),
                sidebar_bg: Color32::from_rgb(0x14, 0x14, 0x28),
                panel_bg: Color32::from_rgb(0x28, 0x28, 0x51),
                input_bg: Color32::from_rgb(0x22, 0x22, 0x46),
                border: Color32::from_rgb(0x39, 0x39, 0x71),
                text_primary: Color32::from_rgb(0xe8, 0xe8, 0xf6),
                text_muted: Color32::from_rgb(0x88, 0x88, 0xc2),
                accent: Color32::from_rgb(0x04, 0x47, 0xaf),
                accent_hover: Color32::from_rgb(0x16, 0x5f, 0xd1),
                success: Color32::from_rgb(0x00, 0x91, 0x00),
                warning: Color32::from_rgb(0xf2, 0x9c, 0x00),
                danger: Color32::from_rgb(0xc6, 0x28, 0x28),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x39, 0x39, 0x71, 0x55),
                highlight_bg: Color32::from_rgba_unmultiplied(0xf2, 0x9c, 0x00, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0x93, 0x03, 0x00, 0x55),
                ad_bg: Color32::from_rgba_unmultiplied(0x28, 0x28, 0x51, 0x80),
                timestamp_bg: Color32::from_rgb(0x3a, 0x3a, 0x5c),
                timestamp_fg: Color32::from_rgb(0xda, 0xda, 0xe8),
                bookmark: Color32::from_rgb(0x66, 0xcc, 0x33),
            },
            ThemeKind::Dark => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x10, 0x10, 0x10),
                sidebar_bg: Color32::from_rgb(0x16, 0x16, 0x16),
                panel_bg: Color32::from_rgb(0x24, 0x24, 0x24),
                input_bg: Color32::from_rgb(0x1c, 0x1c, 0x1c),
                border: Color32::from_rgb(0x3c, 0x3c, 0x3c),
                text_primary: Color32::from_rgb(0xdd, 0xdd, 0xdd),
                text_muted: Color32::from_rgb(0x88, 0x88, 0x88),
                accent: Color32::from_rgb(0x1a, 0x56, 0xdb),
                accent_hover: Color32::from_rgb(0x2b, 0x6c, 0xf0),
                success: Color32::from_rgb(0x00, 0x91, 0x00),
                warning: Color32::from_rgb(0xc2, 0x6c, 0x00),
                danger: Color32::from_rgb(0xb8, 0x22, 0x22),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x4c, 0x4c, 0x4c, 0x45),
                highlight_bg: Color32::from_rgba_unmultiplied(0xc2, 0x6c, 0x00, 0x40),
                warn_bg: Color32::from_rgba_unmultiplied(0x8c, 0x03, 0x00, 0x55),
                ad_bg: Color32::from_rgba_unmultiplied(0x2a, 0x2a, 0x2a, 0x80),
                timestamp_bg: Color32::from_rgb(0x30, 0x30, 0x30),
                timestamp_fg: Color32::from_rgb(0xcc, 0xcc, 0xcc),
                bookmark: Color32::from_rgb(0x66, 0xcc, 0x33),
            },
            // OLED true-black theme: pure #000000 for main & sidebar backgrounds
            ThemeKind::TruePureDark => Self {
                dark: true,
                body_bg: Color32::BLACK,
                sidebar_bg: Color32::BLACK,
                panel_bg: Color32::from_rgb(0x0a, 0x0a, 0x0a),
                input_bg: Color32::from_rgb(0x06, 0x06, 0x06),
                border: Color32::from_rgb(0x1f, 0x1f, 0x1f),
                text_primary: Color32::from_rgb(0xe4, 0xe4, 0xe4),
                text_muted: Color32::from_rgb(0x7c, 0x7c, 0x7c),
                accent: Color32::from_rgb(0x1d, 0x5f, 0xe6),
                accent_hover: Color32::from_rgb(0x35, 0x78, 0xff),
                success: Color32::from_rgb(0x00, 0xa3, 0x2a),
                warning: Color32::from_rgb(0xd4, 0x7a, 0x00),
                danger: Color32::from_rgb(0xcc, 0x29, 0x29),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x1f, 0x1f, 0x1f, 0x55),
                highlight_bg: Color32::from_rgba_unmultiplied(0xd4, 0x7a, 0x00, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0x99, 0x08, 0x08, 0x55),
                ad_bg: Color32::from_rgba_unmultiplied(0x10, 0x10, 0x10, 0x90),
                timestamp_bg: Color32::from_rgb(0x14, 0x14, 0x14),
                timestamp_fg: Color32::from_rgb(0xa8, 0xa8, 0xa8),
                bookmark: Color32::from_rgb(0x66, 0xcc, 0x33),
            },
            ThemeKind::Light => Self {
                dark: false,
                body_bg: Color32::from_rgb(0xf6, 0xf7, 0xfb),
                sidebar_bg: Color32::from_rgb(0xeb, 0xee, 0xf5),
                panel_bg: Color32::from_rgb(0xff, 0xff, 0xff),
                input_bg: Color32::from_rgb(0xff, 0xff, 0xff),
                border: Color32::from_rgb(0xc8, 0xd0, 0xe0),
                text_primary: Color32::from_rgb(0x1a, 0x1e, 0x2c),
                text_muted: Color32::from_rgb(0x60, 0x68, 0x7c),
                accent: Color32::from_rgb(0x14, 0x56, 0xc2),
                accent_hover: Color32::from_rgb(0x22, 0x6b, 0xdf),
                success: Color32::from_rgb(0x12, 0x80, 0x24),
                warning: Color32::from_rgb(0xc8, 0x75, 0x00),
                danger: Color32::from_rgb(0xc0, 0x20, 0x20),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x14, 0x56, 0xc2, 0x18),
                highlight_bg: Color32::from_rgba_unmultiplied(0xf2, 0x9c, 0x00, 0x35),
                warn_bg: Color32::from_rgba_unmultiplied(0xc0, 0x20, 0x20, 0x22),
                ad_bg: Color32::from_rgba_unmultiplied(0xe2, 0xe8, 0xf4, 0x90),
                timestamp_bg: Color32::from_rgb(0xde, 0xe2, 0xec),
                timestamp_fg: Color32::from_rgb(0x3a, 0x42, 0x56),
                bookmark: Color32::from_rgb(0x28, 0x8c, 0x16),
            },
            ThemeKind::Dracula => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x28, 0x2a, 0x36),
                sidebar_bg: Color32::from_rgb(0x21, 0x22, 0x2c),
                panel_bg: Color32::from_rgb(0x34, 0x37, 0x46),
                input_bg: Color32::from_rgb(0x2e, 0x31, 0x40),
                border: Color32::from_rgb(0x44, 0x47, 0x5a),
                text_primary: Color32::from_rgb(0xf8, 0xf8, 0xf2),
                text_muted: Color32::from_rgb(0x88, 0x96, 0xc4),
                accent: Color32::from_rgb(0x7c, 0x56, 0xc9),
                accent_hover: Color32::from_rgb(0x95, 0x6f, 0xe6),
                success: Color32::from_rgb(0x50, 0xfa, 0x7b),
                warning: Color32::from_rgb(0xff, 0xb8, 0x6c),
                danger: Color32::from_rgb(0xff, 0x55, 0x55),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x44, 0x47, 0x5a, 0x66),
                highlight_bg: Color32::from_rgba_unmultiplied(0xff, 0xb8, 0x6c, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0xff, 0x55, 0x55, 0x40),
                ad_bg: Color32::from_rgba_unmultiplied(0x34, 0x37, 0x46, 0x80),
                timestamp_bg: Color32::from_rgb(0x3d, 0x40, 0x52),
                timestamp_fg: Color32::from_rgb(0xd8, 0xd8, 0xe8),
                bookmark: Color32::from_rgb(0x50, 0xfa, 0x7b),
            },
            ThemeKind::Latte => Self {
                dark: false,
                body_bg: Color32::from_rgb(0xef, 0xf1, 0xf5),
                sidebar_bg: Color32::from_rgb(0xe6, 0xe9, 0xef),
                panel_bg: Color32::from_rgb(0xfb, 0xfc, 0xfe),
                input_bg: Color32::from_rgb(0xff, 0xff, 0xff),
                border: Color32::from_rgb(0xbc, 0xc0, 0xcc),
                text_primary: Color32::from_rgb(0x4c, 0x4f, 0x69),
                text_muted: Color32::from_rgb(0x6c, 0x6f, 0x85),
                accent: Color32::from_rgb(0x1e, 0x66, 0xf5),
                accent_hover: Color32::from_rgb(0x37, 0x79, 0xf8),
                success: Color32::from_rgb(0x40, 0xa0, 0x2b),
                warning: Color32::from_rgb(0xdf, 0x8e, 0x1d),
                danger: Color32::from_rgb(0xd2, 0x0f, 0x39),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x1e, 0x66, 0xf5, 0x18),
                highlight_bg: Color32::from_rgba_unmultiplied(0xfe, 0x64, 0x0b, 0x28),
                warn_bg: Color32::from_rgba_unmultiplied(0xd2, 0x0f, 0x39, 0x20),
                ad_bg: Color32::from_rgba_unmultiplied(0xdc, 0xe0, 0xe8, 0x90),
                timestamp_bg: Color32::from_rgb(0xdc, 0xe0, 0xe8),
                timestamp_fg: Color32::from_rgb(0x5c, 0x5f, 0x77),
                bookmark: Color32::from_rgb(0x40, 0xa0, 0x2b),
            },
            ThemeKind::Frappe => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x30, 0x34, 0x46),
                sidebar_bg: Color32::from_rgb(0x29, 0x2c, 0x3c),
                panel_bg: Color32::from_rgb(0x41, 0x45, 0x59),
                input_bg: Color32::from_rgb(0x38, 0x3c, 0x4f),
                border: Color32::from_rgb(0x51, 0x57, 0x6d),
                text_primary: Color32::from_rgb(0xc6, 0xd0, 0xf5),
                text_muted: Color32::from_rgb(0xa5, 0xad, 0xce),
                accent: Color32::from_rgb(0x72, 0x8f, 0xd8),
                accent_hover: Color32::from_rgb(0x8c, 0xaa, 0xee),
                success: Color32::from_rgb(0xa6, 0xd1, 0x89),
                warning: Color32::from_rgb(0xef, 0x9f, 0x76),
                danger: Color32::from_rgb(0xe7, 0x82, 0x84),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x51, 0x57, 0x6d, 0x60),
                highlight_bg: Color32::from_rgba_unmultiplied(0xef, 0x9f, 0x76, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0xe7, 0x82, 0x84, 0x38),
                ad_bg: Color32::from_rgba_unmultiplied(0x41, 0x45, 0x59, 0x80),
                timestamp_bg: Color32::from_rgb(0x47, 0x4c, 0x63),
                timestamp_fg: Color32::from_rgb(0xb5, 0xbf, 0xe2),
                bookmark: Color32::from_rgb(0xa6, 0xd1, 0x89),
            },
            ThemeKind::Macchiato => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x24, 0x27, 0x3a),
                sidebar_bg: Color32::from_rgb(0x1e, 0x20, 0x30),
                panel_bg: Color32::from_rgb(0x36, 0x3a, 0x4f),
                input_bg: Color32::from_rgb(0x2d, 0x30, 0x44),
                border: Color32::from_rgb(0x49, 0x4d, 0x64),
                text_primary: Color32::from_rgb(0xca, 0xd3, 0xf5),
                text_muted: Color32::from_rgb(0xa5, 0xad, 0xcb),
                accent: Color32::from_rgb(0x6e, 0x93, 0xdf),
                accent_hover: Color32::from_rgb(0x8a, 0xad, 0xf4),
                success: Color32::from_rgb(0xa6, 0xda, 0x95),
                warning: Color32::from_rgb(0xf5, 0xa9, 0x7f),
                danger: Color32::from_rgb(0xed, 0x87, 0x96),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x49, 0x4d, 0x64, 0x60),
                highlight_bg: Color32::from_rgba_unmultiplied(0xf5, 0xa9, 0x7f, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0xed, 0x87, 0x96, 0x38),
                ad_bg: Color32::from_rgba_unmultiplied(0x36, 0x3a, 0x4f, 0x80),
                timestamp_bg: Color32::from_rgb(0x3e, 0x42, 0x59),
                timestamp_fg: Color32::from_rgb(0xb8, 0xc0, 0xe0),
                bookmark: Color32::from_rgb(0xa6, 0xda, 0x95),
            },
            ThemeKind::Mocha => Self {
                dark: true,
                body_bg: Color32::from_rgb(0x1e, 0x1e, 0x2e),
                sidebar_bg: Color32::from_rgb(0x18, 0x18, 0x25),
                panel_bg: Color32::from_rgb(0x31, 0x32, 0x44),
                input_bg: Color32::from_rgb(0x28, 0x29, 0x3a),
                border: Color32::from_rgb(0x45, 0x47, 0x5a),
                text_primary: Color32::from_rgb(0xcd, 0xd6, 0xf4),
                text_muted: Color32::from_rgb(0x93, 0x99, 0xb2),
                accent: Color32::from_rgb(0x6c, 0x8c, 0xe8),
                accent_hover: Color32::from_rgb(0x89, 0xb4, 0xfa),
                success: Color32::from_rgb(0xa6, 0xe3, 0xa1),
                warning: Color32::from_rgb(0xfa, 0xb3, 0x87),
                danger: Color32::from_rgb(0xf3, 0x8b, 0xa8),
                own_msg_bg: Color32::from_rgba_unmultiplied(0x45, 0x47, 0x5a, 0x60),
                highlight_bg: Color32::from_rgba_unmultiplied(0xfa, 0xb3, 0x87, 0x38),
                warn_bg: Color32::from_rgba_unmultiplied(0xf3, 0x8b, 0xa8, 0x38),
                ad_bg: Color32::from_rgba_unmultiplied(0x31, 0x32, 0x44, 0x80),
                timestamp_bg: Color32::from_rgb(0x38, 0x3a, 0x4f),
                timestamp_fg: Color32::from_rgb(0xba, 0xc2, 0xde),
                bookmark: Color32::from_rgb(0xa6, 0xe3, 0xa1),
            },
        }
    }

    pub fn apply_to_egui(&self, ctx: &egui::Context, font_size: f32) {
        let mut visuals = if self.dark {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.window_fill = self.panel_bg;
        visuals.panel_fill = self.body_bg;
        visuals.faint_bg_color = self.sidebar_bg;
        visuals.extreme_bg_color = self.input_bg;
        visuals.override_text_color = Some(self.text_primary);
        visuals.selection.bg_fill = self.accent;
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        let corner = egui::CornerRadius::same(7);
        let btn_rest_fill = if self.dark {
            Color32::from_rgb(
                self.panel_bg.r().saturating_add(10),
                self.panel_bg.g().saturating_add(11),
                self.panel_bg.b().saturating_add(14),
            )
        } else {
            self.panel_bg
        };
        let btn_hover_fill = if self.dark {
            Color32::from_rgb(
                self.border.r().saturating_add(12),
                self.border.g().saturating_add(14),
                self.border.b().saturating_add(20),
            )
        } else {
            self.border
        };

        visuals.widgets.noninteractive.bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, self.text_primary);
        visuals.widgets.noninteractive.corner_radius = corner;

        visuals.widgets.inactive.bg_fill = btn_rest_fill;
        visuals.widgets.inactive.weak_bg_fill = btn_rest_fill;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, self.border);
        visuals.widgets.inactive.corner_radius = corner;
        visuals.widgets.inactive.expansion = 0.0;

        visuals.widgets.hovered.bg_fill = self.accent_hover;
        visuals.widgets.hovered.weak_bg_fill = btn_hover_fill;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.5_f32, self.accent_hover);
        visuals.widgets.hovered.fg_stroke = Stroke::new(
            1.5_f32,
            if self.dark { Color32::WHITE } else { self.text_primary },
        );
        visuals.widgets.hovered.corner_radius = corner;
        visuals.widgets.hovered.expansion = 1.5;

        visuals.widgets.active.bg_fill = self.accent;
        visuals.widgets.active.weak_bg_fill = self.accent;
        visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, self.accent_hover);
        visuals.widgets.active.fg_stroke = Stroke::new(
            1.8_f32,
            if self.dark { Color32::WHITE } else { self.text_primary },
        );
        visuals.widgets.active.corner_radius = corner;
        visuals.widgets.active.expansion = 0.5;

        visuals.widgets.open.corner_radius = corner;
        visuals.window_stroke = Stroke::new(1.0_f32, self.border);
        visuals.window_corner_radius = egui::CornerRadius::same(9);
        visuals.popup_shadow = egui::epaint::Shadow {
            offset: [0, 3],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(if self.dark { 110 } else { 45 }),
        };
        // Show pointing-hand cursor on all clickable widgets (buttons, cards, names, tabs)
        visuals.interact_cursor = Some(egui::CursorIcon::PointingHand);
        ctx.set_visuals(visuals);

        let mut style = (*ctx.style()).clone();
        // Smooth hover/active animation & plush button padding
        style.animation_time = 0.14;
        style.spacing.button_padding = egui::Vec2::new(10.0, 4.5);
        // Widen the sidebar resize grab area so panel dividers are easy to discover
        style.interaction.resize_grab_radius_side = 7.0;
        let sz = font_size.clamp(11.0, 22.0);
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::proportional(sz),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::proportional(sz * 0.95),
        );
        style.text_styles.insert(
            egui::TextStyle::Small,
            egui::FontId::proportional((sz * 0.82).max(10.0)),
        );
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::proportional(sz * 1.25),
        );
        ctx.set_style(style);
    }

    /// Distinct dusty-violet color for "vanished" users' names (does not collide with F-List gender colors).
    pub fn vanished_name_color(&self) -> Color32 {
        if self.dark {
            Color32::from_rgb(0x9a, 0x86, 0xb8)
        } else {
            Color32::from_rgb(0x6e, 0x58, 0x94)
        }
    }

    /// Resolve a character's display name color, honoring a Horizon custom color override when enabled,
    /// and otherwise falling back to the gender color.
    pub fn character_name_color(
        &self,
        gender: Gender,
        custom_color: Option<CharacterColor>,
        cb: ColorblindMode,
        show_custom_colors: bool,
    ) -> Color32 {
        if show_custom_colors {
            if let Some(cc) = custom_color {
                if let Some((r, g, b)) = cc.rgb(self.dark) {
                    return Color32::from_rgb(r, g, b);
                }
            }
        }
        self.gender_color(gender, cb)
    }

    pub fn gender_color(&self, gender: Gender, cb: ColorblindMode) -> Color32 {
        match cb {
            ColorblindMode::Protanopia | ColorblindMode::Deuteranopia => match gender {
                Gender::Male => Color32::from_rgb(0x2e, 0x86, 0xd1),
                Gender::Female => Color32::from_rgb(0xdb, 0x70, 0x93),
                Gender::Herm => Color32::from_rgb(0xd5, 0x5e, 0x00),
                Gender::MaleHerm => Color32::from_rgb(0x64, 0x95, 0xed),
                Gender::Shemale => Color32::from_rgb(0xf0, 0xe4, 0x42),
                Gender::CuntBoy => Color32::from_rgb(0x0a, 0xc4, 0x8a),
                Gender::Transgender => Color32::from_rgb(0xe6, 0x9f, 0x00),
                Gender::None => self.text_muted,
            },
            ColorblindMode::Tritanopia => match gender {
                Gender::Male => Color32::from_rgb(0x67, 0xa9, 0xcf),
                Gender::Female => Color32::from_rgb(0xf4, 0xa5, 0x82),
                Gender::Herm => Color32::from_rgb(0xc2, 0xa5, 0xcf),
                Gender::MaleHerm => Color32::from_rgb(0x21, 0x66, 0xac),
                Gender::Shemale => Color32::from_rgb(0xef, 0x8a, 0x62),
                Gender::CuntBoy => Color32::from_rgb(0x5a, 0xae, 0x61),
                Gender::Transgender => Color32::from_rgb(0xdf, 0xc2, 0x7d),
                Gender::None => self.text_muted,
            },
            ColorblindMode::None => {
                if gender == Gender::None {
                    return self.text_muted;
                }
                let (r, g, b) = gender.default_rgb();
                if self.dark {
                    Color32::from_rgb(r, g, b)
                } else {
                    // Darken slightly on light backgrounds for crisp contrast
                    Color32::from_rgb(
                        (r as u16 * 3 / 4) as u8,
                        (g as u16 * 3 / 4) as u8,
                        (b as u16 * 3 / 4) as u8,
                    )
                }
            }
        }
    }

    pub fn status_color(&self, status: Status) -> Color32 {
        match status {
            Status::Online | Status::Looking | Status::Crown => self.success,
            Status::Idle | Status::Away | Status::Busy => self.warning,
            Status::Dnd => self.danger,
            Status::Offline => self.text_muted,
        }
    }
}

pub fn status_glyph(status: Status) -> &'static str {
    match status {
        Status::Online => "●",
        Status::Looking => "◉",
        Status::Crown => "♛",
        Status::Idle => "◷",
        Status::Away => "○",
        Status::Busy => "⚙",
        Status::Dnd => "⊘",
        Status::Offline => "×",
    }
}

pub fn gender_marker(gender: Gender) -> &'static str {
    match gender {
        Gender::Male => "♂",
        Gender::Female => "♀",
        Gender::Herm => "⚥",
        Gender::MaleHerm => "♂⚥",
        Gender::Shemale => "☿",
        Gender::CuntBoy => "⚦",
        Gender::Transgender => "⚧",
        Gender::None => "⚪",
    }
}
