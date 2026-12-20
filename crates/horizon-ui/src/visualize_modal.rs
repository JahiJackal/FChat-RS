//! Measurement Visualiser modal (`ActiveModal::VisualizeMeasurement`):
//! Renders crisp black vector silhouettes on a white background with dual Metric & Imperial
//! scale markings so the user can visually compare any right-clicked measurement against
//! common everyday objects, people, animals, and famous landmarks.

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalAction, ModalStates};
use crate::svg_silhouettes::{self, get_or_rasterize_silhouette, SvgSilhouetteDef};
use crate::theme::ThemePalette;
use crate::visualize_presets::{
    copy_color_image_to_clipboard, crop_color_image, get_or_load_custom_preset_texture,
    save_downloaded_preset_bytes, spawn_remote_preset_fetch, DownloadedRemotePreset,
};
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
use fchat_storage::{CustomVisualiserPreset, GeneralSettings};
use std::collections::HashSet;
use std::sync::mpsc::Receiver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetShape {
    Male,
    Female,
    Cylinder,
    BoxPillar,
    Sphere,
}

impl TargetShape {
    pub const ALL: &'static [Self] = &[
        Self::Male,
        Self::Female,
        Self::Cylinder,
        Self::BoxPillar,
        Self::Sphere,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Male => "Human (Male)",
            Self::Female => "Human (Female)",
            Self::Cylinder => "Cylinder / Rod",
            Self::BoxPillar => "Box / Pillar",
            Self::Sphere => "Sphere / Circle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefCategory {
    Small,
    PeopleAndEveryday,
    Buildings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefObjectKind {
    SodaCan,
    Smartphone,
    SodaBottle500,
    HouseCat,
    Ruler1Ft,
    SodaBottle2L,
    BaseballBat,
    CarSedan,
    AvgFemale,
    AvgMale,
    Doorway,
    SchoolBus,
    Elephant,
    Giraffe,
    TwoStoryHouse,
    StatueOfLiberty,
    BigBen,
    GreatPyramid,
    EiffelTower,
    EmpireState,
    BurjKhalifa,
}

#[derive(Debug, Clone, Copy)]
pub struct RefObjectSpec {
    pub kind: RefObjectKind,
    pub name: &'static str,
    pub height_cm: f64,
    pub category: RefCategory,
}

pub const REF_OBJECTS: &[RefObjectSpec] = &[
    // Small Objects
    RefObjectSpec { kind: RefObjectKind::SodaCan, name: "Soda Can (12 oz)", height_cm: 12.3, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::Smartphone, name: "Smartphone", height_cm: 15.0, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::SodaBottle500, name: "Soda Bottle (500 ml)", height_cm: 20.5, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::HouseCat, name: "House Cat", height_cm: 25.0, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::Ruler1Ft, name: "Ruler (1 ft)", height_cm: 30.48, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::SodaBottle2L, name: "2L Soda Bottle", height_cm: 31.0, category: RefCategory::Small },
    RefObjectSpec { kind: RefObjectKind::BaseballBat, name: "Baseball Bat", height_cm: 86.0, category: RefCategory::Small },
    // People & Everyday
    RefObjectSpec { kind: RefObjectKind::CarSedan, name: "Sedan Car", height_cm: 145.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::AvgFemale, name: "Average Female", height_cm: 164.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::AvgMale, name: "Average Male", height_cm: 177.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::Doorway, name: "Standard Doorway", height_cm: 203.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::SchoolBus, name: "School Bus", height_cm: 320.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::Elephant, name: "African Elephant", height_cm: 330.0, category: RefCategory::PeopleAndEveryday },
    RefObjectSpec { kind: RefObjectKind::Giraffe, name: "Giraffe", height_cm: 520.0, category: RefCategory::PeopleAndEveryday },
    // Famous Buildings & Landmarks
    RefObjectSpec { kind: RefObjectKind::TwoStoryHouse, name: "2-Story House", height_cm: 800.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::StatueOfLiberty, name: "Statue of Liberty", height_cm: 9_300.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::BigBen, name: "Big Ben", height_cm: 9_600.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::GreatPyramid, name: "Great Pyramid", height_cm: 13_880.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::EiffelTower, name: "Eiffel Tower", height_cm: 33_000.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::EmpireState, name: "Empire State Bldg", height_cm: 44_320.0, category: RefCategory::Buildings },
    RefObjectSpec { kind: RefObjectKind::BurjKhalifa, name: "Burj Khalifa", height_cm: 82_800.0, category: RefCategory::Buildings },
];

pub enum RemoteImageState {
    None,
    Loading,
    Ready {
        bytes: Vec<u8>,
        ext: String,
        texture: TextureHandle,
        aspect: f32,
    },
    Error(String),
}

pub struct VisualizeState {
    pub label: String,
    pub subject: Option<String>,
    pub target_cm: f64,
    pub target_shape: TargetShape,
    /// When set, renders the target measurement using the matching custom preset's PNG/SVG.
    pub custom_target_preset_id: Option<String>,
    /// When opened from a `[url=...]Visualiser: <size>[/url]` link, holds the remote image URL.
    pub remote_image_url: Option<String>,
    pub use_remote_image: bool,
    pub remote_image_rx: Option<Receiver<Result<DownloadedRemotePreset, String>>>,
    pub remote_image_state: RemoteImageState,
    pub save_preset_name: String,
    pub save_preset_status: Option<(String, bool)>,
    pub selected_refs: HashSet<RefObjectKind>,
    pub selected_custom_refs: HashSet<String>,
    pub pending_share_capture: bool,
    pub last_stage_rect: Option<Rect>,
    /// `(message, is_error, expiry_time_secs)`
    pub share_status: Option<(String, bool, f64)>,
}

impl Default for VisualizeState {
    fn default() -> Self {
        let mut s = Self {
            label: "5'10\"".to_string(),
            subject: None,
            target_cm: 177.8,
            target_shape: TargetShape::Male,
            custom_target_preset_id: None,
            remote_image_url: None,
            use_remote_image: false,
            remote_image_rx: None,
            remote_image_state: RemoteImageState::None,
            save_preset_name: String::new(),
            save_preset_status: None,
            selected_refs: HashSet::new(),
            selected_custom_refs: HashSet::new(),
            pending_share_capture: false,
            last_stage_rect: None,
            share_status: None,
        };
        s.apply_smart_defaults();
        s
    }
}

impl VisualizeState {
    pub fn open_for(
        &mut self,
        label: String,
        cm: f64,
        subject: Option<String>,
        preferred_shape: Option<TargetShape>,
        image_url: Option<String>,
    ) {
        self.label = label;
        self.subject = subject.filter(|s| !s.trim().is_empty());
        self.target_cm = cm.max(0.5);
        self.custom_target_preset_id = None;
        self.remote_image_url = image_url.filter(|u| !u.trim().is_empty());
        self.use_remote_image = self.remote_image_url.is_some();
        self.remote_image_rx = None;
        self.remote_image_state = RemoteImageState::None;
        self.save_preset_name = self
            .subject
            .clone()
            .unwrap_or_else(|| format!("Visualiser ({})", self.label));
        self.save_preset_status = None;
        self.pending_share_capture = false;
        self.share_status = None;
        self.apply_smart_defaults();
        if let Some(sh) = preferred_shape {
            self.target_shape = sh;
        }
    }

