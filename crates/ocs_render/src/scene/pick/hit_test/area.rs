//! Picking wires with a box, a lasso or a fence.

use super::*;

fn projected_wire_triangle(
    wire: &WireModel,
    start: usize,
    pick_only: bool,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<[Point; 3]> {
    let (points, low) = if pick_only {
        (&wire.pick_tris, &wire.pick_tris_low)
    } else {
        (&wire.fill_tris, &wire.fill_tris_low)
    };
    let points = points.get(start..start + 3)?;
    let mut screen = [Point::ORIGIN; 3];
    for (offset, dst) in screen.iter_mut().enumerate() {
        *dst = projection::project_screen(
            view_rot,
            eye,
            bounds,
            mesh_vert(points[offset], low, start + offset),
        )?;
    }
    Some(screen)
}

fn projected_text_quad(
    wire: &WireModel,
    start: usize,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<[Point; 6]> {
    let vertices = wire.text_verts.get(start..start + 4)?;
    let mut screen = [Point::ORIGIN; 6];
    for (dst, offset) in screen.iter_mut().zip([0, 1, 2, 0, 2, 3]) {
        let vertex = vertices[offset];
        *dst = projection::project_screen(
            view_rot,
            eye,
            bounds,
            glam::DVec3::new(
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
                vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
            ),
        )?;
    }
    Some(screen)
}

fn triangle_crosses_box(triangle: [Point; 3], corners: [Point; 4]) -> bool {
    let min_x = corners[0].x;
    let min_y = corners[0].y;
    let max_x = corners[2].x;
    let max_y = corners[2].y;
    let inside_box =
        |point: Point| point.x >= min_x && point.x <= max_x && point.y >= min_y && point.y <= max_y;
    triangle.iter().copied().any(inside_box)
        || corners
            .iter()
            .copied()
            .any(|corner| point_in_polygon(corner, &triangle))
        || (0..3).any(|tri_edge| {
            let a = triangle[tri_edge];
            let b = triangle[(tri_edge + 1) % 3];
            (0..4).any(|box_edge| {
                segments_intersect(a, b, corners[box_edge], corners[(box_edge + 1) % 4])
            })
        })
}

fn triangle_crosses_polygon(triangle: [Point; 3], poly: &[Point]) -> bool {
    triangle
        .iter()
        .copied()
        .any(|point| point_in_polygon(point, poly))
        || poly
            .iter()
            .copied()
            .any(|point| point_in_polygon(point, &triangle))
        || (0..3)
            .any(|edge| segment_crosses_polygon(triangle[edge], triangle[(edge + 1) % 3], poly))
}

/// What an area selection covers on the screen.
trait PickArea {
    fn inside(&self, point: Point) -> bool;
    fn meets_segment(&self, a: Point, b: Point) -> bool;
    fn meets_triangle(&self, triangle: [Point; 3]) -> bool;
}

/// A selection box: its smallest and its largest corner.
#[derive(Clone, Copy)]
struct PickBox {
    min: Point,
    max: Point,
}

impl PickBox {
    fn corners(self) -> [Point; 4] {
        [
            self.min,
            Point { x: self.max.x, y: self.min.y },
            self.max,
            Point { x: self.min.x, y: self.max.y },
        ]
    }

    fn rect(self) -> [f32; 4] {
        [self.min.x, self.min.y, self.max.x, self.max.y]
    }
}

impl PickArea for PickBox {
    fn inside(&self, point: Point) -> bool {
        point.x >= self.min.x && point.x <= self.max.x && point.y >= self.min.y && point.y <= self.max.y
    }

    fn meets_segment(&self, a: Point, b: Point) -> bool {
        let corners = self.corners();
        self.inside(a)
            || self.inside(b)
            || (0..4).any(|edge| segments_intersect(a, b, corners[edge], corners[(edge + 1) % 4]))
    }

    fn meets_triangle(&self, triangle: [Point; 3]) -> bool {
        triangle_crosses_box(triangle, self.corners())
    }
}

impl PickArea for [Point] {
    fn inside(&self, point: Point) -> bool {
        point_in_polygon(point, self)
    }

    fn meets_segment(&self, a: Point, b: Point) -> bool {
        self.inside(a) || self.inside(b) || segment_crosses_polygon(a, b, self)
    }

    fn meets_triangle(&self, triangle: [Point; 3]) -> bool {
        triangle_crosses_polygon(triangle, self)
    }
}

/// The wires an area touches, from the primitives an index narrowed it to.
fn indexed_crossing_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    area: &(impl PickArea + ?Sized),
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::default();
    // One projection pair per segment, reading nothing but the wire, the view
    // and the area.
    let hit_name = |segment: &SegmentRef| -> Option<&'a str> {
        let wire = wires.source_wire(segment.wire)?;
        if wire.snap_only || wire.reference_only {
            return None;
        }
        let start = segment.start as usize;
        if start + 1 >= wire.points.len() {
            return None;
        }
        let (Some(a), Some(b)) = (
            projection::project_screen(
                view_rot,
                eye,
                bounds,
                wire_point_world(wire, start, view_rot, eye),
            ),
            projection::project_screen(
                view_rot,
                eye,
                bounds,
                wire_point_world(wire, start + 1, view_rot, eye),
            ),
        ) else {
            return None;
        };
        area.meets_segment(a, b).then_some(wire.name.as_str())
    };

    let mut wire_hit: Vec<bool> = Vec::new();
    fn mark(wire_hit: &mut Vec<bool>, wire: u32) {
        let index = wire as usize;
        if index >= wire_hit.len() {
            wire_hit.resize(index + 1, false);
        }
        wire_hit[index] = true;
    }
    fn already(wire_hit: &[bool], wire: u32) -> bool {
        wire_hit.get(wire as usize).copied().unwrap_or(false)
    }

    for segment in wires.segments().unwrap_or_default() {
        if already(&wire_hit, segment.wire) {
            continue;
        }
        if let Some(name) = hit_name(segment) {
            mark(&mut wire_hit, segment.wire);
            if seen.insert(name) {
                out.push(name);
            }
        }
    }
    for wire in wires
        .iter()
        .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
    {
        if !seen.contains(wire.name.as_str())
            && marker_segment_hit(wire, view_rot, eye, bounds, |a, b| area.meets_segment(a, b))
            && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
    for (triangles, pick_only) in [
        (wires.fill_triangles().unwrap_or_default(), false),
        (wires.pick_triangles().unwrap_or_default(), true),
    ] {
        for triangle in triangles {
            let Some(wire) = wires.source_wire(triangle.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if already(&wire_hit, triangle.wire) || seen.contains(wire.name.as_str()) {
                continue;
            }
            if projected_wire_triangle(
                wire,
                triangle.start as usize,
                pick_only,
                view_rot,
                eye,
                bounds,
            )
            .is_some_and(|triangle| area.meets_triangle(triangle))
            {
                mark(&mut wire_hit, triangle.wire);
                if seen.insert(wire.name.as_str()) {
                    out.push(wire.name.as_str());
                }
            }
        }
    }
    for glyph in wires.glyphs().unwrap_or_default() {
        let Some(wire) = wires.source_wire(glyph.wire) else {
            continue;
        };
        if wire.snap_only || wire.reference_only {
            continue;
        }
        if already(&wire_hit, glyph.wire) || seen.contains(wire.name.as_str()) {
            continue;
        }
        let Some(screen) = projected_text_quad(wire, glyph.start as usize, view_rot, eye, bounds)
        else {
            continue;
        };
        if [0usize, 3].into_iter().any(|offset| {
            area.meets_triangle([screen[offset], screen[offset + 1], screen[offset + 2]])
        }) && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
    points_only_hits(wires, area, view_rot, eye, bounds, &mut seen, &mut out);
    out
}

/// Degenerate point-only wires have no indexed segment or surface primitive.
fn points_only_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    area: &(impl PickArea + ?Sized),
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    seen: &mut HashSet<&'a str>,
    out: &mut Vec<&'a str>,
) {
    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only {
            continue;
        }
        if wire.points.len() >= 2
            || !wire.fill_tris.is_empty()
            || !wire.pick_tris.is_empty()
            || !wire.text_verts.is_empty()
            || seen.contains(wire.name.as_str())
        {
            continue;
        }
        if wire.points.iter().enumerate().any(|(index, &point)| {
            point[0].is_finite()
                && projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, index, view_rot, eye),
                )
                .is_some_and(|sp| area.inside(sp))
        }) && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
}


