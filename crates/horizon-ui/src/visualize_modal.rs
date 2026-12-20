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
use crate::visualiser::stage::{
    format_short_imperial, format_short_metric, paint_comparison_stage, StageItem,
};
use egui::{Color32, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions, Vec2};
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

    // Match the Profile modal's 92% viewport dimensions so silhouettes & pictures have generous room
    let screen = ctx.screen_rect();
    let modal_w = (screen.width() * 0.92).min(screen.width() - 32.0).max(320.0);
    let modal_h = (screen.height() * 0.92).min(screen.height() - 32.0).max(260.0);

    show_centered_modal(
        ctx,
        "visualize_measurement",
        title,
        [modal_w, modal_h],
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

                        // Build ordered StageItem list: [Target] + [Custom Refs] + [Built-in Refs]
                        let mut stage_items: Vec<StageItem> = Vec::new();

                        // 1. Target Measurement item
                        {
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
                            let (texture, aspect) = if let Some(rt) = remote_tex {
                                rt
                            } else if let Some(ct) = vis
                                .custom_target_preset_id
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
                            {
                                ct
                            } else {
                                let def = target_shape_svg(vis.target_shape);
                                (get_or_rasterize_silhouette(ui.ctx(), def), def.aspect())
                            };

                            let title = vis
                                .subject
                                .clone()
                                .unwrap_or_else(|| vis.label.clone());
                            let subtitle = if vis.subject.is_some() {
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
                            stage_items.push(StageItem {
                                title,
                                subtitle,
                                top_cap: Some(vis.label.clone()),
                                height_cm: vis.target_cm,
                                texture,
                                aspect,
                                is_target: true,
                            });
                        }

                        // 2. Selected Custom Preset items
                        for preset in general
                            .custom_visualiser_presets
                            .iter()
                            .filter(|p| vis.selected_custom_refs.contains(&p.id))
                        {
                            let (texture, aspect) = get_or_load_custom_preset_texture(
                                ui.ctx(),
                                &preset.image_path,
                            )
                            .unwrap_or_else(|| {
                                let def = svg_silhouettes::SVG_BOX_PILLAR;
                                (get_or_rasterize_silhouette(ui.ctx(), def), def.aspect())
                            });
                            stage_items.push(StageItem {
                                title: preset.name.clone(),
                                subtitle: format!(
                                    "{} ({})",
                                    format_short_metric(preset.height_cm),
                                    format_short_imperial(preset.height_cm)
                                ),
                                top_cap: None,
                                height_cm: preset.height_cm,
                                texture,
                                aspect,
                                is_target: false,
                            });
                        }

                        // 3. Selected Built-in Reference Objects
                        for spec in REF_OBJECTS
                            .iter()
                            .filter(|r| vis.selected_refs.contains(&r.kind))
                        {
                            let def = ref_object_svg(spec.kind);
                            let texture = get_or_rasterize_silhouette(ui.ctx(), def);
                            stage_items.push(StageItem {
                                title: spec.name.to_string(),
                                subtitle: format!(
                                    "{} ({})",
                                    format_short_metric(spec.height_cm),
                                    format_short_imperial(spec.height_cm)
                                ),
                                top_cap: None,
                                height_cm: spec.height_cm,
                                texture,
                                aspect: def.aspect(),
                                is_target: false,
                            });
                        }

                        paint_comparison_stage(&painter, stage_rect, vis.target_cm, &stage_items);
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