    pub fn apply_smart_defaults(&mut self) {
        self.selected_refs.clear();
        self.selected_custom_refs.clear();
        self.custom_target_preset_id = None;
        let cm = self.target_cm;
        if cm < 42.0 {
            self.target_shape = TargetShape::Cylinder;
            self.selected_refs.insert(RefObjectKind::SodaCan);
            self.selected_refs.insert(RefObjectKind::SodaBottle500);
            self.selected_refs.insert(RefObjectKind::SodaBottle2L);
        } else if cm < 115.0 {
            self.target_shape = TargetShape::Male;
            self.selected_refs.insert(RefObjectKind::SodaBottle2L);
            self.selected_refs.insert(RefObjectKind::BaseballBat);
            self.selected_refs.insert(RefObjectKind::AvgFemale);
        } else if cm < 450.0 {
            self.target_shape = TargetShape::Male;
            self.selected_refs.insert(RefObjectKind::AvgFemale);
            self.selected_refs.insert(RefObjectKind::AvgMale);
            self.selected_refs.insert(RefObjectKind::Doorway);
        } else if cm < 2_500.0 {
            self.target_shape = TargetShape::Male;
            self.selected_refs.insert(RefObjectKind::AvgMale);
            self.selected_refs.insert(RefObjectKind::Giraffe);
            self.selected_refs.insert(RefObjectKind::TwoStoryHouse);
        } else {
            self.target_shape = TargetShape::Male;
            self.selected_refs.insert(RefObjectKind::StatueOfLiberty);
            self.selected_refs.insert(RefObjectKind::EiffelTower);
            self.selected_refs.insert(RefObjectKind::EmpireState);
        }
    }
}

fn format_short_metric(cm: f64) -> String {
    if cm >= 10_000.0 {
        format!("{:.0} m", cm / 100.0)
    } else if cm >= 100.0 {
        format!("{:.2} m", cm / 100.0)
    } else if cm >= 10.0 {
        format!("{:.1} cm", cm)
    } else {
        format!("{:.1} cm", cm)
    }
}

fn format_short_imperial(cm: f64) -> String {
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

fn target_shape_svg(shape: TargetShape) -> SvgSilhouetteDef {
    match shape {
        TargetShape::Male => svg_silhouettes::SVG_HUMAN_MALE,
        TargetShape::Female => svg_silhouettes::SVG_HUMAN_FEMALE,
        TargetShape::Cylinder => svg_silhouettes::SVG_CYLINDER,
        TargetShape::BoxPillar => svg_silhouettes::SVG_BOX_PILLAR,
        TargetShape::Sphere => svg_silhouettes::SVG_SPHERE,
    }
}

fn ref_object_svg(kind: RefObjectKind) -> SvgSilhouetteDef {
    match kind {
        RefObjectKind::SodaCan => svg_silhouettes::SVG_SODA_CAN,
        RefObjectKind::Smartphone => svg_silhouettes::SVG_SMARTPHONE,
        RefObjectKind::SodaBottle500 => svg_silhouettes::SVG_SODA_BOTTLE,
        RefObjectKind::HouseCat => svg_silhouettes::SVG_HOUSE_CAT,
        RefObjectKind::Ruler1Ft => svg_silhouettes::SVG_RULER,
        RefObjectKind::SodaBottle2L => svg_silhouettes::SVG_SODA_BOTTLE_2L,
        RefObjectKind::BaseballBat => svg_silhouettes::SVG_BASEBALL_BAT,
        RefObjectKind::CarSedan => svg_silhouettes::SVG_CAR_SEDAN,
        RefObjectKind::AvgFemale => svg_silhouettes::SVG_HUMAN_FEMALE,
        RefObjectKind::AvgMale => svg_silhouettes::SVG_HUMAN_MALE,
        RefObjectKind::Doorway => svg_silhouettes::SVG_DOORWAY,
        RefObjectKind::SchoolBus => svg_silhouettes::SVG_SCHOOL_BUS,
        RefObjectKind::Elephant => svg_silhouettes::SVG_ELEPHANT,
        RefObjectKind::Giraffe => svg_silhouettes::SVG_GIRAFFE,
        RefObjectKind::TwoStoryHouse => svg_silhouettes::SVG_TWO_STORY_HOUSE,
        RefObjectKind::StatueOfLiberty => svg_silhouettes::SVG_STATUE_OF_LIBERTY,
        RefObjectKind::BigBen => svg_silhouettes::SVG_BIG_BEN,
        RefObjectKind::GreatPyramid => svg_silhouettes::SVG_GREAT_PYRAMID,
        RefObjectKind::EiffelTower => svg_silhouettes::SVG_EIFFEL_TOWER,
        RefObjectKind::EmpireState => svg_silhouettes::SVG_EMPIRE_STATE,
        RefObjectKind::BurjKhalifa => svg_silhouettes::SVG_BURJ_KHALIFA,
    }
}

fn paint_svg_silhouette(
    ctx: &egui::Context,
    painter: &egui::Painter,
    def: SvgSilhouetteDef,
    cx: f32,
    ground_y: f32,
    h_px: f32,
    max_w: f32,
) {
    let tex = get_or_rasterize_silhouette(ctx, def);
    paint_textured_silhouette(painter, &tex, def.aspect(), cx, ground_y, h_px, max_w);
}

fn paint_textured_silhouette(
    painter: &egui::Painter,
    tex: &egui::TextureHandle,
    aspect: f32,
    cx: f32,
    ground_y: f32,
    h_px: f32,
    max_w: f32,
) {
    let draw_h = h_px.max(2.0);
    let draw_w = (draw_h * aspect).clamp(2.0, max_w.max(2.0));
    let rect = Rect::from_min_max(
        Pos2::new(cx - draw_w * 0.5, ground_y - draw_h),
        Pos2::new(cx + draw_w * 0.5, ground_y),
    );
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    painter.image(tex.id(), rect, uv, Color32::WHITE);
}

/// Infer the most appropriate silhouette shape for a character's profile measurement
/// based on the Info field name (e.g. Height, Penis Length, Bust) and character gender.
pub fn infer_profile_shape(
    field_label: Option<&str>,
    gender: fchat_protocol::Gender,
    cm: f64,
) -> Option<TargetShape> {
    let human_shape = match gender {
        fchat_protocol::Gender::Female
        | fchat_protocol::Gender::Shemale
        | fchat_protocol::Gender::Herm => TargetShape::Female,
        _ => TargetShape::Male,
    };

    if let Some(lbl) = field_label {
        let low = lbl.to_ascii_lowercase();
        if low.contains("penis")
            || low.contains("cock")
            || low.contains("dick")
            || low.contains("shaft")
            || low.contains("member")
            || low.contains("phallus")
            || low.contains("tail")
            || low.contains("horn")
            || low.contains("tongue")
            || low.contains("girth")
            || low.contains("clit")
            || (low.contains("length") && !low.contains("height"))
        {
            return Some(TargetShape::Cylinder);
        }
        if low.contains("breast")
            || low.contains("bust")
            || low.contains("boob")
            || low.contains("ball")
            || low.contains("testicle")
            || low.contains("butt")
            || low.contains("hip")
        {
            return Some(TargetShape::Sphere);
        }
        if low.contains("height") || low.contains("stature") || low.contains("tall") {
            return Some(human_shape);
        }
    }

    if cm >= 42.0 {
        Some(human_shape)
    } else {
        Some(TargetShape::Cylinder)
    }
}

pub fn show_visualize_modal(
    ctx: &egui::Context,
    modals: &mut ModalStates,
    general: &mut GeneralSettings,
    palette: &ThemePalette,
    actions: &mut Vec<ModalAction>,
) {
    let now_secs = ctx.input(|i| i.time);
    let mut open = true;
    let mut open_preset_settings = false;
    let vis = &mut modals.visualize;

    // Kick off or poll remote image fetch when opened from a Visualiser URL tag
    if let Some(url) = vis.remote_image_url.clone() {
        if matches!(vis.remote_image_state, RemoteImageState::None) && vis.remote_image_rx.is_none()
        {
            vis.remote_image_state = RemoteImageState::Loading;
            vis.remote_image_rx = Some(spawn_remote_preset_fetch(url, ctx.clone()));
        }
        if let Some(rx) = &vis.remote_image_rx {
            match rx.try_recv() {
                Ok(Ok(dl)) => {
                    let aspect =
                        (dl.image.size[0].max(1) as f32) / (dl.image.size[1].max(1) as f32);
                    let tex = ctx.load_texture(
                        format!("vis_remote_{}", vis.remote_image_url.as_deref().unwrap_or("")),
                        dl.image,
                        TextureOptions::LINEAR,
                    );
                    vis.remote_image_state = RemoteImageState::Ready {
                        bytes: dl.bytes,
                        ext: dl.ext,
                        texture: tex,
                        aspect,
                    };
                    vis.remote_image_rx = None;
                }
                Ok(Err(e)) => {
                    vis.remote_image_state = RemoteImageState::Error(e);
                    vis.remote_image_rx = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(80));
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    vis.remote_image_state =
                        RemoteImageState::Error("Image download cancelled.".into());
                    vis.remote_image_rx = None;
                }
            }
        }
    }

    // Handle completed screenshot event for the Share button
    if vis.pending_share_capture {
        let shot = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(full_img) = shot {
            vis.pending_share_capture = false;
            let ppp = ctx.pixels_per_point();
            let cropped = vis
                .last_stage_rect
                .and_then(|r| crop_color_image(&full_img, r, ppp));
            match cropped {
                Some(img) => match copy_color_image_to_clipboard(&img) {
                    Ok(()) => {
                        vis.share_status =
                            Some(("Copied image to clipboard!".into(), false, now_secs + 3.5));
                    }
                    Err(e) => {
                        vis.share_status = Some((e, true, now_secs + 5.0));
                    }
                },
                None => {
                    vis.share_status =
                        Some(("Could not crop visualiser stage.".into(), true, now_secs + 4.0));
                }
            }
        }
    }

    if let Some((_, _, exp)) = vis.share_status {
        if now_secs >= exp {
            vis.share_status = None;
        }
    }

    // Clear stale custom target preset if it was deleted in Settings
    if let Some(ref cid) = vis.custom_target_preset_id {
        if !general.custom_visualiser_presets.iter().any(|p| &p.id == cid) {
            vis.custom_target_preset_id = None;
        }
    }

    let title = if let Some(subj) = &vis.subject {
        format!(
            "Visualise: {subj} — {}  ({} • {})",
            vis.label,
            format_short_metric(vis.target_cm),
            format_short_imperial(vis.target_cm)
        )
    } else {
        format!(
            "Visualise: {}  ({} • {})",
            vis.label,
            format_short_metric(vis.target_cm),
            format_short_imperial(vis.target_cm)
        )
    };

    show_centered_modal(
        ctx,
        "visualize_measurement",
        title,
        [940.0, 620.0],
        palette,
        &mut open,
        |ui| {
            let total_w = ui.available_width();
            let total_h = ui.available_height();
            let sidebar_w = 225.0_f32.min(total_w * 0.29).max(185.0);
            let gap = 12.0_f32;
            let stage_w = (total_w - sidebar_w - gap).max(320.0);

            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;

                // ─── LEFT CONTROLS SIDEBAR ─────────────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(sidebar_w, total_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::Frame::new()
                            .fill(palette.sidebar_bg)
                            .stroke(Stroke::new(1.0_f32, palette.border))
                            .corner_radius(8.0)
                            .inner_margin(egui::Margin::same(10))
                            .show(ui, |ui| {
                                ui.set_width(sidebar_w - 20.0);
                                ui.set_min_height((total_h - 20.0).max(200.0));

                                ScrollArea::vertical()
                                    .id_salt("vis_controls_scroll")
                                    .max_height((total_h - 20.0).max(200.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new("Your Measurement Shape")
                                                .family(bold_font_family())
                                                .color(palette.text_primary),
                                        );
                                        ui.add_space(4.0);
                                        let selected_shape_label = if vis.use_remote_image
                                            && vis.remote_image_url.is_some()
                                        {
                                            "Linked Image".to_string()
                                        } else {
                                            vis.custom_target_preset_id
                                                .as_ref()
                                                .and_then(|cid| {
                                                    general
                                                        .custom_visualiser_presets
                                                        .iter()
                                                        .find(|p| &p.id == cid)
                                                        .map(|p| format!("Custom: {}", p.name))
                                                })
                                                .unwrap_or_else(|| {
                                                    vis.target_shape.label().to_string()
                                                })
                                        };
                                        egui::ComboBox::from_id_salt("vis_target_shape_cb")
                                            .selected_text(selected_shape_label)
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                if vis.remote_image_url.is_some() {
                                                    if ui
                                                        .selectable_label(
                                                            vis.use_remote_image,
                                                            "Linked Image",
                                                        )
                                                        .clicked()
                                                    {
                                                        vis.use_remote_image = true;
                                                        vis.custom_target_preset_id = None;
                                                    }
                                                    ui.separator();
                                                }
                                                for &sh in TargetShape::ALL {
                                                    let is_sel = !vis.use_remote_image
                                                        && vis.custom_target_preset_id.is_none()
                                                        && vis.target_shape == sh;
                                                    if ui.selectable_label(is_sel, sh.label()).clicked() {
                                                        vis.target_shape = sh;
                                                        vis.custom_target_preset_id = None;
                                                        vis.use_remote_image = false;
                                                    }
                                                }
                                                if !general.custom_visualiser_presets.is_empty() {
                                                    ui.separator();
                                                    for preset in &general.custom_visualiser_presets {
                                                        let is_sel = !vis.use_remote_image
                                                            && vis
                                                                .custom_target_preset_id
                                                                .as_deref()
                                                                == Some(preset.id.as_str());
                                                        let lbl = format!("Custom: {}", preset.name);
                                                        if ui.selectable_label(is_sel, lbl).clicked() {
                                                            vis.custom_target_preset_id =
                                                                Some(preset.id.clone());
                                                            vis.use_remote_image = false;
                                                        }
                                                    }
                                                }
                                            });

                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Auto-Pick").clicked() {
                                                vis.apply_smart_defaults();
                                            }
                                            if ui.small_button("Clear Refs").clicked() {
                                                vis.selected_refs.clear();
                                                vis.selected_custom_refs.clear();
                                            }
                                        });
                                        ui.add_space(4.0);
                                        if ui
                                            .small_button("Manage Custom Presets...")
                                            .on_hover_text("Add or edit custom PNG/SVG presets in Settings")
                                            .clicked()
                                        {
                                            open_preset_settings = true;
                                        }

                                        // Custom Presets category (if user has added any)
                                        if !general.custom_visualiser_presets.is_empty() {
                                            ui.add_space(8.0);
                                            ui.separator();
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new("Custom Presets")
                                                    .small()
                                                    .family(bold_font_family())
                                                    .color(palette.accent_hover),
                                            );
                                            ui.add_space(2.0);
                                            for preset in &general.custom_visualiser_presets {
                                                let mut checked =
                                                    vis.selected_custom_refs.contains(&preset.id);
                                                let lbl = format!(
                                                    "{} ({})",
                                                    preset.name,
                                                    format_short_metric(preset.height_cm)
                                                );
                                                if ui
                                                    .checkbox(&mut checked, RichText::new(lbl).small())
                                                    .changed()
                                                {
                                                    if checked {
                                                        vis.selected_custom_refs
                                                            .insert(preset.id.clone());
                                                    } else {
                                                        vis.selected_custom_refs.remove(&preset.id);
                                                    }
                                                }
                                            }
                                        }

