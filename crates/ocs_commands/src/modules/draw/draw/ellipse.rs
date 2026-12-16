// Ellipse tool — ribbon dropdown + all OpenCADStudio ellipse creation methods.
//
// Commands:
//   ELLIPSE_CENTER — Center, Axes  (center → major endpoint → minor distance)
//   ELLIPSE        — Axis, End     (axis endpoint 1 → endpoint 2 → minor distance),
//                    AutoCAD's default; ELLIPSE_AXIS is kept as an alias
//   ELLIPSE_ARC  — Ellipse Arc   (shape as above, then start/end parametric angles)
//   ELLIPSE_ISO  — Isocircle     (center → radius, on the active isometric plane)

use crate::t;
use document::types::Vector3;
use document::{Ellipse, EntityType};

use crate::command::{CadCommand, CmdResult, WorkingPlane};
use crate::modules::IconKind;
use crate::scene::model::wire_model::{TangentGeom, WireModel};
use glam::DVec3;
use crate::command::result::DocumentEdit;

fn parse_num(text: &str) -> Option<f64> {
    text.trim().replace(',', ".").parse().ok()
}

const TAU: f64 = std::f64::consts::TAU;

/// Minimum swept angle before the previewed arc may flip CW/CCW — filters the
/// per-frame cursor jitter that otherwise reverses the sweep on tiny moves.
const DIR_TOL: f64 = 0.1745; // ~10°

// ── Icons ─────────────────────────────────────────────────────────────────

const ICON_CTR: IconKind = IconKind::Svg(include_bytes!(
    "../../../../../../assets/icons/ellipse/ellipse_ctr.svg"
));
const ICON_AXIS: IconKind = IconKind::Svg(include_bytes!(
    "../../../../../../assets/icons/ellipse/ellipse_axis.svg"
));
const ICON_ARC: IconKind = IconKind::Svg(include_bytes!(
    "../../../../../../assets/icons/ellipse/ellipse_arc.svg"
));

// ── Dropdown metadata ─────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "ELLIPSE";

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    ("ELLIPSE_CENTER", "Center, Axes", ICON_CTR),
    ("ELLIPSE", "Axis, End", ICON_AXIS),
    ("ELLIPSE_ARC", "Ellipse Arc", ICON_ARC),
];

pub const ICON: IconKind = ICON_CTR;

// ── Shared helpers ────────────────────────────────────────────────────────

/// Preview wire for a full or partial ellipse.
fn ellipse_wire(
    center: DVec3,
    major: DVec3, // vector from center to major-axis endpoint
    ratio: f64,   // minor/major
    t_start: f64,
    t_end: f64,
    plane: WorkingPlane,
) -> WireModel {
    let r_major = major.length();
    if r_major < 1e-9 {
        return WireModel::solid("rubber_band".into(), vec![], WireModel::CYAN, false);
    }
    let major_dir = major / r_major;
    let v = plane.z.cross(major_dir).normalize_or(plane.y);
    let segs = 64u32;
    // Unwrap t_end so the arc goes counter-clockwise.
    let t_e = if t_end <= t_start { t_end + TAU } else { t_end };
    let pts: Vec<[f64; 3]> = (0..=segs)
        .map(|i| {
            let t = t_start + (t_e - t_start) * (i as f64 / segs as f64);
            let p = center + t.cos() * r_major * major_dir + t.sin() * r_major * ratio * v;
            [p.x, p.y, p.z]
        })
        .collect();
    let mut wire = WireModel::solid_f64("rubber_band".into(), pts, WireModel::CYAN, false);
    wire.tangent_geoms.push(TangentGeom::PlanarEllipse {
        center: [center.x, center.y, center.z],
        major_axis: [major.x, major.y, major.z],
        normal: plane.z.to_array(),
        minor_axis_ratio: ratio,
        start_param: t_start,
        end_param: t_e,
    });
    wire
}

/// Convert a world point to the parametric angle on the ellipse.
fn param_angle(center: DVec3, major_dir: DVec3, v: DVec3, pt: DVec3, ratio: f64) -> f64 {
    let d = pt - center;
    let u_proj = d.dot(major_dir);
    let v_proj = d.dot(v);
    // Inverse-map: on ellipse x=cos(t)*r_major, y=sin(t)*r_major*ratio
    // → t = atan2(v_proj / (r_major*ratio), u_proj / r_major) but we normalise
    v_proj.atan2(u_proj * ratio).rem_euclid(TAU)
}

