// Solidcore records built, moved, measured and meshed for display.

use glam::DVec3;
use ocs_solid::model::{self, r, BooleanOp, Brep};

use crate::scene::model::mesh_model::{BrepSnaps, MassProperties, MeshLodSet, MeshModel};
use ocs_geom::geom2d::{Arc, Circle, Curve};
use crate::scene::model::silhouette::SilhouetteSource;
use crate::scene::model::wire_model::WireModel;
pub use crate::display::solid_mesh::{tessellate, DisplayTolerance};

/// The facet angle a display asks for by default (7.5°).
pub const DEFAULT_ANGLE: f64 = std::f64::consts::PI / 24.0;
/// Coarsest chordal display angle: 20 degrees.
const DISPLAY_ANGLE: f64 = std::f64::consts::PI / 9.0;
/// Finest display angle: 5 degrees.
const FINE_ANGLE: f64 = std::f64::consts::PI / 36.0;

fn resolution(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value.clamp(0.01, 10.0)
    } else {
        1.0
    }
}

/// The facet angle a display resolution asks for: finer for a higher resolution.
pub fn angle_for_resolution(value: f64) -> f64 {
    (DEFAULT_ANGLE / resolution(value).sqrt()).clamp(FINE_ANGLE, std::f64::consts::FRAC_PI_2)
}

/// The facet angle of a display with a chordal deflection.
pub fn display_angle_for_resolution(value: f64) -> f64 {
    (DISPLAY_ANGLE / resolution(value).max(1.0).sqrt()).clamp(FINE_ANGLE, std::f64::consts::FRAC_PI_2)
}

/// A preview cage of `brep`: its wireframe edges, then `isolines` solid isolines.
pub fn preview_curves(brep: &Brep, isolines: usize) -> Vec<Vec<[f64; 3]>> {
    let Some(mesh) = tessellate(
        brep,
        DisplayTolerance::new(DEFAULT_ANGLE).with_isolines([isolines, isolines], None),
    ) else {
        return Vec::new();
    };
    mesh.edges
        .into_iter()
        .chain(mesh.isolines)
        .map(|(_, points)| points)
        .filter(|points| points.len() >= 2)
        .collect()
}

fn tessellation(brep: &Brep) -> Option<ocs_solid::display::RecordMesh> {
    tessellate(brep, DisplayTolerance::new(DEFAULT_ANGLE))
}

fn display_tessellation(
    brep: &Brep,
    facet_resolution: f64,
    chordal_deflection: Option<f64>,
    isolines: [usize; 2],
    planar_isolines: Option<bool>,
) -> Option<ocs_solid::display::RecordMesh> {
    let angle = match chordal_deflection {
        Some(_) => display_angle_for_resolution(facet_resolution),
        None => angle_for_resolution(facet_resolution),
    };
    tessellate(
        brep,
        DisplayTolerance::new(angle)
            .with_isolines(isolines, planar_isolines)
            .with_chord(chordal_deflection),
    )
}

// ── Primitives ──────────────────────────────────────────────────────────────

/// Axis-aligned box from its center and full extents.
pub fn box_solid(center: [f64; 3], length: f64, width: f64, height: f64) -> Option<Brep> {
    model::make_box(
        [center[0] - length / 2.0, center[1] - width / 2.0, center[2] - height / 2.0],
        [length, width, height],
    )
    .ok()
}

fn line(start: [f64; 3], end: [f64; 3]) -> solidcore_ops::sweep::Curve {
    solidcore_ops::sweep::Curve::Line { start, end }
}

/// A closed polygon through `corners`, as sweep curves.
fn polygon(corners: &[[f64; 3]]) -> Vec<solidcore_ops::sweep::Curve> {
    (0..corners.len())
        .map(|i| line(corners[i], corners[(i + 1) % corners.len()]))
        .collect()
}

/// A full ellipse about `centre` in the plane z = centre.z, as sweep curves.
fn ellipse(centre: [f64; 3], x_radius: f64, y_radius: f64) -> Vec<solidcore_ops::sweep::Curve> {
    let frame = r::Frame {
        origin: centre,
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
    };
    let curve = if (x_radius - y_radius).abs() <= 1e-12 * x_radius.abs().max(1.0) {
        r::Curve::Circle { frame, radius: x_radius }
    } else {
        r::Curve::Ellipse { frame, radii: [x_radius, y_radius] }
    };
    solidcore_ops::sweep::Curve::from_record(&curve, [0.0, std::f64::consts::TAU]).unwrap_or_default()
}

