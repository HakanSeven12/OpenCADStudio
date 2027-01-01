// Ellipse tool — ribbon dropdown + all OpenCADStudio ellipse creation methods.
//
// Commands:
//   ELLIPSE_CENTER — Center, Axes  (center → major endpoint → minor distance)
//   ELLIPSE        — Axis, End     (axis endpoint 1 → endpoint 2 → minor distance),
//                    AutoCAD's default; ELLIPSE_AXIS is kept as an alias
//   ELLIPSE_ARC  — Ellipse Arc   (shape as ELLIPSE or, with Center, as
//                    ELLIPSE_CENTER, then the start and end angles)
//   ELLIPSE_ISO  — Isocircle     (center → radius, on the active isometric plane)

use crate::t;
use document::types::Vector3;
use document::{Ellipse, EntityType};

use crate::command::{CadCommand, CmdResult, WorkingPlane};
use crate::modules::IconKind;
use crate::scene::model::wire_model::{TangentGeom, WireModel};
use glam::DVec3;
use crate::command::result::DocumentEdit;

/// The refusal of a size that draws nothing.
fn size_error() -> CmdResult {
    CmdResult::ReportError(t!("Value must be positive and nonzero.").into_owned())
}

/// The refusal of a point that leaves an axis without a length.
fn axis_error() -> CmdResult {
    CmdResult::ReportError(t!("Invalid point.").into_owned())
}

/// A typed half-length of the second axis as a ratio to the first one. It may
/// be the longer of the two. `None` for text that is no length.
fn typed_ratio(text: &str, major: DVec3) -> Option<Result<f64, Box<CmdResult>>> {
    let half = crate::entities::common::parse_typed_length(text)?;
    Some(if half.is_finite() && half > 0.0 {
        Ok((half / major.length()).max(1e-6))
    } else {
        Err(Box::new(size_error()))
    })
}

/// The angle the ellipse, seen as a turned circle, is turned about its first
/// axis, as a ratio of the axes: 0 is a circle, 60 degrees one half.
fn rotation_ratio(angle: f64) -> Result<f64, Box<CmdResult>> {
    let ratio = angle.cos().abs();
    // Near a quarter turn the circle is seen on edge: nothing is left to draw.
    if ratio.is_finite() && ratio >= 0.01 {
        Ok(ratio)
    } else {
        Err(Box::new(CmdResult::ReportError(
            t!("Rotation must be below 89.4 degrees.").into_owned(),
        )))
    }
}

/// The rotation a picked point gives: the angle from the first axis.
fn picked_rotation(center: DVec3, major: DVec3, pt: DVec3) -> Result<f64, Box<CmdResult>> {
    let to_pt = pt - center;
    if to_pt.length() < 1e-9 {
        return Err(Box::new(axis_error()));
    }
    rotation_ratio(major.angle_between(to_pt))
}

/// The ratio a word or value typed at the second axis gives: a half-length,
/// or an angle once `rotating`. The Rotation option itself turns it on.
fn typed_second_axis(
    text: &str,
    major: DVec3,
    rotating: &mut bool,
) -> Option<Result<f64, Box<CmdResult>>> {
    if *rotating {
        return Some(rotation_ratio(crate::entities::common::parse_typed_angle(text)?));
    }
    if matches!(text.trim().to_ascii_uppercase().as_str(), "R" | "ROTATION") {
        *rotating = true;
        return Some(Err(Box::new(CmdResult::NeedPoint)));
    }
    typed_ratio(text, major)
}

/// The ratio a point picked at the second axis gives.
fn picked_second_axis(
    center: DVec3,
    major: DVec3,
    pt: DVec3,
    rotating: bool,
) -> Result<f64, Box<CmdResult>> {
    if rotating {
        picked_rotation(center, major, pt)
    } else {
        Ok(minor_ratio(center, major, pt))
    }
}

/// A box for an angle about the center that counts from `axis`.
fn angle_spec(center: DVec3, axis: DVec3) -> crate::command::DynSpec {
    use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
    DynSpec {
        anchor: DynAnchor::Point(center),
        fields: vec![DynFieldSpec::new(DynRole::Angle)],
        guide: DynGuide::Polar,
        ref_point: Some(center + axis),
    }
}

