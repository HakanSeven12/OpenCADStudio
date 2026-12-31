//! CPU-side hit-testing for wire geometry.
//!
//! All tests are performed in **screen space** — wire vertices are projected
//! to 2-D pixel coordinates, then compared against the cursor or selection box.
//! This matches the visual result the user sees.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use document::Handle;
use glam::Mat4;
use iced::{Point, Rectangle};

use crate::scene::model::solid_history::codec_matrix;
use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
use crate::scene::model::wire_model::WireModel;
use crate::snap::wire_source::{SegmentRef, WireSource};
use crate::scene::view::projection;
use crate::par::prelude::*;

mod meshes;
mod area;
mod click;
mod hatches;
pub use meshes::*;
pub use area::*;
pub use click::*;
pub use hatches::*;

/// The camera that draws the pane under the cursor.
#[derive(Clone, Copy)]
pub struct PaneView {
    /// The pane at its own origin.
    pub bounds: Rectangle,
    pub view_rot: Mat4,
    pub eye: glam::DVec3,
}

/// Coincident edges (a rectangle side on an xline) sit at the same pixel
/// distance give or take float noise; within this band the front-most
/// entity in draw order wins instead of whichever was measured first. (#1439)
const TIE_PX: f32 = 0.5;

/// Pick radius for one wire, in screen pixels.
///
/// A wire renders as a band `line_weight_px` wide, so testing every wire at the
/// configured base radius would leave the outer part of a heavy line
/// unselectable — the cursor would sit on solid ink and miss. Widening to the
/// rendered half-width keeps "looks like I'm on it" and "picks it" the same
/// thing at any zoom: both quantities are screen-space, so the relation holds
/// however far in the view is.
///
/// `lw_display` mirrors the wire shader's `select(0.5, half_width, ...)`
/// (`wire.wgsl`) — with lineweight display off the line collapses to 1 px, so
/// the pick band must collapse with it rather than stay secretly fat.
///
/// The standard weights all land under the threshold today (the widest, 2.11 mm,
/// renders 7.97 px half-width), so this only bites for out-of-range weights —
/// and it keeps the two sides from silently drifting apart if the display boost
/// in `view::render::lineweight_to_px` ever changes.
pub fn pick_tolerance_px(wire: &WireModel, lw_display: bool, base_radius_px: f32) -> f32 {
    let half_width = if lw_display {
        wire.line_weight_px * 0.5
    } else {
        0.5
    };
    base_radius_px.max(1.0).max(half_width)
}