/// Right triangular prism (wedge): right-triangle cross-section in XZ, extruded along Y.
/// `origin` is the min corner, the ramp falling from the full height at x = 0 to nothing at
/// x = length.
pub fn wedge_solid(origin: [f64; 3], length: f64, width: f64, height: f64) -> Option<Brep> {
    let at = |x: f64, z: f64| [origin[0] + x, origin[1], origin[2] + z];
    model::extrude(&polygon(&[at(0.0, 0.0), at(length, 0.0), at(0.0, height)]), [0.0, 1.0, 0.0], width, 0.0, true).ok()
}

/// Solid cylinder standing on the z = base plane.
pub fn cylinder_solid(center: [f64; 3], radius: f64, height: f64) -> Option<Brep> {
    model::make_cylinder(center, radius, height).ok()
}

/// Circular or elliptical cone/frustum standing on the z = base plane; an elliptical one keeps
/// its base's proportions up to the top.
pub fn cone_frustum_solid(
    center: [f64; 3],
    base_x_radius: f64,
    base_y_radius: f64,
    top_radius: f64,
    height: f64,
) -> Option<Brep> {
    let scale = base_x_radius.abs().max(base_y_radius.abs()).max(1.0);
    let circular = (base_x_radius - base_y_radius).abs() <= 1e-12 * scale;
    if circular {
        return model::make_cone(center, base_x_radius, top_radius, height).ok();
    }
    let top = [center[0], center[1], center[2] + height];
    let base = ellipse(center, base_x_radius, base_y_radius);
    if top_radius <= 1e-12 * scale {
        return model::loft_to_point(&base, top).ok();
    }
    let ratio = top_radius / base_x_radius;
    model::loft(&[base, ellipse(top, top_radius, base_y_radius * ratio)], 1, true).ok()
}

/// Circular or elliptical cylinder standing on the local z = base plane.
pub fn elliptical_cylinder_solid(center: [f64; 3], major_radius: f64, minor_radius: f64, height: f64) -> Option<Brep> {
    if (major_radius - minor_radius).abs() <= 1e-12 * major_radius.abs().max(1.0) {
        return cylinder_solid(center, major_radius, height);
    }
    model::extrude(&ellipse(center, major_radius, minor_radius), [0.0, 0.0, 1.0], height, 0.0, true).ok()
}

/// Solid sphere about `center`.
pub fn sphere_solid(center: [f64; 3], radius: f64) -> Option<Brep> {
    model::make_sphere(center, radius).ok()
}

/// Solid torus in the z = base plane (tube revolved about the Z axis).
pub fn torus_solid(center: [f64; 3], major: f64, minor: f64) -> Option<Brep> {
    model::make_torus(center, major, minor).ok()
}

fn regular_polygon(centre: [f64; 3], radius: f64, sides: usize) -> Vec<[f64; 3]> {
    (0..sides)
        .map(|i| {
            let angle = std::f64::consts::TAU * i as f64 / sides as f64;
            [centre[0] + radius * angle.cos(), centre[1] + radius * angle.sin(), centre[2]]
        })
        .collect()
}

/// Solid pyramid on a regular polygon of `sides` corners.
pub fn pyramid_solid(center: [f64; 3], radius: f64, height: f64, sides: usize) -> Option<Brep> {
    pyramid_frustum_solid(center, radius, 0.0, height, sides)
}

/// Solid pyramid or polygonal frustum on a regular polygon of `sides` corners.
pub fn pyramid_frustum_solid(center: [f64; 3], base_radius: f64, top_radius: f64, height: f64, sides: usize) -> Option<Brep> {
    if sides < 3 || !(base_radius > 0.0) || !(height > 0.0) || !(top_radius >= 0.0) {
        return None;
    }
    let base = polygon(&regular_polygon(center, base_radius, sides));
    let top = [center[0], center[1], center[2] + height];
    if top_radius <= 1e-12 {
        return model::loft_to_point(&base, top).ok();
    }
    model::loft(&[base, polygon(&regular_polygon(top, top_radius, sides))], 1, true).ok()
}

// ── Placement ───────────────────────────────────────────────────────────────

/// Moves a body by a rigid transform, given as three axes and an origin.
pub fn placed(body: &Brep, x: [f64; 3], y: [f64; 3], z: [f64; 3], origin: [f64; 3]) -> Option<Brep> {
    model::transform(body, &model::affine(x, y, z, origin)).ok()
}

/// Turns a body about one of the world axes, through the point `about`.
pub fn turned(body: &Brep, axis: usize, angle: f64, about: [f64; 3]) -> Option<Brep> {
    let (sin, cos) = angle.sin_cos();
    let (x, y, z) = match axis {
        0 => ([1.0, 0.0, 0.0], [0.0, cos, sin], [0.0, -sin, cos]),
        1 => ([cos, 0.0, -sin], [0.0, 1.0, 0.0], [sin, 0.0, cos]),
        _ => ([cos, sin, 0.0], [-sin, cos, 0.0], [0.0, 0.0, 1.0]),
    };
    placed(body, x, y, z, about_origin(x, y, z, about))
}

