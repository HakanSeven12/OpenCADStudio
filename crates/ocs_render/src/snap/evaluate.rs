//! The full snap search over the wires near the cursor.

use super::*;

mod crossings;
mod hover;
mod nearby;
mod tangent;

/// One view, and the cursor in it.
#[derive(Clone, Copy)]
pub struct SnapView {
    pub cursor_world: DVec3,
    pub cursor_screen: Point,
    pub view_rot: Mat4,
    pub eye: DVec3,
    pub bounds: Rectangle,
}

impl SnapView {
    pub(super) fn screen(&self, world: DVec3) -> Point {
        world_to_screen(world, self.view_rot, self.eye, self.bounds)
    }

    /// The point drawn nearest the cursor.
    pub(super) fn nearest(&self, points: impl IntoIterator<Item = DVec3>) -> Option<DVec3> {
        points.into_iter().min_by(|a, b| {
            let sa = self.screen(*a);
            let sb = self.screen(*b);
            dist2(sa, self.cursor_screen).total_cmp(&dist2(sb, self.cursor_screen))
        })
    }
}

/// The wires that can matter at the cursor.
struct Nearby<'w, W: WireSource + ?Sized> {
    wires: &'w W,
    view: SnapView,
    flat_ortho: bool,
    world_snap_r: f32,
    /// The source has no spatial index: `in_range`, `nodes` and `crossing` hold
    /// its wires near the cursor. They stay empty for an indexed one, which
    /// answers through `segments`.
    unindexed: bool,
    in_range: InRangeWires<'w>,
    /// POINT wires offer only their Node; their glyph strokes stay out of
    /// every geometric snap.
    nodes: Vec<&'w WireModel>,
    /// The wires the pairwise passes compare.
    crossing: Vec<&'w WireModel>,
    /// Few enough of them to compare every segment with every other.
    pairwise: bool,
    segments: Option<Vec<IndexedSegment>>,
}

/// A candidate's tier, its screen distance² and its sub-priority.
type SnapRank = (u8, f32, u8);

/// The best candidate so far, and what candidates are judged by.
///
/// Object-snap selection is priority-then-distance, NOT nearest-wins.
/// "Continuous" snaps (Nearest, Perpendicular, …) sit on the geometry
/// and are therefore almost always closer to the cursor than a discrete
/// Endpoint/Midpoint/Center, so a pure-distance pick would let them mask
/// every other enabled snap. Instead a higher-priority snap inside the
/// snap circle wins even when a lower-priority one is closer; distance
/// only breaks ties within the same priority. See #118.
struct SnapPick<'s> {
    snapper: &'s Snapper,
    view: SnapView,
    radius2: f32,
    previous: Option<SnapResult>,
    best: Option<SnapResult>,
    rank: SnapRank,
    /// The previous frame's snap, once it passed this frame's bounds,
    /// enabled-mode and snap-aperture tests.
    retained: Option<(SnapResult, f32)>,
}

fn plain_hit(
    world: DVec3,
    screen: Point,
    snap_type: SnapType,
    source: Option<DimensionAssociationSource>,
    secondary_source: Option<DimensionAssociationSource>,
) -> SnapResult {
    SnapResult {
        world,
        screen,
        snap_type,
        tangent_obj: None,
        deferred: None,
        extension_base: None,
        extension_base2: None,
        extension_origin: None,
        extension_dir: None,
        viewport: None,
        source,
        secondary_source,
        model_point: None,
    }
}

