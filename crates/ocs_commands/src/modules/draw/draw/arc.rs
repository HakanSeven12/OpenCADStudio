#[cfg(test)]
use crate::command::PointStepDetails;
// Arc creation commands.

use crate::command::TangentInput;
use crate::t;
use document::types::Vector3;
use document::{Arc as CadArc, EntityType};
use ocs_geom::geom2d::{self, Curve as KernelCurve};

use super::apollonius::{self, Circle2D};
use crate::command::{
    CadCommand, CmdResult, PreviewTangentState, TangentObject, WorkingPlane,
};
use crate::modules::IconKind;
use crate::scene::model::wire_model::{TangentGeom, WireModel};
use glam::{DVec2, DVec3};
use crate::command::result::DocumentEdit;

mod tangent;

pub use self::tangent::*;

const TAU: f64 = std::f64::consts::TAU;

// ── Per-method SVG icons ───────────────────────────────────────────────────

const ICON_CSE: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_cse.svg"));
const ICON_3P: IconKind = IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_3p.svg"));
const ICON_SCE: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_sce.svg"));
const ICON_SCA: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_sca.svg"));
const ICON_SCL: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_scl.svg"));
const ICON_SEA: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_sea.svg"));
const ICON_SER: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_ser.svg"));
const ICON_SED: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_sed.svg"));
const ICON_CSA: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_csa.svg"));
const ICON_CSL: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_csl.svg"));
const ICON_CONT: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/arc/arc_cont.svg"));

// ── Dropdown metadata ──────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "ARC";

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    ("ARC_3P", "3-Point", ICON_3P),
    ("ARC_SCE", "Start, Center, End", ICON_SCE),
    ("ARC_SCA", "Start, Center, Angle", ICON_SCA),
    ("ARC_SCL", "Start, Center, Length", ICON_SCL),
    ("ARC_SEA", "Start, End, Angle", ICON_SEA),
    ("ARC_SED", "Start, End, Direction", ICON_SED),
    ("ARC_SER", "Start, End, Radius", ICON_SER),
    ("ARC_CSE", "Center, Start, End", ICON_CSE),
    ("ARC_CSA", "Center, Start, Angle", ICON_CSA),
    ("ARC_CSL", "Center, Start, Length", ICON_CSL),
    ("ARC_CONT", "Continue", ICON_CONT),
];

// ── Shared math helpers ────────────────────────────────────────────────────

/// Angle in radians from `center` to `pt`.
fn angle_xy(center: DVec3, pt: DVec3, plane: WorkingPlane) -> f64 {
    plane.angle(center, pt).unwrap_or(0.0)
}

fn arc_preview(
    center: DVec3,
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    plane: WorkingPlane,
) -> Option<WireModel> {
    let center_local = plane.to_local(center);
    let arc = geom2d::bounded_arc(
        [center_local.x, center_local.y],
        radius,
        start_angle,
        end_angle,
    )?;
    let points = KernelCurve::Arc(arc)
        .tessellate_angle(TAU / 64.0)
        .into_iter()
        .map(|point| {
            plane
                .to_world(DVec3::new(point[0], point[1], center_local.z))
                .to_array()
        })
        .collect();
    let mut wire = WireModel::solid_f64("rubber_band".into(), points, WireModel::CYAN, false);
    wire.tangent_geoms.push(TangentGeom::Arc {
        center: [center.x, center.y, center.z],
        axis_x: plane.x.to_array(),
        axis_y: plane.y.to_array(),
        radius: arc.radius,
        start_angle: arc.start_angle,
        end_angle: arc.end_angle,
    });
    Some(wire)
}

fn make_arc(
    center: DVec3,
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    plane: WorkingPlane,
) -> Option<EntityType> {
    let center = plane.to_local(center);
    let arc = geom2d::bounded_arc([center.x, center.y], radius, start_angle, end_angle)?;
    Some(plane.place_entity(EntityType::Arc(CadArc {
        center: Vector3::new(center.x, center.y, center.z),
        radius: arc.radius,
        start_angle: arc.start_angle,
        end_angle: arc.end_angle,
        ..Default::default()
    })))
}

fn arc_result(
    center: DVec3,
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    plane: WorkingPlane,
) -> CmdResult {
    make_arc(center, radius, start_angle, end_angle, plane)
        .map(|v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)))
        .unwrap_or(CmdResult::NeedPoint)
}

/// A value the arc cannot be built from ends the command, as the reference
/// does.
fn invalid() -> CmdResult {
    CmdResult::CancelWithMessage("*Invalid*".into())
}

pub(crate) fn line_wire(a: DVec3, b: DVec3) -> WireModel {
    WireModel::solid_f64(
        "rubber_band".into(),
        vec![[a.x, a.y, a.z], [b.x, b.y, b.z]],
        WireModel::CYAN,
        false,
    )
}

fn arc_through_points(
    a: DVec3,
    b: DVec3,
    c: DVec3,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let (a, b, c) = (plane.to_local(a), plane.to_local(b), plane.to_local(c));
    let arc = geom2d::arc_through_points([a.x, a.y], [b.x, b.y], [c.x, c.y])?;
    let center = plane.to_world(DVec3::new(arc.centre[0], arc.centre[1], a.z));
    Some((center, arc.radius, arc.start_angle, arc.end_angle))
}

/// Arc center+radius from two endpoints and a cursor (sagitta / bow-toward-cursor).
fn arc_from_sagitta(
    s: DVec3,
    e: DVec3,
    cursor: DVec3,
    flip_direction: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let (s, e, cursor) = (plane.to_local(s), plane.to_local(e), plane.to_local(cursor));
    let chord_vec = e - s;
    let chord_len = (chord_vec.x * chord_vec.x + chord_vec.y * chord_vec.y).sqrt();
    if chord_len < 1e-6 {
        return None;
    }
    let unit_chord = DVec3::new(chord_vec.x / chord_len, chord_vec.y / chord_len, 0.0);
    let perp = DVec3::new(-unit_chord.y, unit_chord.x, 0.0);
    let mid = (s + e) * 0.5;
    let h = (cursor - mid).dot(perp); // signed sagitta
    if h.abs() < 1e-3 {
        return None;
    }
    let sagitta = if flip_direction { -h } else { h };
    let arc = geom2d::arc_from_sagitta([s.x, s.y], [e.x, e.y], sagitta)?;
    let center = plane.to_world(DVec3::new(arc.centre[0], arc.centre[1], s.z));
    Some((center, arc.radius, arc.start_angle, arc.end_angle))
}

/// Builds an arc from endpoints and a signed angle.
fn arc_from_endpoints_angle(
    s: DVec3,
    e: DVec3,
    included: f64,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let (s, e) = (plane.to_local(s), plane.to_local(e));
    let arc = geom2d::arc_from_endpoints_angle([s.x, s.y], [e.x, e.y], included)?;
    let center = plane.to_world(DVec3::new(arc.centre[0], arc.centre[1], s.z));
    Some((center, arc.radius, arc.start_angle, arc.end_angle))
}

/// Arc center+radius from start, end, and a radius-magnitude point (dist = dist(pt, start)).
fn arc_from_se_radius(
    s: DVec3,
    e: DVec3,
    radius_pt: DVec3,
    clockwise: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let radius = plane.to_local(s).distance(plane.to_local(radius_pt));
    arc_from_endpoints_radius(s, e, radius, clockwise, plane)
}

fn arc_from_endpoints_radius(
    s: DVec3,
    e: DVec3,
    signed_radius: f64,
    clockwise: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let (s, e) = if clockwise { (e, s) } else { (s, e) };
    let (s, e) = (plane.to_local(s), plane.to_local(e));
    let arc = geom2d::arc_from_endpoints_radius([s.x, s.y], [e.x, e.y], signed_radius)?;
    let center = plane.to_world(DVec3::new(arc.centre[0], arc.centre[1], s.z));
    Some((center, arc.radius, arc.start_angle, arc.end_angle))
}

