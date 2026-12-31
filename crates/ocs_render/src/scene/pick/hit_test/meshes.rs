//! Picking solids and other meshes: by edge, by face, and by box or lasso.

use super::*;

/// The entity a set of meshes belongs to, the set, and which of its LODs to hit.
type MeshPickItem<'a> = (Handle, &'a MeshLodSet, usize);

pub type MeshEdgePickItem<'a> = (
    Handle,
    &'a [[f32; 3]],
    &'a [[f32; 3]],
    Option<document::types::Transform>,
);

/// Return the closest solid whose actual B-rep feature edge passes through the
/// cursor aperture. Normal selection uses this path so a shaded body's broad
/// triangle faces do not turn its entire interior into a pick target. Commands
/// that deliberately acquire a face continue to use [`mesh_click_hit`].
pub fn mesh_edge_click_hit<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshEdgePickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    tolerance_px: f32,
) -> Option<Handle> {
    mesh_edge_click_result(cursor, meshes, view_rot, eye, bounds, tolerance_px)
        .map(|(_, _, handle)| handle)
}

/// Like [`mesh_edge_click_hit`] but returns every solid with an edge in the
/// aperture, nearest first. A solid drawn by several meshes can repeat.
pub fn mesh_edge_hits_all<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshEdgePickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    tolerance_px: f32,
) -> Vec<Handle> {
    let mut hits: Vec<(f32, f32, Handle)> = meshes
        .filter_map(|mesh| {
            let mesh = std::iter::once(mesh);
            mesh_edge_click_result(cursor, mesh, view_rot, eye, bounds, tolerance_px)
        })
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    hits.into_iter().map(|(_, _, handle)| handle).collect()
}

/// How far a plan point lies from the nearest feature edge of a mesh, seen
/// from above. `None` for a mesh without edges.
pub fn mesh_edge_plan_distance(mesh: MeshEdgePickItem<'_>, point: glam::DVec2) -> Option<f64> {
    let (_, edges, edges_low, transform) = mesh;
    let model = transform.map(|t| codec_matrix(&t));
    let plan_point = |index: usize| {
        let high = glam::Vec3::from(edges[index]).as_dvec3();
        let low = glam::Vec3::from(edges_low.get(index).copied().unwrap_or([0.0; 3])).as_dvec3();
        let local = high + low;
        model.map_or(local, |matrix| matrix.transform_point3(local)).truncate()
    };
    (0..edges.len() / 2)
        .filter_map(|pair| {
            let (from, to) = (plan_point(2 * pair), plan_point(2 * pair + 1));
            let along = to - from;
            let t = ((point - from).dot(along) / along.length_squared().max(1e-24)).clamp(0.0, 1.0);
            let distance = (from + along * t).distance(point);
            distance.is_finite().then_some(distance)
        })
        .min_by(f64::total_cmp)
}

/// Whether nothing inside the world box `low`–`high` can show within
/// `tolerance_px` of the cursor, so what it holds need not be searched.
/// `false` whenever that is not certain: a box with no size or no finite
/// corner, or one that reaches behind the eye.
pub fn box_misses_cursor(
    low: [f64; 3],
    high: [f64; 3],
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    tolerance_px: f32,
) -> bool {
    let (low, high) = (glam::DVec3::from(low), glam::DVec3::from(high));
    let size = (high - low).length();
    if !(low.is_finite() && high.is_finite() && low.cmple(high).all() && size > 0.0) {
        return false;
    }
    // Edges and isolines may stand a chord off the triangles the box is of,
    // and the box may be rounded to f32.
    let slack = glam::DVec3::splat(size * 0.01) + (low.abs().max(high.abs())) * 1e-6;
    let corners = [low - slack, high + slack];
    let mut shown = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for corner in 0..8usize {
        let at = |axis: usize| corners[(corner >> axis) & 1][axis];
        let world = glam::DVec3::new(at(0), at(1), at(2));
        let Some(point) = projection::project_screen(view_rot, eye, bounds, world) else {
            return false;
        };
        shown[0] = shown[0].min(point.x);
        shown[1] = shown[1].min(point.y);
        shown[2] = shown[2].max(point.x);
        shown[3] = shown[3].max(point.y);
    }
    let reach = tolerance_px.max(1.0) + 1.0;
    cursor.x < shown[0] - reach
        || cursor.y < shown[1] - reach
        || cursor.x > shown[2] + reach
        || cursor.y > shown[3] + reach
}