impl SnapPick<'_> {
    /// Reject candidates projecting outside the pane rectangle. The GPU
    /// scissors viewport content to exactly `bounds`, but the hit-test wire
    /// set reaches past it (the cull keeps a margin and lines run beyond the
    /// rect), so without this a snap could land on geometry clipped out of
    /// the viewport. `bounds` is the full canvas in model space, so this is a
    /// no-op there.
    fn in_bounds(&self, screen: Point) -> bool {
        self.snapper.snap_in_bounds(screen, self.view.bounds)
    }

    /// Masters are per-system: 2D candidates need the 2D master, 3D
    /// solid candidates answer only to the F4 master.
    fn answers(&self, snap_type: SnapType) -> bool {
        snap_type.is_3d() || self.snapper.snap_enabled
    }

    fn try_pt(
        &mut self,
        world: DVec3,
        snap_type: SnapType,
        src: Option<DimensionAssociationSource>,
        secondary: Option<DimensionAssociationSource>,
    ) {
        if self.answers(snap_type) {
            self.try_projected(world, self.view.screen(world), snap_type, src, secondary);
        }
    }

    /// [`Self::try_pt`] for a sweep that has already projected its candidate.
    fn try_projected(
        &mut self,
        world: DVec3,
        screen: Point,
        snap_type: SnapType,
        src: Option<DimensionAssociationSource>,
        secondary: Option<DimensionAssociationSource>,
    ) {
        if !self.answers(snap_type) || !self.in_bounds(screen) {
            return;
        }
        let d2 = dist2(screen, self.view.cursor_screen);
        // `!(d2 < radius2)` (not `d2 >= radius2`) so a NaN distance from
        // degenerate geometry is rejected: with priority selection a NaN
        // would otherwise pass the gate and be chosen on rank alone,
        // feeding a NaN snap point to the renderer. (#118)
        if d2.partial_cmp(&self.radius2) != Some(std::cmp::Ordering::Less)
            || self.snapper.skipped_in_cycle(world, snap_type)
        {
            return;
        }
        let (tier, sub) = (snap_tier(snap_type), snap_priority(snap_type));
        // The sheet's corner has no object to name: it does not take the
        // place of an object's point that lies on it.
        if self.previous.is_some_and(|old| same_discrete_snap(old, world, snap_type))
            && (src.is_some() || self.retained.is_none())
        {
            self.retained = Some((plain_hit(world, screen, snap_type, src, secondary), d2));
        }
        // Coincident 3D features share pixels (top and bottom face
        // centres coincide in plan view): break exact ties by eye depth
        // so the nearer one wins instead of whichever was evaluated
        // first. 2D geometry is coplanar, so this never triggers there.
        let (best_rank, best_d2, best_sub) = self.rank;
        let eye = self.view.eye;
        let depth_tie = snap_type.is_3d()
            && tier == best_rank
            && (d2 - best_d2).abs() <= 1e-4
            && sub == best_sub
            && self.best.is_some_and(|prev| {
                (world - eye).length_squared() < (prev.world - eye).length_squared()
            });
        if depth_tie || snap_better(tier, d2, sub, self.rank) {
            self.take(plain_hit(world, screen, snap_type, src, secondary), (tier, d2, sub));
        }
    }

    /// Whether a candidate a pass ranks itself beats the best one.
    fn wins(&self, world: DVec3, screen: Point, snap_type: SnapType, rank: SnapRank) -> bool {
        let (tier, d2, sub) = rank;
        d2 < self.radius2
            && self.in_bounds(screen)
            && !self.snapper.skipped_in_cycle(world, snap_type)
            && snap_better(tier, d2, sub, self.rank)
    }

    fn take(&mut self, hit: SnapResult, rank: SnapRank) {
        self.rank = rank;
        self.best = Some(hit);
    }

    /// Grid snap has its own toggle (`grid_snap_on`) and is independent of
    /// the object-snap master (`snap_enabled`) and the object-snap mode set.
    /// Object snaps therefore NEVER catch grid points; only when grid snap is
    /// on can a grid corner be picked. It is evaluated first and at the
    /// lowest priority, so any object snap inside the aperture overrides it.
    /// Unlike object snap, grid snap LOCKS: every point
    /// rounds to the grid — it is not gated by the aperture. (Gating it
    /// would break as soon as the fixed SNAPUNIT spacing differs from the
    /// adaptive visible-grid step on screen.)
    fn grid(&mut self, grid_origin: Vec3, grid_axes: (Vec3, Vec3, Vec3)) {
        let Self { snapper, view, .. } = *self;
        let sx = snapper.snap_spacing_x as f64;
        let sy = snapper.snap_spacing_y as f64;
        // Z has no independent spacing in the dialog; follow X.
        let sz = sx;
        if !(sx.abs() > 1e-9 && sy.abs() > 1e-9 && sz.abs() > 1e-9) {
            return;
        }
        // Round in the UCS grid frame, then map back to world.
        let (ax, ay, az) = grid_axes;
        let ax = ax.normalize_or(Vec3::X).as_dvec3();
        let ay = ay.normalize_or(Vec3::Y).as_dvec3();
        let az = az.normalize_or(Vec3::Z).as_dvec3();
        let origin = grid_origin.as_dvec3();
        let rel = view.cursor_world - origin;
        // The isometric pairs are oblique, so dot products alone are
        // not coordinates. Invert their 2×2 Gram matrix before rounding.
        let aa = ax.dot(ax);
        let ab = ax.dot(ay);
        let bb = ay.dot(ay);
        let det = aa * bb - ab * ab;
        let (ux, uy) = if det.abs() > 1e-9 {
            let ra = rel.dot(ax);
            let rb = rel.dot(ay);
            ((ra * bb - rb * ab) / det, (rb * aa - ra * ab) / det)
        } else {
            (rel.dot(ax), rel.dot(ay))
        };
        let ux = (ux / sx).round() * sx;
        let uy = (uy / sy).round() * sy;
        let uz = (rel.dot(az) / sz).round() * sz;
        let gp = origin + ax * ux + ay * uy + az * uz;
        let screen = view.screen(gp);
        let d2 = dist2(screen, view.cursor_screen);
        // Lock, don't magnet: any in-pane grid point stands, so the
        // cursor jumps grid-to-grid even when the SNAPUNIT spacing
        // is far from the adaptive visible-grid step.
        if self.in_bounds(screen) {
            let rank = (snap_tier(SnapType::Grid), d2, snap_priority(SnapType::Grid));
            self.take(plain_hit(gp, screen, SnapType::Grid, None, None), rank);
        }
    }

    /// Nearest: the closest point on any segment (clamped).
    /// A curved wire's point comes from its exact geometry, not from the
    /// chord under the cursor, which sits inside a wide arc (#3700).
    fn nearest<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        let view = self.view;
        let wires = near.wires;
        if let Some(segments) = &near.segments {
            let mut exact: HashMap<u32, bool> = HashMap::default();
            for seg in segments {
                let wire = wires.source_wire(seg.wire);
                let handled = *exact.entry(seg.wire).or_insert_with(|| {
                    let Some(point) = wire.and_then(|w| exact_nearest(w, view.cursor_world))
                    else {
                        return false;
                    };
                    self.try_pt(point, SnapType::Nearest, wire.and_then(wire_source), None);
                    true
                });
                if handled {
                    continue;
                }
                self.try_pt(
                    nearest_on_segment(view.cursor_world, seg.a, seg.b),
                    SnapType::Nearest,
                    wire.and_then(wire_source),
                    None,
                );
            }
        } else {
            for wire in near.in_range.iter() {
                let src = wire_source(wire);
                if let Some(point) = exact_nearest(wire, view.cursor_world) {
                    self.try_pt(point, SnapType::Nearest, src, None);
                    continue;
                }
                for i in 0..wire.points.len().saturating_sub(1) {
                    let p =
                        nearest_on_segment(view.cursor_world, wp_f64(wire, i), wp_f64(wire, i + 1));
                    self.try_pt(p, SnapType::Nearest, src, None);
                }
            }
        }
    }

    /// Perpendicular: the feet of the perpendiculars from the drawing base `q`.
    fn feet<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>, q: DVec3) {
        let wires = near.wires;
        if let Some(segments) = &near.segments {
            // A curved wire's feet come from its exact geometry once,
            // not from each chord of the tessellation. (#1495)
            let mut exact: HashMap<u32, bool> = HashMap::default();
            for seg in segments {
                let wire = wires.source_wire(seg.wire);
                let handled = *exact.entry(seg.wire).or_insert_with(|| {
                    let Some(feet) = wire.and_then(|w| exact_perpendicular_feet(w, q))
                    else {
                        return false;
                    };
                    for foot in feet {
                        self.try_pt(
                            foot,
                            SnapType::Perpendicular,
                            wire.and_then(wire_source),
                            None,
                        );
                    }
                    true
                });
                if handled {
                    continue;
                }
                if let Some(foot) = perp_foot(q, seg.a, seg.b) {
                    self.try_pt(
                        foot,
                        SnapType::Perpendicular,
                        wires.source_wire(seg.wire).and_then(wire_source),
                        None,
                    );
                }
            }
        } else {
            for wire in near.in_range.iter() {
                let src = wire_source(wire);
                if let Some(feet) = exact_perpendicular_feet(wire, q) {
                    for foot in feet {
                        self.try_pt(foot, SnapType::Perpendicular, src, None);
                    }
                    continue;
                }
                for i in 0..wire.points.len().saturating_sub(1) {
                    if let Some(foot) = perp_foot(q, wp_f64(wire, i), wp_f64(wire, i + 1)) {
                        self.try_pt(foot, SnapType::Perpendicular, src, None);
                    }
                }
            }
        }
    }

    /// Where the ray from `origin` through `through` meets the wires.
    fn ray_crossings<W: WireSource + ?Sized>(
        &mut self,
        near: &Nearby<'_, W>,
        origin: DVec3,
        through: DVec3,
    ) {
        let wires = near.wires;
        if (through - origin).length_squared() <= 1e-18 {
            return;
        }
        // A curved wire meets the ray where its exact curve does, not
        // where a chord of its tessellation does (#4847); `None` leaves a
        // straight wire to its segments, which are exact already.
        let exact_ray = |wire: &WireModel| {
            let points = exact_ray_intersections(wire, origin, through)?;
            Some(
                points
                    .into_iter()
                    .filter(|point| (*point - origin).length_squared() > 1e-18)
                    .collect::<Vec<_>>(),
            )
        };
        if let Some(segments) = &near.segments {
            let mut solved: HashMap<usize, bool> = HashMap::default();
            for segment in segments {
                if let Some(wire) = wires.source_wire(segment.wire) {
                    let key = wire as *const WireModel as usize;
                    let exact = match solved.get(&key) {
                        Some(&exact) => exact,
                        None => {
                            let points = exact_ray(wire);
                            let exact = points.is_some();
                            for point in points.into_iter().flatten() {
                                self.try_pt(point, SnapType::Intersection, wire_source(wire), None);
                            }
                            solved.insert(key, exact);
                            exact
                        }
                    };
                    if exact {
                        continue;
                    }
                }
                if let Some(point) =
                    ray_segment_intersect_3d(origin, through, segment.a, segment.b)
                {
                    if (point - origin).length_squared() > 1e-18 {
                        self.try_pt(
                            point,
                            SnapType::Intersection,
                            wires.source_wire(segment.wire).and_then(wire_source),
                            None,
                        );
                    }
                }
            }
        } else {
            for wire in near.in_range.iter() {
                if let Some(points) = exact_ray(wire) {
                    for point in points {
                        self.try_pt(point, SnapType::Intersection, wire_source(wire), None);
                    }
                    continue;
                }
                let src = wire_source(wire);
                for index in 0..wire.points.len().saturating_sub(1) {
                    if let Some(point) = ray_segment_intersect_3d(
                        origin,
                        through,
                        wp_f64(wire, index),
                        wp_f64(wire, index + 1),
                    ) {
                        if (point - origin).length_squared() > 1e-18 {
                            self.try_pt(point, SnapType::Intersection, src, None);
                        }
                    }
                }
            }
        }
    }

    /// The engaged tracking and construction rays against the wires.
    fn tracked_ray_crossings<W: WireSource + ?Sized>(
        &mut self,
        near: &Nearby<'_, W>,
        construction_ray: Option<(DVec3, DVec3)>,
        additional_construction_rays: &[(DVec3, DVec3)],
    ) {
        let Self { snapper, view, .. } = *self;
        // Check engaged extension tracking rays against nearby real geometry.
        // OTRACK can align the cursor to an acquired segment extension even when
        // Extension OSNAP itself is not the current snap result. Allow Intersection
        // to stop that active extension ray where it crosses drawing geometry.
        if snapper.otrack_enabled {
            for (&origin, dirs) in snapper.tracking_points.iter().zip(&snapper.tracking_dirs) {
                for &dir in dirs {
                    // Only test the extension ray while the cursor is actually
                    // engaged with it, so Intersection does not become Nearest.
                    if self.extension(origin, dir).is_some() {
                        self.ray_crossings(near, origin, origin + dir);
                    }
                }
            }
        }
        if let Some((origin, through)) = construction_ray {
            self.ray_crossings(near, origin, through);
        }
        for &(origin, through) in additional_construction_rays {
            self.ray_crossings(near, origin, through);
        }

        // Check engaged perpendicular tracking rays against nearby geometry.
        if snapper.otrack_enabled && snapper.is_on(SnapType::Perpendicular) {
            for (gi, &origin) in snapper.tracking_points.iter().enumerate() {
                let Some(perp_dirs) = snapper.tracking_perp_dirs.get(gi) else {
                    continue;
                };

                for &dir in perp_dirs {
                    let rel = view.cursor_world - origin;
                    let t = rel.x * dir.x + rel.y * dir.y;
                    let aligned =
                        glam::DVec3::new(origin.x + dir.x * t, origin.y + dir.y * t, origin.z);
                    let aligned_screen = view.screen(aligned);
                    if dist2(aligned_screen, view.cursor_screen) > self.radius2 {
                        continue;
                    }
                    let dir_to_cursor = if t >= 0.0 { dir } else { -dir };
                    self.ray_crossings(near, origin, origin + dir_to_cursor);
                }
            }
        }
    }

    fn extension(&self, origin: DVec3, dir: DVec3) -> Option<DVec3> {
        let SnapView { cursor_world, view_rot, eye, bounds, .. } = self.view;
        extension_snap(
            cursor_world,
            origin,
            dir,
            view_rot,
            eye,
            bounds,
            self.snapper.osnap_radius_px,
        )
    }

    /// Extension: persistent full support lines captured at endpoint acquisition.
    /// The source geometry may be far outside the cursor's spatial query by
    /// the time its extension is used. Keep the outward incident directions
    /// captured with each tracking point instead of rescanning either the
    /// whole drawing or only the now-local candidates.
    fn extensions(&mut self) {
        let Self { snapper, view, .. } = *self;
        for (&origin, dirs) in snapper.tracking_points.iter().zip(&snapper.tracking_dirs) {
            for &dir in dirs {
                if let Some(ext) = self.extension(origin, dir) {
                    self.try_pt(ext, SnapType::Extension, None, None);
                }
            }
        }

        // Extended intersection: intersect both directions of acquired edges whose infinite
        // lines pass near the cursor. At most four acquired points × six
        // directions participate, independent of drawing density.
        let filter2 = (snapper.osnap_radius_px * 2.0).powi(2);
        let mut cand: Vec<(glam::DVec3, glam::DVec3)> = Vec::new();
        for (&origin, dirs) in snapper.tracking_points.iter().zip(&snapper.tracking_dirs) {
            for &dir in dirs {
                let s0 = view.screen(origin);
                let s1 = view.screen(origin + dir);
                let ex = s1.x - s0.x;
                let ey = s1.y - s0.y;
                let l2 = ex * ex + ey * ey;
                if l2 < 1e-6 {
                    continue;
                }
                // Perpendicular screen distance² from the cursor to the line.
                let cross = ex * (view.cursor_screen.y - s0.y) - ey * (view.cursor_screen.x - s0.x);
                if cross * cross / l2 <= filter2 {
                    cand.push((origin, dir));
                }
            }
        }
        for i in 0..cand.len() {
            let (a0, d1) = cand[i];
            for &(b0, d2) in cand.iter().skip(i + 1) {
                if (a0 - b0).length_squared() < 1e-18 {
                    continue;
                }
                let denom = d1.x * d2.y - d1.y * d2.x;
                if denom.abs() < 1e-12 {
                    continue; // parallel
                }
                let t1 = ((b0.x - a0.x) * d2.y - (b0.y - a0.y) * d2.x) / denom;
                let t2 = ((b0.x - a0.x) * d1.y - (b0.y - a0.y) * d1.x) / denom;
                if t1.abs() < 0.05 || t2.abs() < 0.05 {
                    continue;
                }
                // Emit as an Intersection, not an Extension: the crossing is
                // a distinct point and must outrank the per-segment extension
                // feet (which sit closer to the cursor on their own lines),
                // or the cursor would snap to a line instead of the crossing.
                let pt = glam::DVec3::new(a0.x + t1 * d1.x, a0.y + t1 * d1.y, a0.z);
                self.try_pt(pt, SnapType::Intersection, None, None);
            }
        }
    }
}