/// Builds an arc tangent to the preceding entity.
fn arc_continue(
    s: DVec3,
    t: DVec3,
    e: DVec3,
    flip: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    let (s, e) = (plane.to_local(s), plane.to_local(e));
    let tangent = plane.vector_to_local(t);
    let arc = geom2d::arc_from_start_tangent([s.x, s.y], [tangent.x, tangent.y], [e.x, e.y], flip)?;
    let center = plane.to_world(DVec3::new(arc.centre[0], arc.centre[1], s.z));
    Some((center, arc.radius, arc.start_angle, arc.end_angle))
}

/// Returns the last curve endpoint and outgoing tangent.
pub fn continue_anchor(entity: &EntityType, last: Option<DVec3>) -> Option<(DVec3, DVec3)> {
    if !matches!(
        entity,
        EntityType::Line(_)
            | EntityType::Arc(_)
            | EntityType::LwPolyline(_)
            | EntityType::Polyline2D(_)
    ) {
        return None;
    }
    let curve = crate::entities::curve::entity_curve(entity)?;
    let start = DVec3::from_array(curve.point_at(0.0));
    let end = DVec3::from_array(curve.point_at(1.0));
    let use_end = last.is_none_or(|point| point.distance(end) <= point.distance(start));
    let (point, tangent) = if use_end {
        (end, DVec3::from_array(curve.tangent_at(1.0)))
    } else {
        (start, -DVec3::from_array(curve.tangent_at(0.0)))
    };
    let tangent = tangent.normalize_or_zero();
    (tangent.length_squared() > 1.0e-12).then_some((point, tangent))
}

/// Compute end_angle from a chord-length pick (SCL / CSL semantics).
/// Positive length selects the minor arc; negative length selects the major.
fn end_angle_from_chord_len(start_angle: f64, chord: f64, r: f64) -> Option<f64> {
    geom2d::arc_sweep_from_chord(r, chord).map(|sweep| start_angle + sweep)
}

/// An input point or a fluid tangent snap constraint for arc construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArcPick {
    Point(DVec3),
    Tangent { target: TangentObject, hit: DVec3 },
}

impl ArcPick {
    pub fn point(&self) -> DVec3 {
        match *self {
            ArcPick::Point(pt) => pt,
            ArcPick::Tangent { hit, .. } => hit,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipseGeom {
    pub center: DVec3,
    pub major_axis: DVec3,
    pub normal: DVec3,
    pub minor_axis_ratio: f64,
}

impl EllipseGeom {
    pub fn new(center: DVec3, major_axis: DVec3, normal: DVec3, minor_axis_ratio: f64) -> Self {
        Self {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
        }
    }

    pub fn a(&self) -> f64 {
        self.major_axis.length()
    }

    pub fn b(&self) -> f64 {
        (self.a() * self.minor_axis_ratio).max(1e-9)
    }

    pub fn u_hat(&self) -> DVec3 {
        let a = self.a();
        if a > 1e-9 {
            self.major_axis / a
        } else {
            DVec3::X
        }
    }

    pub fn n_hat(&self) -> DVec3 {
        self.normal.normalize_or_zero()
    }

    pub fn v_hat(&self) -> DVec3 {
        self.n_hat().cross(self.u_hat()).normalize_or_zero()
    }

    pub fn param_at(&self, pt: DVec3) -> f64 {
        let d = pt - self.center;
        let u_proj = d.dot(self.u_hat());
        let v_proj = d.dot(self.v_hat());
        let a = self.a().max(1e-9);
        let b = self.b();
        (v_proj / b).atan2(u_proj / a)
    }

    pub fn point_at(&self, t: f64) -> DVec3 {
        self.center + self.u_hat() * (self.a() * t.cos()) + self.v_hat() * (self.b() * t.sin())
    }

    pub fn normal_at(&self, t: f64) -> DVec3 {
        let a = self.a();
        let b = self.b();
        (self.u_hat() * (b * t.cos()) + self.v_hat() * (a * t.sin())).normalize_or_zero()
    }

    pub fn osculating_circle_at(&self, t: f64) -> (DVec3, f64) {
        let a = self.a();
        let b = self.b();
        let pt = self.point_at(t);
        let n = self.normal_at(t);
        let num = (a * a * t.sin() * t.sin() + b * b * t.cos() * t.cos()).powf(1.5);
        let rho = (num / (a * b)).clamp(1e-3, 1e7);
        let osc_center = pt - n * rho;
        (osc_center, rho)
    }

    pub fn project_point(&self, pt: DVec3) -> DVec3 {
        let t = self.param_at(pt);
        self.point_at(t)
    }
}

fn fluid_anchor_point(pick: ArcPick, cursor: DVec3, plane: WorkingPlane) -> DVec3 {
    match pick {
        ArcPick::Point(pt) => pt,
        ArcPick::Tangent { target, hit } => match target {
            TangentObject::Circle { center, radius } => {
                let loc_center = plane.to_local(center);
                let loc_pt = plane.to_local(cursor);
                let d = (DVec2::new(loc_pt.x, loc_pt.y) - DVec2::new(loc_center.x, loc_center.y))
                    .length();
                if d > 1e-6 {
                    let dir = (DVec2::new(loc_pt.x, loc_pt.y)
                        - DVec2::new(loc_center.x, loc_center.y))
                    .normalize();
                    plane.to_world(DVec3::new(
                        loc_center.x + dir.x * radius,
                        loc_center.y + dir.y * radius,
                        loc_center.z,
                    ))
                } else {
                    hit
                }
            }
            TangentObject::Arc {
                center,
                axis_x,
                axis_y,
                radius,
                start_angle,
                end_angle,
            } => {
                let loc_center = plane.to_local(center);
                let loc_pt = plane.to_local(cursor);
                let d = (DVec2::new(loc_pt.x, loc_pt.y) - DVec2::new(loc_center.x, loc_center.y))
                    .length();
                if d > 1e-6 {
                    let dir = (DVec2::new(loc_pt.x, loc_pt.y)
                        - DVec2::new(loc_center.x, loc_center.y))
                    .normalize();
                    let cand = plane.to_world(DVec3::new(
                        loc_center.x + dir.x * radius,
                        loc_center.y + dir.y * radius,
                        loc_center.z,
                    ));
                    if target.contains_point(cand) {
                        cand
                    } else {
                        let u = axis_x.normalize_or_zero();
                        let v = axis_y.normalize_or_zero();
                        let p_start =
                            center + u * (radius * start_angle.cos()) + v * (radius * start_angle.sin());
                        let p_end =
                            center + u * (radius * end_angle.cos()) + v * (radius * end_angle.sin());
                        if p_start.distance_squared(cursor) <= p_end.distance_squared(cursor) {
                            p_start
                        } else {
                            p_end
                        }
                    }
                } else {
                    hit
                }
            }
            TangentObject::Ellipse {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
            } => {
                let ell = EllipseGeom::new(center, major_axis, normal, minor_axis_ratio);
                ell.project_point(cursor)
            }
            TangentObject::EllipseArc {
                center,
                major_axis,
                normal,
                minor_axis_ratio,
                start_param,
                end_param,
            } => {
                let ell = EllipseGeom::new(center, major_axis, normal, minor_axis_ratio);
                let cand = ell.project_point(cursor);
                if target.contains_point(cand) {
                    cand
                } else {
                    let p_start = ell.point_at(start_param);
                    let p_end = ell.point_at(end_param);
                    if p_start.distance_squared(cursor) <= p_end.distance_squared(cursor) {
                        p_start
                    } else {
                        p_end
                    }
                }
            }
            _ => hit,
        },
    }
}

// ── ARC by its centre: the state of commands 1, 3–5, 9 and 10 ────────────

/// What the last point of an arc with a known centre and start gives.
#[derive(Clone, Copy)]
enum Drag {
    /// The direction of the end from the centre.
    Direction,
    /// The chord length, as the distance from the start.
    Chord,
}

#[derive(Default)]
struct CentreArc {
    step: u8,
    s: DVec3,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl CentreArc {
    /// Start and centre are known.
    fn known(&mut self) -> CmdResult {
        self.r = self.c.distance(self.s);
        self.sa = angle_xy(self.c, self.s, self.plane);
        self.step = 2;
        CmdResult::NeedPoint
    }

    fn point_start_first(&mut self, pt: DVec3, drag: Drag) -> CmdResult {
        match self.step {
            0 => {
                self.s = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.c = pt;
                self.known()
            }
            _ => self.finish(pt, drag),
        }
    }

    fn point_centre_first(&mut self, pt: DVec3, drag: Drag) -> CmdResult {
        match self.step {
            0 => {
                self.c = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.s = pt;
                self.known()
            }
            _ => self.finish(pt, drag),
        }
    }

    fn end_angle(&self, pt: DVec3, drag: Drag) -> Option<f64> {
        match drag {
            Drag::Direction => Some(angle_xy(self.c, pt, self.plane)),
            Drag::Chord => end_angle_from_chord_len(self.sa, self.s.distance(pt), self.r),
        }
    }

    fn finish(&self, pt: DVec3, drag: Drag) -> CmdResult {
        match self.end_angle(pt, drag) {
            Some(ea) => self.arc_to(ea),
            None => CmdResult::NeedPoint,
        }
    }

    fn arc_to(&self, ea: f64) -> CmdResult {
        if self.cw {
            arc_result(self.c, self.r, ea, self.sa, self.plane)
        } else {
            arc_result(self.c, self.r, self.sa, ea, self.plane)
        }
    }

    /// The rubber band from the first point, then the arc.
    fn preview(&self, pt: DVec3, first: DVec3, drag: Drag) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(first, pt)),
            2 => {
                let ea = self.end_angle(pt, drag)?;
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
                }
            }
            _ => None,
        }
    }