/// Build the final entity: a true ellipse, or under PELLIPSE 1 its
/// polyline approximation.
fn make_ellipse(
    center: DVec3,
    major: DVec3,
    ratio: f64,
    t_start: f64,
    t_end: f64,
    plane: WorkingPlane,
) -> EntityType {
    if crate::modules::draw::defaults::get_pellipse() {
        if let Some(polyline) = ellipse_polyline(center, major, ratio, t_start, t_end, plane) {
            return polyline;
        }
    }
    EntityType::Ellipse(Ellipse {
        center: Vector3::new(center.x, center.y, center.z),
        major_axis: Vector3::new(major.x, major.y, major.z),
        minor_axis_ratio: ratio,
        start_parameter: t_start,
        end_parameter: t_end,
        normal: Vector3::new(plane.z.x, plane.z.y, plane.z.z),
        ..Default::default()
    })
}

/// PELLIPSE 1: two tangent arcs per eighth of the ellipse (16 for a full
/// one), fitted through on-curve points with the exact tangents there. An
/// elliptical arc becomes an open polyline over its sweep.
fn ellipse_polyline(
    center: DVec3,
    major: DVec3,
    ratio: f64,
    t_start: f64,
    t_end: f64,
    plane: WorkingPlane,
) -> Option<EntityType> {
    use document::entities::{LwPolyline, LwVertex};
    use document::types::Vector2;
    let r_major = major.length();
    if r_major < 1e-9 {
        return None;
    }
    let v = plane.z.cross(major / r_major).normalize_or(plane.y) * r_major * ratio;
    let sweep = (t_end - t_start).rem_euclid(TAU);
    let closed = sweep < 1e-9;
    let sweep = if closed { TAU } else { sweep };
    let spans = (sweep / (TAU / 8.0) - 1e-9).ceil().max(1.0) as usize;
    let count = if closed { spans } else { spans + 1 };
    let (mut points, mut tangents) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for i in 0..count {
        let t = t_start + sweep * i as f64 / spans as f64;
        let point = plane.to_local(center + t.cos() * major + t.sin() * v);
        let tangent = plane.vector_to_local(-t.sin() * major + t.cos() * v);
        points.push([point.x, point.y]);
        tangents.push(Some([tangent.x, tangent.y]));
    }
    let fitted = ocs_geom::geom2d::fit_arc_chain(&points, closed, &tangents)?;
    let mut polyline = LwPolyline::new();
    polyline.is_closed = closed;
    polyline.elevation = plane.to_local(center).z;
    polyline.vertices = fitted
        .into_iter()
        .map(|fitted| {
            let mut vertex = LwVertex::new(Vector2::new(fitted.point[0], fitted.point[1]));
            vertex.bulge = fitted.bulge;
            vertex
        })
        .collect();
    Some(plane.place_entity(EntityType::LwPolyline(polyline)))
}

// ── Isocircle ─────────────────────────────────────────────────────────────

/// The Isocircle option, offered while isometric drafting is on.
fn with_isocircle(mut options: Vec<crate::command::CmdOption>) -> Vec<crate::command::CmdOption> {
    if crate::modules::draw::defaults::get_iso_axes().is_some() {
        options.push(crate::command::CmdOption::new("Isocircle", "I"));
    }
    options
}

fn isocircle_keyword(text: &str) -> Option<CmdResult> {
    (matches!(text, "I" | "ISOCIRCLE") && crate::modules::draw::defaults::get_iso_axes().is_some())
        .then(|| CmdResult::Dispatch("ELLIPSE_ISO".into()))
}

/// The isocircle of radius `r` on the isometric plane whose drafting
/// directions are `axes` (degrees in the working plane): the points
/// `r·(cos t·e1 + sin t·e2)`. Returns the major-axis vector and the ratio.
fn isocircle(axes: [f64; 2], r: f64, plane: WorkingPlane) -> (DVec3, f64) {
    let dir = |deg: f64| {
        let a = deg.to_radians();
        plane.x * a.cos() + plane.y * a.sin()
    };
    let (e1, e2) = (dir(axes[0]), dir(axes[1]));
    let (sum, diff) = (e1 + e2, e1 - e2);
    let (long, short) = if sum.length() >= diff.length() { (sum, diff) } else { (diff, sum) };
    // The axis ends sit at t = ±45°: r/√2·(e1 ± e2).
    (long * (r * std::f64::consts::FRAC_1_SQRT_2), short.length() / long.length())
}

