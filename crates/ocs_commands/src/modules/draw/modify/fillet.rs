// Fillet / Chamfer — ribbon definitions + full command implementations.
//
// FILLET (F):
//   Picks lines, arcs, polyline segments, circles, ellipses, splines, rays and xlines.
//   Computes a tangent arc of radius R and trims the open entities.
//   R=0 just extends/trims to the exact intersection (sharp corner).
//
// CHAMFER (CHA):
//   Pick lines, rays, xlines or two straight sides of a polyline corner.
//   Finds intersection, backs off dist1 along line 1 and dist2 along line 2.

use document::entities::{Arc as ArcEnt, Line as LineEnt, LwPolyline, LwVertex};

// Shared plane geometry, from opencadkernel via the local adapters.
use super::geom::{entity_wire_pts, line_line as ll, normalize_angle as norm_angle};
use crate::t;
use document::entities::EntityCommon;
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{
    circle_circle_points as circle_circle_pts, fillet_between_rays, fillets_between, line_circle,
    Arc as KernelArc, Curve as KernelCurve, Fillet as KernelFillet, Line as KernelLine, Tolerance,
};

const TAU: f64 = std::f64::consts::TAU;

/// How close two positions must be to count as one while a fillet is being
/// placed. Loose enough to survive the rounding in a drawing's stored
/// coordinates, tight enough not to merge two distinct candidate centres.
const FILLET_TOLERANCE: f64 = 1.0e-9;

use crate::command::{CadCommand, CmdResult};
use crate::modules::draw::defaults;
use crate::modules::IconKind;
use crate::scene::model::wire_model::WireModel;

use super::corner_plane::{laid_flat, side_plane};
use super::entity_index::ModifyEntityIndex;
use super::trim::ProjectionFrame;
use crate::command::result::DocumentEdit;

mod chamfer;
mod polyline;

pub use self::chamfer::*;
use self::polyline::*;

// ── Dropdown constants ─────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "fillet_chamfer";

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    (
        "FILLET",
        "Fillet",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/fillet.svg")),
    ),
    (
        "CHAMFER",
        "Chamfer",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/chamfer.svg")),
    ),
    (
        "BLEND",
        "Blend Curves",
        IconKind::Svg(include_bytes!("../../../../../../assets/icons/blend.svg")),
    ),
];

// ══════════════════════════════════════════════════════════════════════════
// Geometry
// ══════════════════════════════════════════════════════════════════════════

/// Extract coords and unit direction for a Line entity.
fn line_geom(l: &LineEnt) -> ([f64; 2], [f64; 2], [f64; 2], f64) {
    let p1 = [l.start.x, l.start.y];
    let p2 = [l.end.x, l.end.y];
    let dx = p2[0] - p1[0];
    let dy = p2[1] - p1[1];
    let len = (dx * dx + dy * dy).sqrt().max(1e-12);
    (p1, p2, [dx / len, dy / len], len)
}

/// Project click onto line, returning t ∈ ℝ.
fn project_click(click: [f64; 2], p1: [f64; 2], unit: [f64; 2]) -> f64 {
    (click[0] - p1[0]) * unit[0] + (click[1] - p1[1]) * unit[1]
}

// ── Fillet ─────────────────────────────────────────────────────────────────
/// Fillet two parallel lines with a semicircle tangent to both.
///
/// The current FILLET radius is intentionally ignored for parallel lines:
/// the effective radius is half the perpendicular distance between them.
///
/// The endpoint of the first line nearest its pick determines where the
/// semicircle is placed. The second line is trimmed or extended to the
/// corresponding perpendicular tangent point.
fn fillet_parallel_lines(
    l1: &LineEnt,
    click1: [f64; 2],
    l2: &LineEnt,
    click2: [f64; 2],
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let (p1, p2, u1, len1) = line_geom(l1);
    let (p3, _p4, u2, len2) = line_geom(l2);

    if len1 <= 1.0e-12 || len2 <= 1.0e-12 {
        return None;
    }

    // This helper is only for parallel / anti-parallel lines.
    let cross = u1[0] * u2[1] - u1[1] * u2[0];
    if cross.abs() > 1.0e-6 {
        return None;
    }

    // The pick on the first line determines which end receives the round.
    let dist_sq = |a: [f64; 2], b: [f64; 2]| {
        let dx = a[0] - b[0];
        let dy = a[1] - b[1];
        dx * dx + dy * dy
    };

    let (tangent1, other1) = if dist_sq(click1, p1) <= dist_sq(click1, p2) {
        (p1, p2)
    } else {
        (p2, p1)
    };

    // Unit normal to line 1. Project tangent1 perpendicularly onto line 2.
    let normal = [-u1[1], u1[0]];
    let separation = (p3[0] - tangent1[0]) * normal[0] + (p3[1] - tangent1[1]) * normal[1];

    if separation.abs() <= 1.0e-9 {
        // Coincident lines do not define a useful semicircle.
        return None;
    }

    let tangent2 = [
        tangent1[0] + normal[0] * separation,
        tangent1[1] + normal[1] * separation,
    ];

    let centre = [
        (tangent1[0] + tangent2[0]) * 0.5,
        (tangent1[1] + tangent2[1]) * 0.5,
    ];

    let radius = separation.abs() * 0.5;

    // Keep the existing part of each selected line and trim/extend the picked
    // end to its tangent point.
    let new_l1 = trim_line_to_point(l1, tangent1, click1)?;
    let new_l2 = trim_line_to_point(l2, tangent2, click2)?;

    // The semicircle must bulge away from the retained portion of line 1.
    // `other1 - tangent1` points back into the line, so negate it.
    let keep = [other1[0] - tangent1[0], other1[1] - tangent1[1]];
    let keep_len = (keep[0] * keep[0] + keep[1] * keep[1]).sqrt();

    if keep_len <= 1.0e-12 {
        return None;
    }

    let bulge_dir = [-keep[0] / keep_len, -keep[1] / keep_len];

    let a1 = norm_angle((tangent1[1] - centre[1]).atan2(tangent1[0] - centre[0]));
    let a2 = norm_angle((tangent2[1] - centre[1]).atan2(tangent2[0] - centre[0]));

    // Between two antipodal points there are two possible semicircles.
    // Determine which CCW orientation bulges toward the selected end.
    let midpoint_angle = a1 + std::f64::consts::FRAC_PI_2;
    let midpoint_dir = [midpoint_angle.cos(), midpoint_angle.sin()];

    let candidate_matches = midpoint_dir[0] * bulge_dir[0] + midpoint_dir[1] * bulge_dir[1] >= 0.0;

    let (start_angle, end_angle) = if candidate_matches {
        (a1, a2)
    } else {
        (a2, a1)
    };

    let mut arc = ArcEnt::new();
    arc.common = l1.common.clone();
    arc.common.handle = Handle::NULL;
    arc.center = Vector3::new(centre[0], centre[1], l1.start.z);
    arc.radius = radius;
    arc.start_angle = start_angle;
    arc.end_angle = end_angle;

    Some((
        EntityType::Line(new_l1),
        EntityType::Line(new_l2),
        Some(EntityType::Arc(arc)),
    ))
}
/// Compute fillet: trim l1/l2 and insert a tangent arc of `radius`.
/// Returns (trimmed_l1, trimmed_l2, fillet_arc).
fn compute_fillet(
    l1: &LineEnt,
    click1: [f64; 2],
    l2: &LineEnt,
    click2: [f64; 2],
    radius: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let (p1, p2, u1, _len1) = line_geom(l1);
    let (p3, p4, u2, _len2) = line_geom(l2);

    // Parallel lines are a special FILLET case: there is no intersection.
    // Build the tangent semicircle directly, temporarily ignoring the
    // configured radius.
    let cross = u1[0] * u2[1] - u1[1] * u2[0];

    if cross.abs() <= 1.0e-6 {
        return fillet_parallel_lines(l1, click1, l2, click2);
    }

    // Intersection of infinite non-parallel lines.
    let (t_p, _u_p) = ll(p1[0], p1[1], u1[0], u1[1], p3[0], p3[1], u2[0], u2[1])?;

    // Intersection point
    let px = p1[0] + t_p * u1[0];
    let py = p1[1] + t_p * u1[1];

    // Direction from P toward each click (the "keep" side)
    let picked_side = |click: [f64; 2], a: [f64; 2], b: [f64; 2], unit: [f64; 2]| {
        let picked = project_click(click, [px, py], unit);
        if picked.abs() > 1e-9 {
            picked
        } else {
            // Clicking exactly on the intersection is common when the two
            // entities already meet. Fall back to the existing segment's
            // midpoint so entity start/end storage order cannot flip the side
            // FILLET keeps (#616).
            project_click([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], [px, py], unit)
        }
    };
    let s1 = picked_side(click1, p1, p2, u1); // positive = along u1
    let s2 = picked_side(click2, p3, p4, u2);
    let dir1 = if s1 >= 0.0 {
        [u1[0], u1[1]]
    } else {
        [-u1[0], -u1[1]]
    };
    let dir2 = if s2 >= 0.0 {
        [u2[0], u2[1]]
    } else {
        [-u2[0], -u2[1]]
    };

    let z = l1.start.z;

    if radius < 1e-9 {
        // r = 0: extend/trim the endpoint opposite each clicked keep-side.
        // The old path chose by the sign of t_p/u_p, so reversing an entity's
        // stored direction changed the result and an intersection at its start
        // could collapse the whole line (#616).
        let intersection = [px, py];
        let new_l1 = trim_to_xy(l1, intersection, dir1, u1)?;
        let new_l2 = trim_to_xy(l2, intersection, dir2, u2)?;
        return Some((EntityType::Line(new_l1), EntityType::Line(new_l2), None));
    }

    let rounded = fillet_between_rays([px, py], dir1, dir2, radius)?;

    // Trim each line back to where the arc meets it.
    let new_l1 = trim_to_xy(l1, rounded.tangent1, dir1, u1)?;
    let new_l2 = trim_to_xy(l2, rounded.tangent2, dir2, u2)?;

    let mut arc = ArcEnt::new();
    arc.common = l1.common.clone();
    arc.common.handle = Handle::NULL;
    arc.center = Vector3::new(rounded.centre[0], rounded.centre[1], z);
    arc.radius = radius;
    arc.start_angle = rounded.start_angle;
    arc.end_angle = rounded.end_angle;

    Some((
        EntityType::Line(new_l1),
        EntityType::Line(new_l2),
        Some(EntityType::Arc(arc)),
    ))
}

/// Move the endpoint opposite the selected keep-side to the tangent point.
fn trim_to_xy(orig: &LineEnt, tangent: [f64; 2], dir: [f64; 2], unit: [f64; 2]) -> Option<LineEnt> {
    let z = orig.start.z;
    let mut l = orig.clone();
    l.common.handle = Handle::NULL;

    // dir is positive along unit → keep the portion beyond the tangent in that direction
    // dir positive: keep from t_tan to +∞ (i.e. set start to tangent point)
    // dir negative: keep from -∞ to t_tan (i.e. set end to tangent point)
    let dot = dir[0] * unit[0] + dir[1] * unit[1]; // +1 or -1

    // The kept part runs from the tangent point on along `dir` to the far
    // end. A tangent point past that end means the radius or distance is
    // larger than the line; moving the end there would flip the line.
    let far = if dot > 0.0 { orig.end } else { orig.start };
    let room = (far.x - tangent[0]) * dir[0] + (far.y - tangent[1]) * dir[1];
    let length = (orig.end.x - orig.start.x).hypot(orig.end.y - orig.start.y);
    if room < -1e-9 * (1.0 + length) {
        return None;
    }

    if dot > 0.0 {
        // keep from tangent to end → move start to tangent point
        l.start = Vector3::new(tangent[0], tangent[1], z);
    } else {
        // keep from start to tangent → move end to tangent point
        l.end = Vector3::new(tangent[0], tangent[1], z);
    }
    Some(l)
}

// ── Arc geometry helpers ───────────────────────────────────────────────────

/// Extract center, radius, start/end angle (radians), elevation from an arc.
fn arc_geom(a: &ArcEnt) -> ([f64; 2], f64, f64, f64, f64) {
    (
        [a.center.x, a.center.y],
        a.radius,
        a.start_angle,
        a.end_angle,
        a.center.z,
    )
}

/// Return the CCW angular span from `start` to `end`.
fn arc_span(start: f64, end: f64) -> f64 {
    let s = (end - start).rem_euclid(TAU);
    if s < 1e-6 {
        TAU
    } else {
        s
    }
}

/// Project a pick point onto an arc: return the angle in radians.
fn arc_angle_at(center: [f64; 2], pt: [f64; 2]) -> f64 {
    norm_angle((pt[1] - center[1]).atan2(pt[0] - center[0]))
}

/// Clamp angle `a` into the arc range (CCW from `start` to `end`).
/// Returns the nearer endpoint if `a` is outside.
fn clamp_angle_to_arc(a: f64, start: f64, end: f64) -> f64 {
    let span = arc_span(start, end);
    let rel = (a - start).rem_euclid(TAU);
    if rel <= span {
        a
    } else if rel < span + (TAU - span) / 2.0 {
        end
    } else {
        start
    }
}