/// Wires the open polyline `fence` actually crosses.
///
/// The Fence selection mode draws a line through a drawing and takes whatever
/// it cuts. That is not the polygon test with `crossing` set: the polygon one
/// closes the point list back to its start and counts anything lying inside the
/// area that closure encloses, so a fence drawn past a group of objects would
/// sweep up everything behind it as well. Here the chain stays open and only a
/// real intersection counts. (#596)
pub fn poly_fence_hit<'a, W: WireSource + ?Sized>(
    fence: &[Point],
    wires: &'a W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    if fence.len() < 2 {
        return vec![];
    }
    let cuts = |a: Point, b: Point| {
        fence
            .windows(2)
            .any(|leg| segments_intersect(a, b, leg[0], leg[1]))
    };
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::default();
    // Indexed segments when the source has them (the same fast path the
    // polygon test uses), otherwise walk each wire's own points.
    if let Some(segments) = wires.segments() {
        for segment in segments {
            let Some(wire) = wires.source_wire(segment.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            let start = segment.start as usize;
            if start + 1 >= wire.points.len() || seen.contains(wire.name.as_str()) {
                continue;
            }
            let (Some(a), Some(b)) = (
                projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, start, view_rot, eye),
                ),
                projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, start + 1, view_rot, eye),
                ),
            ) else {
                continue;
            };
            if cuts(a, b) && seen.insert(wire.name.as_str()) {
                out.push(wire.name.as_str());
            }
        }
        for wire in wires
            .iter()
            .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
        {
            if !seen.contains(wire.name.as_str())
                && marker_segment_hit(wire, view_rot, eye, bounds, &cuts)
                && seen.insert(wire.name.as_str())
            {
                out.push(wire.name.as_str());
            }
        }
        return out;
    }
    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only {
            continue;
        }
        if wire.points.len() < 2 {
            continue;
        }
        let hit = (0..wire.points.len() - 1).any(|k| {
            let (Some(a), Some(b)) = (
                projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, k, view_rot, eye),
                ),
                projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, k + 1, view_rot, eye),
                ),
            ) else {
                return false;
            };
            cuts(a, b)
        });
        if hit && seen.insert(wire.name.as_str()) {
            out.push(wire.name.as_str());
        }
    }
    out
}