                                        let cats = [
                                            (RefCategory::Small, "Small Objects"),
                                            (RefCategory::PeopleAndEveryday, "People & Everyday"),
                                            (RefCategory::Buildings, "Famous Buildings"),
                                        ];
                                        for (cat, cat_title) in cats {
                                            ui.add_space(8.0);
                                            ui.separator();
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(cat_title)
                                                    .small()
                                                    .family(bold_font_family())
                                                    .color(palette.accent_hover),
                                            );
                                            ui.add_space(2.0);
                                            for spec in REF_OBJECTS.iter().filter(|r| r.category == cat) {
                                                let mut checked = vis.selected_refs.contains(&spec.kind);
                                                let lbl = format!(
                                                    "{} ({})",
                                                    spec.name,
                                                    format_short_metric(spec.height_cm)
                                                );
                                                if ui.checkbox(&mut checked, RichText::new(lbl).small()).changed() {
                                                    if checked {
                                                        vis.selected_refs.insert(spec.kind);
                                                    } else {
                                                        vis.selected_refs.remove(&spec.kind);
                                                    }
                                                }
                                            }
                                        }
                                    });
                            });
                    },
                );

                // ─── RIGHT WHITE COMPARISON STAGE ──────────────────────────
                ui.allocate_ui_with_layout(
                    Vec2::new(stage_w, total_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        // Compact action bar above the stage (kept outside the cropped screenshot)
                        let toolbar_h = 30.0_f32;
                        ui.allocate_ui_with_layout(
                            Vec2::new(stage_w, toolbar_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                // Left side: offer to save linked image as a reusable preset
                                if vis.remote_image_url.is_some() {
                                    match &vis.remote_image_state {
                                        RemoteImageState::Loading => {
                                            ui.spinner();
                                            ui.label(
                                                RichText::new("Loading linked image...")
                                                    .small()
                                                    .color(palette.text_muted),
                                            );
                                        }
                                        RemoteImageState::Error(err) => {
                                            ui.label(
                                                RichText::new(format!("Image error: {err}"))
                                                    .small()
                                                    .color(Color32::from_rgb(235, 95, 95)),
                                            );
                                        }
                                        RemoteImageState::Ready { bytes, ext, .. } => {
                                            if let Some((ref msg, is_err)) = vis.save_preset_status
                                            {
                                                let col = if is_err {
                                                    Color32::from_rgb(235, 95, 95)
                                                } else {
                                                    Color32::from_rgb(90, 210, 130)
                                                };
                                                ui.label(RichText::new(msg).small().color(col));
                                            } else {
                                                ui.add(
                                                    egui::TextEdit::singleline(
                                                        &mut vis.save_preset_name,
                                                    )
                                                    .desired_width(145.0)
                                                    .hint_text("Preset name..."),
                                                );
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new("+ Save as Preset")
                                                                .small()
                                                                .strong()
                                                                .color(Color32::WHITE),
                                                        )
                                                        .fill(Color32::from_rgb(46, 152, 92)),
                                                    )
                                                    .on_hover_text(
                                                        "Save this image and height as a custom Visualiser preset",
                                                    )
                                                    .clicked()
                                                {
                                                    let name = vis.save_preset_name.trim().to_string();
                                                    let final_name = if name.is_empty() {
                                                        format!("Preset ({})", vis.label)
                                                    } else {
                                                        name
                                                    };
                                                    match save_downloaded_preset_bytes(bytes, ext) {
                                                        Ok((id, dest)) => {
                                                            general
                                                                .custom_visualiser_presets
                                                                .push(CustomVisualiserPreset {
                                                                    id,
                                                                    name: final_name.clone(),
                                                                    height_cm: vis.target_cm,
                                                                    image_path: dest,
                                                                });
                                                            actions.push(
                                                                ModalAction::SaveGeneralSettings,
                                                            );
                                                            vis.save_preset_status = Some((
                                                                format!(
                                                                    "Saved \"{final_name}\" as preset!"
                                                                ),
                                                                false,
                                                            ));
                                                        }
                                                        Err(e) => {
                                                            vis.save_preset_status = Some((e, true));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        RemoteImageState::None => {}
                                    }
                                }

                                // Right side: Share button + copy toast
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let share_btn = egui::Button::new(
                                            RichText::new(if vis.pending_share_capture {
                                                "Capturing..."
                                            } else {
                                                "Share (Copy Image)"
                                            })
                                            .small()
                                            .strong()
                                            .color(Color32::WHITE),
                                        )
                                        .fill(palette.accent)
                                        .min_size(Vec2::new(124.0, 24.0));
                                        if ui
                                            .add_enabled(!vis.pending_share_capture, share_btn)
                                            .on_hover_text(
                                                "Capture the comparison chart and copy it to your clipboard",
                                            )
                                            .clicked()
                                        {
                                            vis.pending_share_capture = true;
                                            ui.ctx().send_viewport_cmd(
                                                egui::ViewportCommand::Screenshot(
                                                    egui::UserData::default(),
                                                ),
                                            );
                                        }

                                        if let Some((ref msg, is_err, _)) = vis.share_status {
                                            let col = if is_err {
                                                Color32::from_rgb(235, 95, 95)
                                            } else {
                                                Color32::from_rgb(90, 210, 130)
                                            };
                                            ui.label(RichText::new(msg).small().color(col));
                                        }
                                    },
                                );
                            },
                        );

                        let stage_h = (total_h - toolbar_h - 4.0).max(220.0);
                        let stage_size = Vec2::new(stage_w, stage_h);
                        let (stage_rect, _) = ui.allocate_exact_size(stage_size, Sense::hover());
                        vis.last_stage_rect = Some(stage_rect);
                        let painter = ui.painter_at(stage_rect);

                        // Crisp white background with subtle dark border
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

                        // Collect selected built-in & custom reference objects
                        let active_refs: Vec<&RefObjectSpec> = REF_OBJECTS
                            .iter()
                            .filter(|r| vis.selected_refs.contains(&r.kind))
                            .collect();
                        let active_custom_refs: Vec<&CustomVisualiserPreset> = general
                            .custom_visualiser_presets
                            .iter()
                            .filter(|p| vis.selected_custom_refs.contains(&p.id))
                            .collect();

                        let mut max_cm = vis.target_cm;
                        for r in &active_refs {
                            if r.height_cm > max_cm {
                                max_cm = r.height_cm;
                            }
                        }
                        for p in &active_custom_refs {
                            if p.height_cm > max_cm {
                                max_cm = p.height_cm;
                            }
                        }
                        let scale_max_cm = (max_cm * 1.14).max(1.0);

                        let ruler_w = 104.0_f32;
                        let pad_top = 24.0_f32;
                        let pad_right = 18.0_f32;
                        let pad_bottom = 54.0_f32;

                        let plot_left = stage_rect.min.x + ruler_w;
                        let plot_right = stage_rect.max.x - pad_right;
                        let plot_top = stage_rect.min.y + pad_top;
                        let ground_y = stage_rect.max.y - pad_bottom;
                        let plot_h = (ground_y - plot_top).max(60.0);
                        let plot_w = (plot_right - plot_left).max(80.0);
                        let px_per_cm = (plot_h as f64) / scale_max_cm;

                        // Draw horizontal scale markings (Metric + Imperial)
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
                        let target_h_px = ((vis.target_cm * px_per_cm) as f32).max(2.0);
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

                        // Lay out slots evenly: [Target] + [Custom Refs] + [Built-in Refs]
                        let total_items = 1 + active_custom_refs.len() + active_refs.len();
                        let slot_w = plot_w / (total_items as f32);
                        let max_item_w = (slot_w * 0.78).max(16.0);

                        // 1. Paint Target Measurement Silhouette (slot 0)
                        {
                            let cx = plot_left + slot_w * 0.5;
                            let remote_tex = if vis.use_remote_image {
                                match &vis.remote_image_state {
                                    RemoteImageState::Ready {
                                        texture, aspect, ..
                                    } => Some((texture.clone(), *aspect)),
                                    _ => None,
                                }
                            } else {
                                None
                            };
                            let custom_tex = if remote_tex.is_some() {
                                remote_tex
                            } else {
                                vis.custom_target_preset_id
                                    .as_ref()
                                    .and_then(|cid| {
                                        general
                                            .custom_visualiser_presets
                                            .iter()
                                            .find(|p| &p.id == cid)
                                    })
                                    .and_then(|p| {
                                        get_or_load_custom_preset_texture(ui.ctx(), &p.image_path)
                                    })
                            };
                            if let Some((tex, aspect)) = custom_tex {
                                paint_textured_silhouette(
                                    &painter,
                                    &tex,
                                    aspect,
                                    cx,
                                    ground_y,
                                    target_h_px,
                                    max_item_w,
                                );
                            } else {
                                paint_svg_silhouette(
                                    ui.ctx(),
                                    &painter,
                                    target_shape_svg(vis.target_shape),
                                    cx,
                                    ground_y,
                                    target_h_px,
                                    max_item_w,
                                );
                            }

                            // Small accent measurement cap above target silhouette
                            let cap_lbl = vis.label.clone();
                            let cap_g = painter.layout_no_wrap(
                                cap_lbl,
                                egui::FontId::new(11.5, bold_font_family()),
                                target_accent,
                            );
                            painter.galley(
                                Pos2::new(
                                    cx - cap_g.size().x * 0.5,
                                    (target_top_y - cap_g.size().y - 3.0).max(stage_rect.min.y + 4.0),
                                ),
                                cap_g,
                                target_accent,
                            );

                            // Bottom caption
                            let caption_title = vis
                                .subject
                                .clone()
                                .unwrap_or_else(|| vis.label.clone());
                            let name_g = painter.layout_no_wrap(
                                caption_title,
                                egui::FontId::new(11.5, bold_font_family()),
                                target_accent,
                            );
                            painter.galley(
                                Pos2::new(cx - name_g.size().x * 0.5, ground_y + 7.0),
                                name_g,
                                target_accent,
                            );
                            let dim_text = if vis.subject.is_some() {
                                format!(
                                    "{} • {} ({})",
                                    vis.label,
                                    format_short_metric(vis.target_cm),
                                    format_short_imperial(vis.target_cm)
                                )
                            } else {
                                format!(
                                    "{} ({})",
                                    format_short_metric(vis.target_cm),
                                    format_short_imperial(vis.target_cm)
                                )
                            };
                            let dim_g = painter.layout_no_wrap(
                                dim_text,
                                egui::FontId::proportional(10.0),
                                sub_ink,
                            );
                            painter.galley(
                                Pos2::new(cx - dim_g.size().x * 0.5, ground_y + 23.0),
                                dim_g,
                                sub_ink,
                            );
                        }

                        // 2. Paint Custom Preset Reference Silhouettes
                        for (i, preset) in active_custom_refs.iter().enumerate() {
                            let cx = plot_left + slot_w * (i as f32 + 1.5);
                            let h_px = ((preset.height_cm * px_per_cm) as f32).max(2.0);
                            if let Some((tex, aspect)) =
                                get_or_load_custom_preset_texture(ui.ctx(), &preset.image_path)
                            {
                                paint_textured_silhouette(
                                    &painter,
                                    &tex,
                                    aspect,
                                    cx,
                                    ground_y,
                                    h_px,
                                    max_item_w,
                                );
                            } else {
                                paint_svg_silhouette(
                                    ui.ctx(),
                                    &painter,
                                    svg_silhouettes::SVG_BOX_PILLAR,
                                    cx,
                                    ground_y,
                                    h_px,
                                    max_item_w,
                                );
                            }

                            let name_g = painter.layout_no_wrap(
                                preset.name.clone(),
                                egui::FontId::new(11.0, bold_font_family()),
                                ink_col,
                            );
                            painter.galley(
                                Pos2::new(cx - name_g.size().x * 0.5, ground_y + 7.0),
                                name_g,
                                ink_col,
                            );
                            let dim_g = painter.layout_no_wrap(
                                format!(
                                    "{} ({})",
                                    format_short_metric(preset.height_cm),
                                    format_short_imperial(preset.height_cm)
                                ),
                                egui::FontId::proportional(10.0),
                                sub_ink,
                            );
                            painter.galley(
                                Pos2::new(cx - dim_g.size().x * 0.5, ground_y + 23.0),
                                dim_g,
                                sub_ink,
                            );
                        }

                        // 3. Paint Built-in Reference Object SVG Silhouettes
                        let builtin_offset = active_custom_refs.len();
                        for (i, spec) in active_refs.iter().enumerate() {
                            let cx = plot_left + slot_w * ((builtin_offset + i) as f32 + 1.5);
                            let h_px = ((spec.height_cm * px_per_cm) as f32).max(2.0);
                            paint_svg_silhouette(
                                ui.ctx(),
                                &painter,
                                ref_object_svg(spec.kind),
                                cx,
                                ground_y,
                                h_px,
                                max_item_w,
                            );

                            let name_g = painter.layout_no_wrap(
                                spec.name.to_string(),
                                egui::FontId::new(11.0, bold_font_family()),
                                ink_col,
                            );
                            painter.galley(
                                Pos2::new(cx - name_g.size().x * 0.5, ground_y + 7.0),
                                name_g,
                                ink_col,
                            );
                            let dim_g = painter.layout_no_wrap(
                                format!(
                                    "{} ({})",
                                    format_short_metric(spec.height_cm),
                                    format_short_imperial(spec.height_cm)
                                ),
                                egui::FontId::proportional(10.0),
                                sub_ink,
                            );
                            painter.galley(
                                Pos2::new(cx - dim_g.size().x * 0.5, ground_y + 23.0),
                                dim_g,
                                sub_ink,
                            );
                        }
                    },
                );
            });
        },
    );

    if open_preset_settings {
        modals.settings_tab = 5;
        modals.active = ActiveModal::Settings;
    } else if !open {
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    }
}