/// The arc cut back or extended to `angle` on its circle. An angle on the
/// drawn part keeps the side of `pick` (an angle too); one beyond it
/// extends whichever end is nearer, as a corner or fillet meets it there.
fn arc_to_angle(arc: &ArcEnt, angle: f64, pick: f64) -> ArcEnt {
    let (start, end) = (arc.start_angle, arc.end_angle);
    let span = arc_span(start, end);
    let rel = (angle - start).rem_euclid(TAU);
    if rel <= span {
        let pick_rel = (clamp_angle_to_arc(pick, start, end) - start).rem_euclid(TAU);
        return if rel <= pick_rel {
            trim_arc(arc, angle, end)
        } else {
            trim_arc(arc, start, angle)
        };
    }
    if rel - span <= TAU - rel {
        trim_arc(arc, start, angle)
    } else {
        trim_arc(arc, angle, end)
    }
}

/// Trim an arc so it goes from `new_start` to `new_end` (both in radians).
fn trim_arc(orig: &ArcEnt, new_start: f64, new_end: f64) -> ArcEnt {
    let mut a = orig.clone();
    a.common.handle = Handle::NULL;
    a.start_angle = norm_angle(new_start);
    a.end_angle = norm_angle(new_end);
    a
}

#[derive(Clone, Copy)]
enum CornerTool {
    Fillet,
    Chamfer,
}

/// What a second pick would make of the two picked objects, for the halos of
/// the preview.
struct PickedResult {
    first: EntityType,
    second: EntityType,
    /// The fillet arc or the chamfer line between them.
    connector: Option<EntityType>,
}

/// Measure both parts of each split coordinate. The high parts alone can
/// hide a short extension at survey coordinates.
fn run_length(wire: &WireModel) -> f64 {
    (1..wire.points.len())
        .map(|i| wire.point_world(i - 1, 2.0).distance(wire.point_world(i, 2.0)))
        .filter(|d| d.is_finite())
        .sum()
}

/// Keep the original pick highlighted when it is cut back. When it grows,
/// follow the extension to the new corner and highlight the connector too.
fn second_step_halos(
    prefix: &str,
    tool: CornerTool,
    first: (Option<&EntityType>, [f64; 2]),
    candidate: (Option<&EntityType>, [f64; 2]),
    result: Option<&PickedResult>,
) -> Vec<WireModel> {
    let mut wires = Vec::new();
    let mut extended = false;
    for (name, (source, click), color, trimmed) in [
        ("first", first, WireModel::SELECTED, result.map(|r| &r.first)),
        ("candidate", candidate, WireModel::hover(), result.map(|r| &r.second)),
    ] {
        let name = format!("{prefix}_{name}");
        let Some(mut wire) = pick_halo(source, click, tool, &name, color) else {
            continue;
        };
        // A ray or construction line has a finite stand-in for the solver.
        // Its artificial length must never win the comparison.
        if let Some(new) = trimmed
            .filter(|_| !is_infinite(source))
            .and_then(|entity| pick_halo(Some(entity), click, tool, &name, color))
        {
            if run_length(&new) > run_length(&wire) * (1.0 + 1e-4) {
                wire = new;
                extended = true;
            }
        }
        wires.push(wire);
    }
    if extended {
        if let Some(connector) = result.and_then(|r| r.connector.as_ref()) {
            let color = WireModel::hover();
            wires.push(
                WireModel::solid_f64(
                    format!("{prefix}_connector"),
                    entity_wire_pts(connector),
                    color,
                    false,
                )
                .into_halo(color),
            );
        }
    }
    wires
}

/// Use the source geometry for all three highlights. The long lines used
/// to solve RAY/XLINE intersections lose their width at close zoom.
fn pick_halo(
    source: Option<&EntityType>,
    click: [f64; 2],
    tool: CornerTool,
    name: &str,
    color: [f32; 4],
) -> Option<WireModel> {
    let source = source?;
    let points = match source {
        EntityType::LwPolyline(poly) => {
            let seg = match tool {
                CornerTool::Fillet => lwpoly_nearest_seg(poly, click),
                CornerTool::Chamfer => chamfer_segment(poly, click)?,
            };
            let n = poly.vertices.len();
            if n < 2 {
                return None;
            }
            let mut part = LwPolyline::new();
            part.normal = poly.normal;
            part.elevation = poly.elevation;
            part.vertices = vec![poly.vertices[seg], poly.vertices[(seg + 1) % n]];
            entity_wire_pts(&EntityType::LwPolyline(part))
        }
        EntityType::Line(_) | EntityType::Ray(_) | EntityType::XLine(_) => entity_wire_pts(source),
        _ if matches!(tool, CornerTool::Fillet) => {
            FilletEntity::from_entity(source)?;
            entity_wire_pts(source)
        }
        _ => return None,
    };
    (points.len() >= 2).then(|| {
        WireModel::solid_f64(name.into(), points, color, false).into_halo(color)
    })
}

fn result_wire(name: &str, entity: EntityType) -> WireModel {
    WireModel::solid_f64(name.into(), entity_wire_pts(&entity), WireModel::CYAN, false)
}

// ── Unified fillet entity type ─────────────────────────────────────────────

/// A pickable entity for FILLET: Line, Arc, or an LwPolyline segment.
#[derive(Clone)]
enum FilletEntity {
    Line(LineEnt),
    Arc(ArcEnt),
    /// A segment of an LwPolyline identified by its entity handle and segment index.
    LwPoly {
        poly: LwPolyline,
        handle: Handle,
        seg_idx: usize,
    },
    /// A circle, ellipse or spline: filleted through the kernel's general
    /// construction, and trimmed only when it has ends to trim.
    Curve(EntityType),
}

/// Half-length of the stand-in line an XLINE or RAY is filleted and
/// chamfered as; the piece kept turns back into a ray (`restore_infinite`).
const INFINITE_REACH: f64 = 1.0e7;

/// An XLINE as a long line through it, a RAY as a long line from its base.
fn infinite_as_line(e: &EntityType) -> Option<LineEnt> {
    let (common, base, direction, both_ways) = match e {
        EntityType::XLine(x) => (&x.common, x.base_point, x.direction, true),
        EntityType::Ray(r) => (&r.common, r.base_point, r.direction, false),
        _ => return None,
    };
    if direction.length() < 1e-12 {
        return None;
    }
    let reach = direction.normalize() * INFINITE_REACH;
    let start = if both_ways { base - reach } else { base };
    let mut line = LineEnt::from_points(start, base + reach);
    line.common = common.clone();
    Some(line)
}

/// A LINE, or an XLINE / RAY as its stand-in line.
fn line_or_infinite(e: &EntityType) -> Option<LineEnt> {
    match e {
        EntityType::Line(l) => Some(l.clone()),
        other => infinite_as_line(other),
    }
}

/// The trimmed stand-in of an XLINE or RAY as the object it is: a ray where
/// the kept piece still runs to infinity, a line between the ray's base and
/// the cut otherwise. Anything else comes back unchanged.
fn restore_infinite(original: Option<&EntityType>, trimmed: EntityType) -> EntityType {
    let (Some(original), EntityType::Line(line)) = (original, &trimmed) else {
        return trimmed;
    };
    let Some(stand_in) = infinite_as_line(original) else {
        return trimmed;
    };
    let mut far_ends = vec![stand_in.end];
    if matches!(original, EntityType::XLine(_)) {
        far_ends.push(stand_in.start);
    }
    let is_far = |p: Vector3| {
        far_ends
            .iter()
            .any(|f| (*f - p).length() < INFINITE_REACH * 1e-9)
    };
    for (far, cut) in [(line.end, line.start), (line.start, line.end)] {
        if is_far(far) && (far - cut).length() > 1e-12 {
            return EntityType::Ray(document::entities::Ray {
                common: line.common.clone(),
                base_point: cut,
                direction: (far - cut).normalize(),
            });
        }
    }
    trimmed
}

fn is_infinite(e: Option<&EntityType>) -> bool {
    matches!(e, Some(EntityType::XLine(_) | EntityType::Ray(_)))
}

impl FilletEntity {
    fn from_entity(e: &EntityType) -> Option<Self> {
        match e {
            EntityType::Line(l) => Some(Self::Line(l.clone())),
            EntityType::XLine(_) | EntityType::Ray(_) => infinite_as_line(e).map(Self::Line),
            EntityType::Arc(a) => Some(Self::Arc(a.clone())),
            EntityType::Circle(_) | EntityType::Ellipse(_) | EntityType::Spline(_) => {
                crate::entities::curve::entity_curve_xy(e).map(|_| Self::Curve(e.clone()))
            }
            _ => None,
        }
    }

    fn from_lwpoly(poly: &LwPolyline, handle: Handle, click: [f64; 2]) -> Self {
        let seg_idx = lwpoly_nearest_seg(poly, click);
        Self::LwPoly {
            poly: poly.clone(),
            handle,
            seg_idx,
        }
    }

    fn elevation(&self) -> f64 {
        match self {
            Self::Line(l) => l.start.z,
            Self::Arc(a) => a.center.z,
            Self::LwPoly { poly, .. } => poly.elevation,
            Self::Curve(EntityType::Circle(c)) => c.center.z,
            Self::Curve(EntityType::Ellipse(e)) => e.center.z,
            Self::Curve(EntityType::Spline(s)) => s.control_points.first().map_or(0.0, |p| p.z),
            Self::Curve(_) => 0.0,
        }
    }

    /// The shape as a kernel curve in plan.
    fn kernel_curve(&self) -> Option<KernelCurve> {
        match self {
            Self::Line(l) => Some(line_curve(l)),
            Self::Arc(a) => Some(arc_curve(a)),
            Self::LwPoly { poly, seg_idx, .. } => {
                Some(line_curve(&lwpoly_seg_as_line(poly, *seg_idx)))
            }
            Self::Curve(entity) => crate::entities::curve::entity_curve_xy(entity),
        }
    }
}

/// FILLET of two lines that leave the XY plane, in the plane they share:
/// both are taken into that plane's frame, filleted there as in plan, and
/// the trimmed lines and the arc (normal to the plane) taken back (#2796).
///
/// `None` when the plan fillet applies: not two lines, or two lines at one
/// elevation. `Some(None)` when there is no fillet: the lines run along each
/// other or do not lie in one plane.
fn fillet_lines_in_their_plane(
    e1: &FilletEntity,
    click1: DVec3,
    e2: &FilletEntity,
    click2: DVec3,
    radius: f64,
) -> Option<Option<(EntityType, EntityType, Option<EntityType>)>> {
    let (FilletEntity::Line(l1), FilletEntity::Line(l2)) = (e1, e2) else {
        return None;
    };
    corner_in_its_plane(l1, click1, l2, click2, |l1, click1, l2, click2| {
        compute_fillet_entities(
            &FilletEntity::Line(l1.clone()),
            click1,
            &FilletEntity::Line(l2.clone()),
            click2,
            radius,
        )
    })
}

/// Both lines cut back and what joins them, if anything.
type Corner = (EntityType, EntityType, Option<EntityType>);

/// Runs `corner`, which works in plan, on two lines laid flat from the plane
/// they share, and puts its result back into that plane. The outer `None` is
/// for lines at one elevation, the inner one for lines without a corner.
fn corner_in_its_plane(
    l1: &LineEnt,
    click1: DVec3,
    l2: &LineEnt,
    click2: DVec3,
    corner: impl FnOnce(&LineEnt, [f64; 2], &LineEnt, [f64; 2]) -> Option<Corner>,
) -> Option<Option<Corner>> {
    let w = |v: Vector3| DVec3::new(v.x, v.y, v.z);
    let (a1, b1, a2, b2) = (w(l1.start), w(l1.end), w(l2.start), w(l2.end));
    let size = [a1, b1, a2, b2]
        .iter()
        .fold(1.0_f64, |m, p| m.max(p.abs().max_element()));
    let tol = size * 1e-9;
    if [b1.z, a2.z, b2.z].iter().all(|z| (z - a1.z).abs() <= tol) {
        return None;
    }
    let (d1, d2) = (b1 - a1, b2 - a2);
    let mut n = d1.cross(d2);
    if n.length() <= 1e-9 * d1.length() * d2.length() {
        // Parallel lines share the plane that holds the gap between them,
        // unless one runs along the other.
        let gap = (a2 - a1).reject_from(d1);
        if d1.length() <= tol || !gap.is_finite() || gap.length() <= tol {
            return Some(None);
        }
        n = d1.cross(gap);
        if n.z < 0.0 {
            n = -n;
        }
    }
    let n = n.normalize();
    if (a2 - a1).dot(n).abs() > tol {
        return Some(None);
    }
    let x = d1.normalize();
    let y = n.cross(x);
    let to_plane = |p: DVec3| Vector3::new((p - a1).dot(x), (p - a1).dot(y), 0.0);
    let from_plane = |v: Vector3| a1 + x * v.x + y * v.y;
    let flat = |l: &LineEnt| {
        let mut l = l.clone();
        l.start = to_plane(w(l.start));
        l.end = to_plane(w(l.end));
        l
    };
    let c1 = to_plane(click1);
    let c2 = to_plane(click2);
    let back = |e: EntityType| match e {
        EntityType::Line(mut l) => {
            let (s, e) = (from_plane(l.start), from_plane(l.end));
            l.start = Vector3::new(s.x, s.y, s.z);
            l.end = Vector3::new(e.x, e.y, e.z);
            EntityType::Line(l)
        }
        EntityType::Arc(mut a) => {
            // The arc's centre and angles in the object coordinates of
            // the plane's normal, whose X axis is turned `turn` from `x`.
            let (ax, ay) = crate::scene::view::transform::ocs_axes((n.x, n.y, n.z));
            let (ax, ay) = (DVec3::new(ax.0, ax.1, ax.2), DVec3::new(ay.0, ay.1, ay.2));
            let turn = x.dot(ay).atan2(x.dot(ax));
            let c = from_plane(a.center);
            a.center = Vector3::new(c.dot(ax), c.dot(ay), c.dot(n));
            a.start_angle = norm_angle(a.start_angle + turn);
            a.end_angle = norm_angle(a.end_angle + turn);
            a.normal = Vector3::new(n.x, n.y, n.z);
            EntityType::Arc(a)
        }
        other => other,
    };
    Some(
        corner(&flat(l1), [c1.x, c1.y], &flat(l2), [c2.x, c2.y])
            .map(|(e1, e2, arc)| (back(e1), back(e2), arc.map(back))),
    )
}