    fn typed_span(&self, text: &str) -> Option<CmdResult> {
        if self.step == 2 {
            let mut span = crate::entities::common::parse_typed_angle(text)?;
            if self.cw {
                span = -span;
            }
            let ea = self.sa + span;
            return Some(if span < 0.0 {
                arc_result(self.c, self.r, ea, self.sa, self.plane)
            } else {
                arc_result(self.c, self.r, self.sa, ea, self.plane)
            });
        }
        None
    }

    fn typed_chord(&self, text: &str) -> Option<CmdResult> {
        if self.step != 2 {
            return None;
        }
        let chord = crate::entities::common::parse_typed_length(text)?;
        if chord == 0.0 {
            return crate::command::refuse_value("Value must be nonzero.");
        }
        Some(match end_angle_from_chord_len(self.sa, chord, self.r) {
            Some(ea) => self.arc_to(ea),
            None => invalid(),
        })
    }

    fn span_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Included angle (span) at the centre. Typed value is the span, handled
        // by typed_span; the box previews the live span via live_span.
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.c),
            fields: vec![DynFieldSpec::new(DynRole::Angle)],
            guide: DynGuide::ArcSweep,
            ref_point: Some(self.c + self.plane.x * self.sa.cos() + self.plane.y * self.sa.sin()),
        })
    }

    fn live_span(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| {
            crate::command::dyn_display_angle_deg(
                (angle_xy(self.c, cursor, self.plane) - self.sa) as f32,
            ) as f64
        })
    }

    fn chord_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Chord length from the start point (typed → typed_chord).
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Distance)],
            guide: DynGuide::ArcMeasure,
            ref_point: None,
        })
    }

    fn live_chord(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| self.s.distance(cursor))
    }
}

// ── Command 1: Center, Start, End ─────────────────────────────────────────

#[derive(Default)]
pub struct ArcCSECommand(CentreArc);

impl ArcCSECommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcCSECommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSE"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC  Specify center:").into_owned(),
            1 => t!("ARC  Specify start point:").into_owned(),
            _ => {
                let cx = crate::entities::prompt_values::length(self.0.c.x);
                let cy = crate::entities::prompt_values::length(self.0.c.y);
                let r = crate::entities::prompt_values::length(self.0.r);
                t!(
                    "ARC  Specify end point  [c=(%{cx},%{cy}) r=%{r}]:",
                    cx = cx,
                    cy = cy,
                    r = r
                )
                .into_owned()
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        // Alternate construction methods, offered only at the first (center)
        // step. Each keyword hands off to the dedicated variant command.
        if self.0.step == 0 {
            vec![
                CmdOption::new("SCE", "SCE"),
                CmdOption::new("SCA", "SCA"),
                CmdOption::new("SEA", "SEA"),
                CmdOption::new("SER", "SER"),
                CmdOption::new("CSA", "CSA"),
                CmdOption::new("3P", "3P"),
            ]
        } else {
            vec![]
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.0.step == 0
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_centre_first(pt, Drag::Direction)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // At the center step, keyword options switch construction method by
        // handing off to the dedicated variant command.
        if self.0.step == 0 {
            return match text.trim().to_uppercase().as_str() {
                "SCE" => Some(CmdResult::Dispatch("ARC_SCE".into())),
                "SCA" => Some(CmdResult::Dispatch("ARC_SCA".into())),
                "SEA" => Some(CmdResult::Dispatch("ARC_SEA".into())),
                "SER" => Some(CmdResult::Dispatch("ARC_SER".into())),
                "CSA" => Some(CmdResult::Dispatch("ARC_CSA".into())),
                "3P" => Some(CmdResult::Dispatch("ARC_3P".into())),
                _ => None,
            };
        }
        None
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.c, Drag::Direction)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }
}

impl crate::command::ModifierKeys for ArcCSECommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

// ── ARC: compatible prompt flow ───────────────────────────────────────────
//
// The plain ARC command follows the prompts of commercial solutions, so every keyword a user
// knows is there at the same step:
//   Specify start point of arc or [Center]
//   Specify second point of arc or [Center/End]
//   Specify end point of arc
//   … after Center: Specify end point of arc or [Angle/chord Length]
//   … after End:    Specify center point of arc or [Angle/Direction/Radius]
// Enter at the start prompt continues tangent from the last line/arc.
// Holding Ctrl flips the sweep direction where it is not fixed by the picks.

#[derive(Clone, Copy, Debug, PartialEq)]
enum ArcStep {
    Start,
    Second {
        s: ArcPick,
    },
    End3 {
        s: ArcPick,
        m: ArcPick,
    },
    CenterFirst,
    StartAfterCenter {
        c: DVec3,
    },
    CenterAfterStart {
        s: DVec3,
    },
    /// Start and centre known: end point [Angle / chord Length].
    EndSC {
        s: DVec3,
        c: DVec3,
    },
    AngleSC {
        s: DVec3,
        c: DVec3,
    },
    LengthSC {
        s: DVec3,
        c: DVec3,
    },
    EndAfterStart {
        s: DVec3,
    },
    /// Start and end known: centre point [Angle / Direction / Radius].
    CenterSE {
        s: DVec3,
        e: DVec3,
    },
    AngleSE {
        s: DVec3,
        e: DVec3,
    },
    DirectionSE {
        s: DVec3,
        e: DVec3,
    },
    RadiusSE {
        s: DVec3,
        e: DVec3,
    },
}

pub struct ArcCommand {
    step: ArcStep,
    cw: bool,
    plane: WorkingPlane,
    /// Last pointer position at the end step: a typed arc length runs from
    /// the start point towards it.
    cursor: Option<DVec3>,
    /// Tangent preview status for the latest live preview arc.
    preview_tangent: PreviewTangentState,
}

impl Default for ArcCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcCommand {
    pub fn new() -> Self {
        Self {
            step: ArcStep::Start,
            cw: false,
            plane: WorkingPlane::default(),
            cursor: None,
            preview_tangent: PreviewTangentState::Unresolved,
        }
    }

