//! Screen-space helpers: projection, distances, and the extension of segments.

use super::*;

/// Snap to the extension of a ray beyond `origin` in `dir` direction.
/// Returns `None` if the cursor is not near the extension line.
pub(super) fn extension_snap(
    cursor_world: glam::DVec3,
    origin: glam::DVec3,
    dir: glam::DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    radius_px: f32,
) -> Option<glam::DVec3> {
    let len2 = dir.x * dir.x + dir.y * dir.y;
    if len2 < 1e-12 {
        return None;
    }
    let t = ((cursor_world.x - origin.x) * dir.x + (cursor_world.y - origin.y) * dir.y) / len2;
    if t.abs() < 0.05 {
        return None;
    } // Skip only the immediate endpoint itself; allow both directions
    let world_pt = glam::DVec3::new(origin.x + t * dir.x, origin.y + t * dir.y, origin.z);
    let screen_pt = world_to_screen(world_pt, view_rot, eye, bounds);
    let cursor_screen = world_to_screen(cursor_world, view_rot, eye, bounds);
    if dist2(screen_pt, cursor_screen) > radius_px * radius_px {
        return None;
    }
    Some(world_pt)
}

/// Find acquired endpoint(s) whose full support line contains `snapped`, returning
/// their screen positions for Extension guides. The captured ray set persists
/// after its source geometry leaves the cursor-local spatial query.
pub(super) fn extension_bases_screen(
    snapped: glam::DVec3,
    tracking_points: &[glam::DVec3],
    tracking_dirs: &[Vec<glam::DVec3>],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> (
    Option<Point>,
    Option<Point>,
    Option<(glam::DVec3, glam::DVec3)>,
) {
    let snapped_screen = world_to_screen(snapped, view_rot, eye, bounds);
    // Collect qualifying endpoints, off-ray distance measured in screen space so
    // the tolerance stays scale-independent at UTM coordinates (a world² test
    // would reject the crossing base once coordinates reach ~1e7).
    let mut found: Vec<(f32, glam::DVec3, glam::DVec3, Point)> = Vec::new();
    for (&origin, dirs) in tracking_points.iter().zip(tracking_dirs) {
        for &dir in dirs {
            let len2 = dir.x * dir.x + dir.y * dir.y;
            if len2 < 1e-12 {
                continue;
            }
            let t = ((snapped.x - origin.x) * dir.x + (snapped.y - origin.y) * dir.y) / len2;
            if t.abs() < 0.05 {
                continue;
            }
            let on = glam::DVec3::new(origin.x + t * dir.x, origin.y + t * dir.y, origin.z);
            let off = dist2(world_to_screen(on, view_rot, eye, bounds), snapped_screen);
            if off <= 4.0 {
                let base = world_to_screen(origin, view_rot, eye, bounds);
                found.push((off, origin, dir, base));
            }
        }
    }
    // Nearest-fit first, then keep up to two with distinct origins (collinear
    // segments sharing an endpoint must not draw the same guide twice).
    found.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut bases: [Option<Point>; 2] = [None, None];
    let mut origins: Vec<glam::DVec3> = Vec::new();
    let mut directions: Vec<glam::DVec3> = Vec::new();
    for (_, origin, dir, base) in found {
        if origins
            .iter()
            .any(|o| (*o - origin).length_squared() < 1e-12)
        {
            continue;
        }
        origins.push(origin);
        directions.push(dir);
        if bases[0].is_none() {
            bases[0] = Some(base);
        } else {
            bases[1] = Some(base);
            break;
        }
    }
    // `origins` is sorted nearest-fit first, so its head is the endpoint the
    // primary guide is drawn from — the one a typed distance measures along.
    (
        bases[0],
        bases[1],
        origins.first().copied().zip(directions.first().copied()),
    )
}

// ── Projection helpers ────────────────────────────────────────────────────

/// Project a world point to screen relative-to-eye: subtract the f64 eye first
/// so the result is precise at UTM-scale absolute coordinates (a full
/// view-projection with a ~1e7 translation cancels catastrophically in f32).
/// `view_rot` is the rotation-only view-projection (Camera::view_proj_rte).
pub(super) fn world_to_screen(
    world: glam::DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Point {
    let rel = (world - eye).as_vec3();
    let ndc = view_rot.project_point3(rel);
    Point::new(
        (ndc.x + 1.0) * 0.5 * bounds.width,
        (1.0 - ndc.y) * 0.5 * bounds.height,
    )
}

#[inline]
pub(super) fn dist2(a: Point, b: Point) -> f32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    dx * dx + dy * dy
}

/// Closest point on the 2D triangle (a, b, c) to `p`: the point, its squared
/// distance, and its barycentric weights for (a, b, c) so callers can lift
/// the result back to 3D. Used to land Nearest-to-face on a projected mesh
/// triangle.
pub fn closest_point_on_tri_2d(
    p: [f32; 2],
    a: [f32; 2],
    b: [f32; 2],
    c: [f32; 2],
) -> ([f32; 2], f32, [f32; 3]) {
    let close = |q: [f32; 2], w: [f32; 3]| {
        let dx = p[0] - q[0];
        let dy = p[1] - q[1];
        (q, dx * dx + dy * dy, w)
    };
    // Barycentric region tests (Real-Time Collision Detection §5.1.5).
    let ab = [b[0] - a[0], b[1] - a[1]];
    let ac = [c[0] - a[0], c[1] - a[1]];
    let ap = [p[0] - a[0], p[1] - a[1]];
    let d1 = ab[0] * ap[0] + ab[1] * ap[1];
    let d2 = ac[0] * ap[0] + ac[1] * ap[1];
    if d1 <= 0.0 && d2 <= 0.0 {
        return close(a, [1.0, 0.0, 0.0]);
    }
    let bp = [p[0] - b[0], p[1] - b[1]];
    let d3 = ab[0] * bp[0] + ab[1] * bp[1];
    let d4 = ac[0] * bp[0] + ac[1] * bp[1];
    if d3 >= 0.0 && d4 <= d3 {
        return close(b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return close([a[0] + v * ab[0], a[1] + v * ab[1]], [1.0 - v, v, 0.0]);
    }
    let cp = [p[0] - c[0], p[1] - c[1]];
    let d5 = ab[0] * cp[0] + ab[1] * cp[1];
    let d6 = ac[0] * cp[0] + ac[1] * cp[1];
    if d6 >= 0.0 && d5 <= d6 {
        return close(c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return close([a[0] + w * ac[0], a[1] + w * ac[1]], [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return close(
            [b[0] + w * (c[0] - b[0]), b[1] + w * (c[1] - b[1])],
            [0.0, 1.0 - w, w],
        );
    }
    // Inside: barycentric interpolation.
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    close(
        [a[0] + ab[0] * v + ac[0] * w, a[1] + ab[1] * v + ac[1] * w],
        [1.0 - v - w, v, w],
    )
}

/// Foot of the perpendicular from `base` onto the triangle (a, b, c):
/// `None` for degenerate triangles, a base already in the face plane
/// (perpendicular undefined), or a foot landing outside the triangle.
pub fn foot_on_triangle(
    base: glam::DVec3,
    a: glam::DVec3,
    b: glam::DVec3,
    c: glam::DVec3,
) -> Option<glam::DVec3> {
    let ab = b - a;
    let ac = c - a;
    let n = ab.cross(ac);
    let n2 = n.length_squared();
    if n2.partial_cmp(&1e-24) != Some(std::cmp::Ordering::Greater) {
        return None;
    }
    let dist = (base - a).dot(n) / n2.sqrt();
    if dist.abs() <= 1e-9 {
        return None;
    }
    let foot = base - n * ((base - a).dot(n) / n2);
    // Inside test via barycentric areas (tolerant sliver at the rim).
    let v0 = c - a;
    let v1 = b - a;
    let v2 = foot - a;
    let d00 = v0.dot(v0);
    let d01 = v0.dot(v1);
    let d11 = v1.dot(v1);
    let d20 = v2.dot(v0);
    let d21 = v2.dot(v1);
    let denom = d00 * d11 - d01 * d01;
    if denom.abs() <= 1e-24 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / denom;
    let w = (d00 * d21 - d01 * d20) / denom;
    if v >= -1e-9 && w >= -1e-9 && v + w <= 1.0 + 1e-9 {
        Some(foot)
    } else {
        None
    }
}

/// The nearest line / polyline segment under the cursor as (unit direction,
/// world point on it), within `aperture_px` in screen space, or None.
/// Tessellated curves (circle / arc / ellipse) are skipped — they carry a
/// Center snap hint and "parallel to a curve" is meaningless. Used to acquire
/// the Parallel-snap reference. (#277)
pub(super) fn nearest_segment<W: WireSource + ?Sized>(
    cursor_world: DVec3,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> Option<(DVec3, DVec3)> {
    let cs = world_to_screen(cursor_world, view_rot, eye, bounds);
    let mut best_d2 = aperture_px * aperture_px;
    let mut best: Option<(DVec3, DVec3)> = None;
    if let Some(segments) = indexed_segments(wires) {
        for segment in segments {
            let Some(wire) = wires.source_wire(segment.wire) else {
                continue;
            };
            if wire
                .snap_pts
                .iter()
                .any(|(_, h)| matches!(h, SnapHint::Center))
            {
                continue;
            }
            let sa = world_to_screen(segment.a, view_rot, eye, bounds);
            let sb = world_to_screen(segment.b, view_rot, eye, bounds);
            let d2 = dist2_to_segment(cs, sa, sb);
            if d2 < best_d2 {
                let dx = segment.b.x - segment.a.x;
                let dy = segment.b.y - segment.a.y;
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-9 {
                    best_d2 = d2;
                    let dir = DVec3::new(dx / l, dy / l, 0.0);
                    let np = nearest_on_segment(cursor_world, segment.a, segment.b);
                    best = Some((dir, np));
                }
            }
        }
        return best;
    }
    for wire in wires.iter() {
        if wire
            .snap_pts
            .iter()
            .any(|(_, h)| matches!(h, SnapHint::Center))
        {
            continue; // circle / arc / ellipse — no meaningful parallel
        }
        for i in 0..wire.points.len().saturating_sub(1) {
            let a = wp_f64(wire, i);
            let b = wp_f64(wire, i + 1);
            if !a.x.is_finite() || !b.x.is_finite() {
                continue;
            }
            let sa = world_to_screen(a, view_rot, eye, bounds);
            let sb = world_to_screen(b, view_rot, eye, bounds);
            let d2 = dist2_to_segment(cs, sa, sb);
            if d2 < best_d2 {
                let dx = b.x - a.x;
                let dy = b.y - a.y;
                let l = (dx * dx + dy * dy).sqrt();
                if l > 1e-9 {
                    best_d2 = d2;
                    let dir = DVec3::new(dx / l, dy / l, 0.0);
                    let np = nearest_on_segment(cursor_world, a, b);
                    best = Some((dir, np));
                }
            }
        }
    }
    best
}

/// Perpendicular screen-space distance (px) from world point `q` to the infinite
/// line through `line_pt` along `line_dir`. Used to tell whether a hovered line
/// is the acquired parallel reference (same line) regardless of zoom. (#277)
pub(super) fn screen_perp_dist(
    q: DVec3,
    line_pt: DVec3,
    line_dir: DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> f32 {
    let sq = world_to_screen(q, view_rot, eye, bounds);
    let s0 = world_to_screen(line_pt, view_rot, eye, bounds);
    let s1 = world_to_screen(line_pt + line_dir, view_rot, eye, bounds);
    let ex = s1.x - s0.x;
    let ey = s1.y - s0.y;
    let l = (ex * ex + ey * ey).sqrt();
    if l < 1e-6 {
        return dist2(sq, s0).sqrt();
    }
    (ex * (sq.y - s0.y) - ey * (sq.x - s0.x)).abs() / l
}

/// Squared distance from point p to line segment [a, b] in screen space.
pub(super) fn dist2_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        let ex = p.x - a.x;
        let ey = p.y - a.y;
        return ex * ex + ey * ey;
    }
    let t = ((p.x - a.x) * dx + (p.y - a.y) * dy) / len2;
    let t = t.clamp(0.0, 1.0);
    let nx = a.x + t * dx - p.x;
    let ny = a.y + t * dy - p.y;
    nx * nx + ny * ny
}

/// Parameter t ∈ [0,1] of the closest point on segment [a,b] to p.
pub(super) fn t_on_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return 0.0;
    }
    (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0)
}