/// A polyline segment as the path the polyline runs along it.
struct SegmentPath {
    start: [f64; 2],
    end: [f64; 2],
    arc: Option<crate::entities::common::BulgeArc>,
}

impl SegmentPath {
    fn of(poly: &LwPolyline, seg: usize) -> Self {
        let at = |i: usize| {
            let v = &poly.vertices[i % poly.vertices.len()];
            [v.location.x, v.location.y]
        };
        let (start, end) = (at(seg), at(seg + 1));
        let arc =
            crate::entities::common::BulgeArc::from_bulge(start, end, poly.vertices[seg].bulge);
        Self { start, end, arc }
    }

    fn curve(&self) -> KernelCurve {
        match &self.arc {
            Some(arc) => {
                let (from, to) = if arc.sweep < 0.0 {
                    (arc.end_angle, arc.start_angle)
                } else {
                    (arc.start_angle, arc.end_angle)
                };
                KernelCurve::Arc(KernelArc {
                    centre: arc.center,
                    radius: arc.radius,
                    start_angle: norm_angle(from),
                    end_angle: norm_angle(to),
                })
            }
            None => KernelCurve::Line(KernelLine {
                start: self.start,
                end: self.end,
            }),
        }
    }

    /// How much of the segment is left when it runs from its start to `point`,
    /// or from `point` to its end (`to_end`): 1 is all of it, and more is the
    /// segment extended. `None` when nothing is left.
    fn left(&self, point: [f64; 2], to_end: bool) -> Option<f64> {
        const SLACK: f64 = 1e-9;
        let part = match &self.arc {
            Some(arc) => {
                let at = arc_angle_at(arc.center, point);
                let turned = if to_end { arc.end_angle - at } else { at - arc.start_angle };
                let whole = TAU / arc.sweep.abs();
                let part = (turned * arc.sweep.signum()).rem_euclid(TAU) / arc.sweep.abs();
                // Just short of nothing reads as nearly a full turn.
                if whole - part < SLACK { 0.0 } else { part }
            }
            None => {
                let along = segment_parameter(point, self.start, self.end)?;
                if to_end { 1.0 - along } else { along }
            }
        };
        (part >= -SLACK).then(|| part.max(0.0))
    }

    /// The direction the polyline runs in at `point`.
    fn direction(&self, point: [f64; 2]) -> [f64; 2] {
        match &self.arc {
            Some(arc) => {
                let turn = arc.sweep.signum();
                [
                    -(point[1] - arc.center[1]) * turn,
                    (point[0] - arc.center[0]) * turn,
                ]
            }
            None => [self.end[0] - self.start[0], self.end[1] - self.start[1]],
        }
    }

    /// The bulge of the part of the segment that is `part` of it.
    fn bulge(&self, part: f64) -> f64 {
        self.arc
            .as_ref()
            .map_or(0.0, |arc| (arc.sweep * part / 4.0).tan())
    }
}

/// Round the corner that two segments of one polyline share when one of them,
/// or both, is an arc, or replace the arc that already rounds it (#5906).
/// Both segments are cut back to the fillet, or extended to it where an old
/// one goes; a radius that does not fit between their far ends is refused.
fn fillet_curved_corner(
    poly: &LwPolyline,
    (a, click_a): (usize, [f64; 2]),
    (b, click_b): (usize, [f64; 2]),
    radius: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let n = poly.vertices.len();
    let segments = if poly.is_closed { n } else { n.saturating_sub(1) };
    let next = |seg: usize| (poly.is_closed || seg + 1 < segments).then(|| (seg + 1) % n);
    if a == b || a >= segments || b >= segments {
        return None;
    }
    // The two segments meet at one corner, or at both in a closed polyline of
    // two: then the corner nearer to the picks is meant.
    let from_picks = |after: usize| {
        let v = poly.vertices[after].location;
        [click_a, click_b]
            .iter()
            .map(|click| (v.x - click[0]).hypot(v.y - click[1]))
            .sum::<f64>()
    };
    let corner = [(a, b), (b, a)]
        .into_iter()
        .filter(|(before, after)| next(*before) == Some(*after))
        .min_by(|(_, one), (_, other)| from_picks(*one).total_cmp(&from_picks(*other)))
        .map(|(before, after)| (before, None, after));
    // Not neighbours: an arc between them is a fillet to replace.
    let (before, between, after) = corner.or_else(|| {
        [(a, b), (b, a)].into_iter().find_map(|(before, after)| {
            let arc = next(before)?;
            (next(arc)? == after && poly.vertices[arc].bulge.abs() > 1e-12)
                .then_some((before, Some(arc), after))
        })
    })?;
    let mut rounded = poly.clone();
    rounded.common.handle = Handle::NULL;
    if radius < 1e-9 {
        // The corner is sharp already.
        let same = EntityType::LwPolyline(rounded);
        return between.is_none().then(|| (same.clone(), same, None));
    }

    let (incoming, outgoing) = (SegmentPath::of(poly, before), SegmentPath::of(poly, after));
    // Where the segments end now: at the corner, or at the old fillet.
    let (reached, left_from) = (incoming.end, outgoing.start);
    // An arc reaches at most half way round what its circle has left: past
    // that, the point lies behind its other end.
    let longest = |segment: &SegmentPath| match (&segment.arc, between) {
        (_, None) => 1.0 + 1e-9,
        (None, _) => f64::INFINITY,
        (Some(arc), _) => (1.0 + TAU / arc.sweep.abs()) / 2.0,
    };
    // Of the arcs tangent to both, those the polyline runs through without
    // turning back; the one that moves the ends least.
    let (_, fillet, part_in, part_out, sweep) = fillets_between(
        &incoming.curve(),
        &outgoing.curve(),
        radius,
        Tolerance::new(FILLET_TOLERANCE),
    )
    .into_iter()
    .filter_map(|fillet| {
        let (t1, t2) = (fillet.tangent1, fillet.tangent2);
        let (part_in, part_out) = (incoming.left(t1, false)?, outgoing.left(t2, true)?);
        if part_in > longest(&incoming) || part_out > longest(&outgoing) {
            return None;
        }
        let turn = |point: [f64; 2], direction: [f64; 2]| {
            (point[0] - fillet.centre[0]) * direction[1]
                - (point[1] - fillet.centre[1]) * direction[0]
        };
        let (first, last) = (
            turn(t1, incoming.direction(t1)),
            turn(t2, outgoing.direction(t2)),
        );
        if first * last <= 0.0 {
            return None;
        }
        let (from, to) = (
            arc_angle_at(fillet.centre, t1),
            arc_angle_at(fillet.centre, t2),
        );
        let sweep = ((to - from) * first.signum()).rem_euclid(TAU) * first.signum();
        let off = (t1[0] - reached[0]).hypot(t1[1] - reached[1])
            + (t2[0] - left_from[0]).hypot(t2[1] - left_from[1]);
        (sweep.abs() < TAU - 1e-6).then_some((off, fillet, part_in, part_out, sweep))
    })
    .min_by(|one, other| one.0.total_cmp(&other.0))?;

    rounded.vertices[before].bulge = incoming.bulge(part_in);
    let mut start = rounded.vertices[between.unwrap_or(after)];
    start.location = document::types::Vector2::new(fillet.tangent1[0], fillet.tangent1[1]);
    start.bulge = (sweep / 4.0).tan();
    let end = &mut rounded.vertices[after];
    end.location = document::types::Vector2::new(fillet.tangent2[0], fillet.tangent2[1]);
    end.bulge = outgoing.bulge(part_out);
    match between {
        Some(arc) => rounded.vertices[arc] = start,
        None => rounded.vertices.insert(after, start),
    }

    let mut common = poly.common.clone();
    common.handle = Handle::NULL;
    let mut arc = fillet_entity(&fillet, radius, poly.elevation, &common);
    let (from, to) = (
        arc_angle_at(fillet.centre, fillet.tangent1),
        arc_angle_at(fillet.centre, fillet.tangent2),
    );
    (arc.start_angle, arc.end_angle) = if sweep > 0.0 { (from, to) } else { (to, from) };
    arc.normal = poly.normal;
    let rounded = EntityType::LwPolyline(rounded);
    Some((rounded.clone(), rounded, Some(EntityType::Arc(arc))))
}

/// A polyline's arc segment: the polyline, the segment's index, the arc it
/// draws, and whether that runs against the polyline.
type ArcSegment<'a> = (&'a LwPolyline, usize, ArcEnt, bool);

/// A polyline's arc segment fillets as the arc it draws; the cut-back arc
/// then goes back into the polyline as its end point and bulge.
fn arc_segment(entity: &FilletEntity) -> Option<ArcSegment<'_>> {
    match entity {
        FilletEntity::LwPoly { poly, seg_idx, .. }
            if poly
                .vertices
                .get(*seg_idx)
                .is_some_and(|v| v.bulge.abs() > 1e-12) =>
        {
            let (arc, reversed) = lwpoly_seg_as_arc(poly, *seg_idx)?;
            Some((poly, *seg_idx, arc, reversed))
        }
        _ => None,
    }
}

/// Fillet two picked objects of which at least one is a polyline's arc
/// segment, given beside its object and pick point.
fn fillet_arc_segments(
    (e1, click1, s1): (&FilletEntity, [f64; 2], Option<ArcSegment>),
    (e2, click2, s2): (&FilletEntity, [f64; 2], Option<ArcSegment>),
    radius: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    if let (
        FilletEntity::LwPoly { poly, handle: h1, seg_idx: a },
        FilletEntity::LwPoly { handle: h2, seg_idx: b, .. },
    ) = (e1, e2)
    {
        if h1 == h2 {
            return fillet_curved_corner(poly, (*a, click1), (*b, click2), radius);
        }
    }
    let as_arc = |segment: &Option<ArcSegment>| {
        segment
            .as_ref()
            .map(|(_, _, arc, _)| FilletEntity::Arc(arc.clone()))
    };
    let (a1, a2) = (as_arc(&s1), as_arc(&s2));
    let (r1, r2, fillet) = compute_fillet_entities(
        a1.as_ref().unwrap_or(e1),
        click1,
        a2.as_ref().unwrap_or(e2),
        click2,
        radius,
    )?;
    let back = |segment: &Option<ArcSegment>, result: EntityType| match (
        segment, result,
    ) {
        (Some((poly, seg_idx, _, reversed)), EntityType::Arc(arc)) => {
            Some(EntityType::LwPolyline(rebuild_poly_from_trimmed_arc(
                poly, *seg_idx, *reversed, &arc,
            )))
        }
        (None, result) => Some(result),
        _ => None,
    };
    Some((back(&s1, r1)?, back(&s2, r2)?, fillet))
}