fn large_wire_screen_bounds(
    wire: &WireModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<[f32; 4]> {
    let aabb = wire.aabb;
    let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
        && view_rot.z_axis.y.abs() < 1e-9
        && view_rot.x_axis.w.abs() < 1e-9
        && view_rot.y_axis.w.abs() < 1e-9
        && view_rot.z_axis.w.abs() < 1e-9
        && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
    if !flat_ortho || wire.points.len() < 256 || wire.point_marker.is_some()
        || wire.world_width != 0.0 || !wire.taper_widths.is_empty()
        || !wire.text_verts.is_empty() || !wire.fill_tris.is_empty()
        || !wire.pick_tris.is_empty() || aabb == WireModel::UNBOUNDED_AABB
        || !aabb.iter().all(|v| v.is_finite())
    {
        return None;
    }
    let pad = aabb.iter().fold(1.0_f64, |m, v| m.max((*v as f64).abs()))
        * f32::EPSILON as f64 * 2.0;
    let corners = [
        (aabb[0] as f64 - pad, aabb[1] as f64 - pad),
        (aabb[2] as f64 + pad, aabb[1] as f64 - pad),
        (aabb[2] as f64 + pad, aabb[3] as f64 + pad),
        (aabb[0] as f64 - pad, aabb[3] as f64 + pad),
    ];
    let mut projected = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    for (x, y) in corners {
        let p = projection::project_screen(view_rot, eye, bounds, glam::DVec3::new(x, y, eye.z))?;
        projected[0] = projected[0].min(p.x);
        projected[1] = projected[1].min(p.y);
        projected[2] = projected[2].max(p.x);
        projected[3] = projected[3].max(p.y);
    }
    Some(projected)
}

fn large_wire_inside_box(
    wire: &WireModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    rect: [f32; 4],
) -> bool {
    large_wire_screen_bounds(wire, view_rot, eye, bounds).is_some_and(|b| {
        b[0] > rect[0] + 1.0 && b[1] > rect[1] + 1.0
            && b[2] < rect[2] - 1.0 && b[3] < rect[3] - 1.0
    })
}

/// Return the names of wires selected by a completed rectangular selection box.
///
/// - **Window mode** (`crossing = false`, left→right drag):
///   ALL projected points must lie inside the box.
/// - **Crossing mode** (`crossing = true`, right→left drag):
///   ANY projected point inside the box, OR any wire segment crosses the box
///   boundary (so large entities like viewport frames are caught even when
///   no corner falls inside the selection rectangle).
pub fn box_hit<W: WireSource + ?Sized>(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&str> {
    box_hit_clipped(corner_a, corner_b, crossing, wires, view_rot, eye, bounds, true)
}

/// [`box_hit`], clamping the box to the pane rectangle only when `clip`.
///
/// A floating viewport clips: the GPU scissored out what lies past its pane
/// (the hit-test wire set runs past the visible rect), so the box can't reach
/// it. Elsewhere the box keeps its off-screen part: a first corner placed
/// before a zoom or pan still selects everything between the corners.
#[allow(clippy::too_many_arguments)]
pub fn box_hit_clipped<W: WireSource + ?Sized>(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    clip: bool,
) -> Vec<&str> {
    let (pane_w, pane_h) = if clip {
        (bounds.width, bounds.height)
    } else {
        (f32::INFINITY, f32::INFINITY)
    };
    let pane_min = if clip { 0.0 } else { f32::NEG_INFINITY };
    let area = PickBox {
        min: Point {
            x: corner_a.x.min(corner_b.x).max(pane_min),
            y: corner_a.y.min(corner_b.y).max(pane_min),
        },
        max: Point {
            x: corner_a.x.max(corner_b.x).min(pane_w),
            y: corner_a.y.max(corner_b.y).min(pane_h),
        },
    };

    // A box clamped entirely off the pane holds nothing. A box with no width
    // or no height still selects what lies on it or crosses it, as in the
    // reference.
    if area.max.x < area.min.x || area.max.y < area.min.y {
        return vec![];
    }

    if crossing && wires.segments().is_some() {
        indexed_crossing_hits(wires, &area, view_rot, eye, bounds)
    } else if crossing {
        box_crossing_hits(wires, area, view_rot, eye, bounds)
    } else {
        box_window_hits(wires, area, view_rot, eye, bounds)
    }
}

/// The wires a crossing box touches, each tested whole.
fn box_crossing_hits<W: WireSource + ?Sized>(
    wires: &W,
    area: PickBox,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&str> {
    let corners = area.corners();
    let mut out = Vec::new();
    let mut seen = HashSet::default();
    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only || seen.contains(wire.name.as_str()) {
            continue;
        }
        if large_wire_inside_box(wire, view_rot, eye, bounds, area.rect()) {
            seen.insert(wire.name.as_str());
            out.push(wire.name.as_str());
            continue;
        }
        if large_wire_screen_bounds(wire, view_rot, eye, bounds).is_some_and(|b| {
            b[2] < area.min.x - 1.0 || b[0] > area.max.x + 1.0
                || b[3] < area.min.y - 1.0 || b[1] > area.max.y + 1.0
        }) {
            continue;
        }
        // Fallback: when wire has no line geometry (e.g. greek text emits
        // only fill_tris) treat the AABB rectangle as the hit-test shape
        // so low-LOD text stays selectable. See #19.
        let aabb_pts: Vec<[f32; 3]>;
        let empty_pts: [[f32; 3]; 0] = [];
        let pts: &[[f32; 3]] = if !wire.points.is_empty() {
            &wire.points
        } else if !wire.text_verts.is_empty() || !wire.fill_tris.is_empty() || !wire.pick_tris.is_empty() {
            &empty_pts
        } else if !wires.box_wires_only() && wire.aabb != WireModel::UNBOUNDED_AABB {
            let [ax, ay, bx, by] = wire.aabb;
            aabb_pts = vec![
                [ax, ay, 0.0],
                [bx, ay, 0.0],
                [bx, by, 0.0],
                [ax, by, 0.0],
                [ax, ay, 0.0],
            ];
            &aabb_pts
        } else {
            continue;
        };

        let mut hit = false;
        let mut prev: Option<Point> = None;

        for (i, &[px, py, pz]) in pts.iter().enumerate() {
            if px.is_nan() {
                prev = None;
                continue;
            }
            let world = if !wire.points.is_empty() {
                wire_point_world(wire, i, view_rot, eye)
            } else {
                glam::DVec3::new(f64::from(px), f64::from(py), f64::from(pz))
            };
            let Some(sp) = projection::project_screen(view_rot, eye, bounds, world) else {
                prev = None;
                continue;
            };
            if area.inside(sp) {
                hit = true;
            }
            if let Some(p0) = prev {
                if !hit {
                    hit = segments_intersect(p0, sp, corners[0], corners[1])
                        || segments_intersect(p0, sp, corners[1], corners[2])
                        || segments_intersect(p0, sp, corners[2], corners[3])
                        || segments_intersect(p0, sp, corners[3], corners[0]);
                }
            }
            prev = Some(sp);
            if hit {
                break;
            }
        }

        let triangle_hit = !hit && [(wire.fill_tris.len(), false), (wire.pick_tris.len(), true)]
            .into_iter().any(|(len, pick_only)| (0..len).step_by(3).any(|start| {
                projected_wire_triangle(wire, start, pick_only, view_rot, eye, bounds)
                    .is_some_and(|triangle| triangle_crosses_box(triangle, corners))
            }));

        let mut glyph_crosses = false;
        for start in (0..wire.text_verts.len()).step_by(4) {
            let Some(screen) = projected_text_quad(wire, start, view_rot, eye, bounds) else {
                continue;
            };
            if [0usize, 3].into_iter().any(|offset| {
                triangle_crosses_box(
                    [screen[offset], screen[offset + 1], screen[offset + 2]],
                    corners,
                )
            }) {
                glyph_crosses = true;
                break;
            }
        }

        if (hit || triangle_hit || glyph_crosses) && seen.insert(wire.name.as_str()) {
            out.push(wire.name.as_str());
        }
    }
    out
}

/// The wires that lie whole inside a window box.
fn box_window_hits<W: WireSource + ?Sized>(
    wires: &W,
    area: PickBox,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&str> {
    let mut qualified = Vec::new();
    let mut disqualified = HashSet::default();
    let mut seen = HashSet::default();

    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only {
            continue;
        }
        let name = wire.name.as_str();
        if disqualified.contains(name) {
            continue;
        }

        if large_wire_inside_box(wire, view_rot, eye, bounds, area.rect()) {
            if seen.insert(name) {
                qualified.push(name);
            }
            continue;
        }

        let aabb_pts: Vec<[f32; 3]>;
        let empty_pts: [[f32; 3]; 0] = [];
        let pts: &[[f32; 3]] = if !wire.points.is_empty() {
            &wire.points
        } else if !wire.text_verts.is_empty() {
            &empty_pts
        } else if wire.aabb != WireModel::UNBOUNDED_AABB {
            let [ax, ay, bx, by] = wire.aabb;
            aabb_pts = vec![
                [ax, ay, 0.0],
                [bx, ay, 0.0],
                [bx, by, 0.0],
                [ax, by, 0.0],
                [ax, ay, 0.0],
            ];
            &aabb_pts
        } else {
            continue;
        };

        let mut all_inside = true;
        let mut has_points = false;

        for (i, &[px, py, pz]) in pts.iter().enumerate() {
            if px.is_nan() {
                continue;
            }
            has_points = true;
            let world = if !wire.points.is_empty() {
                wire_point_world(wire, i, view_rot, eye)
            } else {
                glam::DVec3::new(f64::from(px), f64::from(py), f64::from(pz))
            };
            // A vertex behind the eye has no pixel of its own; the window
            // cannot contain the wire (#64).
            let Some(sp) = projection::project_screen(view_rot, eye, bounds, world) else {
                all_inside = false;
                break;
            };
            if !area.inside(sp) {
                all_inside = false;
                break;
            }
        }

        let glyphs_present = !wire.text_verts.is_empty();
        let mut glyphs_inside = true;
        if all_inside && glyphs_present {
            for start in (0..wire.text_verts.len()).step_by(4) {
                let Some(screen) = projected_text_quad(wire, start, view_rot, eye, bounds)
                else {
                    glyphs_inside = false;
                    break;
                };
                if !screen.iter().copied().all(|point| area.inside(point)) {
                    glyphs_inside = false;
                    break;
                }
            }
        }

        let has_geom = has_points || glyphs_present;
        if !has_geom {
            continue;
        }

        if all_inside && glyphs_inside {
            if seen.insert(name) {
                qualified.push(name);
            }
        } else {
            disqualified.insert(name);
        }
    }

    qualified.retain(|name| !disqualified.contains(name));
    qualified
}


// ── Polygon / lasso selection ─────────────────────────────────────────────

/// Return the names of wires selected by a freehand polygon lasso.
///
/// - **Window mode** (`crossing = false`): ALL projected points inside polygon.
/// - **Crossing mode** (`crossing = true`): ANY point inside OR any wire
///   segment crosses a polygon edge.
pub fn poly_hit<'a, W: WireSource + ?Sized>(
    poly: &[Point],
    crossing: bool,
    wires: &'a W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    if poly.len() < 3 {
        return vec![];
    }
    if crossing && wires.segments().is_some() {
        indexed_crossing_hits(wires, poly, view_rot, eye, bounds)
    } else if crossing {
        poly_crossing_hits(wires, poly, view_rot, eye, bounds)
    } else {
        poly_window_hits(wires, poly, view_rot, eye, bounds)
    }
}

