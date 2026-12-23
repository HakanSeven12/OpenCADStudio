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

/// Default icon — falls back to 3-Point before first use.
pub const ICON: IconKind = ICON_3P;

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

fn line_wire(a: DVec3, b: DVec3) -> WireModel {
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

#[derive(Clone, Copy, Debug)]
pub struct Ellipse2D {
    pub center: DVec2,
    pub major_dir: DVec2,
    pub minor_dir: DVec2,
    pub a: f64,
    pub b: f64,
}

impl Ellipse2D {
    pub fn new(center: DVec2, major_axis: DVec2, normal_z: f64, minor_ratio: f64) -> Self {
        let a = major_axis.length().max(1e-9);
        let b = (a * minor_ratio).max(1e-9);
        let major_dir = major_axis / a;
        let sign = if normal_z < 0.0 { -1.0 } else { 1.0 };
        let minor_dir = DVec2::new(-major_dir.y, major_dir.x) * sign;
        Self {
            center,
            major_dir,
            minor_dir,
            a,
            b,
        }
    }

    pub fn point_at(&self, t: f64) -> DVec2 {
        self.center + self.major_dir * (self.a * t.cos()) + self.minor_dir * (self.b * t.sin())
    }

    pub fn normal_at(&self, t: f64) -> DVec2 {
        (self.major_dir * (self.b * t.cos()) + self.minor_dir * (self.a * t.sin()))
            .normalize_or_zero()
    }

    pub fn param_at(&self, pt: DVec2) -> f64 {
        let d = pt - self.center;
        let u_proj = d.dot(self.major_dir);
        let v_proj = d.dot(self.minor_dir);
        (v_proj / self.b).atan2(u_proj / self.a)
    }

    pub fn project_point(&self, pt: DVec2) -> DVec2 {
        let t = self.param_at(pt);
        self.point_at(t)
    }

    /// Returns all points on the ellipse whose normal lines pass through `center`.
    /// For any such point P, (P - center) is collinear with the ellipse normal at P.
    pub fn normal_points_for_center(&self, center: DVec2) -> Vec<DVec2> {
        let d = center - self.center;
        let uc = d.dot(self.major_dir);
        let vc = d.dot(self.minor_dir);
        let a = self.a;
        let b = self.b;
        let a2_b2 = a * a - b * b;

        // Normal equation: g(t) = (a^2 - b^2) * sin(t)*cos(t) - a*uc*sin(t) + b*vc*cos(t) = 0
        let g =
            |t: f64| -> f64 { 0.5 * a2_b2 * (2.0 * t).sin() - a * uc * t.sin() + b * vc * t.cos() };
        let g_prime =
            |t: f64| -> f64 { a2_b2 * (2.0 * t).cos() - a * uc * t.cos() - b * vc * t.sin() };

        let n_slices = 16;
        let dt = std::f64::consts::TAU / (n_slices as f64);
        let mut roots = Vec::with_capacity(4);

        for i in 0..n_slices {
            let t0 = i as f64 * dt;
            let t1 = (i + 1) as f64 * dt;
            let g0 = g(t0);
            let g1 = g(t1);

            if g0.abs() < 1e-12 {
                let norm = t0.rem_euclid(std::f64::consts::TAU);
                if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                    roots.push(norm);
                }
                continue;
            }

            if g0.signum() != g1.signum() {
                let mut lo = t0;
                let mut hi = t1;
                for _ in 0..8 {
                    let mid = 0.5 * (lo + hi);
                    let gm = g(mid);
                    if gm.signum() == g0.signum() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let mut root = 0.5 * (lo + hi);
                for _ in 0..6 {
                    let val = g(root);
                    let der = g_prime(root);
                    if der.abs() > 1e-12 {
                        let step = val / der;
                        root -= step;
                        if step.abs() < 1e-12 {
                            break;
                        }
                    }
                }
                let norm = root.rem_euclid(std::f64::consts::TAU);
                if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                    roots.push(norm);
                }
            }
        }

        // Also check Newton iteration starting from radial guess
        let t_guess = (vc / b).atan2(uc / a);
        let mut root_guess = t_guess;
        for _ in 0..6 {
            let val = g(root_guess);
            let der = g_prime(root_guess);
            if der.abs() > 1e-12 {
                let step = val / der;
                root_guess -= step;
                if step.abs() < 1e-12 {
                    break;
                }
            }
        }
        if g(root_guess).abs() < 1e-6 {
            let norm = root_guess.rem_euclid(std::f64::consts::TAU);
            if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                roots.push(norm);
            }
        }

        roots.into_iter().map(|t| self.point_at(t)).collect()
    }
}

fn target_to_ellipse2d(target: TangentObject, plane: WorkingPlane) -> Option<Ellipse2D> {
    match target {
        TangentObject::Ellipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
        }
        | TangentObject::EllipseArc {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            ..
        } => {
            let loc_center = plane.to_local(center);
            let loc_major = plane.vector_to_local(major_axis);
            let loc_normal = plane.vector_to_local(normal);
            Some(Ellipse2D::new(
                DVec2::new(loc_center.x, loc_center.y),
                DVec2::new(loc_major.x, loc_major.y),
                loc_normal.z,
                minor_axis_ratio,
            ))
        }
        _ => None,
    }
}

fn target_to_circle2d_pure(target: TangentObject, plane: WorkingPlane) -> Option<Circle2D> {
    match target {
        TangentObject::Circle { center, radius }
        | TangentObject::Arc { center, radius, .. } => {
            let loc = plane.to_local(center);
            Some(Circle2D {
                center: DVec2::new(loc.x, loc.y),
                radius,
            })
        }
        _ => None,
    }
}

fn point_on_segment_2d(pt: DVec2, p1: DVec2, p2: DVec2) -> bool {
    let d = p2 - p1;
    let len_sq = d.length_squared();
    if len_sq < 1e-18 {
        return false;
    }
    let len = len_sq.sqrt();
    let tol = 1e-4 / len.max(1.0);
    let t = (pt - p1).dot(d) / len_sq;
    t >= -tol && t <= 1.0 + tol
}

fn target_to_line2d(target: TangentObject, plane: WorkingPlane) -> Option<(DVec2, DVec2)> {
    match target {
        TangentObject::Line { p1, p2 } => {
            let loc1 = plane.to_local(p1);
            let loc2 = plane.to_local(p2);
            Some((DVec2::new(loc1.x, loc1.y), DVec2::new(loc2.x, loc2.y)))
        }
        _ => None,
    }
}

/// Solves PPC (Point, Point, Curve) where Curve is an infinite 2D Line passing through `l_p1` and `l_p2`.
/// Closed-form quadratic solution along the perpendicular bisector of `p1` and `p2`.
pub fn solve_line_ppc(
    l_p1: DVec2,
    l_p2: DVec2,
    p1: DVec2,
    p2: DVec2,
    hint: DVec2,
) -> Option<DVec2> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let d_vec = p2 - p1;
    let d_len = d_vec.length();
    if d_len < 1e-9 {
        return None;
    }
    let u_seg = d_vec / d_len;
    let w_bisector = DVec2::new(-u_seg.y, u_seg.x);
    let m = (p1 + p2) * 0.5;
    let r0 = d_len * 0.5;
    let r0_sq = r0 * r0;

    let h0 = (m - l_p1).dot(n_line);
    let k = w_bisector.dot(n_line);

    let a = k * k - 1.0;
    let b = 2.0 * h0 * k;
    let c = h0 * h0 - r0_sq;

    let mut s_candidates = Vec::with_capacity(2);
    if a.abs() < 1e-9 {
        if b.abs() > 1e-9 {
            s_candidates.push(-c / b);
        }
    } else {
        let disc = 4.0 * (h0 * h0 - r0_sq * (1.0 - k * k));
        if disc >= -1e-9 {
            let sqrt_disc = disc.max(0.0).sqrt();
            s_candidates.push((-b + sqrt_disc) / (2.0 * a));
            s_candidates.push((-b - sqrt_disc) / (2.0 * a));
        }
    }

    let mut candidates = Vec::new();
    for s in s_candidates {
        let center = m + w_bisector * s;
        let r = (r0_sq + s * s).sqrt();
        if r < 1e-4 || r > 1e8 {
            continue;
        }
        let t_pt = center - n_line * ((center - l_p1).dot(n_line));
        if !point_on_segment_2d(t_pt, l_p1, l_p2) {
            continue;
        }
        // Ensure t_pt, p1, p2 are non-collinear
        let cross = (p2.x - p1.x) * (t_pt.y - p1.y) - (p2.y - p1.y) * (t_pt.x - p1.x);
        let norm_cross = cross.abs() / (d_len * (t_pt - p1).length().max(1.0));
        if norm_cross < 1e-6 {
            continue;
        }
        candidates.push((t_pt, r));
    }

    candidates
        .into_iter()
        .min_by(|(pt_a, r_a), (pt_b, r_b)| {
            let dist_a = (*pt_a - hint).length_squared() + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt_b - hint).length_squared() + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt, _)| pt)
}