/// Reflects a body in the plane across one of the world axes, through `about`.
pub fn mirrored(body: &Brep, axis: usize, about: [f64; 3]) -> Option<Brep> {
    let mut columns = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    columns[axis][axis] = -1.0;
    let [x, y, z] = columns;
    placed(body, x, y, z, about_origin(x, y, z, about))
}

/// Moves a body by a transform given as a column-major 4×4.
pub fn by_matrix(body: &Brep, matrix: [f64; 16]) -> Option<Brep> {
    model::transform(body, &model::affine_of_columns(matrix)).ok()
}

/// Where a transform's origin has to sit for it to act about `about`: `about − M·about`.
fn about_origin(x: [f64; 3], y: [f64; 3], z: [f64; 3], about: [f64; 3]) -> [f64; 3] {
    let mut origin = about;
    for axis in 0..3 {
        origin[axis] -= x[axis] * about[0] + y[axis] * about[1] + z[axis] * about[2];
    }
    origin
}

/// The box a body occupies.
pub fn extent(body: &Brep) -> Option<([f64; 3], [f64; 3])> {
    if let Ok(found) = model::bounds(body) {
        return Some(found);
    }
    let mesh = tessellation(body)?;
    bounds_of(&mesh.positions)
}

fn bounds_of(points: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3])> {
    if points.is_empty() {
        return None;
    }
    let mut low = [f64::INFINITY; 3];
    let mut high = [f64::NEG_INFINITY; 3];
    for point in points {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    Some((low, high))
}

/// Where an axis-aligned plane cuts a body, as line segments off its mesh: a section of a cone
/// by a slanted plane is a conic, of a torus a quartic, and the answer wanted here is a set of
/// Line entities either way.
pub fn section(body: &Brep, axis: usize, value: f64) -> Vec<([f64; 3], [f64; 3])> {
    let Some(mesh) = tessellation(body) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for triangle in &mesh.triangles {
        let corners = triangle.map(|i| mesh.positions[i]);
        let mut hits: Vec<[f64; 3]> = Vec::new();
        for step in 0..3 {
            let (from, to) = (corners[step], corners[(step + 1) % 3]);
            let (a, b) = (from[axis] - value, to[axis] - value);
            if (a > 0.0) == (b > 0.0) || a == b {
                continue;
            }
            let along = a / (a - b);
            hits.push([0, 1, 2].map(|k| from[k] + (to[k] - from[k]) * along));
        }
        if hits.len() == 2 {
            let span: f64 = (0..3).map(|k| (hits[0][k] - hits[1][k]).abs()).sum();
            if span > 1e-9 {
                out.push((hits[0], hits[1]));
            }
        }
    }
    out
}

// ── Edges and faces ─────────────────────────────────────────────────────────

/// The body's edges a wireframe draws, as document `Wire`s: stored on the entity for picking.
pub fn edge_wires(body: &Brep) -> Vec<document::entities::Wire> {
    use document::types::Vector3;
    tessellation(body)
        .map(|mesh| {
            mesh.edges
                .into_iter()
                .map(|(_, points)| {
                    document::entities::Wire::from_points(points.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// White wireframe used while a solid-history grip is hot. Surface previews include the
/// requested construction isolines so their cage follows the edit.
pub fn grip_preview_wires(body: &Brep, handle: document::Handle, isolines: [usize; 2], planar_isolines: bool) -> Vec<WireModel> {
    let Some(mesh) = tessellate(body, DisplayTolerance::new(DEFAULT_ANGLE).with_isolines(isolines, Some(planar_isolines))) else {
        return Vec::new();
    };
    mesh.edges
        .into_iter()
        .map(|(_, points)| points)
        .chain(mesh.isolines.into_iter().map(|(_, points)| points))
        .filter(|points| points.len() >= 2)
        .map(|points| WireModel::solid_f64(format!("{}-GRIP-PREVIEW", handle.value()), points, WireModel::WHITE, false))
        .collect()
}

/// B-rep edge nearest a world-space surface pick.
pub fn nearest_edge(body: &Brep, pick: [f64; 3]) -> Option<u32> {
    model::nearest_edge(body, pick)
}

/// The boundary edges of `face` as world-space polylines.
pub fn face_outline(body: &Brep, face: u32) -> Vec<Vec<[f64; 3]>> {
    model::face_edges(body, face)
        .into_iter()
        .filter_map(|(edge, _)| model::edge_points(body, edge, 48))
        .collect()
}

/// The facets `body` is drawn with, each with its face.
pub fn facets(body: &Brep) -> Vec<(u32, [DVec3; 3])> {
    let Some(mesh) = tessellate(body, DisplayTolerance::new(DEFAULT_ANGLE)) else {
        return Vec::new();
    };
    (mesh.triangles.iter().zip(&mesh.triangle_faces))
        .map(|(triangle, face)| (*face, triangle.map(|index| DVec3::from_array(mesh.positions[index]))))
        .collect()
}

/// A point inside each face of `body` that no other face passes through: the
/// middle of its largest facet.
pub fn face_points(body: &Brep) -> std::collections::HashMap<u32, [f64; 3]> {
    let mut best: std::collections::HashMap<u32, (f64, [f64; 3])> = std::collections::HashMap::new();
    for (face, [a, b, c]) in facets(body) {
        let area = (b - a).cross(c - a).length();
        if best.get(&face).is_none_or(|(largest, _)| area > *largest) {
            best.insert(face, (area, ((a + b + c) / 3.0).to_array()));
        }
    }
    best.into_iter().map(|(face, (_, point))| (face, point)).collect()
}

/// Planar face nearest a world-space surface pick.
pub fn nearest_planar_face(body: &Brep, pick: [f64; 3]) -> Option<u32> {
    let p = DVec3::from_array(pick);
    (0..body.faces.len() as u32)
        .filter_map(|face| {
            let (origin, normal) = model::face_plane(body, face)?;
            Some((face, (p - DVec3::from_array(origin)).dot(DVec3::from_array(normal)).abs()))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(face, _)| face)
}

/// Outward normal of a planar face.
pub fn planar_face_normal(body: &Brep, face: u32) -> Option<[f64; 3]> {
    model::face_plane(body, face).map(|(_, normal)| normal)
}

/// The vertices a face's loops pass, in loop order (each edge's start as the loop runs it).
fn face_vertices(body: &Brep, face: u32) -> Vec<(u32, [f64; 3])> {
    model::face_edges(body, face)
        .into_iter()
        .filter_map(|(edge, forward)| {
            let node = body.edges.get(edge as usize)?;
            let v = node.vertices[if forward { 0 } else { 1 }];
            Some((v, body.vertices.get(v as usize)?.point))
        })
        .collect()
}

/// Construct a UCS aligned with a solid's planar face: its origin on the face vertex closest to
/// the pick point, its X along the boundary edge from that vertex closest to the pick, its Z
/// the face's outward normal.
pub fn planar_face_ucs(body: &Brep, face: u32, pick: [f64; 3]) -> Option<document::tables::Ucs> {
    let normal = planar_face_normal(body, face)?;
    let z = DVec3::from_array(normal).normalize_or_zero();
    if z.length_squared() < 1e-12 {
        return None;
    }
    let pick_vec = DVec3::from_array(pick);
    let origin = face_vertices(body, face)
        .into_iter()
        .filter(|(_, p)| p.iter().all(|c| c.is_finite()))
        .min_by(|a, b| DVec3::from_array(a.1).distance_squared(pick_vec).total_cmp(&DVec3::from_array(b.1).distance_squared(pick_vec)));
    let (origin_vertex, origin) = match origin {
        Some((v, p)) => (Some(v), DVec3::from_array(p)),
        None => (None, pick_vec),
    };
    let mut best: Option<(f64, DVec3)> = None;
    if let Some(vertex) = origin_vertex {
        for (edge, _) in model::face_edges(body, face) {
            let Some(node) = body.edges.get(edge as usize) else { continue };
            if !node.vertices.contains(&vertex) {
                continue;
            }
            let Some(points) = model::edge_points(body, edge, 16) else { continue };
            // The direction the edge leaves the vertex in, and how near its first span runs
            // to the pick.
            let (a, b) = if node.vertices[0] == vertex {
                (points[0], points[1])
            } else {
                (points[points.len() - 1], points[points.len() - 2])
            };
            let direction = DVec3::from_array(b) - DVec3::from_array(a);
            let distance = model::segment_distance(pick, a, b);
            if direction.length_squared() > 1e-24 && best.is_none_or(|(d, _)| distance < d) {
                best = Some((distance, direction));
            }
        }
    }
    let x = best
        .and_then(|(_, dir)| {
            let in_plane = dir - z * dir.dot(z);
            let unit_x = in_plane.normalize_or_zero();
            (unit_x.length_squared() > 1e-6).then_some(unit_x)
        })
        .unwrap_or_else(|| {
            let ((xx, xy, xz), _) = crate::entities::transform::ocs_axes((z.x, z.y, z.z));
            DVec3::new(xx, xy, xz)
        });
    let y = z.cross(x).normalize_or_zero();
    let mut ucs = document::tables::Ucs::new("*ACTIVE*");
    ucs.origin = document::types::Vector3::new(origin.x, origin.y, origin.z);
    ucs.x_axis = document::types::Vector3::new(x.x, x.y, x.z);
    ucs.y_axis = document::types::Vector3::new(y.x, y.y, y.z);
    Some(ucs)
}

/// What a body offers to snap to, from its B-rep rather than from the chords that draw it: its
/// vertices, the true middle of each edge, the centre and quadrants of each circular edge, and
/// the area centre of each planar face. `drawn` are the edges a wireframe draws, by record edge,
/// as [`tessellate`] gives them: only those are offered, as only those are seen.
pub fn brep_snaps(body: &Brep, drawn: &[(u32, Vec<[f64; 3]>)]) -> BrepSnaps {
    use crate::scene::model::wire_model::SnapHint;
    use ocs_geom::geom2d::snap::{characteristic_points, SnapKind};
    const MAX_EDGES: usize = 2048;
    let mut out = BrepSnaps {
        edge_verts: drawn.iter().map(|(_, points)| 2 * points.len().saturating_sub(1)).sum(),
        ..BrepSnaps::default()
    };
    let mut vertices = std::collections::HashSet::new();
    let step = drawn.len().div_ceil(MAX_EDGES).max(1);
    for (index, points) in drawn.iter().step_by(step) {
        let Some(edge) = body.edges.get(*index as usize) else {
            continue;
        };
        for v in edge.vertices {
            if vertices.insert(v) {
                if let Some(vertex) = body.vertices.get(v as usize) {
                    out.points.push((vertex.point, SnapHint::Vertex));
                }
            }
        }
        let closed = edge.vertices[0] == edge.vertices[1];
        if let Some((centre, normal, radius)) = circle_through(edge, points) {
            let axes = document::types::Matrix3::arbitrary_axis(document::types::Vector3::new(normal[0], normal[1], normal[2])).m;
            let Some(plane) = ocs_geom::space::Plane::orthonormal(centre, [axes[0][0], axes[1][0], axes[2][0]], normal) else {
                continue;
            };
            let angle = |p: &[f64; 3]| plane.project(*p).map_or(0.0, |uv| uv[1].atan2(uv[0]));
            let curve = if closed {
                Curve::Circle(Circle { centre: [0.0, 0.0], radius })
            } else {
                let (start, end, middle) = (angle(&points[0]), angle(&points[points.len() - 1]), angle(&points[points.len() / 2]));
                let (start_angle, end_angle) = if ocs_geom::geom2d::angle::angle_within_arc(middle, start, end) { (start, end) } else { (end, start) };
                Curve::Arc(Arc { centre: [0.0, 0.0], radius, start_angle, end_angle })
            };
            for point in characteristic_points(&curve) {
                let hint = match point.kind {
                    SnapKind::Midpoint => SnapHint::EdgeMidpoint,
                    SnapKind::Centre => SnapHint::Center,
                    SnapKind::Quadrant => SnapHint::Quadrant,
                    _ => continue,
                };
                out.points.push((plane.point_at(point.point), hint));
            }
            out.circles.push((centre, normal, radius));
        } else if !closed {
            if let Some(middle) = halfway_along(points) {
                out.points.push((middle, SnapHint::EdgeMidpoint));
            }
        }
    }
    let by_edge: std::collections::HashMap<u32, &Vec<[f64; 3]>> = drawn.iter().map(|(index, points)| (*index, points)).collect();
    let step = body.faces.len().div_ceil(MAX_EDGES).max(1);
    for face in (0..body.faces.len() as u32).step_by(step) {
        if let Some(centre) = planar_face_centre(body, face, &by_edge) {
            out.points.push((centre, SnapHint::FaceCenter));
        }
    }
    out
}

/// [`brep_snaps`] for a body no mesh was kept of: its edges as the default display draws them.
pub fn brep_snaps_of(body: &Brep) -> BrepSnaps {
    tessellation(body).map(|mesh| brep_snaps(body, &mesh.edges)).unwrap_or_default()
}

/// The circle an edge runs on, as centre, unit normal and radius: what its record names it, or
/// the one every drawn point of it lies on.
fn circle_through(edge: &r::Edge, points: &[[f64; 3]]) -> Option<([f64; 3], [f64; 3], f64)> {
    if let r::Curve::Circle { frame, radius } = &edge.curve {
        let normal = DVec3::from_array(frame.x_axis).cross(DVec3::from_array(frame.y_axis)).normalize_or_zero();
        return (normal != DVec3::ZERO).then_some((frame.origin, normal.to_array(), *radius));
    }
    if matches!(edge.curve, r::Curve::Line { .. }) || points.len() < 4 {
        return None;
    }
    let p: Vec<DVec3> = points.iter().copied().map(DVec3::from_array).collect();
    let last = if p[0].distance(p[p.len() - 1]) <= f64::EPSILON * p[0].length().max(1.0) { p.len() - 1 } else { p.len() };
    let (a, b, c) = (p[0], p[last / 3], p[2 * last / 3]);
    let (ab, ac) = (b - a, c - a);
    let n = ab.cross(ac);
    let nn = n.length_squared();
    if !(nn.is_finite() && nn.sqrt() > 1e-6 * ab.length() * ac.length()) {
        return None;
    }
    let centre = a + (n.cross(ab) * ac.length_squared() + ac.cross(n) * ab.length_squared()) * (0.5 / nn);
    let radius = a.distance(centre);
    let normal = n / nn.sqrt();
    // ponytail: two ten-thousandths of the radius take the spline a modeller stores a circle as
    // (Revit's bends sit 8e-5 off); an ellipse that round would pass too.
    let tolerance = 2e-4 * radius;
    p.iter()
        .all(|q| (q.distance(centre) - radius).abs() <= tolerance && (*q - centre).dot(normal).abs() <= tolerance)
        .then_some((centre.to_array(), normal.to_array(), radius))
}

/// The point halfway along a polyline by length.
fn halfway_along(points: &[[f64; 3]]) -> Option<[f64; 3]> {
    let p: Vec<DVec3> = points.iter().copied().map(DVec3::from_array).collect();
    let total: f64 = p.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = total * 0.5;
    for w in p.windows(2) {
        let length = w[0].distance(w[1]);
        if length >= left && length > 0.0 {
            return Some(w[0].lerp(w[1], left / length).to_array());
        }
        left -= length;
    }
    None
}

/// The area centre of a planar face, from its boundary loops: each edge as drawn, or sampled
/// where it is not drawn (a seam, or a smooth join to a curved face).
fn planar_face_centre(body: &Brep, face: u32, drawn: &std::collections::HashMap<u32, &Vec<[f64; 3]>>) -> Option<[f64; 3]> {
    let (_, normal) = model::face_plane(body, face)?;
    let normal = DVec3::from_array(normal);
    let mut origin = None;
    let (mut area, mut moment) = (0.0, DVec3::ZERO);
    for (index, forward) in model::face_edges(body, face) {
        let edge = body.edges.get(index as usize)?;
        let mut points: Vec<DVec3> = match drawn.get(&index) {
            Some(points) => points.iter().copied().map(DVec3::from_array).collect(),
            None => model::edge_points(body, index, 16)?.into_iter().map(DVec3::from_array).collect(),
        };
        // From the edge's first vertex, then the way the loop runs.
        let first = DVec3::from_array(body.vertices.get(edge.vertices[0] as usize)?.point);
        let last = DVec3::from_array(body.vertices.get(edge.vertices[1] as usize)?.point);
        if points.first()?.distance_squared(first) > points.first()?.distance_squared(last) {
            points.reverse();
        }
        if !forward {
            points.reverse();
        }
        let o = *origin.get_or_insert(points[0]);
        for w in points.windows(2) {
            let twice = normal.dot((w[0] - o).cross(w[1] - o));
            area += twice;
            moment += (o + w[0] + w[1]) * twice;
        }
    }
    (area.abs() > f64::EPSILON).then(|| (moment / (3.0 * area)).to_array())
}

// ── Boolean operations ──────────────────────────────────────────────────────

/// Which CSG to apply. Mirrors `model::boolean_cmd::BoolOp` but kept local so this scene module
/// has no dependency on the UI module.
#[derive(Clone, Copy)]
pub enum Bool {
    Union,
    Subtract,
    Intersect,
}

/// Combine two solids. `Subtract` removes `b` from `a`; `None` when Solidcore refuses or
/// nothing is left.
pub fn boolean(op: Bool, a: &Brep, b: &Brep) -> Option<Brep> {
    boolean_result(op, a, b).ok().flatten()
}

/// Combine two solids while retaining Solidcore's refusal.
pub fn boolean_result(op: Bool, a: &Brep, b: &Brep) -> Result<Option<Brep>, model::Error> {
    let how = match op {
        Bool::Union => BooleanOp::Union,
        Bool::Subtract => BooleanOp::Subtract,
        Bool::Intersect => BooleanOp::Intersect,
    };
    model::boolean(a, b, how)
}

// ── Tessellation ────────────────────────────────────────────────────────────

fn split(point: [f64; 3]) -> ([f32; 3], [f32; 3]) {
    let high = point.map(|v| v as f32);
    let low = [0, 1, 2].map(|k| (point[k] - high[k] as f64) as f32);
    (high, low)
}

fn mesh_from_tessellation(mesh: ocs_solid::display::RecordMesh, color: [f32; 4]) -> Option<MeshLodSet> {
    if mesh.triangles.is_empty() {
        return None;
    }
    let silhouette = SilhouetteSource::of_mesh(&mesh.positions, &mesh.normals, &mesh.triangles, &mesh.triangle_faces);
    // The renderer holds each position as a coarse float plus a fine correction, so a survey
    // coordinate keeps its last millimetres instead of losing them to f32.
    let (verts, verts_low): (Vec<_>, Vec<_>) = mesh.positions.iter().map(|p| split(*p)).unzip();
    let normals = mesh.normals.iter().map(|n| n.map(|v| v as f32)).collect();
    let indices = mesh.triangles.iter().flat_map(|t| t.map(|i| i as u32)).collect();
    let mut set = MeshLodSet::from_single(MeshModel {
        name: String::new(),
        verts,
        verts_low,
        normals,
        indices,
        triangle_material_handles: Vec::new(),
        triangle_colors: Vec::new(),
        color,
        selected: false,
    });
    for (_, points) in mesh.edges.iter().chain(mesh.isolines.iter()) {
        for segment in points.windows(2) {
            for point in segment {
                let (high, low) = split(*point);
                set.edge_verts.push(high);
                set.edge_verts_low.push(low);
            }
        }
    }
    set.complete = mesh.missing_faces.is_empty();
    set.curved_gens.push(super::mesh_model::CurvedGen { source: silhouette });
    set.build_display_lods();
    Some(set)
}

pub fn display_from_solid(
    body: &Brep,
    color: [f32; 4],
    facet_resolution: f64,
    chordal_deflection: Option<f64>,
    isolines: [usize; 2],
    planar_isolines: Option<bool>,
) -> Option<(MeshLodSet, Vec<document::entities::Wire>, [f64; 3])> {
    use document::types::Vector3;
    let tessellation = display_tessellation(body, facet_resolution, chordal_deflection, isolines, planar_isolines)?;
    let (low, high) = bounds_of(&tessellation.positions)?;
    let center = [0, 1, 2].map(|k| (low[k] + high[k]) * 0.5);
    let wires = tessellation
        .edges
        .iter()
        .map(|(_, points)| document::entities::Wire::from_points(points.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect()))
        .collect();
    let snaps = brep_snaps(body, &tessellation.edges);
    let mut mesh = mesh_from_tessellation(tessellation, color)?;
    mesh.brep_snaps = Some(std::sync::Arc::new(snaps));
    if model::is_solid(body) {
        if let Ok(estimate) = model::mass_properties(body) {
            mesh.apply_mass_properties(MassProperties::from_estimate(&estimate));
        }
    }
    Some((mesh, wires, center))
}

/// The middle of a body, for a caller needing a point to turn or scale about.
pub fn centre(body: &Brep) -> Option<[f64; 3]> {
    let (low, high) = extent(body)?;
    Some([0, 1, 2].map(|k| (low[k] + high[k]) * 0.5))
}

/// How much a body encloses.
pub fn volume(body: &Brep) -> f64 {
    model::volume(body).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tri_count(body: &Brep) -> usize {
        display_from_solid(body, [0.7, 0.7, 0.7, 1.0], 1.0, None, [0; 2], None)
            .map(|(m, _, _)| m.lods[0].indices.len() / 3)
            .unwrap_or(0)
    }

    #[test]
    fn all_primitives_triangulate() {
        let c = [0.0, 0.0, 0.0];
        assert!(tri_count(&box_solid(c, 10.0, 10.0, 10.0).unwrap()) >= 12, "box");
        assert!(tri_count(&wedge_solid(c, 10.0, 10.0, 10.0).unwrap()) >= 6, "wedge");
        assert!(tri_count(&cylinder_solid(c, 5.0, 12.0).unwrap()) > 20, "cylinder");
        assert!(tri_count(&cone_frustum_solid(c, 5.0, 5.0, 0.0, 12.0).unwrap()) > 10, "cone");
        assert!(tri_count(&sphere_solid(c, 5.0).unwrap()) > 50, "sphere");
        assert!(tri_count(&torus_solid(c, 8.0, 2.0).unwrap()) > 50, "torus");
        assert!(tri_count(&pyramid_solid(c, 5.0, 9.0, 6).unwrap()) >= 8, "pyramid");
    }

    fn snaps_of(body: &Brep) -> BrepSnaps {
        let mesh = tessellate(body, DisplayTolerance::new(DEFAULT_ANGLE)).unwrap();
        brep_snaps(body, &mesh.edges)
    }

    fn at(snaps: &BrepSnaps, hint: crate::scene::model::wire_model::SnapHint) -> Vec<[f64; 3]> {
        let kind = std::mem::discriminant(&hint);
        snaps.points.iter().filter(|(_, h)| std::mem::discriminant(h) == kind).map(|(p, _)| *p).collect()
    }

    #[test]
    fn box_snaps_are_its_corners_edge_middles_and_face_centres() {
        use crate::scene::model::wire_model::SnapHint;
        let snaps = snaps_of(&box_solid([0.0, 0.0, 0.0], 10.0, 10.0, 10.0).unwrap());
        assert_eq!(at(&snaps, SnapHint::Vertex).len(), 8);
        assert_eq!(at(&snaps, SnapHint::EdgeMidpoint).len(), 12);
        let centers = at(&snaps, SnapHint::FaceCenter);
        assert_eq!(centers.len(), 6, "a box has six faces: {centers:?}");
        for expected in [
            [5.0, 0.0, 0.0],
            [-5.0, 0.0, 0.0],
            [0.0, 5.0, 0.0],
            [0.0, -5.0, 0.0],
            [0.0, 0.0, 5.0],
            [0.0, 0.0, -5.0],
        ] {
            assert!(
                centers.iter().any(|c| (0..3).all(|k| (c[k] - expected[k]).abs() < 1e-9)),
                "missing face center {expected:?} in {centers:?}"
            );
        }
    }

    #[test]
    fn cylinder_rims_snap_at_their_centres_and_quadrants_not_their_chords() {
        use crate::scene::model::wire_model::SnapHint;
        let snaps = snaps_of(&cylinder_solid([0.0, 0.0, 0.0], 5.0, 12.0).unwrap());
        let centres = at(&snaps, SnapHint::Center);
        for z in [0.0, 12.0] {
            assert!(centres.iter().any(|c| (c[0].abs() + c[1].abs() + (c[2] - z).abs()) < 1e-6), "no centre at z={z}: {centres:?}");
            // The cap's own centre is its face centre too.
            assert!(at(&snaps, SnapHint::FaceCenter).iter().any(|c| (c[0].abs() + c[1].abs() + (c[2] - z).abs()) < 1e-6));
        }
        assert_eq!(at(&snaps, SnapHint::Quadrant).len() % 4, 0);
        assert!(at(&snaps, SnapHint::Vertex).len() <= 4, "chord joints are no vertices: {:?}", at(&snaps, SnapHint::Vertex));
    }

    #[test]
    fn every_primitive_is_the_size_it_was_asked_for() {
        use std::f64::consts::PI;
        let c = [0.0, 0.0, 0.0];
        let cases: [(Brep, f64); 7] = [
            (box_solid(c, 10.0, 4.0, 6.0).unwrap(), 240.0),
            (cylinder_solid(c, 5.0, 12.0).unwrap(), PI * 25.0 * 12.0),
            (cone_frustum_solid(c, 5.0, 5.0, 0.0, 12.0).unwrap(), PI * 25.0 * 12.0 / 3.0),
            (sphere_solid(c, 5.0).unwrap(), 4.0 / 3.0 * PI * 125.0),
            (torus_solid(c, 8.0, 2.0).unwrap(), 2.0 * PI * PI * 8.0 * 4.0),
            (wedge_solid(c, 10.0, 4.0, 6.0).unwrap(), 120.0),
            (elliptical_cylinder_solid(c, 5.0, 3.0, 2.0).unwrap(), PI * 15.0 * 2.0),
        ];
        for (body, expected) in cases {
            let got = volume(&body);
            assert!((got - expected).abs() < 1e-6 * expected, "{got} vs {expected}");
        }
    }

    #[test]
    fn booleans_produce_solids() {
        let a = box_solid([0.0, 0.0, 0.0], 10.0, 10.0, 10.0).unwrap();
        let b = box_solid([5.0, 5.0, 5.0], 10.0, 10.0, 10.0).unwrap();
        for (op, label) in [(Bool::Union, "union"), (Bool::Subtract, "subtract"), (Bool::Intersect, "intersect")] {
            let r = boolean(op, &a, &b);
            let n = r.as_ref().map(tri_count).unwrap_or(0);
            assert!(r.is_some() && n > 0, "{label} produced nothing");
        }
    }

    #[test]
    fn box_exposes_edges() {
        assert_eq!(edge_wires(&box_solid([0.0, 0.0, 0.0], 10.0, 10.0, 10.0).unwrap()).len(), 12);
    }

    #[test]
    fn placing_a_body_moves_it_without_changing_its_size() {
        let body = box_solid([0.0, 0.0, 0.0], 10.0, 4.0, 6.0).unwrap();
        let moved = placed(&body, [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [5.0, 0.0, 0.0]).expect("a turned box");
        assert!((volume(&moved) - 240.0).abs() < 1e-6, "{}", volume(&moved));
        let middle = centre(&moved).unwrap();
        assert!((middle[0] - 5.0).abs() < 1e-9, "{middle:?}");
        let (low, high) = extent(&moved).unwrap();
        assert!((high[1] - low[1] - 10.0).abs() < 1e-9, "{low:?} {high:?}");
        assert!((high[0] - low[0] - 4.0).abs() < 1e-9, "{low:?} {high:?}");
    }
}