/// The wires a crossing lasso touches, each tested whole.
fn poly_crossing_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    poly: &[Point],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut seen = HashSet::default();
    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only {
            continue;
        }
        // Same AABB fallback as `box_hit`: when a wire has no line
        // geometry (e.g. greek-LOD text emits only fill_tris) treat the
        // AABB rectangle as the hit-test shape so low-LOD text stays
        // selectable. See #19.
        let aabb_pts: Vec<[f32; 3]>;
        let empty_pts: [[f32; 3]; 0] = [];
        let pts: &[[f32; 3]] = if !wire.points.is_empty() {
            &wire.points
        } else if !wire.text_verts.is_empty() {
            &empty_pts
        } else if wire.aabb != WireModel::UNBOUNDED_AABB {
            let [ax, ay, bx, by] = wire.aabb;
            aabb_pts = vec![
                [ax, ay, 0.0],
                [bx, ay, 0.0],
                [bx, by, 0.0],
                [ax, by, 0.0],
                [ax, ay, 0.0],
            ];
            &aabb_pts
        } else {
            continue;
        };

        let mut hit = false;
        let mut prev: Option<Point> = None;

        for (i, &[px, py, pz]) in pts.iter().enumerate() {
            if px.is_nan() {
                prev = None;
                continue;
            }
            let world = if !wire.points.is_empty() {
                wire_point_world(wire, i, view_rot, eye)
            } else {
                glam::DVec3::new(f64::from(px), f64::from(py), f64::from(pz))
            };
            let Some(sp) = projection::project_screen(view_rot, eye, bounds, world) else {
                prev = None;
                continue;
            };
            if sp.x < 0.0 || sp.x > bounds.width || sp.y < 0.0 || sp.y > bounds.height {
                prev = None;
                continue;
            }
            if point_in_polygon(sp, poly) {
                hit = true;
            }
            if !hit {
                if let Some(p0) = prev {
                    if segment_crosses_polygon(p0, sp, poly) {
                        hit = true;
                    }
                }
            }
            prev = Some(sp);
        }

        let mut glyph_crosses = false;
        for start in (0..wire.text_verts.len()).step_by(4) {
            let Some(screen) = projected_text_quad(wire, start, view_rot, eye, bounds) else {
                continue;
            };
            if [0usize, 3].into_iter().any(|offset| {
                triangle_crosses_polygon(
                    [screen[offset], screen[offset + 1], screen[offset + 2]],
                    poly,
                )
            }) {
                glyph_crosses = true;
                break;
            }
        }

        if (hit || glyph_crosses) && seen.insert(wire.name.as_str()) {
            out.push(wire.name.as_str());
        }
    }
    out
}

