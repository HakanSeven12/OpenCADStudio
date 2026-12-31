//! Click picks on wires: the one a click takes, and all it could take.

use super::*;

// ── Single-click hit test ─────────────────────────────────────────────────

/// Where a click lands: the cursor, the view it is in and how far it reaches.
#[derive(Clone, Copy)]
struct ClickProbe {
    cursor: Point,
    view_rot: Mat4,
    eye: glam::DVec3,
    bounds: Rectangle,
    lw_display: bool,
    base_radius_px: f32,
}

/// The wire that wins the click so far: the closest, and the front-most in
/// draw order of those at the same distance.
struct Nearest<'a, 'd> {
    draw_depth: &'d crate::scene::slot_table::DrawDepthMap,
    dist: f32,
    wire: Option<&'a WireModel>,
}

impl<'a, 'd> Nearest<'a, 'd> {
    fn new(draw_depth: &'d crate::scene::slot_table::DrawDepthMap) -> Self {
        Self { draw_depth, dist: f32::MAX, wire: None }
    }

    fn front(&self, name: &str) -> f32 {
        crate::scene::Scene::handle_from_wire_name(name)
            .and_then(|handle| self.draw_depth.get(&handle.value()))
            .map_or(f32::MIN, |depth| depth[0])
    }

    fn offer(&mut self, d: f32, wire: &'a WireModel) {
        let wins = if (d - self.dist).abs() > TIE_PX {
            d < self.dist
        } else {
            let mine = self.front(&wire.name);
            let theirs = self.wire.map_or(f32::MIN, |wire| self.front(&wire.name));
            mine > theirs || (mine == theirs && d < self.dist)
        };
        if wins {
            self.dist = d;
            self.wire = Some(wire);
        }
    }
}

impl ClickProbe {
    fn outside_pane(&self) -> bool {
        let Self { cursor, bounds, .. } = *self;
        cursor.x < 0.0 || cursor.x > bounds.width || cursor.y < 0.0 || cursor.y > bounds.height
    }

    fn tolerance(&self, wire: &WireModel) -> f32 {
        pick_tolerance_px(wire, self.lw_display, self.base_radius_px)
    }

    /// Distance of the cursor to one segment of `wire`, `None` when an end is
    /// not on the screen.
    fn segment_distance(&self, wire: &WireModel, start: usize) -> Option<f32> {
        let Self { cursor, view_rot, eye, bounds, .. } = *self;
        if start + 1 >= wire.points.len() {
            return None;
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
            return None;
        };
        Some(dist_point_to_segment(cursor, p0, p1))
    }

