//! Hatch boundaries from drawing objects, and the other changes to a hatch object.

use super::hatch;
use lisp_cad::bridge::HatchEdit;
use ocs_plugin_api::host::codec::entities::hatch::{
    BoundaryEdge, BoundaryPath, BoundaryPathFlags, CircularArcEdge, EllipticArcEdge, Hatch,
    HatchPatternType, LineEdge, SplineEdge,
};
use ocs_plugin_api::host::codec::entities::{Entity, LwPolyline, Spline};
use ocs_plugin_api::host::codec::types::{Matrix4, Transform, Vector2, Vector3};
use ocs_plugin_api::host::{EntityType, Handle};
use std::f64::consts::{PI, TAU};

/// Ends closer than this meet.
const JOINT: f64 = 1e-6;
/// Ends closer than this are the same point.
const EXACT: f64 = 1e-9;

fn gap(a: Vector2, b: Vector2) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// A clockwise edge keeps its angles negated.
fn turn(counter_clockwise: bool) -> f64 {
    if counter_clockwise {
        1.0
    } else {
        -1.0
    }
}

/// An arc or ellipse may end before it starts; a full one starts where it ends.
fn sweep(start: f64, end: f64) -> f64 {
    let sweep = (end - start).rem_euclid(TAU);
    if sweep < 1e-9 {
        TAU
    } else {
        sweep
    }
}

/// Where an edge starts and ends.
fn ends(edge: &BoundaryEdge) -> Option<(Vector2, Vector2)> {
    match edge {
        BoundaryEdge::Line(l) => Some((l.start, l.end)),
        BoundaryEdge::CircularArc(a) => {
            let at = |stored: f64| {
                let angle = stored * turn(a.counter_clockwise);
                Vector2::new(
                    a.center.x + a.radius * angle.cos(),
                    a.center.y + a.radius * angle.sin(),
                )
            };
            Some((at(a.start_angle), at(a.end_angle)))
        }
        BoundaryEdge::EllipticArc(e) => {
            let (major, ratio) = (e.major_axis_endpoint, e.minor_axis_ratio);
            let at = |stored: f64| {
                let (sin, cos) = (stored * turn(e.counter_clockwise)).sin_cos();
                Vector2::new(
                    e.center.x + major.x * cos - major.y * ratio * sin,
                    e.center.y + major.y * cos + major.x * ratio * sin,
                )
            };
            Some((at(e.start_angle), at(e.end_angle)))
        }
        BoundaryEdge::Spline(s) => {
            let at = |p: &Vector3| Vector2::new(p.x, p.y);
            Some((at(s.control_points.first()?), at(s.control_points.last()?)))
        }
        BoundaryEdge::Polyline(_) => None,
    }
}

fn reversed(edge: BoundaryEdge) -> BoundaryEdge {
    match edge {
        BoundaryEdge::Line(l) => BoundaryEdge::Line(LineEdge {
            start: l.end,
            end: l.start,
        }),
        BoundaryEdge::CircularArc(mut a) => {
            let sweep = a.end_angle - a.start_angle;
            a.start_angle = (-a.end_angle).rem_euclid(TAU);
            a.end_angle = a.start_angle + sweep;
            a.counter_clockwise = !a.counter_clockwise;
            BoundaryEdge::CircularArc(a)
        }
        BoundaryEdge::EllipticArc(mut e) => {
            let sweep = e.end_angle - e.start_angle;
            e.start_angle = (-e.end_angle).rem_euclid(TAU);
            e.end_angle = e.start_angle + sweep;
            e.counter_clockwise = !e.counter_clockwise;
            BoundaryEdge::EllipticArc(e)
        }
        BoundaryEdge::Spline(mut s) => {
            let sum =
                s.knots.first().copied().unwrap_or(0.0) + s.knots.last().copied().unwrap_or(0.0);
            s.knots = s.knots.iter().rev().map(|k| sum - k).collect();
            s.control_points.reverse();
            BoundaryEdge::Spline(s)
        }
        other => other,
    }
}

/// The segments of one object from end to end.
type Chain = Vec<BoundaryEdge>;

fn chain_ends(chain: &Chain) -> Option<(Vector2, Vector2)> {
    Some((ends(chain.first()?)?.0, ends(chain.last()?)?.1))
}