/// The wires that lie whole inside a window lasso.
fn poly_window_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    poly: &[Point],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    let mut qualified = Vec::new();
    let mut disqualified = HashSet::default();
    let mut seen = HashSet::default();

    for wire in wires.iter() {
        if wire.snap_only || wire.reference_only {
            continue;
        }
        let aabb_pts: Vec<[f32; 3]>;
        let empty_pts: [[f32; 3]; 0] = [];
        let pts: &[[f32; 3]] = if !wire.points.is_empty() {
            &wire.points
        } else if !wire.text_verts.is_empty() {
            &empty_pts
        } else if wire.aabb != WireModel::UNBOUNDED_AABB {
            let [ax, ay, bx, by] = wire.aabb;
            aabb_pts = vec![
                [ax, ay, 0.0],
                [bx, ay, 0.0],
                [bx, by, 0.0],
                [ax, by, 0.0],
                [ax, ay, 0.0],
            ];
            &aabb_pts
        } else {
            continue;
        };

        let mut all_inside = true;
        let mut prev: Option<Point> = None;

        for (i, &[px, py, pz]) in pts.iter().enumerate() {
            if px.is_nan() {
                prev = None;
                continue;
            }
            let world = if !wire.points.is_empty() {
                wire_point_world(wire, i, view_rot, eye)
            } else {
                glam::DVec3::new(f64::from(px), f64::from(py), f64::from(pz))
            };
            let Some(sp) = projection::project_screen(view_rot, eye, bounds, world) else {
                all_inside = false;
                prev = None;
                continue;
            };
            // Reject points the GPU scissored out of a floating viewport so
            // the lasso can't reach clipped geometry. No-op in model space.
            if sp.x < 0.0 || sp.x > bounds.width || sp.y < 0.0 || sp.y > bounds.height {
                all_inside = false;
                prev = None;
                continue;
            }
            if !point_in_polygon(sp, poly) {
                all_inside = false;
            }
            prev = Some(sp);
        }

        let glyphs_present = !wire.text_verts.is_empty();
        let mut glyphs_inside = true;
        if all_inside && glyphs_present {
            for start in (0..wire.text_verts.len()).step_by(4) {
                let Some(screen) = projected_text_quad(wire, start, view_rot, eye, bounds)
                else {
                    glyphs_inside = false;
                    break;
                };
                if !screen.iter().copied().all(|point| {
                    point.x >= 0.0
                        && point.x <= bounds.width
                        && point.y >= 0.0
                        && point.y <= bounds.height
                        && point_in_polygon(point, poly)
                }) {
                    glyphs_inside = false;
                    break;
                }
            }
        }

        let has_geom = prev.is_some() || glyphs_present;
        if !has_geom {
            continue;
        }

        let name = wire.name.as_str();
        if all_inside && glyphs_inside {
            if seen.insert(name) {
                qualified.push(name);
            }
        } else {
            disqualified.insert(name);
        }
    }

    qualified.retain(|name| !disqualified.contains(name));
    qualified
}
