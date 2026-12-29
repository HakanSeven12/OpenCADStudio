//! A profile swept along a path as the reference modeller's SWEEP places it: moved so its base
//! point stands at the path's start, turned square to the path there (when aligned) and by its
//! rotation, then twisted and scaled along the path. Where the profile goes is decided here;
//! the swept body is Solidcore's: its sweep along a smooth path, its controlled sweep for a
//! twist or a scale along lines and arcs, a loft through placed sections for one along a
//! spline, and a mitre at each corner of a path with corners (each piece swept, cut at the
//! corner's bisecting plane and the pieces united).

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use ocs_geom::geom2d::{Arc, Curve, NurbsCurve};
use ocs_geom::rational::RationalCurve2;
use ocs_geom::space::{NurbsCurve3, Plane, Vec3};
use solidcore_ops::sweep;

use crate::model::{self, BooleanOp, Brep, Error, Placement};

/// A connected path, expressed without projecting three-dimensional curves.
#[derive(Clone, Copy)]
pub enum SweepPath<'a> {
    Planar { plane: Plane, curves: &'a [Curve] },
    Polyline3d { points: &'a [[f64; 3]], closed: bool },
    Nurbs3(&'a NurbsCurve3),
}

/// Placement and deformation of a swept profile. Angles are radians.
#[derive(Clone, Copy, Debug)]
pub struct SweepOptions {
    /// Align the profile normal to the initial path tangent.
    pub align: bool,
    /// World-space point on the profile placed at the path start.
    pub base_point: Option<[f64; 3]>,
    /// Initial rotation about the profile normal.
    pub rotation: f64,
    /// Additional rotation accumulated over the path length.
    pub twist: f64,
    /// Final scale; scale changes linearly from one over the path length.
    pub scale: f64,
    /// Follow the path's curvature frame instead of minimal-twist transport.
    pub bank: bool,
    /// Omit caps, including when the supplied profile is closed.
    pub surface: bool,
    /// Axes of the profile's own plane where it was drawn, when the profile supplied has
    /// already been placed on the path; `None` uses the supplied profile plane.
    pub profile_axes: Option<[[f64; 3]; 2]>,
}

impl Default for SweepOptions {
    fn default() -> Self {
        Self {
            align: true,
            base_point: None,
            rotation: 0.0,
            twist: 0.0,
            scale: 1.0,
            bank: false,
            surface: false,
            profile_axes: None,
        }
    }
}

/// Why a sweep along a path with a corner is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SweepRefusal {
    /// The section would scale across a mitred joint.
    Scale,
    /// The section would twist across a mitred joint.
    Twist,
    /// Banking along a planar path with a corner.
    Bank,
}

const GAUSS: [(f64, f64); 5] = [
    (-0.906_179_845_938_664, 0.236_926_885_056_189),
    (-0.538_469_310_105_683, 0.478_628_670_499_366),
    (0.0, 0.568_888_888_888_889),
    (0.538_469_310_105_683, 0.478_628_670_499_366),
    (0.906_179_845_938_664, 0.236_926_885_056_189),
];

#[derive(Clone)]
enum Piece {
    Line(Vec3, Vec3),
    Planar(Plane, Curve, bool),
    Spline(NurbsCurve3, f64, f64),
}

impl Piece {
    /// The piece moved by `by`; `None` for a spline.
    fn moved(&self, by: Vec3) -> Option<Self> {
        match self {
            Self::Line(a, b) => Some(Self::Line(*a + by, *b + by)),
            Self::Planar(plane, curve, forward) => {
                let mut plane = *plane;
                plane.origin = (Vec3::from(plane.origin) + by).to_array();
                Some(Self::Planar(plane, curve.clone(), *forward))
            }
            Self::Spline(..) => None,
        }
    }

    fn point(&self, t: f64) -> Vec3 {
        Vec3::from(match self {
            Self::Line(a, b) => a.lerp(*b, t).to_array(),
            Self::Planar(plane, curve, forward) => plane.point_at(curve.point_at(if *forward { t } else { 1.0 - t })),
            Self::Spline(curve, a, b) => curve.point_at_knot(a + (b - a) * t),
        })
    }

    fn tangent(&self, t: f64) -> Option<Vec3> {
        let direction = match self {
            Self::Line(a, b) => *b - *a,
            Self::Planar(plane, curve, forward) => {
                Vec3::from(plane.vector_at(curve.tangent_at(if *forward { t } else { 1.0 - t }))) * if *forward { 1.0 } else { -1.0 }
            }
            Self::Spline(..) => self.spline_derivative(t),
        };
        direction.is_finite().then_some(())?;
        if direction.length() > 1e-12 {
            return direction.normalize();
        }
        (self.point((t + 1e-6).min(1.0)) - self.point((t - 1e-6).max(0.0))).normalize()
    }

    fn speed(&self, t: f64) -> f64 {
        match self {
            Self::Line(a, b) => a.distance(*b),
            Self::Planar(plane, curve, forward) => Vec3::from(plane.vector_at(curve.tangent_at(if *forward { t } else { 1.0 - t }))).length(),
            Self::Spline(..) => self.spline_derivative(t).length(),
        }
    }

    fn spline_derivative(&self, t: f64) -> Vec3 {
        let Self::Spline(curve, a, b) = self else { return Vec3::ZERO };
        let inset = (b - a) * 1e-10;
        Vec3::from(curve.derivative_at_knot((a + (b - a) * t).clamp(a + inset, b - inset))) * (b - a)
    }

    fn length_to(&self, end: f64) -> f64 {
        if let Self::Line(a, b) = self {
            return a.distance(*b) * end;
        }
        if let Self::Planar(plane, curve, _) = self {
            if let Curve::Line(line) = curve {
                return Vec3::from(plane.vector_at(line.direction())).length() * end;
            }
            if matches!(curve, Curve::Arc(_)) && plane.is_orthonormal() {
                return curve.length() * end;
            }
        }
        let panels = 16;
        (0..panels)
            .map(|panel| {
                GAUSS
                    .into_iter()
                    .map(|(node, weight)| {
                        let t = end * (panel as f64 + 0.5 + node * 0.5) / panels as f64;
                        self.speed(t) * weight * end / (2 * panels) as f64
                    })
                    .sum::<f64>()
            })
            .sum()
    }

    fn length(&self) -> f64 {
        self.length_to(1.0)
    }
}

fn near2(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= 1e-8 + a.into_iter().chain(b).map(f64::abs).fold(1.0_f64, f64::max) * f64::EPSILON * 64.0
}

/// Polylines into their spans and circles into full arcs, keeping each span's direction.
fn expanded(curves: &[Curve]) -> Option<Vec<Curve>> {
    let mut result = Vec::new();
    for curve in curves {
        match curve {
            Curve::Polyline(polyline) => {
                for (index, segment) in curve.segments().into_iter().enumerate() {
                    if near2(polyline.vertices[index].position, segment.point_at(0.0)) {
                        result.push(segment);
                    } else {
                        // A clockwise bulge is a reversed counter-clockwise arc.
                        let rational = RationalCurve2::from_curve(&segment)?.reversed();
                        result.push(Curve::Nurbs(NurbsCurve::new_strict(rational.degree, rational.points, rational.knots, rational.weights)?));
                    }
                }
            }
            Curve::Circle(circle) => result.push(Curve::Arc(Arc {
                centre: circle.centre,
                radius: circle.radius,
                start_angle: 0.0,
                end_angle: TAU,
            })),
            Curve::Ray(_) | Curve::XLine(_) => return None,
            _ => result.push(curve.clone()),
        }
    }
    (!result.is_empty()).then_some(result)
}

fn chain_senses(pieces: &[Curve]) -> Option<Vec<bool>> {
    [true, false].into_iter().find_map(|first| {
        let mut senses = vec![first];
        let mut point = pieces.first()?.point_at(if first { 1.0 } else { 0.0 });
        for piece in &pieces[1..] {
            let forward = near2(point, piece.point_at(0.0));
            if !forward && !near2(point, piece.point_at(1.0)) {
                return None;
            }
            senses.push(forward);
            point = piece.point_at(if forward { 1.0 } else { 0.0 });
        }
        Some(senses)
    })
}

fn chain_closed(pieces: &[Curve], senses: &[bool]) -> bool {
    let (Some(first), Some(last), Some(&s_first), Some(&s_last)) =
        (pieces.first(), pieces.last(), senses.first(), senses.last())
    else {
        return false;
    };
    near2(
        first.point_at(if s_first { 0.0 } else { 1.0 }),
        last.point_at(if s_last { 1.0 } else { 0.0 }),
    )
}

fn path_pieces(path: SweepPath<'_>) -> Option<Vec<Piece>> {
    let pieces = match path {
        SweepPath::Planar { plane, curves } => {
            plane.normal()?;
            let curves = expanded(curves)?;
            let senses = chain_senses(&curves)?;
            curves
                .into_iter()
                .zip(senses)
                .map(|(curve, forward)| match curve {
                    Curve::Line(line) => Piece::Line(
                        Vec3::from(plane.point_at(if forward { line.start } else { line.end })),
                        Vec3::from(plane.point_at(if forward { line.end } else { line.start })),
                    ),
                    _ => Piece::Planar(plane, curve, forward),
                })
                .collect::<Vec<_>>()
        }
        SweepPath::Polyline3d { points, closed } => {
            if points.len() < 2 || !points.iter().flatten().all(|v| v.is_finite()) {
                return None;
            }
            let mut pieces = points.windows(2).map(|pair| Piece::Line(Vec3::from(pair[0]), Vec3::from(pair[1]))).collect::<Vec<_>>();
            if closed && Vec3::from(points[0]).distance(Vec3::from(*points.last()?)) > 1e-9 {
                pieces.push(Piece::Line(Vec3::from(*points.last()?), Vec3::from(points[0])));
            }
            pieces
        }
        SweepPath::Nurbs3(curve) => {
            let (a, b) = curve.domain();
            let mut knots = curve.knots().iter().copied().filter(|k| *k >= a && *k <= b).collect::<Vec<_>>();
            knots.dedup_by(|a, b| (*a - *b).abs() <= 1e-14);
            knots.windows(2).map(|span| Piece::Spline(curve.clone(), span[0], span[1])).collect()
        }
    };
    if pieces.is_empty() || pieces.iter().any(|piece| !piece.length().is_finite() || piece.length() <= 1e-12) {
        return None;
    }
    Some(pieces)
}

fn rotate(value: Vec3, axis: Vec3, angle: f64) -> Vec3 {
    let (sin, cos) = angle.sin_cos();
    value * cos + axis.cross(value) * sin + axis * axis.dot(value) * (1.0 - cos)
}

/// `value` turned by the rotation that takes the unit `from` to the unit `to`.
fn transport(value: Vec3, from: Vec3, to: Vec3) -> Option<Vec3> {
    let cross = from.cross(to);
    let sin = cross.length();
    let cos = from.dot(to).clamp(-1.0, 1.0);
    if sin <= 1e-12 {
        if cos >= 0.0 {
            return Some(value);
        }
        let axis = if from.x.abs() < 0.8 { from.cross(Vec3::X) } else { from.cross(Vec3::Y) }.normalize()?;
        return Some(rotate(value, axis, PI));
    }
    Some(rotate(value, cross / sin, sin.atan2(cos)))
}

/// Curve-length weighted common anchor for several independent profiles.
pub fn sweep_profile_group_base(profiles: &[(Plane, Vec<Vec<Curve>>)]) -> Option<[f64; 3]> {
    let (first_plane, first_wires) = profiles.first()?;
    let origin = Vec3::from(sweep_profile_base(*first_plane, first_wires)?);
    let mut moment = Vec3::ZERO;
    let mut length = 0.0;
    for (plane, wires) in profiles {
        let base = Vec3::from(sweep_profile_base(*plane, wires)?);
        let mut profile_length = 0.0;
        for wire in wires {
            for curve in expanded(wire)? {
                profile_length += Piece::Planar(*plane, curve, true).length();
            }
        }
        moment = moment + (base - origin) * profile_length;
        length += profile_length;
    }
    if !length.is_finite() || length <= 1e-14 || !moment.is_finite() {
        return None;
    }
    Some((origin + moment / length).to_array())
}

/// Directed first point of a valid bounded path.
pub fn sweep_path_start(path: SweepPath<'_>) -> Option<[f64; 3]> {
    Some(path_pieces(path)?.first()?.point(0.0).to_array())
}

/// Unit tangent where a sweep path starts.
pub fn sweep_path_tangent(path: SweepPath<'_>) -> Option<[f64; 3]> {
    Some(path_pieces(path)?.first()?.tangent(0.0)?.to_array())
}

/// Rigid placement of the original profile onto the first sweep section (no twist, scale one).
pub fn sweep_profile_placement(plane: Plane, wires: &[Vec<Curve>], path: SweepPath<'_>, options: SweepOptions) -> Option<Placement> {
    let pieces = path_pieces(path)?;
    let first = pieces.first()?;
    let base = Vec3::from(options.base_point.or_else(|| sweep_profile_base(plane, wires))?);
    initial_placement(plane, base, first.point(0.0), first.tangent(0.0)?, options)
}

fn initial_placement(plane: Plane, base: Vec3, start: Vec3, tangent: Vec3, options: SweepOptions) -> Option<Placement> {
    if !base.is_finite() || !start.is_finite() || !options.rotation.is_finite() {
        return None;
    }
    let normal = Vec3::from(plane.normal()?);
    let source_x = Vec3::from(plane.x_axis).normalize()?;
    let source_y = normal.cross(source_x).normalize()?;
    let projected_x = source_x - tangent * source_x.dot(tangent);
    let (target_x, target_y, target_normal) = if projected_x.length() > 1e-10 {
        let x = projected_x.normalize()?;
        (x, tangent.cross(x).normalize()?, tangent)
    } else {
        // A path parallel to the profile's first axis keeps the profile's cyclic frame;
        // reversing that path must not turn the selected profile over.
        (source_y, normal, source_x)
    };
    let axis = if options.align { target_normal } else { normal };
    let map = |vector: Vec3| -> Option<Vec3> {
        let aligned = if options.align {
            target_x * vector.dot(source_x) + target_y * vector.dot(source_y) + target_normal * vector.dot(normal)
        } else {
            vector
        };
        Some(rotate(aligned, axis, options.rotation))
    };
    Some(Placement {
        x_axis: map(Vec3::X)?.to_array(),
        y_axis: map(Vec3::Y)?.to_array(),
        z_axis: map(Vec3::Z)?.to_array(),
        origin: (start - map(base)?).to_array(),
    })
}

/// Default source-profile anchor. Closed conics use their centre and open conics their middle
/// point; other open chains use their middle point by length, and other closed chains the mean
/// of twenty equally spaced boundary samples including the directed endpoints. Multiple
/// boundary loops contribute in proportion to their curve lengths.
pub fn sweep_profile_base(plane: Plane, wires: &[Vec<Curve>]) -> Option<[f64; 3]> {
    plane.normal()?;
    let origin = Vec3::from(plane.point_at(wires.first()?.first()?.point_at(0.0)));
    let mut total = 0.0;
    let mut moment = Vec3::ZERO;
    for wire in wires {
        let pieces = expanded(wire)?;
        let senses = chain_senses(&pieces)?;
        let closed = chain_closed(&pieces, &senses);
        let path = pieces.iter().zip(senses).map(|(curve, forward)| Piece::Planar(plane, curve.clone(), forward)).collect::<Vec<_>>();
        let lengths = path.iter().map(Piece::length).collect::<Vec<_>>();
        let length = lengths.iter().sum::<f64>();
        if !length.is_finite() || length <= 1e-14 {
            return None;
        }
        let along = |mut distance: f64| {
            let mut index = 0;
            while index + 1 < path.len() && distance > lengths[index] {
                distance -= lengths[index];
                index += 1;
            }
            let parameter = if matches!(&pieces[index], Curve::Line(_) | Curve::Arc(_)) && plane.is_orthonormal() {
                (distance / lengths[index]).clamp(0.0, 1.0)
            } else {
                let (mut low, mut high) = (0.0, 1.0);
                for _ in 0..40 {
                    let middle = (low + high) * 0.5;
                    if path[index].length_to(middle) < distance {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                (low + high) * 0.5
            };
            path[index].point(parameter)
        };
        let anchor = if let Some(point) = conic_anchor(&pieces) {
            Vec3::from(plane.point_at(point))
        } else if !closed {
            along(length * 0.5)
        } else {
            let mut samples = Vec3::ZERO;
            for sample in 0..20 {
                samples = samples + (along(length * sample as f64 / 19.0) - origin);
            }
            origin + samples / 20.0
        };
        moment = moment + (anchor - origin) * length;
        total += length;
    }
    if !total.is_finite() || total <= 1e-14 || !moment.is_finite() {
        return None;
    }
    Some((origin + moment / total).to_array())
}

/// The base point of one profile swept along a path that starts at `start` with direction
/// `tangent`: a path leaving the profile's plane from inside its region or its boundary sweeps
/// the profile where it stands, so the start is the base; any other start, or a path along
/// the profile's plane, uses the profile's own anchor.
pub fn sweep_profile_base_from(plane: Plane, wires: &[Vec<Curve>], start: [f64; 3], tangent: [f64; 3]) -> Option<[f64; 3]> {
    let anchor = sweep_profile_base(plane, wires)?;
    let normal = Vec3::from(plane.normal()?);
    if Vec3::from(tangent).normalize()?.dot(normal).abs() <= 1e-9 {
        return Some(anchor);
    }
    let uv = plane.project(start)?;
    let size = Vec3::from(anchor).distance(Vec3::from(start)).max(1.0);
    if Vec3::from(plane.point_at(uv)).distance(Vec3::from(start)) > size * 1e-9 {
        return Some(anchor);
    }
    let tolerance = ocs_geom::geom2d::Tolerance::new(size * 1e-9);
    let inside = wires.iter().filter(|wire| ocs_geom::geom2d::containment::contains(wire, uv, tolerance)).count() % 2 == 1;
    let on_boundary = wires.iter().flatten().any(|curve| ocs_geom::geom2d::containment::distance_to(curve, uv) <= tolerance.linear());
    Some(if inside || on_boundary { start } else { anchor })
}

fn conic_anchor(pieces: &[Curve]) -> Option<[f64; 2]> {
    let center = match pieces.first()? {
        Curve::Arc(first)
            if pieces.iter().all(|piece| {
                matches!(piece, Curve::Arc(arc)
                    if near2(first.centre, arc.centre) && (first.radius - arc.radius).abs() <= first.radius.abs().max(1.0) * 1e-10)
            }) =>
        {
            Some(first.centre)
        }
        Curve::Ellipse(first) if pieces.iter().all(|piece| matches!(piece, Curve::Ellipse(arc) if first.ellipse == arc.ellipse)) => {
            Some(first.ellipse.centre)
        }
        _ => None,
    }?;
    let senses = chain_senses(pieces)?;
    if chain_closed(pieces, &senses) {
        return Some(center);
    }
    let spans = pieces
        .iter()
        .map(|piece| match piece {
            Curve::Arc(arc) => arc.sweep(),
            Curve::Ellipse(arc) => arc.sweep(),
            _ => 0.0,
        })
        .collect::<Vec<_>>();
    let mut middle = spans.iter().sum::<f64>() * 0.5;
    let mut index = 0;
    while index + 1 < spans.len() && middle > spans[index] {
        middle -= spans[index];
        index += 1;
    }
    let parameter = if spans.is_empty() || !spans[index].is_finite() || spans[index] <= 0.0 {
        return None;
    } else {
        (middle / spans[index]).clamp(0.0, 1.0)
    };
    Some(pieces[index].point_at(if senses[index] { parameter } else { 1.0 - parameter }))
}

fn is_corner(before: Vec3, after: Vec3) -> bool {
    before.dot(after) < 1.0 - 1e-9
}

/// The corners of a path's joints: at each, the index of the piece after it.
fn corners(pieces: &[Piece], closed: bool) -> Option<Vec<usize>> {
    let mut out = Vec::new();
    for (index, pair) in pieces.windows(2).enumerate() {
        if is_corner(pair[0].tangent(1.0)?, pair[1].tangent(0.0)?) {
            out.push(index + 1);
        }
    }
    if closed && is_corner(pieces.last()?.tangent(1.0)?, pieces[0].tangent(0.0)?) {
        out.push(0);
    }
    Some(out)
}

fn path_closed(pieces: &[Piece]) -> bool {
    let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else {
        return false;
    };
    let start = first.point(0.0);
    let end = last.point(1.0);
    let extent = pieces.iter().map(Piece::length).sum::<f64>();
    start.distance(end) <= extent.max(1.0) * 1e-9
}

/// Recorded sweeps refuse to twist or scale along a path with a corner (a mitred joint cannot
/// change the section on both sides), and to bank along a planar path with a corner, as the
/// reference modeler does.
pub fn sweep_corner_refusal(path: SweepPath<'_>, options: SweepOptions) -> Option<SweepRefusal> {
    let planar = matches!(path, SweepPath::Planar { .. });
    let pieces = path_pieces(path)?;
    let cornered = !corners(&pieces, path_closed(&pieces))?.is_empty();
    if !cornered {
        None
    } else if (options.scale - 1.0).abs() > 1e-12 {
        Some(SweepRefusal::Scale)
    } else if options.twist.abs() > 1e-12 {
        Some(SweepRefusal::Twist)
    } else if options.bank && planar {
        Some(SweepRefusal::Bank)
    } else {
        None
    }
}

/// Whether a sweep path has a corner (including a closed path's closing corner).
pub fn sweep_path_has_corner(path: SweepPath<'_>) -> Option<bool> {
    let pieces = path_pieces(path)?;
    Some(!corners(&pieces, path_closed(&pieces))?.is_empty())
}

/// The anchor of a spatial polyline profile, by 3D length: an open one's middle point, a closed
/// one's mean of twenty equally spaced samples along it (both ends included).
pub fn sweep_polyline_base(points: &[[f64; 3]], closed: bool) -> Option<[f64; 3]> {
    let mut chain = points.iter().map(|p| Vec3::from(*p)).collect::<Vec<_>>();
    if closed {
        chain.push(*chain.first()?);
    }
    let lengths = chain.windows(2).map(|pair| pair[0].distance(pair[1])).collect::<Vec<_>>();
    let total = lengths.iter().sum::<f64>();
    if chain.len() < 2 || lengths.is_empty() || !total.is_finite() || total <= 1e-14 {
        return None;
    }
    let along = |mut distance: f64| {
        let mut index = 0;
        while index + 1 < lengths.len() && distance > lengths[index] {
            distance -= lengths[index];
            index += 1;
        }
        let t = if lengths[index] > 0.0 { (distance / lengths[index]).clamp(0.0, 1.0) } else { 0.0 };
        chain[index] + (chain[index + 1] - chain[index]) * t
    };
    if !closed {
        return Some(along(total * 0.5).to_array());
    }
    let mut sum = Vec3::ZERO;
    for sample in 0..20 {
        sum = sum + along(total * sample as f64 / 19.0);
    }
    Some((sum * (1.0 / 20.0)).to_array())
}

/// A path's curves the other way round, each a NURBS over [0, 1].
pub fn reversed_path_curves(curves: &[Curve]) -> Option<Vec<Curve>> {
    let curves = expanded(curves)?;
    let senses = chain_senses(&curves)?;
    curves
        .iter()
        .zip(senses)
        .rev()
        .map(|(curve, forward)| {
            let mut rational = RationalCurve2::from_curve(curve)?;
            let (&low, &high) = (rational.knots.first()?, rational.knots.last()?);
            if !low.is_finite() || !high.is_finite() || !(high > low) {
                return None;
            }
            rational.knots = rational.knots.iter().map(|k| (k - low) / (high - low)).collect();
            let rational = if forward { rational.reversed() } else { rational };
            Some(Curve::Nurbs(NurbsCurve::new_strict(rational.degree, rational.points, rational.knots, rational.weights)?))
        })
        .collect()
}

// ── Curves for Solidcore ──────────────────────────────────────────────────────

/// A plane's axes when they are square and of one length: its unit x, unit normal and scale.
fn uniform(plane: &Plane) -> Option<(Vec3, Vec3, f64)> {
    let (x, y) = (Vec3::from(plane.x_axis), Vec3::from(plane.y_axis));
    let s = x.length();
    ((y.length() - s).abs() <= 1e-9 * s.max(1.0) && x.dot(y).abs() <= 1e-9 * s * s && s > 0.0)
        .then(|| Some((x.normalize()?, x.cross(y).normalize()?, s)))
        .flatten()
}

fn nurbs(degree: usize, points: &[[f64; 3]], weights: &[f64], knots: &[f64]) -> sweep::Curve {
    // The modeler refuses knots that run on past the curve's ends, as a periodic spline's do.
    if knots.first() < knots.get(degree) || knots.last() > knots.get(points.len()) {
        let curve = NurbsCurve3::new_strict(degree, points.to_vec(), knots.to_vec(), weights.to_vec());
        if let Some(curve) = curve.and_then(|curve| curve.clamped()) {
            return nurbs(degree, curve.control_points(), curve.weights(), curve.knots());
        }
    }
    sweep::Curve::Nurbs {
        degree,
        points: points.iter().zip(weights).map(|(p, w)| [p[0], p[1], p[2], *w]).collect(),
        knots: knots.to_vec(),
    }
}

/// A sweep curve run the other way.
pub fn reversed(curve: &sweep::Curve) -> sweep::Curve {
    match curve {
        sweep::Curve::Line { start, end } => sweep::Curve::Line { start: *end, end: *start },
        sweep::Curve::Arc { center, axis, reference, radius, start, end } => sweep::Curve::Arc {
            center: *center,
            axis: axis.map(|a| -a),
            reference: *reference,
            radius: *radius,
            start: -end,
            end: -start,
        },
        sweep::Curve::Nurbs { degree, points, knots } => {
            let Some((&low, &high)) = knots.first().zip(knots.last()) else {
                return sweep::Curve::Nurbs {
                    degree: *degree,
                    points: points.iter().rev().copied().collect(),
                    knots: Vec::new(),
                };
            };
            sweep::Curve::Nurbs {
                degree: *degree,
                points: points.iter().rev().copied().collect(),
                knots: knots.iter().rev().map(|k| low + high - k).collect(),
            }
        }
    }
}

/// A 2D curve on `plane` as sweep curves, run forward or backward.
pub fn plane_curves(plane: &Plane, curve: &Curve, forward: bool) -> Option<Vec<sweep::Curve>> {
    let analytic = match (curve, uniform(plane)) {
        (Curve::Line(line), _) => Some(sweep::Curve::Line {
            start: plane.point_at(line.start),
            end: plane.point_at(line.end),
        }),
        (Curve::Arc(arc), Some((x, normal, s))) => Some(sweep::Curve::Arc {
            center: plane.point_at(arc.centre),
            axis: normal.to_array(),
            reference: x.to_array(),
            radius: arc.radius * s,
            start: arc.start_angle,
            end: arc.start_angle + arc.sweep(),
        }),
        (Curve::Circle(circle), Some((x, normal, s))) => Some(sweep::Curve::Arc {
            center: plane.point_at(circle.centre),
            axis: normal.to_array(),
            reference: x.to_array(),
            radius: circle.radius * s,
            start: 0.0,
            end: TAU,
        }),
        _ => None,
    };
    let curves = match analytic {
        Some(curve) => vec![curve],
        None => match curve {
            Curve::Polyline(_) => {
                let pieces = expanded(std::slice::from_ref(curve))?;
                let mut out = Vec::new();
                for piece in &pieces {
                    out.extend(plane_curves(plane, piece, true)?);
                }
                out
            }
            _ => {
                let lifted = RationalCurve2::from_curve(curve)?.lifted(plane);
                vec![nurbs(lifted.degree, &lifted.points, &lifted.weights, &lifted.knots)]
            }
        },
    };
    Some(if forward { curves } else { curves.iter().rev().map(reversed).collect() })
}

/// A 3D NURBS as a sweep curve.
pub fn nurbs3(curve: &NurbsCurve3) -> sweep::Curve {
    nurbs(curve.degree(), curve.control_points(), curve.weights(), curve.knots())
}

/// The wires of a profile on `plane`, each a chain of sweep curves run end to end, and whether
/// each is closed.
pub fn profile_loops(plane: &Plane, wires: &[Vec<Curve>]) -> Option<Vec<(Vec<sweep::Curve>, bool)>> {
    if wires.is_empty() {
        return None;
    }
    wires
        .iter()
        .map(|wire| {
            let pieces = expanded(wire)?;
            let senses = chain_senses(&pieces)?;
            let closed = chain_closed(&pieces, &senses);
            let mut out = Vec::new();
            for (piece, forward) in pieces.iter().zip(senses) {
                out.extend(plane_curves(plane, piece, forward)?);
            }
            if out.is_empty() {
                return None;
            }
            Some((out, closed))
        })
        .collect()
}

/// A point and a direction moved by `map` (a frame change with a scale).
struct Map {
    from: [Vec3; 4],
    to: [Vec3; 4],
    scale: f64,
}

impl Map {
    fn vector(&self, v: Vec3) -> Vec3 {
        let [_, x, y, z] = self.from;
        let [_, tx, ty, tz] = self.to;
        tx * v.dot(x) + ty * v.dot(y) + tz * v.dot(z)
    }

    fn point(&self, p: [f64; 3]) -> [f64; 3] {
        (self.to[0] + self.vector(Vec3::from(p) - self.from[0]) * self.scale).to_array()
    }

    fn curve(&self, curve: &sweep::Curve) -> sweep::Curve {
        match curve {
            sweep::Curve::Line { start, end } => sweep::Curve::Line { start: self.point(*start), end: self.point(*end) },
            sweep::Curve::Arc { center, axis, reference, radius, start, end } => sweep::Curve::Arc {
                center: self.point(*center),
                axis: self.vector(Vec3::from(*axis)).to_array(),
                reference: self.vector(Vec3::from(*reference)).to_array(),
                radius: radius * self.scale,
                start: *start,
                end: *end,
            },
            sweep::Curve::Nurbs { degree, points, knots } => sweep::Curve::Nurbs {
                degree: *degree,
                points: points
                    .iter()
                    .map(|p| {
                        let q = self.point([p[0], p[1], p[2]]);
                        [q[0], q[1], q[2], p[3]]
                    })
                    .collect(),
                knots: knots.clone(),
            },
        }
    }
}

/// Every point a curve's definition names, to bound how far it reaches.
fn reach_points(curve: &sweep::Curve) -> Vec<Vec3> {
    match curve {
        sweep::Curve::Line { start, end } => vec![Vec3::from(*start), Vec3::from(*end)],
        sweep::Curve::Arc { center, radius, .. } => {
            let c = Vec3::from(*center);
            vec![c + Vec3::X * *radius, c - Vec3::X * *radius, c + Vec3::Y * *radius, c - Vec3::Y * *radius, c + Vec3::Z * *radius, c - Vec3::Z * *radius]
        }
        sweep::Curve::Nurbs { points, .. } => points.iter().map(|p| Vec3::new(p[0], p[1], p[2])).collect(),
    }
}

// ── Swept bodies ──────────────────────────────────────────────────────────────

/// An outer profile and its holes swept along a connected path. A single open wire gives a
/// sheet even when `surface` is false.
pub fn sweep_path(profile_plane: Plane, wires: &[Vec<Curve>], path: SweepPath<'_>, options: SweepOptions) -> Result<Brep, Error> {
    let pieces = path_pieces(path).ok_or(Error::Argument)?;
    let placement = sweep_profile_placement(profile_plane, wires, path, options).ok_or(Error::Argument)?;
    let placed_plane = Plane::from_axes(
        placement.point(profile_plane.origin),
        placement.vector(profile_plane.x_axis),
        placement.vector(profile_plane.y_axis),
    );
    let loops = profile_loops(&placed_plane, wires).ok_or(Error::Argument)?;
    let cap = !options.surface && loops.iter().all(|(_, closed)| *closed);
    let first_piece = pieces.first().ok_or(Error::Argument)?;
    let start = first_piece.point(0.0);
    let tangent = first_piece.tangent(0.0).ok_or(Error::Argument)?;
    let normal = Vec3::from(placed_plane.normal().ok_or(Error::Argument)?);
    let x = Vec3::from(placed_plane.x_axis).normalize().ok_or(Error::Argument)?;
    let frame = [start, x, normal.cross(x), normal];
    // Made about the world's origin and moved to where the path lies: at survey coordinates
    // the sweep of a thin section is slow, or comes back as no solid.
    let Some(near) = pieces.iter().map(|piece| piece.moved(-start)).collect::<Option<Vec<Piece>>>() else {
        return swept_loops(&loops, &pieces, frame, tangent, options, cap);
    };
    let local = [Vec3::ZERO, frame[1], frame[2], frame[3]];
    let loops: Vec<(Vec<sweep::Curve>, bool)> =
        loops.iter().map(|(curves, closed)| (curves.iter().map(|c| translated(c, -start)).collect(), *closed)).collect();
    let body = swept_loops(&loops, &near, local, tangent, options, cap)?;
    model::transform(&body, &model::affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], start.to_array()))
}

/// An outer loop swept, less its holes.
fn swept_loops(
    loops: &[(Vec<sweep::Curve>, bool)],
    pieces: &[Piece],
    frame: [Vec3; 4],
    tangent: Vec3,
    options: SweepOptions,
    cap: bool,
) -> Result<Brep, Error> {
    let Some((first, rest)) = loops.split_first() else {
        return Err(Error::Argument);
    };
    let mut body = swept(&first.0, pieces, frame, tangent, options, cap)?;
    for (hole, _) in rest {
        let cut = swept(hole, pieces, frame, tangent, options, cap)?;
        body = if cap {
            model::boolean(&body, &cut, BooleanOp::Subtract)?.ok_or(Error::Empty)?
        } else {
            body
        };
    }
    Ok(body)
}

/// One loop swept: its sections start in `frame` (the path's start, the profile's axes and its
/// normal) at the path's first tangent.
fn swept(profile: &[sweep::Curve], pieces: &[Piece], frame: [Vec3; 4], tangent: Vec3, options: SweepOptions, cap: bool) -> Result<Brep, Error> {
    let closed = path_closed(pieces);
    let cornered = !corners(pieces, closed).ok_or(Error::Argument)?.is_empty();
    let deformed = options.twist.abs() > 1e-12 || (options.scale - 1.0).abs() > 1e-12;
    if deformed {
        if let Some(controlled) = controlled_pieces(pieces).filter(|_| !cornered && !closed) {
            let laws = sweep::controlled::ControlledSweep {
                twist: options.twist,
                end_scale: options.scale,
                ..Default::default()
            };
            let (body, _) = sweep::controlled::sweep_controlled(profile, frame[3].to_array(), &controlled, &laws)?;
            return model::record(&body);
        }
        return stations(profile, pieces, frame, tangent, options, cap);
    }
    if cornered {
        return mitred(profile, pieces, frame, closed, cap);
    }
    let path = path_curves(pieces);
    let (body, _, _) = sweep::sweep_placed(profile, &path, sweep::SweepFrame::Follow, cap)?;
    model::record(&body)
}

/// A path as sweep curves.
fn path_curves(pieces: &[Piece]) -> Vec<sweep::Curve> {
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Line(a, b) => out.push(sweep::Curve::Line { start: a.to_array(), end: b.to_array() }),
            Piece::Planar(plane, curve, forward) => out.extend(plane_curves(plane, curve, *forward).unwrap_or_default()),
            // A spline's knot spans are one curve: its first span stands for
            // it. Each span holds its own copy of the curve, so telling them
            // apart by address put the whole curve in once per span (#5116).
            Piece::Spline(curve, from, _) => {
                if *from <= curve.domain().0 {
                    out.push(nurbs3(curve));
                }
            }
        }
    }
    out
}