fn mesh_edge_click_result<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshEdgePickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    tolerance_px: f32,
) -> Option<(f32, f32, Handle)> {
    if cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height {
        return None;
    }
    let tolerance = tolerance_px.max(1.0);
    let mut best: Option<(f32, f32, Handle)> = None;
    for (handle, edges, edges_low, transform) in meshes {
        if edges.len() < 2 {
            continue;
        }
        let model = transform.map(|t| codec_matrix(&t));
        if model.is_some_and(|matrix| !matrix.is_finite() || matrix.determinant().abs() <= 1e-18) {
            continue;
        }
        for pair_start in (0..edges.len() - 1).step_by(2) {
            let world_point = |index: usize| {
                let hi = edges[index];
                let low = edges_low.get(index).copied().unwrap_or([0.0; 3]);
                let local = glam::DVec3::new(
                    hi[0] as f64 + low[0] as f64,
                    hi[1] as f64 + low[1] as f64,
                    hi[2] as f64 + low[2] as f64,
                );
                model.map_or(local, |matrix| matrix.transform_point3(local))
            };
            let first = world_point(pair_start);
            let second = world_point(pair_start + 1);
            if !first.is_finite() || !second.is_finite() {
                continue;
            }
            // Either endpoint behind the eye mirrors the edge across the
            // screen. Drop it rather than hit a mirrored pixel; an edge that
            // straddles the eye plane loses its visible near part (#64).
            let (Some(first_ndc), Some(second_ndc)) = (
                projection::project_ndc(view_rot, eye, first),
                projection::project_ndc(view_rot, eye, second),
            ) else {
                continue;
            };
            let to_screen = |point: glam::Vec3| {
                Point::new(
                    (point.x + 1.0) * 0.5 * bounds.width,
                    (1.0 - point.y) * 0.5 * bounds.height,
                )
            };
            let distance =
                dist_point_to_segment(cursor, to_screen(first_ndc), to_screen(second_ndc));
            if distance > tolerance {
                continue;
            }
            let depth = (first_ndc.z + second_ndc.z) * 0.5;
            let replace = best.is_none_or(|(best_distance, best_depth, _)| {
                distance + 1e-4 < best_distance
                    || ((distance - best_distance).abs() <= 1e-4 && depth < best_depth)
            });
            if replace {
                best = Some((distance, depth, handle));
            }
        }
    }
    best
}

pub fn mesh_click_hit<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<Handle> {
    mesh_click_result(cursor, meshes, view_rot, eye, bounds).map(|(_, handle, _)| handle)
}

/// Like [`mesh_click_hit`] but returns every solid with a face under the
/// cursor, nearest to the eye first. A solid drawn by several meshes can
/// repeat.
pub fn mesh_hits_all<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Handle> {
    let mut hits: Vec<(f64, Handle)> = meshes
        .filter_map(|mesh| mesh_click_result(cursor, std::iter::once(mesh), view_rot, eye, bounds))
        .map(|(distance, handle, _)| (distance, handle))
        .collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter().map(|(_, handle)| handle).collect()
}

pub fn mesh_click_point<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<glam::DVec3> {
    mesh_click_result(cursor, meshes, view_rot, eye, bounds).map(|(_, _, point)| point)
}

/// The nearest mesh under the cursor and where the pick ray meets it.
pub fn mesh_click_handle_point<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<(Handle, glam::DVec3)> {
    mesh_click_result(cursor, meshes, view_rot, eye, bounds)
        .map(|(_, handle, point)| (handle, point))
}