    /// Arc about `c` from `s` towards the direction of `e` (Ctrl flips).
    fn sc_end(&self, s: DVec3, c: DVec3, e: DVec3) -> Option<(DVec3, f64, f64, f64)> {
        let r = c.distance(s);
        if r < 1e-9 {
            return None;
        }
        let sa = angle_xy(c, s, self.plane);
        let ea = angle_xy(c, e, self.plane);
        Some(if self.cw {
            (c, r, ea, sa)
        } else {
            (c, r, sa, ea)
        })
    }

    /// Arc about `c` from `s` sweeping the signed `span` (radians, CCW > 0).
    fn sc_angle(&self, s: DVec3, c: DVec3, span: f64) -> Option<(DVec3, f64, f64, f64)> {
        let r = c.distance(s);
        if r < 1e-9 || span.abs() < 1e-9 {
            return None;
        }
        let sa = angle_xy(c, s, self.plane);
        let ea = sa + span;
        Some(if span < 0.0 {
            (c, r, ea, sa)
        } else {
            (c, r, sa, ea)
        })
    }

    /// Arc about `c` from `s` with chord `len` (Ctrl flips).
    fn sc_length(&self, s: DVec3, c: DVec3, len: f64) -> Option<(DVec3, f64, f64, f64)> {
        let r = c.distance(s);
        if r < 1e-9 || len == 0.0 {
            return None;
        }
        let sa = angle_xy(c, s, self.plane);
        let ea = end_angle_from_chord_len(sa, len, r)?;
        Some(if self.cw {
            (c, r, ea, sa)
        } else {
            (c, r, sa, ea)
        })
    }

    /// Arc about `c` from `s` whose length along the circle is `len`, running
    /// towards the side of the start point the pointer is on.
    fn sc_arc_length(&self, s: DVec3, c: DVec3, len: f64) -> Option<(DVec3, f64, f64, f64)> {
        let r = c.distance(s);
        if r < 1e-9 || len <= 0.0 || len >= TAU * r {
            return None;
        }
        let toward = self.cursor.map(|cursor| {
            (angle_xy(c, cursor, self.plane) - angle_xy(c, s, self.plane)).rem_euclid(TAU)
        });
        let ccw = match toward {
            Some(span) if span > 1e-9 => span <= std::f64::consts::PI,
            _ => !self.cw,
        };
        let span = len / r;
        self.sc_angle(s, c, if ccw { span } else { -span })
    }

    /// Sweep from `s` to the cursor about `c`, going the way Ctrl says.
    fn cursor_span(&self, s: DVec3, c: DVec3, cursor: DVec3) -> f64 {
        let span = (angle_xy(c, cursor, self.plane) - angle_xy(c, s, self.plane)).rem_euclid(TAU);
        if self.cw {
            span - TAU
        } else {
            span
        }
    }

    fn typed_number(text: &str) -> Option<f64> {
        crate::entities::common::parse_typed_length(text.trim())
    }

    fn typed_angle(text: &str) -> Option<f64> {
        crate::entities::common::parse_typed_angle(text.trim())
    }

    /// The arc of a typed value; a value that gives none (a radius shorter
    /// than half the chord) is refused.
    fn commit_typed(&self, arc: Option<(DVec3, f64, f64, f64)>) -> CmdResult {
        arc.map_or_else(invalid, |arc| self.commit(Some(arc)))
    }

    fn commit(&self, arc: Option<(DVec3, f64, f64, f64)>) -> CmdResult {
        match arc {
            Some((c, r, sa, ea)) => arc_result(c, r, sa, ea, self.plane),
            None => CmdResult::NeedPoint,
        }
    }

    fn preview(
        &self,
        arc: Option<(DVec3, f64, f64, f64)>,
        fallback: WireModel,
    ) -> Option<WireModel> {
        match arc {
            Some((c, r, sa, ea)) => arc_preview(c, r, sa, ea, self.plane).or(Some(fallback)),
            None => Some(fallback),
        }
    }
}