/// A path of lines and circular arcs as the pieces a centerline loft follows; `None` for a
/// spline path.
pub fn centerline_pieces(path: SweepPath<'_>) -> Option<Vec<sweep::controlled::Piece>> {
    controlled_pieces(&path_pieces(path)?)
}

/// A path of lines and circular arcs as the controlled sweep's pieces.
fn controlled_pieces(pieces: &[Piece]) -> Option<Vec<sweep::controlled::Piece>> {
    pieces
        .iter()
        .map(|piece| match piece {
            Piece::Line(a, b) => Some(sweep::controlled::Piece::Line { a: a.to_array(), b: b.to_array() }),
            Piece::Planar(plane, Curve::Arc(arc), forward) => {
                let (_, normal, _) = uniform(plane)?;
                let axis = if *forward { normal } else { -normal };
                Some(sweep::controlled::Piece::Arc {
                    centre: plane.point_at(arc.centre),
                    axis: axis.to_array(),
                    start: piece.point(0.0).to_array(),
                    angle: arc.sweep(),
                })
            }
            _ => None,
        })
        .collect()
}

/// A twisted or scaled sweep along a path the controlled sweep does not take (a spline): the
/// profile placed at stations along the path, each turned by the path's rotation-minimising
/// frame, twisted and scaled by how far along it is, and lofted through.
fn stations(profile: &[sweep::Curve], pieces: &[Piece], frame: [Vec3; 4], tangent: Vec3, options: SweepOptions, cap: bool) -> Result<Brep, Error> {
    if pieces.is_empty() {
        return Err(Error::Argument);
    }
    let lengths: Vec<f64> = pieces.iter().map(Piece::length).collect();
    let total: f64 = lengths.iter().sum();
    if !total.is_finite() || total <= 1e-14 {
        return Err(Error::Argument);
    }
    const STATIONS: usize = 48;
    let at = |distance: f64| -> (Vec3, Vec3) {
        let mut d = distance;
        let mut index = 0;
        while index + 1 < pieces.len() && d > lengths[index] {
            d -= lengths[index];
            index += 1;
        }
        let t = if lengths[index] > 0.0 {
            (d / lengths[index]).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (pieces[index].point(t), pieces[index].tangent(t).unwrap_or(tangent))
    };
    let [origin, x0, y0, _] = frame;
    let mut sections = Vec::with_capacity(STATIONS + 1);
    let (mut x, mut y, mut previous) = (x0, y0, tangent);
    for i in 0..=STATIONS {
        let s = i as f64 / STATIONS as f64;
        let (point, t) = at(total * s);
        x = transport(x, previous, t).ok_or(Error::Argument)?;
        y = transport(y, previous, t).ok_or(Error::Argument)?;
        previous = t;
        let turn = options.twist * s;
        let map = Map {
            from: [origin, x0, y0, tangent],
            to: [point, rotate(x, t, turn), rotate(y, t, turn), t],
            scale: 1.0 + (options.scale - 1.0) * s,
        };
        sections.push(profile.iter().map(|c| map.curve(c)).collect::<Vec<_>>());
    }
    model::loft(&sections, 3, cap)
}

/// A sweep along a path with corners, mitred: each piece swept on its own from the section
/// transported to its start (lengthened past each corner by a straight run), cut by the plane
/// bisecting each corner, and the pieces united.
fn mitred(profile: &[sweep::Curve], pieces: &[Piece], frame: [Vec3; 4], closed: bool, cap: bool) -> Result<Brep, Error> {
    if !closed && pieces.iter().all(|piece| matches!(piece, Piece::Line(..))) {
        return mitred_lines(profile, pieces, frame[3], cap);
    }
    if pieces.iter().any(|piece| matches!(piece, Piece::Spline(..))) {
        let (body, _, _) = sweep::sweep_placed(profile, &path_curves(pieces), sweep::SweepFrame::Follow, cap)?;
        return model::record(&body);
    }
    let [origin, x0, y0, n0] = frame;
    let reach = profile
        .iter()
        .flat_map(reach_points)
        .map(|p| p.distance(origin))
        .fold(0.0, f64::max)
        .max(1e-6);
    let count = pieces.len();
    let corner_after = |i: usize| -> Option<(Vec3, Vec3)> {
        let next = if i + 1 < count { Some(i + 1) } else if closed { Some(0) } else { None }?;
        let (before, after) = (pieces[i].tangent(1.0)?, pieces[next].tangent(0.0)?);
        is_corner(before, after).then(|| (pieces[i].point(1.0), (before + after).normalize().unwrap_or(before)))
    };
    let corner_before = |i: usize| -> Option<(Vec3, Vec3)> {
        let previous = if i > 0 { i - 1 } else if closed { count - 1 } else { return None };
        corner_after(previous)
    };
    let mut result: Option<Brep> = None;
    let (mut x, mut y, mut n) = (x0, y0, n0);
    let mut tangent = pieces.first().ok_or(Error::Argument)?.tangent(0.0).ok_or(Error::Argument)?;
    for (i, piece) in pieces.iter().enumerate() {
        let start_tangent = piece.tangent(0.0).ok_or(Error::Argument)?;
        // The section turned onto this piece across the corner before it.
        x = transport(x, tangent, start_tangent).ok_or(Error::Argument)?;
        y = transport(y, tangent, start_tangent).ok_or(Error::Argument)?;
        n = transport(n, tangent, start_tangent).ok_or(Error::Argument)?;
        let start = piece.point(0.0);
        let end_tangent = piece.tangent(1.0).ok_or(Error::Argument)?;
        let end = piece.point(1.0);
        // Lengthened past each corner far enough that the bisecting cut runs through the
        // section whole.
        let lead = |corner: Option<(Vec3, Vec3)>, along: Vec3| -> f64 {
            match corner {
                Some((_, bisector)) => {
                    let cos = bisector.dot(along).abs().max(0.05);
                    reach * (1.0 / cos + 1.0)
                }
                None => 0.0,
            }
        };
        let (before, after) = (corner_before(i), corner_after(i));
        let ahead = lead(before, start_tangent);
        let behind = lead(after, end_tangent);
        let mut path = Vec::new();
        let first = start - start_tangent * ahead;
        if ahead > 0.0 {
            path.push(sweep::Curve::Line { start: first.to_array(), end: start.to_array() });
        }
        path.extend(path_curves(std::slice::from_ref(piece)));
        if behind > 0.0 {
            path.push(sweep::Curve::Line { start: end.to_array(), end: (end + end_tangent * behind).to_array() });
        }
        let map = Map {
            from: [origin, x0, y0, n0],
            to: [first, x, y, n],
            scale: 1.0,
        };
        let section: Vec<sweep::Curve> = profile.iter().map(|c| map.curve(c)).collect();
        let (body, _, _) = sweep::sweep_placed(&section, &path, sweep::SweepFrame::Follow, cap)?;
        let mut body = model::record(&body)?;
        let extent = (piece.length() + ahead + behind + reach) * 4.0;
        // Keep what lies past the corner before (in front of its bisector) and short of the
        // corner after (behind it).
        if let Some((point, bisector)) = before {
            if let Some((_, front)) = model::split_by_plane(&body, point.to_array(), bisector.to_array(), extent)? {
                body = front;
            }
        }
        if let Some((point, bisector)) = after {
            if let Some((back, _)) = model::split_by_plane(&body, point.to_array(), bisector.to_array(), extent)? {
                body = back;
            }
        }
        result = Some(match result {
            None => body,
            Some(so_far) => model::boolean(&so_far, &body, BooleanOp::Union)?.ok_or(Error::Empty)?,
        });
        // The section carried along this piece to its end.
        x = transport(x, start_tangent, end_tangent).ok_or(Error::Argument)?;
        y = transport(y, start_tangent, end_tangent).ok_or(Error::Argument)?;
        n = transport(n, start_tangent, end_tangent).ok_or(Error::Argument)?;
        tangent = end_tangent;
    }
    result.ok_or(Error::Empty)
}

/// A sweep along an open path of lines with corners: along each line the section runs as a
/// prism, and two prisms meet in the plane bisecting their corner, where both cut the same
/// section (a prism is its own mirror image across a plane square to it, and the turn between
/// the lines is that mirror followed by the mirror across the bisector). So the sections are
/// the start section carried along each line onto the next bisector, and onto the plane square
/// to the transported section normal at the end; the solid is the ruled skin through them.
/// Exact, and with no boolean between pieces that share a face.
fn mitred_lines(profile: &[sweep::Curve], pieces: &[Piece], normal: Vec3, cap: bool) -> Result<Brep, Error> {
    let lines: Vec<(Vec3, Vec3)> = pieces
        .iter()
        .map(|piece| match piece {
            Piece::Line(a, b) => Some((*a, *b)),
            _ => None,
        })
        .collect::<Option<_>>()
        .ok_or(Error::Argument)?;
    let directions: Vec<Vec3> = lines.iter().map(|(a, b)| (*b - *a).normalize()).collect::<Option<_>>().ok_or(Error::Argument)?;
    // An arc projected obliquely is an ellipse: carry every curve as a (rational) spline.
    let mut section: Vec<sweep::Curve> = profile.iter().map(as_spline).collect::<Option<_>>().ok_or(Error::Argument)?;
    let mut sections = vec![section.clone()];
    let mut n = normal;
    for k in 0..lines.len() {
        let d = directions[k];
        let (point, plane_normal) = match directions.get(k + 1) {
            Some(next) => {
                n = transport(n, d, *next).ok_or(Error::Argument)?;
                (lines[k].1, (d + *next).normalize().ok_or(Error::Argument)?)
            }
            None => (lines[k].1, n),
        };
        section = section.iter().map(|c| project_along(c, d, point, plane_normal)).collect::<Option<_>>().ok_or(Error::Argument)?;
        sections.push(section.clone());
    }
    // Skinned about the path's start and moved back: far from the origin (a national grid)
    // the kernel's tolerances on the absolute coordinates make the skin crawl.
    let shift = lines.first().ok_or(Error::Argument)?.0;
    let local: Vec<Vec<sweep::Curve>> = sections.iter().map(|s| s.iter().map(|c| translated(c, -shift)).collect()).collect();
    let body = sweep::loft(&local, 1, cap)?;
    body.transform(&model::affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], shift.to_array()))?;
    model::record(&body)
}