    /// Distances of the cursor to the segments of a wire, one after another.
    fn each_segment(&self, wire: &WireModel, mut found: impl FnMut(f32)) {
        let Self { cursor, view_rot, eye, bounds, .. } = *self;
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
                found(dist_point_to_segment(cursor, start, screen));
            }
            previous = Some(screen);
        }
    }

    fn triangle_depth(&self, wire: &WireModel, start: usize, pick_only: bool) -> Option<f32> {
        triangle_ref_hit_depth(self.cursor, wire, start, pick_only, self.view_rot, self.eye, self.bounds)
    }

    fn surface_depth(&self, wire: &WireModel, pick_only: bool) -> Option<f32> {
        let (tris, low) = surface(wire, pick_only);
        tris_hit_depth(self.cursor, tris, low, self.view_rot, self.eye, self.bounds)
    }

    fn text_area(&self, verts: &[crate::scene::pipeline::text_gpu::TextVertex]) -> Option<f32> {
        text_quad_hit_area(self.cursor, verts, self.view_rot, self.eye, self.bounds)
    }

    // World z only shifts the *screen* x/y when the view is tilted (orbit /
    // perspective). In the flat top-down ortho view — the case where hover lag
    // on large drawings actually bites — a wire's screen position depends only
    // on its world x/y, so its world-space AABB projects exactly and we can
    // reject wires nowhere near the cursor without projecting any of their
    // points (the dominant per-move cost on 100 k-wire drawings).
    fn flat_view(&self) -> bool {
        self.view_rot.z_axis.x.abs() < 1e-9 && self.view_rot.z_axis.y.abs() < 1e-9
    }

    /// Is a wire's box further than `tol` pixels away? Asked in a flat view
    /// only, and never for the unbounded sentinel.
    fn out_of_reach(&self, wire: &WireModel, tol: f32) -> bool {
        wire.aabb != WireModel::UNBOUNDED_AABB
            && aabb_rejects(wire.aabb, self.cursor, tol, self.view_rot, self.eye, self.bounds)
    }

    /// One chunk of the indexed segment scan: the chunk's best hit under the
    /// same closest-distance / front-most-depth rule the sequential scan uses.
    /// Dense linework hands the pick thousands of candidate segments; scanning
    /// them in parallel chunks keeps the hover sweep off the UI thread's critical
    /// path while preserving the winner the sequential scan would settle on.
    fn scan_segment_chunk<'a, W: WireSource + ?Sized>(
        &self,
        wires: &'a W,
        chunk: &[SegmentRef],
        draw_depth: &crate::scene::slot_table::DrawDepthMap,
    ) -> Option<(f32, &'a WireModel)> {
        let mut best = Nearest::new(draw_depth);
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
            let Some(d) = self.segment_distance(wire, segment.start as usize) else {
                continue;
            };
            if d < self.tolerance(wire) {
                best.offer(d, wire);
            }
        }
        best.wire.map(|wire| (best.dist, wire))
    }

    /// Point markers under the cursor.
    fn nearest_marker<'a, W: WireSource + ?Sized>(&self, wires: &'a W, best: &mut Nearest<'a, '_>) {
        for wire in wires
            .iter()
            .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
        {
            let tolerance = self.tolerance(wire);
            self.each_segment(wire, |distance| {
                if distance < tolerance {
                    best.offer(distance, wire);
                }
            });
        }
    }

    /// Edges of the other wires.
    fn nearest_edge<'a, W: WireSource + Sync + ?Sized>(
        &self,
        wires: &'a W,
        best: &mut Nearest<'a, '_>,
    ) {
        let draw_depth = best.draw_depth;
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
                    .map(|chunk| self.scan_segment_chunk(wires, chunk, draw_depth))
                    .collect::<Vec<_>>()
            } else {
                vec![self.scan_segment_chunk(wires, segments, draw_depth)]
            };
            for (d, wire) in chunk_bests.into_iter().flatten() {
                best.offer(d, wire);
            }
        } else {
            let z_flat = self.flat_view();
            // Q: lazy projection — no Vec allocation per wire; NaN resets the segment chain.
            for wire in wires.iter() {
                if (wire.snap_only && !wire.region_boundary_click) || wire.reference_only {
                    continue;
                }
                if wire.point_marker.is_some() {
                    continue;
                }
                let tol = self.tolerance(wire);
                // Cheap AABB pre-reject (flat view only; never for the unbounded
                // sentinel used by previews / greeked text).
                if z_flat && self.out_of_reach(wire, tol) {
                    continue;
                }
                self.each_segment(wire, |d| {
                    if d < tol {
                        best.offer(d, wire);
                    }
                });
            }
        }
    }

    /// The front-most surface under the cursor: drawn faces, or with
    /// `pick_only` the ones that only close what the edges bound.
    fn nearest_surface<'a, W: WireSource + ?Sized>(
        &self,
        wires: &'a W,
        pick_only: bool,
    ) -> Option<&'a WireModel> {
        let mut best: Option<(f32, &WireModel)> = None;
        let mut offer = |depth: f32, wire: &'a WireModel| {
            if best.is_none_or(|(best, _)| depth < best) {
                best = Some((depth, wire));
            }
        };
        let triangles = if pick_only { wires.pick_triangles() } else { wires.fill_triangles() };
        if let Some(triangles) = triangles {
            for triangle in triangles {
                let Some(wire) = wires.source_wire(triangle.wire) else {
                    continue;
                };
                if wire.snap_only || wire.reference_only {
                    continue;
                }
                if let Some(depth) = self.triangle_depth(wire, triangle.start as usize, pick_only) {
                    offer(depth, wire);
                }
            }
        } else {
            let z_flat = self.flat_view();
            for wire in wires.iter() {
                if wire.snap_only || wire.reference_only {
                    continue;
                }
                if surface(wire, pick_only).0.is_empty() {
                    continue;
                }
                // This runs on every hover that misses everything else — the common case
                // over empty space — and a wall is two triangles per base segment, so an
                // extruded circle alone is ~128 of them. Reject on the box first.
                if pick_only && z_flat && self.out_of_reach(wire, 0.0) {
                    continue;
                }
                if let Some(depth) = self.surface_depth(wire, pick_only) {
                    offer(depth, wire);
                }
            }
        }
        best.map(|(_, wire)| wire)
    }

    /// The smallest glyph under the cursor.
    fn nearest_text<'a, W: WireSource + ?Sized>(&self, wires: &'a W) -> Option<&'a WireModel> {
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
                if let Some(area) = self.text_area(vertices) {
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
                if let Some(area) = self.text_area(&wire.text_verts) {
                    if area < best_area {
                        best_area = area;
                        best_box = Some(wire);
                    }
                }
            }
        }
        best_box
    }
}