enum IsoStep {
    Center,
    Size { center: DVec3, diameter: bool },
}

/// ELLIPSE Isocircle: a center and a radius (or diameter) on the active
/// isometric plane, read live so F5 switches the plane before the pick.
pub struct EllipseIsoCommand {
    step: IsoStep,
    plane: WorkingPlane,
}

impl Default for EllipseIsoCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl EllipseIsoCommand {
    pub fn new() -> Self {
        Self {
            step: IsoStep::Center,
            plane: WorkingPlane::default(),
        }
    }

    fn shape(&self, size: f64, diameter: bool) -> (DVec3, f64) {
        let axes = crate::modules::draw::defaults::get_iso_axes().unwrap_or([30.0, 150.0]);
        isocircle(axes, if diameter { size / 2.0 } else { size }, self.plane)
    }

    fn in_plane_distance(&self, a: DVec3, b: DVec3) -> f64 {
        let d = b - a;
        (d - self.plane.z * d.dot(self.plane.z)).length()
    }
}

impl CadCommand for EllipseIsoCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ELLIPSE_ISO"
    }

    fn prompt(&self) -> String {
        match self.step {
            IsoStep::Center => t!("ELLIPSE (Isocircle)  Specify center of isocircle:").into_owned(),
            IsoStep::Size { diameter: false, .. } => {
                t!("ELLIPSE (Isocircle)  Specify radius of isocircle:").into_owned()
            }
            IsoStep::Size { diameter: true, .. } => {
                t!("ELLIPSE (Isocircle)  Specify diameter of isocircle:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        match self.step {
            IsoStep::Size { diameter: false, .. } => {
                vec![crate::command::CmdOption::new("Diameter", "D")]
            }
            _ => vec![],
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            IsoStep::Center => {
                self.step = IsoStep::Size {
                    center: pt,
                    diameter: false,
                };
                CmdResult::NeedPoint
            }
            IsoStep::Size { center, diameter } => {
                let size = self.in_plane_distance(center, pt);
                if size < 1e-9 {
                    return CmdResult::NeedPoint;
                }
                let (major, ratio) = self.shape(size, diameter);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    center, major, ratio, 0.0, TAU, self.plane,
                )))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let IsoStep::Size { center, diameter } = self.step else {
            return None;
        };
        if !diameter && matches!(text.trim().to_uppercase().as_str(), "D" | "DIAMETER") {
            self.step = IsoStep::Size {
                center,
                diameter: true,
            };
            return Some(CmdResult::NeedPoint);
        }
        let size = crate::entities::common::parse_typed_length(text)?;
        if size <= 0.0 {
            return None;
        }
        let (major, ratio) = self.shape(size, diameter);
        Some(CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
            center, major, ratio, 0.0, TAU, self.plane,
        ))))
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let IsoStep::Size { center, diameter } = self.step else {
            return None;
        };
        let size = self.in_plane_distance(center, pt);
        if size < 1e-9 {
            return None;
        }
        let (major, ratio) = self.shape(size, diameter);
        Some(ellipse_wire(center, major, ratio, 0.0, TAU, self.plane))
    }
}

// ── 1. Center mode ────────────────────────────────────────────────────────
//   Step 1: center   Step 2: major-axis endpoint   Step 3: minor-axis point

enum CtrStep {
    Center,
    MajorAxis { center: DVec3 },
    MinorRatio { center: DVec3, major: DVec3 },
}

pub struct EllipseCommand {
    step: CtrStep,
    plane: WorkingPlane,
}