/// `curve` moved by `by`.
fn translated(curve: &sweep::Curve, by: Vec3) -> sweep::Curve {
    let at = |p: [f64; 3]| (Vec3::from(p) + by).to_array();
    match curve {
        sweep::Curve::Line { start, end } => sweep::Curve::Line { start: at(*start), end: at(*end) },
        sweep::Curve::Arc { center, axis, reference, radius, start, end } => {
            sweep::Curve::Arc { center: at(*center), axis: *axis, reference: *reference, radius: *radius, start: *start, end: *end }
        }
        sweep::Curve::Nurbs { degree, points, knots } => sweep::Curve::Nurbs {
            degree: *degree,
            points: points
                .iter()
                .map(|p| {
                    let q = at([p[0], p[1], p[2]]);
                    [q[0], q[1], q[2], p[3]]
                })
                .collect(),
            knots: knots.clone(),
        },
    }
}

/// A sweep curve as a clamped (rational) spline: an arc as quadratic spans of at most 90°.
fn as_spline(curve: &sweep::Curve) -> Option<sweep::Curve> {
    match curve {
        sweep::Curve::Arc { center, axis, reference, radius, start, end } => {
            let (c, u) = (Vec3::from(*center), Vec3::from(*reference).normalize()?);
            let v = Vec3::from(*axis).normalize()?.cross(u);
            let sweep_angle = end - start;
            (sweep_angle > 0.0 && sweep_angle <= TAU + 1e-12).then_some(())?;
            let spans = (sweep_angle / FRAC_PI_2).ceil().max(1.0) as usize;
            let step = sweep_angle / spans as f64;
            let at = |angle: f64, scale: f64| c + (u * angle.cos() + v * angle.sin()) * (radius * scale);
            let mut points = vec![at(*start, 1.0).to_array()];
            let mut weights = vec![1.0];
            let mut knots = vec![0.0; 3];
            for i in 0..spans {
                let a0 = start + step * i as f64;
                points.push(at(a0 + step * 0.5, 1.0 / (step * 0.5).cos()).to_array());
                weights.push((step * 0.5).cos());
                points.push(at(a0 + step, 1.0).to_array());
                weights.push(1.0);
                let k = (i + 1) as f64 / spans as f64;
                knots.extend(if i + 1 == spans { vec![1.0; 3] } else { vec![k; 2] });
            }
            Some(nurbs(2, &points, &weights, &knots))
        }
        other => Some(other.clone()),
    }
}