/// Fillet the corner between two segments of one polyline, each given with
/// its pick point.
fn fillet_poly_corner(
    p1: &LwPolyline,
    (s1, click1): (usize, [f64; 2]),
    (s2, click2): (usize, [f64; 2]),
    radius: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let n = p1.vertices.len();
    let closed = p1.is_closed;
    let seg_count = if closed { n } else { n.saturating_sub(1) };
    let next = |seg: usize| if closed { (seg + 1) % n } else { seg + 1 };
    let straight = |seg: usize| seg < seg_count && p1.vertices[seg].bulge.abs() < 1e-12;
    // `before` runs into the corner and `after` leaves it. Between them
    // sits nothing (a sharp corner), an old fillet arc being replaced,
    // or — on an open polyline — the gap between its two ends, which
    // the fillet closes. Arc segments themselves are never filleted:
    // treating one as its chord bent the result across the shape.
    enum Between {
        Corner,
        Arc(usize),
        OpenEnds,
    }
    let order = |a: usize, b: usize| {
        if next(a) == b {
            Some((a, b, Between::Corner))
        } else if next(a) < seg_count && next(next(a)) == b && !straight(next(a)) {
            Some((a, b, Between::Arc(next(a))))
        } else {
            None
        }
    };
    // The gap between the open ends only when the two segments share
    // no vertex: the two segments of a V meet at both readings, and
    // the corner they share is the one meant.
    let open_ends = |a: usize, b: usize| {
        (!closed && seg_count >= 2 && a == seg_count - 1 && b == 0)
            .then_some((a, b, Between::OpenEnds))
    };
    let (before_seg, after_seg, between) = order(s1, s2)
        .or_else(|| order(s2, s1))
        .or_else(|| open_ends(s1, s2))
        .or_else(|| open_ends(s2, s1))?;
    if !straight(before_seg) || !straight(after_seg) {
        return None;
    }
    let l1 = lwpoly_seg_as_line(p1, before_seg);
    let l2 = lwpoly_seg_as_line(p1, after_seg);
    // Re-map click to whichever segment each was picked on.
    let (c1, c2) = if s1 == before_seg {
        (click1, click2)
    } else {
        (click2, click1)
    };
    let (EntityType::Line(tl1), EntityType::Line(tl2), maybe_arc) =
        compute_fillet(&l1, c1, &l2, c2, radius)?
    else {
        return None;
    };
    let t1 = [tl1.end.x, tl1.end.y]; // trimmed end of seg before corner
    let t2 = [tl2.start.x, tl2.start.y]; // trimmed start of seg after corner
    let bulge = match maybe_arc {
        Some(EntityType::Arc(ref fa)) => compute_bulge(t1, t2, [fa.center.x, fa.center.y]),
        _ => 0.0, // r=0, sharp corner
    };
    let new_poly = match between {
        Between::Corner => lwpoly_replace_corner(p1, after_seg, t1, t2, bulge),
        // The old arc runs from its own vertex to the `after` vertex:
        // move both onto the new tangent points.
        Between::Arc(arc_seg) => {
            let mut poly = p1.clone();
            poly.common.handle = Handle::NULL;
            poly.vertices[arc_seg].location.x = t1[0];
            poly.vertices[arc_seg].location.y = t1[1];
            poly.vertices[arc_seg].bulge = bulge;
            poly.vertices[after_seg].location.x = t2[0];
            poly.vertices[after_seg].location.y = t2[1];
            poly
        }
        // The last vertex becomes the start of the fillet and the
        // closing segment is the fillet itself.
        Between::OpenEnds => {
            let mut poly = p1.clone();
            poly.common.handle = Handle::NULL;
            let last = n - 1;
            poly.vertices[last].location.x = t1[0];
            poly.vertices[last].location.y = t1[1];
            poly.vertices[last].bulge = bulge;
            poly.vertices[0].location.x = t2[0];
            poly.vertices[0].location.y = t2[1];
            poly.is_closed = true;
            poly
        }
    };
    let et = EntityType::LwPolyline(new_poly);
    // Return same rebuilt poly for both slots; caller uses only h1.
    // The arc is already in the polyline as a bulge; it is handed
    // back on its own for No trim, which adds only the arc.
    let arc = maybe_arc.map(|arc| match arc {
        EntityType::Arc(mut a) => {
            a.normal = p1.normal;
            EntityType::Arc(a)
        }
        other => other,
    });
    Some((et.clone(), et, arc))
}

/// Compute FILLET between two entities (Line, Arc, or LwPolyline segment).
/// Returns (trimmed_e1, trimmed_e2, optional_fillet_arc).
/// For same-poly corner fillet the two returned entities are identical (the rebuilt poly).
fn compute_fillet_entities(
    e1: &FilletEntity,
    click1: [f64; 2],
    e2: &FilletEntity,
    click2: [f64; 2],
    radius: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let z = e1.elevation();
    let (s1, s2) = (arc_segment(e1), arc_segment(e2));
    if s1.is_some() || s2.is_some() {
        return fillet_arc_segments((e1, click1, s1), (e2, click2, s2), radius);
    }
    if matches!(e1, FilletEntity::Curve(_)) || matches!(e2, FilletEntity::Curve(_)) {
        return fillet_curves(e1, click1, e2, click2, radius, z);
    }

    match (e1, e2) {
        // ── Line × Line ───────────────────────────────────────────────────
        (FilletEntity::Line(l1), FilletEntity::Line(l2)) => {
            compute_fillet(l1, click1, l2, click2, radius)
        }
        // ── Line × Arc ────────────────────────────────────────────────────
        (FilletEntity::Line(l), FilletEntity::Arc(a)) => {
            fillet_line_arc(l, click1, a, click2, radius, z)
        }
        (FilletEntity::Arc(a), FilletEntity::Line(l)) => {
            fillet_line_arc(l, click2, a, click1, radius, z)
                .map(|(new_l, new_a, arc)| (new_a, new_l, arc))
        }
        // ── Arc × Arc ─────────────────────────────────────────────────────
        (FilletEntity::Arc(a1), FilletEntity::Arc(a2)) => {
            fillet_arc_arc(a1, click1, a2, click2, radius, z)
        }
        // ── LwPoly × LwPoly (same entity — corner fillet) ─────────────────
        (
            FilletEntity::LwPoly {
                poly: p1,
                handle: h1,
                seg_idx: s1,
            },
            FilletEntity::LwPoly {
                handle: h2,
                seg_idx: s2,
                ..
            },
        ) if h1 == h2 => fillet_poly_corner(p1, (*s1, click1), (*s2, click2), radius),
        // ── LwPoly × LwPoly (different entities) ──────────────────────────
        (
            FilletEntity::LwPoly {
                poly: p1,
                seg_idx: s1,
                ..
            },
            FilletEntity::LwPoly {
                poly: p2,
                seg_idx: s2,
                ..
            },
        ) => {
            let l1 = lwpoly_seg_as_line(p1, *s1);
            let l2 = lwpoly_seg_as_line(p2, *s2);
            let (tl1_e, tl2_e, maybe_arc) = compute_fillet(&l1, click1, &l2, click2, radius)?;
            if let (EntityType::Line(tl1), EntityType::Line(tl2)) = (&tl1_e, &tl2_e) {
                let np1 = rebuild_poly_from_trimmed_line(p1, *s1, &l1, tl1);
                let np2 = rebuild_poly_from_trimmed_line(p2, *s2, &l2, tl2);
                Some((
                    EntityType::LwPolyline(np1),
                    EntityType::LwPolyline(np2),
                    maybe_arc,
                ))
            } else {
                None
            }
        }
        // ── LwPoly × Line ─────────────────────────────────────────────────
        (FilletEntity::LwPoly { poly, seg_idx, .. }, FilletEntity::Line(l2)) => {
            let l1 = lwpoly_seg_as_line(poly, *seg_idx);
            let (tl1_e, new_l2, maybe_arc) = compute_fillet(&l1, click1, l2, click2, radius)?;
            if let EntityType::Line(tl1) = &tl1_e {
                let np = rebuild_poly_from_trimmed_line(poly, *seg_idx, &l1, tl1);
                Some((EntityType::LwPolyline(np), new_l2, maybe_arc))
            } else {
                None
            }
        }
        (FilletEntity::Line(l1), FilletEntity::LwPoly { poly, seg_idx, .. }) => {
            let l2 = lwpoly_seg_as_line(poly, *seg_idx);
            let (new_l1, tl2_e, maybe_arc) = compute_fillet(l1, click1, &l2, click2, radius)?;
            if let EntityType::Line(tl2) = &tl2_e {
                let np = rebuild_poly_from_trimmed_line(poly, *seg_idx, &l2, tl2);
                Some((new_l1, EntityType::LwPolyline(np), maybe_arc))
            } else {
                None
            }
        }
        // ── LwPoly × Arc ──────────────────────────────────────────────────
        (FilletEntity::LwPoly { poly, seg_idx, .. }, FilletEntity::Arc(a)) => {
            let l = lwpoly_seg_as_line(poly, *seg_idx);
            let (tl_e, new_a, maybe_arc) = fillet_line_arc(&l, click1, a, click2, radius, z)?;
            if let EntityType::Line(tl) = &tl_e {
                let np = rebuild_poly_from_trimmed_line(poly, *seg_idx, &l, tl);
                Some((EntityType::LwPolyline(np), new_a, maybe_arc))
            } else {
                None
            }
        }
        (FilletEntity::Arc(a), FilletEntity::LwPoly { poly, seg_idx, .. }) => {
            let l = lwpoly_seg_as_line(poly, *seg_idx);
            let (tl_e, new_a, maybe_arc) = fillet_line_arc(&l, click2, a, click1, radius, z)?;
            if let EntityType::Line(tl) = &tl_e {
                let np = rebuild_poly_from_trimmed_line(poly, *seg_idx, &l, tl);
                Some((new_a, EntityType::LwPolyline(np), maybe_arc))
            } else {
                None
            }
        }
        // Answered by `fillet_curves` above.
        (FilletEntity::Curve(_), _) | (_, FilletEntity::Curve(_)) => None,
    }
}

/// Rebuild an LwPolyline after a segment was trimmed.
/// Detects which endpoint of the original line moved and updates the vertex accordingly.
fn rebuild_poly_from_trimmed_line(
    poly: &LwPolyline,
    seg_idx: usize,
    orig: &LineEnt,
    trimmed: &LineEnt,
) -> LwPolyline {
    let start_moved = (trimmed.start.x - orig.start.x).hypot(trimmed.start.y - orig.start.y) > 1e-9;
    let end_moved = (trimmed.end.x - orig.end.x).hypot(trimmed.end.y - orig.end.y) > 1e-9;
    let new_start = if start_moved {
        Some([trimmed.start.x, trimmed.start.y])
    } else {
        None
    };
    let new_end = if end_moved {
        Some([trimmed.end.x, trimmed.end.y])
    } else {
        None
    };
    lwpoly_shorten_seg(poly, seg_idx, new_start, new_end)
}

/// The single polyline a fillet of a polyline with another object leaves,
/// and whether it takes the first pick's place: what the fillet commits and
/// what its preview draws.
fn joined_poly_fillet(
    e1: &FilletEntity,
    e2: &FilletEntity,
    new_e1: &EntityType,
    new_e2: &EntityType,
    fillet: Option<&EntityType>,
    same_entity: bool,
) -> Option<(LwPolyline, bool)> {
    if same_entity {
        return None;
    }
    match (e1, e2, new_e1, new_e2) {
        (
            FilletEntity::LwPoly { poly, seg_idx, .. },
            FilletEntity::Line(_) | FilletEntity::Arc(_),
            EntityType::LwPolyline(moved),
            other,
        ) => join_poly_fillet(poly, *seg_idx, moved, other, None, fillet).map(|p| (p, true)),
        // Two polylines join into the first one.
        (
            FilletEntity::LwPoly { poly, seg_idx, .. },
            FilletEntity::LwPoly {
                poly: poly2,
                seg_idx: seg2,
                ..
            },
            EntityType::LwPolyline(moved),
            other,
        ) => join_poly_fillet(poly, *seg_idx, moved, other, Some((poly2, *seg2)), fillet)
            .map(|p| (p, true)),
        (
            FilletEntity::Line(_) | FilletEntity::Arc(_),
            FilletEntity::LwPoly { poly, seg_idx, .. },
            other,
            EntityType::LwPolyline(moved),
        ) => join_poly_fillet(poly, *seg_idx, moved, other, None, fillet).map(|p| (p, false)),
        _ => None,
    }
}

/// The bulge of a chain's first segment, and its vertices, each with the bulge
/// of the segment that leaves it.
type BulgeChain = (f64, Vec<([f64; 2], f64)>);