fn is_closed(chain: &Chain) -> bool {
    let only_line = matches!(chain.as_slice(), [BoundaryEdge::Line(_)]);
    !only_line && chain_ends(chain).is_some_and(|(a, b)| gap(a, b) <= JOINT)
}

/// An arc with its stored angles starting in the first turn.
fn arc(
    center: Vector2,
    radius: f64,
    start: f64,
    sweep: f64,
    counter_clockwise: bool,
) -> BoundaryEdge {
    let start_angle = start.rem_euclid(TAU);
    BoundaryEdge::CircularArc(CircularArcEdge {
        center,
        radius,
        start_angle,
        end_angle: start_angle + sweep,
        counter_clockwise,
    })
}

/// An arc drawn counterclockwise in its own plane, which may be seen from below.
fn plane_arc(center: &Vector3, radius: f64, start: f64, sweep: f64, below: bool) -> BoundaryEdge {
    if below {
        arc(
            Vector2::new(-center.x, center.y),
            radius,
            start + PI,
            sweep,
            false,
        )
    } else {
        arc(Vector2::new(center.x, center.y), radius, start, sweep, true)
    }
}

/// The segment of a polyline; `None` when it has no length.
fn segment(start: Vector2, end: Vector2, bulge: f64) -> Option<BoundaryEdge> {
    let chord = gap(start, end);
    if chord <= EXACT {
        return None;
    }
    if bulge.abs() < 1e-12 {
        return Some(BoundaryEdge::Line(LineEdge { start, end }));
    }
    let (dx, dy) = (end.x - start.x, end.y - start.y);
    let off = (1.0 - bulge * bulge) / (4.0 * bulge);
    let center = Vector2::new(
        (start.x + end.x) / 2.0 - dy * off,
        (start.y + end.y) / 2.0 + dx * off,
    );
    let angle = (start.y - center.y).atan2(start.x - center.x);
    let radius = chord * (1.0 + bulge * bulge) / (4.0 * bulge.abs());
    let ccw = bulge > 0.0;
    Some(arc(
        center,
        radius,
        turn(ccw) * angle,
        4.0 * bulge.abs().atan(),
        ccw,
    ))
}

fn polyline(p: &LwPolyline, below: bool) -> Chain {
    let side = if below { -1.0 } else { 1.0 };
    let at = |i: usize| {
        let v = &p.vertices[i % p.vertices.len()].location;
        Vector2::new(v.x * side, v.y)
    };
    let count = if p.is_closed {
        p.vertices.len()
    } else {
        p.vertices.len().saturating_sub(1)
    };
    (0..count)
        .filter_map(|i| segment(at(i), at(i + 1), p.vertices[i].bulge * side))
        .collect()
}

fn spline(s: &Spline) -> Result<(Chain, f64), String> {
    let degree = usize::try_from(s.degree).unwrap_or(0);
    let count = s.control_points.len();
    let clamped = degree > 0
        && count > degree
        && s.knots.len() == count + degree + 1
        && (s.knots[degree] - s.knots[0]).abs() < EXACT
        && (s.knots[count] - s.knots[count + degree]).abs() < EXACT;
    if !clamped {
        return Err(
            "only a spline that ends in its first and last control point can bound a hatch".into(),
        );
    }
    let z = s.control_points[0].z;
    if s.control_points.iter().any(|p| (p.z - z).abs() > JOINT) {
        return Err("the boundary of a hatch must be flat and parallel to the XY plane".into());
    }
    let rational = s.flags.rational && s.weights.len() == count;
    let control_points = s
        .control_points
        .iter()
        .enumerate()
        .map(|(i, p)| Vector3::new(p.x, p.y, if rational { s.weights[i] } else { 1.0 }))
        .collect();
    let edge = SplineEdge {
        degree: s.degree,
        rational,
        periodic: false,
        knots: s.knots.clone(),
        control_points,
        fit_points: Vec::new(),
        start_tangent: Vector2::ZERO,
        end_tangent: Vector2::ZERO,
    };
    Ok((vec![BoundaryEdge::Spline(edge)], z))
}