/// `curve` carried along `direction` onto the plane through `point` square to `normal`.
fn project_along(curve: &sweep::Curve, direction: Vec3, point: Vec3, normal: Vec3) -> Option<sweep::Curve> {
    let along = direction.dot(normal);
    (along.abs() > 1e-12).then_some(())?;
    let map = |p: [f64; 3]| -> [f64; 3] {
        let p = Vec3::from(p);
        (p + direction * ((point - p).dot(normal) / along)).to_array()
    };
    Some(match curve {
        sweep::Curve::Line { start, end } => sweep::Curve::Line { start: map(*start), end: map(*end) },
        sweep::Curve::Nurbs { degree, points, knots } => sweep::Curve::Nurbs {
            degree: *degree,
            points: points
                .iter()
                .map(|p| {
                    let q = map([p[0], p[1], p[2]]);
                    [q[0], q[1], q[2], p[3]]
                })
                .collect(),
            knots: knots.clone(),
        },
        sweep::Curve::Arc { .. } => return None,
    })
}

/// A profile that does not lie in one plane.
#[derive(Debug, Clone)]
pub enum SpatialProfile {
    Polyline { points: Vec<[f64; 3]>, closed: bool },
    Spline(NurbsCurve3),
}

impl SpatialProfile {
    /// The profile as a polyline, a spline by points close along it, and whether it is closed
    /// (the first point is not repeated then).
    pub fn outline(&self) -> (Vec<[f64; 3]>, bool) {
        match self {
            Self::Polyline { points, closed } => (points.clone(), *closed),
            Self::Spline(curve) => {
                let closed = curve.is_closed();
                let count = (curve.control_points().len() * 16).clamp(64, 512);
                let last = if closed { count - 1 } else { count };
                ((0..=last).map(|i| curve.point_at(i as f64 / count as f64)).collect(), closed)
            }
        }
    }