impl Default for EllipseCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl EllipseCommand {
    pub fn new() -> Self {
        Self {
            step: CtrStep::Center,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for EllipseCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ELLIPSE_CENTER"
    }

    fn prompt(&self) -> String {
        match &self.step {
            CtrStep::Center => t!("ELLIPSE  Specify center:").into_owned(),
            CtrStep::MajorAxis { .. } => t!("ELLIPSE  Specify major axis endpoint:").into_owned(),
            CtrStep::MinorRatio { major, .. } => crate::tf!(
                "ELLIPSE  Specify minor axis point or type half-length  [major r={}]:",
                crate::entities::prompt_values::length(major.length())
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            CtrStep::Center => with_isocircle(vec![
                CmdOption::new("Arc", "ARC"),
                CmdOption::new("aXis", "AXIS"),
            ]),
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, CtrStep::Center)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            CtrStep::Center => {
                self.step = CtrStep::MajorAxis { center: pt };
                CmdResult::NeedPoint
            }
            CtrStep::MajorAxis { center } => {
                let center = *center;
                self.step = CtrStep::MinorRatio {
                    center,
                    major: pt - center,
                };
                CmdResult::NeedPoint
            }
            CtrStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = minor_ratio(center, major, pt);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(center, major, ratio, 0.0, TAU, self.plane)))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // At the centre step, keyword options switch construction method by
        // handing off to the dedicated variant command.
        if matches!(self.step, CtrStep::Center) {
            return match text.trim().to_uppercase().as_str() {
                "A" | "ARC" => Some(CmdResult::Dispatch("ELLIPSE_ARC".into())),
                "X" | "AXIS" => Some(CmdResult::Dispatch("ELLIPSE".into())),
                other => isocircle_keyword(other),
            };
        }
        if let CtrStep::MinorRatio { center, major } = &self.step {
            let r_minor = parse_num(text)?;
            if r_minor > 0.0 {
                let ratio = (r_minor / major.length()).clamp(1e-6, 1.0);
                return Some(CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    *center, *major, ratio, 0.0, TAU, self.plane,
                ))));
            }
        }
        None
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match &self.step {
            CtrStep::MajorAxis { center } => Some(line_wire(*center, pt)),
            CtrStep::MinorRatio { center, major } => {
                let ratio = minor_ratio(*center, *major, pt).max(0.001);
                Some(ellipse_wire(*center, *major, ratio, 0.0, TAU, self.plane))
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for EllipseCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        match &self.step {
            // Center + major axis endpoint: ordinary point picks (legacy polar
            // anchored at the previous point).
            CtrStep::Center | CtrStep::MajorAxis { .. } => None,
            // Minor axis: half-length measured square to the major axis. Show
            // the perpendicular drop from the cursor onto the major axis.
            CtrStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        if let CtrStep::MinorRatio { center, major } = &self.step {
            Some(minor_ratio(*center, *major, cursor) * major.length())
        } else {
            None
        }
    }
}

// ── 2. Axis, End mode ─────────────────────────────────────────────────────
//   Step 1: axis endpoint 1   Step 2: axis endpoint 2   Step 3: minor-axis point

enum AxisStep {
    Pt1,
    Pt2 { p1: DVec3 },
    MinorRatio { center: DVec3, major: DVec3 },
}

pub struct EllipseAxisCommand {
    step: AxisStep,
    plane: WorkingPlane,
}

impl Default for EllipseAxisCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl EllipseAxisCommand {
    pub fn new() -> Self {
        Self {
            step: AxisStep::Pt1,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for EllipseAxisCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ELLIPSE"
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            AxisStep::Pt1 => with_isocircle(vec![
                CmdOption::new("Arc", "ARC"),
                CmdOption::new("Center", "C"),
            ]),
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, AxisStep::Pt1)
    }

    fn prompt(&self) -> String {
        match &self.step {
            AxisStep::Pt1 => {
                t!("ELLIPSE (Axis)  Specify first endpoint of major axis:").into_owned()
            }
            AxisStep::Pt2 { .. } => {
                t!("ELLIPSE (Axis)  Specify second endpoint of major axis:").into_owned()
            }
            AxisStep::MinorRatio { major, .. } => crate::tf!(
                "ELLIPSE (Axis)  Specify minor axis point or type half-length  [major r={}]:",
                crate::entities::prompt_values::length(major.length())
            )
            .into_owned(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            AxisStep::Pt1 => {
                self.step = AxisStep::Pt2 { p1: pt };
                CmdResult::NeedPoint
            }
            AxisStep::Pt2 { p1 } => {
                let center = (*p1 + pt) * 0.5;
                let major = pt - center; // half-vector
                self.step = AxisStep::MinorRatio { center, major };
                CmdResult::NeedPoint
            }
            AxisStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = minor_ratio(center, major, pt);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(center, major, ratio, 0.0, TAU, self.plane)))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // An axis endpoint, or [Arc/Center/Isocircle].
        if matches!(self.step, AxisStep::Pt1) {
            return match text.trim().to_uppercase().as_str() {
                "A" | "ARC" => Some(CmdResult::Dispatch("ELLIPSE_ARC".into())),
                "C" | "CENTER" => Some(CmdResult::Dispatch("ELLIPSE_CENTER".into())),
                other => isocircle_keyword(other),
            };
        }
        if let AxisStep::MinorRatio { center, major } = &self.step {
            let r_minor = parse_num(text)?;
            if r_minor > 0.0 {
                let ratio = (r_minor / major.length()).clamp(1e-6, 1.0);
                return Some(CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    *center, *major, ratio, 0.0, TAU, self.plane,
                ))));
            }
        }
        None
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match &self.step {
            AxisStep::Pt1 => None,
            AxisStep::Pt2 { p1 } => Some(line_wire(*p1, pt)),
            AxisStep::MinorRatio { center, major } => {
                let ratio = minor_ratio(*center, *major, pt).max(0.001);
                Some(ellipse_wire(*center, *major, ratio, 0.0, TAU, self.plane))
            }
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for EllipseAxisCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        match &self.step {
            // Endpoints define the full major axis — legacy polar (anchored at
            // the previous point) is right.
            AxisStep::Pt1 | AxisStep::Pt2 { .. } => None,
            // Minor half-length, square to the major axis.
            AxisStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        if let AxisStep::MinorRatio { center, major } = &self.step {
            Some(minor_ratio(*center, *major, cursor) * major.length())
        } else {
            None
        }
    }
}