/// A wire's drawn faces, or with `pick_only` its pick surfaces.
fn surface(wire: &WireModel, pick_only: bool) -> (&[[f32; 3]], &[[f32; 3]]) {
    if pick_only {
        (&wire.pick_tris, &wire.pick_tris_low)
    } else {
        (&wire.fill_tris, &wire.fill_tris_low)
    }
}

/// Return the `name` of the closest wire whose screen-space segments pass
/// within that wire's [`pick_tolerance_px`] of `cursor`.
///
/// Returns `None` when no wire is close enough.
pub fn click_hit<'a, W: WireSource + Sync + ?Sized>(
    cursor: Point,
    wires: &'a W,
    view: PaneView,
    lw_display: bool,
    base_radius_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<&'a str> {
    click_hit_wire(cursor, wires, view, lw_display, base_radius_px, draw_depth)
    .map(|wire| wire.name.as_str())
}

/// [`click_hit`], with the wire itself: every wire of a block reference has
/// the reference's name, and only the wire knows the layer it is drawn on.
pub fn click_hit_wire<'a, W: WireSource + Sync + ?Sized>(
    cursor: Point,
    wires: &'a W,
    view: PaneView,
    lw_display: bool,
    base_radius_px: f32,
    draw_depth: &crate::scene::slot_table::DrawDepthMap,
) -> Option<&'a WireModel> {
    let PaneView { bounds, view_rot, eye } = view;
    let probe = ClickProbe { cursor, view_rot, eye, bounds, lw_display, base_radius_px };
    // A click outside the pane rectangle (e.g. on the paper around a floating
    // viewport) must not reach geometry scissored out of the viewport.
    if probe.outside_pane() {
        return None;
    }
    // Each wire brings its own threshold now (a heavy line catches over its full
    // rendered width), so the running best can't double as the cut-off.
    let mut best = Nearest::new(draw_depth);
    probe.nearest_marker(wires, &mut best);
    probe.nearest_edge(wires, &mut best);
    if best.wire.is_some() {
        return best.wire;
    }

    // No edge close enough. Mesh entities (PolyfaceMesh / PolygonMesh / SubD
    // Mesh) carry their shaded faces as `fill_tris`; test those so a mesh is
    // selectable by clicking its surface — not only its thin edges — the way a
    // 3D solid is. Same projected-triangle containment as `mesh_click_hit`,
    // front-most wins.
    if let Some(wire) = probe.nearest_surface(wires, false) {
        return Some(wire);
    }

    // SDF text renders as glyph quads, not strokes. Test those exact quads:
    // block expansion may batch distant same-style text runs into one wire,
    // whose union AABB includes empty space between them (#438). Real edges
    // and fills above win; the area-only surfaces below (a paper viewport's
    // interior, a wide band) must not swallow text drawn over them (#1889).
    if let Some(wire) = probe.nearest_text(wires) {
        return Some(wire);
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
    probe.nearest_surface(wires, true)
}

/// Every wire a click could take. Mirrors the names in `hits` so the
/// fill/pick/glyph phases test membership in O(1) instead of a linear scan
/// per candidate wire.
#[derive(Default)]
struct AllHits<'a> {
    hits: Vec<(f32, &'a str)>,
    names: HashSet<&'a str>,
}

impl<'a> AllHits<'a> {
    fn push(&mut self, distance: f32, name: &'a str) {
        self.hits.push((distance, name));
        self.names.insert(name);
    }

    fn markers<W: WireSource + ?Sized>(&mut self, probe: &ClickProbe, wires: &'a W) {
        let mut marker_hits: HashMap<&str, f32> = HashMap::default();
        for wire in wires
            .iter()
            .filter(|wire| wire.point_marker.is_some() && !wire.reference_only)
        {
            let tolerance = probe.tolerance(wire);
            probe.each_segment(wire, |distance| {
                if distance < tolerance {
                    marker_hits
                        .entry(wire.name.as_str())
                        .and_modify(|best| *best = best.min(distance))
                        .or_insert(distance);
                }
            });
        }
        for (name, distance) in marker_hits {
            self.push(distance, name);
        }
    }