/// The world-space pick ray under `cursor`: its near-plane origin and unit
/// direction. `None` when the projection is degenerate.
pub fn pick_ray(
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<(glam::DVec3, glam::DVec3)> {
    let ndc = glam::Vec3::new(
        cursor.x / bounds.width * 2.0 - 1.0,
        1.0 - cursor.y / bounds.height * 2.0,
        0.0,
    );
    let inverse_view = view_rot.inverse();
    let near = eye + inverse_view.project_point3(ndc).as_dvec3();
    let far = eye
        + inverse_view
            .project_point3(glam::Vec3::new(ndc.x, ndc.y, 1.0))
            .as_dvec3();
    let direction = (far - near).normalize_or_zero();
    if !near.is_finite() || !direction.is_finite() || direction.length_squared() < 1e-18 {
        return None;
    }
    Some((near, direction))
}

/// The nearest drawn surface under `cursor` — a solid/mesh face or a wire's
/// shaded triangles (3DFACE, filled SOLID, thickness walls) — and where the
/// pick ray meets it.
pub fn surface_click_point<'a, W: WireSource + ?Sized>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<glam::DVec3> {
    let (near, direction) = pick_ray(cursor, view_rot, eye, bounds)?;
    let mut best = mesh_click_result(cursor, meshes, view_rot, eye, bounds)
        .map(|(distance, _, point)| (distance, point));
    let mut test = |tris: &[[f32; 3]], low: &[[f32; 3]], start: usize| {
        let Some(tri) = tris.get(start..start + 3) else {
            return;
        };
        let corner = |k: usize| {
            let [lx, ly, lz] = low.get(start + k).copied().unwrap_or([0.0; 3]);
            glam::DVec3::new(
                tri[k][0] as f64 + lx as f64,
                tri[k][1] as f64 + ly as f64,
                tri[k][2] as f64 + lz as f64,
            )
        };
        if let Some(t) = ray_triangle(near, direction, corner(0), corner(1), corner(2)) {
            if best.is_none_or(|(current, _)| t < current) {
                best = Some((t, near + direction * t));
            }
        }
    };
    let surface = |wire: &WireModel| !wire.snap_only && !wire.reference_only;
    match (wires.fill_triangles(), wires.pick_triangles()) {
        (Some(fills), Some(walls)) => {
            for (triangle, pick_only) in fills
                .iter()
                .map(|t| (t, false))
                .chain(walls.iter().map(|t| (t, true)))
            {
                let Some(wire) = wires.source_wire(triangle.wire).filter(|w| surface(w)) else {
                    continue;
                };
                let (tris, low) = if pick_only {
                    (&wire.pick_tris, &wire.pick_tris_low)
                } else {
                    (&wire.fill_tris, &wire.fill_tris_low)
                };
                test(tris, low, triangle.start as usize);
            }
        }
        _ => {
            for wire in wires.iter().filter(|w| surface(w)) {
                for (tris, low) in [
                    (&wire.fill_tris, &wire.fill_tris_low),
                    (&wire.pick_tris, &wire.pick_tris_low),
                ] {
                    for start in (0..tris.len() / 3).map(|k| k * 3) {
                        test(tris, low, start);
                    }
                }
            }
        }
    }
    best.map(|(_, point)| point)
}