fn rotation_option() -> Vec<crate::command::CmdOption> {
    vec![crate::command::CmdOption::new("Rotation", "R")]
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

// ── Shared helpers ────────────────────────────────────────────────────────

/// Preview wire for a full or partial ellipse.
fn ellipse_wire(
    center: DVec3,
    major: DVec3, // vector from center to major-axis endpoint
    ratio: f64,   // second axis / first axis, above 1 when the second is longer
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
    let shape = ellipse_entity(center, major, ratio, t_start, t_e, plane);
    wire.tangent_geoms.push(TangentGeom::PlanarEllipse {
        center: [center.x, center.y, center.z],
        major_axis: [shape.major_axis.x, shape.major_axis.y, shape.major_axis.z],
        normal: plane.z.to_array(),
        minor_axis_ratio: shape.minor_axis_ratio,
        start_param: shape.start_parameter,
        end_param: shape.end_parameter,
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
    EntityType::Ellipse(Box::new(ellipse_entity(center, major, ratio, t_start, t_end, plane)))
}

/// The ellipse of two axes in either order of length.
fn ellipse_entity(
    center: DVec3,
    major: DVec3,
    ratio: f64,
    t_start: f64,
    t_end: f64,
    plane: WorkingPlane,
) -> Ellipse {
    let mut ellipse = Ellipse {
        center: Vector3::new(center.x, center.y, center.z),
        major_axis: Vector3::new(major.x, major.y, major.z),
        minor_axis_ratio: ratio,
        start_parameter: t_start,
        end_parameter: t_end,
        normal: Vector3::new(plane.z.x, plane.z.y, plane.z.z),
        ..Default::default()
    };
    crate::entities::ellipse::put_longer_axis_first(&mut ellipse);
    ellipse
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
        if !size.is_finite() || size <= 0.0 {
            return Some(size_error());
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
    rotating: bool,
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
            rotating: false,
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
            CtrStep::MinorRatio { .. } if self.rotating => {
                t!("ELLIPSE  Specify rotation around major axis:").into_owned()
            }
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
            CtrStep::MinorRatio { .. } if !self.rotating => rotation_option(),
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, CtrStep::Center)
            || matches!(self.step, CtrStep::MinorRatio { .. }) && !self.rotating
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            CtrStep::Center => {
                self.step = CtrStep::MajorAxis { center: pt };
                CmdResult::NeedPoint
            }
            CtrStep::MajorAxis { center } => {
                let center = *center;
                if center.distance(pt) < 1e-9 {
                    return axis_error();
                }
                self.step = CtrStep::MinorRatio {
                    center,
                    major: pt - center,
                };
                CmdResult::NeedPoint
            }
            CtrStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = match picked_second_axis(center, major, pt, self.rotating) {
                    Ok(ratio) => ratio,
                    Err(refusal) => return *refusal,
                };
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
            return Some(match typed_second_axis(text, *major, &mut self.rotating)? {
                Ok(ratio) => CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    *center, *major, ratio, 0.0, TAU, self.plane,
                ))),
                Err(refusal) => *refusal,
            });
        }
        None
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match &self.step {
            CtrStep::MajorAxis { center } => Some(line_wire(*center, pt)),
            CtrStep::MinorRatio { center, major } => {
                let ratio = picked_second_axis(*center, *major, pt, self.rotating)
                    .ok()?
                    .max(0.001);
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
            CtrStep::MinorRatio { center, major } if self.rotating => Some(angle_spec(*center, *major)),
            CtrStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        let CtrStep::MinorRatio { center, major } = &self.step else { return None };
        Some(if self.rotating {
            major.angle_between(cursor - *center).to_degrees()
        } else {
            minor_ratio(*center, *major, cursor) * major.length()
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.rotating
    }
    fn dyn_auto_sign_angle(&self) -> bool {
        false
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
    rotating: bool,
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
            rotating: false,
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
            AxisStep::MinorRatio { .. } if !self.rotating => rotation_option(),
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, AxisStep::Pt1)
            || matches!(self.step, AxisStep::MinorRatio { .. }) && !self.rotating
    }

    fn prompt(&self) -> String {
        match &self.step {
            AxisStep::Pt1 => {
                t!("ELLIPSE (Axis)  Specify first endpoint of major axis:").into_owned()
            }
            AxisStep::Pt2 { .. } => {
                t!("ELLIPSE (Axis)  Specify second endpoint of major axis:").into_owned()
            }
            AxisStep::MinorRatio { .. } if self.rotating => {
                t!("ELLIPSE (Axis)  Specify rotation around major axis:").into_owned()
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
                if major.length() < 1e-9 {
                    return axis_error();
                }
                self.step = AxisStep::MinorRatio { center, major };
                CmdResult::NeedPoint
            }
            AxisStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = match picked_second_axis(center, major, pt, self.rotating) {
                    Ok(ratio) => ratio,
                    Err(refusal) => return *refusal,
                };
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
            return Some(match typed_second_axis(text, *major, &mut self.rotating)? {
                Ok(ratio) => CmdResult::Edit(DocumentEdit::CommitAndExit(make_ellipse(
                    *center, *major, ratio, 0.0, TAU, self.plane,
                ))),
                Err(refusal) => *refusal,
            });
        }
        None
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match &self.step {
            AxisStep::Pt1 => None,
            AxisStep::Pt2 { p1 } => Some(line_wire(*p1, pt)),
            AxisStep::MinorRatio { center, major } => {
                let ratio = picked_second_axis(*center, *major, pt, self.rotating)
                    .ok()?
                    .max(0.001);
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
            AxisStep::MinorRatio { center, major } if self.rotating => Some(angle_spec(*center, *major)),
            AxisStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        let AxisStep::MinorRatio { center, major } = &self.step else { return None };
        Some(if self.rotating {
            major.angle_between(cursor - *center).to_degrees()
        } else {
            minor_ratio(*center, *major, cursor) * major.length()
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.rotating
    }
    fn dyn_auto_sign_angle(&self) -> bool {
        false
    }
}

// ── 3. Ellipse Arc mode ───────────────────────────────────────────────────
//   The shape by the ends of its first axis or by its center, then the start
//   and the end angle.

enum ArcStep {
    /// The first end of the first axis.
    First,
    Second {
        first: DVec3,
    },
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
    rotating: bool,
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
            step: ArcStep::First,
            rotating: false,
            prev_pt: None,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }

    /// The angles count from the longer axis: from the first one, or from its
    /// counterclockwise perpendicular when the second is the longer.
    fn ask_angles(&mut self, center: DVec3, major: DVec3, ratio: f64) -> CmdResult {
        let (major, ratio) = if ratio > 1.0 {
            (self.plane.z.cross(major) * ratio, 1.0 / ratio)
        } else {
            (major, ratio)
        };
        self.rotating = false;
        self.step = ArcStep::StartAngle { center, major, ratio };
        CmdResult::NeedPoint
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
            ArcStep::First => {
                t!("ELLIPSE ARC  Specify first endpoint of major axis:").into_owned()
            }
            ArcStep::Second { .. } => {
                t!("ELLIPSE ARC  Specify second endpoint of major axis:").into_owned()
            }
            ArcStep::Center => t!("ELLIPSE ARC  Specify center:").into_owned(),
            ArcStep::MajorAxis { .. } => {
                t!("ELLIPSE ARC  Specify major axis endpoint:").into_owned()
            }
            ArcStep::MinorRatio { .. } if self.rotating => {
                t!("ELLIPSE ARC  Specify rotation around major axis:").into_owned()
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
            ArcStep::EndAngle { t_start, ratio, .. } => {
                let sa =
                    crate::entities::prompt_values::angle(angle_of_param(*t_start, *ratio));
                t!(
                    "ELLIPSE ARC  Specify end angle point or type an angle  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        match self.step {
            ArcStep::First => vec![crate::command::CmdOption::new("Center", "C")],
            ArcStep::MinorRatio { .. } if !self.rotating => rotation_option(),
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, ArcStep::First)
            || matches!(self.step, ArcStep::MinorRatio { .. }) && !self.rotating
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match &self.step {
            ArcStep::First => {
                self.step = ArcStep::Second { first: pt };
                CmdResult::NeedPoint
            }
            ArcStep::Second { first } => {
                let center = (*first + pt) * 0.5;
                // Towards the first pick: the angles count from there.
                let major = *first - center;
                if major.length() < 1e-9 {
                    return axis_error();
                }
                self.step = ArcStep::MinorRatio { center, major };
                CmdResult::NeedPoint
            }
            ArcStep::Center => {
                self.step = ArcStep::MajorAxis { center: pt };
                CmdResult::NeedPoint
            }
            ArcStep::MajorAxis { center } => {
                let center = *center;
                if center.distance(pt) < 1e-9 {
                    return axis_error();
                }
                self.step = ArcStep::MinorRatio {
                    center,
                    major: pt - center,
                };
                CmdResult::NeedPoint
            }
            ArcStep::MinorRatio { center, major } => {
                let (center, major) = (*center, *major);
                let ratio = match picked_second_axis(center, major, pt, self.rotating) {
                    Ok(ratio) => ratio,
                    Err(refusal) => return *refusal,
                };
                self.ask_angles(center, major, ratio)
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
        let typed_angle = |ratio: f64| {
            let angle = crate::entities::common::parse_typed_angle(text)?;
            angle.is_finite().then(|| param_of_angle(angle, ratio))
        };
        match &self.step {
            ArcStep::First => {
                if matches!(text.trim().to_uppercase().as_str(), "C" | "CENTER") {
                    self.step = ArcStep::Center;
                    return Some(CmdResult::NeedPoint);
                }
            }
            ArcStep::MinorRatio { center, major } => {
                let ratio = match typed_second_axis(text, *major, &mut self.rotating)? {
                    Ok(ratio) => ratio,
                    Err(refusal) => return Some(*refusal),
                };
                let (center, major) = (*center, *major);
                return Some(self.ask_angles(center, major, ratio));
            }
            ArcStep::StartAngle {
                center,
                major,
                ratio,
            } => {
                let t_start = typed_angle(*ratio)?;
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
                let t_end = typed_angle(*ratio)?;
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
            ArcStep::Second { first } => Some(line_wire(*first, pt)),
            ArcStep::MajorAxis { center } => Some(line_wire(*center, pt)),
            ArcStep::MinorRatio { center, major } => {
                let ratio = picked_second_axis(*center, *major, pt, self.rotating)
                    .ok()?
                    .max(0.001);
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
            ArcStep::First | ArcStep::Second { .. } | ArcStep::Center | ArcStep::MajorAxis { .. } => None,
            // Minor half-length, square to the major axis.
            ArcStep::MinorRatio { center, major } if self.rotating => Some(angle_spec(*center, *major)),
            ArcStep::MinorRatio { center, major } => Some(DynSpec {
                anchor: DynAnchor::Point(*center),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Perp,
                ref_point: Some(*center + *major),
            }),
            // Start / end sweep angles measured at the centre (the last point
            // is the previous pick, so anchor the angle arc at the centre).
            ArcStep::StartAngle { center, major, .. } | ArcStep::EndAngle { center, major, .. } => {
                Some(angle_spec(*center, *major))
            }
        }
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        match &self.step {
            ArcStep::MinorRatio { center, major } if self.rotating => {
                Some(major.angle_between(cursor - *center).to_degrees())
            }
            ArcStep::MinorRatio { center, major } => {
                Some(minor_ratio(*center, *major, cursor) * major.length())
            }
            // The ray's own angle, a circle's parameter.
            ArcStep::StartAngle { center, major, .. } | ArcStep::EndAngle { center, major, .. } => {
                Some(angle_from_point(*center, *major, 1.0, cursor, self.plane).to_degrees())
            }
            _ => None,
        }
    }
    // A typed angle counts from the axis, as at the command line.
    fn dyn_commit_as_text(&self) -> bool {
        self.rotating || matches!(self.step, ArcStep::StartAngle { .. } | ArcStep::EndAngle { .. })
    }
    fn dyn_auto_sign_angle(&self) -> bool {
        false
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
    (r_minor / r_major).max(1e-6)
}

/// The parameter of the point a ray at `angle` from the first axis meets, on
/// the same turn as the angle: a typed angle then gives the arc a click in
/// that direction gives.
fn param_of_angle(angle: f64, ratio: f64) -> f64 {
    let (sin, cos) = angle.sin_cos();
    angle + sin.atan2(cos * ratio) - sin.atan2(cos)
}

/// The angle from the first axis of the point at parameter `t`: the reverse
/// of [`param_of_angle`].
fn angle_of_param(t: f64, ratio: f64) -> f64 {
    let (sin, cos) = t.sin_cos();
    t + (sin * ratio).atan2(cos) - sin.atan2(cos)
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

    fn ellipse(result: Option<CmdResult>) -> Ellipse {
        match result {
            Some(CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Ellipse(e)))) => *e,
            _ => panic!("an ellipse"),
        }
    }

    fn at(e: &Ellipse, t: f64) -> DVec3 {
        let v = |v: Vector3| DVec3::new(v.x, v.y, v.z);
        let major = v(e.major_axis);
        v(e.center) + major * t.cos() + v(e.normal).cross(major) * e.minor_axis_ratio * t.sin()
    }

    /// The second axis may be the longer one: typed or picked it is drawn at
    /// its length, not cut to a circle.
    #[test]
    fn a_longer_second_axis_is_drawn_at_its_length() {
        crate::modules::draw::defaults::set_pellipse(false);
        let axis = |typed: bool| {
            let mut command = EllipseAxisCommand::new();
            command.on_point(DVec3::ZERO);
            command.on_point(DVec3::new(10.0, 0.0, 0.0));
            ellipse(if typed {
                command.on_text_input("20")
            } else {
                Some(command.on_point(DVec3::new(5.0, 20.0, 0.0)))
            })
        };
        let mut center = EllipseCommand::new();
        center.on_point(DVec3::new(5.0, 0.0, 0.0));
        center.on_point(DVec3::new(10.0, 0.0, 0.0));
        for e in [axis(true), axis(false), ellipse(center.on_text_input("20"))] {
            assert!((e.major_axis.y.abs() - 20.0).abs() < 1e-9 && e.major_axis.x.abs() < 1e-9);
            assert!((e.minor_axis_ratio - 0.25).abs() < 1e-9);
            assert!(e.is_full());
        }
    }

    /// The arc runs from the start to the end angle seen from the longer axis,
    /// and a typed angle is the direction of a click.
    #[test]
    fn an_elliptical_arc_keeps_its_ends_with_a_longer_second_axis() {
        crate::modules::draw::defaults::set_pellipse(false);
        for (half, x) in [("2", DVec3::X), ("20", DVec3::Y)] {
            let y = DVec3::Z.cross(x);
            let long = if half == "2" { 5.0 } else { 20.0 };
            let start = || {
                let mut command = EllipseArcCommand::new();
                command.on_text_input("C");
                command.on_point(DVec3::ZERO);
                command.on_point(DVec3::new(5.0, 0.0, 0.0));
                command.on_text_input(half);
                command
            };
            let mut typed = start();
            typed.on_text_input("0");
            let typed = ellipse(typed.on_text_input("45"));
            let mut picked = start();
            picked.on_point(x * 90.0);
            let picked = ellipse(Some(picked.on_point((x + y) * 70.0)));
            for e in [typed, picked] {
                assert!(e.minor_axis_ratio <= 1.0);
                assert!(at(&e, e.start_parameter).distance(x * long) < 1e-9);
                let end = at(&e, e.end_parameter);
                assert!((end.dot(x) - end.dot(y)).abs() < 1e-9 && end.dot(x) > 1.0, "{half}: {end}");
                let sweep = (e.end_parameter - e.start_parameter).rem_euclid(TAU);
                assert!(sweep < TAU / 4.0, "{half}: {sweep}");
            }
        }
    }

    /// The arc takes the ends of its first axis, or its center with C, and its
    /// angles count from the first pick or from the longer axis. The values are
    /// those AutoCAD 2024 gives (#6527).
    #[test]
    fn an_elliptical_arc_takes_the_ends_of_its_first_axis() {
        crate::modules::draw::defaults::set_pellipse(false);
        let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
        for (center, first, second, half, from, to) in [
            (false, p(100.0, 100.0), p(180.0, 160.0), "20", p(100.0, 100.0), p(152.0, 114.0)),
            (false, p(180.0, 160.0), p(100.0, 100.0), "20", p(180.0, 160.0), p(128.0, 146.0)),
            (true, p(140.0, 130.0), p(180.0, 160.0), "20", p(180.0, 160.0), p(128.0, 146.0)),
            (false, p(100.0, 300.0), p(180.0, 360.0), "75", p(185.0, 270.0), p(180.0, 360.0)),
        ] {
            let mut command = EllipseArcCommand::new();
            if center {
                command.on_text_input("C");
            }
            command.on_point(first);
            command.on_point(second);
            command.on_text_input(half);
            let middle = if center { first } else { (first + second) * 0.5 };
            // The box reads 0 on the way to the arc's start, 90 square to it.
            let read = |command: &EllipseArcCommand, at: DVec3| command.dynamic_input().unwrap().dyn_live_value(at).unwrap();
            assert!(read(&command, from).rem_euclid(359.9999999) < 1e-6);
            assert!((read(&command, middle + DVec3::Z.cross(from - middle)) - 90.0).abs() < 1e-6);
            command.on_text_input("0");
            let e = ellipse(command.on_text_input("90"));
            assert!(at(&e, e.start_parameter).distance(from) < 1e-9, "{first}");
            assert!(at(&e, e.end_parameter).distance(to) < 1e-9, "{first}");
        }
    }

    #[test]
    fn a_full_turn_typed_as_angles_stays_a_full_ellipse() {
        assert!((param_of_angle(TAU, 0.3) - TAU).abs() < 1e-12);
        assert!((param_of_angle(-TAU / 4.0, 0.3) + TAU / 4.0).abs() < 1e-12);
    }

    #[test]
    fn an_axis_without_a_length_is_refused() {
        let refused = |r: Option<CmdResult>| matches!(r, Some(CmdResult::ReportError(_)));
        let mut command = EllipseAxisCommand::new();
        command.on_point(DVec3::ZERO);
        assert!(refused(Some(command.on_point(DVec3::ZERO))));
        command.on_point(DVec3::new(10.0, 0.0, 0.0));
        for size in ["0", "-3"] {
            assert!(refused(command.on_text_input(size)), "{size}");
        }
    }

    /// Rotation gives the second axis as the angle a circle is turned about
    /// the first one: 60 degrees leaves half its width.
    #[test]
    fn rotation_sets_the_second_axis_from_an_angle() {
        let far = DVec3::new(10.0, 0.0, 0.0);
        for typed in [true, false] {
            let mut center = EllipseCommand::new();
            center.on_point(DVec3::ZERO);
            center.on_point(far);
            let mut axis = EllipseAxisCommand::new();
            axis.on_point(-far);
            axis.on_point(far);
            for command in [&mut center as &mut dyn CadCommand, &mut axis] {
                assert!(matches!(command.on_text_input("R"), Some(CmdResult::NeedPoint)));
                assert!(command.prompt().contains("rotation"), "{}", command.prompt());
                assert!(command.options().is_empty());
                assert!(matches!(command.on_text_input("90"), Some(CmdResult::ReportError(_))));
                let done = if typed {
                    command.on_text_input("60")
                } else {
                    Some(command.on_point(DVec3::new(1.0, 3.0_f64.sqrt(), 0.0)))
                };
                let e = ellipse(done);
                assert!((e.minor_axis_ratio - 0.5).abs() < 1e-12, "{}", e.minor_axis_ratio);
            }
        }
        let mut arc = EllipseArcCommand::new();
        arc.on_point(-far);
        arc.on_point(far);
        arc.on_text_input("R");
        arc.on_text_input("60");
        arc.on_text_input("0");
        let e = ellipse(arc.on_text_input("90"));
        assert!((e.minor_axis_ratio - 0.5).abs() < 1e-12);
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