    fn edges<W: WireSource + ?Sized>(&mut self, probe: &ClickProbe, wires: &'a W) {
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
                let Some(d) = probe.segment_distance(wire, segment.start as usize) else {
                    continue;
                };
                if d < probe.tolerance(wire) {
                    best_by_wire
                        .entry(segment.wire)
                        .and_modify(|best| *best = best.min(d))
                        .or_insert(d);
                }
            }
            for (wire_idx, distance) in best_by_wire {
                if let Some(wire) = wires.source_wire(wire_idx) {
                    self.push(distance, &wire.name);
                }
            }
        } else {
            for wire in wires.iter() {
                if wire.snap_only || wire.reference_only {
                    continue;
                }
                if wire.point_marker.is_some() {
                    continue;
                }
                let tol = probe.tolerance(wire);
                let mut best_for_wire = tol;
                let mut hit = false;
                probe.each_segment(wire, |d| {
                    if d < best_for_wire {
                        best_for_wire = d;
                        hit = true;
                    }
                });
                if hit {
                    self.push(best_for_wire, &wire.name);
                }
            }
        }
    }

    /// Ranked at threshold distance because face depth is not comparable to
    /// edge distance.
    fn surfaces<W: WireSource + ?Sized>(&mut self, probe: &ClickProbe, wires: &'a W, pick_only: bool) {
        let triangles = if pick_only { wires.pick_triangles() } else { wires.fill_triangles() };
        if let Some(triangles) = triangles {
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
                if self.names.contains(wire.name.as_str()) {
                    matched.insert(triangle.wire);
                    continue;
                }
                if probe.triangle_depth(wire, triangle.start as usize, pick_only).is_some() {
                    self.push(probe.base_radius_px.max(1.0), &wire.name);
                    matched.insert(triangle.wire);
                }
            }
        } else {
            for wire in wires.iter() {
                if wire.snap_only || wire.reference_only {
                    continue;
                }
                if surface(wire, pick_only).0.is_empty() || self.names.contains(wire.name.as_str()) {
                    continue;
                }
                if probe.surface_depth(wire, pick_only).is_some() {
                    self.push(probe.base_radius_px.max(1.0), &wire.name);
                }
            }
        }
    }

    fn texts<W: WireSource + ?Sized>(&mut self, probe: &ClickProbe, wires: &'a W) {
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
                if self.names.contains(wire.name.as_str()) {
                    matched.insert(glyph.wire);
                    continue;
                }
                let start = glyph.start as usize;
                let Some(vertices) = wire.text_verts.get(start..start + 4) else {
                    continue;
                };
                if probe.text_area(vertices).is_some() {
                    self.push(probe.base_radius_px.max(1.0), &wire.name);
                    matched.insert(glyph.wire);
                }
            }
        } else {
            for wire in wires.iter() {
                if wire.snap_only || wire.reference_only {
                    continue;
                }
                if wire.text_verts.is_empty() || self.names.contains(wire.name.as_str()) {
                    continue;
                }
                if probe.text_area(&wire.text_verts).is_some() {
                    self.push(probe.base_radius_px.max(1.0), &wire.name);
                }
            }
        }
    }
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
    let probe = ClickProbe { cursor, view_rot, eye, bounds, lw_display, base_radius_px };
    if probe.outside_pane() {
        return Vec::new();
    }
    let mut all = AllHits::default();
    all.markers(&probe, wires);
    all.edges(&probe, wires);
    // Filled mesh faces join the cycle too, matching `click_hit`.
    all.surfaces(&probe, wires, false);

    // Thickness walls join the cycle so an extruded entity picked on its wall
    // can be stepped past to whatever sits behind it. Ranked at the threshold,
    // below every proximity hit — same convention the text boxes below use.
    //
    // A wall's own edges live on the same wire, so skip any wire the loop above
    // already caught: cycling must not offer one entity twice.
    all.surfaces(&probe, wires, true);
    // SDF text: use the same exact glyph-quad test as `click_hit`; a batched
    // text wire's union AABB may cover empty space between distant runs (#438).
    // Ranked after real geometry (distance = the click threshold).
    all.texts(&probe, wires);
    let mut hits = all.hits;
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    hits.into_iter().map(|(_, name)| name).collect()
}