/// Solves CCP (Curve, Curve, Point) where both curves are Lines.
pub fn solve_line_line_ccp(
    l1_p1: DVec2,
    l1_p2: DVec2,
    l2_p1: DVec2,
    l2_p2: DVec2,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
) -> Option<(DVec2, DVec2)> {
    let d1 = l1_p2 - l1_p1;
    let d2 = l2_p2 - l2_p1;
    let l1_len = d1.length();
    let l2_len = d2.length();
    if l1_len < 1e-9 || l2_len < 1e-9 {
        return None;
    }
    let v1 = d1 / l1_len;
    let v2 = d2 / l2_len;
    let n1 = DVec2::new(-v1.y, v1.x);
    let n2 = DVec2::new(-v2.y, v2.x);

    let mut candidates = Vec::new();
    let cross12 = v1.x * v2.y - v1.y * v2.x;

    if cross12.abs() < 1e-6 {
        // Parallel lines
        let dist_lines = (l2_p1 - l1_p1).dot(n1).abs();
        let r = dist_lines * 0.5;
        if r > 1e-4 {
            let mid_line_p = l1_p1 + n1 * ((l2_p1 - l1_p1).dot(n1) * 0.5);
            let w = mid_line_p - p;
            let a = 1.0;
            let b = 2.0 * w.dot(v1);
            let c = w.length_squared() - r * r;
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let sqrt_d = disc.sqrt();
                for t in [(-b + sqrt_d) / (2.0 * a), (-b - sqrt_d) / (2.0 * a)] {
                    let center = mid_line_p + v1 * t;
                    let t1 = center - n1 * ((center - l1_p1).dot(n1));
                    let t2 = center - n2 * ((center - l2_p1).dot(n2));
                    candidates.push((t1, t2, r));
                }
            }
        }
    } else {
        // Intersecting lines: find intersection point V
        let delta = l2_p1 - l1_p1;
        let t_intersect = (delta.x * v2.y - delta.y * v2.x) / cross12;
        let v_intersect = l1_p1 + v1 * t_intersect;

        let b1 = (v1 + v2).normalize_or_zero();
        let b2 = (v1 - v2).normalize_or_zero();

        for bisector in [b1, b2] {
            if bisector.length_squared() < 0.5 {
                continue;
            }
            let sigma = (bisector.x * v1.y - bisector.y * v1.x).abs();
            if sigma < 1e-6 || (1.0 - sigma * sigma).abs() < 1e-6 {
                continue;
            }
            let cos2 = 1.0 - sigma * sigma;
            let w = v_intersect - p;
            let a = cos2;
            let b = 2.0 * w.dot(bisector);
            let c = w.length_squared();
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let sqrt_d = disc.sqrt();
                for t in [(-b + sqrt_d) / (2.0 * a), (-b - sqrt_d) / (2.0 * a)] {
                    let center = v_intersect + bisector * t;
                    let r = t.abs() * sigma;
                    if r < 1e-4 || r > 1e8 {
                        continue;
                    }
                    let t1 = center - n1 * ((center - l1_p1).dot(n1));
                    let t2 = center - n2 * ((center - l2_p1).dot(n2));
                    candidates.push((t1, t2, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(t1, t2, _)| {
            point_on_segment_2d(*t1, l1_p1, l1_p2) && point_on_segment_2d(*t2, l2_p1, l2_p2)
        })
        .min_by(|(t1_a, t2_a, r_a), (t1_b, t2_b, r_b)| {
            let dist_a = (*t1_a - hint1).length_squared()
                + (*t2_a - hint2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*t1_b - hint1).length_squared()
                + (*t2_b - hint2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(t1, t2, _)| (t1, t2))
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is a Circle and Curve 2 is a Line.
pub fn solve_circle_line_ccp(
    c1: Circle2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_c: DVec2,
    hint_l: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_circle_line_ccp_bounded(c1, l_p1, l_p2, p, hint_c, hint_l, |_| true)
}

fn solve_circle_line_ccp_bounded(
    c1: Circle2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_c: DVec2,
    hint_l: DVec2,
    accept_c: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let n_steps = 144;
    let dt = TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |theta: f64| -> Option<(f64, DVec2, f64, DVec2)> {
        let n_hat = DVec2::new(theta.cos(), theta.sin());
        let pt = c1.center + n_hat * c1.radius;
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d_line = (center - l_p1).dot(n_line).abs();
        let res = d_line - r;
        Some((res, pt, r, center))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((res_a, _, _, _)) = eval_t(t_a) else {
            continue;
        };
        let Some((res_b, _, _, _)) = eval_t(t_b) else {
            continue;
        };

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((res_m, _, _, _)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((res, pt_c, r, center)) = eval_t(best_t) {
                if res.abs() < 1e-3 {
                    let pt_l = center - n_line * ((center - l_p1).dot(n_line));
                    candidates.push((pt_c, pt_l, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt_c, pt_l, _)| accept_c(*pt_c) && point_on_segment_2d(*pt_l, l_p1, l_p2))
        .min_by(|(c_a, l_a, r_a), (c_b, l_b, r_b)| {
            let dist_a = (*c_a - hint_c).length_squared()
                + (*l_a - hint_l).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*c_b - hint_c).length_squared()
                + (*l_b - hint_l).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt_c, pt_l, _)| (pt_c, pt_l))
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is an Ellipse and Curve 2 is a Line.
pub fn solve_ellipse_line_ccp(
    ell: &Ellipse2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_e: DVec2,
    hint_l: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_line_ccp_bounded(ell, l_p1, l_p2, p, hint_e, hint_l, |_| true)
}

fn solve_ellipse_line_ccp_bounded(
    ell: &Ellipse2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_e: DVec2,
    hint_l: DVec2,
    accept_e: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let n_steps = 144;
    let dt = TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(f64, DVec2, f64, DVec2)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d_line = (center - l_p1).dot(n_line).abs();
        let res = d_line - r;
        Some((res, pt, r, center))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((res_a, _, _, _)) = eval_t(t_a) else {
            continue;
        };
        let Some((res_b, _, _, _)) = eval_t(t_b) else {
            continue;
        };

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((res_m, _, _, _)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((res, pt_e, r, center)) = eval_t(best_t) {
                if res.abs() < 1e-3 {
                    let pt_l = center - n_line * ((center - l_p1).dot(n_line));
                    candidates.push((pt_e, pt_l, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt_e, pt_l, _)| accept_e(*pt_e) && point_on_segment_2d(*pt_l, l_p1, l_p2))
        .min_by(|(e_a, l_a, r_a), (e_b, l_b, r_b)| {
            let dist_a = (*e_a - hint_e).length_squared()
                + (*l_a - hint_l).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*e_b - hint_e).length_squared()
                + (*l_b - hint_l).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt_e, pt_l, _)| (pt_e, pt_l))
}

/// Solves PPC (Point, Point, Curve) where Curve is an Ellipse.
/// Scans the full perimeter t ∈ [0, 2π) to find all valid tangent circles passing through p1 and p2,
/// and selects the one closest to `hint`.
pub fn solve_ellipse_ppc(ell: &Ellipse2D, p1: DVec2, p2: DVec2, hint: DVec2) -> Option<DVec2> {
    solve_ellipse_ppc_bounded(ell, p1, p2, hint, |_| true)
}

fn solve_ellipse_ppc_bounded(
    ell: &Ellipse2D,
    p1: DVec2,
    p2: DVec2,
    hint: DVec2,
    accept_pt: impl Fn(DVec2) -> bool,
) -> Option<DVec2> {
    if (p2 - p1).length_squared() < 1e-18 {
        return None;
    }

    // A circle tangent to the ellipse at `pt` with normal `n_hat` has center
    // `C = pt + lambda * n_hat`. Requiring `|C - p_i|^2 = lambda^2` gives
    // `lambda = -|pt - p_i|^2 / (2 * (pt - p_i) · n_hat)`. Equating the two
    // lambdas and clearing denominators yields a smooth, pole-free residual
    // with no singularity when `n_hat` is parallel to the perpendicular
    // bisector of `(p1, p2)`.
    let eval_res = |t: f64| -> f64 {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w1 = pt - p1;
        let w2 = pt - p2;
        w1.length_squared() * w2.dot(n_hat) - w2.length_squared() * w1.dot(n_hat)
    };

    let build_candidate = |t: f64| -> Option<(DVec2, f64, DVec2)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w1 = pt - p1;
        let w2 = pt - p2;
        let d1 = w1.dot(n_hat);
        let d2 = w2.dot(n_hat);
        let lambda = if d1.abs() >= d2.abs() {
            if d1.abs() < 1e-9 {
                return None;
            }
            -w1.length_squared() / (2.0 * d1)
        } else {
            if d2.abs() < 1e-9 {
                return None;
            }
            -w2.length_squared() / (2.0 * d2)
        };
        let r = lambda.abs();
        if !r.is_finite() || r <= 1e-4 || r >= 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let err1 = ((center - p1).length() - r).abs();
        let err2 = ((center - p2).length() - r).abs();
        if err1 < 1e-3 && err2 < 1e-3 {
            Some((pt, r, center))
        } else {
            None
        }
    };

    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates: Vec<(DVec2, f64, DVec2)> = Vec::new();
    let mut push_unique = |cand: (DVec2, f64, DVec2)| {
        if !candidates
            .iter()
            .any(|(pt, _, _)| (*pt - cand.0).length_squared() < 1e-8)
        {
            candidates.push(cand);
        }
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;
        let res_a = eval_res(t_a);
        let res_b = eval_res(t_b);

        if res_a.abs() < 1e-12 {
            if let Some(cand) = build_candidate(t_a) {
                push_unique(cand);
            }
            continue;
        }

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..24 {
                let mid = (lo + hi) * 0.5;
                let res_m = eval_res(mid);
                best_t = mid;
                if res_m.abs() < 1e-12 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some(cand) = build_candidate(best_t) {
                push_unique(cand);
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt, _, _)| accept_pt(*pt))
        .min_by(|(pt_a, r_a, _), (pt_b, r_b, _)| {
            let dist_a = (*pt_a - hint).length_squared() + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt_b - hint).length_squared() + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt, _, _)| pt)
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is an Ellipse and Curve 2 is a Circle.
pub fn solve_ellipse_circle_ccp(
    ell: &Ellipse2D,
    c2: Circle2D,
    p: DVec2,
    hint_ell: DVec2,
    hint_c2: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_circle_ccp_bounded(ell, c2, p, hint_ell, hint_c2, |_| true, |_| true)
}

fn solve_ellipse_circle_ccp_bounded(
    ell: &Ellipse2D,
    c2: Circle2D,
    p: DVec2,
    hint_ell: DVec2,
    hint_c2: DVec2,
    accept_ell: impl Fn(DVec2) -> bool,
    accept_c2: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(DVec2, DVec2, f64, f64, f64)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e7 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d2 = (center - c2.center).length();
        let res_ext = d2 - (r + c2.radius);
        let res_int = d2 - (r - c2.radius).abs();
        Some((pt, center, r, res_ext, res_int))
    };

    let mut check_mode = |is_ext: bool| {
        for i in 0..n_steps {
            let t_a = i as f64 * dt;
            let t_b = (i + 1) as f64 * dt;

            let Some((_, _, _, res_ext_a, res_int_a)) = eval_t(t_a) else {
                continue;
            };
            let Some((_, _, _, res_ext_b, res_int_b)) = eval_t(t_b) else {
                continue;
            };

            let pt_a = ell.point_at(t_a);
            let n_hat_a = ell.normal_at(t_a);
            let w_a = pt_a - p;
            let pt_b = ell.point_at(t_b);
            let n_hat_b = ell.normal_at(t_b);
            let w_b = pt_b - p;
            if (w_a.dot(n_hat_a)).signum() != (w_b.dot(n_hat_b)).signum() {
                continue;
            }

            let (ra, rb) = if is_ext {
                (res_ext_a, res_ext_b)
            } else {
                (res_int_a, res_int_b)
            };
            if ra.signum() != rb.signum() {
                let mut lo = t_a;
                let mut hi = t_b;
                let mut best_t = (lo + hi) * 0.5;
                for _ in 0..16 {
                    let mid = (lo + hi) * 0.5;
                    let Some((_, _, _, res_ext_m, res_int_m)) = eval_t(mid) else {
                        break;
                    };
                    let rm = if is_ext { res_ext_m } else { res_int_m };
                    best_t = mid;
                    if rm.abs() < 1e-8 {
                        break;
                    }
                    if rm.signum() == ra.signum() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                if let Some((pt1, center, r, res_ext_final, res_int_final)) = eval_t(best_t) {
                    let res_final = if is_ext { res_ext_final } else { res_int_final };
                    if res_final.abs() < 1e-3 {
                        let d2_vec = center - c2.center;
                        let d2_len = d2_vec.length();
                        if d2_len > 1e-9 {
                            let dir = d2_vec / d2_len;
                            let pt2 = if is_ext {
                                c2.center + dir * c2.radius
                            } else if r > c2.radius {
                                c2.center - dir * c2.radius
                            } else {
                                c2.center + dir * c2.radius
                            };
                            candidates.push((pt1, pt2, r));
                        }
                    }
                }
            }
        }
    };

    check_mode(true);
    check_mode(false);

    candidates
        .into_iter()
        .filter(|(pt1, pt2, _)| accept_ell(*pt1) && accept_c2(*pt2))
        .min_by(|(pt1_a, pt2_a, r_a), (pt1_b, pt2_b, r_b)| {
            let dist_a = (*pt1_a - hint_ell).length_squared()
                + (*pt2_a - hint_c2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt1_b - hint_ell).length_squared()
                + (*pt2_b - hint_c2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt1, pt2, _)| (pt1, pt2))
}

/// Solves CCP (Curve, Curve, Point) where both Curves are Ellipses.
pub fn solve_ellipse_ellipse_ccp(
    ell1: &Ellipse2D,
    ell2: &Ellipse2D,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_ellipse_ccp_bounded(ell1, ell2, p, hint1, hint2, |_| true, |_| true)
}

fn solve_ellipse_ellipse_ccp_bounded(
    ell1: &Ellipse2D,
    ell2: &Ellipse2D,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
    accept_1: impl Fn(DVec2) -> bool,
    accept_2: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(DVec2, DVec2, f64, f64)> {
        let pt1 = ell1.point_at(t);
        let n_hat = ell1.normal_at(t);
        let w = pt1 - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e7 {
            return None;
        }
        let center = pt1 + n_hat * lambda;
        let normal_pts = ell2.normal_points_for_center(center);
        let pt2 = normal_pts.into_iter().min_by(|a, b| {
            (*a - hint2)
                .length_squared()
                .total_cmp(&(*b - hint2).length_squared())
        })?;
        let d2 = (center - pt2).length();
        let res = d2 - r;
        Some((pt1, pt2, r, res))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((_, _, _, res_a)) = eval_t(t_a) else {
            continue;
        };
        let Some((_, _, _, res_b)) = eval_t(t_b) else {
            continue;
        };

        let pt_a = ell1.point_at(t_a);
        let n_hat_a = ell1.normal_at(t_a);
        let w_a = pt_a - p;
        let pt_b = ell1.point_at(t_b);
        let n_hat_b = ell1.normal_at(t_b);
        let w_b = pt_b - p;
        if (w_a.dot(n_hat_a)).signum() != (w_b.dot(n_hat_b)).signum() {
            continue;
        }

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((_, _, _, res_m)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((pt1, pt2, r, res_final)) = eval_t(best_t) {
                if res_final.abs() < 1e-3 {
                    candidates.push((pt1, pt2, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt1, pt2, _)| accept_1(*pt1) && accept_2(*pt2))
        .min_by(|(pt1_a, pt2_a, r_a), (pt1_b, pt2_b, r_b)| {
            let dist_a = (*pt1_a - hint1).length_squared()
                + (*pt2_a - hint2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt1_b - hint1).length_squared()
                + (*pt2_b - hint2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt1, pt2, _)| (pt1, pt2))
}

fn solve_tangent_ccp(
    t1: TangentObject,
    h1: DVec3,
    t2: TangentObject,
    h2: DVec3,
    mid: DVec3,
    plane: WorkingPlane,
) -> Option<(DVec3, DVec3)> {
    let z = plane.to_local(mid).z;
    let p = DVec2::new(plane.to_local(mid).x, plane.to_local(mid).y);
    let hint1 = DVec2::new(plane.to_local(h1).x, plane.to_local(h1).y);
    let hint2 = DVec2::new(plane.to_local(h2).x, plane.to_local(h2).y);

    let l1 = target_to_line2d(t1, plane);
    let l2 = target_to_line2d(t2, plane);
    let ell1 = target_to_ellipse2d(t1, plane);
    let ell2 = target_to_ellipse2d(t2, plane);
    let c1 = target_to_circle2d_pure(t1, plane);
    let c2 = target_to_circle2d_pure(t2, plane);

    let on_t1 = |q: DVec2| t1.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));
    let on_t2 = |q: DVec2| t2.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));

    // Line + Line
    if let (Some((l1_a, l1_b)), Some((l2_a, l2_b))) = (l1, l2) {
        let (w1, w2) = solve_line_line_ccp(l1_a, l1_b, l2_a, l2_b, p, hint1, hint2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Line + Circle / Circle + Line
    if let (Some((l1_a, l1_b)), Some(c2)) = (l1, c2) {
        let (w2, w1) = solve_circle_line_ccp_bounded(c2, l1_a, l1_b, p, hint2, hint1, &on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }
    if let (Some(c1), Some((l2_a, l2_b))) = (c1, l2) {
        let (w1, w2) = solve_circle_line_ccp_bounded(c1, l2_a, l2_b, p, hint1, hint2, &on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Line + Ellipse / Ellipse + Line
    if let (Some((l1_a, l1_b)), Some(ell2)) = (l1, ell2) {
        let (w2, w1) = solve_ellipse_line_ccp_bounded(&ell2, l1_a, l1_b, p, hint2, hint1, &on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }
    if let (Some(ell1), Some((l2_a, l2_b))) = (ell1, l2) {
        let (w1, w2) = solve_ellipse_line_ccp_bounded(&ell1, l2_a, l2_b, p, hint1, hint2, &on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Ellipse + Circle / Circle + Ellipse
    if let (Some(ell1), Some(c2)) = (ell1, c2) {
        let (w1, w2) =
            solve_ellipse_circle_ccp_bounded(&ell1, c2, p, hint1, hint2, &on_t1, &on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    if let (Some(c1), Some(ell2)) = (c1, ell2) {
        let (w2, w1) =
            solve_ellipse_circle_ccp_bounded(&ell2, c1, p, hint2, hint1, &on_t2, &on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Ellipse + Ellipse
    if let (Some(ell1), Some(ell2)) = (ell1, ell2) {
        let (w1, w2) =
            solve_ellipse_ellipse_ccp_bounded(&ell1, &ell2, p, hint1, hint2, &on_t1, &on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Circle + Circle
    if let (Some(c1), Some(c2)) = (c1, c2) {
        let sols: Vec<_> = apollonius::solve_ccp(c1, c2, p)
            .into_iter()
            .filter(|sol| {
                on_t1(sol.tangent1) && on_t2(sol.tangent2.unwrap_or(sol.tangent1))
            })
            .collect();
        if let Some(best) = apollonius::best_ccp(&sols, hint1, hint2) {
            let w1 = plane.to_world(DVec3::new(best.tangent1.x, best.tangent1.y, z));
            let tan2 = best.tangent2.unwrap_or(best.tangent1);
            let w2 = plane.to_world(DVec3::new(tan2.x, tan2.y, z));
            return Some((w1, w2));
        }
    }

    None
}

fn solve_tangent_ppc(
    t1: TangentObject,
    h1: DVec3,
    p1: DVec3,
    p2: DVec3,
    plane: WorkingPlane,
) -> Option<DVec3> {
    let z = plane.to_local(p1).z;
    let pt1 = DVec2::new(plane.to_local(p1).x, plane.to_local(p1).y);
    let pt2 = DVec2::new(plane.to_local(p2).x, plane.to_local(p2).y);
    let hint1 = DVec2::new(plane.to_local(h1).x, plane.to_local(h1).y);
    let on_t1 = |q: DVec2| t1.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));

    if let Some((l1, l2)) = target_to_line2d(t1, plane) {
        if let Some(w1_2d) = solve_line_ppc(l1, l2, pt1, pt2, hint1) {
            return Some(plane.to_world(DVec3::new(w1_2d.x, w1_2d.y, z)));
        }
        return None;
    }

    if let Some(ell) = target_to_ellipse2d(t1, plane) {
        if let Some(w1_2d) = solve_ellipse_ppc_bounded(&ell, pt1, pt2, hint1, &on_t1) {
            return Some(plane.to_world(DVec3::new(w1_2d.x, w1_2d.y, z)));
        }
        return None;
    }

    if let Some(c1) = target_to_circle2d_pure(t1, plane) {
        let sols: Vec<_> = apollonius::solve_ppc(c1, pt1, pt2)
            .into_iter()
            .filter(|sol| on_t1(sol.tangent1))
            .collect();
        if let Some(best) = apollonius::best_ppc(&sols, hint1) {
            return Some(plane.to_world(DVec3::new(best.tangent1.x, best.tangent1.y, z)));
        }
    }

    None
}

/// Solves an arc from 3 inputs, solving fluid tangencies (Apollonius CCP / PPC)
/// when one or more inputs are Tangent constraints.
pub fn solve_arc_3_inputs(
    p1: ArcPick,
    p2: ArcPick,
    p3: ArcPick,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    solve_arc_3_inputs_with_end(p1, p2, p3, plane).map(|(arc, _)| arc)
}

/// Like [`solve_arc_3_inputs`], also returning the solved tangent contact point
/// for `p3` when `p3` is a tangent constraint.
fn solve_arc_3_inputs_with_end(
    p1: ArcPick,
    p2: ArcPick,
    p3: ArcPick,
    plane: WorkingPlane,
) -> Option<((DVec3, f64, f64, f64), Option<DVec3>)> {
    match (p1, p2, p3) {
        // Case 1: Two tangents and one point (Apollonius CCP)
        // (Tangent, Point, Tangent) -> bridging arc through middle point!
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(mid),
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, mid, plane) {
                return arc_through_points(w1, mid, w2, plane).map(|arc| (arc, Some(w2)));
            }
        }
        // (Tangent, Tangent, Point)
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
            ArcPick::Point(end),
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, end, plane) {
                return arc_through_points(w1, end, w2, plane).map(|arc| (arc, None));
            }
        }
        // (Point, Tangent, Tangent)
        (
            ArcPick::Point(start),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, start, plane) {
                return arc_through_points(w1, start, w2, plane).map(|arc| (arc, Some(w2)));
            }
        }

        // Case 2: One tangent and two points (Apollonius PPC)
        // (Tangent, Point, Point)
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(mid),
            ArcPick::Point(end),
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, mid, end, plane) {
                return arc_through_points(w1, mid, end, plane).map(|arc| (arc, None));
            }
        }
        // (Point, Point, Tangent)
        (
            ArcPick::Point(start),
            ArcPick::Point(mid),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, start, mid, plane) {
                return arc_through_points(start, mid, w1, plane).map(|arc| (arc, Some(w1)));
            }
        }
        // (Point, Tangent, Point)
        (
            ArcPick::Point(start),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(end),
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, start, end, plane) {
                return arc_through_points(start, w1, end, plane).map(|arc| (arc, None));
            }
        }

        _ => {}
    }

    let has_tangent = matches!(p1, ArcPick::Tangent { .. })
        || matches!(p2, ArcPick::Tangent { .. })
        || matches!(p3, ArcPick::Tangent { .. });
    if has_tangent {
        None
    } else {
        arc_through_points(p1.point(), p2.point(), p3.point(), plane).map(|arc| (arc, None))
    }
}

// ── Command 1: Center, Start, End ─────────────────────────────────────────

pub struct ArcCSECommand {
    step: u8,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcCSECommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcCSECommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            c: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcCSECommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSE"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC  Specify center:").into_owned(),
            1 => t!("ARC  Specify start point:").into_owned(),
            _ => {
                let cx = crate::entities::prompt_values::length(self.c.x);
                let cy = crate::entities::prompt_values::length(self.c.y);
                let r = crate::entities::prompt_values::length(self.r);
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
        if self.step == 0 {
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
        self.step == 0
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.c = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.r = self.c.distance(pt);
                self.sa = angle_xy(self.c, pt, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
        // At the center step, keyword options switch construction method by
        // handing off to the dedicated variant command.
        if self.step == 0 {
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
        match self.step {
            1 => Some(line_wire(self.c, pt)),
            2 => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
                }
            }
            _ => None,
        }
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }
}

impl crate::command::ModifierKeys for ArcCSECommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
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
}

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
                guide: DynGuide::Polar,
                ref_point: Some(s),
            }),
            ArcStep::LengthSC { s, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(s),
                fields: vec![DynFieldSpec::new(DynRole::Distance)],
                guide: DynGuide::Radius,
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
                guide: DynGuide::Polar,
                ref_point: Some(s + self.plane.x),
            }),
            ArcStep::RadiusSE { s, .. } => Some(DynSpec {
                anchor: DynAnchor::Point(s),
                fields: vec![DynFieldSpec::new(DynRole::Radius)],
                guide: DynGuide::None,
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

pub struct ArcSCECommand {
    step: u8,
    s: DVec3,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcSCECommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSCECommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            c: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSCECommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCE"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SCE  Specify start point:").into_owned(),
            1 => t!("ARC SCE  Specify center:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.r);
                t!("ARC SCE  Specify end point  [r=%{r}]:", r = r).into_owned()
            }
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
                self.c = pt;
                self.r = pt.distance(self.s);
                self.sa = angle_xy(pt, self.s, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
                }
            }
            _ => None,
        }
    }

    fn modifier_keys_mut(&mut self) -> Option<&mut dyn crate::command::ModifierKeys> {
        Some(self)
    }
}

impl crate::command::ModifierKeys for ArcSCECommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

// ── Command 4: Start, Center, Angle  (ARC_SCA) ────────────────────────────
// Interactive: cursor direction from center defines span.  Typing: degrees of span.

pub struct ArcSCACommand {
    step: u8,
    s: DVec3,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcSCACommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSCACommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            c: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSCACommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCA"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SCA  Specify start point:").into_owned(),
            1 => t!("ARC SCA  Specify center:").into_owned(),
            _ => {
                let sa = crate::entities::prompt_values::direction(self.sa);
                t!(
                    "ARC SCA  Click end direction or type arc span  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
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
                self.c = pt;
                self.r = pt.distance(self.s);
                self.sa = angle_xy(pt, self.s, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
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

impl crate::command::ModifierKeys for ArcSCACommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSCACommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Included angle (span) at the centre. Typed value is the span, handled
        // by on_text_input; the box previews the live span via dyn_live_value.
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.c),
            fields: vec![DynFieldSpec::new(DynRole::Angle)],
            guide: DynGuide::Polar,
            ref_point: Some(self.c + self.plane.x * self.sa.cos() + self.plane.y * self.sa.sin()),
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| {
            crate::command::dyn_display_angle_deg(
                (angle_xy(self.c, cursor, self.plane) - self.sa) as f32,
            ) as f64
        })
    }
}

// ── Command 5: Start, Center, Length  (ARC_SCL) ───────────────────────────
// "Length" = chord length from start to end of arc.
// Interactive: cursor distance from start_pt drives the chord length.

pub struct ArcSCLCommand {
    step: u8,
    s: DVec3,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcSCLCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcSCLCommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            s: DVec3::ZERO,
            c: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcSCLCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_SCL"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC SCL  Specify start point:").into_owned(),
            1 => t!("ARC SCL  Specify center:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.r);
                t!(
                    "ARC SCL  Click chord end or type chord length  [r=%{r}]:",
                    r = r
                )
                .into_owned()
            }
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
                self.c = pt;
                self.r = pt.distance(self.s);
                self.sa = angle_xy(pt, self.s, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let chord = self.s.distance(pt);
                let Some(ea) = end_angle_from_chord_len(self.sa, chord, self.r) else {
                    return CmdResult::NeedPoint;
                };
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
            let chord = crate::entities::common::parse_typed_length(text)?;
            if chord == 0.0 {
                return crate::command::refuse_value("Value must be nonzero.");
            }
            if let Some(ea) = end_angle_from_chord_len(self.sa, chord, self.r) {
                return Some(if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                });
            }
            return Some(invalid());
        }
        None
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.s, pt)),
            2 => {
                let chord = self.s.distance(pt);
                let ea = end_angle_from_chord_len(self.sa, chord, self.r)?;
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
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

impl crate::command::ModifierKeys for ArcSCLCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSCLCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Chord length from the start point (typed → on_text_input).
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Distance)],
            guide: DynGuide::Radius,
            ref_point: None,
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| self.s.distance(cursor))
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
}

impl crate::command::ModifierKeys for ArcSERCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.ctrl = ctrl;
    }
}

impl crate::command::DynamicInput for ArcSERCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Radius value (typed → on_text_input); the preview arc is the guide.
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Radius)],
            guide: DynGuide::None,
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
            guide: DynGuide::Polar,
            ref_point: Some(self.s + self.plane.x),
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
}