/// The edges of one object and its height.
fn object_edges(entity: &EntityType) -> Result<(Chain, f64), String> {
    let flat = || "the boundary of a hatch must be flat and parallel to the XY plane".to_string();
    let seen_from_below = |n: &Vector3| {
        if n.x.abs() > 1e-9 || n.y.abs() > 1e-9 || n.z == 0.0 {
            Err(flat())
        } else {
            Ok(n.z < 0.0)
        }
    };
    let height = |z: f64, below: bool| if below { -z } else { z };
    match entity {
        EntityType::Line(l) => {
            if (l.start.z - l.end.z).abs() > JOINT {
                return Err(flat());
            }
            let (start, end) = (Vector2::new(l.start.x, l.start.y), Vector2::new(l.end.x, l.end.y));
            Ok((segment(start, end, 0.0).into_iter().collect(), l.start.z))
        }
        EntityType::Arc(a) => {
            let below = seen_from_below(&a.normal)?;
            let sweep = sweep(a.start_angle, a.end_angle);
            let edge = plane_arc(&a.center, a.radius, a.start_angle, sweep, below);
            Ok((vec![edge], height(a.center.z, below)))
        }
        EntityType::Circle(c) => {
            let below = seen_from_below(&c.normal)?;
            let edge = plane_arc(&c.center, c.radius, 0.0, TAU, below);
            Ok((vec![edge], height(c.center.z, below)))
        }
        EntityType::Ellipse(e) => {
            let below = seen_from_below(&e.normal)?;
            if e.major_axis.z.abs() > JOINT {
                return Err(flat());
            }
            let start_angle = e.start_parameter.rem_euclid(TAU);
            // The axes are in world coordinates: from below only the direction changes.
            let edge = BoundaryEdge::EllipticArc(EllipticArcEdge {
                center: Vector2::new(e.center.x, e.center.y),
                major_axis_endpoint: Vector2::new(e.major_axis.x, e.major_axis.y),
                minor_axis_ratio: e.minor_axis_ratio,
                start_angle,
                end_angle: start_angle + sweep(e.start_parameter, e.end_parameter),
                counter_clockwise: !below,
            });
            Ok((vec![edge], e.center.z))
        }
        EntityType::LwPolyline(p) => {
            let below = seen_from_below(&p.normal)?;
            Ok((polyline(p, below), height(p.elevation, below)))
        }
        EntityType::Spline(s) => spline(s),
        _ => Err("only lines, arcs, circles, ellipses, splines and lightweight polylines can bound a hatch".into()),
    }
}

/// Makes the ends that meet within [`JOINT`] one point: a line moves to its neighbour, between two
/// curves goes a line.
fn close_joints(chain: Chain) -> Chain {
    let count = chain.len();
    let mut out: Chain = Vec::with_capacity(count);
    let starts: Vec<_> = chain.iter().filter_map(|e| ends(e).map(|p| p.0)).collect();
    let mut chain = chain;
    for i in 0..count {
        let next = (i + 1) % count;
        let Some((_, end)) = ends(&chain[i]) else {
            continue;
        };
        let start = starts[next];
        let mut filler = None;
        if gap(start, end) > EXACT {
            if let BoundaryEdge::Line(l) = &mut chain[next] {
                l.start = end;
                if next < i {
                    // The first edge is in `out` already.
                    if let Some(first) = out.first_mut() {
                        *first = chain[next].clone();
                    }
                }
            } else if let BoundaryEdge::Line(l) = &mut chain[i] {
                l.end = start;
            } else {
                filler = Some(BoundaryEdge::Line(LineEdge {
                    start: end,
                    end: start,
                }));
            }
        }
        out.push(chain[i].clone());
        out.extend(filler);
    }
    out
}