/// The object a fillet of a polyline joins on, from the fillet's end `t2` to
/// its far end: the bulge of its first segment and the vertices after `t2`,
/// each with the bulge of the segment that leaves it, in that direction.
fn chain_beyond_fillet(
    other: &EntityType,
    other_seg: Option<(&LwPolyline, usize)>,
    t2: [f64; 2],
) -> Option<BulgeChain> {
    let xy = |v: &LwVertex| [v.location.x, v.location.y];
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
    let chain = match other {
        EntityType::Line(l) => {
            let a = [l.start.x, l.start.y];
            let b = [l.end.x, l.end.y];
            let dist = |p: [f64; 2]| (p[0] - t2[0]).hypot(p[1] - t2[1]);
            (0.0, vec![(if dist(a) > dist(b) { a } else { b }, 0.0)])
        }
        EntityType::Arc(a) if a.normal.z > 0.0 => {
            let (c, r, sa, ea, _) = arc_geom(a);
            let p0 = [c[0] + r * sa.cos(), c[1] + r * sa.sin()];
            let p1 = [c[0] + r * ea.cos(), c[1] + r * ea.sin()];
            let quarter = (arc_span(sa, ea) / 4.0).tan();
            let dist = |p: [f64; 2]| (p[0] - t2[0]).hypot(p[1] - t2[1]);
            if dist(p0) <= dist(p1) {
                (quarter, vec![(p1, 0.0)])
            } else {
                (-quarter, vec![(p0, 0.0)])
            }
        }
        // Another polyline, `other_seg` being it before the fillet and the
        // segment the fillet trimmed: it is cut there like this one, keeping
        // the picked side, and its vertices follow on from the cut (#1422).
        EntityType::LwPolyline(other) => {
            let (orig, s) = other_seg?;
            let m = orig.vertices.len();
            if m < 2 || other.vertices.len() != m || orig.vertices[s].bulge.abs() > 1e-12 {
                return None;
            }
            // A closed polyline is opened at its closing segment first.
            let mut v = orig.vertices.clone();
            if orig.is_closed {
                let mut last = v[0];
                last.bulge = 0.0;
                v.push(last);
            }
            let end_moved = !near(
                xy(&orig.vertices[(s + 1) % m]),
                xy(&other.vertices[(s + 1) % m]),
            );
            if end_moved {
                let chain = (0..=s)
                    .rev()
                    .map(|k| (xy(&v[k]), if k > 0 { -v[k - 1].bulge } else { 0.0 }))
                    .collect();
                (0.0, chain)
            } else {
                let chain = (s + 1..v.len())
                    .map(|k| (xy(&v[k]), if k + 1 < v.len() { v[k].bulge } else { 0.0 }))
                    .collect();
                (0.0, chain)
            }
        }
        _ => return None,
    };
    Some(chain)
}

/// Open (if needed) and cut a polyline at a fillet with a line or arc, then
/// join the fillet arc and the trimmed object onto the cut end, as the
/// reference does: the polyline keeps the part on the picked side of the
/// segment, everything past the fillet point is dropped, and the other object
/// becomes part of the polyline. `moved` is the polyline as the plain fillet
/// rebuilt it, with the segment's moved end at the tangent point. `None` when
/// the pieces cannot be joined (curved segment, out-of-plane arc).
fn join_poly_fillet(
    poly: &LwPolyline,
    seg_idx: usize,
    moved: &LwPolyline,
    other: &EntityType,
    other_seg: Option<(&LwPolyline, usize)>,
    fillet: Option<&EntityType>,
) -> Option<LwPolyline> {
    let n = poly.vertices.len();
    if n < 2 || moved.vertices.len() != n || poly.vertices[seg_idx].bulge.abs() > 1e-12 {
        return None;
    }
    let xy = |v: &LwVertex| [v.location.x, v.location.y];
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9;
    let end_idx = (seg_idx + 1) % n;
    let start_moved = !near(xy(&poly.vertices[seg_idx]), xy(&moved.vertices[seg_idx]));
    let end_moved = !near(xy(&poly.vertices[end_idx]), xy(&moved.vertices[end_idx]));
    if start_moved == end_moved {
        return None;
    }
    let t = if start_moved {
        xy(&moved.vertices[seg_idx])
    } else {
        xy(&moved.vertices[end_idx])
    };

    // The fillet arc, or the chamfer line, runs from T to T2 on the other
    // object.
    let (t2, fillet_center) = match fillet {
        Some(EntityType::Line(l)) => {
            let a = [l.start.x, l.start.y];
            let b = [l.end.x, l.end.y];
            let dist = |p: [f64; 2]| (p[0] - t[0]).hypot(p[1] - t[1]);
            (if dist(a) > dist(b) { a } else { b }, None)
        }
        Some(EntityType::Arc(a)) if a.normal.z > 0.0 => {
            let (c, r, sa, ea, _) = arc_geom(a);
            let p0 = [c[0] + r * sa.cos(), c[1] + r * sa.sin()];
            let p1 = [c[0] + r * ea.cos(), c[1] + r * ea.sin()];
            let dist = |p: [f64; 2]| (p[0] - t[0]).hypot(p[1] - t[1]);
            (if dist(p0) > dist(p1) { p0 } else { p1 }, Some(c))
        }
        Some(_) => return None,
        None => (t, None),
    };

    let (first_bulge, chain) = chain_beyond_fillet(other, other_seg, t2)?;

    let vertex = |p: [f64; 2], bulge: f64| {
        let mut v = poly.vertices[seg_idx];
        v.location.x = p[0];
        v.location.y = p[1];
        v.bulge = bulge;
        v
    };
    // A closed polyline is opened at its closing segment first.
    let mut open = poly.vertices.clone();
    if poly.is_closed {
        open.push(vertex(xy(&poly.vertices[0]), 0.0));
    }
    let mut vertices = Vec::with_capacity(open.len() + 3);
    if end_moved {
        // Keep the start side: vertices up to the segment, then T, the
        // fillet, and the other object.
        vertices.extend_from_slice(&open[..=seg_idx]);
        let bulge = fillet_center.map_or(0.0, |c| compute_bulge(t, t2, c));
        vertices.push(vertex(t, bulge));
        if fillet.is_some() {
            vertices.push(vertex(t2, first_bulge));
        } else if let Some(last) = vertices.last_mut() {
            last.bulge = first_bulge;
        }
        vertices.extend(chain.iter().map(|&(p, b)| vertex(p, b)));
    } else {
        // Keep the end side: the other object run backwards, the fillet,
        // then T and the vertices after the segment. Running backwards, a
        // vertex takes the negated bulge of the segment that arrived at it.
        let arriving: Vec<f64> = std::iter::once(first_bulge)
            .chain(chain.iter().map(|&(_, b)| b))
            .collect();
        for (k, &(p, _)) in chain.iter().enumerate().rev() {
            vertices.push(vertex(p, -arriving[k]));
        }
        if fillet.is_some() {
            let bulge = fillet_center.map_or(0.0, |c| compute_bulge(t2, t, c));
            vertices.push(vertex(t2, bulge));
        }
        vertices.push(vertex(t, 0.0));
        vertices.extend_from_slice(&open[seg_idx + 1..]);
    }
    let mut joined = moved.clone();
    joined.vertices = vertices;
    joined.is_closed = false;
    Some(joined)
}

/// Fillet a Line and an Arc.
/// Fillets of `radius` tangent to both curves, nearest pick first.
///
/// The candidates come from the kernel, which finds them by crossing the two
/// curves' offsets — the construction that works whether or not the curves
/// meet. What is left here is the choice between them, which needs the two
/// pick points and so cannot be made anywhere else.
fn ranked_fillets(
    a: &KernelCurve,
    click_a: [f64; 2],
    b: &KernelCurve,
    click_b: [f64; 2],
    radius: f64,
) -> Vec<KernelFillet> {
    let reach = |from: [f64; 2], to: [f64; 2]| (to[0] - from[0]).hypot(to[1] - from[1]);
    let mut found = fillets_between(a, b, radius, Tolerance::new(FILLET_TOLERANCE));
    found.sort_by(|first, second| {
        let one = reach(click_a, first.tangent1) + reach(click_b, first.tangent2);
        let other = reach(click_a, second.tangent1) + reach(click_b, second.tangent2);
        one.total_cmp(&other)
    });
    found
}

/// The entity's shape as a kernel curve.
fn line_curve(l: &LineEnt) -> KernelCurve {
    KernelCurve::Line(KernelLine {
        start: [l.start.x, l.start.y],
        end: [l.end.x, l.end.y],
    })
}

fn arc_curve(a: &ArcEnt) -> KernelCurve {
    KernelCurve::Arc(KernelArc {
        centre: [a.center.x, a.center.y],
        radius: a.radius,
        start_angle: a.start_angle,
        end_angle: a.end_angle,
    })
}

/// An arc entity built from a kernel fillet.
fn fillet_entity(fillet: &KernelFillet, radius: f64, z: f64, common: &EntityCommon) -> ArcEnt {
    let mut arc = ArcEnt::new();
    arc.common = common.clone();
    arc.common.handle = Handle::NULL;
    arc.center = Vector3::new(fillet.centre[0], fillet.centre[1], z);
    arc.radius = radius;
    arc.start_angle = fillet.start_angle;
    arc.end_angle = fillet.end_angle;
    arc
}

fn fillet_line_arc(
    line: &LineEnt,
    click_line: [f64; 2],
    arc: &ArcEnt,
    click_arc: [f64; 2],
    radius: f64,
    z: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let (p1, _, u, _) = line_geom(line);
    let (ac, ar, _, _, _) = arc_geom(arc);

    // Intersection of infinite line with the arc's circle
    let ts = line_circle(p1, u, ac, ar);

    if radius < 1e-9 {
        // r=0: trim to intersection (nearest to each click)
        let t_best = ts.iter().copied().min_by(|a, b| {
            let da = (p1[0] + a * u[0] - click_line[0]).powi(2)
                + (p1[1] + a * u[1] - click_line[1]).powi(2);
            let db = (p1[0] + b * u[0] - click_line[0]).powi(2)
                + (p1[1] + b * u[1] - click_line[1]).powi(2);
            da.total_cmp(&db)
        })?;
        let ix = p1[0] + t_best * u[0];
        let iy = p1[1] + t_best * u[1];
        if !(ix.is_finite() && iy.is_finite()) {
            return None;
        }

        // Trim line to intersection
        let new_line = trim_line_to_point(line, [ix, iy], click_line)?;
        // Cut or extend the arc to the same corner.
        let new_arc = arc_to_angle(arc, arc_angle_at(ac, [ix, iy]), arc_angle_at(ac, click_arc));
        return Some((EntityType::Line(new_line), EntityType::Arc(new_arc), None));
    }

    // The candidates come from the kernel: a circle of `radius` tangent to
    // both has its centre where an offset of the line crosses an offset of
    // the arc's circle. What was here enumerated the same four combinations
    // by hand, with its own quadratic and its own sign conventions.
    for fillet in ranked_fillets(
        &line_curve(line),
        click_line,
        &arc_curve(arc),
        click_arc,
        radius,
    ) {
        let Some(new_line) = trim_line_to_point(line, fillet.tangent1, click_line) else {
            continue;
        };
        // A pick inside the portion being rounded can be past the touch.
        // Keep the side that continues smoothly into the joining arc.
        // Otherwise the two arcs double back and a polyline's neighbouring
        // straight segment can be dragged to the new tangent point.
        let [x, y] = fillet.tangent2;
        let at = arc_angle_at(ac, [x, y]);
        let along = (at - arc.start_angle).rem_euclid(TAU);
        let span = arc_span(arc.start_angle, arc.end_angle);
        let toward_line = (x - ac[0]) * (fillet.tangent1[1] - y)
            - (y - ac[1]) * (fillet.tangent1[0] - x);
        let new_arc = if along > 1e-9 && along < span - 1e-9 && toward_line != 0.0 {
            // Positive means the fillet leaves the touch counterclockwise.
            if toward_line > 0.0 {
                trim_arc(arc, arc.start_angle, at)
            } else {
                trim_arc(arc, at, arc.end_angle)
            }
        } else {
            arc_to_angle(arc, at, arc_angle_at(ac, click_arc))
        };
        return Some((
            EntityType::Line(new_line),
            EntityType::Arc(new_arc),
            Some(EntityType::Arc(fillet_entity(
                &fillet,
                radius,
                z,
                &line.common,
            ))),
        ));
    }
    None
}

/// Fillet two arcs.
fn fillet_arc_arc(
    a1: &ArcEnt,
    click1: [f64; 2],
    a2: &ArcEnt,
    click2: [f64; 2],
    radius: f64,
    z: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    let (c1, r1, _, _, _) = arc_geom(a1);
    let (c2, r2, _, _, _) = arc_geom(a2);

    if radius < 1e-9 {
        // r=0: trim both arcs to their intersection point
        let pts = circle_circle_pts(c1, r1, c2, r2);
        if pts.is_empty() {
            return None;
        }
        // Pick the intersection point nearest to the average of the two clicks
        let cx = (click1[0] + click2[0]) / 2.0;
        let cy = (click1[1] + click2[1]) / 2.0;
        let ip = *pts.iter().min_by(|a, b| {
            (a[0] - cx)
                .hypot(a[1] - cy)
                .total_cmp(&(b[0] - cx).hypot(b[1] - cy))
        })?;
        if !(ip[0].is_finite() && ip[1].is_finite()) {
            return None;
        }

        let new_a1 = arc_to_angle(a1, arc_angle_at(c1, ip), arc_angle_at(c1, click1));
        let new_a2 = arc_to_angle(a2, arc_angle_at(c2, ip), arc_angle_at(c2, click2));
        return Some((EntityType::Arc(new_a1), EntityType::Arc(new_a2), None));
    }

    // Same construction as the line-and-arc case, from the same place: the
    // centre is where an offset of one circle crosses an offset of the other.
    if let Some(fillet) = ranked_fillets(&arc_curve(a1), click1, &arc_curve(a2), click2, radius)
        .into_iter()
        .next()
    {
        // Each arc is cut back to its touch, or extended to it.
        let new_a1 = arc_to_angle(
            a1,
            arc_angle_at(c1, fillet.tangent1),
            arc_angle_at(c1, click1),
        );
        let new_a2 = arc_to_angle(
            a2,
            arc_angle_at(c2, fillet.tangent2),
            arc_angle_at(c2, click2),
        );
        return Some((
            EntityType::Arc(new_a1),
            EntityType::Arc(new_a2),
            Some(EntityType::Arc(fillet_entity(
                &fillet, radius, z, &a1.common,
            ))),
        ));
    }
    None
}

