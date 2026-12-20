//! Measurement Visualiser modal (`ActiveModal::VisualizeMeasurement`):
//! Renders crisp black vector silhouettes on a white background with dual Metric & Imperial
//! scale markings so the user can visually compare any right-clicked measurement against
//! common everyday objects, people, animals, and famous landmarks.

use crate::fonts::bold_font_family;
use crate::modals::{show_centered_modal, ActiveModal, ModalStates};
use crate::theme::ThemePalette;
use egui::{Color32, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Vec2};
use std::collections::HashSet;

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

pub struct VisualizeState {
    pub label: String,
    pub subject: Option<String>,
    pub target_cm: f64,
    pub target_shape: TargetShape,
    pub selected_refs: HashSet<RefObjectKind>,
}

impl Default for VisualizeState {
    fn default() -> Self {
        let mut s = Self {
            label: "5'10\"".to_string(),
            subject: None,
            target_cm: 177.8,
            target_shape: TargetShape::Male,
            selected_refs: HashSet::new(),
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
    ) {
        self.label = label;
        self.subject = subject.filter(|s| !s.trim().is_empty());
        self.target_cm = cm.max(0.5);
        self.apply_smart_defaults();
        if let Some(sh) = preferred_shape {
            self.target_shape = sh;
        }
    }

    pub fn apply_smart_defaults(&mut self) {
        self.selected_refs.clear();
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

/// Compute natural silhouette width/height ratio so each object keeps a recognizable real-world shape.
fn target_shape_aspect(shape: TargetShape) -> f32 {
    match shape {
        TargetShape::Male => 0.34,
        TargetShape::Female => 0.30,
        TargetShape::Cylinder => 0.24,
        TargetShape::BoxPillar => 0.28,
        TargetShape::Sphere => 1.0,
    }
}

fn ref_object_aspect(kind: RefObjectKind) -> f32 {
    match kind {
        RefObjectKind::SodaCan => 0.54,
        RefObjectKind::Smartphone => 0.49,
        RefObjectKind::SodaBottle500 => 0.33,
        RefObjectKind::HouseCat => 1.05,
        RefObjectKind::Ruler1Ft => 0.14,
        RefObjectKind::SodaBottle2L => 0.36,
        RefObjectKind::BaseballBat => 0.11,
        RefObjectKind::CarSedan => 2.75,
        RefObjectKind::AvgFemale => 0.30,
        RefObjectKind::AvgMale => 0.34,
        RefObjectKind::Doorway => 0.46,
        RefObjectKind::SchoolBus => 2.8,
        RefObjectKind::Elephant => 1.45,
        RefObjectKind::Giraffe => 0.56,
        RefObjectKind::TwoStoryHouse => 1.35,
        RefObjectKind::StatueOfLiberty => 0.36,
        RefObjectKind::BigBen => 0.18,
        RefObjectKind::GreatPyramid => 1.58,
        RefObjectKind::EiffelTower => 0.38,
        RefObjectKind::EmpireState => 0.22,
        RefObjectKind::BurjKhalifa => 0.19,
    }
}

/// Helper to transform normalized `(u in -0.5..=0.5, v in 0.0..=1.0)` coordinates (v=0 top, v=1 ground)
/// into screen coordinates anchored at `(cx, ground_y)` with dimensions `(w, h)`.
fn norm_poly(cx: f32, ground_y: f32, w: f32, h: f32, pts: &[(f32, f32)]) -> Vec<Pos2> {
    let top_y = ground_y - h;
    pts.iter()
        .map(|&(u, v)| Pos2::new(cx + u * w, top_y + v * h))
        .collect()
}

fn paint_poly(painter: &egui::Painter, cx: f32, ground_y: f32, w: f32, h: f32, pts: &[(f32, f32)], col: Color32) {
    let poly = norm_poly(cx, ground_y, w, h, pts);
    painter.add(egui::Shape::convex_polygon(poly, col, Stroke::NONE));
}

fn paint_human_male(painter: &egui::Painter, cx: f32, ground_y: f32, w: f32, h: f32, col: Color32) {
    let top_y = ground_y - h;
    // Head
    painter.circle_filled(Pos2::new(cx, top_y + h * 0.068), (h * 0.064).max(1.5), col);
    // Neck
    paint_poly(painter, cx, ground_y, w, h, &[(-0.10, 0.12), (0.10, 0.12), (0.12, 0.175), (-0.12, 0.175)], col);
    // Torso (broad shoulders tapering to hips)
    paint_poly(
        painter, cx, ground_y, w, h,
        &[(-0.36, 0.17), (0.36, 0.17), (0.28, 0.48), (-0.28, 0.48)],
        col,
    );
    // Pelvis
    paint_poly(
        painter, cx, ground_y, w, h,
        &[(-0.28, 0.47), (0.28, 0.47), (0.25, 0.55), (-0.25, 0.55)],
        col,
    );
    // Left & right arms
    paint_poly(painter, cx, ground_y, w, h, &[(-0.46, 0.18), (-0.32, 0.18), (-0.36, 0.52), (-0.48, 0.52)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.32, 0.18), (0.46, 0.18), (0.48, 0.52), (0.36, 0.52)], col);
    // Left & right legs
    paint_poly(painter, cx, ground_y, w, h, &[(-0.25, 0.54), (-0.04, 0.54), (-0.08, 0.96), (-0.23, 0.96)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.04, 0.54), (0.25, 0.54), (0.23, 0.96), (0.08, 0.96)], col);
    // Feet
    paint_poly(painter, cx, ground_y, w, h, &[(-0.27, 0.955), (-0.07, 0.955), (-0.07, 1.0), (-0.28, 1.0)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.07, 0.955), (0.27, 0.955), (0.28, 1.0), (0.07, 1.0)], col);
}

