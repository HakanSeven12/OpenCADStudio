//! CPU-side hit-testing for wire geometry.
//!
//! All tests are performed in **screen space** — wire vertices are projected
//! to 2-D pixel coordinates, then compared against the cursor or selection box.
//! This matches the visual result the user sees.

use rustc_hash::{FxHashMap as HashMap, FxHashSet as HashSet};

use document::Handle;
use glam::Mat4;
use iced::{Point, Rectangle};

use crate::scene::model::hatch_model::{HatchModel, HatchPattern};
use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
use crate::scene::model::wire_model::WireModel;
use crate::snap::wire_source::{SegmentRef, WireSource};
use crate::scene::view::projection;
use crate::par::prelude::*;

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
        for j in 0..3 {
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
            sp[j] = Point::new(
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
    for quad in verts.chunks_exact(4) {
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

// ── Single-click hit test ─────────────────────────────────────────────────

/// Return the `name` of the closest wire whose screen-space segments pass
/// within that wire's [`pick_tolerance_px`] of `cursor`.
///
/// Returns `None` when no wire is close enough.
/// One chunk of the indexed segment scan: the chunk's best hit under the
/// same closest-distance / front-most-depth rule the sequential scan uses.
/// Dense linework hands the pick thousands of candidate segments; scanning
/// them in parallel chunks keeps the hover sweep off the UI thread's critical
/// path while preserving the winner the sequential scan would settle on.
fn scan_segment_chunk<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    chunk: &[SegmentRef],
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    lw_display: bool,
    base_radius_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<(f32, &'a WireModel)> {
    let front = |name: &str| {
        crate::scene::Scene::handle_from_wire_name(name)
            .and_then(|handle| draw_depth.get(&handle.value()))
            .map_or(f32::MIN, |depth| depth[0])
    };
    let beats = |d: f32, name: &str, best_dist: f32, best: Option<&WireModel>| {
        if (d - best_dist).abs() > TIE_PX {
            return d < best_dist;
        }
        let (mine, theirs) = (front(name), best.map_or(f32::MIN, |wire| front(&wire.name)));
        mine > theirs || (mine == theirs && d < best_dist)
    };
    let mut best_dist = f32::MAX;
    let mut best: Option<&WireModel> = None;
    for segment in chunk {
        let Some(wire) = wires.source_wire(segment.wire) else {
            continue;
        };
        if (wire.snap_only && !wire.region_boundary_click) || wire.reference_only {
            continue;
        }
        if wire.point_marker.is_some() {
            continue;
        }
        let start = segment.start as usize;
        if start + 1 >= wire.points.len() {
            continue;
        }
        let (Some(p0), Some(p1)) = (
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
        let d = dist_point_to_segment(cursor, p0, p1);
        if d < pick_tolerance_px(wire, lw_display, base_radius_px)
            && beats(d, &wire.name, best_dist, best)
        {
            best_dist = d;
            best = Some(wire);
        }
    }
    best.map(|wire| (best_dist, wire))
}

pub fn click_hit<'a, W: WireSource + Sync + ?Sized>(
    cursor: Point,
    wires: &'a W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    lw_display: bool,
    base_radius_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<&'a str> {
    click_hit_wire(
        cursor,
        wires,
        view_rot,
        eye,
        bounds,
        lw_display,
        base_radius_px,
        draw_depth,
    )
    .map(|wire| wire.name.as_str())
}

/// [`click_hit`], with the wire itself: every wire of a block reference has
/// the reference's name, and only the wire knows the layer it is drawn on.
#[allow(clippy::too_many_arguments)]
pub fn click_hit_wire<'a, W: WireSource + Sync + ?Sized>(
    cursor: Point,
    wires: &'a W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    lw_display: bool,
    base_radius_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<&'a WireModel> {
    let front = |name: &str| {
        crate::scene::Scene::handle_from_wire_name(name)
            .and_then(|handle| draw_depth.get(&handle.value()))
            .map_or(f32::MIN, |depth| depth[0])
    };
    let beats = |d: f32, name: &str, best_dist: f32, best: Option<&WireModel>| {
        if (d - best_dist).abs() > TIE_PX {
            return d < best_dist;
        }
        let (mine, theirs) = (front(name), best.map_or(f32::MIN, |wire| front(&wire.name)));
        mine > theirs || (mine == theirs && d < best_dist)
    };
    // A click outside the pane rectangle (e.g. on the paper around a floating
    // viewport) must not reach geometry scissored out of the viewport.
    if cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height {
        return None;
    }
    // Each wire brings its own threshold now (a heavy line catches over its full
    // rendered width), so the running best can't double as the cut-off.
    let mut best_dist = f32::MAX;
    let mut best: Option<&WireModel> = None;

    for wire in wires
        .iter()
        .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
    {
        let tolerance = pick_tolerance_px(wire, lw_display, base_radius_px);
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
                // A behind-eye vertex mirrors onto the screen. Dropping the
                // segment is conservative: a segment straddling the eye plane
                // loses its visible near part instead of hitting at a mirrored
                // pixel (#64).
                previous = None;
                continue;
            };
            if let Some(start) = previous {
                let distance = dist_point_to_segment(cursor, start, screen);
                if distance < tolerance && beats(distance, &wire.name, best_dist, best) {
                    best_dist = distance;
                    best = Some(wire);
                }
            }
            previous = Some(screen);
        }
    }

    // World z only shifts the *screen* x/y when the view is tilted (orbit /
    // perspective). In the flat top-down ortho view — the case where hover lag
    // on large drawings actually bites — a wire's screen position depends only
    // on its world x/y, so its world-space AABB projects exactly and we can
    // reject wires nowhere near the cursor without projecting any of their
    // points (the dominant per-move cost on 100 k-wire drawings).
    let z_flat = view_rot.z_axis.x.abs() < 1e-9 && view_rot.z_axis.y.abs() < 1e-9;

    if let Some(segments) = wires.segments() {
        // The interaction index already narrowed long/batched wires to segments
        // touching the cursor aperture. Hover and click therefore project only
        // those local edges, not every point of every candidate wire. Dense
        // linework still hands over thousands of segments; scan them in
        // parallel chunks and fold each chunk's best with the same
        // closest-distance / front-most-depth rule, so the sweep costs a
        // fraction of the sequential one on every core.
        const PAR_SEGMENTS_MIN: usize = 512;
        const PAR_SEGMENTS_CHUNK: usize = 256;
        let chunk_bests: Vec<Option<(f32, &WireModel)>> = if segments.len() >= PAR_SEGMENTS_MIN {
            segments
                .par_chunks(PAR_SEGMENTS_CHUNK)
                .map(|chunk| {
                    scan_segment_chunk(
                        wires,
                        chunk,
                        cursor,
                        view_rot,
                        eye,
                        bounds,
                        lw_display,
                        base_radius_px,
                        draw_depth,
                    )
                })
                .collect::<Vec<_>>()
        } else {
            vec![scan_segment_chunk(
                wires,
                segments,
                cursor,
                view_rot,
                eye,
                bounds,
                lw_display,
                base_radius_px,
                draw_depth,
            )]
        };
        for (d, wire) in chunk_bests.into_iter().flatten() {
            if beats(d, &wire.name, best_dist, best) {
                best_dist = d;
                best = Some(wire);
            }
        }
    } else {
        // Q: lazy projection — no Vec allocation per wire; NaN resets the segment chain.
        for wire in wires.iter() {
            if (wire.snap_only && !wire.region_boundary_click) || wire.reference_only {
                continue;
            }
            if wire.point_marker.is_some() {
                continue;
            }
            let tol = pick_tolerance_px(wire, lw_display, base_radius_px);
            // Cheap AABB pre-reject (flat view only; never for the unbounded
            // sentinel used by previews / greeked text).
            if z_flat
                && wire.point_marker.is_none()
                && wire.aabb != WireModel::UNBOUNDED_AABB
                && aabb_rejects(wire.aabb, cursor, tol, view_rot, eye, bounds)
            {
                continue;
            }
            let mut prev: Option<Point> = None;
            for (i, &[px, _, _]) in wire.points.iter().enumerate() {
                if px.is_nan() {
                    prev = None;
                    continue;
                }
                let Some(cur) = projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, i, view_rot, eye),
                ) else {
                    prev = None;
                    continue;
                };
                if let Some(p0) = prev {
                    let d = dist_point_to_segment(cursor, p0, cur);
                    if d < tol && beats(d, &wire.name, best_dist, best) {
                        best_dist = d;
                        best = Some(wire);
                    }
                }
                prev = Some(cur);
            }
        }
    }

    if best.is_some() {
        return best;
    }

    // No edge close enough. Mesh entities (PolyfaceMesh / PolygonMesh / SubD
    // Mesh) carry their shaded faces as `fill_tris`; test those so a mesh is
    // selectable by clicking its surface — not only its thin edges — the way a
    // 3D solid is. Same projected-triangle containment as `mesh_click_hit`,
    // front-most wins.
    let mut best_fill: Option<(f32, &WireModel)> = None;
    if let Some(triangles) = wires.fill_triangles() {
        for triangle in triangles {
            let Some(wire) = wires.source_wire(triangle.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if let Some(depth) = triangle_ref_hit_depth(
                cursor,
                wire,
                triangle.start as usize,
                false,
                view_rot,
                eye,
                bounds,
            ) {
                if best_fill.is_none_or(|(best, _)| depth < best) {
                    best_fill = Some((depth, wire));
                }
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.fill_tris.is_empty() {
                continue;
            }
            if let Some(depth) = tris_hit_depth(
                cursor,
                &wire.fill_tris,
                &wire.fill_tris_low,
                view_rot,
                eye,
                bounds,
            ) {
                if best_fill.is_none_or(|(best, _)| depth < best) {
                    best_fill = Some((depth, wire));
                }
            }
        }
    }
    if let Some((_, wire)) = best_fill {
        return Some(wire);
    }

    // SDF text renders as glyph quads, not strokes. Test those exact quads:
    // block expansion may batch distant same-style text runs into one wire,
    // whose union AABB includes empty space between them (#438). Real edges
    // and fills above win; the area-only surfaces below (a paper viewport's
    // interior, a wide band) must not swallow text drawn over them (#1889).
    let mut best_area = f32::MAX;
    let mut best_box: Option<&WireModel> = None;
    if let Some(glyphs) = wires.glyphs() {
        for glyph in glyphs {
            let Some(wire) = wires.source_wire(glyph.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            let start = glyph.start as usize;
            let Some(vertices) = wire.text_verts.get(start..start + 4) else {
                continue;
            };
            if let Some(area) = text_quad_hit_area(cursor, vertices, view_rot, eye, bounds) {
                if area < best_area {
                    best_area = area;
                    best_box = Some(wire);
                }
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.text_verts.is_empty() {
                continue;
            }
            if let Some(area) = text_quad_hit_area(cursor, &wire.text_verts, view_rot, eye, bounds)
            {
                if area < best_area {
                    best_area = area;
                    best_box = Some(wire);
                }
            }
        }
    }
    if best_box.is_some() {
        return best_box;
    }

    // No fill of this wire's own either. `pick_tris` closes the surfaces that
    // `points` only bounds: a thickness wall (drawn as four edges with nothing
    // between them) and a wide polyline's band (drawn, but by the hatch
    // pipeline, so no fill hangs off this wire). Without them the cursor falls
    // through what plainly reads as solid. Front-most wins.
    //
    // Ranked below `fill_tris` because that geometry is this wire's own drawn
    // surface — where the two overlap, the nearer thing to the eye is decided
    // by depth, but a wire that has a real fill should win on it first.
    let mut best_wall: Option<(f32, &WireModel)> = None;
    if let Some(triangles) = wires.pick_triangles() {
        for triangle in triangles {
            let Some(wire) = wires.source_wire(triangle.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if let Some(depth) = triangle_ref_hit_depth(
                cursor,
                wire,
                triangle.start as usize,
                true,
                view_rot,
                eye,
                bounds,
            ) {
                if best_wall.is_none_or(|(best, _)| depth < best) {
                    best_wall = Some((depth, wire));
                }
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.pick_tris.is_empty() {
                continue;
            }
            // This runs on every hover that misses everything else — the common case
            // over empty space — and a wall is two triangles per base segment, so an
            // extruded circle alone is ~128 of them. Reject on the box first.
            if z_flat
                && wire.aabb != WireModel::UNBOUNDED_AABB
                && aabb_rejects(wire.aabb, cursor, 0.0, view_rot, eye, bounds)
            {
                continue;
            }
            if let Some(depth) = tris_hit_depth(
                cursor,
                &wire.pick_tris,
                &wire.pick_tris_low,
                view_rot,
                eye,
                bounds,
            ) {
                if best_wall.is_none_or(|(best, _)| depth < best) {
                    best_wall = Some((depth, wire));
                }
            }
        }
    }
    best_wall.map(|(_, wire)| wire)
}

/// Like `click_hit` but returns every wire within the click threshold,
/// nearest first. Used by selection cycling to step through overlapping
/// objects under the cursor.
pub fn click_hits_all<W: WireSource + ?Sized>(
    cursor: Point,
    wires: &W,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    lw_display: bool,
    base_radius_px: f32,
) -> Vec<&str> {
    if cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height {
        return Vec::new();
    }
    let mut hits: Vec<(f32, &str)> = Vec::new();
    // Mirrors the names in `hits` so the fill/pick/glyph phases below test
    // membership in O(1) instead of a linear scan per candidate wire.
    let mut hit_names: HashSet<&str> = HashSet::default();
    let mut marker_hits: HashMap<&str, f32> = HashMap::default();
    for wire in wires
        .iter()
        .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
    {
        let tolerance = pick_tolerance_px(wire, lw_display, base_radius_px);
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
            if let Some(start) = previous {
                let distance = dist_point_to_segment(cursor, start, screen);
                if distance < tolerance {
                    marker_hits
                        .entry(wire.name.as_str())
                        .and_modify(|best| *best = best.min(distance))
                        .or_insert(distance);
                }
            }
            previous = Some(screen);
        }
    }
    hits.extend(
        marker_hits
            .into_iter()
            .map(|(name, distance)| (distance, name)),
    );
    hit_names.extend(hits.iter().map(|&(_, name)| name));
    if let Some(segments) = wires.segments() {
        let mut best_by_wire: HashMap<u32, f32> = HashMap::default();
        for segment in segments {
            let Some(wire) = wires.source_wire(segment.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.point_marker.is_some() {
                continue;
            }
            let start = segment.start as usize;
            if start + 1 >= wire.points.len() {
                continue;
            }
            let (Some(p0), Some(p1)) = (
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
            let d = dist_point_to_segment(cursor, p0, p1);
            if d < pick_tolerance_px(wire, lw_display, base_radius_px) {
                best_by_wire
                    .entry(segment.wire)
                    .and_modify(|best| *best = best.min(d))
                    .or_insert(d);
            }
        }
        hits.extend(best_by_wire.into_iter().filter_map(|(wire_idx, distance)| {
            wires
                .source_wire(wire_idx)
                .map(|wire| (distance, wire.name.as_str()))
        }));
        hit_names.extend(hits.iter().map(|&(_, name)| name));
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.point_marker.is_some() {
                continue;
            }
            let tol = pick_tolerance_px(wire, lw_display, base_radius_px);
            let mut prev: Option<Point> = None;
            let mut best_for_wire = tol;
            let mut hit = false;
            for (i, &[px, _, _]) in wire.points.iter().enumerate() {
                if px.is_nan() {
                    prev = None;
                    continue;
                }
                let Some(cur) = projection::project_screen(
                    view_rot,
                    eye,
                    bounds,
                    wire_point_world(wire, i, view_rot, eye),
                ) else {
                    prev = None;
                    continue;
                };
                if let Some(p0) = prev {
                    let d = dist_point_to_segment(cursor, p0, cur);
                    if d < best_for_wire {
                        best_for_wire = d;
                        hit = true;
                    }
                }
                prev = Some(cur);
            }
            if hit {
                hits.push((best_for_wire, &wire.name));
                hit_names.insert(&wire.name);
            }
        }
    }
    // Filled mesh faces join the cycle too, matching `click_hit`. Ranked at
    // threshold distance because face depth is not comparable to edge distance.
    if let Some(triangles) = wires.fill_triangles() {
        let mut matched: HashSet<u32> = HashSet::default();
        for triangle in triangles {
            if matched.contains(&triangle.wire) {
                continue;
            }
            let Some(wire) = wires.source_wire(triangle.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if hit_names.contains(wire.name.as_str()) {
                matched.insert(triangle.wire);
                continue;
            }
            if triangle_ref_hit_depth(
                cursor,
                wire,
                triangle.start as usize,
                false,
                view_rot,
                eye,
                bounds,
            )
            .is_some()
            {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
                matched.insert(triangle.wire);
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.fill_tris.is_empty() || hit_names.contains(wire.name.as_str()) {
                continue;
            }
            if tris_hit_depth(
                cursor,
                &wire.fill_tris,
                &wire.fill_tris_low,
                view_rot,
                eye,
                bounds,
            )
            .is_some()
            {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
            }
        }
    }

    // Thickness walls join the cycle so an extruded entity picked on its wall
    // can be stepped past to whatever sits behind it. Ranked at the threshold,
    // below every proximity hit — same convention the text boxes below use.
    //
    // A wall's own edges live on the same wire, so skip any wire the loop above
    // already caught: cycling must not offer one entity twice.
    if let Some(triangles) = wires.pick_triangles() {
        let mut matched: HashSet<u32> = HashSet::default();
        for triangle in triangles {
            if matched.contains(&triangle.wire) {
                continue;
            }
            let Some(wire) = wires.source_wire(triangle.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if hit_names.contains(wire.name.as_str()) {
                matched.insert(triangle.wire);
                continue;
            }
            if triangle_ref_hit_depth(
                cursor,
                wire,
                triangle.start as usize,
                true,
                view_rot,
                eye,
                bounds,
            )
            .is_some()
            {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
                matched.insert(triangle.wire);
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.pick_tris.is_empty() || hit_names.contains(wire.name.as_str()) {
                continue;
            }
            if tris_hit_depth(
                cursor,
                &wire.pick_tris,
                &wire.pick_tris_low,
                view_rot,
                eye,
                bounds,
            )
            .is_some()
            {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
            }
        }
    }
    // SDF text: use the same exact glyph-quad test as `click_hit`; a batched
    // text wire's union AABB may cover empty space between distant runs (#438).
    // Ranked after real geometry (distance = the click threshold).
    if let Some(glyphs) = wires.glyphs() {
        let mut matched: HashSet<u32> = HashSet::default();
        for glyph in glyphs {
            if matched.contains(&glyph.wire) {
                continue;
            }
            let Some(wire) = wires.source_wire(glyph.wire) else {
                continue;
            };
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if hit_names.contains(wire.name.as_str()) {
                matched.insert(glyph.wire);
                continue;
            }
            let start = glyph.start as usize;
            let Some(vertices) = wire.text_verts.get(start..start + 4) else {
                continue;
            };
            if text_quad_hit_area(cursor, vertices, view_rot, eye, bounds).is_some() {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
                matched.insert(glyph.wire);
            }
        }
    } else {
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only {
                continue;
            }
            if wire.text_verts.is_empty() || hit_names.contains(wire.name.as_str()) {
                continue;
            }
            if text_quad_hit_area(cursor, &wire.text_verts, view_rot, eye, bounds).is_some() {
                hits.push((base_radius_px.max(1.0), wire.name.as_str()));
                hit_names.insert(wire.name.as_str());
            }
        }
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter().map(|(_, name)| name).collect()
}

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
    let model = transform.map(codec_transform_matrix);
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
        let model = transform.map(codec_transform_matrix);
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
        let model = set.instance_transform.map(codec_transform_matrix);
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
                .chunks_exact(3)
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

fn codec_transform_matrix(transform: document::types::Transform) -> glam::DMat4 {
    let matrix = transform.matrix.m;
    glam::DMat4::from_cols_array(&[
        matrix[0][0],
        matrix[1][0],
        matrix[2][0],
        matrix[3][0],
        matrix[0][1],
        matrix[1][1],
        matrix[2][1],
        matrix[3][1],
        matrix[0][2],
        matrix[1][2],
        matrix[2][2],
        matrix[3][2],
        matrix[0][3],
        matrix[1][3],
        matrix[2][3],
        matrix[3][3],
    ])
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
fn mesh_vert(hi: [f32; 3], low: &[[f32; 3]], i: usize) -> glam::DVec3 {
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
    for tri in indices.chunks_exact(3) {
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

// ── Box / window selection ────────────────────────────────────────────────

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
            wp64(points[offset], low, start + offset),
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

fn indexed_box_crossing_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    corners: [Point; 4],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::default();
    let inside = |point: Point| {
        point.x >= corners[0].x
            && point.x <= corners[2].x
            && point.y >= corners[0].y
            && point.y <= corners[2].y
    };
    let segment_hits = |a: Point, b: Point| {
        inside(a)
            || inside(b)
            || (0..4).any(|edge| segments_intersect(a, b, corners[edge], corners[(edge + 1) % 4]))
    };

    // One projection pair per segment, reading nothing but the wire, the view
    // and the box. Hoisted into a closure so the sequential and the parallel
    // path below run identical code.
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
        segment_hits(a, b).then_some(wire.name.as_str())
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
            && marker_segment_hit(wire, view_rot, eye, bounds, &segment_hits)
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
            if already(&wire_hit, triangle.wire) {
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
            .is_some_and(|triangle| triangle_crosses_box(triangle, corners))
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
        if already(&wire_hit, glyph.wire) {
            continue;
        }
        let Some(screen) = projected_text_quad(wire, glyph.start as usize, view_rot, eye, bounds)
        else {
            continue;
        };
        if [0usize, 3].into_iter().any(|offset| {
            triangle_crosses_box(
                [screen[offset], screen[offset + 1], screen[offset + 2]],
                corners,
            )
        }) && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }

    // Degenerate point-only wires have no indexed segment or surface primitive.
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
                .is_some_and(inside)
        }) && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
    out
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

fn indexed_polygon_crossing_hits<'a, W: WireSource + ?Sized>(
    wires: &'a W,
    poly: &[Point],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut seen: HashSet<&str> = HashSet::default();
    for segment in wires.segments().unwrap_or_default() {
        let Some(wire) = wires.source_wire(segment.wire) else {
            continue;
        };
        if wire.snap_only || wire.reference_only {
            continue;
        }
        let start = segment.start as usize;
        if start + 1 >= wire.points.len() {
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
        if (point_in_polygon(a, poly)
            || point_in_polygon(b, poly)
            || segment_crosses_polygon(a, b, poly))
            && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
    for wire in wires
        .iter()
        .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
    {
        if !seen.contains(wire.name.as_str())
            && marker_segment_hit(wire, view_rot, eye, bounds, |a, b| {
                point_in_polygon(a, poly)
                    || point_in_polygon(b, poly)
                    || segment_crosses_polygon(a, b, poly)
            })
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
            if seen.contains(wire.name.as_str()) {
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
            .is_some_and(|triangle| triangle_crosses_polygon(triangle, poly))
                && seen.insert(wire.name.as_str())
            {
                out.push(wire.name.as_str());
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
        if seen.contains(wire.name.as_str()) {
            continue;
        }
        let Some(screen) = projected_text_quad(wire, glyph.start as usize, view_rot, eye, bounds)
        else {
            continue;
        };
        if [0usize, 3].into_iter().any(|offset| {
            triangle_crosses_polygon(
                [screen[offset], screen[offset + 1], screen[offset + 2]],
                poly,
            )
        }) && seen.insert(wire.name.as_str())
        {
            out.push(wire.name.as_str());
        }
    }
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
                .is_some_and(|sp| point_in_polygon(sp, poly))
        }) && seen.insert(wire.name.as_str())
        {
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
    let min_x = corner_a.x.min(corner_b.x).max(pane_min);
    let max_x = corner_a.x.max(corner_b.x).min(pane_w);
    let min_y = corner_a.y.min(corner_b.y).max(pane_min);
    let max_y = corner_a.y.max(corner_b.y).min(pane_h);

    // A box clamped entirely off the pane holds nothing. A box with no width
    // or no height still selects what lies on it or crosses it, as in the
    // reference.
    if max_x < min_x || max_y < min_y {
        return vec![];
    }

    let inside = |sp: Point| sp.x >= min_x && sp.x <= max_x && sp.y >= min_y && sp.y <= max_y;

    // Box corners for segment-intersection tests (crossing mode only).
    let box_tl = Point { x: min_x, y: min_y };
    let box_tr = Point { x: max_x, y: min_y };
    let box_bl = Point { x: min_x, y: max_y };
    let box_br = Point { x: max_x, y: max_y };
    let box_corners = [box_tl, box_tr, box_br, box_bl];
    if crossing && wires.segments().is_some() {
        return indexed_box_crossing_hits(wires, box_corners, view_rot, eye, bounds);
    }

    if crossing {
        let mut out = Vec::new();
        let mut seen = HashSet::default();
        for wire in wires.iter() {
            if wire.snap_only || wire.reference_only || seen.contains(wire.name.as_str()) {
                continue;
            }
            if large_wire_inside_box(wire, view_rot, eye, bounds, [min_x, min_y, max_x, max_y]) {
                seen.insert(wire.name.as_str());
                out.push(wire.name.as_str());
                continue;
            }
            if large_wire_screen_bounds(wire, view_rot, eye, bounds).is_some_and(|b| {
                b[2] < min_x - 1.0 || b[0] > max_x + 1.0
                    || b[3] < min_y - 1.0 || b[1] > max_y + 1.0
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
                if inside(sp) {
                    hit = true;
                }
                if let Some(p0) = prev {
                    if !hit {
                        hit = segments_intersect(p0, sp, box_tl, box_tr)
                            || segments_intersect(p0, sp, box_tr, box_br)
                            || segments_intersect(p0, sp, box_br, box_bl)
                            || segments_intersect(p0, sp, box_bl, box_tl);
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
                        .is_some_and(|triangle| triangle_crosses_box(triangle, box_corners))
                }));

            let mut glyph_crosses = false;
            for start in (0..wire.text_verts.len()).step_by(4) {
                let Some(screen) = projected_text_quad(wire, start, view_rot, eye, bounds) else {
                    continue;
                };
                if [0usize, 3].into_iter().any(|offset| {
                    triangle_crosses_box(
                        [screen[offset], screen[offset + 1], screen[offset + 2]],
                        box_corners,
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
    } else {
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

            if large_wire_inside_box(wire, view_rot, eye, bounds, [min_x, min_y, max_x, max_y]) {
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
                if !inside(sp) {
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
                    if !screen.iter().copied().all(inside) {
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
        return indexed_polygon_crossing_hits(wires, poly, view_rot, eye, bounds);
    }

    if crossing {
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
    } else {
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
}

// ── Helpers ───────────────────────────────────────────────────────────────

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

/// Reconstruct the absolute-f64 world position of wire vertex `i` from its
/// double-single high (`points`) + low (`points_low`) pair. At UTM scale the
/// high f32 alone is ~0.5 m off, which throws box / lasso / click selection
/// edges off by metres; adding the low residual restores f64 precision.
#[inline]
fn wp64(hi: [f32; 3], low: &[[f32; 3]], i: usize) -> glam::DVec3 {
    let l = low.get(i).copied().unwrap_or([0.0; 3]);
    glam::DVec3::new(
        hi[0] as f64 + l[0] as f64,
        hi[1] as f64 + l[1] as f64,
        hi[2] as f64 + l[2] as f64,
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

// ── Hatch hit-testing ─────────────────────────────────────────────────────

/// Return the Handle of the fill picked at `cursor`: of the fills hit there,
/// the one drawn on top by `draw_depth`.
///
/// A solid or gradient fill is hit anywhere inside its boundary. A pattern
/// fill is hit on its lines: inside its boundary and within `aperture_px` of
/// a stroke of the pattern. Between the lines of a pattern nothing is drawn
/// to pick, so a click there reaches what lies under it, or starts a
/// selection box.
pub fn click_hit_hatch(
    cursor: Point,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Option<Handle> {
    front_most(
        hatches
            .iter()
            .filter(|(handle, _)| candidate_handles.is_none_or(|handles| handles.contains(handle)))
            .filter(|(_, hatch)| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
            .map(|(&handle, _)| handle),
        draw_depth,
    )
}

/// Like [`click_hit_hatch`] but returns every fill picked at `cursor`, the
/// one drawn on top first.
pub fn hatch_hits_all(
    cursor: Point,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<Handle> {
    let mut hits: Vec<Handle> = hatches
        .iter()
        .filter(|(_, hatch)| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
        .map(|(&handle, _)| handle)
        .collect();
    hits.sort_by(|&a, &b| draw_order(b, a, draw_depth));
    hits
}

/// Like [`click_hit_insert_hatch`] but returns every block with a fill picked
/// at `cursor`, the one drawn on top first.
pub fn insert_hatch_hits_all(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let mut hits: Vec<Handle> = insert_hatches
        .iter()
        .filter(|(handle, _)| candidate_handles.is_none_or(|handles| handles.contains(handle)))
        .filter(|(_, hatches)| {
            hatches
                .iter()
                .any(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
        })
        .map(|(&handle, _)| handle)
        .collect();
    hits.sort_by(|&a, &b| draw_order(b, a, draw_depth));
    hits
}

/// Same as `click_hit_hatch` but tests block-internal hatches grouped by
/// their parent Insert handle. A hit model returns its Insert so
/// clicking a sub-hatch of a block selects the Insert, matching
/// AutoCAD's behaviour for block sub-entities.
pub fn click_hit_insert_hatch(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Option<Handle> {
    let picked = |hatches: &Vec<HatchModel>| {
        hatches
            .iter()
            .any(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))
    };
    if let Some(handles) = candidate_handles {
        return front_most(
            handles
                .iter()
                .filter(|handle| insert_hatches.get(handle).is_some_and(picked))
                .copied(),
            draw_depth,
        );
    }
    front_most(
        insert_hatches
            .iter()
            .filter(|(_, hatches)| picked(hatches))
            .map(|(&handle, _)| handle),
        draw_depth,
    )
}

/// The layer the fill of `handle` under the cursor is drawn on.
#[allow(clippy::too_many_arguments)]
pub fn insert_hatch_layer_at(
    cursor: Point,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    handle: Handle,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> Option<std::sync::Arc<str>> {
    insert_hatches
        .get(&handle)?
        .iter()
        // The fill drawn last is on top.
        .rev()
        .find(|hatch| hatch_picked_at(hatch, cursor, view_rot, eye, bounds, aperture_px))?
        .effective_layer
        .clone()
}

/// Of the fills hit at one point, the one drawn on top: the highest draw
/// depth, and of equals the newest handle. Which fill a map happens to list
/// first does not tell.
fn front_most(
    hits: impl Iterator<Item = Handle>,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<Handle> {
    hits.max_by(|&a, &b| draw_order(a, b, draw_depth))
}

/// The fill drawn later is the greater one.
fn draw_order(a: Handle, b: Handle, draw_depth: &crate::scene::slot_table::DrawDepthMap) -> std::cmp::Ordering {
    let depth = |handle: Handle| draw_depth.get(&handle.value()).copied().unwrap_or([0.0; 2]);
    let (da, db) = (depth(a), depth(b));
    da[0]
        .total_cmp(&db[0])
        .then(da[1].total_cmp(&db[1]))
        .then(a.value().cmp(&b.value()))
}

/// Whether a pick at `cursor` takes this fill: inside its boundary and, for
/// a pattern, within `aperture_px` of one of its strokes.
fn hatch_picked_at(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    aperture_px: f32,
) -> bool {
    if !hatch_contains_screen_point(hatch, cursor, view_rot, eye, bounds) {
        return false;
    }
    // A sloped fill shows its pattern foreshortened; it keeps the area test.
    if !hatch.lies_level() {
        return true;
    }
    let Some((point, pixels_per_unit)) = ground_point_under(hatch, cursor, view_rot, eye, bounds)
    else {
        return true;
    };
    hatch
        .pattern_distance(point)
        .is_none_or(|distance| distance * pixels_per_unit <= f64::from(aperture_px))
}

/// The point of the hatch's boundary plane (world XY, as the boundary is
/// projected) under `cursor`, and how many pixels a world unit spans there.
/// The projection is followed from the boundary's own frame, a few steps so
/// a perspective view lands on the cursor too.
fn ground_point_under(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Option<([f64; 2], f64)> {
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for &[x, y] in hatch
        .boundary
        .iter()
        .filter(|v| v[0].is_finite() && v[1].is_finite())
    {
        let point = [
            x as f64 + hatch.world_origin[0],
            y as f64 + hatch.world_origin[1],
        ];
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let span = (max[0] - min[0]).max(max[1] - min[1]);
    if !span.is_finite() || span <= 0.0 {
        return None;
    }
    let screen = |point: [f64; 2]| {
        projection::project_screen(
            view_rot,
            eye,
            bounds,
            glam::DVec3::new(point[0], point[1], 0.0),
        )
        .map(|p| [f64::from(p.x), f64::from(p.y)])
    };
    let mut point = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
    let mut pixels_per_unit = 0.0;
    for _ in 0..4 {
        let at = screen(point)?;
        let along_x = screen([point[0] + span, point[1]])?;
        let along_y = screen([point[0], point[1] + span])?;
        // Screen pixels per world unit along world X and along world Y.
        let ux = [(along_x[0] - at[0]) / span, (along_x[1] - at[1]) / span];
        let uy = [(along_y[0] - at[0]) / span, (along_y[1] - at[1]) / span];
        let det = ux[0] * uy[1] - uy[0] * ux[1];
        if !det.is_finite() || det.abs() < 1e-18 {
            return None;
        }
        pixels_per_unit = det.abs().sqrt();
        let off = [f64::from(cursor.x) - at[0], f64::from(cursor.y) - at[1]];
        let step = [
            (off[0] * uy[1] - uy[0] * off[1]) / det,
            (ux[0] * off[1] - off[0] * ux[1]) / det,
        ];
        point = [point[0] + step[0], point[1] + step[1]];
        if step[0].hypot(step[1]) * pixels_per_unit < 1e-3 {
            break;
        }
    }
    point
        .iter()
        .all(|v| v.is_finite())
        .then_some((point, pixels_per_unit))
}

fn hatch_contains_screen_point(
    hatch: &HatchModel,
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    // A cursor outside the pane rectangle can't pick a hatch scissored out of a
    // floating viewport. No-op in model space (bounds is the canvas).
    if cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height {
        return false;
    }
    // boundary verts are stored as small f32 offsets from
    // `world_origin` (f64). Reconstruct offset-rel WCS before
    // projecting to screen.
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    screen.len() >= 3 && point_in_polygon(cursor, &screen)
}

/// The fill's boundary on the screen, from where each point lies in the
/// world, height included: a FRONT or RIGHT hatch has no area seen from
/// above (#4896). A vertex behind the eye splits the boundary at a NaN, like
/// any other vertex without a screen position (#64).
fn hatch_screen_outline(
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> Vec<Point> {
    let (ox, oy) = (hatch.world_origin[0], hatch.world_origin[1]);
    hatch
        .world_outline()
        .into_iter()
        .map(|[x, y, z]| {
            projection::project_screen(view_rot, eye, bounds, glam::DVec3::new(x + ox, y + oy, z))
                .unwrap_or(Point::new(f32::NAN, f32::NAN))
        })
        .collect()
}

/// Return Handles of hatches selected by a completed rectangular selection box.
fn hatch_box_hit(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    let min_x = corner_a.x.min(corner_b.x);
    let max_x = corner_a.x.max(corner_b.x);
    let min_y = corner_a.y.min(corner_b.y);
    let max_y = corner_a.y.max(corner_b.y);
    if max_x < min_x || max_y < min_y || hatch.boundary.is_empty() {
        return false;
    }
    let inside =
        |point: Point| point.x >= min_x && point.x <= max_x && point.y >= min_y && point.y <= max_y;
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    if !screen
        .iter()
        .any(|point| point.x.is_finite() && point.y.is_finite())
    {
        return false;
    }
    if !crossing {
        return screen
            .iter()
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .copied()
            .all(inside);
    }
    let corners = [
        Point::new(min_x, min_y),
        Point::new(max_x, min_y),
        Point::new(max_x, max_y),
        Point::new(min_x, max_y),
    ];
    screen.iter().copied().any(inside)
        || boundary_edges(&screen).into_iter().any(|(start, end)| {
            (0..4).any(|side| {
                segments_intersect(start, end, corners[side], corners[(side + 1) % 4])
            })
        })
        || (corners
            .iter()
            .copied()
            .any(|corner| point_in_polygon(corner, &screen))
            && hatch_shows_stroke_in(hatch, &corners, view_rot, eye, bounds))
}

/// The edges of a fill's projected boundary. Each NaN-separated ring of three or
/// more vertices is closed back to its first vertex, as `point_in_polygon`
/// reads it; a two-vertex run is an explicit edge and stays as it is.
fn boundary_edges(screen: &[Point]) -> Vec<(Point, Point)> {
    let mut edges = Vec::with_capacity(screen.len() + 1);
    for ring in screen.split(|point| !point.x.is_finite() || !point.y.is_finite()) {
        edges.extend(ring.windows(2).map(|edge| (edge[0], edge[1])));
        if let [first, .., last] = ring {
            if ring.len() >= 3 && first != last {
                edges.push((*last, *first));
            }
        }
    }
    edges
}

/// Whether the fill draws something inside the screen polygon `region`, which
/// lies wholly inside the fill's boundary (no boundary vertex or edge reaches
/// it). A pattern draws only its lines, so a region between two of them holds
/// nothing of the fill, as for a click there. A solid or gradient fill, a
/// sloped one, or a pattern with no line to measure fills the whole region.
fn hatch_shows_stroke_in(
    hatch: &HatchModel,
    region: &[Point],
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    if !matches!(hatch.pattern, HatchPattern::Pattern(_)) || !hatch.lies_level() {
        return true;
    }
    let mut world = Vec::with_capacity(region.len());
    for &corner in region {
        let Some((point, _)) = ground_point_under(hatch, corner, view_rot, eye, bounds) else {
            return true;
        };
        world.push(point);
    }
    if world.len() < 3 || hatch.pattern_distance(world[0]).is_none() {
        return true;
    }
    hatch.pattern_strokes_within(&world)
}

pub fn box_hit_hatch(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    hatches
        .iter()
        .filter_map(|(&handle, hatch)| {
            if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                return None;
            }
            hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
                .then_some(handle)
        })
        .collect()
}

pub fn box_hit_insert_hatch(
    corner_a: Point,
    corner_b: Point,
    crossing: bool,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let mut out = Vec::new();
    if let Some(handles) = candidate_handles {
        for handle in handles {
            if insert_hatches.get(handle).is_some_and(|hatches| {
                let test = |hatch: &HatchModel| {
                    hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
                };
                if crossing {
                    hatches.iter().any(test)
                } else {
                    !hatches.is_empty() && hatches.iter().all(test)
                }
            }) {
                out.push(*handle);
            }
        }
    } else {
        for (handle, hatches) in insert_hatches {
            let test = |hatch: &HatchModel| {
                hatch_box_hit(corner_a, corner_b, crossing, hatch, view_rot, eye, bounds)
            };
            let hit = if crossing {
                hatches.iter().any(test)
            } else {
                !hatches.is_empty() && hatches.iter().all(test)
            };
            if hit {
                out.push(*handle);
            }
        }
    }
    out
}

/// Return Handles of hatches selected by a freehand polygon lasso.
fn hatch_polygon_hit(
    poly: &[Point],
    crossing: bool,
    hatch: &HatchModel,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
) -> bool {
    if poly.len() < 3 || hatch.boundary.is_empty() {
        return false;
    }
    let screen = hatch_screen_outline(hatch, view_rot, eye, bounds);
    if !screen
        .iter()
        .any(|point| point.x.is_finite() && point.y.is_finite())
    {
        return false;
    }
    if crossing {
        screen
            .iter()
            .copied()
            .any(|point| point_in_polygon(point, poly))
            || boundary_edges(&screen)
                .into_iter()
                .any(|(start, end)| segment_crosses_polygon(start, end, poly))
            || (poly
                .iter()
                .copied()
                .any(|point| point_in_polygon(point, &screen))
                && hatch_shows_stroke_in(hatch, poly, view_rot, eye, bounds))
    } else {
        screen
            .iter()
            .filter(|point| point.x.is_finite() && point.y.is_finite())
            .all(|point| point_in_polygon(*point, poly))
    }
}

pub fn poly_hit_hatch(
    poly: &[Point],
    crossing: bool,
    hatches: &HashMap<Handle, HatchModel>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    hatches
        .iter()
        .filter_map(|(&handle, hatch)| {
            if candidate_handles.is_some_and(|handles| !handles.contains(&handle)) {
                return None;
            }
            hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds).then_some(handle)
        })
        .collect()
}

pub fn poly_hit_insert_hatch(
    poly: &[Point],
    crossing: bool,
    insert_hatches: &HashMap<Handle, Vec<HatchModel>>,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    candidate_handles: Option<&HashSet<Handle>>,
) -> Vec<Handle> {
    let mut out = Vec::new();
    if let Some(handles) = candidate_handles {
        for handle in handles {
            if insert_hatches.get(handle).is_some_and(|hatches| {
                let test = |hatch: &HatchModel| {
                    hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds)
                };
                if crossing {
                    hatches.iter().any(test)
                } else {
                    !hatches.is_empty() && hatches.iter().all(test)
                }
            }) {
                out.push(*handle);
            }
        }
    } else {
        for (handle, hatches) in insert_hatches {
            let test = |hatch: &HatchModel| {
                hatch_polygon_hit(poly, crossing, hatch, view_rot, eye, bounds)
            };
            let hit = if crossing {
                hatches.iter().any(test)
            } else {
                !hatches.is_empty() && hatches.iter().all(test)
            };
            if hit {
                out.push(*handle);
            }
        }
    }
    out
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
mod aabb_reject_tests {
    use super::*;

    fn wire(name: &str, pts: Vec<[f32; 3]>, aabb: [f32; 4]) -> WireModel {
        let mut w = WireModel::solid(name.to_string(), pts, [1.0; 4], false);
        w.aabb = aabb;
        w
    }

    // Identity ortho view: world (x,y) → screen ((x+1)*100, (1-y)*100) for a
    // 200×200 viewport. The view is flat (z_axis.xy == 0) so the AABB pre-reject
    // is active — these tests guard it against false negatives.
    #[test]
    fn aabb_reject_keeps_near_wire_drops_far() {
        let vp = Mat4::IDENTITY;
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let cursor = Point::new(100.0, 100.0); // world origin

        let near = wire(
            "5",
            vec![[-0.02, 0.0, 0.0], [0.02, 0.0, 0.0]],
            [-0.02, 0.0, 0.02, 0.0],
        );
        let far = wire(
            "9",
            vec![[0.9, 0.9, 0.0], [0.95, 0.9, 0.0]],
            [0.9, 0.9, 0.95, 0.9],
        );

        let eye = glam::DVec3::ZERO;
        assert_eq!(
            click_hit(
                cursor,
                std::slice::from_ref(&near),
                vp,
                eye,
                bounds,
                true,
                8.0,
                &crate::scene::slot_table::DrawDepthMap::default()
            ),
            Some("5")
        );
        assert_eq!(
            click_hit(
                cursor,
                std::slice::from_ref(&far),
                vp,
                eye,
                bounds,
                true,
                8.0,
                &crate::scene::slot_table::DrawDepthMap::default()
            ),
            None
        );
        // The far wire must be rejected without hiding the near one.
        assert_eq!(
            click_hit(
                cursor,
                &[far, near],
                vp,
                eye,
                bounds,
                true,
                8.0,
                &crate::scene::slot_table::DrawDepthMap::default()
            ),
            Some("5")
        );
    }

    // Face-only drawings (3DFACE) have no mesh; the orbit pivot must still
    // land on the nearest shaded triangle under the pointer.
    #[test]
    fn surface_click_point_hits_nearest_wire_fill() {
        let face = |name: &str, z: f32| {
            let mut w = wire(name, vec![], WireModel::UNBOUNDED_AABB);
            w.fill_tris = vec![[-1.0, -1.0, z], [1.0, -1.0, z], [0.0, 1.0, z]];
            w
        };
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let point = surface_click_point(
            Point::new(100.0, 100.0),
            std::iter::empty(),
            &[face("far", 0.75), face("near", 0.25)][..],
            Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
        )
        .expect("the faces under the pointer are hit");
        assert!(point.distance(glam::DVec3::new(0.0, 0.0, 0.25)) < 1e-5);
    }

    #[test]
    fn crossing_hits_glyphs_batched_with_distant_block_geometry() {
        use crate::scene::pipeline::text_gpu::TextVertex;

        let vertex = |x, y| TextVertex {
            pos: [x, y, 0.0],
            pos_low: [0.0; 3],
            uv: [0.0; 2],
            color: [1.0; 4],
            draw_depth: 0.0,
            pen: 0.0,
            bg_rule: 0.0,
        };
        let mut block = wire(
            "479",
            vec![[0.75, 0.75, 0.0], [0.9, 0.75, 0.0]],
            [-0.1, -0.1, 0.9, 0.75],
        );
        block.text_verts = vec![
            vertex(-0.1, -0.1),
            vertex(0.1, -0.1),
            vertex(0.1, 0.1),
            vertex(-0.1, 0.1),
        ];

        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let wires = std::slice::from_ref(&block);
        assert_eq!(
            box_hit(
                Point::new(85.0, 85.0),
                Point::new(115.0, 115.0),
                true,
                wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds,
            ),
            vec!["479"],
        );
        assert_eq!(
            poly_hit(
                &[
                    Point::new(85.0, 85.0),
                    Point::new(115.0, 85.0),
                    Point::new(115.0, 115.0),
                    Point::new(85.0, 115.0),
                ],
                true,
                wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds,
            ),
            vec!["479"],
        );
    }

    #[test]
    fn window_selection_multi_wire_entity_behavior() {
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        // In identity ortho view:
        // world (0.0, 0.0) -> screen (100.0, 100.0)
        // world (0.1, 0.1) -> screen (110.0, 90.0)
        // world (0.8, 0.8) -> screen (180.0, 20.0)
        let wire_arc = wire(
            "4F",
            vec![[0.0, 0.0, 0.0], [0.1, 0.1, 0.0]],
            [0.0, 0.0, 0.1, 0.1],
        );
        let wire_lines = wire(
            "4F",
            vec![[0.1, 0.1, 0.0], [0.8, 0.8, 0.0]],
            [0.1, 0.1, 0.8, 0.8],
        );
        let wires = [wire_arc, wire_lines];

        // Box enclosing ONLY wire_arc (screen 95..115, 85..105):
        let box_a = Point::new(95.0, 85.0);
        let box_b = Point::new(115.0, 105.0);
        let poly_small = [
            Point::new(95.0, 85.0),
            Point::new(115.0, 85.0),
            Point::new(115.0, 105.0),
            Point::new(95.0, 105.0),
        ];

        // Crossing mode selects "4F" because wire_arc is inside:
        assert_eq!(
            box_hit(
                box_a,
                box_b,
                true,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            vec!["4F"]
        );
        assert_eq!(
            poly_hit(
                &poly_small,
                true,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            vec!["4F"]
        );

        // Window mode MUST NOT select "4F" because wire_lines has a vertex at (0.8, 0.8) -> (180.0, 20.0) outside:
        assert_eq!(
            box_hit(
                box_a,
                box_b,
                false,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            Vec::<&str>::new()
        );
        assert_eq!(
            poly_hit(
                &poly_small,
                false,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            Vec::<&str>::new()
        );

        // Big box enclosing BOTH wire_arc and wire_lines (screen 50..190, 10..110):
        let big_a = Point::new(50.0, 10.0);
        let big_b = Point::new(190.0, 110.0);
        let poly_big = [
            Point::new(50.0, 10.0),
            Point::new(190.0, 10.0),
            Point::new(190.0, 110.0),
            Point::new(50.0, 110.0),
        ];

        // Window mode now selects "4F" once (deduplicated):
        assert_eq!(
            box_hit(
                big_a,
                big_b,
                false,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            vec!["4F"]
        );
        assert_eq!(
            poly_hit(
                &poly_big,
                false,
                &wires,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds
            ),
            vec!["4F"]
        );
    }
}

#[cfg(test)]
mod parallel_selection_tests {
    use super::*;
    use crate::scene::pick::interaction_index::{InteractionCandidates, InteractionIndex};
    use std::sync::Arc;

    fn many_wires_with_spans(count: usize, spans: usize) -> Vec<WireModel> {
        (0..count)
            .map(|i| {
                let t = i as f32 / count as f32;
                let x = -0.95 + 1.9 * t;
                let y = -0.95 + 1.9 * t;
                let points: Vec<[f32; 3]> = (0..=spans)
                    .map(|s| {
                        let f = s as f32 / spans as f32;
                        [x + 0.01 * f, y + 0.01 * f, 0.0]
                    })
                    .collect();
                let mut w = WireModel::solid((i as u64 + 1).to_string(), points, [1.0; 4], false);
                w.aabb = [x, y, x + 0.01, y + 0.01];
                w
            })
            .collect()
    }

    #[test]
    #[ignore = "measurement, not a check"]
    fn selection_scaling_numbers() {
        use std::time::Instant;
        let wires = many_wires_with_spans(186_468, 24);
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);
        let aabb = [-2.0, -2.0, 2.0, 2.0];

        let t = Instant::now();
        let full = index.query_xy(Arc::clone(&arc), aabb);
        let full_ms = t.elapsed().as_secs_f64() * 1000.0;

        let t = Instant::now();
        let area = index.query_xy_area(Arc::clone(&arc), aabb);
        let area_ms = t.elapsed().as_secs_f64() * 1000.0;

        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let run = |candidates: &InteractionCandidates| {
            let t = Instant::now();
            let hits = box_hit(
                Point::new(0.0, 0.0),
                Point::new(200.0, 200.0),
                true,
                candidates,
                Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds,
            );
            (t.elapsed().as_secs_f64() * 1000.0, hits.len())
        };
        let (scan_ms, scan_n) = run(&area);

        println!(
            "candidates: full={full_ms:.1}ms ({} wires) area={area_ms:.1}ms ({} wires)",
            full.len(),
            area.len(),
        );
        println!("crossing scan: {scan_ms:.1}ms ({scan_n} hits)");
    }
}

#[cfg(test)]
mod behind_eye_tests {
    use super::*;
    use glam::DVec3;

    /// Eye at the origin looking down -Z: `z < 0` is in front, `z > 0` is
    /// behind. Both sets mirror onto the same pixels, so a hit test that
    /// divides by a negative clip W cannot tell them apart.
    fn perspective_view() -> (Mat4, DVec3, Rectangle) {
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let view = glam::camera::rh::proj::directx::perspective(
            45.0_f32.to_radians(),
            bounds.width / bounds.height,
            0.1,
            2000.0,
        );
        (view, DVec3::ZERO, bounds)
    }

    #[test]
    fn behind_eye_triangle_does_not_hit_test() {
        let (view, eye, bounds) = perspective_view();
        let cursor = Point::new(400.0, 300.0);
        let front = [
            [-100.0, -100.0, -100.0],
            [100.0, -100.0, -100.0],
            [0.0, 100.0, -100.0],
        ];
        assert!(
            tris_hit_depth(cursor, &front, &[], view, eye, bounds).is_some(),
            "a front triangle containing the cursor must hit"
        );
        let behind = [
            [-100.0, -100.0, 100.0],
            [100.0, -100.0, 100.0],
            [0.0, 100.0, 100.0],
        ];
        assert!(
            tris_hit_depth(cursor, &behind, &[], view, eye, bounds).is_none(),
            "a behind-eye triangle wraps onto the cursor and must not hit"
        );
    }

    #[test]
    fn behind_eye_wire_does_not_hit_test() {
        let (view, eye, bounds) = perspective_view();
        let cursor = Point::new(400.0, 300.0);
        let wire = |name: &str, z: f32| {
            WireModel::solid(
                name.to_string(),
                vec![[-100.0, 0.0, z], [100.0, 0.0, z]],
                [1.0; 4],
                false,
            )
        };
        let front = wire("10", -100.0);
        assert_eq!(
            click_hit(
                cursor,
                std::slice::from_ref(&front),
                view,
                eye,
                bounds,
                false,
                8.0,
                &crate::scene::slot_table::DrawDepthMap::default(),
            ),
            Some("10")
        );
        let behind = wire("20", 100.0);
        assert_eq!(
            click_hit(
                cursor,
                std::slice::from_ref(&behind),
                view,
                eye,
                bounds,
                false,
                8.0,
                &crate::scene::slot_table::DrawDepthMap::default(),
            ),
            None,
            "a behind-eye wire wraps its segment onto the cursor"
        );
    }

    #[test]
    fn behind_eye_mesh_edge_does_not_hit_test() {
        let (view, eye, bounds) = perspective_view();
        let cursor = Point::new(400.0, 300.0);
        let empty: &[[f32; 3]] = &[];
        let front: Vec<[f32; 3]> = vec![[-100.0, 0.0, -100.0], [100.0, 0.0, -100.0]];
        let behind: Vec<[f32; 3]> = vec![[-100.0, 0.0, 100.0], [100.0, 0.0, 100.0]];
        assert!(
            mesh_edge_click_hit(
                cursor,
                std::iter::once((Handle::new(1), front.as_slice(), empty, None)),
                view,
                eye,
                bounds,
                8.0,
            )
            .is_some(),
            "a front mesh edge through the cursor must hit"
        );
        assert!(
            mesh_edge_click_hit(
                cursor,
                std::iter::once((Handle::new(2), behind.as_slice(), empty, None)),
                view,
                eye,
                bounds,
                8.0,
            )
            .is_none(),
            "a behind-eye mesh edge must not hit"
        );
    }

    /// A box is passed over only when no point of it can be under the cursor:
    /// never one the cursor is on, near, or that reaches behind the eye.
    #[test]
    fn a_box_away_from_the_cursor_is_passed_over() {
        let (view, eye, bounds) = perspective_view();
        let misses = |low, high, x, y| {
            box_misses_cursor(low, high, Point::new(x, y), view, eye, bounds, 8.0)
        };
        let (low, high) = ([-10.0, -10.0, -110.0], [10.0, 10.0, -90.0]);
        assert!(!misses(low, high, 400.0, 300.0), "the cursor is on it");
        assert!(misses(low, high, 5.0, 300.0) && misses(low, high, 400.0, 595.0));
        // The side of the box nearest the eye, and the aperture beside it.
        let side = projection::project_screen(view, eye, bounds, glam::DVec3::new(10.0, 0.0, -90.0))
            .expect("in front of the eye");
        assert!(!misses(low, high, side.x + 7.0, side.y));
        assert!(misses(low, high, side.x + 40.0, side.y));
        assert!(!misses([-10.0, -10.0, -110.0], [10.0, 10.0, 50.0], 5.0, 5.0), "behind the eye");
        assert!(!misses([0.0; 3], [0.0; 3], 5.0, 5.0), "a box never worked out");
        assert!(!misses([f64::INFINITY; 3], [f64::NEG_INFINITY; 3], 5.0, 5.0));
    }

    fn quad_mesh(name: &str, z: f32) -> MeshModel {
        MeshModel {
            name: name.to_string(),
            verts: vec![
                [-5.0, -5.0, z],
                [5.0, -5.0, z],
                [5.0, 5.0, z],
                [-5.0, 5.0, z],
            ],
            verts_low: Vec::new(),
            normals: Vec::new(),
            indices: vec![0, 1, 2, 0, 2, 3],
            triangle_material_handles: Vec::new(),
            triangle_colors: Vec::new(),
            color: [1.0; 4],
            selected: false,
        }
    }

    #[test]
    fn only_a_mesh_whose_box_the_ray_meets_gets_a_triangle_tree() {
        let (view, eye, bounds) = perspective_view();
        let under = MeshLodSet::from_lods(vec![quad_mesh("10", -100.0)]);
        let mut aside = quad_mesh("20", -100.0);
        for vert in &mut aside.verts {
            vert[0] += 1000.0;
        }
        let aside = MeshLodSet::from_lods(vec![aside]);
        let hit = mesh_click_hit(
            Point::new(bounds.width * 0.5 + 3.0, bounds.height * 0.5 + 1.0),
            [(Handle::new(2), &aside, 0), (Handle::new(1), &under, 0)].into_iter(),
            view,
            eye,
            bounds,
        );
        assert_eq!(hit, Some(Handle::new(1)));
        assert!(under.triangle_bvhs[0].get().is_some());
        assert!(aside.triangle_bvhs[0].get().is_none());
    }

    #[test]
    fn behind_eye_mesh_is_not_box_or_lasso_selected() {
        let (view, eye, bounds) = perspective_view();
        // The mirrored quad lands on the same pixels as its front twin, so a
        // box around the raw projection of the behind-eye quad also contains
        // the visible front quad.
        let raw_pixels = |mesh: &MeshModel| -> Vec<Point> {
            mesh.verts
                .iter()
                .map(|v| {
                    let ndc = view.project_point3(
                        (glam::DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64) - eye).as_vec3(),
                    );
                    Point::new(
                        (ndc.x + 1.0) * 0.5 * bounds.width,
                        (1.0 - ndc.y) * 0.5 * bounds.height,
                    )
                })
                .collect()
        };
        let behind = quad_mesh("30", 100.0);
        let pixels = raw_pixels(&behind);
        let min = pixels
            .iter()
            .fold(Point::new(f32::MAX, f32::MAX), |acc, p| {
                Point::new(acc.x.min(p.x), acc.y.min(p.y))
            });
        let max = pixels
            .iter()
            .fold(Point::new(f32::MIN, f32::MIN), |acc, p| {
                Point::new(acc.x.max(p.x), acc.y.max(p.y))
            });
        let a = Point::new(min.x - 1.0, min.y - 1.0);
        let b = Point::new(max.x + 1.0, max.y + 1.0);
        let lasso = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];
        assert!(
            pixels.iter().all(|p| point_in_polygon(*p, &lasso)),
            "fixture: the mirrored pixels must lie inside the lasso"
        );

        let front = quad_mesh("10", -100.0);
        assert_eq!(
            mesh_box_hit(
                a,
                b,
                false,
                std::iter::once((Handle::new(1), &front, None)),
                view,
                eye,
                bounds,
            ),
            vec![Handle::new(1)],
            "the front quad control must be box-selected"
        );
        assert_eq!(
            mesh_poly_hit(
                &lasso,
                false,
                std::iter::once((Handle::new(1), &front, None)),
                view,
                eye,
                bounds,
            ),
            vec![Handle::new(1)],
            "the front quad control must be lasso-selected"
        );
        assert!(
            mesh_box_hit(
                a,
                b,
                false,
                std::iter::once((Handle::new(2), &behind, None)),
                view,
                eye,
                bounds,
            )
            .is_empty(),
            "a behind-eye mesh must not be window-selected through mirrored pixels"
        );
        assert!(
            mesh_box_hit(
                a,
                b,
                true,
                std::iter::once((Handle::new(2), &behind, None)),
                view,
                eye,
                bounds,
            )
            .is_empty(),
            "a behind-eye mesh must not be crossing-selected through mirrored pixels"
        );
        assert!(
            mesh_poly_hit(
                &lasso,
                false,
                std::iter::once((Handle::new(2), &behind, None)),
                view,
                eye,
                bounds,
            )
            .is_empty(),
            "a behind-eye mesh must not be window-selected by a lasso"
        );
        assert!(
            mesh_poly_hit(
                &lasso,
                true,
                std::iter::once((Handle::new(2), &behind, None)),
                view,
                eye,
                bounds,
            )
            .is_empty(),
            "a behind-eye mesh must not be crossing-selected by a lasso"
        );
    }

    #[test]
    fn behind_eye_text_is_not_box_or_lasso_selected() {
        use crate::scene::pipeline::text_gpu::TextVertex;

        let (view, eye, bounds) = perspective_view();
        let tv = |p: [f32; 3]| TextVertex {
            pos: p,
            pos_low: [0.0; 3],
            uv: [0.0; 2],
            color: [1.0; 4],
            draw_depth: 0.0,
            pen: 0.0,
            bg_rule: 0.0,
        };
        let quad = |z: f32| -> [TextVertex; 4] {
            [
                tv([-5.0, -5.0, z]),
                tv([5.0, -5.0, z]),
                tv([5.0, 5.0, z]),
                tv([-5.0, 5.0, z]),
            ]
        };
        let make_text_wire = |name: &str, quads: Vec<[TextVertex; 4]>| WireModel {
            name: name.to_string().into(),
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                extras: crate::display::wire_model::WireExtras {
                    text_verts: quads.into_iter().flatten().collect(),
                    ..Default::default()
                }
                .into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        };

        let front_only = vec![make_text_wire("10", vec![quad(-100.0)])];
        let mixed_behind = vec![make_text_wire("20", vec![quad(-100.0), quad(100.0)])];
        let a = Point::new(0.0, 0.0);
        let b = Point::new(bounds.width, bounds.height);
        let lasso = [a, Point::new(b.x, a.y), b, Point::new(a.x, b.y)];

        assert_eq!(
            box_hit(a, b, false, front_only.as_slice(), view, eye, bounds),
            vec!["10"],
            "front-only text must be window box-selected"
        );
        assert_eq!(
            poly_hit(&lasso, false, front_only.as_slice(), view, eye, bounds),
            vec!["10"],
            "front-only text must be window lasso-selected"
        );
        assert!(
            box_hit(a, b, false, mixed_behind.as_slice(), view, eye, bounds).is_empty(),
            "text with any glyph behind the eye must not be window box-selected"
        );
        assert!(
            poly_hit(&lasso, false, mixed_behind.as_slice(), view, eye, bounds).is_empty(),
            "text with any glyph behind the eye must not be window lasso-selected"
        );
    }
}