// ── 3. Ellipse Arc mode ───────────────────────────────────────────────────
//   Same shape steps as Center mode, then: start parameter, end parameter.

enum ArcStep {
    Center,
    MajorAxis {
        center: DVec3,
    },
    MinorRatio {
        center: DVec3,
        major: DVec3,
    },
    StartAngle {
        center: DVec3,
        major: DVec3,
        ratio: f64,
    },
    EndAngle {
        center: DVec3,
        major: DVec3,
        ratio: f64,
        t_start: f64,
    },
}

pub struct EllipseArcCommand {
    step: ArcStep,
    prev_pt: Option<DVec3>,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for EllipseArcCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl EllipseArcCommand {
    pub fn new() -> Self {
        Self {
            step: ArcStep::Center,
            prev_pt: None,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for EllipseArcCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ELLIPSE_ARC"
    }

    fn prompt(&self) -> String {
        match &self.step {
            ArcStep::Center => t!("ELLIPSE ARC  Specify center:").into_owned(),
            ArcStep::MajorAxis { .. } => {
                t!("ELLIPSE ARC  Specify major axis endpoint:").into_owned()
            }
            ArcStep::MinorRatio { major, .. } => {
                let r = crate::entities::prompt_values::length(major.length());
                t!(
                    "ELLIPSE ARC  Specify minor axis point or type half-length  [major r=%{r}]:",
                    r = r
                )
                .into_owned()
            }
            ArcStep::StartAngle { .. } => {
                t!("ELLIPSE ARC  Specify start angle point or type an angle:").into_owned()
            }
            ArcStep::EndAngle { t_start, .. } => {
                let sa = crate::entities::prompt_values::angle(*t_start);
                t!(
                    "ELLIPSE ARC  Specify end angle point or type an angle  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            ArcStep::Center => {
                self.step = ArcStep::MajorAxis { center: pt };
                CmdResult::NeedPoint
            }
            ArcStep::MajorAxis { center } => {
                let center = *center;
                self.step = ArcStep::MinorRatio {
                    center,
                    major: pt - center,
                };
                CmdResult::NeedPoint
            }
            ArcStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = minor_ratio(center, major, pt);
                self.step = ArcStep::StartAngle {
                    center,
                    major,
                    ratio,
                };
                CmdResult::NeedPoint
            }
            ArcStep::StartAngle {
                center,
                major,
                ratio,
            } => {
                let (center, major, ratio) = (*center, *major, *ratio);
                let t_start = angle_from_point(center, major, ratio, pt, self.plane);
                self.prev_pt = None; // reset direction tracking for end-angle step
                self.step = ArcStep::EndAngle {
                    center,
                    major,
                    ratio,
                    t_start,
                };
                CmdResult::NeedPoint
            }
            ArcStep::EndAngle {
                center,
                major,
                ratio,
                t_start,
            } => {
                let (center, major, ratio, t_start) = (*center, *major, *ratio, *t_start);
                let t_end = angle_from_point(center, major, ratio, pt, self.plane);
                let entity = if self.cw {
                    make_ellipse(center, major, ratio, t_end, t_start, self.plane)
                } else {
                    make_ellipse(center, major, ratio, t_start, t_end, self.plane)
                };
                CmdResult::Edit(DocumentEdit::CommitAndExit(entity))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let angle_step = matches!(
            &self.step,
            ArcStep::StartAngle { .. } | ArcStep::EndAngle { .. }
        );
        let val = if angle_step {
            crate::entities::common::parse_typed_angle(text)?
        } else {
            parse_num(text)?
        };
        match &self.step {
            ArcStep::MinorRatio { center, major } => {
                if val > 0.0 {
                    let ratio = (val / major.length()).clamp(1e-6, 1.0);
                    let (c, m) = (*center, *major);
                    self.step = ArcStep::StartAngle {
                        center: c,
                        major: m,
                        ratio,
                    };
                    return Some(CmdResult::NeedPoint);
                }
            }
            ArcStep::StartAngle {
                center,
                major,
                ratio,
            } => {
                let t_start = val;
                let (c, m, r) = (*center, *major, *ratio);
                self.prev_pt = None;
                self.step = ArcStep::EndAngle {
                    center: c,
                    major: m,
                    ratio: r,
                    t_start,
                };
                return Some(CmdResult::NeedPoint);
            }
            ArcStep::EndAngle {
                center,
                major,
                ratio,
                t_start,
            } => {
                // Positive is CCW; negative is CW.
                let t_end = val;
                return Some(CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    *center, *major, *ratio, *t_start, t_end, self.plane,
                ))));
            }
            _ => {}
        }
        None
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match &self.step {
            ArcStep::MajorAxis { center } => Some(line_wire(*center, pt)),
            ArcStep::MinorRatio { center, major } => {
                let ratio = minor_ratio(*center, *major, pt).max(0.001);
                Some(ellipse_wire(*center, *major, ratio, 0.0, TAU, self.plane))
            }
            ArcStep::StartAngle { center, .. } => {
                // Only the start angle is being chosen here — show a line from
                // the centre to the cursor to indicate that angle, not a
                // (misleading) full arc preview.
                Some(line_wire(*center, pt))
            }
            ArcStep::EndAngle {
                center,
                major,
                ratio,
                t_start,
            } => {
                // Detect sweep direction from the change in PARAMETRIC angle
                // (the visual sweep along the ellipse), not the geometric angle
                // about the centre — on a flat ellipse a large visible move can
                // be a tiny centre angle, which made the direction stick. A
                // tolerance ignores jitter; the reference advances only on a
                // clear move so slow sweeps accumulate.
                if let Some(prev) = self.prev_pt {
                    let t_prev = angle_from_point(*center, *major, *ratio, prev, self.plane);
                    let t_cur = angle_from_point(*center, *major, *ratio, pt, self.plane);
                    let mut d = t_cur - t_prev;
                    while d > std::f64::consts::PI {
                        d -= TAU;
                    }
                    while d <= -std::f64::consts::PI {
                        d += TAU;
                    }
                    if d.abs() > DIR_TOL {
                        self.cw = d < 0.0;
                        self.prev_pt = Some(pt);
                    }
                } else {
                    self.prev_pt = Some(pt);
                }
                let t_end = angle_from_point(*center, *major, *ratio, pt, self.plane);
                Some(if self.cw {
                    ellipse_wire(*center, *major, *ratio, t_end, *t_start, self.plane)
                } else {
                    ellipse_wire(*center, *major, *ratio, *t_start, t_end, self.plane)
                })
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for EllipseArcCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        match &self.step {
            ArcStep::Center | ArcStep::MajorAxis { .. } => None,
            // Minor half-length, square to the major axis.
            ArcStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
            // Start / end sweep angles measured at the centre (the last point
            // is the previous pick, so anchor the angle arc at the centre).
            ArcStep::StartAngle { center, .. } | ArcStep::EndAngle { center, .. } => {
                Some(DynSpec {
                    anchor: DynAnchor::Point(*center),
                    fields: vec![DynFieldSpec::new(DynRole::Angle)],
                    guide: DynGuide::Polar,
                    ref_point: None,
                })
            }
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        if let ArcStep::MinorRatio { center, major } = &self.step {
            Some(minor_ratio(*center, *major, cursor) * major.length())
        } else {
            None
        }
    }
}

// ── Internal helpers ──────────────────────────────────────────────────────

fn minor_ratio(center: DVec3, major: DVec3, pt: DVec3) -> f64 {
    let r_major = major.length();
    if r_major < 1e-9 {
        return 0.5;
    }
    let major_dir = major / r_major;
    let to_pt = pt - center;
    let perp = to_pt - major_dir * to_pt.dot(major_dir);
    let r_minor = perp.length().max(1e-6);
    (r_minor / r_major).clamp(1e-6, 1.0)
}

fn angle_from_point(
    center: DVec3,
    major: DVec3,
    ratio: f64,
    pt: DVec3,
    plane: WorkingPlane,
) -> f64 {
    let r_major = major.length();
    if r_major < 1e-9 {
        return 0.0;
    }
    let major_dir = major / r_major;
    let v = plane.z.cross(major_dir).normalize_or(plane.y);
    param_angle(center, major_dir, v, pt, ratio)
}

fn line_wire(from: DVec3, to: DVec3) -> WireModel {
    WireModel::solid_f64(
        "rubber_band".into(),
        vec![[from.x, from.y, from.z], [to.x, to.y, to.z]],
        WireModel::CYAN,
        false,
    )
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["ELLIPSE_ARC"]
}); // EllipseArcCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ELLIPSE_AXIS"]
}); // EllipseAxisCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ELLIPSE"]
}); // EllipseCommand