impl CadCommand for ArcCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC"
    }

    fn prompt(&self) -> String {
        match self.step {
            ArcStep::Start => t!("ARC  Specify start point of arc:"),
            ArcStep::Second { .. } => t!("ARC  Specify second point of arc:"),
            ArcStep::End3 { .. } | ArcStep::EndAfterStart { .. } => {
                t!("ARC  Specify end point of arc:")
            }
            ArcStep::EndSC { .. } => {
                t!("ARC  Specify end point of arc (hold Ctrl to switch direction):")
            }
            ArcStep::CenterFirst | ArcStep::CenterAfterStart { .. } => {
                t!("ARC  Specify center point of arc:")
            }
            ArcStep::CenterSE { .. } => {
                t!("ARC  Specify center point of arc (hold Ctrl to switch direction):")
            }
            ArcStep::StartAfterCenter { .. } => t!("ARC  Specify start point of arc:"),
            ArcStep::AngleSC { .. } | ArcStep::AngleSE { .. } => t!("ARC  Specify included angle (hold Ctrl to switch direction):"),
            ArcStep::LengthSC { .. } => t!("ARC  Specify length of chord (hold Ctrl to switch direction):"),
            ArcStep::DirectionSE { .. } => {
                t!("ARC  Specify tangent direction for the start point of arc (hold Ctrl to switch direction):")
            }
            ArcStep::RadiusSE { .. } => t!("ARC  Specify radius of arc (hold Ctrl to switch direction):"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            ArcStep::Start => vec![CmdOption::new("Center", "C")],
            ArcStep::Second { .. } => {
                vec![CmdOption::new("Center", "C"), CmdOption::new("End", "E")]
            }
            ArcStep::EndSC { .. } => vec![
                CmdOption::new("Angle", "A"),
                CmdOption::new("chord Length", "L"),
            ],
            ArcStep::CenterSE { .. } => vec![
                CmdOption::new("Angle", "A"),
                CmdOption::new("Direction", "D"),
                CmdOption::new("Radius", "R"),
            ],
            _ => Vec::new(),
        }
    }

    fn wants_text_input(&self) -> bool {
        !matches!(
            self.step,
            ArcStep::End3 { .. }
                | ArcStep::CenterFirst
                | ArcStep::StartAfterCenter { .. }
                | ArcStep::CenterAfterStart { .. }
                | ArcStep::EndAfterStart { .. }
        )
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(
            self.step,
            ArcStep::Start
                | ArcStep::Second { .. }
                | ArcStep::EndSC { .. }
                | ArcStep::CenterSE { .. }
        )
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.tangent_input_mut().and_then(|c| c.on_point_with_tangent(pt, None))
            .unwrap_or(CmdResult::NeedPoint)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        // A coordinate typed at an angle, length, direction or radius prompt
        // is a point, read like a pick: the comma is never a decimal mark.
        if crate::entities::coord_parse::parse_coord(text).is_some() {
            return None;
        }
        let upper = text.trim().to_uppercase();
        match self.step {
            ArcStep::Start => match upper.as_str() {
                "C" | "CE" | "CENTER" | "CENTRE" => {
                    self.step = ArcStep::CenterFirst;
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            ArcStep::Second { s } => match upper.as_str() {
                "C" | "CE" | "CENTER" | "CENTRE" => {
                    self.step = ArcStep::CenterAfterStart { s: s.point() };
                    Some(CmdResult::NeedPoint)
                }
                "E" | "END" => {
                    self.step = ArcStep::EndAfterStart { s: s.point() };
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            ArcStep::EndSC { s, c } => match upper.as_str() {
                "A" | "ANGLE" => {
                    self.step = ArcStep::AngleSC { s, c };
                    Some(CmdResult::NeedPoint)
                }
                "L" | "LENGTH" => {
                    self.step = ArcStep::LengthSC { s, c };
                    Some(CmdResult::NeedPoint)
                }
                // A bare number is the arc's length along the circle (#1408).
                _ => {
                    let len = Self::typed_number(text)?;
                    Some(self.commit(self.sc_arc_length(s, c, len)))
                }
            },
            ArcStep::CenterSE { s, e } => match upper.as_str() {
                "A" | "ANGLE" => {
                    self.step = ArcStep::AngleSE { s, e };
                    Some(CmdResult::NeedPoint)
                }
                "D" | "DIRECTION" => {
                    self.step = ArcStep::DirectionSE { s, e };
                    Some(CmdResult::NeedPoint)
                }
                "R" | "RADIUS" => {
                    self.step = ArcStep::RadiusSE { s, e };
                    Some(CmdResult::NeedPoint)
                }
                _ => None,
            },
            ArcStep::AngleSC { s, c } => {
                let mut span = Self::typed_angle(text)?;
                if self.cw {
                    span = -span;
                }
                // A typed included angle counts whole turns off (400 = 40);
                // a whole number of turns sweeps nothing.
                let turns = span.abs() % TAU;
                if turns < 1e-9 || TAU - turns < 1e-9 {
                    return Some(invalid());
                }
                Some(self.commit(self.sc_angle(s, c, turns.copysign(span))))
            }
            ArcStep::LengthSC { s, c } => {
                let len = Self::typed_number(text)?;
                if len == 0.0 {
                    return Some(CmdResult::ReportError(
                        t!("Value must be nonzero.").into_owned(),
                    ));
                }
                if len.abs() > 2.0 * c.distance(s) {
                    return Some(invalid());
                }
                Some(self.commit(self.sc_length(s, c, len)))
            }
            ArcStep::AngleSE { s, e } => {
                let mut included = Self::typed_angle(text)?;
                if self.cw {
                    included = -included;
                }
                // As at the Start-Center angle: whole turns count off, and
                // a whole number of them spans nothing.
                let turns = included.abs() % TAU;
                if turns < 1e-9 || TAU - turns < 1e-9 {
                    return Some(invalid());
                }
                let included = turns.copysign(included);
                Some(self.commit_typed(arc_from_endpoints_angle(s, e, included, self.plane)))
            }
            ArcStep::DirectionSE { s, e } => {
                let angle = Self::typed_angle(text)?;
                let tangent = self.plane.x * angle.cos() + self.plane.y * angle.sin();
                Some(self.commit_typed(arc_continue(s, tangent, e, self.cw, self.plane)))
            }
            ArcStep::RadiusSE { s, e } => {
                let r = Self::typed_number(text)?;
                Some(self.commit_typed(arc_from_endpoints_radius(s, e, r, self.cw, self.plane)))
            }
            _ => None,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Enter at the start prompt: continue tangent from the last
            // line or arc, as commercial solutions do.
            ArcStep::Start => CmdResult::Dispatch("ARC_CONT".into()),
            _ => CmdResult::Cancel,
        }
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.on_preview_wires_with_tangent(pt, None)
            .into_iter()
            .next()
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn tangent_input(&self) -> Option<&dyn crate::command::TangentInput> {
        Some(self)
    }

    fn tangent_input_mut(&mut self) -> Option<&mut dyn crate::command::TangentInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

// These inputs are measured from the start or centre, which is not
// necessarily the last pick. Use the same base for ORTHO and for the guide.
impl crate::command::CursorConstraint for ArcCommand {
    fn cursor_plane(&self) -> Option<(DVec3, DVec3)> {
        Some((self.plane.x.cross(self.plane.y), self.drafting_base()?))
    }

    fn drafting_base(&self) -> Option<DVec3> {
        match self.step {
            ArcStep::DirectionSE { s, .. } | ArcStep::RadiusSE { s, .. }
            | ArcStep::LengthSC { s, .. } => Some(s),
            ArcStep::AngleSC { c, .. } => Some(c),
            _ => None,
        }
    }
}

macro_rules! arc_measurement_plane {
    ($cmd:ty, $anchor:ident $(, $inner:tt)?) => {
        impl crate::command::CursorConstraint for $cmd {
            fn cursor_plane(&self) -> Option<(DVec3, DVec3)> {
                let plane = self$(.$inner)?.plane;
                Some((plane.x.cross(plane.y), self.drafting_base()?))
            }

            fn drafting_base(&self) -> Option<DVec3> {
                (self$(.$inner)?.step == 2).then_some(self$(.$inner)?.$anchor)
            }
        }
    };
}

arc_measurement_plane!(ArcSEDCommand, s);
arc_measurement_plane!(ArcSERCommand, s);
arc_measurement_plane!(ArcSCLCommand, s, 0);
arc_measurement_plane!(ArcCSLCommand, s, 0);
arc_measurement_plane!(ArcSCACommand, c, 0);
arc_measurement_plane!(ArcCSACommand, c, 0);

impl crate::command::ModifierKeys for ArcCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

impl crate::command::TangentInput for ArcCommand {
    fn tangent_to_lines(&self) -> bool {
        matches!(
            self.step,
            ArcStep::Start | ArcStep::Second { .. } | ArcStep::End3 { .. }
        )
    }
    fn preview_tangent_state(&self) -> PreviewTangentState {
        self.preview_tangent
    }
    fn on_point_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Option<CmdResult> {
        let pick = match tangent {
            Some(target) => ArcPick::Tangent { target, hit: pt },
            None => ArcPick::Point(pt),
        };
        match self.step {
            ArcStep::Start => {
                self.step = ArcStep::Second { s: pick };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::Second { s } => {
                self.step = ArcStep::End3 { s, m: pick };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::End3 { s, m } => match solve_arc_3_inputs(s, m, pick, self.plane) {
                Some((c, r, sa, ea)) => Some(arc_result(c, r, sa, ea, self.plane)),
                None if tangent.is_some() => None,
                None => Some(CmdResult::NeedPoint),
            },
            ArcStep::CenterFirst => {
                self.step = ArcStep::StartAfterCenter { c: pt };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::StartAfterCenter { c } => {
                self.step = ArcStep::EndSC { s: pt, c };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::CenterAfterStart { s } => {
                self.step = ArcStep::EndSC { s, c: pt };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::EndSC { c, .. } if c.distance(pt) < 1e-9 => Some(invalid()),
            ArcStep::EndSC { s, c } => Some(self.commit(self.sc_end(s, c, pt))),
            // At a typed prompt a pick reads as commercial solutions do: the cursor's
            // direction from the centre (angle) or its distance (length,
            // radius), the cursor itself for a direction / sagitta.
            ArcStep::AngleSC { s, c } => {
                let span = self.cursor_span(s, c, pt);
                Some(self.commit(self.sc_angle(s, c, span)))
            }
            ArcStep::LengthSC { s, c } => Some(self.commit(self.sc_length(s, c, s.distance(pt)))),
            ArcStep::EndAfterStart { s } => {
                self.step = ArcStep::CenterSE { s, e: pt };
                Some(CmdResult::NeedPoint)
            }
            ArcStep::CenterSE { s, e } => Some(self.commit(self.sc_end(s, pt, e))),
            ArcStep::AngleSE { s, e } => {
                Some(self.commit(arc_from_sagitta(s, e, pt, self.cw, self.plane)))
            }
            ArcStep::DirectionSE { s, e } => {
                Some(self.commit(arc_continue(s, pt - s, e, self.cw, self.plane)))
            }
            ArcStep::RadiusSE { s, e } => {
                Some(self.commit(arc_from_se_radius(s, e, pt, self.cw, self.plane)))
            }
        }
    }
    fn on_preview_wires_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Vec<WireModel> {
        self.preview_tangent = PreviewTangentState::Unresolved;
        match self.step {
            ArcStep::Start | ArcStep::CenterFirst => Vec::new(),
            ArcStep::Second { s } => {
                let start = fluid_anchor_point(s, pt, self.plane);
                vec![line_wire(start, pt)]
            }
            ArcStep::EndAfterStart { s } | ArcStep::CenterAfterStart { s } => {
                vec![line_wire(s, pt)]
            }
            ArcStep::StartAfterCenter { c } => vec![line_wire(c, pt)],
            ArcStep::End3 { s, m } => {
                let p3 = match tangent {
                    Some(target) => ArcPick::Tangent { target, hit: pt },
                    None => ArcPick::Point(pt),
                };
                let fallback = WireModel::solid_f64(
                    "rubber_band".into(),
                    vec![
                        [s.point().x, s.point().y, s.point().z],
                        [m.point().x, m.point().y, m.point().z],
                        [pt.x, pt.y, pt.z],
                    ],
                    WireModel::CYAN,
                    false,
                );
                let arc = match solve_arc_3_inputs_with_end(s, m, p3, self.plane) {
                    Some((arc, end_pt)) => {
                        if let Some(ep) = end_pt {
                            self.preview_tangent = PreviewTangentState::Contact(ep);
                        }
                        Some(arc)
                    }
                    None if tangent.is_some() => {
                        self.preview_tangent = PreviewTangentState::Rejected;
                        solve_arc_3_inputs(s, m, ArcPick::Point(pt), self.plane)
                    }
                    None => None,
                };
                self.preview(arc, fallback).into_iter().collect()
            }
            ArcStep::EndSC { s, c } => {
                self.cursor = Some(pt);
                self.preview(self.sc_end(s, c, pt), line_wire(c, pt))
                    .into_iter()
                    .collect()
            }
            ArcStep::AngleSC { s, c } => {
                let span = self.cursor_span(s, c, pt);
                self.preview(self.sc_angle(s, c, span), line_wire(c, pt))
                    .into_iter()
                    .collect()
            }
            ArcStep::LengthSC { s, c } => self
                .preview(self.sc_length(s, c, s.distance(pt)), line_wire(s, pt))
                .into_iter()
                .collect(),
            ArcStep::CenterSE { s, e } => self
                .preview(self.sc_end(s, pt, e), line_wire(s, e))
                .into_iter()
                .collect(),
            ArcStep::AngleSE { s, e } => self
                .preview(
                    arc_from_sagitta(s, e, pt, self.cw, self.plane),
                    line_wire(s, e),
                )
                .into_iter()
                .collect(),
            ArcStep::DirectionSE { s, e } => self
                .preview(
                    arc_continue(s, pt - s, e, self.cw, self.plane),
                    line_wire(s, e),
                )
                .into_iter()
                .collect(),
            ArcStep::RadiusSE { s, e } => self
                .preview(
                    arc_from_se_radius(s, e, pt, self.cw, self.plane),
                    line_wire(s, e),
                )
                .into_iter()
                .collect(),
        }
    }
}

impl crate::command::DynamicInput for ArcCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        use crate::command::DynField;
        match self.step {
            ArcStep::AngleSC { .. } | ArcStep::AngleSE { .. } | ArcStep::DirectionSE { .. } => {
                DynField::Angle
            }
            ArcStep::LengthSC { .. } | ArcStep::RadiusSE { .. } => DynField::Distance,
            _ => DynField::Point,
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        match self.step {
            ArcStep::AngleSC { s, c } => Some(DynSpec {
                anchor: DynAnchor::Point(c),
                fields: vec![DynFieldSpec::new(DynRole::Angle)],
                guide: DynGuide::ArcSweep,
                ref_point: Some(s),
            }),
            ArcStep::LengthSC { s, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(s),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::ArcMeasure,
                ref_point: None,
            }),
            ArcStep::AngleSE { s, e } => Some(DynSpec {
                anchor: DynAnchor::Point((s + e) * 0.5),
                fields: vec![DynFieldSpec::new(DynRole::Angle)],
                guide: DynGuide::None,
                ref_point: Some(s),
            }),
            ArcStep::DirectionSE { s, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(s),
                fields: vec![DynFieldSpec::new(DynRole::Angle)],
                guide: DynGuide::ArcDirection,
                ref_point: Some(s + self.plane.x),
            }),
            ArcStep::RadiusSE { s, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(s),
                fields: vec![DynFieldSpec::new(DynRole::Radius)],
                guide: DynGuide::ArcMeasure,
                ref_point: None,
            }),
            _ => None,
        }
    }
    fn dyn_commit_as_text(&self) -> bool {
        matches!(
            self.step,
            ArcStep::AngleSC { .. }
                | ArcStep::LengthSC { .. }
                | ArcStep::AngleSE { .. }
                | ArcStep::DirectionSE { .. }
                | ArcStep::RadiusSE { .. }
        )
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        match self.step {
            ArcStep::AngleSC { s, c } => Some(crate::command::dyn_display_angle_deg(
                (angle_xy(c, cursor, self.plane) - angle_xy(c, s, self.plane)) as f32,
            ) as f64),
            ArcStep::LengthSC { s, .. } => Some(s.distance(cursor)),
            ArcStep::RadiusSE { s, e } => {
                arc_from_se_radius(s, e, cursor, self.cw, self.plane).map(|(_, r, _, _)| r)
            }
            _ => None,
        }
    }
}

// ── Command 2: 3-Point  (ARC_3P) ──────────────────────────────────────────

pub struct Arc3PCommand {
    picks: Vec<ArcPick>,
    plane: WorkingPlane,
    preview_tangent: PreviewTangentState,
}

impl Default for Arc3PCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl Arc3PCommand {
    pub fn new() -> Self {
        Self {
            picks: Vec::new(),
            plane: WorkingPlane::default(),
            preview_tangent: PreviewTangentState::Unresolved,
        }
    }
}

impl CadCommand for Arc3PCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_3P"
    }
    fn prompt(&self) -> String {
        match self.picks.len() {
            0 => t!("ARC 3P  Specify start point:").into_owned(),
            1 => t!("ARC 3P  Specify second point on arc:").into_owned(),
            _ => t!("ARC 3P  Specify end point:").into_owned(),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.tangent_input_mut().and_then(|c| c.on_point_with_tangent(pt, None))
            .unwrap_or(CmdResult::NeedPoint)
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.picks.is_empty() {
            CmdResult::Dispatch("ARC_CONT".into())
        } else {
            CmdResult::Cancel
        }
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.on_preview_wires_with_tangent(pt, None)
            .into_iter()
            .next()
    }

    fn tangent_input(&self) -> Option<&dyn crate::command::TangentInput> {
        Some(self)
    }

    fn tangent_input_mut(&mut self) -> Option<&mut dyn crate::command::TangentInput> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for Arc3PCommand {
    fn resolved_anchor(&self) -> Option<DVec3> {
        self.picks.last().map(|p| p.point())
    }
}

impl crate::command::TangentInput for Arc3PCommand {
    fn tangent_to_lines(&self) -> bool {
        true
    }
    fn preview_tangent_state(&self) -> PreviewTangentState {
        self.preview_tangent
    }
    fn on_point_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Option<CmdResult> {
        let pick = match tangent {
            Some(target) => ArcPick::Tangent { target, hit: pt },
            None => ArcPick::Point(pt),
        };
        self.picks.push(pick);
        if self.picks.len() < 3 {
            return Some(CmdResult::NeedPoint);
        }
        let (p1, p2, p3) = (self.picks[0], self.picks[1], self.picks[2]);
        match solve_arc_3_inputs(p1, p2, p3, self.plane) {
            None => {
                self.picks.pop();
                if tangent.is_some() {
                    None
                } else {
                    Some(CmdResult::NeedPoint)
                }
            } // collinear or no solution — retry
            Some((center, radius, start, end)) => {
                Some(arc_result(center, radius, start, end, self.plane))
            }
        }
    }
    fn on_preview_wires_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Vec<WireModel> {
        self.preview_tangent = PreviewTangentState::Unresolved;
        match self.picks.len() {
            0 => Vec::new(),
            1 => {
                let start = fluid_anchor_point(self.picks[0], pt, self.plane);
                vec![line_wire(start, pt)]
            }
            _ => {
                let (p1, p2) = (self.picks[0], self.picks[1]);
                let p3 = match tangent {
                    Some(target) => ArcPick::Tangent { target, hit: pt },
                    None => ArcPick::Point(pt),
                };
                let arc = match solve_arc_3_inputs_with_end(p1, p2, p3, self.plane) {
                    Some((arc, end_pt)) => {
                        if let Some(ep) = end_pt {
                            self.preview_tangent = PreviewTangentState::Contact(ep);
                        }
                        Some(arc)
                    }
                    None if tangent.is_some() => {
                        self.preview_tangent = PreviewTangentState::Rejected;
                        solve_arc_3_inputs(p1, p2, ArcPick::Point(pt), self.plane)
                    }
                    None => None,
                };
                if let Some((center, radius, start, end)) = arc {
                    arc_preview(center, radius, start, end, self.plane)
                        .into_iter()
                        .collect()
                } else {
                    vec![WireModel::solid_f64(
                        "rubber_band".into(),
                        vec![
                            [p1.point().x, p1.point().y, p1.point().z],
                            [p2.point().x, p2.point().y, p2.point().z],
                            [pt.x, pt.y, pt.z],
                        ],
                        WireModel::CYAN,
                        false,
                    )]
                }
            }
        }
    }
}

// ── Command 3: Start, Center, End  (ARC_SCE) ──────────────────────────────

#[derive(Default)]
pub struct ArcSCECommand(CentreArc);

impl ArcSCECommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcSCECommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCE"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC SCE  Specify start point:").into_owned(),
            1 => t!("ARC SCE  Specify center:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.0.r);
                t!("ARC SCE  Specify end point  [r=%{r}]:", r = r).into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_start_first(pt, Drag::Direction)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.s, Drag::Direction)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }
}

impl crate::command::ModifierKeys for ArcSCECommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

// ── Command 4: Start, Center, Angle  (ARC_SCA) ────────────────────────────
// Interactive: cursor direction from center defines span.  Typing: degrees of span.

#[derive(Default)]
pub struct ArcSCACommand(CentreArc);

impl ArcSCACommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcSCACommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCA"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC SCA  Specify start point:").into_owned(),
            1 => t!("ARC SCA  Specify center:").into_owned(),
            _ => {
                let sa = crate::entities::prompt_values::direction(self.0.sa);
                t!(
                    "ARC SCA  Click end direction or type arc span  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_start_first(pt, Drag::Direction)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.0.typed_span(text)
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.s, Drag::Direction)
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcSCACommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSCACommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        self.0.span_spec()
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.0.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        self.0.live_span(cursor)
    }
}

// ── Command 5: Start, Center, Length  (ARC_SCL) ───────────────────────────
// "Length" = chord length from start to end of arc.
// Interactive: cursor distance from start_pt drives the chord length.

#[derive(Default)]
pub struct ArcSCLCommand(CentreArc);

impl ArcSCLCommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcSCLCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCL"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC SCL  Specify start point:").into_owned(),
            1 => t!("ARC SCL  Specify center:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.0.r);
                t!(
                    "ARC SCL  Click chord end or type chord length  [r=%{r}]:",
                    r = r
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_start_first(pt, Drag::Chord)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.0.typed_chord(text)
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.s, Drag::Chord)
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcSCLCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSCLCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        self.0.chord_spec()
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.0.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        self.0.live_chord(cursor)
    }
}