// ── Command 9: Center, Start, Angle  (ARC_CSA) ────────────────────────────
// Interactive: angle direction indicated by cursor position relative to center.

pub struct ArcCSACommand {
    step: u8,
    c: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcCSACommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcCSACommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            c: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcCSACommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSA"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC CSA  Specify center:").into_owned(),
            1 => t!("ARC CSA  Specify start point:").into_owned(),
            _ => {
                let sa = crate::entities::prompt_values::direction(self.sa);
                t!(
                    "ARC CSA  Click end direction or type arc span  [start=%{sa}]:",
                    sa = sa
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.c = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.r = self.c.distance(pt);
                self.sa = angle_xy(self.c, pt, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.c, pt)),
            2 => {
                let ea = angle_xy(self.c, pt, self.plane);
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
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

impl crate::command::ModifierKeys for ArcCSACommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcCSACommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.c),
            fields: vec![DynFieldSpec::new(DynRole::Angle)],
            guide: DynGuide::Polar,
            ref_point: Some(self.c + self.plane.x * self.sa.cos() + self.plane.y * self.sa.sin()),
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| {
            crate::command::dyn_display_angle_deg(
                (angle_xy(self.c, cursor, self.plane) - self.sa) as f32,
            ) as f64
        })
    }
}