fn mesh_click_result<'a>(
    cursor: Point,
    meshes: impl Iterator<Item = MeshPickItem<'a>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<(f64, Handle, glam::DVec3)> {
    let profile = crate::perf::enabled().then(iced::time::Instant::now);
    let mut set_count = 0usize;
    let mut bound_hits = 0usize;
    let mut exact_triangles = 0usize;
    let (near, world_direction) = pick_ray(cursor, view_rot, eye, bounds)?;
    let mut best: Option<(f64, Handle, glam::DVec3)> = None;
    for (handle, set, lod) in meshes {
        let Some(mesh) = set.geometry_lods().get(lod) else {
            continue;
        };
        let Some(aabb) = crate::scene::mesh_interaction_aabb(set) else {
            continue;
        };
        set_count += 1;
        let Some((near_t, _)) = ray_aabb(near, world_direction, aabb) else {
            continue;
        };
        bound_hits += 1;
        exact_triangles += mesh.indices.len() / 3;
        if best.is_some_and(|(distance, _, _)| near_t > distance) {
            continue;
        }
        let model = set.instance_transform.map(|t| codec_matrix(&t));
        let (origin, direction) = if let Some(model) = model {
            if !model.is_finite() || model.determinant().abs() <= 1e-18 {
                continue;
            }
            let inverse = model.inverse();
            let origin = inverse.transform_point3(near);
            let direction = inverse
                .transform_vector3(world_direction)
                .normalize_or_zero();
            (origin, direction)
        } else {
            (near, world_direction)
        };
        if direction.length_squared() < 1e-18 {
            continue;
        }
        // Built on first use: only for a mesh whose box the ray meets.
        let local_t = if let Some(bvh) = set.geometry_triangle_bvh(lod) {
            use parry3d_f64::math::Vector;
            use parry3d_f64::query::Ray;

            let ray = Ray::new(
                Vector::new(origin.x, origin.y, origin.z),
                Vector::new(direction.x, direction.y, direction.z),
            );
            bvh.cast_ray(&ray, f64::INFINITY, |tri_idx, best_so_far| {
                let start = (tri_idx as usize) * 3;
                let triangle = mesh.indices.get(start..start + 3)?;
                let t = ray_triangle(
                    origin,
                    direction,
                    mesh_vert(
                        mesh.verts[triangle[0] as usize],
                        &mesh.verts_low,
                        triangle[0] as usize,
                    ),
                    mesh_vert(
                        mesh.verts[triangle[1] as usize],
                        &mesh.verts_low,
                        triangle[1] as usize,
                    ),
                    mesh_vert(
                        mesh.verts[triangle[2] as usize],
                        &mesh.verts_low,
                        triangle[2] as usize,
                    ),
                )?;
                (t < best_so_far).then_some(t)
            })
            .map(|(_, t)| t)
        } else {
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|triangle| {
                    ray_triangle(
                        origin,
                        direction,
                        mesh_vert(
                            mesh.verts[triangle[0] as usize],
                            &mesh.verts_low,
                            triangle[0] as usize,
                        ),
                        mesh_vert(
                            mesh.verts[triangle[1] as usize],
                            &mesh.verts_low,
                            triangle[1] as usize,
                        ),
                        mesh_vert(
                            mesh.verts[triangle[2] as usize],
                            &mesh.verts_low,
                            triangle[2] as usize,
                        ),
                    )
                })
                .min_by(f64::total_cmp)
        };
        if let Some(local_t) = local_t {
            let local_hit = origin + direction * local_t;
            let world_hit = model.map_or(local_hit, |model| model.transform_point3(local_hit));
            let distance = (world_hit - near).dot(world_direction);
            if distance >= 0.0 && best.is_none_or(|(current, _, _)| distance < current) {
                best = Some((distance, handle, world_hit));
            }
        }
    }
    if let Some(started) = profile {
        crate::perf_record!(
            "[perf] mesh-ray {:>7.1}ms sets={} bounds={} source_triangles={}",
            started.elapsed().as_secs_f64() * 1000.0,
            set_count,
            bound_hits,
            exact_triangles,
        );
    }
    best
}

fn ray_aabb(origin: glam::DVec3, direction: glam::DVec3, aabb: [f64; 6]) -> Option<(f64, f64)> {
    let mut near = 0.0_f64;
    let mut far = f64::INFINITY;
    for axis in 0..3 {
        let origin = origin[axis];
        let direction = direction[axis];
        if direction.abs() <= 1e-18 {
            if origin < aabb[axis] || origin > aabb[axis + 3] {
                return None;
            }
            continue;
        }
        let first = (aabb[axis] - origin) / direction;
        let second = (aabb[axis + 3] - origin) / direction;
        near = near.max(first.min(second));
        far = far.min(first.max(second));
        if far < near {
            return None;
        }
    }
    Some((near, far))
}