// ── Command 6: Start, End, Angle  (ARC_SEA) ───────────────────────────────
// Interactive: cursor distance from chord defines sagitta → arc shape.

pub struct ArcSEACommand {
    step: u8,
    s: DVec3,
    e: DVec3,
    ctrl: bool,
    plane: WorkingPlane,
}

impl Default for ArcSEACommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSEACommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            e: DVec3::ZERO,
            ctrl: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSEACommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SEA"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SEA  Specify start point:").into_owned(),
            1 => t!("ARC SEA  Specify end point:").into_owned(),
            _ => t!("ARC SEA  Specify angle (move cursor perpendicular to chord):").into_owned(),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.s = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.e = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => match arc_from_sagitta(self.s, self.e, pt, self.ctrl, self.plane) {
                Some((center, radius, sa, ea)) => arc_result(center, radius, sa, ea, self.plane),
                None => CmdResult::NeedPoint,
            },
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.step != 2 {
            return None;
        }
        let mut included = crate::entities::common::parse_typed_angle(text)?;
        if self.ctrl {
            included = -included;
        }
        let Some((center, radius, sa, ea)) =
            arc_from_endpoints_angle(self.s, self.e, included, self.plane)
        else {
            return Some(invalid());
        };
        Some(arc_result(center, radius, sa, ea, self.plane))
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                if let Some((center, radius, sa, ea)) =
                    arc_from_sagitta(self.s, self.e, pt, self.ctrl, self.plane)
                {
                    arc_preview(center, radius, sa, ea, self.plane)
                } else {
                    Some(line_wire(self.s, self.e))
                }
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }
}

