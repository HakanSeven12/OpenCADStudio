//! What the app asks of Solidcore about the records it holds: each record opened as Solidcore's
//! working body ([`open`]), an operation on it, and the result recorded again ([`record`]).
//! Faces, edges and vertices are named by their record indices throughout.

pub use solidcore_ops::{BooleanOp, Body, Error, Order, Unblendable};
pub use solidcore_record::brep::{self as r, Brep};

use crate::geometry::{cross, dot, points_on, scale, unit};
use ocs_geom::geom2d::{Arc, Circle, Curve, Ellipse, EllipseArc, Line, NurbsCurve};
use ocs_geom::space::{Plane, Vec3};

/// `brep` as Solidcore's working body, with the order naming its faces, edges and vertices.
pub fn open(brep: &Brep) -> Result<(Body, Order), Error> {
    Body::from_record(brep, true)
}

/// `body` recorded.
/// Faces whose spline is a cylinder, cone or sphere, and edges whose spline is a circle or an
/// ellipse (as Solidcore gives the quadrics and conics its operations make), are labelled so,
/// their spline kept as the NURBS form they are parameterised on.
pub fn record(body: &Body) -> Result<Brep, Error> {
    let (mut record, _) = body.to_record()?;
    for face in &mut record.faces {
        // Solidcore records some planes with axes off square (by 1e-15 to 1e-12) and refuses them
        // when it reads them back. Made square, no point moves by anything near its tolerance.
        if let r::Surface::Plane { u_axis, v_axis, .. } = &mut face.surface {
            let off = dot(*u_axis, *v_axis) / dot(*u_axis, *u_axis);
            if off != 0.0 && off.abs() < 1e-9 {
                *v_axis = crate::geometry::sub(*v_axis, scale(*u_axis, off));
            }
        }
        if face.nurbs.is_none() {
            if let Some(quadric) = crate::geometry::quadric_of(&face.surface, face.domain) {
                face.nurbs = Some(std::mem::replace(&mut face.surface, quadric).into());
            }
        }
    }
    for edge in &mut record.edges {
        if edge.nurbs.is_none() {
            if let Some(circle) = crate::geometry::conic_of(&edge.curve, edge.interval) {
                edge.nurbs = Some(std::mem::replace(&mut edge.curve, circle).into());
            }
        }
    }
    Ok(record)
}

/// An axis-aligned box from its lower corner.
pub fn make_box(origin: [f64; 3], size: [f64; 3]) -> Result<Brep, Error> {
    record(&solidcore_ops::make_box(origin, size)?)
}

/// A cylinder about +Z from its base centre.
pub fn make_cylinder(origin: [f64; 3], radius: f64, height: f64) -> Result<Brep, Error> {
    record(&solidcore_ops::make_cylinder(origin, radius, height)?)
}

/// A sphere.
pub fn make_sphere(center: [f64; 3], radius: f64) -> Result<Brep, Error> {
    record(&solidcore_ops::make_sphere(center, radius)?)
}

/// A cone or frustum about +Z from its base centre.
pub fn make_cone(origin: [f64; 3], base_radius: f64, top_radius: f64, height: f64) -> Result<Brep, Error> {
    record(&solidcore_ops::make_cone(origin, base_radius, top_radius, height)?)
}

/// A ring torus about +Z.
pub fn make_torus(center: [f64; 3], major_radius: f64, minor_radius: f64) -> Result<Brep, Error> {
    record(&solidcore_ops::make_torus(center, major_radius, minor_radius)?)
}

/// A closed profile extruded `distance` along `direction`, capped (a solid) or not (a sheet).
pub fn extrude(profile: &[solidcore_ops::sweep::Curve], direction: [f64; 3], distance: f64, draft: f64, cap: bool) -> Result<Brep, Error> {
    record(&solidcore_ops::sweep::extrude(
        profile,
        direction,
        distance,
        draft,
        solidcore_ops::sweep::DraftCorner::default(),
        cap,
    )?)
}

/// Sections skinned in order.
pub fn loft(sections: &[Vec<solidcore_ops::sweep::Curve>], degree: u32, cap: bool) -> Result<Brep, Error> {
    record(&solidcore_ops::sweep::loft(sections, degree, cap)?)
}

/// A section skinned to a point.
pub fn loft_to_point(section: &[solidcore_ops::sweep::Curve], apex: [f64; 3]) -> Result<Brep, Error> {
    record(&solidcore_ops::sweep::loft_to_point(section, apex)?)
}

/// `a` and `b` combined; `None` where nothing is left.
pub fn boolean(a: &Brep, b: &Brep, op: BooleanOp) -> Result<Option<Brep>, Error> {
    combined_near_origin(&[a, b], |near| boolean_in_place(&near[0], &near[1], op))
        .unwrap_or_else(|| boolean_in_place(a, b, op))
}

fn boolean_in_place(a: &Brep, b: &Brep, op: BooleanOp) -> Result<Option<Brep>, Error> {
    let (a, _) = open(a)?;
    let (b, _) = open(b)?;
    solidcore_ops::boolean::boolean(a, b, op)?
        .map(|body| record(&body))
        .transpose()
}

/// `bodies` moved near the origin together, combined there by `combine` and the result moved
/// back. Far from the origin Solidcore makes that move itself and proves every edge's tolerance
/// again after it, which takes seconds for two plain cylinders read from a file. `None`, for
/// combining them where they are, where the first is near the origin, one does not move here or
/// they do not combine there.
fn combined_near_origin(
    bodies: &[&Brep],
    combine: impl FnOnce(&[Brep]) -> Result<Option<Brep>, Error>,
) -> Option<Result<Option<Brep>, Error>> {
    let shift = shift_from_origin(bodies.first()?)?;
    let back = translation(shift.map(|v| -v));
    let near = bodies.iter().map(|body| rebuilt(body, &back)).collect::<Option<Vec<_>>>()?;
    match combine(&near).ok()? {
        Some(body) => crate::geometry::rigidly_moved(&body, &translation(shift)).map(|body| Ok(Some(body))),
        None => Some(Ok(None)),
    }
}

/// `brep` moved by the rigid `matrix`, put together again from what its faces and edges are. The
/// NURBS form of a sphere, cylinder or circle is rounded for where it lies: moved from survey
/// coordinates to the origin it is one only to a billionth, and Solidcore traces a spline where
/// it would cut a circle.
fn rebuilt(brep: &Brep, matrix: &[[f64; 4]; 4]) -> Option<Brep> {
    let on_forms = brep.faces.iter().any(|face| face.nurbs.is_some()) || brep.edges.iter().any(|edge| edge.nurbs.is_some());
    let exact = || {
        let mut exact = brep.clone();
        for (edge, was) in exact.edges.iter_mut().zip(&brep.edges) {
            (edge.curve, edge.interval) = crate::geometry::labelled(brep, was)?;
            edge.nurbs = None;
        }
        crate::geometry::reassembled(&exact, matrix)
    };
    on_forms.then(exact).flatten().or_else(|| crate::geometry::rigidly_moved(brep, matrix))
}

/// Whether `matrix` is a proper rigid move to rounding. One a little off would be made square by
/// [`crate::geometry::rigidly_moved`], which far from the origin moves a body by that little
/// times its distance.
fn rigid_to_rounding(matrix: &[[f64; 4]; 4]) -> bool {
    let rows = [0, 1, 2].map(|i| [matrix[i][0], matrix[i][1], matrix[i][2]]);
    (0..3).all(|i| (0..=i).all(|j| (dot(rows[i], rows[j]) - f64::from(u8::from(i == j))).abs() < 1e-14))
        && dot(cross(rows[0], rows[1]), rows[2]) > 0.0
}

/// `brep` moved by the affine `matrix`: rows the images of x, y and z, then the translation
/// (`p' = p·A + t`).
pub fn transform(brep: &Brep, matrix: &[[f64; 4]; 4]) -> Result<Brep, Error> {
    // Solidcore proves every edge's tolerance again after a rigid move, which at survey
    // coordinates takes seconds for a plain cylinder read from a file.
    if rigid_to_rounding(matrix) {
        if let Some(moved) = crate::geometry::rigidly_moved(brep, matrix) {
            return Ok(moved);
        }
    }
    let (body, _) = open(brep)?;
    body.transform(matrix)?;
    let moved = record(&body)?;
    // The kernel reflects a cut torus face onto the other side of its cut.
    let [x, y, z] = [0, 1, 2].map(|i| [matrix[i][0], matrix[i][1], matrix[i][2]]);
    let scale = crate::geometry::dot(crate::geometry::cross(x, y), z);
    if scale >= 0.0 || !brep.faces.iter().any(|face| matches!(face.surface, r::Surface::Torus { .. })) {
        return Ok(moved);
    }
    let Ok(expected) = volume(brep).map(|v| v.abs() * -scale) else { return Ok(moved) };
    let kept = |part: &Brep| volume(part).is_ok_and(|v| (v.abs() - expected).abs() <= 1e-5 * expected);
    // Both sides of a cut through the middle have one volume, so the body put
    // together from its own reflected faces comes first.
    crate::geometry::reassembled(brep, matrix)
        .filter(kept)
        .or_else(|| Some(moved).filter(kept))
        .ok_or(Error::Argument)
}

/// The affine taking x, y and z to `x`, `y` and `z` and the origin to `origin`.
pub fn affine(x: [f64; 3], y: [f64; 3], z: [f64; 3], origin: [f64; 3]) -> [[f64; 4]; 4] {
    [
        [x[0], x[1], x[2], 0.0],
        [y[0], y[1], y[2], 0.0],
        [z[0], z[1], z[2], 0.0],
        [origin[0], origin[1], origin[2], 1.0],
    ]
}

/// The affine moving by `shift`.
fn translation(shift: [f64; 3]) -> [[f64; 4]; 4] {
    affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], shift)
}

/// The affine of a column-major 4×4.
pub fn affine_of_columns(m: [f64; 16]) -> [[f64; 4]; 4] {
    affine([m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]], [m[12], m[13], m[14]])
}

/// The box `brep` occupies, lowest corner then highest.
pub fn bounds(brep: &Brep) -> Result<([f64; 3], [f64; 3]), Error> {
    open(brep)?.0.bounds()
}

/// The diagonal of the box `brep` occupies, the size its tolerances and meshes scale with.
pub fn size(brep: &Brep) -> f64 {
    match bounds(brep) {
        Ok((low, high)) => (0..3).map(|k| (high[k] - low[k]).powi(2)).sum::<f64>().sqrt(),
        Err(_) => brep
            .vertices
            .iter()
            .flat_map(|a| brep.vertices.iter().map(move |b| crate::geometry::length(crate::geometry::sub(a.point, b.point))))
            .fold(0.0, f64::max),
    }
}

/// How far from the origin a body is measured or combined where it is, in drawing units.
const WORKED_IN_PLACE: f64 = 1000.0;

/// The whole units from the origin to `brep`; `None` for a body near it.
fn shift_from_origin(brep: &Brep) -> Option<[f64; 3]> {
    let shift = brep.vertices.first()?.point.map(f64::round);
    (shift.iter().all(|v| v.is_finite()) && shift.iter().any(|v| v.abs() >= WORKED_IN_PLACE)).then_some(shift)
}

/// `brep` moved to the origin by whole units, and the move, for a body far from it: Solidcore
/// integrates about the origin, so at survey coordinates the accuracy asked for is lost to
/// cancellation and its integrator works some 70 times longer to reach it. `None` for a body
/// near the origin, or one that does not move.
fn near_origin(brep: &Brep) -> Option<(Brep, [f64; 3])> {
    let shift = shift_from_origin(brep)?;
    Some((crate::geometry::rigidly_moved(brep, &translation(shift.map(|v| -v)))?, shift))
}

/// How much material `brep` encloses.
pub fn volume(brep: &Brep) -> Result<f64, Error> {
    if let Some((moved, _)) = near_origin(brep) {
        if let Ok(volume) = open(&moved).and_then(|(body, _)| body.volume(1e-6)) {
            return Ok(volume);
        }
    }
    open(brep)?.0.volume(1e-6)
}

/// `brep`'s area, volume, centroid and moments.
pub fn mass_properties(brep: &Brep) -> Result<solidcore_ops::measure::MassPropertiesEstimate, Error> {
    if let Some((moved, shift)) = near_origin(brep) {
        if let Ok(mut found) = open(&moved).and_then(|(body, _)| body.mass_properties(1e-6)) {
            // The moments are about the centroid, so only the centroid moves back.
            found.centroid = crate::geometry::add(found.centroid, shift);
            return Ok(found);
        }
    }
    open(brep)?.0.mass_properties(1e-6)
}

/// Whether `brep` is material: a region of it bounded.
pub fn is_solid(brep: &Brep) -> bool {
    brep.regions.iter().skip(1).any(|region| !region.void)
}