/// FILLET where one side is a circle, ellipse or spline. The kernel finds the
/// tangent arcs; each side is then cut back to its tangent point, keeping the
/// part that was picked. A closed curve has no end to cut back and is left
/// whole.
fn fillet_curves(
    e1: &FilletEntity,
    click1: [f64; 2],
    e2: &FilletEntity,
    click2: [f64; 2],
    radius: f64,
    z: f64,
) -> Option<(EntityType, EntityType, Option<EntityType>)> {
    if radius < 1e-9 {
        return None;
    }
    let (a, b) = (e1.kernel_curve()?, e2.kernel_curve()?);
    let common = match e1 {
        FilletEntity::Line(l) => l.common.clone(),
        FilletEntity::Arc(a) => a.common.clone(),
        FilletEntity::LwPoly { poly, .. } => poly.common.clone(),
        FilletEntity::Curve(entity) => entity.common().clone(),
    };
    for fillet in ranked_fillets(&a, click1, &b, click2, radius) {
        let (Some(first), Some(second)) = (
            trim_to_tangent(e1, &a, fillet.tangent1, click1),
            trim_to_tangent(e2, &b, fillet.tangent2, click2),
        ) else {
            continue;
        };
        return Some((
            first,
            second,
            Some(EntityType::Arc(fillet_entity(&fillet, radius, z, &common))),
        ));
    }
    None
}

/// One side of a fillet cut back to where the arc touches it, the picked part
/// kept. `None` when the touch is off a bounded curve's drawn part — only a
/// line may be extended to meet the arc.
fn trim_to_tangent(
    entity: &FilletEntity,
    curve: &KernelCurve,
    touch: [f64; 2],
    click: [f64; 2],
) -> Option<EntityType> {
    match entity {
        FilletEntity::Line(l) => trim_line_to_point(l, touch, click).map(EntityType::Line),
        FilletEntity::LwPoly { poly, seg_idx, .. } => {
            let line = lwpoly_seg_as_line(poly, *seg_idx);
            let trimmed = trim_line_to_point(&line, touch, click)?;
            Some(EntityType::LwPolyline(rebuild_poly_from_trimmed_line(
                poly, *seg_idx, &line, &trimmed,
            )))
        }
        FilletEntity::Arc(arc) => {
            let (centre, _, start, end, _) = arc_geom(arc);
            let at = arc_angle_at(centre, touch);
            let clamped = clamp_angle_to_arc(at, start, end);
            if (norm_angle(at) - norm_angle(clamped)).abs() > 0.01 {
                return None;
            }
            let picked = clamp_angle_to_arc(arc_angle_at(centre, click), start, end);
            Some(EntityType::Arc(
                if (clamped - start).rem_euclid(TAU) <= (picked - start).rem_euclid(TAU) {
                    trim_arc(arc, clamped, end)
                } else {
                    trim_arc(arc, start, clamped)
                },
            ))
        }
        FilletEntity::Curve(source) => {
            let at = curve.parameter_at(touch);
            let on = curve.point_at(at);
            let scale = 1e-6 * (1.0 + touch[0].abs().max(touch[1].abs()));
            if (on[0] - touch[0]).hypot(on[1] - touch[1]) > scale.max(1e-6 * curve.length()) {
                return None;
            }
            if curve.is_closed() {
                return Some(source.clone());
            }
            let keep_end = curve.parameter_at(click) >= at;
            match source {
                // Its plan image runs the entity's own parameter only when
                // it faces up; a mirrored one is left alone.
                EntityType::Ellipse(ellipse) if ellipse.normal.z > 0.0 => {
                    let mut trimmed = ellipse.clone();
                    trimmed.common.handle = Handle::NULL;
                    let sweep = {
                        let raw = ellipse.end_parameter - ellipse.start_parameter;
                        if raw <= 0.0 {
                            raw + TAU
                        } else {
                            raw
                        }
                    };
                    let cut = ellipse.start_parameter + at * sweep;
                    if keep_end {
                        trimmed.start_parameter = cut;
                    } else {
                        trimmed.end_parameter = cut;
                    }
                    Some(EntityType::Ellipse(trimmed))
                }
                EntityType::Spline(spline) => {
                    let (low, high) = super::spline_ops::spline_range(spline)?;
                    let (head, tail) =
                        super::spline_ops::spline_cut(spline, low + at * (high - low))?;
                    Some(EntityType::Spline(if keep_end { Box::new(tail) } else { Box::new(head) }))
                }
                _ => None,
            }
        }
    }
}

/// Trim a line endpoint nearest to the intersection point, keeping the click side.
fn trim_line_to_point(line: &LineEnt, isect: [f64; 2], click: [f64; 2]) -> Option<LineEnt> {
    let mut l = line.clone();
    l.common.handle = Handle::NULL;
    let (p1, _, u, len) = line_geom(line);
    if len < 1e-12 {
        return None;
    }
    // Parameter of intersection
    let t_i = (isect[0] - p1[0]) * u[0] + (isect[1] - p1[1]) * u[1];
    // Parameter of click
    let t_c = (click[0] - p1[0]) * u[0] + (click[1] - p1[1]) * u[1];
    // If click is past intersection on the + side, keep intersection..end
    if t_c >= t_i {
        l.start = Vector3::new(isect[0], isect[1], line.start.z);
    } else {
        l.end = Vector3::new(isect[0], isect[1], line.end.z);
    }
    Some(l)
}

// ── Chamfer ────────────────────────────────────────────────────────────────

/// The plane of the first picked curve that lies on a side plane, and the
/// picked objects laid flat in it, if they all lie there.
fn side_plane_of(
    all_entities: &[EntityType],
    index: &ModifyEntityIndex,
    handles: &[Handle],
) -> Option<(ProjectionFrame, Option<Vec<EntityType>>)> {
    let mut picked: Vec<&EntityType> = Vec::with_capacity(handles.len());
    for (k, handle) in handles.iter().enumerate() {
        if !handles[..k].contains(handle) {
            picked.push(index.get(all_entities, *handle)?);
        }
    }
    let frame = picked.iter().find_map(|entity| side_plane(entity))?;
    Some((frame, laid_flat(&frame, &picked)))
}

/// The picked object cannot be used: says so and asks again.
fn not_filleted() -> CmdResult {
    CmdResult::ReportError(
        t!("Select a line, an arc, a circle, a curve or a 2D polyline.").into_owned(),
    )
}

fn lines_parallel(l1: &LineEnt, l2: &LineEnt) -> bool {
    let (_, _, u1, _) = line_geom(l1);
    let (_, _, u2, _) = line_geom(l2);
    (u1[0] * u2[1] - u1[1] * u2[0]).abs() <= 1.0e-6
}

/// What a chamfer takes off the two lines of a corner.
#[derive(Clone, Copy)]
enum ChamferCut {
    /// A distance from the corner along the first line and along the second.
    Distances(f64, f64),
    /// A length along the first line and the angle (radians) between that
    /// line and the cut.
    Angle(f64, f64),
}

impl ChamferCut {
    fn is_zero(self) -> bool {
        match self {
            Self::Distances(d1, d2) => d1 <= 1.0e-9 && d2 <= 1.0e-9,
            Self::Angle(length, angle) => length <= 1.0e-9 || angle <= 1.0e-9,
        }
    }

    /// Both distances for lines that leave the corner along `dir1` and
    /// `dir2`; `None` when a cut at that angle never meets the second line.
    fn distances(self, dir1: [f64; 2], dir2: [f64; 2]) -> Option<(f64, f64)> {
        match self {
            Self::Distances(d1, d2) => Some((d1, d2)),
            Self::Angle(length, angle) => {
                let cross = dir1[0] * dir2[1] - dir1[1] * dir2[0];
                let corner = cross.abs().atan2(dir1[0] * dir2[0] + dir1[1] * dir2[1]);
                let far = (corner + angle).sin();
                (corner + angle < std::f64::consts::PI && far > 1.0e-9)
                    .then(|| (length, length * angle.sin() / far))
            }
        }
    }
}

/// Compute chamfer: trim l1 by dist1 from intersection, l2 by dist2, add chamfer line.
/// The chamfer line is `None` when both distances are zero: the lines then
/// simply meet at their corner and a zero-length line would be left behind.
///
/// Two lines out of the XY plane meet in the plane they share.
fn compute_chamfer(
    l1: &LineEnt,
    click1: DVec3,
    l2: &LineEnt,
    click2: DVec3,
    cut: ChamferCut,
) -> Option<Corner> {
    let in_plan = |l1: &LineEnt, click1, l2: &LineEnt, click2| {
        compute_plan_chamfer(l1, click1, l2, click2, cut)
    };
    corner_in_its_plane(l1, click1, l2, click2, in_plan).unwrap_or_else(|| {
        in_plan(l1, [click1.x, click1.y], l2, [click2.x, click2.y])
    })
}

fn compute_plan_chamfer(
    l1: &LineEnt,
    click1: [f64; 2],
    l2: &LineEnt,
    click2: [f64; 2],
    cut: ChamferCut,
) -> Option<Corner> {
    let (p1, _, u1, _) = line_geom(l1);
    let (p3, _, u2, _) = line_geom(l2);

    let (t_p, _u_p) = ll(p1[0], p1[1], u1[0], u1[1], p3[0], p3[1], u2[0], u2[1])?;

    let px = p1[0] + t_p * u1[0];
    let py = p1[1] + t_p * u1[1];
    let z = l1.start.z;

    let s1 = project_click(click1, [px, py], u1);
    let s2 = project_click(click2, [px, py], u2);
    let dir1 = if s1 >= 0.0 {
        [u1[0], u1[1]]
    } else {
        [-u1[0], -u1[1]]
    };
    let dir2 = if s2 >= 0.0 {
        [u2[0], u2[1]]
    } else {
        [-u2[0], -u2[1]]
    };

    // Chamfer points: back off dist from P along keep-direction
    let (dist1, dist2) = cut.distances(dir1, dir2)?;
    let c1 = [px + dist1 * dir1[0], py + dist1 * dir1[1]];
    let c2 = [px + dist2 * dir2[0], py + dist2 * dir2[1]];

    // Trim l1 to c1 and l2 to c2
    let new_l1 = trim_to_xy(l1, c1, dir1, u1)?;
    let new_l2 = trim_to_xy(l2, c2, dir2, u2)?;

    // Chamfer line
    let cline = (!same_xy(c1, c2)).then(|| {
        let mut cline = l1.clone();
        cline.common.handle = Handle::NULL;
        cline.start = Vector3::new(c1[0], c1[1], z);
        cline.end = Vector3::new(c2[0], c2[1], z);
        EntityType::Line(cline)
    });

    Some((EntityType::Line(new_l1), EntityType::Line(new_l2), cline))
}

// ══════════════════════════════════════════════════════════════════════════
// FilletCommand
// ══════════════════════════════════════════════════════════════════════════

enum FilletStep {
    First,
    Polyline,

    // Radius may be typed directly or measured by picking two points.
    WaitingForRadius,

    /// Trim / No trim: whether the picked objects are cut back to the arc.
    TrimMode,

    RadiusSecondPoint {
        first: DVec3,
    },

    Second {
        h1: Handle,
        e1: Box<FilletEntity>,
        /// The first pick, in world space: two lines out of the XY plane
        /// fillet in the plane they share.
        click1: DVec3,
    },
}

/// The refusal a no-trim FILLET prints when the radius is zero: there is no
/// arc to add.
const NO_TRIM_FILLET_ZERO: &str = "A zero radius with No trim leaves nothing to add.";

/// Gives the entities still without a handle the ones the drawing gave them,
/// in order.
fn take_handles(entities: &mut [EntityType], mut handles: impl Iterator<Item = Handle>) {
    for entity in entities.iter_mut().filter(|e| e.common().handle.is_null()) {
        let Some(handle) = handles.next() else {
            break;
        };
        entity.common_mut().handle = handle;
    }
}

pub struct FilletCommand {
    radius: f64,
    /// Whether the picked source entities are shortened to the tangent points
    /// (the shared TRIMMODE, changed through the Trim option).
    trim: bool,
    step: FilletStep,
    all_entities: Vec<EntityType>,
    entity_index: ModifyEntityIndex,
    /// First-object pick to restore after a radius entry made mid-selection
    /// (i.e. "R" pressed after the first object was already picked), so the
    /// command resumes at the second pick instead of restarting selection.
    resume_second: Option<(Handle, Box<FilletEntity>, DVec3)>,
    /// Multiple option: keep filleting until Enter / Esc.
    multiple: bool,
    /// Fillets applied by this command that Undo can still take back.
    made: usize,
}