fn ray_triangle(
    origin: glam::DVec3,
    direction: glam::DVec3,
    a: glam::DVec3,
    b: glam::DVec3,
    c: glam::DVec3,
) -> Option<f64> {
    let edge1 = b - a;
    let edge2 = c - a;
    let cross = direction.cross(edge2);
    let determinant = edge1.dot(cross);
    if determinant.abs() <= 1e-12 {
        return None;
    }
    let inverse = determinant.recip();
    let offset = origin - a;
    let u = offset.dot(cross) * inverse;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = offset.cross(edge1);
    let v = direction.dot(q) * inverse;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = edge2.dot(q) * inverse;
    (distance >= 0.0).then_some(distance)
}

/// Reconstruct a mesh vertex's absolute f64 position from its high/low pair —
/// without the low residual the f32 high alone is ~0.5 m off at UTM scale and
/// box / lasso / face selection lands on the wrong place.
#[inline]
pub(super) fn mesh_vert(hi: [f32; 3], low: &[[f32; 3]], i: usize) -> glam::DVec3 {
    let l = low.get(i).copied().unwrap_or([0.0; 3]);
    glam::DVec3::new(
        hi[0] as f64 + l[0] as f64,
        hi[1] as f64 + l[1] as f64,
        hi[2] as f64 + l[2] as f64,
    )
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// Mesh vertices projected to the screen by the box and lasso tests, so a
    /// test can tell how many solids a selection had to look into.
    pub static MESH_VERTS_PROJECTED: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
    /// Makes the box and lasso tests look at the vertices of every solid, as
    /// they did before a solid's box could tell: the parity reference.
    pub static EVERY_VERTEX: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How far, in pixels, what a solid's box spans on the screen must stay from
/// the edges of a selection for the box to tell. The projection rounds by
/// far less; a solid nearer an edge than this has its vertices looked at.
const BOUNDS_CLEARANCE_PX: f32 = 1.0;
/// Added to the clearance for each pixel of the largest coordinate compared,
/// for spans far off the screen, where the projection rounds by more.
const BOUNDS_CLEARANCE_SHARE: f32 = 1e-4;
/// A box whose nearest corner is this share of its farthest one from the eye
/// plane comes too near it to tell: a vertex in it may round onto the plane.
const BOUNDS_NEAR_EYE_SHARE: f32 = 1e-3;

/// The box around the vertices of `mesh`, in the mesh's own coordinates, or
/// `None` when it has no vertex or one that is not finite.
pub fn mesh_local_box(mesh: &MeshModel) -> Option<[glam::DVec3; 2]> {
    let mut lo = glam::DVec3::splat(f64::INFINITY);
    let mut hi = glam::DVec3::splat(f64::NEG_INFINITY);
    for (i, &vert) in mesh.verts.iter().enumerate() {
        let point = mesh_vert(vert, &mesh.verts_low, i);
        if !point.is_finite() {
            return None;
        }
        lo = lo.min(point);
        hi = hi.max(point);
    }
    (!mesh.verts.is_empty()).then_some([lo, hi])
}

/// The screen rectangle spanned by the corners of a solid's box once its
/// reference has placed them, as `[min x, min y, max x, max y]`. `None` when
/// a corner is on or behind the eye plane, or the box comes near it.
///
/// In front of the eye a projection keeps a box convex, so every vertex in
/// the box lands inside what its corners span.
fn bounds_screen_span(
    local: &[glam::DVec3; 2],
    transform: Option<document::types::Transform>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<[f32; 4]> {
    let mut span = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let (mut near, mut far) = (f32::INFINITY, f32::NEG_INFINITY);
    for corner in 0..8usize {
        let of = |axis: usize| local[(corner >> axis) & 1];
        let point = glam::DVec3::new(of(0).x, of(1).y, of(2).z);
        // Placed as `project_mesh_verts` places a vertex.
        let point = transform.map_or(point, |transform| {
            let point = transform.apply(document::types::Vector3::new(point.x, point.y, point.z));
            glam::DVec3::new(point.x, point.y, point.z)
        });
        let (screen, depth) = projection::project_screen_w(view_rot, eye, bounds, point)?;
        span[0] = span[0].min(screen.x);
        span[1] = span[1].min(screen.y);
        span[2] = span[2].max(screen.x);
        span[3] = span[3].max(screen.y);
        near = near.min(depth);
        far = far.max(depth);
    }
    (near > far * BOUNDS_NEAR_EYE_SHARE).then_some(span)
}

fn bounds_clearance(compared: &[f32]) -> f32 {
    let reach = compared.iter().fold(0.0f32, |reach, value| reach.max(value.abs()));
    BOUNDS_CLEARANCE_PX + reach * BOUNDS_CLEARANCE_SHARE
}

/// What a selection box does with a solid, told from the box around the
/// solid's vertices and not from the vertices: `Some(true)` when the solid
/// lies inside the selection box, `Some(false)` when it lies outside it, and
/// `None` when it reaches an edge of the box or cannot be placed, so that its
/// vertices have to be looked at. The answer is the same for a window and for
/// a crossing box: inside, every vertex is; outside, none is, and no corner of
/// the box can be inside the solid.
pub fn box_hit_from_bounds(
    a: Point,
    b: Point,
    local: &[glam::DVec3; 2],
    transform: Option<document::types::Transform>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<bool> {
    #[cfg(any(test, feature = "test-hooks"))]
    if EVERY_VERTEX.with(std::cell::Cell::get) {
        return None;
    }
    let span = bounds_screen_span(local, transform, view_rot, eye, bounds)?;
    let (min_x, max_x) = (a.x.min(b.x), a.x.max(b.x));
    let (min_y, max_y) = (a.y.min(b.y), a.y.max(b.y));
    let clear = bounds_clearance(&[span[0], span[1], span[2], span[3], min_x, max_x, min_y, max_y]);
    if span[0] >= min_x + clear
        && span[2] <= max_x - clear
        && span[1] >= min_y + clear
        && span[3] <= max_y - clear
    {
        return Some(true);
    }
    if span[2] < min_x - clear
        || span[0] > max_x + clear
        || span[3] < min_y - clear
        || span[1] > max_y + clear
    {
        return Some(false);
    }
    None
}

/// Whether a lasso misses a solid, told from the box around the solid's
/// vertices: what the box spans on the screen lies clear of the rectangle
/// around the lasso, so no vertex is inside the lasso and no point of the
/// lasso inside the solid. `false` when that cannot be told.
pub fn poly_misses_bounds(
    poly: &[Point],
    local: &[glam::DVec3; 2],
    transform: Option<document::types::Transform>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    #[cfg(any(test, feature = "test-hooks"))]
    if EVERY_VERTEX.with(std::cell::Cell::get) {
        return false;
    }
    if poly.len() < 3
        || poly
            .iter()
            .any(|point| !point.x.is_finite() || !point.y.is_finite())
    {
        return false;
    }
    let Some(span) = bounds_screen_span(local, transform, view_rot, eye, bounds) else {
        return false;
    };
    let mut around = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for point in poly {
        around[0] = around[0].min(point.x);
        around[1] = around[1].min(point.y);
        around[2] = around[2].max(point.x);
        around[3] = around[3].max(point.y);
    }
    let clear = bounds_clearance(&[
        span[0], span[1], span[2], span[3], around[0], around[1], around[2], around[3],
    ]);
    span[2] < around[0] - clear
        || span[0] > around[2] + clear
        || span[3] < around[1] - clear
        || span[1] > around[3] + clear
}

/// Project a mesh's vertices to screen space. `None` for a vertex the eye-plane
/// guard rejects: its raw projection would be a mirrored pixel that the box or
/// lasso must not reach (#64).
fn project_mesh_verts(
    mesh: &MeshModel,
    transform: Option<document::types::Transform>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Option<Point>> {
    #[cfg(any(test, feature = "test-hooks"))]
    MESH_VERTS_PROJECTED.with(|count| count.set(count.get() + mesh.verts.len()));
    mesh.verts
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            let point = mesh_vert(w, &mesh.verts_low, i);
            let point = transform.map_or(point, |transform| {
                let point =
                    transform.apply(document::types::Vector3::new(point.x, point.y, point.z));
                glam::DVec3::new(point.x, point.y, point.z)
            });
            projection::project_screen(view_rot, eye, bounds, point)
        })
        .collect()
}

/// True when any of `mesh`'s projected triangles contains one of `pts`
/// (used so a crossing box / lasso entirely inside a solid still selects it).
fn mesh_covers_any(proj: &[Option<Point>], indices: &[u32], pts: &[Point]) -> bool {
    for tri in indices.as_chunks::<3>().0 {
        let (Some(a), Some(b), Some(c)) = (
            proj[tri[0] as usize],
            proj[tri[1] as usize],
            proj[tri[2] as usize],
        ) else {
            continue;
        };
        let triangle = [a, b, c];
        if pts.iter().any(|p| point_in_polygon(*p, &triangle)) {
            return true;
        }
    }
    false
}

/// Solid (mesh) handles caught by a rectangular selection box. Window mode
/// (`crossing == false`) needs every projected vertex inside the box;
/// crossing mode needs any vertex inside, or the box to sit inside the solid.
pub fn mesh_box_hit<'a>(
    a: Point,
    b: Point,
    crossing: bool,
    meshes: impl Iterator<Item = (Handle, &'a MeshModel, Option<document::types::Transform>)>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Handle> {
    let (min_x, max_x) = (a.x.min(b.x), a.x.max(b.x));
    let (min_y, max_y) = (a.y.min(b.y), a.y.max(b.y));
    let in_box = |p: &Point| p.x >= min_x && p.x <= max_x && p.y >= min_y && p.y <= max_y;
    let corners = [
        Point::new(min_x, min_y),
        Point::new(max_x, min_y),
        Point::new(max_x, max_y),
        Point::new(min_x, max_y),
    ];
    let mut out = Vec::new();
    for (h, mesh, transform) in meshes {
        let proj = project_mesh_verts(mesh, transform, view_rot, eye, bounds);
        if proj.is_empty() {
            continue;
        }
        let hit = if crossing {
            proj.iter().flatten().any(in_box) || mesh_covers_any(&proj, &mesh.indices, &corners)
        } else {
            proj.iter().all(|p| p.is_some_and(|p| in_box(&p)))
        };
        if hit {
            out.push(h);
        }
    }
    out
}

/// Solid (mesh) handles caught by a lasso polygon. Window mode needs every
/// projected vertex inside the lasso; crossing mode needs any vertex inside,
/// or the lasso to sit inside the solid.
pub fn mesh_poly_hit<'a>(
    poly: &[Point],
    crossing: bool,
    meshes: impl Iterator<Item = (Handle, &'a MeshModel, Option<document::types::Transform>)>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Handle> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (h, mesh, transform) in meshes {
        let proj = project_mesh_verts(mesh, transform, view_rot, eye, bounds);
        if proj.is_empty() {
            continue;
        }
        let hit = if crossing {
            proj.iter().flatten().any(|p| point_in_polygon(*p, poly))
                || mesh_covers_any(&proj, &mesh.indices, poly)
        } else {
            proj.iter()
                .all(|p| p.is_some_and(|p| point_in_polygon(p, poly)))
        };
        if hit {
            out.push(h);
        }
    }
    out
}