impl crate::command::ModifierKeys for ArcSEACommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSEACommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point((self.s + self.e) * 0.5),
            fields: vec![DynFieldSpec::new(DynRole::Angle)],
            guide: DynGuide::None,
            ref_point: Some(self.s),
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
}

// ── Command 7: Start, End, Radius  (ARC_SER) ──────────────────────────────
// Interactive: radius = distance(cursor, start_point).

pub struct ArcSERCommand {
    step: u8,
    s: DVec3,
    e: DVec3,
    ctrl: bool,
    plane: WorkingPlane,
}

impl Default for ArcSERCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSERCommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            e: DVec3::ZERO,
            ctrl: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSERCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SER"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SER  Specify start point:").into_owned(),
            1 => t!("ARC SER  Specify end point:").into_owned(),
            _ => t!("ARC SER  Click radius point or type radius value:").into_owned(),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.s = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.e = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => match arc_from_se_radius(self.s, self.e, pt, self.ctrl, self.plane) {
                Some((center, radius, sa, ea)) => arc_result(center, radius, sa, ea, self.plane),
                None => CmdResult::NeedPoint,
            },
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.step == 2 {
            let r = crate::entities::common::parse_typed_length(text)?;
            let Some((center, radius, sa, ea)) =
                arc_from_endpoints_radius(self.s, self.e, r, self.ctrl, self.plane)
            else {
                return Some(invalid());
            };
            return Some(arc_result(center, radius, sa, ea, self.plane));
        }
        None
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                if let Some((center, radius, sa, ea)) =
                    arc_from_se_radius(self.s, self.e, pt, self.ctrl, self.plane)
                {
                    arc_preview(center, radius, sa, ea, self.plane)
                } else {
                    Some(line_wire(self.s, self.e))
                }
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcSERCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSERCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // The cursor distance from the start supplies the radius.
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Radius)],
            guide: DynGuide::ArcMeasure,
            ref_point: None,
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        if self.step != 2 {
            return None;
        }
        arc_from_se_radius(self.s, self.e, cursor, self.ctrl, self.plane).map(|(_, r, _, _)| r)
    }
}

// ── Command 8: Start, End, Direction  (ARC_SED) ───────────────────────────
// Interactive: cursor position defines tangent direction at start (cursor − start).

pub struct ArcSEDCommand {
    step: u8,
    s: DVec3,
    e: DVec3,
    ctrl: bool,
    plane: WorkingPlane,
}