impl FilletCommand {
    pub fn new(radius: f64, all_entities: Vec<EntityType>) -> Self {
        let all_entities: Vec<EntityType> = all_entities
            .iter()
            .map(crate::entities::curve::entity_with_lwpolyline_world_xy)
            .collect();
        let entity_index = ModifyEntityIndex::build(&all_entities);
        Self {
            radius,
            trim: defaults::get_fillet_trim(),
            step: FilletStep::First,
            all_entities,
            entity_index,
            resume_second: None,
            multiple: false,
            made: 0,
        }
    }

    /// Switch to the radius sub-step, remembering the first pick (if any) so
    /// it can be restored afterwards.
    fn enter_radius_substep(&mut self) {
        self.enter_substep(FilletStep::WaitingForRadius);
    }

    fn enter_substep(&mut self, step: FilletStep) {
        self.resume_second = if let FilletStep::Second { h1, e1, click1 } = &self.step {
            Some((*h1, e1.clone(), *click1))
        } else {
            None
        };
        self.step = step;
    }

    /// Leave the radius sub-step, resuming the second pick when a first object
    /// was already chosen, otherwise restarting at the first pick.
    fn resume_after_radius(&mut self) {
        self.step = match self.resume_second.take() {
            Some((h1, e1, click1)) => FilletStep::Second { h1, e1, click1 },
            None => FilletStep::First,
        };
    }

    /// The picked objects laid flat when one of them is a curve on a side
    /// plane, with a FILLET at its first pick to work on them. The outer
    /// `None` leaves the pick to the plan code, the inner one says that the
    /// objects do not lie in one plane.
    fn on_side_plane(&self, handles: &[Handle]) -> Option<Option<(ProjectionFrame, Self)>> {
        let (frame, entities) = side_plane_of(&self.all_entities, &self.entity_index, handles)?;
        Some(entities.map(|entities| {
            let entity_index = ModifyEntityIndex::build(&entities);
            let flat = Self {
                radius: self.radius,
                trim: self.trim,
                step: FilletStep::First,
                all_entities: entities,
                entity_index,
                resume_second: None,
                multiple: false,
                made: 0,
            };
            (frame, flat)
        }))
    }

    /// [`Self::on_side_plane`] with the first pick made, for the second one on
    /// `handle`.
    fn second_on_side_plane(&self, handle: Handle) -> Option<Option<(ProjectionFrame, Self)>> {
        let FilletStep::Second { h1, click1, .. } = &self.step else {
            return None;
        };
        Some(self.on_side_plane(&[*h1, handle])?.map(|(frame, mut flat)| {
            flat.on_entity_pick(*h1, frame.point(*click1));
            (frame, flat)
        }))
    }

    /// A pick with a curve on a side plane, worked out in that plane; `None`
    /// for the picks the plan code takes.
    fn pick_on_side_plane(&mut self, handle: Handle, pt: DVec3) -> Option<CmdResult> {
        if matches!(self.step, FilletStep::First) {
            let (frame, mut flat) = self.on_side_plane(&[handle])??;
            let result = flat.on_entity_pick(handle, frame.point(pt));
            if let FilletStep::Second { h1, e1, .. } = flat.step {
                self.step = FilletStep::Second { h1, e1, click1: pt };
            }
            return Some(result);
        }
        let Some((frame, mut flat)) = self.second_on_side_plane(handle)? else {
            return Some(not_filleted());
        };
        let result = flat.on_entity_pick(handle, frame.point(pt));
        if matches!(flat.step, FilletStep::First) {
            self.step = FilletStep::First;
            self.resume_second = None;
        }
        Some(match result {
            CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _)) => {
                for (_, entities) in &mut replacements {
                    frame.entities_out(entities);
                }
                self.continue_after_fillet(replacements)
            }
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(mut added)) => {
                frame.entities_out(&mut added);
                match added.pop() {
                    Some(arc) => self.continue_after_addition(arc),
                    None => CmdResult::NeedPoint,
                }
            }
            other => other,
        })
    }

    fn continue_after_fillet(
        &mut self,
        mut replacements: Vec<(Handle, Vec<EntityType>)>,
    ) -> CmdResult {
        for entity in replacements
            .iter_mut()
            .flat_map(|(_, entities)| entities.iter_mut())
        {
            if let EntityType::LwPolyline(poly) = entity {
                drop_zero_length_segments(poly);
            }
        }
        // Single mode replaces and ends, like CHAMFER.
        if !self.multiple {
            return CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, vec![]));
        }
        self.all_entities.retain(|entity| {
            !replacements
                .iter()
                .any(|(handle, _)| entity.common().handle == *handle)
        });
        // The stored copies get fresh handles; until `on_entity_replaced`
        // hands them over the cached copies carry none, so a later pick of a
        // replaced line finds it.
        self.all_entities.extend(
            replacements
                .iter()
                .flat_map(|(_, entities)| entities.iter().cloned())
                .map(|mut entity| {
                    entity.common_mut().handle = Handle::NULL;
                    entity
                }),
        );
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = FilletStep::First;
        self.resume_second = None;
        self.made += 1;
        CmdResult::Edit(DocumentEdit::ReplaceManyContinue(replacements))
    }

    /// Keep both source lines and add only the tangent arc. The host commits
    /// the addition as one undo step and notifies this command of its new handle.
    fn continue_after_addition(&mut self, addition: EntityType) -> CmdResult {
        self.all_entities.push(addition.clone());
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = FilletStep::First;
        self.resume_second = None;
        self.made += 1;
        if self.multiple {
            CmdResult::Edit(DocumentEdit::CommitEntities(vec![addition]))
        } else {
            CmdResult::Edit(DocumentEdit::CommitEntitiesAndExit(vec![addition]))
        }
    }

    /// Undo option: take back the last fillet of this command. The host
    /// undoes the document step and then hands the restored entities back
    /// through `on_document_undone`.
    fn undo_last(&mut self) -> Option<CmdResult> {
        if self.made == 0 {
            return None;
        }
        self.made -= 1;
        Some(CmdResult::UndoDocument)
    }
}

impl CadCommand for FilletCommand {
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let FilletStep::RadiusSecondPoint { first } = self.step else {
            return None;
        };