    fn curves(&self) -> Option<Vec<sweep::Curve>> {
        match self {
            Self::Polyline { points, closed } => {
                let mut corners = points.clone();
                if *closed {
                    corners.push(*corners.first()?);
                }
                Some(
                    corners
                        .windows(2)
                        .filter(|pair| Vec3::from(pair[0]).distance(Vec3::from(pair[1])) > 1e-12)
                        .map(|pair| sweep::Curve::Line { start: pair[0], end: pair[1] })
                        .collect(),
                )
            }
            Self::Spline(curve) if curve.is_closed() => Some(quarters(curve)?.iter().map(nurbs3).collect()),
            Self::Spline(curve) => Some(vec![nurbs3(curve)]),
        }
    }
}

/// A closed curve in four pieces that run on from each other: the modeler takes no loop of one
/// edge that starts where it ends.
pub fn quarters(curve: &NurbsCurve3) -> Option<Vec<NurbsCurve3>> {
    let (from, to) = curve.domain();
    let at = |part: f64| from + (to - from) * part;
    let (left, right) = curve.clamped()?.split_at(at(0.5))?;
    let ((a, b), (c, d)) = (left.split_at(at(0.25))?, right.split_at(at(0.75))?);
    Some(vec![a, b, c, d])
}

/// A profile that does not lie in one plane swept along a path, a sheet: placed as a planar
/// profile is, at its anchor.
pub fn sweep_spatial(profile: &SpatialProfile, path: SweepPath<'_>, options: SweepOptions) -> Result<Brep, Error> {
    let pieces = path_pieces(path).ok_or(Error::Argument)?;
    let base = options.base_point.or_else(|| {
        let (points, closed) = profile.outline();
        sweep_polyline_base(&points, closed)
    });
    let base = Vec3::from(base.ok_or(Error::Argument)?);
    let start = pieces[0].point(0.0);
    let tangent = pieces[0].tangent(0.0).ok_or(Error::Argument)?;
    // The profile's plan, the world's XY through its anchor.
    let plan = Plane::from_axes(base.to_array(), [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    let placement = initial_placement(plan, base, start, tangent, options).ok_or(Error::Argument)?;
    let map = Map {
        from: [base, Vec3::X, Vec3::Y, Vec3::Z],
        to: [
            Vec3::from(placement.point(base.to_array())),
            Vec3::from(placement.vector([1.0, 0.0, 0.0])),
            Vec3::from(placement.vector([0.0, 1.0, 0.0])),
            Vec3::from(placement.vector([0.0, 0.0, 1.0])),
        ],
        scale: 1.0,
    };
    let curves: Vec<sweep::Curve> = profile.curves().ok_or(Error::Argument)?.iter().map(|curve| map.curve(curve)).collect();
    let normal = map.to[3].normalize().ok_or(Error::Argument)?;
    let x = map.to[1].normalize().ok_or(Error::Argument)?;
    swept(&curves, &pieces, [start, x, normal.cross(x), normal], tangent, options, false)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn circle(radius: f64) -> Vec<Vec<Curve>> {
        vec![vec![Curve::Circle(ocs_geom::geom2d::Circle { centre: [0.0, 0.0], radius })]]
    }

    #[test]
    fn a_circle_swept_round_a_corner_is_mitred() {
        let plane = Plane::from_axes([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let points = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [10.0, 0.0, 10.0]];
        let body = sweep_path(plane, &circle(1.0), SweepPath::Polyline3d { points: &points, closed: false }, SweepOptions::default()).unwrap();
        let volume = model::volume(&body).unwrap();
        // A mitre keeps the section's area times the path's length.
        let expected = PI * 20.0;
        assert!((volume - expected).abs() < 1e-3 * expected, "{volume} vs {expected}");
    }

    /// #3536: a circle swept along a 3D polyline with one corner or a bend of short chords,
    /// near the origin and far from it, is a solid of the section's area times the path's
    /// length (a mitre keeps it).
    #[test]
    fn a_circle_swept_along_cornered_polylines_anywhere() {
        let path_length = |points: &[[f64; 3]]| -> f64 { points.windows(2).map(|w| Vec3::from(w[0]).distance(Vec3::from(w[1]))).sum() };
        let bend = [[0.0, 0.0, 10.0], [9.76, 0.0, 10.0], [9.88, 0.0321539, 10.0], [9.9678461, 0.12, 10.0], [10.0, 0.24, 10.0], [10.0, 10.0, 10.0]];
        let corner = [[0.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 10.0, 10.0]];
        for (shape, radius) in [(&bend[..], 0.01), (&corner[..], 0.055), (&corner[..], 0.01)] {
            for origin in [[0.0, 0.0], [1000.0, 1000.0], [100000.0, 100000.0], [540000.0, 6580000.0]] {
                let points: Vec<[f64; 3]> = shape.iter().map(|p| [p[0] + origin[0], p[1] + origin[1], p[2]]).collect();
                // The profile square to the first line, at the path's start.
                let plane = Plane::from_axes(points[0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
                let body = sweep_path(plane, &circle(radius), SweepPath::Polyline3d { points: &points, closed: false }, SweepOptions::default())
                    .unwrap_or_else(|e| panic!("{origin:?} r={radius} {} points: {e:?}", points.len()));
                let volume = model::volume(&body).unwrap();
                let expected = PI * radius * radius * path_length(&points);
                assert!((volume - expected).abs() < 1e-3 * expected, "{origin:?} r={radius}: {volume} vs {expected}");
                // In place: the tube starts at the path's start.
                let (low, high) = model::bounds(&body).unwrap();
                assert!((low[0] - origin[0]).abs() < 1e-6 && (high[1] - origin[1] - 10.0).abs() < 1e-6, "{origin:?}: {low:?} {high:?}");
            }
        }
    }

    /// A closed cubic through `heights` round a circle, its knots clamped or running on past its
    /// ends as a periodic spline's do.
    pub(crate) fn wavy_loop(clamped: bool, at: [f64; 2]) -> NurbsCurve3 {
        let points: Vec<[f64; 3]> = (0..8)
            .map(|i| {
                let a = TAU * i as f64 / 8.0;
                [at[0] + 10.0 * a.cos(), at[1] + 6.0 * a.sin(), 2.0 * (2.0 * a).sin()]
            })
            .collect();
        if clamped {
            return NurbsCurve3::interpolate_periodic(&points, ocs_geom::geom2d::Parameterization::Chord).unwrap();
        }
        let mut points = points;
        points.extend_from_within(..3);
        let knots = (0..points.len() + 4).map(|k| k as f64).collect();
        NurbsCurve3::new(3, points, knots, None).unwrap()
    }

    /// #6232: a closed spline that does not lie in one plane is swept as a tube of its own shape.
    #[test]
    fn a_spatial_spline_is_swept_as_a_sheet() {
        for clamped in [true, false] {
            for at in [[0.0, 0.0], [540000.0, 6580000.0]] {
                let curve = wavy_loop(clamped, at);
                assert!(curve.is_closed());
                let start = [at[0] + 50.0, at[1], 0.0];
                let points = [start, [start[0], start[1], 30.0]];
                let profile = SpatialProfile::Spline(curve.clone());
                let body = sweep_spatial(&profile, SweepPath::Polyline3d { points: &points, closed: false }, SweepOptions::default())
                    .unwrap_or_else(|e| panic!("clamped {clamped} at {at:?}: {e:?}"));
                assert_eq!(body.faces.len(), 4);
                let (low, high) = model::bounds(&body).unwrap();
                let heights: Vec<f64> = (0..=400).map(|i| curve.point_at(i as f64 / 400.0)[2]).collect();
                let tall = heights.iter().copied().fold(f64::MIN, f64::max) - heights.iter().copied().fold(f64::MAX, f64::min);
                assert!((high[2] - low[2] - 30.0 - tall).abs() < 0.1, "{low:?} {high:?}, profile {tall} tall");
            }
        }
    }

    /// A flat closed spline with a periodic spline's knots is a profile and a face like any other.
    #[test]
    fn a_flat_periodic_spline_is_a_profile() {
        let mut points: Vec<[f64; 2]> =
            (0..8).map(|i| TAU * i as f64 / 8.0).map(|a| [10.0 * a.cos(), 6.0 * a.sin()]).collect();
        points.extend_from_within(..3);
        let knots = (0..points.len() + 4).map(|k| k as f64).collect();
        let curve = Curve::Nurbs(NurbsCurve::new(3, points, knots, None).unwrap());
        let plane = Plane::from_axes([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        assert_eq!(model::planar_region(plane, &[vec![curve.clone()]]).expect("a face").faces.len(), 1);
        let line = [[0.0; 3], [0.0, 0.0, 10.0]];
        let path = SweepPath::Polyline3d { points: &line, closed: false };
        let solid = sweep_path(plane, &[vec![curve]], path, SweepOptions::default()).expect("a solid");
        assert!(model::volume(&solid).unwrap() > 1000.0);
    }

    #[test]
    fn a_square_twisted_along_a_line_keeps_its_volume() {
        let plane = Plane::from_axes([0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let square: Vec<Curve> = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
            .windows(2)
            .map(|w| Curve::Line(ocs_geom::geom2d::Line { start: w[0], end: w[1] }))
            .chain(std::iter::once(Curve::Line(ocs_geom::geom2d::Line { start: [-1.0, 1.0], end: [-1.0, -1.0] })))
            .collect();
        let points = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0]];
        let options = SweepOptions { twist: FRAC_PI_2, ..SweepOptions::default() };
        let body = sweep_path(plane, &[square], SweepPath::Polyline3d { points: &points, closed: false }, options).unwrap();
        let volume = model::volume(&body).unwrap();
        assert!((volume - 40.0).abs() < 1e-2 * 40.0, "{volume}");
    }

    use solidcore_record::brep as r;

    /// A circle swept along `points` (moved to `origin`), reopened by the kernel and as large as
    /// its section's area times the path's length: a mitre keeps that.
    fn swept_pipe(points: &[[f64; 3]], origin: [f64; 2], radius: f64) -> Result<(), String> {
        swept_pipe_from([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], points, origin, radius)?;
        swept_pipe_from([0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], points, origin, radius)
    }

    fn swept_pipe_from(x: [f64; 3], y: [f64; 3], points: &[[f64; 3]], origin: [f64; 2], radius: f64) -> Result<(), String> {
        let points: Vec<[f64; 3]> = points.iter().map(|p| [origin[0] + p[0], origin[1] + p[1], p[2]]).collect();
        let plane = Plane::from_axes(points[0], x, y);
        let body = sweep_path(plane, &circle(radius), SweepPath::Polyline3d { points: &points, closed: false }, SweepOptions::default())
            .map_err(|e| format!("{e:?}"))?;
        let volume = model::volume(&body).map_err(|e| format!("made, but does not open again: {e:?}"))?;
        // A straight wall is a cylinder, whatever its coordinates; and what the drawing stores
        // of it, read back, is the one body.
        if let Some(face) = body.faces.iter().find(|f| matches!(f.surface, r::Surface::Sphere { .. } | r::Surface::Cone { .. })) {
            return Err(format!("a wall labelled {:?}", face.surface));
        }
        let mut sat = document::entities::acis::SatDocument::new();
        crate::acis::append(&body, &mut sat).map_err(|e| format!("not written as ACIS: {e:?}"))?;
        let (read, loss) = crate::acis::lift(&document::entities::acis::SatDocument::parse(&sat.to_sat_string()).map_err(|e| format!("{e:?}"))?);
        if read.len() != 1 || !loss.is_empty() {
            return Err(format!("{} bodies read back from ACIS, {loss:?}", read.len()));
        }
        // Read back where it was made, with its volume (#4533 reads a far one near the origin).
        let back = model::volume(&read[0].brep).map_err(|e| format!("read back, but does not open: {e:?}"))?;
        if (back - volume).abs() > 1e-6 * volume {
            return Err(format!("read back with volume {back}, not {volume}"));
        }
        let at = |b: &model::Brep| b.vertices.iter().map(|v| v.point).fold([f64::INFINITY; 3], |m, p| [m[0].min(p[0]), m[1].min(p[1]), m[2].min(p[2])]);
        if Vec3::from(at(&read[0].brep)).distance(Vec3::from(at(&body))) > 1e-6 {
            return Err(format!("read back at {:?}, not {:?}", at(&read[0].brep), at(&body)));
        }
        let length: f64 = points.windows(2).map(|w| Vec3::from(w[0]).distance(Vec3::from(w[1]))).sum();
        let expected = PI * radius * radius * length;
        // At most one wall a chord (the kernel joins chords that meet nearly in line into one
        // wall) and the two ends.
        if body.faces.len() > points.len() + 1 {
            return Err(format!("{} faces on {} chords", body.faces.len(), points.len() - 1));
        }
        ((volume - expected).abs() < 1e-6 * expected).then_some(()).ok_or(format!("volume {volume}, not {expected}"))
    }

    const ORIGINS: [[f64; 2]; 5] = [[0.0, 0.0], [1e3, 1e3], [1e4, 1e4], [1e5, 1e5], [540000.0, 6580000.0]];

    #[test]
    fn a_pipe_round_a_corner_is_swept_wherever_it_lies() {
        let mut failed = Vec::new();
        for radius in [0.01, 0.055, 1.0] {
            for origin in ORIGINS {
                if let Err(e) = swept_pipe(&[[0.0, 0.0, 10.0], [10.0, 0.0, 10.0], [10.0, 10.0, 10.0]], origin, radius) {
                    failed.push(format!("r {radius} at {origin:?}: {e}"));
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// #4779: a bent tube keeps its ACIS form, in text and in binary, when it is moved to
    /// national grid coordinates, whichever way it points and however it gets there, and again
    /// when the body read back is written once more.
    #[test]
    fn a_bent_tube_moved_far_out_is_written_as_acis_in_every_direction() {
        use document::entities::acis::{SabReader, SabWriter, SatDocument};
        const ARM: [[f64; 3]; 9] = [
            [0.0, 0.0, 17.5],
            [0.0, 0.0, 18.454346],
            [0.003936, 0.014688, 18.576717],
            [0.015503, 0.057858, 18.691646],
            [0.033999, 0.126885, 18.792141],
            [0.058298, 0.21757, 18.87209],
            [0.086922, 0.324398, 18.92663],
            [0.118131, 0.44087, 18.952443],
            [0.258819, 0.965926, 19.0],
        ];
        let far = [540005.0, 6580005.0, 0.0];
        let tube = |points: &[[f64; 3]]| {
            let plane = Plane::from_axes(points[0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
            sweep_path(plane, &circle(0.03), SweepPath::Polyline3d { points, closed: false }, SweepOptions::default()).unwrap()
        };
        let turn = |degrees: f64| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            ([cos, sin, 0.0], [-sin, cos, 0.0])
        };
        let one = |sat: &SatDocument| {
            let (mut read, loss) = crate::acis::lift(sat);
            if read.len() != 1 || !loss.is_empty() {
                return Err(format!("{} bodies, {loss:?}", read.len()));
            }
            Ok(read.remove(0).brep)
        };
        let written = |body: &model::Brep| {
            let mut sat = SatDocument::new();
            crate::acis::append(body, &mut sat).map_err(|e| format!("not written: {e:?}"))?;
            let sat = SatDocument::parse(&sat.to_sat_string()).map_err(|e| format!("{e:?}"))?;
            one(&SabReader::read(&SabWriter::write(&sat)).map_err(|e| format!("{e:?}"))?).map_err(|e| format!("binary: {e}"))?;
            one(&sat).map_err(|e| format!("text: {e}"))
        };
        let upright = tube(&ARM);
        let expected = model::volume(&upright).unwrap();
        let direction = |step: i32| {
            let mut failed = Vec::new();
            let degrees = f64::from(step) * 15.0;
            let (x, y) = turn(degrees);
            let round = |v: f64| (v * 1e6).round() / 1e6;
            let turned = ARM.map(|p| [round(p[0] * x[0] + p[1] * y[0]), round(p[0] * x[1] + p[1] * y[1]), p[2]]);
            let there = turned.map(|p| [p[0] + far[0], p[1] + far[1], p[2]]);
            let moved = model::affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], far);
            let made = [
                ("translated", model::transform(&tube(&turned), &moved).unwrap()),
                ("in place", tube(&there)),
                ("turned and moved", model::transform(&upright, &model::affine(x, y, [0.0, 0.0, 1.0], far)).unwrap()),
            ];
            for (how, body) in made {
                let again = written(&body).and_then(|once| written(&once).map_err(|e| format!("second time: {e}")));
                match again {
                    Ok(body) => match model::volume(&body) {
                        Ok(volume) if (volume - expected).abs() < 1e-4 * expected => {}
                        other => failed.push(format!("{degrees} {how}: volume {other:?}, not {expected}")),
                    },
                    Err(e) => failed.push(format!("{degrees} {how}: {e}")),
                }
            }
            failed
        };
        let direction = &direction;
        let failed: Vec<String> = std::thread::scope(|scope| {
            let quarters: Vec<_> = (0..4)
                .map(|q| scope.spawn(move || (0..24).filter(|step| step % 4 == q).flat_map(direction).collect::<Vec<_>>()))
                .collect();
            quarters.into_iter().flat_map(|q| q.join().unwrap()).collect()
        });
        assert!(failed.is_empty(), "{} of 72:\n{}", failed.len(), failed.join("\n"));
    }

    #[test]
    fn a_pipe_round_a_bend_of_short_chords_is_swept_wherever_it_lies() {
        let mut failed = Vec::new();
        for chords in [3, 9] {
            let bend = 0.24;
            let mut points = vec![[0.0, 0.0, 10.0]];
            points.extend((0..=chords).map(|i| {
                let a = FRAC_PI_2 * i as f64 / chords as f64;
                [10.0 - bend + bend * a.sin(), bend - bend * a.cos(), 10.0]
            }));
            points.push([10.0, 10.0, 10.0]);
            for origin in ORIGINS {
                if let Err(e) = swept_pipe(&points, origin, 0.01) {
                    failed.push(format!("{chords} chords at {origin:?}: {e}"));
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_sloped_pipe_is_swept_wherever_it_lies() {
        let mut failed = Vec::new();
        for origin in ORIGINS {
            if let Err(e) = swept_pipe(&[[3.0, 1.0, 9.6], [8.0, 1.0, 10.6]], origin, 0.01) {
                failed.push(format!("{origin:?}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_pipe_round_a_sloped_corner_is_swept_wherever_it_lies() {
        // #4533 case A, moved to each origin.
        let corner = [[5.5, 2.0, 10.13], [15.5, 2.0, 10.33], [15.5, 12.0, 10.43]];
        let mut failed = Vec::new();
        for origin in ORIGINS {
            if let Err(e) = swept_pipe(&corner, origin, 0.01) {
                failed.push(format!("{origin:?}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_pipe_over_a_ridge_is_swept_wherever_it_lies() {
        // Two slopes of 1:5 and the bend between them in three chords of 3 cm.
        let ridge = [
            [2.0, 5.0, 9.4],
            [9.952932127, 5.0, 10.9905864255],
            [9.984219748, 5.0, 10.9947277173],
            [10.015780252, 5.0, 10.9947277173],
            [10.047067873, 5.0, 10.9905864255],
            [18.0, 5.0, 9.4],
        ];
        let mut failed = Vec::new();
        for origin in ORIGINS {
            if let Err(e) = swept_pipe(&ridge, origin, 0.01) {
                failed.push(format!("{origin:?}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn a_pipe_draped_on_a_tin_is_swept_wherever_it_lies() {
        // #4961 case A: a cable route draped on a TIN, bending slightly in height at each
        // triangle edge it crosses.
        let route = [
            [0.500, 0.000, 8.990], [1.902, 0.000, 9.026], [4.227, 0.000, 9.081], [4.868, 0.000, 9.101], [4.956, 0.004, 9.103],
            [5.042, 0.015, 9.106], [5.127, 0.034, 9.109], [6.228, 0.329, 9.145], [8.343, 0.896, 9.220], [10.292, 1.418, 9.213],
            [10.361, 1.439, 9.213], [10.416, 1.460, 9.213], [10.429, 1.465, 9.213], [10.495, 1.497, 9.214], [10.558, 1.532, 9.214],
            [10.618, 1.573, 9.215], [10.676, 1.617, 9.216], [11.519, 2.325, 9.226], [11.671, 2.452, 9.233], [11.776, 2.540, 9.235],
            [14.413, 4.753, 9.303],
        ];
        let mut failed = Vec::new();
        for origin in [[0.0, 0.0], [540000.0, 6580000.0]] {
            if let Err(e) = swept_pipe(&route, origin, 0.01) {
                failed.push(format!("{origin:?}: {e}"));
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn empty_sweep_inputs_are_rejected_without_panicking() {
        assert!(profile_loops(&Plane::XY, &[]).is_none());
        let empty_nurbs = sweep::Curve::Nurbs {
            degree: 1,
            points: vec![],
            knots: vec![],
        };
        let rev = reversed(&empty_nurbs);
        assert!(matches!(rev, sweep::Curve::Nurbs { knots, .. } if knots.is_empty()));
        assert!(!path_closed(&[]));
        assert!(!chain_closed(&[], &[]));
    }
}