/// The side each face is used on by the first shell using it: its normal is the natural normal
/// of the surface its (u, v) are on where true.
pub fn face_sides(brep: &Brep) -> Vec<bool> {
    let mut sides = vec![true; brep.faces.len()];
    let mut seen = vec![false; brep.faces.len()];
    for shell in &brep.shells {
        if let r::Shell::Faces { faces, .. } = shell {
            for used in faces {
                let at = used.face as usize;
                if at < seen.len() && !seen[at] {
                    seen[at] = true;
                    sides[at] = used.forward;
                }
            }
        }
    }
    sides
}

/// The plane of a planar face: a point on it and its outward normal.
pub fn face_plane(brep: &Brep, face: u32) -> Option<([f64; 3], [f64; 3])> {
    let node = brep.faces.get(face as usize)?;
    let (origin, normal) = match node.parameters() {
        r::Surface::Plane { origin, u_axis, v_axis } => (*origin, cross(*u_axis, *v_axis)),
        r::Surface::PlaneThrough { origin, u_point, v_point } => (
            *origin,
            cross(crate::geometry::sub(*u_point, *origin), crate::geometry::sub(*v_point, *origin)),
        ),
        _ => return None,
    };
    let normal = unit(normal)?;
    let side = face_sides(brep).get(face as usize).copied().unwrap_or(true);
    Some((origin, if side { normal } else { scale(normal, -1.0) }))
}

/// The edges a face's loops use, in loop order, each with whether the loop runs along it.
pub fn face_edges(brep: &Brep, face: u32) -> Vec<(u32, bool)> {
    brep.faces
        .get(face as usize)
        .map(|node| {
            node.loops
                .iter()
                .flat_map(|ring| match ring {
                    r::Loop::Edges { edges } => edges.iter().map(|u| (u.edge, u.forward)).collect(),
                    r::Loop::Vertex { .. } => Vec::new(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The faces each edge bounds.
pub fn edge_faces(brep: &Brep) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); brep.edges.len()];
    for (f, face) in brep.faces.iter().enumerate() {
        for ring in &face.loops {
            if let r::Loop::Edges { edges } = ring {
                for u in edges {
                    if let Some(list) = out.get_mut(u.edge as usize) {
                        if !list.contains(&(f as u32)) {
                            list.push(f as u32);
                        }
                    }
                }
            }
        }
    }
    out
}

/// An edge's points at `count + 1` even steps of its interval, from its first vertex.
pub fn edge_points(brep: &Brep, edge: u32, count: usize) -> Option<Vec<[f64; 3]>> {
    let node = brep.edges.get(edge as usize)?;
    let count = if matches!(node.curve, r::Curve::Line { .. }) { 1 } else { count };
    points_on(node.parameters(), node.interval, count)
}

/// The distance from `p` to the segment `a`–`b`.
pub fn segment_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = crate::geometry::sub(b, a);
    let length2 = dot(ab, ab);
    let t = if length2 > 0.0 { (dot(crate::geometry::sub(p, a), ab) / length2).clamp(0.0, 1.0) } else { 0.0 };
    crate::geometry::length(crate::geometry::sub(p, crate::geometry::add(a, scale(ab, t))))
}

/// Whether `edge` is the seam where one face closes on itself, as along a cylinder's side.
pub fn is_seam(brep: &Brep, edge: u32) -> bool {
    brep.edges
        .get(edge as usize)
        .is_some_and(|node| node.uses.len() > 1 && node.uses.iter().all(|used| used.face == node.uses[0].face))
}

/// How far `p` is from each edge of `brep`, by the edge's points.
fn edge_distances(brep: &Brep, p: [f64; 3]) -> impl Iterator<Item = (u32, f64)> + '_ {
    (0..brep.edges.len() as u32).filter_map(move |edge| {
        let points = edge_points(brep, edge, 64)?;
        let distance = points
            .windows(2)
            .map(|pair| segment_distance(p, pair[0], pair[1]))
            .fold(f64::INFINITY, f64::min);
        Some((edge, distance))
    })
}

/// The edge of `brep` nearest `p`, by its points. Where a seam ends on another edge, that
/// other edge: a rim picked at its quadrant is the rim, not the seam that starts there.
pub fn nearest_edge(brep: &Brep, p: [f64; 3]) -> Option<u32> {
    let (edge, distance) = edge_distances(brep, p).min_by(|a, b| a.1.total_cmp(&b.1))?;
    if !is_seam(brep, edge) {
        return Some(edge);
    }
    let reach = distance + 1e-6 * size(brep);
    nearest_real_edge(brep, p).filter(|(_, other)| *other <= reach).map(|(other, _)| other).or(Some(edge))
}

/// The edge between two faces nearest `p` and how far it is: seams, which no blend can follow,
/// are passed over.
pub fn nearest_real_edge(brep: &Brep, p: [f64; 3]) -> Option<(u32, f64)> {
    edge_distances(brep, p).filter(|(edge, _)| !is_seam(brep, *edge)).min_by(|a, b| a.1.total_cmp(&b.1))
}

/// The face of `brep` `p` lies on (within `tolerance`), the nearest one if several; with an
/// infinite `tolerance`, the face nearest `p`.
pub fn face_at_point(brep: &Brep, p: [f64; 3], tolerance: f64) -> Option<u32> {
    let all: Vec<u32> = (0..brep.faces.len() as u32).collect();
    nearest_face(brep, &all, p).filter(|(_, distance)| *distance <= tolerance).map(|(face, _)| face)
}

/// Of `faces`, the one nearest `p` as it is trimmed, and how far.
pub fn nearest_face(brep: &Brep, faces: &[u32], p: [f64; 3]) -> Option<(u32, f64)> {
    let (body, order) = open(brep).ok()?;
    faces
        .iter()
        .filter_map(|&face| {
            let distance = body.face_distances(&order, face as usize, &[p]).ok()?.first().copied()??;
            Some((face, distance))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// A placement: the images of x, y and z (scaled alike) and of the origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
    pub z_axis: [f64; 3],
    pub origin: [f64; 3],
}

impl Placement {
    pub const IDENTITY: Placement = Placement {
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        z_axis: [0.0, 0.0, 1.0],
        origin: [0.0; 3],
    };

    /// The placement of a column-major 4×4; `None` when it is not affine.
    pub fn of_columns(m: [f64; 16]) -> Option<Placement> {
        if m.iter().any(|v| !v.is_finite()) || m[3].abs() > 1e-9 || m[7].abs() > 1e-9 || m[11].abs() > 1e-9 || (m[15] - 1.0).abs() > 1e-9 {
            return None;
        }
        Some(Placement {
            x_axis: [m[0], m[1], m[2]],
            y_axis: [m[4], m[5], m[6]],
            z_axis: [m[8], m[9], m[10]],
            origin: [m[12], m[13], m[14]],
        })
    }

    pub fn point(&self, p: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.origin[k] + self.x_axis[k] * p[0] + self.y_axis[k] * p[1] + self.z_axis[k] * p[2])
    }

    pub fn vector(&self, v: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|k| self.x_axis[k] * v[0] + self.y_axis[k] * v[1] + self.z_axis[k] * v[2])
    }

    /// The common length of its axes when they are square and alike (a similarity).
    pub fn scale(&self) -> Option<f64> {
        let lengths = [self.x_axis, self.y_axis, self.z_axis].map(crate::geometry::length);
        let s = lengths[0];
        let alike = lengths.iter().all(|l| (l - s).abs() <= 1e-9 * s.max(1.0));
        let square = dot(self.x_axis, self.y_axis).abs() <= 1e-9 * s * s
            && dot(self.y_axis, self.z_axis).abs() <= 1e-9 * s * s
            && dot(self.z_axis, self.x_axis).abs() <= 1e-9 * s * s;
        (s.is_finite() && s > 0.0 && alike && square).then_some(s)
    }

    /// `outer` after `self`.
    pub fn then(&self, outer: &Placement) -> Placement {
        Placement {
            origin: outer.point(self.origin),
            x_axis: outer.vector(self.x_axis),
            y_axis: outer.vector(self.y_axis),
            z_axis: outer.vector(self.z_axis),
        }
    }

    /// As Solidcore's affine (rows the images of x, y and z, then the translation).
    pub fn affine(&self) -> [[f64; 4]; 4] {
        affine(self.x_axis, self.y_axis, self.z_axis, self.origin)
    }
}

/// `brep` placed: moved as it stands where the placement is rigid, else read again through
/// Solidcore's assembler with every point, curve and surface placed, so its pcurves are made
/// for the placed geometry.
pub fn placed(brep: &Brep, placement: &Placement) -> Result<Brep, Error> {
    if *placement == Placement::IDENTITY {
        return Ok(brep.clone());
    }
    let matrix = placement.affine();
    if let Some(moved) = crate::geometry::rigidly_moved(brep, &matrix) {
        return Ok(moved);
    }
    crate::geometry::reassembled(brep, &matrix).ok_or(Error::Argument)
}

fn sweep_line(start: [f64; 3], end: [f64; 3]) -> solidcore_ops::sweep::Curve {
    solidcore_ops::sweep::Curve::Line { start, end }
}

/// A closed polygon through `corners`, as sweep curves.
pub fn polygon(corners: &[[f64; 3]]) -> Vec<solidcore_ops::sweep::Curve> {
    (0..corners.len()).map(|i| sweep_line(corners[i], corners[(i + 1) % corners.len()])).collect()
}

/// A full ellipse about `centre` in the plane z = centre.z, as sweep curves.
pub fn ellipse(centre: [f64; 3], x_radius: f64, y_radius: f64) -> Vec<solidcore_ops::sweep::Curve> {
    let frame = r::Frame { origin: centre, x_axis: [1.0, 0.0, 0.0], y_axis: [0.0, 1.0, 0.0] };
    let curve = if (x_radius - y_radius).abs() <= 1e-12 * x_radius.abs().max(1.0) {
        r::Curve::Circle { frame, radius: x_radius }
    } else {
        r::Curve::Ellipse { frame, radii: [x_radius, y_radius] }
    };
    solidcore_ops::sweep::Curve::from_record(&curve, [0.0, std::f64::consts::TAU]).unwrap_or_default()
}

/// Right triangular prism: a right triangle in XZ from `origin` (full height at x = 0, nothing
/// at x = length), extruded along +Y.
pub fn make_wedge(origin: [f64; 3], length: f64, width: f64, height: f64) -> Result<Brep, Error> {
    let at = |x: f64, z: f64| [origin[0] + x, origin[1], origin[2] + z];
    extrude(&polygon(&[at(0.0, 0.0), at(length, 0.0), at(0.0, height)]), [0.0, 1.0, 0.0], width, 0.0, true)
}

/// A circular or elliptical cylinder about +Z from its base centre.
pub fn make_elliptical_cylinder(origin: [f64; 3], x_radius: f64, y_radius: f64, height: f64) -> Result<Brep, Error> {
    if (x_radius - y_radius).abs() <= 1e-12 * x_radius.abs().max(1.0) {
        return make_cylinder(origin, x_radius, height);
    }
    extrude(&ellipse(origin, x_radius, y_radius), [0.0, 0.0, 1.0], height, 0.0, true)
}

/// A circular or elliptical cone or frustum about +Z from its base centre; an elliptical one
/// keeps its base's proportions up to the top.
pub fn make_frustum(origin: [f64; 3], base_x_radius: f64, base_y_radius: f64, top_radius: f64, height: f64) -> Result<Brep, Error> {
    let scale = base_x_radius.abs().max(base_y_radius.abs()).max(1.0);
    if (base_x_radius - base_y_radius).abs() <= 1e-12 * scale {
        return make_cone(origin, base_x_radius, top_radius, height);
    }
    // The circular frustum on the x radius, squeezed along y about the axis: exact, a cone's
    // wall stays a quadric.
    let k = base_y_radius / base_x_radius;
    let circular = make_cone(origin, base_x_radius, top_radius, height)?;
    let squeeze = [[1.0, 0.0, 0.0, 0.0], [0.0, k, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, origin[1] * (1.0 - k), 0.0, 1.0]];
    transform(&circular, &squeeze)
}

pub fn regular_polygon(centre: [f64; 3], radius: f64, sides: usize) -> Vec<[f64; 3]> {
    (0..sides)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / sides as f64;
            [centre[0] + radius * angle.cos(), centre[1] + radius * angle.sin(), centre[2]]
        })
        .collect()
}