fn paint_human_female(painter: &egui::Painter, cx: f32, ground_y: f32, w: f32, h: f32, col: Color32) {
    let top_y = ground_y - h;
    // Head + hair contour
    painter.circle_filled(Pos2::new(cx, top_y + h * 0.068), (h * 0.062).max(1.5), col);
    paint_poly(painter, cx, ground_y, w, h, &[(-0.22, 0.06), (0.22, 0.06), (0.25, 0.17), (-0.25, 0.17)], col);
    // Neck
    paint_poly(painter, cx, ground_y, w, h, &[(-0.08, 0.12), (0.08, 0.12), (0.10, 0.175), (-0.10, 0.175)], col);
    // Upper torso (shoulders to waist)
    paint_poly(
        painter, cx, ground_y, w, h,
        &[(-0.32, 0.175), (0.32, 0.175), (0.20, 0.42), (-0.20, 0.42)],
        col,
    );
    // Waist to hips
    paint_poly(
        painter, cx, ground_y, w, h,
        &[(-0.20, 0.41), (0.20, 0.41), (0.31, 0.55), (-0.31, 0.55)],
        col,
    );
    // Arms
    paint_poly(painter, cx, ground_y, w, h, &[(-0.42, 0.185), (-0.30, 0.185), (-0.37, 0.51), (-0.46, 0.51)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.30, 0.185), (0.42, 0.185), (0.46, 0.51), (0.37, 0.51)], col);
    // Legs
    paint_poly(painter, cx, ground_y, w, h, &[(-0.26, 0.54), (-0.03, 0.54), (-0.07, 0.96), (-0.20, 0.96)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.03, 0.54), (0.26, 0.54), (0.20, 0.96), (0.07, 0.96)], col);
    // Feet
    paint_poly(painter, cx, ground_y, w, h, &[(-0.23, 0.955), (-0.06, 0.955), (-0.06, 1.0), (-0.24, 1.0)], col);
    paint_poly(painter, cx, ground_y, w, h, &[(0.06, 0.955), (0.23, 0.955), (0.24, 1.0), (0.06, 1.0)], col);
}