// ── Command 10: Center, Start, Length  (ARC_CSL) ──────────────────────────
// "Length" = chord from start to end.  Interactive: dist(cursor, start_pt) = chord.

pub struct ArcCSLCommand {
    step: u8,
    c: DVec3,
    s: DVec3,
    r: f64,
    sa: f64,
    cw: bool,
    plane: WorkingPlane,
}

impl Default for ArcCSLCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ArcCSLCommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            c: DVec3::ZERO,
            s: DVec3::ZERO,
            r: 0.0,
            sa: 0.0,
            cw: false,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for ArcCSLCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "ARC_CSL"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => t!("ARC CSL  Specify center:").into_owned(),
            1 => t!("ARC CSL  Specify start point:").into_owned(),
            _ => {
                let r = crate::entities::prompt_values::length(self.r);
                t!(
                    "ARC CSL  Click chord end or type chord length  [r=%{r}]:",
                    r = r
                )
                .into_owned()
            }
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.c = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                self.s = pt;
                self.r = self.c.distance(pt);
                self.sa = angle_xy(self.c, pt, self.plane);
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let chord = self.s.distance(pt);
                let Some(ea) = end_angle_from_chord_len(self.sa, chord, self.r) else {
                    return CmdResult::NeedPoint;
                };
                if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                }
            }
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
            let chord = crate::entities::common::parse_typed_length(text)?;
            if chord == 0.0 {
                return crate::command::refuse_value("Value must be nonzero.");
            }
            if let Some(ea) = end_angle_from_chord_len(self.sa, chord, self.r) {
                return Some(if self.cw {
                    arc_result(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_result(self.c, self.r, self.sa, ea, self.plane)
                });
            }
            return Some(invalid());
        }
        None
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(line_wire(self.c, pt)),
            2 => {
                let chord = self.s.distance(pt);
                let ea = end_angle_from_chord_len(self.sa, chord, self.r)?;
                if self.cw {
                    arc_preview(self.c, self.r, ea, self.sa, self.plane)
                } else {
                    arc_preview(self.c, self.r, self.sa, ea, self.plane)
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

impl crate::command::ModifierKeys for ArcCSLCommand {
    fn set_ctrl(&mut self, ctrl: bool) {
        self.cw = ctrl;
    }
}

impl crate::command::DynamicInput for ArcCSLCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Chord length from the start point (typed → on_text_input).
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.s),
            fields: vec![DynFieldSpec::new(DynRole::Distance)],
            guide: DynGuide::Radius,
            ref_point: None,
        })
    }
    fn dyn_commit_as_text(&self) -> bool {
        self.step == 2
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        (self.step == 2).then(|| self.s.distance(cursor))
    }
}