impl Snapper {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn evaluate_snap<'w, W: WireSource + ?Sized>(
        &self,
        cursor_world: DVec3,
        cursor_screen: Point,
        wires: &'w W,
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        grid_origin: Vec3,
        grid_axes: (Vec3, Vec3, Vec3),
        construction_ray: Option<(DVec3, DVec3)>,
        additional_construction_rays: &[(DVec3, DVec3)],
        previous: Option<SnapResult>,
        intersection_only: bool,
        prepared: &mut Vec<Option<PreparedPlanCurves<'w>>>,
    ) -> Option<SnapResult> {
        // A Perpendicular asked for by name (`PER` typed or picked from the
        // snap menu) answers for the object under the cursor; see
        // `requested`. Every other case evaluates exactly as before.
        if !intersection_only {
            if let Some(hit) = self.requested_perpendicular(
                cursor_world,
                cursor_screen,
                wires,
                view_rot,
                eye,
                bounds,
                previous,
            ) {
                return Some(hit);
            }
        }
        let view = SnapView { cursor_world, cursor_screen, view_rot, eye, bounds };
        let mut pick = SnapPick {
            snapper: self,
            view,
            radius2: self.osnap_radius_px * self.osnap_radius_px,
            previous,
            best: None,
            rank: (u8::MAX, f32::MAX, u8::MAX),
            retained: None,
        };
        if !intersection_only && self.grid_snap_on {
            pick.grid(grid_origin, grid_axes);
        }

        // The 2D object-snap master gates the 2D passes below. With it off,
        // the grid result (if any) and the independent 3D system still stand.
        // (`try_pt` drops 2D candidates itself when the master is off.)
        if !self.snap_enabled && !self.snap3d_enabled {
            return pick.best;
        }

        let mut near = Nearby::gather(wires, view, self.osnap_radius_px);
        if intersection_only && !near.fits_live_intersection() {
            return None;
        }
        near.segments = indexed_segments(wires);

        // Early out: if no unindexed wires overlap the cursor aperture and
        // no persistent tracking points exist, discrete/continuous object snaps
        // cannot hit anything. Avoid running all subsequent pass setups and loops.
        if near.unindexed
            && near.in_range.is_empty()
            && near.nodes.is_empty()
            && self.tracking_points.is_empty()
        {
            return pick.best;
        }

        if !intersection_only {
            self.for_each_discrete_feature(
                wires,
                || near.in_range.iter().chain(near.nodes.iter().copied()),
                |world, snap_type, src| pick.try_pt(world, snap_type, src, None),
            );
            if self.is_on(SnapType::Nearest) {
                pick.nearest(&near);
            }
            // Perpendicular requires a drawing base: no base, no feet. (#716)
            if let Some(base) = self.from_point.filter(|_| self.is_on(SnapType::Perpendicular)) {
                pick.feet(&near, base);
            }
            if self.is_on(SnapType::Intersection) {
                pick.tracked_ray_crossings(&near, construction_ray, additional_construction_rays);
            }
        }
        if self.is_on(SnapType::Intersection) {
            pick.crossings(&near, prepared);
        }
        if intersection_only {
            return keep_stable_snap(pick.best, pick.retained, cursor_screen);
        }
        if self.is_on(SnapType::Extension) && !self.tracking_points.is_empty() {
            pick.extensions();
        }
        if self.is_on(SnapType::ApparentIntersection) && (near.segments.is_some() || near.pairwise)
        {
            pick.apparent_crossings(&near);
        }
        // The 2D master applies to the passes below: they rank their candidates
        // themselves, past the gate in `try_pt`.
        if self.snap_enabled
            && self.is_on(SnapType::Tangent)
            && (self.from_point.is_some() || self.takes_deferred())
        {
            pick.tangents(&near);
        }
        // With Nearest on, the point under the cursor on the curve wins, as the
        // nearer snap; the centre is then taken at the centre itself.
        if self.snap_enabled && self.is_on(SnapType::Center) && !self.is_on(SnapType::Nearest) {
            pick.hovered_centres(&near);
        }
        // With Nearest on, the point under the cursor stands here too.
        if self.snap_enabled
            && self.is_on(SnapType::Perpendicular)
            && !self.is_on(SnapType::Nearest)
        {
            if let Some(base) = self.from_point {
                pick.extended_feet(&near, base);
            }
        }
        if self.snap_enabled
            && matches!(
                pick.best.as_ref().map(|b| b.snap_type),
                None | Some(SnapType::Grid)
            )
        {
            pick.hovered_object(&near);
        }
        if self.offers_deferred() && pick.rank.0 >= snap_tier(SnapType::Nearest) {
            pick.deferred(&near);
        }

        // Only an observed, valid discrete candidate may be held across
        // frames; never keep a previous location absent from this frame.
        let best = keep_stable_snap(pick.best, pick.retained, cursor_screen);
        best.map(|hit| self.with_extension_guides(hit, &view))
    }

    /// If an Extension snap or an extended intersection won, re-find the
    /// endpoint(s) whose ray(s) it lies on so the overlay can draw the dashed
    /// guide line(s) back to them. An Extension yields one base; an extended
    /// intersection yields both crossing extensions. A genuine on-segment
    /// intersection yields none, so its guides simply don't draw. (#238, #247, #259)
    fn with_extension_guides(&self, mut b: SnapResult, view: &SnapView) -> SnapResult {
        if matches!(b.snap_type, SnapType::Extension | SnapType::Intersection) {
            let (b1, b2, ray) = extension_bases_screen(
                b.world,
                &self.tracking_points,
                &self.tracking_dirs,
                view.view_rot,
                view.eye,
                view.bounds,
            );
            b.extension_base = b1;
            b.extension_base2 = b2;
            b.extension_origin = ray.map(|(origin, _)| origin);
            b.extension_dir = ray.map(|(_, dir)| dir);
        }
        b
    }
}