/// Is `aabb` — a wire's world-space XY box — further than `tol` pixels from
/// `cursor` once projected, so the wire can be skipped without touching its
/// geometry?
///
/// Only sound in a flat (untilted) view, where a point's screen x/y depends on
/// its world x/y alone and the box therefore projects exactly. Callers must
/// check that themselves, and must skip the unbounded sentinel.
fn aabb_rejects(
    aabb: [f32; 4],
    cursor: Point,
    tol: f32,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    // The box is stored in f32, rounded to nearest: at georeferenced
    // coordinates (millions of units) a step is up to half a unit, so a thin
    // wire's box can round inside the wire and reject clicks right on it at a
    // close zoom. One step outward bounds the rounding.
    let [minx, miny, maxx, maxy] = [
        aabb[0].next_down(),
        aabb[1].next_down(),
        aabb[2].next_up(),
        aabb[3].next_up(),
    ];
    // Project all four corners — a plan view can be rotated about Z, so the
    // screen footprint isn't axis-aligned and the two diagonal corners alone
    // wouldn't bound it.
    let (mut sx0, mut sy0, mut sx1, mut sy1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for (cx, cy) in [(minx, miny), (maxx, miny), (maxx, maxy), (minx, maxy)] {
        // A corner behind the eye mirrors across the screen, so the union of
        // the four pixels no longer bounds anything: keep the wire (#64).
        let Some(s) = projection::project_screen(
            view_rot,
            eye,
            bounds,
            glam::DVec3::new(cx as f64, cy as f64, 0.0),
        ) else {
            return false;
        };
        sx0 = sx0.min(s.x);
        sx1 = sx1.max(s.x);
        sy0 = sy0.min(s.y);
        sy1 = sy1.max(s.y);
    }
    cursor.x < sx0 - tol || cursor.x > sx1 + tol || cursor.y < sy0 - tol || cursor.y > sy1 + tol
}

/// Depth of the first triangle in `tris` whose screen projection contains
/// `cursor`, as the mean NDC z of its corners; `None` when none do.
///
/// A triangle with any corner on/behind the perspective eye plane is skipped:
/// its corners would mirror onto the opposite side of the screen and the
/// containment test would answer for a triangle the user cannot see (#64).
///
/// `tris` is a flat vertex list, 3 per triangle, and `tris_low` its
/// double-single residual — empty meaning an all-zero low half, per the
/// [`WireModel`] contract.
fn tris_hit_depth(
    cursor: Point,
    tris: &[[f32; 3]],
    tris_low: &[[f32; 3]],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<f32> {
    let mut t = 0;
    while t + 2 < tris.len() {
        let mut sp = [Point::ORIGIN; 3];
        let mut depth = 0.0f32;
        let mut visible = true;
        for (j, corner) in sp.iter_mut().enumerate() {
            let k = t + j;
            let hi = tris[k];
            let lo = tris_low.get(k).copied().unwrap_or([0.0; 3]);
            let world = glam::DVec3::new(
                hi[0] as f64 + lo[0] as f64,
                hi[1] as f64 + lo[1] as f64,
                hi[2] as f64 + lo[2] as f64,
            );
            let Some(ndc) = projection::project_ndc(view_rot, eye, world) else {
                visible = false;
                break;
            };
            *corner = Point::new(
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            );
            depth += ndc.z;
        }
        t += 3;
        if visible && point_in_polygon(cursor, &sp) {
            return Some(depth / 3.0);
        }
    }
    None
}

fn triangle_ref_hit_depth(
    cursor: Point,
    wire: &WireModel,
    start: usize,
    pick_only: bool,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<f32> {
    let (points, low) = if pick_only {
        (&wire.pick_tris, &wire.pick_tris_low)
    } else {
        (&wire.fill_tris, &wire.fill_tris_low)
    };
    let points = points.get(start..start + 3)?;
    let mut tri = [[0.0; 3]; 3];
    let mut tri_low = [[0.0; 3]; 3];
    tri.copy_from_slice(points);
    for (dst, index) in tri_low.iter_mut().zip(start..start + 3) {
        *dst = low.get(index).copied().unwrap_or([0.0; 3]);
    }
    tris_hit_depth(cursor, &tri, &tri_low, view_rot, eye, bounds)
}

/// Screen-space area of the smallest SDF glyph quad containing `cursor`.
///
/// Block expansion batches same-style text runs into one [`WireModel`], so the
/// wire AABB is the union of every run and may span large empty gaps (notably
/// for XREFs). Glyph vertices retain the exact six-vertex quad boundaries after
/// batching, letting picking stay tight without splitting the GPU batch.
fn text_quad_hit_area(
    cursor: Point,
    verts: &[crate::scene::pipeline::text_gpu::TextVertex],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<f32> {
    let mut best = f32::MAX;
    for quad in verts.as_chunks::<4>().0 {
        // push_glyph_vertices emits BL, BR, TR, TL.
        let mut screen = [Point::ORIGIN; 4];
        let mut visible = true;
        for (dst, v) in screen.iter_mut().zip(quad) {
            let world = glam::DVec3::new(
                v.pos[0] as f64 + v.pos_low[0] as f64,
                v.pos[1] as f64 + v.pos_low[1] as f64,
                v.pos[2] as f64 + v.pos_low[2] as f64,
            );
            let Some(projected) = projection::project_screen(view_rot, eye, bounds, world) else {
                visible = false;
                break;
            };
            *dst = projected;
        }
        if !visible {
            continue;
        }
        if point_in_polygon(cursor, &screen) {
            let (mut min_x, mut min_y, mut max_x, mut max_y) =
                (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in screen {
                min_x = min_x.min(p.x);
                min_y = min_y.min(p.y);
                max_x = max_x.max(p.x);
                max_y = max_y.max(p.y);
            }
            best = best.min((max_x - min_x) * (max_y - min_y));
        }
    }
    (best < f32::MAX).then_some(best)
}

/// Project a world point **without** an eye-plane guard.
///
/// Only for callers that place decoration for points already known to be in
/// front of the eye. Anything deciding a hit, a snap or a visible span must use
/// [`projection::project_screen`], which rejects points behind the perspective
/// eye instead of mirroring them across the screen (#64).
pub fn world_to_screen(
    world: glam::DVec3,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Point {
    let ndc = view_rot.project_point3((world - eye).as_vec3());
    Point::new(
        (ndc.x + 1.0) * 0.5 * bounds.width,
        (1.0 - ndc.y) * 0.5 * bounds.height,
    )
}

fn wire_point_world(
    wire: &WireModel,
    index: usize,
    view_rot: Mat4,
    eye: glam::DVec3,
) -> glam::DVec3 {
    let Some(marker) = wire.point_marker.as_deref().copied() else {
        return wire.point_world(index, 0.0);
    };
    let row_y = glam::DVec3::new(
        view_rot.x_axis.y as f64,
        view_rot.y_axis.y as f64,
        view_rot.z_axis.y as f64,
    );
    let projection_scale = row_y.length().max(1.0e-12);
    let relative = (marker.origin - eye).as_vec3().extend(1.0);
    let clip_w = (view_rot * relative).w.abs().max(1.0e-6);
    wire.point_world(index, 2.0 * clip_w as f64 / projection_scale)
}

fn marker_segment_hit(
    wire: &WireModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    mut hit: impl FnMut(Point, Point) -> bool,
) -> bool {
    let mut previous = None;
    for (index, point) in wire.points.iter().enumerate() {
        if !point[0].is_finite() {
            previous = None;
            continue;
        }
        let Some(screen) = projection::project_screen(
            view_rot,
            eye,
            bounds,
            wire_point_world(wire, index, view_rot, eye),
        ) else {
            previous = None;
            continue;
        };
        if previous.is_some_and(|start| hit(start, screen)) {
            return true;
        }
        previous = Some(screen);
    }
    false
}

/// Even-odd ray-casting test: is `p` inside the polygon?
///
/// Handles multi-path boundaries: NaN points (used as path separators by
/// hatches with islands / holes) reset the previous-vertex tracking so
/// that the ray-cast doesn't draw a spurious closing edge between the
/// end of one sub-path and the start of the next. Each sub-path with at
/// least 2 finite vertices contributes its segments to the parity flip.
pub fn point_in_polygon(p: Point, poly: &[Point]) -> bool {
    // Ray-cast crossing test for a single edge a→b.
    fn cross(p: Point, a: Point, b: Point, inside: &mut bool) {
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            *inside = !*inside;
        }
    }

    let mut inside = false;
    let mut prev: Option<Point> = None;
    let mut path_start: Option<Point> = None;
    // Vertices in the current sub-path. A boundary can be encoded either as a
    // ring (`[v0,v1,v2,v3]`, needs an implicit closing edge) or as an explicit
    // edge list (`[v0,v1, NaN, v1,v2, NaN, …]`, already closed). Only close a
    // sub-path that is a real ring (≥3 verts); closing a 2-point explicit edge
    // would add a degenerate back-edge that cancels its own crossing.
    let mut count = 0usize;
    let close =
        |prev: Option<Point>, path_start: Option<Point>, count: usize, inside: &mut bool| {
            if count >= 3 {
                if let (Some(pv), Some(sv)) = (prev, path_start) {
                    cross(p, pv, sv, inside);
                }
            }
        };
    for &pt in poly {
        if !pt.x.is_finite() || !pt.y.is_finite() {
            close(prev, path_start, count, &mut inside);
            prev = None;
            path_start = None;
            count = 0;
            continue;
        }
        if let Some(prev_v) = prev {
            cross(p, prev_v, pt, &mut inside);
        } else {
            path_start = Some(pt);
        }
        prev = Some(pt);
        count += 1;
    }
    close(prev, path_start, count, &mut inside);
    inside
}

/// Does segment `[a, b]` cross any edge of the polygon?
pub fn segment_crosses_polygon(a: Point, b: Point, poly: &[Point]) -> bool {
    let n = poly.len();
    for i in 0..n {
        let c = poly[i];
        let d = poly[(i + 1) % n];
        if segments_intersect(a, b, c, d) {
            return true;
        }
    }
    false
}

/// Do segments `[a,b]` and `[c,d]` intersect?
fn segments_intersect(a: Point, b: Point, c: Point, d: Point) -> bool {
    let cross = |o: Point, p: Point, q: Point| -> f32 {
        (p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x)
    };
    let d1 = cross(c, d, a);
    let d2 = cross(c, d, b);
    let d3 = cross(a, b, c);
    let d4 = cross(a, b, d);
    if ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0))
        && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    {
        return true;
    }
    false
}

/// Minimum distance from point `p` to line segment `[a, b]` in 2-D.
fn dist_point_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len2 = abx * abx + aby * aby;
    let t = if len2 < 1e-6 {
        0.0
    } else {
        let apx = p.x - a.x;
        let apy = p.y - a.y;
        ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0)
    };
    let cx = a.x + t * abx;
    let cy = a.y + t * aby;
    let dx = p.x - cx;
    let dy = p.y - cy;
    (dx * dx + dy * dy).sqrt()
}

#[cfg(test)]
mod aabb_reject_tests;
#[cfg(test)]
mod parallel_selection_tests;
#[cfg(test)]
mod behind_eye_tests;