#[cfg(test)]
mod tests {
    use super::*;

    /// ELLIPSE takes the major axis by its two endpoints, as AutoCAD does;
    /// C switches to the centre method and A to the arc.
    #[test]
    fn ellipse_starts_with_the_axis_endpoints() {
        crate::modules::draw::defaults::set_pellipse(false);
        let mut command = EllipseAxisCommand::new();
        assert_eq!(command.name(), "ELLIPSE");
        command.on_point(DVec3::new(0.0, 0.0, 0.0));
        command.on_point(DVec3::new(10.0, 0.0, 0.0));
        let Some(CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Ellipse(e)))) = command.on_text_input("3")
        else {
            panic!("ELLIPSE 0,0 10,0 3 must commit an ellipse");
        };
        assert!((e.center.x - 5.0).abs() < 1e-9 && e.center.y.abs() < 1e-9);
        assert!((e.major_axis.x - 5.0).abs() < 1e-9);
        assert!((e.minor_axis_ratio - 0.6).abs() < 1e-9);
        for (keyword, target) in [("C", "ELLIPSE_CENTER"), ("a", "ELLIPSE_ARC")] {
            let mut command = EllipseAxisCommand::new();
            assert!(matches!(
                command.on_text_input(keyword),
                Some(CmdResult::Dispatch(name)) if name == target
            ));
        }
        assert_eq!(EllipseCommand::new().name(), "ELLIPSE_CENTER");
    }

    /// PELLIPSE 1: a full ellipse is a closed 16-arc polyline, an elliptical
    /// arc an open one; every vertex lies on the ellipse.
    #[test]
    fn pellipse_polyline_has_sixteen_arcs_on_the_ellipse() {
        let plane = WorkingPlane::default();
        let center = DVec3::new(5.0, 2.0, 1.5);
        let major = DVec3::new(4.0, 0.0, 0.0);
        let on_ellipse = |entity: &EntityType| {
            let EntityType::LwPolyline(p) = entity else {
                panic!("expected a polyline");
            };
            // Even vertices are the samples; odd ones the arc joints between.
            for (i, vertex) in p.vertices.iter().enumerate() {
                let x = (vertex.location.x - center.x) / 4.0;
                let y = (vertex.location.y - center.y) / 2.0;
                let error = (x * x + y * y - 1.0).abs();
                assert!(error < if i % 2 == 0 { 1e-9 } else { 0.03 }, "{i}: {error}");
            }
            assert!((p.elevation - center.z).abs() < 1e-9);
            p.clone()
        };
        let full = ellipse_polyline(center, major, 0.5, 0.0, TAU, plane).unwrap();
        let full = on_ellipse(&full);
        assert!(full.is_closed);
        assert_eq!(full.vertices.len(), 16);
        assert!(full.vertices.iter().all(|v| v.bulge > 0.0));

        let arc = ellipse_polyline(center, major, 0.5, 0.0, TAU / 4.0, plane).unwrap();
        let arc = on_ellipse(&arc);
        assert!(!arc.is_closed);
        assert_eq!(arc.vertices.len(), 5);
    }
}