/// A pyramid or polygonal frustum about +Z on a regular polygon of `sides` corners.
pub fn make_pyramid_frustum(origin: [f64; 3], base_radius: f64, top_radius: f64, height: f64, sides: usize) -> Result<Brep, Error> {
    let not_a_number = base_radius.is_nan() || height.is_nan() || top_radius.is_nan();
    if sides < 3 || not_a_number || base_radius <= 0.0 || height <= 0.0 || top_radius < 0.0 {
        return Err(Error::Argument);
    }
    let base = polygon(&regular_polygon(origin, base_radius, sides));
    let top = [origin[0], origin[1], origin[2] + height];
    if top_radius <= 1e-12 {
        return loft_to_point(&base, top);
    }
    loft(&[base, polygon(&regular_polygon(top, top_radius, sides))], 1, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_corner_splits_the_faces_it_leaves() {
        let body = make_box([0.0; 3], [2.0, 2.0, 2.0]).unwrap();
        // A corner pulled out: its three faces become two triangles each.
        let moved = move_vertices(&body, &[([2.0, 2.0, 2.0], [3.0, 3.0, 3.0])]).expect("moved");
        assert_eq!(moved.faces.len(), 9);
        assert!(volume(&moved).unwrap() > 8.0);
        // An edge moved in the plane of one face keeps that face whole.
        let lifted = [([2.0, 0.0, 2.0], [2.0, 0.0, 3.0]), ([2.0, 2.0, 2.0], [2.0, 2.0, 3.0])];
        let moved = move_vertices(&body, &lifted).expect("moved");
        assert_eq!(moved.faces.len(), 6);
        assert!((volume(&moved).unwrap() - 10.0).abs() < 1e-9);
        // Neither a curved body nor a place that is no corner.
        assert!(move_vertices(&make_cylinder([0.0; 3], 1.0, 1.0).unwrap(), &[]).is_none());
        assert!(move_vertices(&body, &[([1.0, 1.0, 1.0], [3.0, 3.0, 3.0])]).is_none());
    }

    const FAR: [f64; 3] = [500_000.0, 6_900_000.0, 40.0];

    fn moved_far(brep: &Brep) -> Brep {
        placed(brep, &Placement { x_axis: [1.0, 0.0, 0.0], y_axis: [0.0, 1.0, 0.0], z_axis: [0.0, 0.0, 1.0], origin: FAR }).unwrap()
    }

    #[test]
    fn a_body_at_survey_coordinates_measures_as_it_does_near_the_origin() {
        let boxed = make_box([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]).unwrap();
        let hole = make_cylinder([3.0, 4.0, 0.0], 1.0, 20.0).unwrap();
        let cut = boolean(&boxed, &hole, BooleanOp::Subtract).unwrap().unwrap();
        let bodies = [
            ("box", boxed),
            ("cylinder", make_cylinder([1.0, 2.0, 3.0], 0.5, 20.0).unwrap()),
            ("sphere", make_sphere([1.0, 2.0, 3.0], 2.0).unwrap()),
            ("cone", make_cone([1.0, 2.0, 3.0], 2.0, 1.0, 4.0).unwrap()),
            ("torus", make_torus([1.0, 2.0, 3.0], 5.0, 1.0).unwrap()),
            ("box with a hole", cut),
        ];
        for (name, body) in bodies {
            let near = mass_properties(&body).unwrap();
            let away = moved_far(&body);
            let far = mass_properties(&away).unwrap();
            assert!((far.volume - near.volume).abs() < 1e-6 * near.volume, "{name}: {} against {}", far.volume, near.volume);
            assert!((volume(&away).unwrap() - near.volume).abs() < 1e-6 * near.volume, "{name}");
            assert!((far.area - near.area).abs() < 1e-6 * near.area, "{name}: {} against {}", far.area, near.area);
            for (k, shift) in FAR.iter().enumerate() {
                assert!((far.centroid[k] - near.centroid[k] - shift).abs() < 1e-6, "{name}: {:?} against {:?}", far.centroid, near.centroid);
                for j in 0..3 {
                    let scale = near.tensor[0][0].abs().max(near.tensor[2][2].abs());
                    assert!((far.tensor[k][j] - near.tensor[k][j]).abs() < 1e-5 * scale, "{name}: {:?} against {:?}", far.tensor, near.tensor);
                }
            }
        }
    }

    /// A bent sixteen-sided bar of 290 flat faces at survey coordinates took over 3 s to
    /// measure, 70 times what it takes near the origin, where it is moved.
    #[test]
    fn a_body_of_many_flat_faces_at_survey_coordinates_is_measured_near_the_origin() {
        let (sides, stations) = (16_usize, 10_usize);
        let corners: Vec<[f64; 3]> = (0..stations * sides)
            .map(|i| {
                let (along, turn) = ((i / sides) as f64, std::f64::consts::TAU * (i % sides) as f64 / sides as f64);
                [FAR[0] + along, FAR[1] + (along / 5.0).sin() + 0.1 * turn.cos(), FAR[2] + 0.1 * turn.sin()]
            })
            .collect();
        let mut faces: Vec<Vec<usize>> = (0..(stations - 1) * sides)
            .flat_map(|a| {
                let b = a / sides * sides + (a + 1) % sides;
                [vec![a, a + sides, b], vec![b, a + sides, b + sides]]
            })
            .collect();
        faces.push((0..sides).collect());
        faces.push((0..sides).rev().map(|k| (stations - 1) * sides + k).collect());
        let sat = document::primitives::build_planar_body(&corners, &faces).unwrap();
        let (bodies, loss) = crate::lift(&sat);
        assert!(loss.is_empty(), "{loss:?}");
        let mass = mass_properties(&bodies[0].brep).unwrap();
        assert!((mass.volume - 0.275_532_071_3).abs() < 1e-8, "{}", mass.volume);
        assert!(near_origin(&bodies[0].brep).is_some());
    }

    /// `brep` written to ACIS and read back, as the app holds it: its edges take ACIS's tolerance.
    fn reread(brep: &Brep) -> Brep {
        let mut sat = document::entities::acis::SatDocument::new();
        crate::append(brep, &mut sat).unwrap();
        let (mut bodies, loss) = crate::lift(&sat);
        assert!(loss.is_empty(), "{loss:?}");
        bodies.remove(0).brep
    }

    fn drilled_box() -> Brep {
        let hole = make_cylinder([3.0, 4.0, 0.0], 1.0, 20.0).unwrap();
        boolean(&make_box([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]).unwrap(), &hole, BooleanOp::Subtract).unwrap().unwrap()
    }

    fn sample_bodies() -> Vec<(&'static str, Brep)> {
        [
            ("box", make_box([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]).unwrap()),
            ("cylinder", make_cylinder([1.0, 2.0, 3.0], 0.5, 5.0).unwrap()),
            ("cone", make_cone([1.0, 2.0, 3.0], 2.0, 1.0, 4.0).unwrap()),
            ("sphere", make_sphere([1.0, 2.0, 3.0], 2.0).unwrap()),
            ("torus", make_torus([1.0, 2.0, 3.0], 5.0, 1.0).unwrap()),
            ("drilled box", drilled_box()),
        ]
        .map(|(name, body)| (name, reread(&body)))
        .into()
    }

    /// `brep` moved by Solidcore itself.
    fn moved_by_solidcore(brep: &Brep, matrix: &[[f64; 4]; 4]) -> Brep {
        let (body, _) = open(brep).unwrap();
        body.transform(matrix).unwrap();
        record(&body).unwrap()
    }

    /// [`assert_same_shape`], the faces and vertices in the same order too.
    fn assert_same_body(name: &str, a: &Brep, b: &Brep, shift: [f64; 3]) {
        assert_same_shape(name, a, b, shift);
        assert!(face_kinds(a) == face_kinds(b), "{name}: the faces changed order");
        for (p, q) in a.vertices.iter().zip(&b.vertices) {
            assert!(apart(p.point, q.point, shift) < 1e-6, "{name}: vertex {:?} against {:?}", p.point, q.point);
        }
    }

    fn face_kinds(brep: &Brep) -> Vec<std::mem::Discriminant<r::Surface>> {
        brep.faces.iter().map(|f| std::mem::discriminant(f.parameters())).collect()
    }

    /// What the faces and edges are, sorted.
    fn kinds(brep: &Brep) -> Vec<String> {
        let name = |shape: String| shape.split([' ', '{']).next().unwrap_or_default().to_string();
        let faces = brep.faces.iter().map(|f| name(format!("{:?}", f.surface)));
        let mut kinds: Vec<String> = faces.chain(brep.edges.iter().map(|e| name(format!("{:?}", e.curve)))).collect();
        kinds.sort();
        kinds
    }

    /// How far `q` is from `p` moved by `shift`, along the axis where it is farthest.
    fn apart(p: [f64; 3], q: [f64; 3], shift: [f64; 3]) -> f64 {
        (0..3).map(|k| (p[k] + shift[k] - q[k]).abs()).fold(0.0, f64::max)
    }

    /// The same faces, edges and vertices, material and place, `b` lying `shift` from `a`.
    fn assert_same_shape(name: &str, a: &Brep, b: &Brep, shift: [f64; 3]) {
        let counts = |x: &Brep| (x.faces.len(), x.edges.len(), x.vertices.len());
        assert_eq!(counts(a), counts(b), "{name}");
        // A circle that comes back as a spline is not the same edge.
        assert_eq!(kinds(a), kinds(b), "{name}: a face or an edge changed kind");
        let (va, vb) = (volume(a).unwrap(), volume(b).unwrap());
        assert!((va - vb).abs() < 1e-6 * va.abs(), "{name}: volume {va} against {vb}");
        for p in &a.vertices {
            assert!(b.vertices.iter().any(|q| apart(p.point, q.point, shift) < 1e-6), "{name}: no vertex at {:?}", p.point);
        }
        let (ca, cb) = (mass_properties(a).unwrap().centroid, mass_properties(b).unwrap().centroid);
        assert!(apart(ca, cb, shift) < 1e-6, "{name}: centroid {ca:?} against {cb:?}");
    }

    fn rigid_moves() -> [(&'static str, [[f64; 4]; 4]); 3] {
        let (s, c) = 0.7_f64.sin_cos();
        [
            ("moved", affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.5, 2.25, 0.5])),
            ("turned", affine([c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0], [1.5, 2.25, 0.5])),
            ("tilted", affine([1.0, 0.0, 0.0], [0.0, c, s], [0.0, -s, c], [0.0; 3])),
        ]
    }

    #[test]
    fn a_rigid_move_gives_the_body_solidcore_gives() {
        for (name, body) in sample_bodies() {
            for (how, matrix) in rigid_moves() {
                let moved = transform(&body, &matrix).unwrap();
                assert_same_body(&format!("{name} {how}"), &moved_by_solidcore(&body, &matrix), &moved, [0.0; 3]);
                assert_same_body(&format!("{name} {how}, read back"), &moved, &reread(&moved), [0.0; 3]);
            }
        }
    }

    /// A cylinder read from a file took 5 s to move at survey coordinates: Solidcore proves its
    /// edges' tolerances again after every move.
    #[test]
    fn a_body_at_survey_coordinates_moves_at_once() {
        for (name, body) in sample_bodies() {
            let away = reread(&moved_far(&body));
            let matrix = rigid_moves()[0].1;
            let start = std::time::Instant::now();
            let moved = transform(&away, &matrix).unwrap();
            assert!(start.elapsed().as_secs_f64() < 1.0, "{name}: {:?}", start.elapsed());
            assert_same_body(name, &transform(&body, &matrix).unwrap(), &reread(&moved), FAR);
        }
    }

    /// Solidcore moves these itself: only a map rigid to rounding is moved here, for one a little
    /// off made square would move a body at survey coordinates by its distance times that little.
    #[test]
    fn a_map_that_is_not_rigid_is_left_to_solidcore() {
        let boxed = reread(&moved_far(&make_box([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]).unwrap()));
        let near = |k: f64| 1.0 + k * 1e-7;
        for (name, matrix) in [
            ("mirrored", affine([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [5.0, 0.0, 0.0])),
            ("doubled", affine([2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0], [0.0; 3])),
            ("stretched", affine([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 3.0], [0.0; 3])),
            ("all but rigid", affine([near(3.0), 0.0, 0.0], [0.0, near(3.0), 0.0], [0.0, 0.0, near(3.0)], [0.0; 3])),
        ] {
            assert_same_body(name, &moved_by_solidcore(&boxed, &matrix), &transform(&boxed, &matrix).unwrap(), [0.0; 3]);
        }
    }

    fn operand_pairs() -> Vec<(&'static str, Brep, Brep)> {
        let cylinder = |at, radius, height| make_cylinder(at, radius, height).unwrap();
        [
            ("cylinder and one within it", cylinder([0.0; 3], 0.3, 5.0), cylinder([0.1, 0.0, 1.0], 0.1, 6.0)),
            ("cylinders partly over each other", cylinder([0.05, 0.25, 0.5], 0.3, 5.0), cylinder([0.1, 0.0, 0.0], 0.1, 5.0)),
            ("boxes", make_box([0.0; 3], [4.0, 5.0, 6.0]).unwrap(), make_box([1.0, 1.0, 1.0], [2.0, 2.0, 9.0]).unwrap()),
            ("cone and cylinder", make_cone([0.0; 3], 2.0, 1.0, 4.0).unwrap(), cylinder([0.0, 0.0, 1.0], 0.5, 9.0)),
            ("sphere and box", make_sphere([0.0; 3], 2.0).unwrap(), make_box([0.0, -3.0, -3.0], [6.0, 6.0, 6.0]).unwrap()),
            ("drilled box and cylinder", drilled_box(), cylinder([3.0, 5.6, 0.0], 0.4, 20.0)),
        ]
        .map(|(name, a, b)| (name, reread(&a), reread(&b)))
        .into()
    }

    /// Two plain cylinders took 8 s to cut at survey coordinates, and two partly over each other
    /// were refused there.
    #[test]
    fn bodies_at_survey_coordinates_combine_as_they_do_near_the_origin() {
        for (name, a, b) in operand_pairs() {
            let (far_a, far_b) = (reread(&moved_far(&a)), reread(&moved_far(&b)));
            for op in [BooleanOp::Union, BooleanOp::Subtract, BooleanOp::Intersect] {
                let name = format!("{name}, {op:?}");
                let near = boolean(&a, &b, op).unwrap_or_else(|e| panic!("{name} near: {e:?}")).unwrap();
                let far = boolean(&far_a, &far_b, op).unwrap_or_else(|e| panic!("{name} far: {e:?}")).unwrap();
                assert_same_shape(&name, &near, &far, FAR);
                assert_same_shape(&format!("{name}, read back"), &reread(&near), &reread(&far), FAR);
            }
            let near = union_all(&[a, b]).unwrap();
            let far = union_all(&[far_a, far_b]).unwrap_or_else(|e| panic!("{name}, all: {e:?}"));
            assert_same_shape(&format!("{name}, all"), &near, &far, FAR);
        }
    }

    #[test]
    fn bodies_far_from_each_other_combine_where_they_are() {
        let boxed = make_box([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]).unwrap();
        let far = reread(&moved_far(&boxed));
        let near = reread(&boxed);
        for (first, second) in [(&near, &far), (&far, &near)] {
            let both = boolean(first, second, BooleanOp::Union).unwrap().unwrap();
            assert_eq!((both.faces.len(), both.edges.len()), (12, 24));
            assert!((volume(&both).unwrap() - 240.0).abs() < 1e-3, "{}", volume(&both).unwrap());
            let (low, high) = bounds(&both).unwrap();
            for (at, want) in low.iter().zip([1.0, 2.0, 3.0]).chain(high.iter().zip([500_005.0, 6_900_007.0, 49.0])) {
                assert!((at - want).abs() < 1e-6, "{low:?} {high:?}");
            }
            let left = boolean(first, second, BooleanOp::Subtract).unwrap().unwrap();
            assert_same_body("nothing cut", first, &left, [0.0; 3]);
            assert!(boolean(first, second, BooleanOp::Intersect).unwrap().is_none());
        }
    }

    #[test]
    fn a_scaled_or_reflected_body_keeps_its_material() {
        let cylinder = make_cylinder([1.0, 2.0, 3.0], 2.0, 5.0).unwrap();
        let before = volume(&cylinder).unwrap();
        let doubled = Placement { x_axis: [0.0, 2.0, 0.0], y_axis: [-2.0, 0.0, 0.0], z_axis: [0.0, 0.0, 2.0], origin: [5.0, 0.0, 0.0] };
        let after = volume(&placed(&cylinder, &doubled).unwrap()).unwrap();
        assert!((after - 8.0 * before).abs() < 1e-6 * after, "{before} {after}");
        let wedge = make_wedge([0.0; 3], 4.0, 2.0, 3.0).unwrap();
        let mirror = Placement { x_axis: [-1.0, 0.0, 0.0], y_axis: [0.0, 1.0, 0.0], z_axis: [0.0, 0.0, 1.0], origin: [0.0; 3] };
        let reflected = placed(&wedge, &mirror).unwrap();
        assert!((volume(&reflected).unwrap() - 12.0).abs() < 1e-6);
        let (low, _) = bounds(&reflected).unwrap();
        assert!((low[0] + 4.0).abs() < 1e-9, "{low:?}");
    }

    #[test]
    fn a_rim_picked_where_the_seam_ends_is_the_rim() {
        let cylinder = make_cylinder([0.0; 3], 10.0, 20.0).unwrap();
        for at in [[10.0, 0.0, 20.0], [0.0, 10.0, 20.0], [-10.0, 0.0, 20.0], [0.0, -10.0, 20.0]] {
            let edge = nearest_edge(&cylinder, at).unwrap();
            assert!(!is_seam(&cylinder, edge), "{at:?}");
            let rounded = volume(&fillet(&cylinder, &[edge], 2.0).unwrap()).unwrap();
            assert!(rounded < 2000.0 * std::f64::consts::PI - 1.0, "{at:?} {rounded}");
        }
        let seam = (0..cylinder.edges.len() as u32).find(|edge| is_seam(&cylinder, *edge)).unwrap();
        let ends = edge_points(&cylinder, seam, 2).unwrap();
        let middle = [ends[0][0], ends[0][1], 10.0];
        assert_eq!(nearest_edge(&cylinder, middle), Some(seam));
        assert_ne!(nearest_real_edge(&cylinder, middle).unwrap().0, seam);
    }

    #[test]
    fn a_mirrored_part_of_a_torus_keeps_its_side_of_the_cut() {
        let torus = make_torus([0.0; 3], 45.0, 4.0).unwrap();
        let mirror = affine([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]);
        for (origin, normal) in [
            ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]),
            ([7.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([0.0, 7.0, 0.0], [0.0, 1.0, 0.0]),
        ] {
            let (back, front) = slice(&torus, origin, normal).unwrap().unwrap();
            for part in [back, front] {
                let turned = transform(&part, &mirror).unwrap();
                let (before, after) = (volume(&part).unwrap(), volume(&turned).unwrap());
                assert!((before - after).abs() < 1e-5 * before, "{normal:?}: {before} became {after}");
                let ((low, high), (new_low, new_high)) = (bounds(&part).unwrap(), bounds(&turned).unwrap());
                let expected = ([-high[0], low[1], low[2]], [-low[0], high[1], high[2]]);
                for axis in 0..3 {
                    assert!((new_low[axis] - expected.0[axis]).abs() < 0.05, "{normal:?}: {new_low:?} {new_high:?}");
                    assert!((new_high[axis] - expected.1[axis]).abs() < 0.05, "{normal:?}: {new_low:?} {new_high:?}");
                }
                assert!(open(&turned).is_ok());
            }
        }
    }

    #[test]
    fn a_mirrored_rounded_cylinder_keeps_its_round() {
        let cylinder = make_cylinder([20.0, 0.0, 0.0], 10.0, 20.0).unwrap();
        let rims: Vec<u32> = (0..cylinder.edges.len() as u32)
            .filter(|&e| matches!(cylinder.edges[e as usize].curve, r::Curve::Circle { .. }))
            .collect();
        assert_eq!(rims.len(), 2);
        let mirror = affine([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]);
        for rim in rims {
            for radius in [0.1, 2.0] {
                let rounded = fillet(&cylinder, &[rim], radius).unwrap();
                let (before, after) = (volume(&rounded).unwrap(), volume(&transform(&rounded, &mirror).unwrap()).unwrap());
                assert!((before - after).abs() < 1e-5 * before, "edge {rim}, {radius}: {before} became {after}");
            }
        }
    }

    #[test]
    fn a_plane_that_misses_a_body_does_not_slice_it() {
        let cylinder = make_cylinder([300.0, 100.0, 0.0], 50.0, 252.0).unwrap();
        let across = std::f64::consts::FRAC_1_SQRT_2;
        // Well clear on either side, touching, and through the corner of the box round it.
        for (origin, normal) in [
            ([128.0, 0.0, 0.0], [-1.0, 0.0, 0.0]),
            ([128.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([900.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([250.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            ([252.0, 52.0, 0.0], [across, across, 0.0]),
        ] {
            assert!(slice(&cylinder, origin, normal).unwrap().is_none(), "{origin:?} {normal:?}");
        }
        let whole = volume(&cylinder).unwrap();
        let (back, front) = slice(&cylinder, [300.0, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap().unwrap();
        for half in [back, front] {
            assert!((volume(&half).unwrap() - 0.5 * whole).abs() < 1e-6 * whole);
        }
    }

    /// A 600 x 400 x 300 box with a 100 radius hole through it along z.
    fn block_with_hole() -> Brep {
        let block = make_box([0.0; 3], [600.0, 400.0, 300.0]).unwrap();
        let hole = make_cylinder([300.0, 200.0, -10.0], 100.0, 320.0).unwrap();
        boolean(&block, &hole, BooleanOp::Subtract).unwrap().unwrap()
    }

    #[test]
    fn a_cancelled_projection_ends_with_an_error() {
        let front = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        let part = [block_with_hole()];
        assert!(projected_view_cancellable(&part, front.0, front.1, front.2, &|| true).is_err());
        assert!(projected_view_cancellable(&part, front.0, front.1, front.2, &|| false).is_ok());
    }

    #[test]
    fn hidden_lines_are_the_same_on_one_thread_and_on_many() {
        use solidcore_ops::hlr;
        use solidcore_record::Vec3;
        // A strip 100 wide and 4 thick wound once round a 600 column, in flat facets.
        let steps = 48;
        let ring = |k: usize| {
            let turn = k as f64 / steps as f64;
            let (sin, cos) = (turn * std::f64::consts::TAU).sin_cos();
            [(300.0, -50.0), (300.0, 50.0), (296.0, 50.0), (296.0, -50.0)].map(|(r, w)| [r * cos, r * sin, 2600.0 * turn + w])
        };
        let vertices: Vec<[f64; 3]> = (0..=steps).flat_map(ring).collect();
        let mut faces = vec![vec![3, 2, 1, 0], (0..4).map(|j| steps * 4 + j).collect()];
        for k in 0..steps {
            for j in 0..4 {
                let (a, b) = (k * 4 + j, k * 4 + (j + 1) % 4);
                faces.extend([vec![a, b, b + 4], vec![a, b + 4, a + 4]]);
            }
        }
        let strip = faceted_solid(&vertices, &faces).unwrap();
        let v = |x, y, z| Vec3 { x, y, z };
        let opts = hlr::Options { threads: 4, ..hlr::Options::default() };
        let defs = [hlr::prepare(&strip, &opts).unwrap()];
        let scene = [hlr::Placement { body: 0, rotation: [v(1.0, 0.0, 0.0), v(0.0, 1.0, 0.0), v(0.0, 0.0, 1.0)], translation: v(0.0, 0.0, 0.0) }];
        let view = hlr::View::new(v(1.0, 1.0, -1.0), v(0.0, 0.0, 1.0)).unwrap();
        let one = hlr::hidden_lines(&defs, &scene, &view, &opts, &|| false).unwrap();
        let many = hlr::hidden_lines_on(&defs, &scene, &view, &opts, &|| false, &HlrWorkers).unwrap();
        assert!(one.lines.len() > 500);
        assert_eq!(format!("{:?}", one.lines), format!("{:?}", many.lines));
    }

    #[test]
    fn a_projected_view_splits_seen_and_hidden_edges() {
        let front = ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]);
        // A plain box seen square on: every edge at the back lies under one at the front.
        let plain = make_box([0.0; 3], [600.0, 400.0, 300.0]).unwrap();
        let view = projected_view(&[plain], front.0, front.1, front.2).unwrap();
        assert!(!view.visible.is_empty());
        assert!(view.hidden.is_empty(), "{:?}", view.hidden);
        // The hole shows only as hidden lines from the front: its two sides, x = 200 and 400.
        let view = projected_view(&[block_with_hole()], front.0, front.1, front.2).unwrap();
        let xs: Vec<f64> = view
            .hidden
            .iter()
            .filter_map(|(curve, [t0, t1])| Some((crate::geometry::point_on(curve, *t0)?, crate::geometry::point_on(curve, *t1)?)))
            .filter(|(a, b)| (a[0] - b[0]).abs() < 1e-6)
            .map(|(a, _)| a[0])
            .collect();
        assert!(xs.iter().any(|x| (x - 200.0).abs() < 1e-6) && xs.iter().any(|x| (x - 400.0).abs() < 1e-6), "{xs:?}");
        // FLATSHOT's lines are the visible part.
        let flat = flat_view(&[block_with_hole()], front.0, front.1, front.2).unwrap();
        assert_eq!(flat.len(), view.visible.len());
    }

    #[test]
    fn deleting_the_faces_of_a_feature_closes_the_solid() {
        let cube = make_box([0.0; 3], [20.0; 3]).unwrap();
        let cut = |tool: Brep| boolean(&cube, &tool, BooleanOp::Subtract).unwrap().unwrap();
        let at = |brep: &Brep, points: &[[f64; 3]]| -> Vec<u32> {
            points.iter().map(|p| face_at_point(brep, *p, 1e-3).unwrap()).collect()
        };
        let edge = nearest_edge(&cube, [20.0, 10.0, 20.0]).unwrap();
        let round = 17.0 + 3.0 * 0.5f64.sqrt();
        let rounded = fillet(&cube, &[edge], 3.0).unwrap();
        let through = cut(make_cylinder([10.0, 10.0, -1.0], 4.0, 30.0).unwrap());
        let blind = cut(make_cylinder([10.0, 10.0, 8.0], 4.0, 30.0).unwrap());
        let window = cut(make_box([5.0, 5.0, -1.0], [10.0, 10.0, 30.0]).unwrap());
        let stud = make_cylinder([10.0, 10.0, 20.0], 4.0, 5.0).unwrap();
        let boss = boolean(&cube, &stud, BooleanOp::Union).unwrap().unwrap();
        let sides = [[5.0, 10.0, 10.0], [15.0, 10.0, 10.0], [10.0, 5.0, 10.0], [10.0, 15.0, 10.0]];
        for (what, brep, points) in [
            ("round", &rounded, &[[round, 10.0, round]][..]),
            ("through hole", &through, &[[14.0, 10.0, 10.0]][..]),
            ("blind hole", &blind, &[[14.0, 10.0, 15.0], [10.0, 10.0, 8.0]][..]),
            ("square hole", &window, &sides[..]),
            ("boss", &boss, &[[14.0, 10.0, 22.0], [10.0, 10.0, 25.0]][..]),
        ] {
            let healed = delete_faces(brep, &at(brep, points)).unwrap_or_else(|| panic!("{what}"));
            assert!(is_solid(&healed), "{what}");
            assert!((volume(&healed).unwrap() - 8000.0).abs() < 1e-6, "{what}");
            assert_eq!(healed.faces.len(), 6, "{what}");
        }
        // Faces nothing can close over, alone or together.
        for (what, brep, points) in [
            ("top of a cube", &cube, &[[10.0, 10.0, 20.0]][..]),
            ("all sides", &cube, &[[0.0, 9.0, 9.0], [20.0, 9.0, 9.0], [9.0, 0.0, 9.0], [9.0, 20.0, 9.0]][..]),
            ("wall of a blind hole", &blind, &[[14.0, 10.0, 15.0]][..]),
            ("one side of a square hole", &window, &sides[..1]),
        ] {
            assert!(delete_faces(brep, &at(brep, points)).is_none(), "{what}");
        }
    }

    #[test]
    fn a_hole_seen_end_on_simplifies_to_circles() {
        let view = projected_view(&[block_with_hole()], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]).unwrap();
        let mut circles = 0;
        for (curve, interval) in &view.visible {
            let (simple, span) = simplified_span(curve, *interval);
            match &simple {
                r::Curve::Line { .. } => {}
                r::Curve::Circle { radius, .. } => {
                    assert!((radius - 100.0).abs() < 1e-6, "{radius}");
                    circles += 1;
                }
                other => panic!("not simplified: {other:?}"),
            }
            // The simple curve runs between the same ends as the piece it stands for.
            for (t, s) in [(interval[0], span[0]), (interval[1], span[1])] {
                let a = crate::geometry::point_on(curve, t).unwrap();
                let b = crate::geometry::point_on(&simple, s).unwrap();
                assert!(crate::geometry::length(crate::geometry::sub(a, b)) < 1e-6, "{a:?} {b:?}");
            }
        }
        assert!(circles > 0);
    }
}

/// `brep` cut by the plane through `origin` across unit `normal` (reaching `reach` each way of
/// `origin`): the part behind the plane, then the part in front; `None` when the plane misses or
/// a side is empty.
pub fn split_by_plane(brep: &Brep, origin: [f64; 3], normal: [f64; 3], reach: f64) -> Result<Option<(Brep, Brep)>, Error> {
    let x = crate::geometry::unit(cross(normal, if normal[0].abs() < 0.8 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] })).ok_or(Error::Argument)?;
    let f = crate::geometry::frame(origin, x, normal).ok_or(Error::Argument)?;
    let tool = solidcore_ops::split::Tool {
        surface: r::Surface::Plane { origin: f.origin, u_axis: f.x_axis, v_axis: f.y_axis },
        domain: [[-reach, reach], [-reach, reach]],
    };
    let (body, _) = open(brep)?;
    match solidcore_ops::split::split_body(&body, &tool)? {
        Some((back, front)) => {
            let (back, front) = (record(&back)?, record(&front)?);
            // Solidcore leaves both parts the whole body when the plane misses it. The parts of
            // a body really cut lie on opposite sides of the plane, so they are never the same.
            Ok((back != front).then_some((back, front)))
        }
        None => Ok(None),
    }
}

/// Runs an operation that edits Solidcore's working body in place, and records the result.
fn edited(brep: &Brep, f: impl FnOnce(&Body, &Order) -> Result<(), Error>) -> Result<Brep, Error> {
    let (body, order) = open(brep)?;
    f(&body, &order)?;
    record(&body)
}

fn indices(list: &[u32]) -> Vec<usize> {
    list.iter().map(|i| *i as usize).collect()
}

/// `edges` rounded at `radius` by Solidcore's rolling ball, their corners filled.
pub fn fillet(brep: &Brep, edges: &[u32], radius: f64) -> Result<Brep, Error> {
    fillet_with(brep, edges, &[radius], &[])
}

/// `edges` rounded at `radii` (one for all, or one per edge), the rounds stopping `distance`
/// back from each `(vertex, distance)` corner in `setbacks`.
pub fn fillet_with(brep: &Brep, edges: &[u32], radii: &[f64], setbacks: &[(u32, f64)]) -> Result<Brep, Error> {
    use solidcore_ops::blend::{blend_ordered, Blend, BlendOptions, Corners, SetBack};
    let setbacks: Vec<SetBack> = setbacks.iter().map(|(vertex, distance)| SetBack { vertex: *vertex as usize, distance: *distance }).collect();
    edited(brep, |body, order| {
        blend_ordered(body, order, Blend::Round, &indices(edges), radii, &setbacks, Corners::Filled, BlendOptions::default()).map(|_| ())
    })
}

/// `edges` chamfered `base` back along `base_face` and `other` along each edge's other face.
pub fn chamfer(brep: &Brep, edges: &[u32], base_face: u32, base: f64, other: f64) -> Result<Brep, Error> {
    use solidcore_ops::blend::{chamfer_sides_ordered, ChamferSecond};
    edited(brep, |body, order| {
        let along = vec![base_face as usize; edges.len()];
        chamfer_sides_ordered(body, order, &indices(edges), &along, base, ChamferSecond::Distance(other)).map(|_| ())
    })
}

/// `brep` hollowed into a wall `thickness` thick (negative: inward), opened at `open`.
pub fn shell(brep: &Brep, open_faces: &[u32], thickness: f64) -> Result<Brep, Error> {
    edited(brep, |body, order| solidcore_ops::offset::shell(body, order, &indices(open_faces), thickness))
}

/// A sheet thickened by `distance` along its faces' normals into a solid.
pub fn thicken(brep: &Brep, distance: f64) -> Result<Brep, Error> {
    edited(brep, |body, _| solidcore_ops::offset::thicken(body, distance, false))
}

/// `faces` moved `distance` along their outward normals, their neighbours following.
pub fn offset_faces(brep: &Brep, faces: &[u32], distance: f64) -> Result<Brep, Error> {
    edited(brep, |body, order| solidcore_ops::offset::offset_faces(body, order, &indices(faces), distance))
}

/// `faces` drafted `angle` about the neutral plane through `base` across `neutral`, pulled
/// along `pull`.
pub fn draft(brep: &Brep, faces: &[u32], base: [f64; 3], neutral: [f64; 3], pull: [f64; 3], angle: f64) -> Result<Brep, Error> {
    edited(brep, |body, order| solidcore_ops::offset::draft(body, order, &indices(faces), base, neutral, pull, angle))
}

/// `face` turned `angle` about `axis` through `origin`, then moved by `translate`; the other
/// faces stay on their surfaces and extend or trim to meet it. Any face, planar or curved.
pub fn transform_face(brep: &Brep, face: u32, translate: [f64; 3], origin: [f64; 3], axis: [f64; 3], angle: f64) -> Result<Brep, Error> {
    edited(brep, |body, order| {
        solidcore_ops::offset::transform_face(body, order, face as usize, translate, origin, axis, angle).map(|_| ())
    })
}

/// Where the plane through `point` square to `normal` cuts `brep`'s faces: exact curves over
/// their intervals, a spline that runs on a circle or an ellipse given as that conic.
pub fn plane_section(brep: &Brep, point: [f64; 3], normal: [f64; 3]) -> Result<Vec<(r::Curve, [f64; 2])>, Error> {
    let (body, order) = open(brep)?;
    let mut out = Vec::new();
    for face in 0..brep.faces.len() {
        let curves = match solidcore_ops::sweep::face_section(&body, &order, face, point, normal, 1e-6) {
            Ok(curves) => curves,
            Err(Error::Empty) => continue,
            Err(error) => return Err(error),
        };
        for (curve, interval) in curves {
            let curve = match curve {
                solidcore_ops::sweep::Curve::Line { start, end } => r::Curve::Line { start, end },
                solidcore_ops::sweep::Curve::Nurbs { points, knots, .. } if points.iter().all(|p| p[3] == 1.0) => {
                    r::Curve::Spline { knots, points: points.iter().map(|p| [p[0], p[1], p[2]]).collect() }
                }
                solidcore_ops::sweep::Curve::Nurbs { points, knots, .. } => {
                    r::Curve::RationalSpline { knots, homogeneous: points.iter().map(|p| [p[0] * p[3], p[1] * p[3], p[2] * p[3], p[3]]).collect() }
                }
                solidcore_ops::sweep::Curve::Arc { center, axis, reference, radius, start, end } => {
                    let y = [axis[1] * reference[2] - axis[2] * reference[1], axis[2] * reference[0] - axis[0] * reference[2], axis[0] * reference[1] - axis[1] * reference[0]];
                    out.push((r::Curve::Circle { frame: r::Frame { origin: center, x_axis: reference, y_axis: y }, radius }, [start, end]));
                    continue;
                }
            };
            out.push(straight_span(&curve, interval).or_else(|| conic_span(&curve, interval)).unwrap_or((curve, interval)));
        }
    }
    Ok(out)
}

/// A spline over `interval` whose points all lie on the chord between its ends, as that line.
fn straight_span(spline: &r::Curve, interval: [f64; 2]) -> Option<(r::Curve, [f64; 2])> {
    let points = points_on(spline, interval, 16)?;
    let (start, end) = (*points.first()?, *points.last()?);
    let chord = crate::geometry::sub(end, start);
    let length = dot(chord, chord).sqrt();
    let off = |p: [f64; 3]| {
        let c = cross(crate::geometry::sub(p, start), chord);
        dot(c, c).sqrt() / length
    };
    (length > 0.0 && points.iter().all(|p| off(*p) <= 1e-9 * length.max(1.0))).then_some((r::Curve::Line { start, end }, [0.0, 1.0]))
}

/// A spline over `interval` that runs on a circle or an ellipse as that conic over the span of
/// its own angle parameter.
fn conic_span(spline: &r::Curve, interval: [f64; 2]) -> Option<(r::Curve, [f64; 2])> {
    let conic = crate::geometry::conic_of(spline, interval)?;
    let (frame, radii) = match &conic {
        r::Curve::Circle { frame, radius } => (frame, [*radius; 2]),
        r::Curve::Ellipse { frame, radii } => (frame, *radii),
        _ => return None,
    };
    let angle = |t: f64| -> Option<f64> {
        let offset = crate::geometry::sub(crate::geometry::point_on(spline, t)?, frame.origin);
        let (x, y) = (dot(offset, frame.x_axis) / dot(frame.x_axis, frame.x_axis).sqrt(), dot(offset, frame.y_axis) / dot(frame.y_axis, frame.y_axis).sqrt());
        Some((y / radii[1]).atan2(x / radii[0]).rem_euclid(std::f64::consts::TAU))
    };
    let start = angle(interval[0])?;
    let mut end = angle(interval[1])?;
    if end <= start + 1e-9 {
        end += std::f64::consts::TAU;
    }
    Some((conic, [start, end]))
}

/// Whether every point of `samples` lies on the conic of `frame` and `radii` within the angle
/// span `span`, the angles rising along the samples.
fn on_conic(frame: &r::Frame, radii: [f64; 2], span: [f64; 2], samples: &[[f64; 3]], near: &dyn Fn([f64; 3], [f64; 3]) -> bool) -> bool {
    let (ux, uy) = (dot(frame.x_axis, frame.x_axis).sqrt(), dot(frame.y_axis, frame.y_axis).sqrt());
    if ux < 1e-300 || uy < 1e-300 || radii[0] <= 0.0 || radii[1] <= 0.0 {
        return false;
    }
    let mut last = span[0] - 1e-9;
    for p in samples {
        let offset = crate::geometry::sub(*p, frame.origin);
        let (x, y) = (dot(offset, frame.x_axis) / ux, dot(offset, frame.y_axis) / uy);
        let mut angle = (y / radii[1]).atan2(x / radii[0]);
        // The angle in the span's turn, at or after the previous sample's.
        while angle < last - 1e-7 {
            angle += std::f64::consts::TAU;
        }
        if angle > span[1] + 1e-7 {
            return false;
        }
        let Some(q) = crate::geometry::point_on(&r::Curve::Ellipse { frame: frame.clone(), radii }, angle) else {
            return false;
        };
        if !near(q, *p) {
            return false;
        }
        last = angle;
    }
    true
}

/// `curve` over `interval` as the simplest curve that runs exactly where it runs: a line for a
/// straight spline, a circle or an ellipse for a spline on a conic, else the curve itself. A
/// conic is taken only when it passes through the curve's ends and middle (so it never stands
/// for the other part of the conic).
pub fn simplified_span(curve: &r::Curve, interval: [f64; 2]) -> (r::Curve, [f64; 2]) {
    if !matches!(curve, r::Curve::Spline { .. } | r::Curve::RationalSpline { .. }) {
        return (curve.clone(), interval);
    }
    let Some(samples) = points_on(curve, interval, 8) else {
        return (curve.clone(), interval);
    };
    let size = samples.iter().flat_map(|p| p.iter()).fold(1.0f64, |m, v| m.max(v.abs()));
    let tolerance = 1e-9 * size;
    let near = |a: [f64; 3], b: [f64; 3]| crate::geometry::length(crate::geometry::sub(a, b)) <= tolerance;
    // The candidate has the curve's ends, in order, and every sample of the curve lies on it
    // within its span.
    let same = |candidate: &(r::Curve, [f64; 2])| -> bool {
        let (shape, [t0, t1]) = candidate;
        let (Some(a), Some(b)) = (crate::geometry::point_on(shape, *t0), crate::geometry::point_on(shape, *t1)) else {
            return false;
        };
        if !near(a, samples[0]) || !near(b, *samples.last().unwrap()) {
            return false;
        }
        match shape {
            r::Curve::Line { .. } => true,
            r::Curve::Circle { frame, radius } => on_conic(frame, [*radius; 2], [*t0, *t1], &samples, &near),
            r::Curve::Ellipse { frame, radii } => on_conic(frame, *radii, [*t0, *t1], &samples, &near),
            _ => false,
        }
    };
    if let Some(line) = straight_span(curve, interval) {
        if same(&line) {
            return line;
        }
    }
    if let Some((conic, [start, end])) = conic_span(curve, interval) {
        let candidate = (conic.clone(), [start, end]);
        if same(&candidate) {
            return candidate;
        }
        // The conic's frame turns the other way: the same arc, with y reversed.
        let flipped = match conic {
            r::Curve::Circle { frame, radius } => r::Curve::Circle { frame: r::Frame { y_axis: scale(frame.y_axis, -1.0), ..frame }, radius },
            r::Curve::Ellipse { frame, radii } => r::Curve::Ellipse { frame: r::Frame { y_axis: scale(frame.y_axis, -1.0), ..frame }, radii },
            other => other,
        };
        // The curve runs clockwise from `start` to `end`: with y reversed the angles change
        // sign and it runs counter-clockwise from -start over the same sweep.
        let tau = std::f64::consts::TAU;
        let mut sweep = (start - end.rem_euclid(tau)).rem_euclid(tau);
        if sweep < 1e-12 {
            sweep = tau;
        }
        let a = (-start).rem_euclid(tau);
        let candidate = (flipped, [a, a + sweep]);
        if same(&candidate) {
            return candidate;
        }
    }
    (curve.clone(), interval)
}

/// The edges and silhouettes of `breps` seen along `sight`, hidden ones left out, drawn flat on
/// screen axes `x` and `y` (z = 0): lines, arcs and splines over their intervals.
pub fn flat_view(breps: &[Brep], x: [f64; 3], y: [f64; 3], sight: [f64; 3]) -> Result<Vec<(r::Curve, [f64; 2])>, String> {
    Ok(projected_view(breps, x, y, sight)?.visible)
}

/// A hidden-line projection of bodies: the curves seen and the curves behind a face, flat on
/// the screen axes (z = 0).
#[derive(Clone, Debug, Default)]
pub struct ProjectedView {
    /// Seen (and undecided) pieces: what FLATSHOT draws.
    pub visible: Vec<(r::Curve, [f64; 2])>,
    /// Pieces behind a face and not lying on a seen piece.
    pub hidden: Vec<(r::Curve, [f64; 2])>,
}

/// The threads the hidden-line kernel shares its visibility rays between: a faceted body of
/// thousands of faces casts hundreds of thousands. The drawing is the same on any number.
struct HlrWorkers;

impl solidcore_ops::hlr::Workers for HlrWorkers {
    #[cfg(not(target_arch = "wasm32"))]
    fn run(&self, count: usize, work: &(dyn Fn() + Sync)) -> bool {
        std::thread::scope(|scope| {
            let started: Vec<_> = (0..count)
                .filter_map(|_| std::thread::Builder::new().name("ocs-hidden-lines".into()).spawn_scoped(scope, work).ok())
                .collect();
            let ran = !started.is_empty();
            // Joined here, so a panic in one is caught and not passed on: the kernel sees its
            // missing results and fails the drawing.
            for thread in started {
                let _ = thread.join();
            }
            ran
        })
    }

    /// The browser starts no threads: the kernel does the work on the calling one.
    #[cfg(target_arch = "wasm32")]
    fn run(&self, _count: usize, _work: &(dyn Fn() + Sync)) -> bool {
        false
    }
}

/// The edges and silhouettes of `breps` seen along `sight`, split into the visible and the
/// hidden pieces, drawn flat on screen axes `x` and `y` (z = 0). A hidden piece that lies on a
/// visible one is left out (hidden lines never show through visible ones).
pub fn projected_view(breps: &[Brep], x: [f64; 3], y: [f64; 3], sight: [f64; 3]) -> Result<ProjectedView, String> {
    projected_view_cancellable(breps, x, y, sight, &|| false)
}

/// [`projected_view`], polling `cancel` while it works; when that returns true the call ends
/// with an error.
pub fn projected_view_cancellable(breps: &[Brep], x: [f64; 3], y: [f64; 3], sight: [f64; 3], cancel: &(dyn Fn() -> bool + Sync)) -> Result<ProjectedView, String> {
    use solidcore_ops::hlr;
    use solidcore_record::{Seg2, Vec3};
    let v = |a: [f64; 3]| Vec3 { x: a[0], y: a[1], z: a[2] };
    let opts = hlr::Options::default();
    let defs = breps.iter().map(|brep| hlr::prepare_cancellable(brep, &opts, cancel)).collect::<Result<Vec<_>, _>>().map_err(|e| format!("{e:?}"))?;
    let scene: Vec<hlr::Placement> = (0..defs.len())
        .map(|body| hlr::Placement { body, rotation: [v([1.0, 0.0, 0.0]), v([0.0, 1.0, 0.0]), v([0.0, 0.0, 1.0])], translation: v([0.0; 3]) })
        .collect();
    let view = hlr::View { x: v(x), y: v(y), d: v(sight) };
    let drawing = hlr::hidden_lines_on(&defs, &scene, &view, &opts, cancel, &HlrWorkers).map_err(|e| format!("{e:?}"))?;
    let flat = |p: solidcore_record::Vec2| [p.x, p.y, 0.0];
    let ends = |n: usize| [vec![0.0; n + 1], vec![1.0; n + 1]].concat();
    let mut out = ProjectedView::default();
    for piece in drawing.lines.iter().flat_map(|line| &line.pieces) {
        if piece.covered {
            continue;
        }
        let target = if piece.visibility == hlr::Visibility::Hidden { &mut out.hidden } else { &mut out.visible };
        for segment in &piece.geometry {
            // A piece cut down to a point draws nothing.
            match *segment {
                Seg2::Line { a, b } if (a.x - b.x).hypot(a.y - b.y) <= 1e-9 => continue,
                Seg2::Arc { radius, sweep, .. } if (radius * sweep).abs() <= 1e-9 => continue,
                _ => {}
            }
            target.push(match *segment {
                Seg2::Line { a, b } => (r::Curve::Line { start: flat(a), end: flat(b) }, [0.0, 1.0]),
                Seg2::Arc { center, radius, start, sweep } => (
                    r::Curve::Circle { frame: r::Frame { origin: flat(center), x_axis: [1.0, 0.0, 0.0], y_axis: [0.0, 1.0, 0.0] }, radius },
                    if sweep >= 0.0 { [start, start + sweep] } else { [start + sweep, start] },
                ),
                Seg2::Cubic { p0, p1, p2, p3 } => (r::Curve::Spline { knots: ends(3), points: vec![flat(p0), flat(p1), flat(p2), flat(p3)] }, [0.0, 1.0]),
                Seg2::Conic { a, apex, b, w } => {
                    let [ax, ay, _] = flat(apex);
                    (r::Curve::RationalSpline { knots: ends(2), homogeneous: vec![[a.x, a.y, 0.0, 1.0], [ax * w, ay * w, 0.0, w], [b.x, b.y, 0.0, 1.0]] }, [0.0, 1.0])
                }
                Seg2::Bezier { n, p } => (r::Curve::Spline { knots: ends(n as usize), points: p[..=n as usize].iter().map(|q| flat(*q)).collect() }, [0.0, 1.0]),
            });
        }
    }
    Ok(out)
}

/// Whether `a` and `b` share material or come within `tolerance` of each other; `None` where
/// Solidcore cannot decide.
pub fn meets(a: &Brep, b: &Brep, tolerance: f64) -> Option<bool> {
    let ((a, _), (b, _)) = (open(a).ok()?, open(b).ok()?);
    a.meets(&b, tolerance).ok()
}

/// `faces` taken out of `brep`, which is left open there.
pub fn remove_faces(brep: &Brep, faces: &[u32]) -> Result<Brep, Error> {
    let (body, order) = open(brep)?;
    record(&solidcore_ops::trim::remove_faces(&body, &order, &indices(faces))?)
}

/// The solid `brep` without the feature its `faces` make (a round, a bevel, a hole, a pocket,
/// a boss), the faces around it carried on over its place. `None` where they cannot close the
/// solid again, as for a side of a box.
pub fn delete_faces(brep: &Brep, faces: &[u32]) -> Option<Brep> {
    use solidcore_ops::{blend, trim};
    let (body, order) = open(brep).ok()?;
    let picked = indices(faces);
    let closed = |out: Brep| {
        let sound = is_solid(&out) && check(&out).is_empty() && volume(&out).is_ok_and(|v| v > 0.0);
        sound.then_some(out)
    };
    let healed = |out: Result<Option<(Body, solidcore_ops::history::History)>, Error>| {
        out.ok().flatten().and_then(|(body, _)| record(&body).ok()).and_then(closed)
    };
    blend::delete_fillet_chain(&body, &order, &picked)
        .ok()
        .flatten()
        .and_then(|out| closed(out.record))
        .or_else(|| healed(trim::remove_extending_neighbours(&body, &order, &picked)))
        .or_else(|| healed(trim::remove_ring_groove(&body, &order, &picked)))
        .or_else(|| healed(trim::remove_feature_with_crossing_patches(&body, &order, &picked)))
        .or_else(|| fill_flat_rims(brep, faces).and_then(closed))
}

/// `brep` without `faces`, which meet the rest of it only at holes in flat faces: the holes are
/// filled. That is a hole through the solid, whatever its walls are.
fn fill_flat_rims(brep: &Brep, faces: &[u32]) -> Option<Brep> {
    let gone = |face: u32| faces.contains(&face);
    let mut open_edges: std::collections::HashSet<u32> = (0..brep.edges.len() as u32)
        .filter(|&edge| {
            let uses = &brep.edges[edge as usize].uses;
            uses.iter().any(|u| gone(u.face)) && uses.iter().any(|u| !gone(u.face))
        })
        .collect();
    let mut parts = vec![remove_faces(brep, faces).ok()?];
    for (at, face) in brep.faces.iter().enumerate().filter(|(at, _)| !gone(*at as u32)) {
        for hole in face.loops.iter().skip(1) {
            let r::Loop::Edges { edges } = hole else { continue };
            if edges.is_empty() || !edges.iter().all(|e| open_edges.contains(&e.edge)) {
                continue;
            }
            let plane = planar_face_profile(brep, at as u32)?.plane;
            let rim = edges
                .iter()
                .map(|e| edge_on_plane(&plane, &brep.edges[e.edge as usize]))
                .collect::<Option<Vec<_>>>()?;
            for edge in edges {
                open_edges.remove(&edge.edge);
            }
            parts.push(planar_region(plane, &[rim])?);
        }
    }
    if parts.len() == 1 || !open_edges.is_empty() {
        return None;
    }
    let filled = sewn(&parts.iter().collect::<Vec<_>>(), brep.tolerance).ok()?;
    // The fillings become part of the faces around them, unless that would also merge faces
    // that were apart before.
    let merges = clean(brep).map_or(true, |merged| merged.faces.len() != brep.faces.len());
    if merges {
        return Some(filled);
    }
    clean(&filled).ok().or(Some(filled))
}

/// The solid `brep` cut by the sheet `cutter` into the part behind its face `face`'s normal
/// and the part in front.
pub fn split_by_sheet(brep: &Brep, cutter: &Brep, face: u32) -> Result<Option<(Brep, Brep)>, Error> {
    let (body, _) = open(brep)?;
    let (sheet, order) = open(cutter)?;
    match solidcore_ops::split::split_body_by_sheet(&body, &sheet, &order, face as usize)? {
        Some((back, front)) => Ok(Some((record(&back)?, record(&front)?))),
        None => Ok(None),
    }
}

/// `tool` imprinted on `brep`: its faces split where `tool` meets them; whether it did.
pub fn imprint(brep: &Brep, tool: &Brep) -> Result<(Brep, bool), Error> {
    let (body, _) = open(brep)?;
    let (tool, _) = open(tool)?;
    let (body, changed) = solidcore_ops::boolean::imprint(body, tool)?;
    Ok((record(&body)?, changed))
}

/// The solids of `brep`, each its own record.
pub fn separated(brep: &Brep) -> Vec<Brep> {
    let material: Vec<usize> = brep
        .regions
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, region)| !region.void)
        .map(|(i, _)| i)
        .collect();
    if material.len() <= 1 {
        return vec![brep.clone()];
    }
    material
        .into_iter()
        .filter_map(|region| {
            let faces: Vec<u32> = brep.regions[region]
                .shells
                .iter()
                .filter_map(|s| match brep.shells.get(*s as usize) {
                    Some(r::Shell::Faces { faces, .. }) => Some(faces.iter().map(|f| f.face).collect::<Vec<_>>()),
                    _ => None,
                })
                .flatten()
                .collect();
            face_sheet(brep, &faces).and_then(|sheet| sewn(&[&sheet], brep.tolerance.max(1e-6)).ok())
        })
        .collect()
}

/// `faces` of `brep` as a sheet of their own, each on the side it had.
pub fn face_sheet(brep: &Brep, faces: &[u32]) -> Option<Brep> {
    let mut sheet = crate::display::subset(brep, faces)?;
    let sides = face_sides(brep);
    if let Some(r::Shell::Faces { faces: used, .. }) = sheet.shells.first_mut() {
        for (used, original) in used.iter_mut().zip(faces) {
            used.forward = *sides.get(*original as usize)?;
        }
    }
    // The subset's edge uses still name the faces they had: the assembler makes them again.
    crate::geometry::reassembled(&sheet, &crate::geometry::IDENTITY)
}

/// Sheets sewn along their shared edges into one body (a solid where they close).
pub fn sewn(breps: &[&Brep], tolerance: f64) -> Result<Brep, Error> {
    let bodies: Vec<Body> = breps.iter().map(|b| open(b).map(|(body, _)| body)).collect::<Result<_, _>>()?;
    let refs: Vec<&Body> = bodies.iter().collect();
    let sewn = solidcore_ops::stitch::sew(&refs, tolerance)?;
    record(&sewn.body)
}

/// An edge of a planar face as a 2D curve in `plane`: a line, an arc, or its NURBS form put in
/// the plane, cut to the edge.
pub fn edge_on_plane(plane: &Plane, edge: &r::Edge) -> Option<Curve> {
    let project = |p: [f64; 3]| plane.project(p);
    let at = |t: f64| crate::geometry::point_on(edge.parameters(), t);
    let [a, b] = edge.interval;
    match &edge.curve {
        r::Curve::Line { .. } => Some(Curve::Line(Line { start: project(at(a)?)?, end: project(at(b)?)? })),
        r::Curve::Circle { frame, radius } if plane.is_orthonormal() => {
            let centre = project(frame.origin)?;
            let angle = |p: [f64; 2]| (p[1] - centre[1]).atan2(p[0] - centre[0]);
            let (start, middle, end) = (project(at(a)?)?, project(at(0.5 * (a + b))?)?, project(at(b)?)?);
            let (s, m, e) = (angle(start), angle(middle), angle(end));
            let ccw = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
            let closed = (start[0] - end[0]).hypot(start[1] - end[1]) <= 1e-9 * radius.max(1.0);
            let scale = Vec3::from(plane.x_axis).length();
            let radius = radius / scale;
            Some(if closed {
                Curve::Circle(Circle { centre, radius })
            } else if ccw(s, m) < ccw(s, e) {
                Curve::Arc(Arc { centre, radius, start_angle: s, end_angle: s + ccw(s, e) })
            } else {
                Curve::Arc(Arc { centre, radius, start_angle: e, end_angle: e + ccw(e, s) })
            })
        }
        r::Curve::Ellipse { frame, radii } if plane.is_orthonormal() => {
            let centre = project(frame.origin)?;
            let tip = project(crate::geometry::add(frame.origin, scale(frame.x_axis, radii[0])))?;
            let major = [tip[0] - centre[0], tip[1] - centre[1]];
            let length = major[0].hypot(major[1]);
            let major = [major[0] / length, major[1] / length];
            let minor = [-major[1], major[0]];
            let scale_2d = Vec3::from(plane.x_axis).length();
            let ellipse = Ellipse { centre, major_radius: radii[0] / scale_2d, minor_radius: radii[1] / scale_2d, major_axis: major };
            let parameter = |p: [f64; 2]| {
                let d = [p[0] - centre[0], p[1] - centre[1]];
                ((d[0] * minor[0] + d[1] * minor[1]) / ellipse.minor_radius).atan2((d[0] * major[0] + d[1] * major[1]) / ellipse.major_radius)
            };
            let (start, middle, end) = (project(at(a)?)?, project(at(0.5 * (a + b))?)?, project(at(b)?)?);
            let (s, m, e) = (parameter(start), parameter(middle), parameter(end));
            let ccw = |from: f64, to: f64| (to - from).rem_euclid(std::f64::consts::TAU);
            let closed = (start[0] - end[0]).hypot(start[1] - end[1]) <= 1e-9 * radii[0].max(1.0);
            Some(Curve::Ellipse(if closed {
                EllipseArc::full(ellipse)
            } else if ccw(s, m) < ccw(s, e) {
                EllipseArc { ellipse, start_parameter: s, end_parameter: s + ccw(s, e) }
            } else {
                EllipseArc { ellipse, start_parameter: e, end_parameter: e + ccw(e, s) }
            }))
        }
        _ => {
            let (degree, points, weights, knots) = match edge.parameters() {
                r::Curve::Spline { knots, points } => (knots.len() - points.len() - 1, points.clone(), vec![1.0; points.len()], knots.clone()),
                r::Curve::RationalSpline { knots, homogeneous } => (
                    knots.len() - homogeneous.len() - 1,
                    homogeneous.iter().map(|h| [h[0] / h[3], h[1] / h[3], h[2] / h[3]]).collect(),
                    homogeneous.iter().map(|h| h[3]).collect(),
                    knots.clone(),
                ),
                _ => return None,
            };
            let flat = points.iter().map(|p| project(*p)).collect::<Option<Vec<_>>>()?;
            let (low, high) = (knots[degree], knots[knots.len() - degree - 1]);
            let curve = NurbsCurve::new(degree, flat, knots, Some(weights))?;
            let (from, to) = ((a - low) / (high - low), (b - low) / (high - low));
            let whole = from <= 1e-12 && to >= 1.0 - 1e-12;
            Some(Curve::Nurbs(if whole { curve } else { curve.trimmed(from, to)? }))
        }
    }
}


/// A planar face's plane, and its loops as 2D curves in it.
#[derive(Debug, Clone)]
pub struct PlanarFaceProfile {
    pub plane: Plane,
    /// The first loop encloses the face; the others cut holes.
    pub loops: Vec<Vec<Curve>>,
    /// The face's unit outward normal.
    pub outward: [f64; 3],
}

/// A planar face's profile; `None` for a face on another surface.
pub fn planar_face_profile(brep: &Brep, face: u32) -> Option<PlanarFaceProfile> {
    let node = brep.faces.get(face as usize)?;
    let (origin, normal) = face_plane(brep, face)?;
    let (u, _) = match node.parameters() {
        r::Surface::Plane { u_axis, v_axis, .. } => (*u_axis, *v_axis),
        r::Surface::PlaneThrough { origin: o, u_point, .. } => (crate::geometry::sub(*u_point, *o), [0.0; 3]),
        _ => return None,
    };
    let f = crate::geometry::frame(origin, u, normal)?;
    let plane = Plane::from_axes(f.origin, f.x_axis, f.y_axis);
    let wires = node
        .loops
        .iter()
        .filter_map(|ring| match ring {
            r::Loop::Edges { edges } => Some(edges),
            r::Loop::Vertex { .. } => None,
        })
        .map(|uses| uses.iter().map(|u| edge_on_plane(&plane, brep.edges.get(u.edge as usize)?)).collect::<Option<Vec<_>>>())
        .collect::<Option<Vec<_>>>()?;
    Some(PlanarFaceProfile { plane, loops: wires, outward: normal })
}

/// A planar sheet bounded by `loops` in `plane` (the first the outer, the rest holes).
pub fn planar_region(plane: Plane, loops: &[Vec<Curve>]) -> Option<Brep> {
    let wires = crate::sweep::profile_loops(&plane, loops)?;
    let curves: Vec<solidcore_ops::sweep::Curve> = wires.into_iter().flat_map(|(curves, _)| curves).collect();
    record(&solidcore_ops::sweep::planar_faces(&curves).ok()?).ok()
}

/// What two planar regions share.
pub enum PlanarIntersection {
    Area(Brep),
    Touching,
    Disjoint,
}

/// Planar regions combined, two at a time.
pub fn region_boolean(a: &Brep, b: &Brep, op: BooleanOp) -> Result<Option<Brep>, Error> {
    let (a, _) = open(a)?;
    let (b, _) = open(b)?;
    solidcore_ops::boolean::boolean2d(a, b, op)?.map(|body| record(&body)).transpose()
}

/// Coplanar regions united.
pub fn union_regions(bodies: &[Brep]) -> Result<Brep, Error> {
    let mut iter = bodies.iter();
    let mut out = iter.next().ok_or(Error::Empty)?.clone();
    for next in iter {
        out = region_boolean(&out, next, BooleanOp::Union)?.ok_or(Error::Empty)?;
    }
    Ok(out)
}

/// Coplanar regions less `cutters`.
pub fn subtract_regions(bases: &[Brep], cutters: &[Brep]) -> Result<Brep, Error> {
    let mut out = union_regions(bases)?;
    for cutter in cutters {
        out = region_boolean(&out, cutter, BooleanOp::Subtract)?.ok_or(Error::Empty)?;
    }
    Ok(out)
}

/// What coplanar regions all share.
pub fn intersect_regions(bodies: &[Brep]) -> Result<PlanarIntersection, Error> {
    let mut iter = bodies.iter();
    let mut out = iter.next().ok_or(Error::Empty)?.clone();
    for next in iter {
        match region_boolean(&out, next, BooleanOp::Intersect)? {
            Some(shared) => out = shared,
            None => return Ok(PlanarIntersection::Disjoint),
        }
    }
    Ok(PlanarIntersection::Area(out))
}

/// Solids united into one.
pub fn union_all(bodies: &[Brep]) -> Result<Brep, Error> {
    let near = combined_near_origin(&bodies.iter().collect::<Vec<_>>(), |near| union_in_place(near).map(Some));
    match near {
        Some(Ok(Some(body))) => Ok(body),
        _ => union_in_place(bodies),
    }
}

fn union_in_place(bodies: &[Brep]) -> Result<Brep, Error> {
    let opened = bodies.iter().map(|b| open(b).map(|(body, _)| body)).collect::<Result<Vec<_>, _>>()?;
    record(&solidcore_ops::boolean::union_all(opened)?)
}

/// `base` less every cutter (united first, so a plate drilled with a hundred holes is cut once).
pub fn subtract_all(base: &Brep, cutters: &[Brep]) -> Result<Option<Brep>, Error> {
    if cutters.is_empty() {
        return Ok(Some(base.clone()));
    }
    let tools = union_all(cutters)?;
    boolean(base, &tools, BooleanOp::Subtract)
}

/// `brep` cut by the plane through `origin` across `normal`, far enough to cross it whole.
pub fn slice(brep: &Brep, origin: [f64; 3], normal: [f64; 3]) -> Result<Option<(Brep, Brep)>, Error> {
    let reach = size(brep) * 4.0 + crate::geometry::length(crate::geometry::sub(origin, bounds(brep).map(|(l, _)| l).unwrap_or(origin))) + 1.0;
    split_by_plane(brep, origin, normal, reach)
}

/// How far `p` lies in front of the sheet `sheet` (along its first face's normal), negative
/// behind it.
pub fn sheet_side(sheet: &Brep, p: [f64; 3]) -> Option<f64> {
    let surface = solidcore_ops::face_surface::FaceSurface::of(sheet, 0).ok()?;
    let [[u0, u1], [v0, v1]] = surface.domain();
    let closest = surface.closest_point(p, [0.5 * (u0 + u1), 0.5 * (v0 + v1)]).ok()?;
    let normal = surface.normal(closest.uv).ok()?;
    let side = face_sides(sheet).first().copied().unwrap_or(true);
    let d = dot(crate::geometry::sub(p, closest.point), normal);
    Some(if side { d } else { -d })
}

/// What is wrong with `brep`, in Solidcore's words; empty for a sound record (a solid also
/// checked as one).
pub fn check(brep: &Brep) -> Vec<String> {
    let mut problems = Vec::new();
    if let Err(e) = solidcore_ops::record_check::validate(brep) {
        problems.push(format!("{e:?}"));
        return problems;
    }
    match open(brep) {
        Ok((body, _)) if is_solid(brep) => {
            if let Err(e) = body.check_solid() {
                problems.push(format!("{e:?}"));
            }
        }
        Ok(_) => {}
        Err(e) => problems.push(format!("{e:?}")),
    }
    problems
}

/// Planar `faces` extruded `height` along their outward normals (tapered by `taper`), added
/// to the body (or taken from it for a negative height).
pub fn extrude_faces(brep: &Brep, faces: &[u32], height: f64, taper: f64) -> Result<Brep, Error> {
    let mut out = brep.clone();
    for face in faces {
        let profile = planar_face_profile(brep, *face).ok_or(Error::Argument)?;
        out = pull_region(&out, &profile, height, taper)?;
    }
    Ok(out)
}

/// The region `profile` extruded `height` along its outward normal (tapered by `taper`),
/// added to the body (or taken from it for a negative height).
pub fn pull_region(brep: &Brep, profile: &PlanarFaceProfile, height: f64, taper: f64) -> Result<Brep, Error> {
    if !height.is_finite() || height == 0.0 || profile.loops.is_empty() {
        return Err(Error::Argument);
    }
    let direction = if height >= 0.0 { profile.outward } else { scale(profile.outward, -1.0) };
    let loops = crate::sweep::profile_loops(&profile.plane, &profile.loops).ok_or(Error::Argument)?;
    let mut tool = extrude(&loops[0].0, direction, height.abs(), taper, true)?;
    for (hole, _) in &loops[1..] {
        let cut = extrude(hole, direction, height.abs(), taper, true)?;
        tool = boolean(&tool, &cut, BooleanOp::Subtract)?.ok_or(Error::Empty)?;
    }
    let op = if height >= 0.0 { BooleanOp::Union } else { BooleanOp::Subtract };
    boolean(brep, &tool, op)?.ok_or(Error::Empty)
}

/// The planar face of `brep` whose region holds `p` (within `tolerance`).
pub fn planar_face_at_point(brep: &Brep, p: [f64; 3], tolerance: f64) -> Option<u32> {
    let planar: Vec<u32> = (0..brep.faces.len() as u32).filter(|face| face_plane(brep, *face).is_some()).collect();
    nearest_face(brep, &planar, p).filter(|(_, distance)| *distance <= tolerance).map(|(face, _)| face)
}

/// `curves` imprinted on `brep`: each cuts the face its middle lies on. Whether any did.
// ponytail: a curve crossing several faces cuts only the one its middle lies on.
pub fn imprint_curves(brep: &Brep, curves: &[(solidcore_ops::sweep::Curve, [f64; 3])]) -> Result<(Brep, bool), Error> {
    let tolerance = size(brep).max(1.0) * 1e-6;
    let mut out = brep.clone();
    let mut cut = false;
    for (curve, middle) in curves {
        let Some(face) = face_at_point(&out, *middle, tolerance) else {
            continue;
        };
        if let Ok((next, made)) = split_face(&out, face, std::slice::from_ref(curve), tolerance) {
            cut |= made.len() > 1;
            out = next;
        }
    }
    Ok((out, cut))
}

/// Faces merged with their like neighbours where an edge between them divides one surface.
pub fn clean(brep: &Brep) -> Result<Brep, Error> {
    let (body, order) = open(brep)?;
    record(&solidcore_ops::stitch::merge_faces(body, &order, &[])?)
}

/// A sheet offset `distance` along its normals.
pub fn offset_sheet(brep: &Brep, distance: f64) -> Result<Brep, Error> {
    edited(brep, |body, _| solidcore_ops::offset::offset_sheet(body, distance))
}

/// Faces, each with a point inside it.
pub type Regions = Vec<(u32, [f64; 3])>;

/// `face` of `brep` split along `curves` lying on it; the regions it became, each a face of
/// the result with a point inside.
pub fn split_face(brep: &Brep, face: u32, curves: &[solidcore_ops::sweep::Curve], tolerance: f64) -> Result<(Brep, Regions), Error> {
    let (body, order) = open(brep)?;
    let (cut, regions) = solidcore_ops::trim::split_face_by_curves(&body, &order, face as usize, curves, tolerance)?;
    Ok((record(&cut)?, regions.into_iter().map(|region| (region.face as u32, region.inside)).collect()))
}

/// The box `brep` occupies, as an [`Aabb`](crate::geometry::Aabb).
pub fn aabb(brep: &Brep) -> Option<crate::geometry::Aabb> {
    bounds(brep).ok().map(|(min, max)| crate::geometry::Aabb { min, max })
}

/// `brep`, a body of flat faces and straight edges, with vertices moved to new places: `moves`
/// names each by where it was. A face its corners no longer lie flat in is split into triangles.
/// `None` when the body has a curved face or edge, or the result is not a valid body.
pub fn move_vertices(brep: &Brep, moves: &[([f64; 3], [f64; 3])]) -> Option<Brep> {
    let near = 1e-6 * size(brep).max(1e-6);
    let distance = |a: [f64; 3], b: [f64; 3]| crate::geometry::length(crate::geometry::sub(a, b));
    let mut points: Vec<[f64; 3]> = brep.vertices.iter().map(|vertex| vertex.point).collect();
    for (from, to) in moves {
        let index = brep.vertices.iter().position(|vertex| distance(vertex.point, *from) <= near)?;
        points[index] = *to;
    }
    if brep.edges.iter().any(|edge| !matches!(edge.curve, r::Curve::Line { .. })) {
        return None;
    }
    let sides = face_sides(brep);
    let mut faces: Vec<Vec<Vec<usize>>> = Vec::new();
    for (index, face) in brep.faces.iter().enumerate() {
        face_plane(brep, index as u32)?;
        let mut rings = Vec::with_capacity(face.loops.len());
        for ring in &face.loops {
            let r::Loop::Edges { edges } = ring else {
                return None;
            };
            let mut ring: Vec<usize> = edges
                .iter()
                .map(|used| Some(brep.edges.get(used.edge as usize)?.vertices[usize::from(!used.forward)] as usize))
                .collect::<Option<_>>()?;
            if !sides[index] {
                ring.reverse();
            }
            rings.push(ring);
        }
        // The outer ring is the largest.
        let area = |ring: &Vec<usize>| crate::geometry::length(newell(ring.iter().map(|v| points[*v])));
        let outer = (0..rings.len()).max_by(|a, b| area(&rings[*a]).total_cmp(&area(&rings[*b])))?;
        rings.swap(0, outer);
        let normal = unit(newell(rings[0].iter().map(|v| points[*v])))?;
        let origin = points[rings[0][0]];
        let flat = rings
            .iter()
            .flatten()
            .all(|v| dot(crate::geometry::sub(points[*v], origin), normal).abs() <= near);
        if flat {
            faces.push(rings);
            continue;
        }
        let axis = unit(cross(normal, if normal[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }))?;
        let up = cross(normal, axis);
        let onto = |v: &usize| [dot(points[*v], axis), dot(points[*v], up)];
        let flattened: Vec<Vec<[f64; 2]>> = rings.iter().map(|ring| ring.iter().map(onto).collect()).collect();
        let (corners, triangles) = ocs_geom::geom2d::triangulate(&flattened[0], &flattened[1..]);
        let vertex_of = |corner: [f64; 2]| {
            rings.iter().flatten().copied().find(|v| {
                let p = onto(v);
                (p[0] - corner[0]).hypot(p[1] - corner[1]) <= 1e-9 * (1.0 + p[0].abs() + p[1].abs())
            })
        };
        for triangle in triangles {
            let mut ring: Vec<usize> = triangle.iter().map(|c| vertex_of(corners[*c])).collect::<Option<_>>()?;
            if dot(newell(ring.iter().map(|v| points[*v])), normal) < 0.0 {
                ring.reverse();
            }
            faces.push(vec![ring]);
        }
    }
    let solid = is_solid(brep);
    let kind = if solid { solidcore_step::assembly::Kind::Solid } else { solidcore_step::assembly::Kind::Model };
    let moved = faceted_rings(&points, &faces, kind)?;
    let sound = check(&moved).is_empty() && (!solid || volume(&moved).is_ok_and(|volume| volume > 0.0));
    sound.then_some(moved)
}

/// Newell's normal of a polygon, its length twice the area.
fn newell(points: impl Iterator<Item = [f64; 3]>) -> [f64; 3] {
    let points: Vec<[f64; 3]> = points.collect();
    (0..points.len()).fold([0.0; 3], |n, i| {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        [n[0] + (a[1] - b[1]) * (a[2] + b[2]), n[1] + (a[2] - b[2]) * (a[0] + b[0]), n[2] + (a[0] - b[0]) * (a[1] + b[1])]
    })
}

/// A closed polyhedron: `faces` polygons (vertex indices running counter-clockwise seen from
/// outside) on `vertices`, assembled into a solid.
pub fn faceted_solid(vertices: &[[f64; 3]], faces: &[Vec<usize>]) -> Option<Brep> {
    faceted(vertices, faces, solidcore_step::assembly::Kind::Solid)
}

/// A surface model of planar `faces` on `vertices`, open or closed.
pub fn faceted_sheet(vertices: &[[f64; 3]], faces: &[Vec<usize>]) -> Option<Brep> {
    faceted(vertices, faces, solidcore_step::assembly::Kind::Model)
}

fn faceted(vertices: &[[f64; 3]], faces: &[Vec<usize>], kind: solidcore_step::assembly::Kind) -> Option<Brep> {
    let faces: Vec<Vec<Vec<usize>>> = faces.iter().map(|face| vec![face.clone()]).collect();
    faceted_rings(vertices, &faces, kind)
}

/// Planar `faces`, each its outer ring and then its holes.
fn faceted_rings(vertices: &[[f64; 3]], faces: &[Vec<Vec<usize>>], kind: solidcore_step::assembly::Kind) -> Option<Brep> {
    use solidcore_step::assembly::{Assembly, Bound};
    static TRACED: crate::geometry::Traced = crate::geometry::Traced;
    let mut assembly = Assembly::new(1e-6, Some(&TRACED));
    let ids: Vec<u32> = vertices.iter().map(|p| assembly.add_vertex(*p).ok()).collect::<Option<_>>()?;
    let mut edges: std::collections::HashMap<(usize, usize), u32> = std::collections::HashMap::new();
    let mut shell = Vec::with_capacity(faces.len());
    for (index, rings) in faces.iter().enumerate() {
        let outer = rings.first()?;
        if rings.iter().any(|ring| ring.len() < 3 || ring.iter().any(|v| *v >= vertices.len())) {
            return None;
        }
        // Newell's normal, the polygon's outward side.
        let normal = newell(outer.iter().map(|v| vertices[*v]));
        let origin = vertices[outer[0]];
        let f = crate::geometry::frame(origin, crate::geometry::sub(vertices[outer[1]], origin), normal)?;
        let mut bounds = Vec::with_capacity(rings.len());
        for face in rings {
            let mut uses = Vec::with_capacity(face.len());
            for i in 0..face.len() {
                let (a, b) = (face[i], face[(i + 1) % face.len()]);
                let key = (a.min(b), a.max(b));
                let edge = match edges.get(&key) {
                    Some(edge) => *edge,
                    None => {
                        let curve = r::Curve::Line { start: vertices[key.0], end: vertices[key.1] };
                        let (edge, _) =
                            assembly.add_edge(index as u64, curve, [0.0, 1.0], [ids[key.0], ids[key.1]]).ok()?;
                        edges.insert(key, edge);
                        edge
                    }
                };
                uses.push((edge, a == key.0));
            }
            bounds.push(Bound::Edges(uses));
        }
        let surface = r::Surface::Plane { origin: f.origin, u_axis: f.x_axis, v_axis: f.y_axis };
        let added = assembly.add_face(index as u64, surface, bounds, Some(0), true).ok()?;
        shell.push((added, true));
    }
    assembly.finish(0, String::new(), vec![shell], kind).ok().map(|solid| solid.brep)
}