        Some(WireModel::solid_f64(
            "fillet_radius_preview".into(),
            vec![[first.x, first.y, first.z], [pt.x, pt.y, pt.z]],
            WireModel::CYAN,
            false,
        ))
    }
    fn name(&self) -> &'static str {
        "FILLET"
    }

    fn prompt(&self) -> String {
        match &self.step {
            FilletStep::First => crate::tf!(
                "FILLET  Select first object or [Polyline/Radius]  [R={}]:",
                crate::entities::prompt_values::length(self.radius)
            )
            .into_owned(),
            FilletStep::Polyline => crate::tf!(
                "FILLET  Select 2D polyline  [R={}]:",
                crate::entities::prompt_values::length(self.radius)
            )
            .into_owned(),
            FilletStep::WaitingForRadius => crate::tf!(
                "FILLET  Specify fillet radius or first point <{}>:",
                crate::entities::prompt_values::length(self.radius)
            )
            .into_owned(),

            FilletStep::RadiusSecondPoint { .. } => {
                crate::t!("FILLET  Specify second point for radius:").into_owned()
            }
            FilletStep::TrimMode => if self.trim {
                crate::t!("FILLET  Enter Trim mode option [Trim/No trim] <Trim>:")
            } else {
                crate::t!("FILLET  Enter Trim mode option [Trim/No trim] <No trim>:")
            }
            .into_owned(),
            FilletStep::Second { .. } => crate::tf!(
                "FILLET  Select second object (Line/Arc/LwPolyline)  [R={}]:",
                crate::entities::prompt_values::length(self.radius)
            )
            .into_owned(),
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;

        match self.step {
            FilletStep::First => {
                let mut opts = Vec::new();
                if self.made > 0 {
                    opts.push(CmdOption::new("Undo", "U"));
                }
                opts.push(CmdOption::new("Polyline", "P"));
                opts.push(CmdOption::new("Radius", "R"));
                opts.push(CmdOption::new("Trim", "T"));
                if !self.multiple {
                    opts.push(CmdOption::new("Multiple", "M"));
                }
                opts
            }
            FilletStep::Second { .. } => {
                vec![CmdOption::new("Radius", "R"), CmdOption::new("Trim", "T")]
            }
            FilletStep::TrimMode => {
                vec![CmdOption::new("Trim", "T"), CmdOption::new("No trim", "N")]
            }
            FilletStep::Polyline
            | FilletStep::WaitingForRadius
            | FilletStep::RadiusSecondPoint { .. } => vec![],
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(
            self.step,
            FilletStep::WaitingForRadius | FilletStep::TrimMode
        )
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match self.step {
            FilletStep::WaitingForRadius => {
                let t = text.trim();
                if t.is_empty() {
                    // Keep current radius, resume where the radius was requested.
                    self.resume_after_radius();
                    return Some(CmdResult::NeedPoint);
                }
                match crate::entities::common::parse_typed_length(t) {
                    Some(v) if v >= 0.0 => {
                        self.radius = v;
                        defaults::set_fillet_radius(v);
                        self.resume_after_radius();
                        Some(CmdResult::NeedPoint)
                    }
                    // A typed coordinate is the first of two points for it.
                    None if t.contains(',') => None,
                    _ => Some(CmdResult::ReportError(t!("Not a numeric value").into_owned())),
                }
            }
            FilletStep::TrimMode => {
                match text.trim().to_uppercase().as_str() {
                    "" => {}
                    "T" | "TRIM" => {
                        self.trim = true;
                        defaults::set_fillet_trim(true);
                    }
                    "N" | "NO TRIM" | "NOTRIM" => {
                        self.trim = false;
                        defaults::set_fillet_trim(false);
                    }
                    _ => return Some(CmdResult::NeedPoint),
                }
                self.resume_after_radius();
                Some(CmdResult::NeedPoint)
            }
            FilletStep::First | FilletStep::Second { .. } => {
                let t = text.trim();
                let upper = t.to_uppercase();
                if matches!(self.step, FilletStep::First) && upper == "P" {
                    self.step = FilletStep::Polyline;
                    return Some(CmdResult::NeedPoint);
                }
                if upper == "U" || upper == "UNDO" {
                    return self.undo_last();
                }
                if matches!(self.step, FilletStep::First) && (upper == "M" || upper == "MULTIPLE") {
                    self.multiple = true;
                    return Some(CmdResult::NeedPoint);
                }
                if upper == "T" || upper == "TRIM" {
                    self.enter_substep(FilletStep::TrimMode);
                    return Some(CmdResult::NeedPoint);
                }
                // "R" alone → enter sub-step to collect radius
                if upper == "R" {
                    self.enter_radius_substep();
                    return Some(CmdResult::NeedPoint);
                }
                // "R 5.0" inline shorthand
                if t.starts_with(['r', 'R']) {
                    let body = t[1..].trim();
                    if let Some(v) = crate::entities::common::parse_typed_length(body) {
                        if v >= 0.0 {
                            self.radius = v;
                            defaults::set_fillet_radius(v);
                        }
                        // Stay in the current step (keeps any first pick).
                        return Some(CmdResult::NeedPoint);
                    }
                    // "R" + invalid body → enter sub-step
                    self.enter_radius_substep();
                    return Some(CmdResult::NeedPoint);
                }
                None
            }
            FilletStep::Polyline | FilletStep::RadiusSecondPoint { .. } => None,
        }
    }

    fn needs_entity_pick(&self) -> bool {
        !matches!(
            self.step,
            FilletStep::WaitingForRadius
                | FilletStep::RadiusSecondPoint { .. }
                | FilletStep::TrimMode
        )
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        self.undo_last()
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if let Some(result) = self.pick_on_side_plane(handle, pt) {
            return result;
        }
        let click = [pt.x, pt.y]; // drawing plane is world XY

        match &self.step {
            FilletStep::WaitingForRadius
            | FilletStep::RadiusSecondPoint { .. }
            | FilletStep::TrimMode => CmdResult::NeedPoint,

            FilletStep::Polyline => {
                let poly = self
                    .entity_index
                    .get(&self.all_entities, handle)
                    .and_then(|entity| match entity {
                        EntityType::LwPolyline(poly) => Some(poly.clone()),
                        _ => None,
                    });

                let Some(poly) = poly else {
                    return CmdResult::ReportError(t!("Select a 2D polyline.").into_owned());
                };

                let Some(result) = fillet_entire_lwpolyline(&poly, self.radius) else {
                    return CmdResult::NeedPoint;
                };

                self.continue_after_fillet(vec![(handle, vec![EntityType::LwPolyline(result)])])
            }
            FilletStep::First => {
                let e1 = self
                    .entity_index
                    .get(&self.all_entities, handle)
                    .and_then(|entity| match entity {
                        EntityType::LwPolyline(p) => {
                            Some(FilletEntity::from_lwpoly(p, handle, click))
                        }
                        other => FilletEntity::from_entity(other),
                    });
                if let Some(e) = e1 {
                    self.step = FilletStep::Second {
                        h1: handle,
                        e1: Box::new(e),
                        click1: pt,
                    };
                    CmdResult::NeedPoint
                } else {
                    not_filleted()
                }
            }
            FilletStep::Second { h1, e1, click1 } => {
                let h1 = *h1;
                let e1 = e1.clone();
                let click1_3d = *click1;
                let click1 = [click1_3d.x, click1_3d.y];
                let same_entity = handle == h1;

                // For non-LwPoly entities, reject same-entity re-picks.
                if same_entity && !matches!(*e1, FilletEntity::LwPoly { .. }) {
                    return CmdResult::NeedPoint;
                }

                let e2 = self
                    .entity_index
                    .get(&self.all_entities, handle)
                    .and_then(|entity| match entity {
                        EntityType::LwPolyline(p) => {
                            Some(FilletEntity::from_lwpoly(p, handle, click))
                        }
                        other => FilletEntity::from_entity(other),
                    });

                if let Some(e2) = e2 {
                    let result = fillet_lines_in_their_plane(&e1, click1_3d, &e2, pt, self.radius)
                        .unwrap_or_else(|| {
                            compute_fillet_entities(&e1, click1, &e2, click, self.radius)
                        });
                    match result {
                        Some((new_e1, new_e2, maybe_arc)) => {
                            // No trim: the objects stay as they are; only the
                            // arc is added (#1558).
                            if !self.trim {
                                return match maybe_arc {
                                    Some(arc) => self.continue_after_addition(arc),
                                    // A zero radius makes no arc: say so and
                                    // start over, as a zero-distance no-trim
                                    // CHAMFER does.
                                    None => {
                                        self.step = FilletStep::First;
                                        self.resume_second = None;
                                        CmdResult::ReportError(NO_TRIM_FILLET_ZERO.to_string())
                                    }
                                };
                            }
                            // A polyline filleted with a line or arc takes
                            // the fillet and the other object in.
                            let joined = joined_poly_fillet(
                                &e1,
                                &e2,
                                &new_e1,
                                &new_e2,
                                maybe_arc.as_ref(),
                                same_entity,
                            )
                            .map(|(poly, into_first)| {
                                let (keep, gone) = if into_first {
                                    (h1, handle)
                                } else {
                                    (handle, h1)
                                };
                                let poly = EntityType::LwPolyline(poly);
                                vec![(keep, vec![poly]), (gone, Vec::new())]
                            });
                            let original1 = self.entity_index.get(&self.all_entities, h1).cloned();
                            let original2 =
                                self.entity_index.get(&self.all_entities, handle).cloned();
                            // An XLINE or RAY is not taken into a polyline.
                            let joined = joined.filter(|_| {
                                !is_infinite(original1.as_ref()) && !is_infinite(original2.as_ref())
                            });
                            if let Some(replacements) = joined {
                                return self.continue_after_fillet(replacements);
                            }
                            let new_e1 = restore_infinite(original1.as_ref(), new_e1);
                            let new_e2 = restore_infinite(original2.as_ref(), new_e2);
                            let mut first_replacements = vec![new_e1];
                            // A polyline corner carries its fillet as a bulge.
                            if let Some(arc) = maybe_arc.filter(|_| !same_entity) {
                                first_replacements.push(arc);
                            }
                            let replacements = if same_entity {
                                // Corner fillet: both results are the same rebuilt poly.
                                vec![(h1, first_replacements)]
                            } else {
                                vec![(h1, first_replacements), (handle, vec![new_e2])]
                            };
                            self.continue_after_fillet(replacements)
                        }
                        None => CmdResult::ReportError(t!("Radius is too large.").into_owned()),
                    }
                } else {
                    not_filleted()
                }
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            FilletStep::WaitingForRadius => {
                // First point of the temporary radius measurement.
                self.step = FilletStep::RadiusSecondPoint { first: pt };
                CmdResult::NeedPoint
            }

            FilletStep::RadiusSecondPoint { first } => {
                let radius = first.distance(pt);

                // Ignore an accidental zero-length measurement.
                if radius > 1.0e-9 {
                    self.radius = radius;
                    defaults::set_fillet_radius(radius);
                    self.resume_after_radius();
                }

                CmdResult::NeedPoint
            }

            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        // Enter at the radius or trim prompt accepts its default.
        if self.input_kind().wants_text() {
            return self.on_text_input("").unwrap_or(CmdResult::NeedPoint);
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }

    fn preview_extras(&self) -> Option<&dyn crate::command::PreviewExtras> {
        Some(self)
    }

    fn hover_entity(&self) -> Option<&dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn hover_entity_mut(&mut self) -> Option<&mut dyn crate::command::HoverEntity> {
        Some(self)
    }

    fn commit_preferences(&self) -> Option<&dyn crate::command::CommitPreferences> {
        Some(self)
    }

    fn document_feedback_mut(&mut self) -> Option<&mut dyn crate::command::DocumentFeedback> {
        Some(self)
    }
}

impl crate::command::DocumentFeedback for FilletCommand {
    fn on_document_undone(&mut self, document: &document::Document) {
        self.all_entities = document
            .entities()
            .map(crate::entities::curve::entity_with_lwpolyline_world_xy)
            .collect();
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
        self.step = FilletStep::First;
        self.resume_second = None;
    }
    fn on_entities_committed(&mut self, entities: &[EntityType]) {
        take_handles(&mut self.all_entities, entities.iter().map(|e| e.common().handle));
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
    }
    fn on_entity_replaced(&mut self, _old: Handle, new_handles: &[Handle]) {
        take_handles(&mut self.all_entities, new_handles.iter().copied());
        self.entity_index = ModifyEntityIndex::build(&self.all_entities);
    }
}

impl crate::command::CommitPreferences for FilletCommand {
    fn preserve_commit_layer(&self) -> bool {
        // Derived no-trim geometry stays on the picked line's layer rather
        // than being moved to the current creation layer.
        true
    }

    fn preserve_commit_appearance(&self) -> bool {
        true
    }
}

impl crate::command::HoverEntity for FilletCommand {
    fn on_hover_entity(&mut self, handle: Handle, pt: DVec3) -> Vec<WireModel> {
        let side = match &self.step {
            FilletStep::First => self.on_side_plane(&[handle]),
            _ => self.second_on_side_plane(handle),
        };
        if let Some((frame, mut flat)) = side.flatten() {
            return frame.wires(flat.on_hover_entity(handle, frame.point(pt)));
        }
        let mut result = None;
        let mut wires = self.hover_preview(handle, pt, &mut result);
        // The first pick keeps a selection halo until the second one; the
        // candidate under the cursor gets the hover halo.
        if let FilletStep::Second { h1, e1, click1 } = &self.step {
            let first = self.entity_index.get(&self.all_entities, *h1);
            let candidate = self.entity_index.get(&self.all_entities, handle).filter(|_| {
                handle != *h1 || matches!(**e1, FilletEntity::LwPoly { .. })
            });
            wires.extend(second_step_halos(
                "fillet",
                CornerTool::Fillet,
                (first, [click1.x, click1.y]),
                (candidate, [pt.x, pt.y]),
                result.as_ref(),
            ));
        }
        wires
    }
}

impl crate::command::PreviewExtras for FilletCommand {
    /// The first pick's selection halo, kept until the second pick.
    fn persistent_preview_wires(&self) -> Vec<WireModel> {
        let FilletStep::Second { h1, click1, .. } = &self.step else {
            return vec![];
        };
        if let Some((frame, mut flat)) = self.on_side_plane(&[*h1]).flatten() {
            flat.on_entity_pick(*h1, frame.point(*click1));
            return frame.wires(flat.persistent_preview_wires());
        }
        pick_halo(
            self.entity_index.get(&self.all_entities, *h1),
            [click1.x, click1.y],
            CornerTool::Fillet,
            "fillet_first",
            WireModel::SELECTED,
        )
        .into_iter()
        .collect()
    }
}

impl FilletCommand {
    /// The preview wires under the cursor; `result` receives what the second
    /// pick would leave when it trims or extends the objects.
    fn hover_preview(
        &mut self,
        handle: Handle,
        pt: DVec3,
        result: &mut Option<PickedResult>,
    ) -> Vec<WireModel> {
        if handle.is_null() {
            return vec![];
        }
        let click = [pt.x, pt.y];

        match &self.step {
            FilletStep::WaitingForRadius
            | FilletStep::RadiusSecondPoint { .. }
            | FilletStep::TrimMode => vec![],
            FilletStep::Polyline => {
                let preview = self.entity_index.get(&self.all_entities, handle).and_then(
                    |entity| match entity {
                        EntityType::LwPolyline(poly) => fillet_entire_lwpolyline(poly, self.radius),
                        _ => None,
                    },
                );

                preview
                    .map(|poly| {
                        vec![result_wire("fillet_polyline_preview", EntityType::LwPolyline(poly))]
                    })
                    .unwrap_or_default()
            }
            FilletStep::First => pick_halo(
                self.entity_index.get(&self.all_entities, handle),
                click,
                CornerTool::Fillet,
                "fillet_hover",
                WireModel::hover(),
            )
            .into_iter()
            .collect(),
            FilletStep::Second { h1, e1, click1 } => {
                let h1 = *h1;
                if handle == h1 && !matches!(**e1, FilletEntity::LwPoly { .. }) {
                    return vec![];
                }
                let e1 = e1.clone();
                let click1 = *click1;
                let e2 = self
                    .entity_index
                    .get(&self.all_entities, handle)
                    .and_then(|entity| match entity {
                        EntityType::LwPolyline(p) => {
                            Some(FilletEntity::from_lwpoly(p, handle, click))
                        }
                        other => FilletEntity::from_entity(other),
                    });
                if let Some(e2) = e2 {
                    if let Some((new_e1, new_e2, maybe_arc)) =
                        fillet_lines_in_their_plane(&e1, click1, &e2, pt, self.radius)
                            .unwrap_or_else(|| {
                                let click1 = [click1.x, click1.y];
                                compute_fillet_entities(&e1, click1, &e2, click, self.radius)
                            })
                    {
                        if self.trim {
                            *result = Some(PickedResult {
                                first: new_e1.clone(),
                                second: new_e2.clone(),
                                connector: maybe_arc.clone(),
                            });
                        }
                        // The polyline the commit joins, not its parts.
                        let first = self.entity_index.get(&self.all_entities, h1);
                        let second = self.entity_index.get(&self.all_entities, handle);
                        let joined = joined_poly_fillet(
                            &e1,
                            &e2,
                            &new_e1,
                            &new_e2,
                            maybe_arc.as_ref(),
                            handle == h1,
                        )
                        .filter(|_| self.trim && !is_infinite(first) && !is_infinite(second));
                        if let Some((poly, _)) = joined {
                            return vec![result_wire("fillet_joined", EntityType::LwPolyline(poly))];
                        }
                        let mut out = Vec::new();
                        if self.trim {
                            out.push(result_wire("fillet_e1", restore_infinite(first, new_e1)));
                            // A corner on one polyline already contains its fillet.
                            if handle != h1 {
                                out.push(result_wire("fillet_e2", restore_infinite(second, new_e2)));
                            }
                        }
                        if let Some(arc) = maybe_arc.filter(|_| !self.trim || handle != h1) {
                            out.push(result_wire("fillet_arc", arc));
                        }
                        return out;
                    }
                }
                vec![]
            }
        }
    }
}

impl crate::command::DynamicInput for FilletCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if matches!(self.step, FilletStep::WaitingForRadius) {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
}

/// A radius-0 fillet over an existing arc leaves its two ends on one point;
/// the zero-length segment between them blocked every later fillet of that
/// corner (#1422). The later vertex carries the next segment, so it survives.
fn drop_zero_length_segments(poly: &mut LwPolyline) {
    let same = |a: &LwVertex, b: &LwVertex| {
        (a.location.x - b.location.x).abs() < 1e-9 && (a.location.y - b.location.y).abs() < 1e-9
    };
    let mut i = 0;
    while i + 1 < poly.vertices.len() && poly.vertices.len() > 2 {
        if same(&poly.vertices[i], &poly.vertices[i + 1]) {
            poly.vertices.remove(i);
        } else {
            i += 1;
        }
    }
    if poly.is_closed && poly.vertices.len() > 2 {
        let n = poly.vertices.len();
        if same(&poly.vertices[n - 1], &poly.vertices[0]) {
            poly.vertices.pop();
        }
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["CHAMFER"]
}); // ChamferCommand
inventory::submit!(crate::command::CommandRegistration { names: &["FILLET"] }); // FilletCommand

#[cfg(test)]
mod precision_tests;

#[cfg(test)]
mod tests;