/// Joins the objects of one loop: the first keeps its direction, the others follow it in whatever
/// order and direction they fit.
fn closed_loop(objects: &[EntityType]) -> Result<(Vec<BoundaryEdge>, f64), String> {
    let mut height = None;
    let mut rest = Vec::with_capacity(objects.len());
    for object in objects {
        let (chain, z) = object_edges(object)?;
        if (z - *height.get_or_insert(z)).abs() > JOINT {
            return Err("the objects of a hatch boundary are not at the same height".into());
        }
        if !chain.is_empty() {
            rest.push(chain);
        }
    }
    let open = || "the objects do not make a closed hatch boundary".to_string();
    if rest.is_empty() {
        return Err(open());
    }
    let mut chain = rest.remove(0);
    while !rest.is_empty() {
        if is_closed(&chain) {
            return Err("a hatch boundary must be one closed loop".into());
        }
        let (_, end) = chain_ends(&chain).ok_or_else(open)?;
        let meets = |c: &Chain| {
            let (a, b) = chain_ends(c)?;
            if gap(end, a) <= JOINT {
                Some(false)
            } else {
                (gap(end, b) <= JOINT).then_some(true)
            }
        };
        let (i, backwards) = rest
            .iter()
            .enumerate()
            .find_map(|(i, c)| Some((i, meets(c)?)))
            .ok_or_else(open)?;
        let next = rest.remove(i);
        if backwards {
            chain.extend(next.into_iter().rev().map(reversed));
        } else {
            chain.extend(next);
        }
    }
    if !is_closed(&chain) {
        return Err(open());
    }
    Ok((close_joints(chain), height.unwrap_or(0.0)))
}

fn drop_sources(h: &mut Hatch) {
    h.is_associative = false;
    for path in &mut h.paths {
        path.boundary_handles.clear();
    }
}

/// A hatch of its own with the looks of `h`, without its ties to other objects.
pub(super) fn copy(h: &Hatch) -> Hatch {
    let mut made = h.clone();
    made.common.handle = Handle::NULL;
    made.common.owner_handle = Handle::NULL;
    made.common.reactors.clear();
    made.common.xdictionary_handle = None;
    drop_sources(&mut made);
    made
}

pub(super) fn mirror(h: &mut Hatch, p1: [f64; 3], p2: [f64; 3]) {
    let point = |p: [f64; 3]| Vector3::new(p[0], p[1], 0.0);
    h.apply_mirror(&Transform::from_mirror_line(point(p1), point(p2)));
}

/// `objects` are the objects of a [`HatchEdit::Loop`].
pub(super) fn edit(h: &mut Hatch, edit: &HatchEdit, objects: &[EntityType]) -> Result<(), String> {
    match edit {
        HatchEdit::Loop { flags, .. } => {
            if h.normal.x.abs() > 1e-9 || h.normal.y.abs() > 1e-9 || h.normal.z < 0.0 {
                return Err("a boundary can only be added to a hatch that faces up".into());
            }
            let (edges, height) = closed_loop(objects)?;
            if h.paths.is_empty() {
                h.elevation = height;
            } else if (h.elevation - height).abs() > JOINT {
                return Err("the boundary is not at the height of the hatch".into());
            }
            let mut path = BoundaryPath::with_flags(BoundaryPathFlags::from_bits(*flags));
            path.edges = edges;
            if h.is_associative {
                path.boundary_handles = objects.iter().map(|o| o.common().handle).collect();
            }
            h.paths.push(path);
        }
        HatchEdit::Evaluate => {
            if h.paths.is_empty() {
                return Err("the hatch has no boundary".into());
            }
            if h.seed_points.is_empty() {
                h.seed_points.push(Vector2::ZERO);
            }
        }
        HatchEdit::Scale(scale) => h.set_pattern_scale(*scale),
        HatchEdit::Angle(angle) => h.set_pattern_angle(*angle),
        HatchEdit::Pattern { kind, name } => {
            h.pattern_type = hatch::pattern_type(*kind)?;
            if h.pattern_type == HatchPatternType::UserDefined {
                return Err("a user defined pattern is not supported".into());
            }
            hatch::set_pattern(h, name, Vec::new());
        }
        HatchEdit::Associative(false) => drop_sources(h),
        HatchEdit::Associative(true) => {
            if h.paths.iter().any(|path| path.boundary_handles.is_empty()) {
                return Err("the hatch does not know the objects of its boundary".into());
            }
            h.is_associative = true;
        }
        HatchEdit::Style(style) => h.style = hatch::style(*style)?,
        HatchEdit::Transform(m) => {
            h.apply_transform(&Transform::from_matrix(Matrix4 { m: *m }));
            drop_sources(h);
        }
    }
    Ok(())
}