/// Solves an arc continuing from start point `s` with initial tangent `tangent`
/// that touches `target` tangentially.
///
/// Returns `(center, radius, start_angle, end_angle, tangent_pt_on_target)`.
pub fn solve_tangent_continue(
    s: DVec3,
    tangent: DVec3,
    target: TangentObject,
    hit: DVec3,
    flip: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64, DVec3)> {
    let s_loc = plane.to_local(s);
    let t_loc = plane.vector_to_local(tangent);
    let hit_loc = plane.to_local(hit);

    let s2 = DVec2::new(s_loc.x, s_loc.y);
    let t2 = DVec2::new(t_loc.x, t_loc.y).normalize_or_zero();
    let hit2 = DVec2::new(hit_loc.x, hit_loc.y);

    if t2.length_squared() < 1e-12 {
        return None;
    }
    let n2 = DVec2::new(-t2.y, t2.x);

    match target {
        TangentObject::Circle { center, radius }
        | TangentObject::Arc { center, radius, .. } => {
            let c_loc = plane.to_local(center);
            let c2 = DVec2::new(c_loc.x, c_loc.y);
            let r2 = radius.abs();
            if r2 < 1e-6 {
                return None;
            }
            let d = s2 - c2;
            let d_len_sq = d.length_squared();
            let d_dot_n = d.dot(n2);

            let mut candidates = Vec::new();
            for sigma in [1.0, -1.0] {
                let denom = 2.0 * (d_dot_n - sigma * r2);
                if denom.abs() > 1e-9 {
                    let r = (r2 * r2 - d_len_sq) / denom;
                    if r.abs() > 1e-4 && r.abs() < 1e8 {
                        let center2 = s2 + n2 * r;
                        let v = center2 - c2;
                        let dist = v.length();
                        if dist > 1e-9 {
                            let u = v / dist;
                            let p1 = c2 + u * r2;
                            let p2 = c2 - u * r2;
                            let (best_p, err) = if ((p1 - center2).length() - r.abs()).abs()
                                <= ((p2 - center2).length() - r.abs())
                            {
                                (p1, ((p1 - center2).length() - r.abs()).abs())
                            } else {
                                (p2, ((p2 - center2).length() - r.abs()).abs())
                            };
                            if err < 1e-3 {
                                candidates.push(best_p);
                            }
                        }
                    }
                }
            }

            candidates
                .into_iter()
                .filter_map(|best_p| {
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    if !target.contains_point(tgt_world) {
                        return None;
                    }
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }

        TangentObject::Line { p1, p2 } => {
            let p1_loc = plane.to_local(p1);
            let p2_loc = plane.to_local(p2);
            let p1_2 = DVec2::new(p1_loc.x, p1_loc.y);
            let p2_2 = DVec2::new(p2_loc.x, p2_loc.y);
            let line_vec = p2_2 - p1_2;
            let line_len = line_vec.length();
            if line_len < 1e-9 {
                return None;
            }
            let v_line = line_vec / line_len;
            let n_line = DVec2::new(-v_line.y, v_line.x);
            let d0 = (s2 - p1_2).dot(n_line);
            let k = n2.dot(n_line);

            let mut r_candidates = Vec::new();
            if (1.0 - k).abs() > 1e-9 {
                r_candidates.push(d0 / (1.0 - k));
            }
            if (1.0 + k).abs() > 1e-9 {
                r_candidates.push(-d0 / (1.0 + k));
            }
            if (1.0 - k * k).abs() <= 1e-9 && k.abs() > 1e-9 {
                r_candidates.push(-d0 / (2.0 * k));
            }

            let mut candidates = Vec::new();
            for r in r_candidates {
                if r.abs() > 1e-4 && r.abs() < 1e8 {
                    let center2 = s2 + n2 * r;
                    let p_tgt2 = center2 - n_line * ((center2 - p1_2).dot(n_line));
                    let err = ((p_tgt2 - center2).length() - r.abs()).abs();
                    if err < 1e-3 {
                        candidates.push(p_tgt2);
                    }
                }
            }

            candidates
                .into_iter()
                .filter_map(|best_p| {
                    if !point_on_segment_2d(best_p, p1_2, p2_2) {
                        return None;
                    }
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }

        TangentObject::Ellipse { .. } | TangentObject::EllipseArc { .. } => {
            let ell = target_to_ellipse2d(target, plane)?;

            // Center lies on both `s2 + r * n2` and `pt + sign * r * n_hat`
            // (for `sign ∈ {+1, -1}`), i.e. `r * (n2 - sign * n_hat) = pt - s2`.
            // Solving `(n2 - sign * n_hat) × (pt - s2) = 0` is smooth and free
            // of the `n2 × n_hat == 0` singularity when the ellipse normal is
            // parallel to `n2`.
            let n_steps = 144;
            let dt = std::f64::consts::TAU / (n_steps as f64);
            let mut candidates: Vec<DVec2> = Vec::new();
            let mut push_unique = |pt: DVec2| {
                if !candidates
                    .iter()
                    .any(|p| (*p - pt).length_squared() < 1e-8)
                {
                    candidates.push(pt);
                }
            };

            for sign in [1.0_f64, -1.0_f64] {
                let eval_g = |t: f64| -> f64 {
                    let pt = ell.point_at(t);
                    let n_hat = ell.normal_at(t);
                    let v = n2 - n_hat * sign;
                    let delta = pt - s2;
                    v.x * delta.y - v.y * delta.x
                };
                let try_root = |t: f64| -> Option<DVec2> {
                    let pt = ell.point_at(t);
                    let n_hat = ell.normal_at(t);
                    let v = n2 - n_hat * sign;
                    let v_len_sq = v.length_squared();
                    if v_len_sq <= 1e-12 {
                        return None;
                    }
                    let delta = pt - s2;
                    let r = delta.dot(v) / v_len_sq;
                    if !r.is_finite() || r.abs() <= 1e-4 || r.abs() >= 1e8 {
                        return None;
                    }
                    let center = s2 + n2 * r;
                    let err = ((center - pt).length() - r.abs()).abs();
                    (err < 1e-3).then_some(pt)
                };

                for i in 0..n_steps {
                    let t_a = i as f64 * dt;
                    let t_b = (i + 1) as f64 * dt;
                    let g_a = eval_g(t_a);
                    let g_b = eval_g(t_b);

                    if g_a.abs() < 1e-12 {
                        if let Some(pt) = try_root(t_a) {
                            push_unique(pt);
                        }
                        continue;
                    }

                    if g_a.signum() != g_b.signum() {
                        let mut lo = t_a;
                        let mut hi = t_b;
                        let mut best_t = (lo + hi) * 0.5;
                        for _ in 0..24 {
                            let mid = (lo + hi) * 0.5;
                            let g_m = eval_g(mid);
                            best_t = mid;
                            if g_m.abs() < 1e-12 {
                                break;
                            }
                            if g_m.signum() == g_a.signum() {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        if let Some(pt) = try_root(best_t) {
                            push_unique(pt);
                        }
                    }
                }
            }

            candidates
                .into_iter()
                .filter_map(|best_p| {
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    if !target.contains_point(tgt_world) {
                        return None;
                    }
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }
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
mod acad_flow_tests {
    use super::*;

    fn keywords(cmd: &ArcCommand) -> Vec<String> {
        cmd.options().into_iter().map(|o| o.keyword).collect()
    }

    fn p(x: f64, y: f64) -> DVec3 {
        DVec3::new(x, y, 0.0)
    }

    fn committed_arc(res: CmdResult) -> CadArc {
        match res {
            CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Arc(a))) => a,
            _ => panic!("expected a committed arc"),
        }
    }

    #[test]
    fn prompts_follow_compatible_keywords() {
        let mut cmd = ArcCommand::new();
        assert_eq!(keywords(&cmd), ["C"]);
        cmd.on_point(p(0.0, 0.0));
        assert_eq!(keywords(&cmd), ["C", "E"]);
        assert!(matches!(cmd.on_text_input("C"), Some(CmdResult::NeedPoint)));
        assert!(keywords(&cmd).is_empty(), "centre pick has no keywords");
        cmd.on_point(p(5.0, 0.0));
        assert_eq!(keywords(&cmd), ["A", "L"]);

        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_text_input("E");
        cmd.on_point(p(10.0, 0.0));
        assert_eq!(keywords(&cmd), ["A", "D", "R"]);
    }

    #[test]
    fn three_points_make_an_arc() {
        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_point(p(5.0, 5.0));
        let arc = committed_arc(cmd.on_point(p(10.0, 0.0)));
        assert!((arc.radius - 5.0).abs() < 1e-9);
        assert!((arc.center.x - 5.0).abs() < 1e-9 && arc.center.y.abs() < 1e-9);
    }

    #[test]
    fn center_first_then_start_and_end() {
        let mut cmd = ArcCommand::new();
        cmd.on_text_input("C");
        cmd.on_point(p(5.0, 0.0));
        cmd.on_point(p(10.0, 0.0));
        assert_eq!(keywords(&cmd), ["A", "L"]);
        let arc = committed_arc(cmd.on_point(p(5.0, 10.0)));
        assert!((arc.radius - 5.0).abs() < 1e-9);
        assert!(arc.start_angle.abs() < 1e-9);
        assert!((arc.end_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }

    #[test]
    fn start_center_angle_and_chord_length_typed() {
        let mut cmd = ArcCommand::new();
        cmd.on_point(p(10.0, 0.0));
        cmd.on_text_input("C");
        cmd.on_point(p(5.0, 0.0));
        cmd.on_text_input("A");
        let arc = committed_arc(cmd.on_text_input("90").expect("angle consumed"));
        assert!((arc.end_angle - arc.start_angle - std::f64::consts::FRAC_PI_2).abs() < 1e-9);

        let mut cmd = ArcCommand::new();
        cmd.on_point(p(10.0, 0.0));
        cmd.on_text_input("C");
        cmd.on_point(p(5.0, 0.0));
        cmd.on_text_input("L");
        // Chord 10 on radius 5: a semicircle.
        let arc = committed_arc(cmd.on_text_input("10").expect("length consumed"));
        assert!((arc.end_angle - arc.start_angle - std::f64::consts::PI).abs() < 1e-9);
    }

    #[test]
    fn start_end_then_radius_direction_and_angle() {
        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_text_input("E");
        cmd.on_point(p(10.0, 0.0));
        cmd.on_text_input("R");
        let arc = committed_arc(cmd.on_text_input("5").expect("radius consumed"));
        assert!((arc.radius - 5.0).abs() < 1e-9);

        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_text_input("E");
        cmd.on_point(p(10.0, 0.0));
        cmd.on_text_input("D");
        // Tangent straight up at the start: a semicircle over the chord.
        let arc = committed_arc(cmd.on_text_input("90").expect("direction consumed"));
        assert!((arc.radius - 5.0).abs() < 1e-6);

        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_text_input("E");
        cmd.on_point(p(10.0, 0.0));
        cmd.on_text_input("A");
        let arc = committed_arc(cmd.on_text_input("180").expect("angle consumed"));
        assert!((arc.radius - 5.0).abs() < 1e-6);

        // Centre pick after start / end.
        let mut cmd = ArcCommand::new();
        cmd.on_point(p(0.0, 0.0));
        cmd.on_text_input("E");
        cmd.on_point(p(10.0, 0.0));
        let arc = committed_arc(cmd.on_point(p(5.0, 0.0)));
        assert!((arc.radius - 5.0).abs() < 1e-9);
    }

    #[test]
    fn enter_at_start_continues_from_last_entity() {
        let mut cmd = ArcCommand::new();
        assert!(matches!(cmd.on_enter(), CmdResult::Dispatch(c) if c == "ARC_CONT"));
    }

    #[test]
    fn arc_3p_fluid_tangent_between_two_circles() {
        let mut cmd = Arc3PCommand::new();
        let c1 = TangentObject::Circle {
            center: DVec3::new(-20.0, 0.0, 0.0),
            radius: 10.0,
        };
        let c2 = TangentObject::Circle {
            center: DVec3::new(20.0, 0.0, 0.0),
            radius: 10.0,
        };
        // Pick 1: Tangent on circle 1
        let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-20.0, 10.0, 0.0), Some(c1)));
        assert!(matches!(r1, Some(CmdResult::NeedPoint)));

        // Pick 2: Middle pass-through point
        let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 10.0, 0.0), None));
        assert!(matches!(r2, Some(CmdResult::NeedPoint)));

        // Live preview with tangent on circle 2
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(20.0, 10.0, 0.0), Some(c2));
        assert!(!preview.is_empty(), "Live preview should generate arc wire");

        // Pick 3: Tangent on circle 2
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(20.0, 10.0, 0.0), Some(c2)));
        let arc = committed_arc(r3.expect("command completed"));
        // The arc must pass through (0, 10)
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        let dist_to_mid = (center - DVec3::new(0.0, 10.0, 0.0)).length();
        assert!((dist_to_mid - arc.radius).abs() < 1e-3);
        // The arc must be tangent to c1: |center - c1.center| = |arc.radius +- 10|
        let dist_to_c1 = (center - DVec3::new(-20.0, 0.0, 0.0)).length();
        assert!(
            (dist_to_c1 - (arc.radius + 10.0)).abs() < 1e-3
                || (dist_to_c1 - (arc.radius - 10.0).abs()).abs() < 1e-3
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_to_one_circle_and_two_points() {
        let mut cmd = Arc3PCommand::new();
        let c1 = TangentObject::Circle {
            center: DVec3::new(0.0, 0.0, 0.0),
            radius: 10.0,
        };
        // Pick 1: Point 1
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 20.0, 0.0), None));
        // Pick 2: Point 2
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(20.0, 20.0, 0.0), None));
        // Pick 3: Tangent on circle 1
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 10.0, 0.0), Some(c1)));
        let arc = committed_arc(r3.expect("command completed"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        // Passes through p1 and p2
        assert!(((center - DVec3::new(0.0, 20.0, 0.0)).length() - arc.radius).abs() < 1e-3);
        assert!(((center - DVec3::new(20.0, 20.0, 0.0)).length() - arc.radius).abs() < 1e-3);
    }

    #[test]
    fn arc_3p_fluid_tangent_ellipse_and_circle() {
        let mut cmd = Arc3PCommand::new();
        let e1 = TangentObject::Ellipse {
            center: DVec3::new(-30.0, 0.0, 0.0),
            major_axis: DVec3::new(20.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        let c2 = TangentObject::Circle {
            center: DVec3::new(30.0, 0.0, 0.0),
            radius: 10.0,
        };

        // Pick 1: Tangent on Ellipse 1
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
        // Pick 2: Middle point
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
        // Live preview with tangent on circle 2
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2));
        assert!(!preview.is_empty());
        // Pick 3: Tangent on circle 2
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
        let arc = committed_arc(r3.expect("command completed"));

        // Verify the arc's start point lies exactly on the ellipse!
        let arc_start = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let arc_end = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );

        // One of the endpoints must lie on the ellipse (x/20)^2 + (y/10)^2 = 1 (relative to center -30,0)
        let check_on_ellipse = |pt: DVec3| {
            let dx = pt.x - (-30.0);
            let dy = pt.y - 0.0;
            ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
        };
        let d_start = check_on_ellipse(arc_start);
        let d_end = check_on_ellipse(arc_end);
        assert!(
            d_start < 1e-3 || d_end < 1e-3,
            "One arc endpoint must lie on the ellipse: d_start={d_start}, d_end={d_end}"
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_ellipse_two_points_wrong_click_point() {
        let mut cmd = Arc3PCommand::new();
        let e1 = TangentObject::Ellipse {
            center: DVec3::new(0.0, 0.0, 0.0),
            major_axis: DVec3::new(20.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        // Point 1 and Point 2
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 30.0, 0.0), None));
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 30.0, 0.0), None));

        // Pick 3: Tangent on Ellipse 1 at the "wrong" place (e.g. bottom vertex (0, -10))
        // The real tangent solution closest to the points is near the top (0, 10).
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, -10.0, 0.0), Some(e1)));
        let arc = committed_arc(r3.expect("command should find valid tangent arc"));

        // Verify the arc endpoints or contact point is tangent to the ellipse
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        // Must pass through p1 and p2
        assert!(((center - DVec3::new(-30.0, 30.0, 0.0)).length() - arc.radius).abs() < 1e-3);
        assert!(((center - DVec3::new(30.0, 30.0, 0.0)).length() - arc.radius).abs() < 1e-3);

        // One of the arc endpoints must touch the ellipse (x/20)^2 + (y/10)^2 = 1
        let arc_start = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let arc_end = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );
        let check_on_ellipse =
            |pt: DVec3| ((pt.x / 20.0).powi(2) + (pt.y / 10.0).powi(2) - 1.0).abs();
        let d_start = check_on_ellipse(arc_start);
        let d_end = check_on_ellipse(arc_end);
        assert!(
            d_start < 1e-3 || d_end < 1e-3,
            "Arc must terminate exactly on ellipse: d_start={d_start}, d_end={d_end}"
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_ellipse_and_circle_arbitrary_click() {
        let mut cmd = Arc3PCommand::new();
        let e1 = TangentObject::Ellipse {
            center: DVec3::new(-30.0, 0.0, 0.0),
            major_axis: DVec3::new(20.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        let c2 = TangentObject::Circle {
            center: DVec3::new(30.0, 0.0, 0.0),
            radius: 10.0,
        };

        // Pick 1: User clicks on the FAR side of the ellipse (-50, 0)
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-50.0, 0.0, 0.0), Some(e1)));
        // Pick 2: Middle point (0, 15)
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
        // Pick 3: Circle (30, 10)
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
        let arc = committed_arc(r3.expect("must find closest valid tangent arc"));

        let arc_start = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let arc_end = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );
        let check_on_ellipse = |pt: DVec3| {
            let dx = pt.x - (-30.0);
            let dy = pt.y - 0.0;
            ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
        };
        let d_start = check_on_ellipse(arc_start);
        let d_end = check_on_ellipse(arc_end);
        assert!(
            d_start < 1e-3 || d_end < 1e-3,
            "Arc must terminate exactly on ellipse: d_start={d_start}, d_end={d_end}"
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_two_tangents_then_point_all_endpoints_tangent() {
        let mut cmd = Arc3PCommand::new();
        let e1 = TangentObject::Ellipse {
            center: DVec3::new(-30.0, 0.0, 0.0),
            major_axis: DVec3::new(20.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        let c2 = TangentObject::Circle {
            center: DVec3::new(30.0, 0.0, 0.0),
            radius: 10.0,
        };

        // Pick 1: Tangent on Ellipse 1
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
        // Pick 2: Tangent on Circle 2
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 10.0, 0.0), Some(c2)));
        // Pick 3: Point in between (0, 15)
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
        let arc = committed_arc(r3.expect("command completed"));

        let arc_start = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let arc_end = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );

        let check_on_ellipse = |pt: DVec3| {
            let dx = pt.x - (-30.0);
            let dy = pt.y - 0.0;
            ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
        };
        let check_on_circle = |pt: DVec3| ((pt - DVec3::new(30.0, 0.0, 0.0)).length() - 10.0).abs();

        // BOTH endpoints must be tangent: one on ellipse 1, one on circle 2!
        let start_on_e1 = check_on_ellipse(arc_start) < 1e-3;
        let end_on_e1 = check_on_ellipse(arc_end) < 1e-3;
        let start_on_c2 = check_on_circle(arc_start) < 1e-3;
        let end_on_c2 = check_on_circle(arc_end) < 1e-3;

        assert!(
            (start_on_e1 && end_on_c2) || (start_on_c2 && end_on_e1),
            "Both arc endpoints must terminate tangentially on the respective curves! start: {arc_start:?}, end: {arc_end:?}"
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_two_ellipses() {
        let mut cmd = Arc3PCommand::new();
        let e1 = TangentObject::Ellipse {
            center: DVec3::new(-30.0, 0.0, 0.0),
            major_axis: DVec3::new(20.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        let e2 = TangentObject::Ellipse {
            center: DVec3::new(30.0, 0.0, 0.0),
            major_axis: DVec3::new(15.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.6,
        };

        // Pick 1: Tangent on Ellipse 1
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(-30.0, 10.0, 0.0), Some(e1)));
        // Pick 2: Tangent on Ellipse 2
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(30.0, 9.0, 0.0), Some(e2)));
        // Pick 3: Point in between (0, 15)
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 15.0, 0.0), None));
        let arc = committed_arc(r3.expect("command completed for two ellipses"));

        let arc_start = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let arc_end = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );

        let check_on_e1 = |pt: DVec3| {
            let dx = pt.x - (-30.0);
            let dy = pt.y - 0.0;
            ((dx / 20.0).powi(2) + (dy / 10.0).powi(2) - 1.0).abs()
        };
        let check_on_e2 = |pt: DVec3| {
            let dx = pt.x - 30.0;
            let dy = pt.y - 0.0;
            ((dx / 15.0).powi(2) + (dy / 9.0).powi(2) - 1.0).abs()
        };

        let start_on_e1 = check_on_e1(arc_start) < 1e-3;
        let end_on_e1 = check_on_e1(arc_end) < 1e-3;
        let start_on_e2 = check_on_e2(arc_start) < 1e-3;
        let end_on_e2 = check_on_e2(arc_end) < 1e-3;

        assert!(
            (start_on_e1 && end_on_e2) || (start_on_e2 && end_on_e1),
            "Both endpoints must terminate tangentially on the respective ellipses! start: {arc_start:?}, end: {arc_end:?}"
        );
    }

    #[test]
    fn arc_cont_tangent_to_circle() {
        let s = DVec3::new(0.0, 0.0, 0.0);
        let tangent = DVec3::new(1.0, 0.0, 0.0);
        let mut cmd = ArcContCommand::new(s, tangent);

        let circle = TangentObject::Circle {
            center: DVec3::new(10.0, 10.0, 0.0),
            radius: 4.0,
        };

        let hit = DVec3::new(10.0, 6.0, 0.0);
        let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(circle)));
        let arc = committed_arc(result.expect("arc cont command completed with tangent circle"));

        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        let start_pt = DVec3::new(
            arc.center.x + arc.radius * arc.start_angle.cos(),
            arc.center.y + arc.radius * arc.start_angle.sin(),
            0.0,
        );
        let end_pt = DVec3::new(
            arc.center.x + arc.radius * arc.end_angle.cos(),
            arc.center.y + arc.radius * arc.end_angle.sin(),
            0.0,
        );
        assert!(start_pt.distance(s) < 1e-3 || end_pt.distance(s) < 1e-3);

        let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
        let circle_center = DVec3::new(10.0, 10.0, 0.0);
        assert!(
            (resolved.distance(circle_center) - 4.0).abs() < 1e-3,
            "resolved point must be on circle circumference"
        );

        let center_dist = center.distance(circle_center);
        let is_ext_tangent = (center_dist - (arc.radius + 4.0)).abs() < 1e-3;
        let is_int_tangent = (center_dist - (arc.radius - 4.0).abs()).abs() < 1e-3;
        assert!(
            is_ext_tangent || is_int_tangent,
            "Arc must be tangent to circle: center_dist={center_dist}, arc.radius={}",
            arc.radius
        );
    }

    #[test]
    fn arc_cont_tangent_to_line() {
        let s = DVec3::new(0.0, 0.0, 0.0);
        let tangent = DVec3::new(1.0, 0.0, 0.0);
        let mut cmd = ArcContCommand::new(s, tangent);

        let line = TangentObject::Line {
            p1: DVec3::new(-5.0, 10.0, 0.0),
            p2: DVec3::new(15.0, 10.0, 0.0),
        };

        let hit = DVec3::new(10.0, 10.0, 0.0);
        let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(line)));
        let arc = committed_arc(result.expect("arc cont completed with tangent line"));

        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        assert!(((center.y - 10.0).abs() - arc.radius).abs() < 1e-3);

        let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
        assert!(
            (resolved.y - 10.0).abs() < 1e-3,
            "resolved point must lie on the line"
        );
    }

    #[test]
    fn arc_cont_tangent_to_ellipse() {
        let s = DVec3::new(0.0, 0.0, 0.0);
        let tangent = DVec3::new(1.0, 0.0, 0.0);
        let mut cmd = ArcContCommand::new(s, tangent);

        let ell = TangentObject::Ellipse {
            center: DVec3::new(20.0, 10.0, 0.0),
            major_axis: DVec3::new(10.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };

        let hit = DVec3::new(15.0, 10.0, 0.0);
        let result = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(hit, Some(ell)));
        let _arc = committed_arc(result.expect("arc cont completed with tangent ellipse"));

        let resolved = cmd.resolved_anchor().expect("resolved anchor must exist");
        let dx = (resolved.x - 20.0) / 10.0;
        let dy = (resolved.y - 10.0) / 5.0;
        assert!(
            (dx * dx + dy * dy - 1.0).abs() < 1e-3,
            "resolved point must lie on ellipse"
        );
    }

    #[test]
    fn arc_3p_fluid_tangent_start_from_line() {
        let mut cmd = Arc3PCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };

        // Pick 1: Tangent on line y = 0
        let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
        assert!(matches!(r1, Some(CmdResult::NeedPoint)));

        // Pick 2: Pass-through point
        let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
        assert!(matches!(r2, Some(CmdResult::NeedPoint)));

        // Live preview at (2, 2, 0)
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(2.0, 2.0, 0.0), None);
        assert!(!preview.is_empty(), "Live preview must generate arc wire");
        assert!(
            preview[0]
                .tangent_geoms
                .iter()
                .any(|g| matches!(g, TangentGeom::Arc { .. })),
            "Preview must produce an analytical arc geometry"
        );

        // Pick 3: Second pass-through point
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));
        let arc = committed_arc(r3.expect("command completed"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

        // Expected center: (1.0, 1.25, 0.0), radius: 1.25
        assert!((center.x - 1.0).abs() < 1e-3);
        assert!((center.y - 1.25).abs() < 1e-3);
        assert!((arc.radius - 1.25).abs() < 1e-3);

        // Tangent to y = 0 line
        assert!((center.y.abs() - arc.radius).abs() < 1e-3);
        // Passes through (0, 2) and (2, 2)
        assert!(((center - DVec3::new(0.0, 2.0, 0.0)).length() - arc.radius).abs() < 1e-3);
        assert!(((center - DVec3::new(2.0, 2.0, 0.0)).length() - arc.radius).abs() < 1e-3);
    }

    #[test]
    fn arc_3p_fluid_tangent_end_at_line() {
        let mut cmd = Arc3PCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };

        // Pick 1: Point 1
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
        // Pick 2: Point 2
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));

        // Preview with tangent snap on line
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line));
        assert!(!preview.is_empty(), "Live preview must generate arc wire");
        assert!(
            preview[0]
                .tangent_geoms
                .iter()
                .any(|g| matches!(g, TangentGeom::Arc { .. })),
            "Preview must produce an analytical arc geometry"
        );

        // Pick 3: Tangent on line
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
        let arc = committed_arc(r3.expect("command completed"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

        assert!((center.x - 1.0).abs() < 1e-3);
        assert!((center.y - 1.25).abs() < 1e-3);
        assert!((arc.radius - 1.25).abs() < 1e-3);
    }

    #[test]
    fn arc_command_start_from_tangent_line() {
        let mut cmd = ArcCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };

        // Pick 1: Tangent snap to line
        let r1 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
        assert!(matches!(r1, Some(CmdResult::NeedPoint)));

        // Pick 2: Point
        let r2 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
        assert!(matches!(r2, Some(CmdResult::NeedPoint)));

        // Move to Pick 3: Live preview should show curved arc wire, NOT fallback straight line
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(2.0, 2.0, 0.0), None);
        assert!(!preview.is_empty(), "Live preview must exist");
        assert!(
            preview[0]
                .tangent_geoms
                .iter()
                .any(|g| matches!(g, TangentGeom::Arc { .. })),
            "Preview must produce an arc, not a straight fallback line"
        );

        // Pick 3: Point -> Must commit CadArc!
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));
        let arc = committed_arc(r3.expect("arc command must commit"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        assert!((center.y.abs() - arc.radius).abs() < 1e-3);
    }

    #[test]
    fn arc_command_end_at_tangent_line() {
        let mut cmd = ArcCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };

        // Pick 1: Point
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), None));
        // Pick 2: Point
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 2.0, 0.0), None));

        // Preview with tangent on line
        let preview = cmd.on_preview_wires_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line));
        assert!(!preview.is_empty());
        assert!(
            preview[0]
                .tangent_geoms
                .iter()
                .any(|g| matches!(g, TangentGeom::Arc { .. })),
            "Preview must produce an arc, not a straight fallback line"
        );

        // Pick 3: Tangent on line -> commits CadArc!
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(1.0, 0.0, 0.0), Some(line)));
        let arc = committed_arc(r3.expect("arc command must commit"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        assert!((center.y.abs() - arc.radius).abs() < 1e-3);
    }

    #[test]
    fn arc_3p_fluid_tangent_two_lines_and_point() {
        let mut cmd = Arc3PCommand::new();
        let line1 = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };
        let line2 = TangentObject::Line {
            p1: DVec3::new(0.0, -10.0, 0.0),
            p2: DVec3::new(0.0, 10.0, 0.0),
        };

        // Pick 1: Tangent on Line 1 (y = 0)
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(2.0, 0.0, 0.0), Some(line1)));
        // Pick 2: Point in first quadrant
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(
            DVec3::new(1.0 - (0.5_f64).sqrt(), 1.0 - (0.5_f64).sqrt(), 0.0),
            None,
        ));
        // Pick 3: Tangent on Line 2 (x = 0)
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 2.0, 0.0), Some(line2)));
        let arc = committed_arc(r3.expect("two-line arc command must commit"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

        // Center should be equidistant to both lines (x = y = radius)
        assert!((center.x.abs() - arc.radius).abs() < 1e-3);
        assert!((center.y.abs() - arc.radius).abs() < 1e-3);
    }

    #[test]
    fn arc_3p_fluid_tangent_line_and_circle() {
        let mut cmd = Arc3PCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-20.0, 0.0, 0.0),
            p2: DVec3::new(20.0, 0.0, 0.0),
        };
        let circle = TangentObject::Circle {
            center: DVec3::new(0.0, 10.0, 0.0),
            radius: 2.0,
        };

        // Pick 1: Tangent on line
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 0.0, 0.0), Some(line)));
        // Pick 2: Middle point
        cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(3.0, 4.0, 0.0), None));
        // Pick 3: Tangent on circle
        let r3 = cmd.tangent_input_mut().and_then(|c| c.on_point_with_tangent(DVec3::new(0.0, 8.0, 0.0), Some(circle)));
        let arc = committed_arc(r3.expect("line and circle arc must commit"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);

        // Distance from center to line must equal radius
        assert!((center.y.abs() - arc.radius).abs() < 1e-3);
        // Distance from center to circle must equal radius +- circle.radius
        let dist_to_circle = center.distance(DVec3::new(0.0, 10.0, 0.0));
        assert!(
            (dist_to_circle - (arc.radius + 2.0)).abs() < 1e-3
                || (dist_to_circle - (arc.radius - 2.0).abs()).abs() < 1e-3
        );
    }

    #[test]
    fn arc_commands_enable_tangent_to_lines() {
        let mut arc = ArcCommand::new();
        assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));
        let line = TangentObject::Line {
            p1: DVec3::new(-10.0, 0.0, 0.0),
            p2: DVec3::new(10.0, 0.0, 0.0),
        };
        assert!(matches!(
            arc.on_point_with_deferred(DVec3::new(0.0, 0.0, 0.0), Some(line), None),
            Some(CmdResult::NeedPoint)
        ));
        assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));
        assert!(matches!(
            arc.on_point_with_deferred(DVec3::new(2.0, 2.0, 0.0), None, None),
            Some(CmdResult::NeedPoint)
        ));
        assert!(arc.tangent_input().is_some_and(|t| t.tangent_to_lines()));

        let mut arc_center = ArcCommand::new();
        let _ = arc_center.on_text_input("C");
        assert!(!arc_center.tangent_input().is_some_and(|t| t.tangent_to_lines()));

        let arc_3p = Arc3PCommand::new();
        assert!(arc_3p.tangent_input().is_some_and(|t| t.tangent_to_lines()));

        let arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
        assert!(arc_cont.tangent_input().is_some_and(|t| t.tangent_to_lines()));
    }

    #[test]
    fn arc_command_deferred_dispatch_line_and_ellipse_tangency() {
        let mut cmd = ArcCommand::new();
        let line = TangentObject::Line {
            p1: DVec3::new(-20.0, 0.0, 0.0),
            p2: DVec3::new(20.0, 0.0, 0.0),
        };
        let ellipse = TangentObject::Ellipse {
            center: DVec3::new(0.0, 12.0, 0.0),
            major_axis: DVec3::new(4.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5, // semi-minor = 2.0 -> bottom point at (0, 10, 0)
        };

        // Pick 1: regular Tangent snap on line (deferred: None, matching Snapper::snap)
        let r1 = cmd.on_point_with_deferred(DVec3::new(0.0, 0.0, 0.0), Some(line), None);
        assert!(matches!(r1, Some(CmdResult::NeedPoint)));

        // Pick 2: plain point (no tangent, no deferred)
        let r2 = cmd.on_point_with_deferred(DVec3::new(4.0, 5.0, 0.0), None, None);
        assert!(matches!(r2, Some(CmdResult::NeedPoint)));

        // Live preview on Pick 3 with direct Tangent snap on ellipse (deferred: None)
        let preview =
            cmd.on_preview_wires_with_deferred(DVec3::new(0.0, 10.0, 0.0), Some(ellipse), None);
        assert!(
            preview
                .iter()
                .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
            "Live preview via on_preview_wires_with_deferred must emit an arc wire"
        );

        // Pick 3: commit via on_point_with_deferred (deferred: None)
        let r3 = cmd.on_point_with_deferred(DVec3::new(0.0, 10.0, 0.0), Some(ellipse), None);
        let arc = committed_arc(r3.expect("arc command must commit via on_point_with_deferred"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        assert!(
            (center.y.abs() - arc.radius).abs() < 1e-3,
            "arc must be tangent to y=0 line: center={center:?}, r={}",
            arc.radius
        );
    }

    #[test]
    fn arc_3p_deferred_dispatch_with_deferred_pick_and_direct_tangent() {
        let mut cmd = Arc3PCommand::new();
        let deferred_circle = crate::snap::DeferredPick {
            mode: crate::snap::DeferredMode::Tangent,
            curve: crate::snap::DeferredCurve::Circle {
                center: DVec3::new(-10.0, 0.0, 0.0),
                axis_x: DVec3::X,
                axis_y: DVec3::Y,
                radius: 4.0,
            },
            at: DVec3::new(-6.0, 0.0, 0.0),
        };
        let circle2 = TangentObject::Circle {
            center: DVec3::new(10.0, 0.0, 0.0),
            radius: 4.0,
        };

        // Pick 1: DeferredPick with tangent=None should convert curve to TangentObject
        let r1 = cmd.on_point_with_deferred(deferred_circle.at, None, Some(deferred_circle));
        assert!(matches!(r1, Some(CmdResult::NeedPoint)));
        // Pick 2: plain point
        let r2 = cmd.on_point_with_deferred(DVec3::new(0.0, 6.0, 0.0), None, None);
        assert!(matches!(r2, Some(CmdResult::NeedPoint)));
        // Preview + Pick 3: direct TangentObject with deferred=None
        let preview =
            cmd.on_preview_wires_with_deferred(DVec3::new(6.0, 0.0, 0.0), Some(circle2), None);
        assert!(
            preview
                .iter()
                .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
            "Arc3P live preview via on_preview_wires_with_deferred must emit an arc wire"
        );
        let r3 = cmd.on_point_with_deferred(DVec3::new(6.0, 0.0, 0.0), Some(circle2), None);
        let arc = committed_arc(r3.expect("Arc3P must commit via on_point_with_deferred"));
        let center = DVec3::new(arc.center.x, arc.center.y, arc.center.z);
        let d1 = center.distance(DVec3::new(-10.0, 0.0, 0.0));
        let d2 = center.distance(DVec3::new(10.0, 0.0, 0.0));
        assert!(
            (d1 - (arc.radius + 4.0)).abs() < 1e-2 || (d1 - (arc.radius - 4.0).abs()).abs() < 1e-2
        );
        assert!(
            (d2 - (arc.radius + 4.0)).abs() < 1e-2 || (d2 - (arc.radius - 4.0).abs()).abs() < 1e-2
        );
    }

    #[test]
    fn arc_cont_deferred_dispatch_tangent_to_line_and_circle() {
        // Tangent to line y = 10 from origin with horizontal start tangent (+X)
        let mut cmd = ArcContCommand::new(DVec3::ZERO, DVec3::X);
        let line = TangentObject::Line {
            p1: DVec3::new(-20.0, 10.0, 0.0),
            p2: DVec3::new(20.0, 10.0, 0.0),
        };
        let preview =
            cmd.on_preview_wires_with_deferred(DVec3::new(4.0, 10.0, 0.0), Some(line), None);
        assert!(
            preview
                .iter()
                .any(|w| w.tangent_geoms.iter().any(|g| matches!(g, TangentGeom::Arc { .. }))),
            "ArcCont live preview via on_preview_wires_with_deferred must emit an arc wire"
        );
        let res = cmd.on_point_with_deferred(DVec3::new(4.0, 10.0, 0.0), Some(line), None);
        let arc = committed_arc(res.expect("ArcCont must commit via on_point_with_deferred"));
        assert!((arc.radius - 5.0).abs() < 1e-3, "expected R=5, got {}", arc.radius);
        assert!(
            (arc.center.y - 5.0).abs() < 1e-3,
            "expected center y=5, got {}",
            arc.center.y
        );
        let resolved = cmd
            .point_step_details()
            .and_then(|d| d.resolved_anchor())
            .expect("ArcCont must report resolved tangent endpoint");
        assert!((resolved.y - 10.0).abs() < 1e-3);
    }

    #[test]
    fn solve_ellipse_ppc_finds_symmetric_top_and_bottom_solutions() {
        let ell = Ellipse2D::new(DVec2::ZERO, DVec2::new(10.0, 0.0), 1.0, 0.5);
        // Exact symmetric chord: perpendicular bisector is vertical (x = 0),
        // parallel to the ellipse normal at top (0, 5) and bottom (0, -5).
        for (p1, p2) in [
            (DVec2::new(-15.0, 0.0), DVec2::new(15.0, 0.0)),
            (DVec2::new(-14.8, 0.0), DVec2::new(15.0, 0.0)),
        ] {
            let top = solve_ellipse_ppc(&ell, p1, p2, DVec2::new(0.0, 5.0))
                .expect("top tangent solution must exist");
            assert!(
                top.y > 4.8,
                "hint on top must pick top solution, got {top:?} for chord {p1:?}..{p2:?}"
            );
            let bottom = solve_ellipse_ppc(&ell, p1, p2, DVec2::new(0.0, -5.0))
                .expect("bottom tangent solution must exist");
            assert!(
                bottom.y < -4.8,
                "hint on bottom must pick bottom solution, got {bottom:?} for chord {p1:?}..{p2:?}"
            );
        }
    }

    #[test]
    fn solve_tangent_continue_ellipse_finds_symmetric_top_and_bottom_solutions() {
        let plane = WorkingPlane::default();
        for cx in [0.0, 0.2] {
            let ell = TangentObject::Ellipse {
                center: DVec3::new(cx, 10.0, 0.0),
                major_axis: DVec3::new(6.0, 0.0, 0.0),
                normal: DVec3::Z,
                minor_axis_ratio: 0.5, // semi-minor = 3 -> bottom y=7, top y=13
            };
            let (_, r_top, _, _, tgt_top) = solve_tangent_continue(
                DVec3::ZERO,
                DVec3::X,
                ell,
                DVec3::new(cx, 13.0, 0.0),
                false,
                plane,
            )
            .expect("top tangent continue solution must exist");
            assert!(
                tgt_top.y > 12.5,
                "top hint must stay on top of ellipse (cx={cx}), got {tgt_top:?} (r={r_top})"
            );

            let (_, r_bot, _, _, tgt_bot) = solve_tangent_continue(
                DVec3::ZERO,
                DVec3::X,
                ell,
                DVec3::new(cx, 7.0, 0.0),
                false,
                plane,
            )
            .expect("bottom tangent continue solution must exist");
            assert!(
                tgt_bot.y < 7.5,
                "bottom hint must stay on bottom of ellipse (cx={cx}), got {tgt_bot:?} (r={r_bot})"
            );
        }
    }

    #[test]
    fn preview_tangent_state_reports_proposed_arc_endpoint() {
        // ArcCommand: P1=(-15, 0), P2=(15, 0), Pick 3 hovering near top-right
        // of horizontal ellipse (a=10, b=5) -> exact tangent endpoint is (0, 5).
        let ellipse = TangentObject::Ellipse {
            center: DVec3::ZERO,
            major_axis: DVec3::new(10.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
        };
        let mut arc = ArcCommand::new();
        arc.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
        arc.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
        let _ = arc.on_preview_wires_with_deferred(
            DVec3::new(4.0, 4.5, 0.0),
            Some(ellipse),
            None,
        );
        match arc.tangent_input().map(|t| t.preview_tangent_state()) {
            Some(PreviewTangentState::Contact(pt)) => {
                assert!(
                    (pt - DVec3::new(0.0, 5.0, 0.0)).length() < 1e-3,
                    "expected solved endpoint (0, 5, 0), got {pt:?}"
                );
            }
            other => panic!("expected Contact, got {other:?}"),
        }
        // Hovering a non-tangent point resets to Unresolved.
        let _ = arc.on_preview_wires_with_deferred(DVec3::new(0.0, 8.0, 0.0), None, None);
        assert_eq!(
            arc.tangent_input().map(|t| t.preview_tangent_state()),
            Some(PreviewTangentState::Unresolved)
        );

        // Arc3PCommand: same geometry.
        let mut arc_3p = Arc3PCommand::new();
        arc_3p.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
        arc_3p.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
        let _ = arc_3p.on_preview_wires_with_deferred(
            DVec3::new(-3.0, -4.7, 0.0),
            Some(ellipse),
            None,
        );
        match arc_3p.tangent_input().map(|t| t.preview_tangent_state()) {
            Some(PreviewTangentState::Contact(pt_3p)) => {
                assert!(
                    (pt_3p - DVec3::new(0.0, -5.0, 0.0)).length() < 1e-3,
                    "expected solved endpoint (0, -5, 0), got {pt_3p:?}"
                );
            }
            other => panic!("expected Contact, got {other:?}"),
        }

        // ArcContCommand: continuing from origin (+X) tangent to line y = 10 -> endpoint (0, 10).
        let line = TangentObject::Line {
            p1: DVec3::new(-20.0, 10.0, 0.0),
            p2: DVec3::new(20.0, 10.0, 0.0),
        };
        let mut arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
        let _ = arc_cont.on_preview_wires_with_deferred(
            DVec3::new(6.0, 10.0, 0.0),
            Some(line),
            None,
        );
        match arc_cont.tangent_input().map(|t| t.preview_tangent_state()) {
            Some(PreviewTangentState::Contact(pt_cont)) => {
                assert!(
                    (pt_cont - DVec3::new(0.0, 10.0, 0.0)).length() < 1e-3,
                    "expected solved endpoint (0, 10, 0), got {pt_cont:?}"
                );
            }
            other => panic!("expected Contact, got {other:?}"),
        }
    }

    #[test]
    fn tangent_rejects_invisible_extensions_and_trimmed_arcs() {
        // 1. Finite line segment [10, 0]..[20, 0]: tangent for P1=(-1, 2), P2=(1, 2)
        // lies at (0, 0) on the invisible extension -> must be Rejected.
        let short_line = TangentObject::Line {
            p1: DVec3::new(10.0, 0.0, 0.0),
            p2: DVec3::new(20.0, 0.0, 0.0),
        };
        let mut arc = ArcCommand::new();
        arc.on_point_with_deferred(DVec3::new(-1.0, 2.0, 0.0), None, None);
        arc.on_point_with_deferred(DVec3::new(1.0, 2.0, 0.0), None, None);
        let _ = arc.on_preview_wires_with_deferred(
            DVec3::new(12.0, 0.0, 0.0),
            Some(short_line),
            None,
        );
        assert_eq!(
            arc.tangent_input().map(|t| t.preview_tangent_state()),
            Some(PreviewTangentState::Rejected)
        );
        // Click with rejected tangent returns None so the viewport falls back
        // to the unsnapped cursor instead of snapping to nearest on the line.
        assert!(arc
            .on_point_with_deferred(DVec3::new(12.0, 0.0, 0.0), Some(short_line), None)
            .is_none());

        // ArcContCommand against short line [5, 10]..[20, 10] (contact (0, 10) is off segment)
        let short_top_line = TangentObject::Line {
            p1: DVec3::new(5.0, 10.0, 0.0),
            p2: DVec3::new(20.0, 10.0, 0.0),
        };
        let mut arc_cont = ArcContCommand::new(DVec3::ZERO, DVec3::X);
        let _ = arc_cont.on_preview_wires_with_deferred(
            DVec3::new(8.0, 10.0, 0.0),
            Some(short_top_line),
            None,
        );
        assert_eq!(
            arc_cont.tangent_input().map(|t| t.preview_tangent_state()),
            Some(PreviewTangentState::Rejected)
        );
        assert!(arc_cont
            .on_point_with_deferred(DVec3::new(8.0, 10.0, 0.0), Some(short_top_line), None)
            .is_none());

        // 2. Trimmed circular arc spanning only [0.1, 0.8] (neither (0, 5) nor (0, -5) visible)
        let trimmed_arc = TangentObject::Arc {
            center: DVec3::ZERO,
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            radius: 5.0,
            start_angle: 0.1,
            end_angle: 0.8,
        };
        let mut arc2 = ArcCommand::new();
        arc2.on_point_with_deferred(DVec3::new(-15.0, 0.0, 0.0), None, None);
        arc2.on_point_with_deferred(DVec3::new(15.0, 0.0, 0.0), None, None);
        let _ = arc2.on_preview_wires_with_deferred(
            DVec3::new(4.0, 3.0, 0.0),
            Some(trimmed_arc),
            None,
        );
        assert_eq!(
            arc2.tangent_input().map(|t| t.preview_tangent_state()),
            Some(PreviewTangentState::Rejected)
        );

        // When the bottom half [PI, TAU] IS visible, even a hint near the missing top
        // selects the visible bottom tangent (0, -5) rather than the trimmed gap.
        let bottom_arc = TangentObject::Arc {
            center: DVec3::ZERO,
            axis_x: DVec3::X,
            axis_y: DVec3::Y,
            radius: 5.0,
            start_angle: std::f64::consts::PI,
            end_angle: TAU,
        };
        let _ = arc2.on_preview_wires_with_deferred(
            DVec3::new(4.0, 3.0, 0.0),
            Some(bottom_arc),
            None,
        );
        match arc2.tangent_input().map(|t| t.preview_tangent_state()) {
            Some(PreviewTangentState::Contact(pt)) => {
                assert!(
                    (pt - DVec3::new(0.0, -5.0, 0.0)).length() < 1e-3,
                    "must pick visible bottom arc contact (0, -5), got {pt:?}"
                );
            }
            other => panic!("expected visible Contact on bottom arc, got {other:?}"),
        }

        // 3. Trimmed elliptical arc spanning only [0.1, 0.8] -> neither top nor bottom visible.
        let trimmed_ellipse = TangentObject::EllipseArc {
            center: DVec3::ZERO,
            major_axis: DVec3::new(10.0, 0.0, 0.0),
            normal: DVec3::Z,
            minor_axis_ratio: 0.5,
            start_param: 0.1,
            end_param: 0.8,
        };
        let _ = arc2.on_preview_wires_with_deferred(
            DVec3::new(8.0, 3.0, 0.0),
            Some(trimmed_ellipse),
            None,
        );
        assert_eq!(
            arc2.tangent_input().map(|t| t.preview_tangent_state()),
            Some(PreviewTangentState::Rejected)
        );
    }
}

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