fn paint_target_shape(
    painter: &egui::Painter,
    shape: TargetShape,
    cx: f32,
    ground_y: f32,
    w: f32,
    h: f32,
    col: Color32,
) {
    let top_y = ground_y - h;
    match shape {
        TargetShape::Male => paint_human_male(painter, cx, ground_y, w, h, col),
        TargetShape::Female => paint_human_female(painter, cx, ground_y, w, h, col),
        TargetShape::Cylinder => {
            let r = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y), Pos2::new(cx + w * 0.5, ground_y));
            painter.rect_filled(r, (w * 0.45).min(h * 0.25), col);
        }
        TargetShape::BoxPillar => {
            let r = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y), Pos2::new(cx + w * 0.5, ground_y));
            painter.rect_filled(r, 2.0, col);
        }
        TargetShape::Sphere => {
            let rad = (h * 0.5).max(1.5);
            painter.circle_filled(Pos2::new(cx, ground_y - rad), rad, col);
        }
    }
}

fn paint_ref_object(
    painter: &egui::Painter,
    kind: RefObjectKind,
    cx: f32,
    ground_y: f32,
    w: f32,
    h: f32,
    col: Color32,
) {
    let top_y = ground_y - h;
    match kind {
        RefObjectKind::SodaCan => {
            // Top rim + tapered neck + cylindrical body + tapered base
            paint_poly(painter, cx, ground_y, w, h, &[(-0.38, 0.0), (0.38, 0.0), (0.40, 0.05), (-0.40, 0.05)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.38, 0.05), (0.38, 0.05), (0.50, 0.14), (-0.50, 0.14)], col);
            let body = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y + h * 0.13), Pos2::new(cx + w * 0.5, top_y + h * 0.93));
            painter.rect_filled(body, 1.5, col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.50, 0.92), (0.50, 0.92), (0.41, 1.0), (-0.41, 1.0)], col);
        }
        RefObjectKind::Smartphone => {
            let r = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y), Pos2::new(cx + w * 0.5, ground_y));
            painter.rect_filled(r, (w * 0.16).max(2.0), col);
        }
        RefObjectKind::SodaBottle500 | RefObjectKind::SodaBottle2L => {
            // Cap
            paint_poly(painter, cx, ground_y, w, h, &[(-0.18, 0.0), (0.18, 0.0), (0.18, 0.07), (-0.18, 0.07)], col);
            // Neck
            paint_poly(painter, cx, ground_y, w, h, &[(-0.15, 0.07), (0.15, 0.07), (0.20, 0.19), (-0.20, 0.19)], col);
            // Shoulder
            paint_poly(painter, cx, ground_y, w, h, &[(-0.20, 0.18), (0.20, 0.18), (0.48, 0.34), (-0.48, 0.34)], col);
            // Upper body -> subtle contoured waist -> lower body
            paint_poly(painter, cx, ground_y, w, h, &[(-0.48, 0.33), (0.48, 0.33), (0.42, 0.58), (-0.42, 0.58)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.42, 0.57), (0.42, 0.57), (0.50, 0.78), (-0.50, 0.78)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.50, 0.77), (0.50, 0.77), (0.46, 1.0), (-0.46, 1.0)], col);
        }
        RefObjectKind::HouseCat => {
            // Sitting/standing cat silhouette
            // Body
            paint_poly(painter, cx, ground_y, w, h, &[(-0.22, 0.42), (0.30, 0.42), (0.34, 0.78), (-0.26, 0.78)], col);
            // Head + pointed ears
            painter.circle_filled(Pos2::new(cx - w * 0.24, top_y + h * 0.28), (h * 0.16).max(1.5), col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.36, 0.22), (-0.33, 0.02), (-0.23, 0.18)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.22, 0.18), (-0.14, 0.02), (-0.11, 0.22)], col);
            // Legs
            paint_poly(painter, cx, ground_y, w, h, &[(-0.25, 0.74), (-0.14, 0.74), (-0.15, 1.0), (-0.25, 1.0)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(0.16, 0.74), (0.29, 0.74), (0.28, 1.0), (0.17, 1.0)], col);
            // Upright curved tail
            paint_poly(painter, cx, ground_y, w, h, &[(0.28, 0.46), (0.44, 0.14), (0.50, 0.18), (0.34, 0.56)], col);
        }
        RefObjectKind::Ruler1Ft => {
            let r = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y), Pos2::new(cx + w * 0.5, ground_y));
            painter.rect_filled(r, 1.0, col);
            // Subtle white inch notches on right edge
            let bg = Color32::from_rgb(252, 252, 253);
            for i in 1..12 {
                let y = top_y + h * (i as f32 / 12.0);
                let notch = if i % 3 == 0 { w * 0.42 } else { w * 0.25 };
                painter.line_segment(
                    [Pos2::new(cx + w * 0.5 - notch, y), Pos2::new(cx + w * 0.5, y)],
                    Stroke::new(1.0_f32, bg),
                );
            }
        }
        RefObjectKind::BaseballBat => {
            // Barrel -> taper -> handle -> knob
            paint_poly(painter, cx, ground_y, w, h, &[(-0.48, 0.02), (0.48, 0.02), (0.45, 0.42), (-0.45, 0.42)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.45, 0.41), (0.45, 0.41), (0.22, 0.94), (-0.22, 0.94)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.36, 0.94), (0.36, 0.94), (0.36, 1.0), (-0.36, 1.0)], col);
        }
        RefObjectKind::CarSedan => {
            // Roof cabin
            paint_poly(painter, cx, ground_y, w, h, &[(-0.24, 0.0), (0.18, 0.0), (0.32, 0.40), (-0.36, 0.40)], col);
            // Lower chassis
            paint_poly(painter, cx, ground_y, w, h, &[(-0.48, 0.38), (0.48, 0.38), (0.50, 0.78), (-0.50, 0.78)], col);
            // Wheels
            let wr = (h * 0.21).max(1.5);
            painter.circle_filled(Pos2::new(cx - w * 0.30, ground_y - wr), wr, col);
            painter.circle_filled(Pos2::new(cx + w * 0.30, ground_y - wr), wr, col);
        }
        RefObjectKind::AvgFemale => paint_human_female(painter, cx, ground_y, w, h, col),
        RefObjectKind::AvgMale => paint_human_male(painter, cx, ground_y, w, h, col),
        RefObjectKind::Doorway => {
            let outer = Rect::from_min_max(Pos2::new(cx - w * 0.5, top_y), Pos2::new(cx + w * 0.5, ground_y));
            painter.rect_filled(outer, 2.0, col);
            // White doorknob dot
            painter.circle_filled(
                Pos2::new(cx + w * 0.34, top_y + h * 0.52),
                (w * 0.055).max(1.2),
                Color32::from_rgb(252, 252, 253),
            );
        }
        RefObjectKind::SchoolBus => {
            let body = Rect::from_min_max(Pos2::new(cx - w * 0.48, top_y), Pos2::new(cx + w * 0.38, top_y + h * 0.80));
            painter.rect_filled(body, 3.0, col);
            // Hood
            paint_poly(painter, cx, ground_y, w, h, &[(0.35, 0.38), (0.50, 0.44), (0.50, 0.80), (0.35, 0.80)], col);
            let wr = (h * 0.17).max(1.5);
            painter.circle_filled(Pos2::new(cx - w * 0.28, ground_y - wr), wr, col);
            painter.circle_filled(Pos2::new(cx + w * 0.32, ground_y - wr), wr, col);
        }
        RefObjectKind::Elephant => {
            // Domed back & torso
            paint_poly(painter, cx, ground_y, w, h, &[(-0.34, 0.16), (0.18, 0.04), (0.42, 0.26), (0.38, 0.64), (-0.36, 0.64)], col);
            // Head + big ear
            painter.circle_filled(Pos2::new(cx - w * 0.30, top_y + h * 0.28), (h * 0.20).max(1.5), col);
            // Trunk curving down
            paint_poly(painter, cx, ground_y, w, h, &[(-0.46, 0.28), (-0.36, 0.28), (-0.42, 0.86), (-0.50, 0.82)], col);
            // 4 sturdy legs
            for &lx in &[-0.30_f32, -0.14, 0.14, 0.30] {
                paint_poly(painter, cx, ground_y, w, h, &[(lx - 0.06, 0.60), (lx + 0.06, 0.60), (lx + 0.05, 1.0), (lx - 0.05, 1.0)], col);
            }
        }
        RefObjectKind::Giraffe => {
            // Head + ossicones
            paint_poly(painter, cx, ground_y, w, h, &[(-0.32, 0.02), (-0.08, 0.02), (-0.06, 0.10), (-0.36, 0.08)], col);
            // Long angled neck
            paint_poly(painter, cx, ground_y, w, h, &[(-0.22, 0.06), (-0.08, 0.06), (0.04, 0.48), (-0.14, 0.50)], col);
            // Sloped body
            paint_poly(painter, cx, ground_y, w, h, &[(-0.14, 0.46), (0.34, 0.54), (0.32, 0.68), (-0.12, 0.64)], col);
            // Long thin legs
            for &lx in &[-0.10_f32, 0.0, 0.20, 0.30] {
                paint_poly(painter, cx, ground_y, w, h, &[(lx - 0.035, 0.62), (lx + 0.035, 0.62), (lx + 0.025, 1.0), (lx - 0.025, 1.0)], col);
            }
        }
        RefObjectKind::TwoStoryHouse => {
            // Pitched roof
            paint_poly(painter, cx, ground_y, w, h, &[(0.0, 0.0), (0.50, 0.36), (-0.50, 0.36)], col);
            // Chimney
            paint_poly(painter, cx, ground_y, w, h, &[(0.22, 0.06), (0.34, 0.06), (0.34, 0.28), (0.22, 0.28)], col);
            // Walls
            let walls = Rect::from_min_max(Pos2::new(cx - w * 0.44, top_y + h * 0.35), Pos2::new(cx + w * 0.44, ground_y));
            painter.rect_filled(walls, 1.0, col);
        }
        RefObjectKind::StatueOfLiberty => {
            // Torch + raised arm
            paint_poly(painter, cx, ground_y, w, h, &[(0.10, 0.0), (0.22, 0.0), (0.20, 0.10), (0.12, 0.10)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(0.10, 0.09), (0.20, 0.09), (0.14, 0.26), (0.04, 0.26)], col);
            // Crowned head + robed figure
            painter.circle_filled(Pos2::new(cx, top_y + h * 0.19), (h * 0.032).max(1.2), col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.14, 0.23), (0.14, 0.23), (0.22, 0.56), (-0.22, 0.56)], col);
            // Pedestal
            paint_poly(painter, cx, ground_y, w, h, &[(-0.34, 0.56), (0.34, 0.56), (0.42, 0.90), (-0.42, 0.90)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.50, 0.90), (0.50, 0.90), (0.50, 1.0), (-0.50, 1.0)], col);
        }
        RefObjectKind::BigBen => {
            // Spire
            paint_poly(painter, cx, ground_y, w, h, &[(0.0, 0.0), (0.36, 0.26), (-0.36, 0.26)], col);
            // Clock section + shaft
            let shaft = Rect::from_min_max(Pos2::new(cx - w * 0.38, top_y + h * 0.25), Pos2::new(cx + w * 0.38, ground_y));
            painter.rect_filled(shaft, 1.0, col);
            // White clock face circle
            painter.circle_filled(
                Pos2::new(cx, top_y + h * 0.36),
                (w * 0.24).max(1.5),
                Color32::from_rgb(252, 252, 253),
            );
        }
        RefObjectKind::GreatPyramid => {
            paint_poly(painter, cx, ground_y, w, h, &[(0.0, 0.0), (0.50, 1.0), (-0.50, 1.0)], col);
        }
        RefObjectKind::EiffelTower => {
            // Antenna + top spire
            paint_poly(painter, cx, ground_y, w, h, &[(-0.025, 0.0), (0.025, 0.0), (0.04, 0.14), (-0.04, 0.14)], col);
            // Upper shaft
            paint_poly(painter, cx, ground_y, w, h, &[(-0.06, 0.14), (0.06, 0.14), (0.16, 0.60), (-0.16, 0.60)], col);
            // Flared lower legs
            paint_poly(painter, cx, ground_y, w, h, &[(-0.18, 0.59), (0.18, 0.59), (0.50, 1.0), (-0.50, 1.0)], col);
            // Iconic bottom arch cutout in canvas white
            let bg = Color32::from_rgb(252, 252, 253);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.18, 0.84), (0.18, 0.84), (0.28, 1.0), (-0.28, 1.0)], bg);
        }
        RefObjectKind::EmpireState => {
            // Spire
            paint_poly(painter, cx, ground_y, w, h, &[(-0.025, 0.0), (0.025, 0.0), (0.04, 0.18), (-0.04, 0.18)], col);
            // Stepped Art Deco tiers
            paint_poly(painter, cx, ground_y, w, h, &[(-0.12, 0.18), (0.12, 0.18), (0.14, 0.28), (-0.14, 0.28)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.24, 0.28), (0.24, 0.28), (0.24, 0.78), (-0.24, 0.78)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.38, 0.78), (0.38, 0.78), (0.38, 0.90), (-0.38, 0.90)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.50, 0.90), (0.50, 0.90), (0.50, 1.0), (-0.50, 1.0)], col);
        }
        RefObjectKind::BurjKhalifa => {
            // Needle spire + iconic stepped tapering setbacks
            paint_poly(painter, cx, ground_y, w, h, &[(-0.015, 0.0), (0.015, 0.0), (0.03, 0.24), (-0.03, 0.24)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.07, 0.24), (0.07, 0.24), (0.09, 0.44), (-0.09, 0.44)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.16, 0.44), (0.16, 0.44), (0.19, 0.65), (-0.19, 0.65)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.28, 0.65), (0.28, 0.65), (0.32, 0.84), (-0.32, 0.84)], col);
            paint_poly(painter, cx, ground_y, w, h, &[(-0.46, 0.84), (0.46, 0.84), (0.50, 1.0), (-0.50, 1.0)], col);
        }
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
    palette: &ThemePalette,
) {
    let mut open = true;
    let vis = &mut modals.visualize;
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
                                        egui::ComboBox::from_id_salt("vis_target_shape_cb")
                                            .selected_text(vis.target_shape.label())
                                            .width(ui.available_width())
                                            .show_ui(ui, |ui| {
                                                for &sh in TargetShape::ALL {
                                                    ui.selectable_value(
                                                        &mut vis.target_shape,
                                                        sh,
                                                        sh.label(),
                                                    );
                                                }
                                            });

                                        ui.add_space(8.0);
                                        ui.horizontal(|ui| {
                                            if ui.small_button("Auto-Pick").clicked() {
                                                vis.apply_smart_defaults();
                                            }
                                            if ui.small_button("Clear Refs").clicked() {
                                                vis.selected_refs.clear();
                                            }
                                        });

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
                        let stage_size = Vec2::new(stage_w, total_h.max(240.0));
                        let (stage_rect, _) = ui.allocate_exact_size(stage_size, Sense::hover());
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

                        // Collect selected reference objects in canonical order
                        let active_refs: Vec<&RefObjectSpec> = REF_OBJECTS
                            .iter()
                            .filter(|r| vis.selected_refs.contains(&r.kind))
                            .collect();

                        let mut max_cm = vis.target_cm;
                        for r in &active_refs {
                            if r.height_cm > max_cm {
                                max_cm = r.height_cm;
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

                        // Lay out slots evenly: [Target Measurement] + [Active Reference Objects]
                        let total_items = 1 + active_refs.len();
                        let slot_w = plot_w / (total_items as f32);
                        let max_item_w = (slot_w * 0.78).max(16.0);

                        // 1. Paint Target Measurement Silhouette (slot 0)
                        {
                            let cx = plot_left + slot_w * 0.5;
                            let h_px = target_h_px;
                            let w_px = (h_px * target_shape_aspect(vis.target_shape))
                                .clamp(4.0, max_item_w);
                            paint_target_shape(
                                &painter,
                                vis.target_shape,
                                cx,
                                ground_y,
                                w_px,
                                h_px,
                                ink_col,
                            );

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

                        // 2. Paint Reference Object Silhouettes (slots 1..N)
                        for (i, spec) in active_refs.iter().enumerate() {
                            let cx = plot_left + slot_w * (i as f32 + 1.5);
                            let h_px = ((spec.height_cm * px_per_cm) as f32).max(2.0);
                            let w_px = (h_px * ref_object_aspect(spec.kind))
                                .clamp(3.0, max_item_w);
                            paint_ref_object(
                                &painter,
                                spec.kind,
                                cx,
                                ground_y,
                                w_px,
                                h_px,
                                ink_col,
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

    if !open {
        modals.active = modals.return_to_modal.take().unwrap_or(ActiveModal::None);
    }
}