impl Default for ArcSEDCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSEDCommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            e: DVec3::ZERO,
            ctrl: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSEDCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SED"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SED  Specify start point:").into_owned(),
            1 => t!("ARC SED  Specify end point:").into_owned(),
            _ => t!("ARC SED  Specify tangent direction at start:").into_owned(),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.s = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.e = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => match arc_continue(self.s, pt - self.s, self.e, self.ctrl, self.plane) {
                Some((center, radius, sa, ea)) => arc_result(center, radius, sa, ea, self.plane),
                None => CmdResult::NeedPoint,
            },
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.step != 2 {
            return None;
        }
        let angle = crate::entities::common::parse_typed_angle(text)?;
        let tangent = self.plane.x * angle.cos() + self.plane.y * angle.sin();
        let Some((center, radius, sa, ea)) =
            arc_continue(self.s, tangent, self.e, self.ctrl, self.plane)
        else {
            return Some(invalid());
        };
        Some(arc_result(center, radius, sa, ea, self.plane))
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                if let Some((center, radius, sa, ea)) =
                    arc_continue(self.s, pt - self.s, self.e, self.ctrl, self.plane)
                {
                    arc_preview(center, radius, sa, ea, self.plane)
                } else {
                    Some(line_wire(self.s, self.e))
                }
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcSEDCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSEDCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Angle)],
            guide: DynGuide::ArcDirection,
            ref_point: Some(self.s + self.plane.x),
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
}

// ── Command 9: Center, Start, Angle  (ARC_CSA) ────────────────────────────
// Interactive: angle direction indicated by cursor position relative to center.

#[derive(Default)]
pub struct ArcCSACommand(CentreArc);

impl ArcCSACommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcCSACommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSA"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC CSA  Specify center:").into_owned(),
            1 => t!("ARC CSA  Specify start point:").into_owned(),
            _ => {
                let sa = crate::entities::prompt_values::direction(self.0.sa);
                t!(
                    "ARC CSA  Click end direction or type arc span  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_centre_first(pt, Drag::Direction)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.0.typed_span(text)
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.c, Drag::Direction)
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcCSACommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcCSACommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        self.0.span_spec()
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.0.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        self.0.live_span(cursor)
    }
}

// ── Command 10: Center, Start, Length  (ARC_CSL) ──────────────────────────
// "Length" = chord from start to end.  Interactive: dist(cursor, start_pt) = chord.

#[derive(Default)]
pub struct ArcCSLCommand(CentreArc);

impl ArcCSLCommand {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CadCommand for ArcCSLCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.0.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSL"
    }
    fn prompt(&self) -> String {
        match self.0.step {
            0 => t!("ARC CSL  Specify center:").into_owned(),
            1 => t!("ARC CSL  Specify start point:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.0.r);
                t!(
                    "ARC CSL  Click chord end or type chord length  [r=%{r}]:",
                    r = r
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.0.point_centre_first(pt, Drag::Chord)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn enter_accepts_default_start(&self) -> bool {
        false
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.0.typed_chord(text)
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.0.preview(pt, self.0.c, Drag::Chord)
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn cursor_constraint(&self) -> Option<&dyn crate::command::CursorConstraint> {
        crate::command::CursorConstraint::drafting_base(self)
            .map(|_| self as &dyn crate::command::CursorConstraint)
    }
}

impl crate::command::ModifierKeys for ArcCSLCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.0.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcCSLCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        self.0.chord_spec()
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.0.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        self.0.live_chord(cursor)
    }
}

// ── Command 11: Continue  (ARC_CONT) ──────────────────────────────────────
pub struct ArcContCommand {
    s: DVec3,
    tangent: DVec3,
    /// Live Ctrl state (set via `set_ctrl`): flips the arc to the other way.
    ctrl: bool,
    plane: WorkingPlane,
    resolved_end: Option<DVec3>,
    preview_tangent: PreviewTangentState,
}

impl ArcContCommand {
    pub fn new(s: DVec3, tangent: DVec3) -> Self {
        Self {
            s,
            tangent,
            ctrl: false,
            plane: WorkingPlane::default(),
            resolved_end: None,
            preview_tangent: PreviewTangentState::Unresolved,
        }
    }
}

impl CadCommand for ArcContCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CONT"
    }
    fn prompt(&self) -> String {
        t!("ARC Continue  Specify end point  [Ctrl = flip direction]:").into_owned()
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.tangent_input_mut().and_then(|c| c.on_point_with_tangent(pt, None))
            .unwrap_or(CmdResult::NeedPoint)
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.on_preview_wires_with_tangent(pt, None)
            .into_iter()
            .next()
    }

    fn tangent_input(&self) -> Option<&dyn crate::command::TangentInput> {
        Some(self)
    }

    fn tangent_input_mut(&mut self) -> Option<&mut dyn crate::command::TangentInput> {
        Some(self)
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for ArcContCommand {
    fn resolved_anchor(&self) -> Option<DVec3> {
        self.resolved_end
    }
}

impl crate::command::ModifierKeys for ArcContCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }
}

impl crate::command::TangentInput for ArcContCommand {
    fn tangent_to_lines(&self) -> bool {
        true
    }
    fn preview_tangent_state(&self) -> PreviewTangentState {
        self.preview_tangent
    }
    fn on_point_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Option<CmdResult> {
        if let Some(target) = tangent {
            return solve_tangent_continue(self.s, self.tangent, target, pt, self.ctrl, self.plane)
                .map(|(center, radius, sa, ea, tgt_pt)| {
                    self.resolved_end = Some(tgt_pt);
                    arc_result(center, radius, sa, ea, self.plane)
                });
        }
        match arc_continue(self.s, self.tangent, pt, self.ctrl, self.plane) {
            Some((center, radius, sa, ea)) => {
                self.resolved_end = Some(pt);
                Some(arc_result(center, radius, sa, ea, self.plane))
            }
            None => Some(CmdResult::NeedPoint),
        }
    }
    fn on_preview_wires_with_tangent(
        &mut self,
        pt: DVec3,
        tangent: Option<TangentObject>,
    ) -> Vec<WireModel> {
        self.preview_tangent = PreviewTangentState::Unresolved;
        if let Some(target) = tangent {
            if let Some((center, radius, sa, ea, tgt_pt)) =
                solve_tangent_continue(self.s, self.tangent, target, pt, self.ctrl, self.plane)
            {
                self.preview_tangent = PreviewTangentState::Contact(tgt_pt);
                return arc_preview(center, radius, sa, ea, self.plane)
                    .into_iter()
                    .collect();
            }
            self.preview_tangent = PreviewTangentState::Rejected;
        }
        match arc_continue(self.s, self.tangent, pt, self.ctrl, self.plane) {
            Some((center, radius, sa, ea)) => arc_preview(center, radius, sa, ea, self.plane)
                .into_iter()
                .collect(),
            None => vec![line_wire(self.s, pt)],
        }
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC", "ARC_3P"]
}); // Arc3PCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_CSA"]
}); // ArcCSACommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_CSL"]
}); // ArcCSLCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_CSE"]
}); // ArcCSECommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SCA"]
}); // ArcSCACommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SCE"]
}); // ArcSCECommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SCL"]
}); // ArcSCLCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SEA"]
}); // ArcSEACommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SED"]
}); // ArcSEDCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_SER"]
}); // ArcSERCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["ARC_CONT"]
}); // ArcContCommand

#[cfg(test)]
mod acad_flow_tests;

inventory::submit!(crate::command::CommandStart::new(&["ARC"], || Box::new(
    ArcCommand::new()
)));

inventory::submit!(crate::command::CommandStart::new(&["ARC_3P"], || Box::new(
    Arc3PCommand::new()
)));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_CSE"],
    || Box::new(ArcCSECommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SCE"],
    || Box::new(ArcSCECommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SCA"],
    || Box::new(ArcSCACommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SCL"],
    || Box::new(ArcSCLCommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SEA"],
    || Box::new(ArcSEACommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SER"],
    || Box::new(ArcSERCommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_SED"],
    || Box::new(ArcSEDCommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_CSA"],
    || Box::new(ArcCSACommand::new())
));

inventory::submit!(crate::command::CommandStart::new(
    &["ARC_CSL"],
    || Box::new(ArcCSLCommand::new())
));
