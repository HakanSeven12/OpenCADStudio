//! Where wires cross: in space, and on screen only.

use super::*;

fn pair_key(a: &WireModel, b: &WireModel) -> (usize, usize) {
    let a = a as *const WireModel as usize;
    let b = b as *const WireModel as usize;
    (a.min(b), a.max(b))
}

/// Whether the boxes of two wires meet.
fn aabbs_overlap(a: &WireModel, b: &WireModel) -> bool {
    // Bounds are stored as f32 while exact curve evaluation
    // uses f64. Expand by their quantization error so a pair
    // at large drawing coordinates is never rejected merely
    // because its bounds rounded inward.
    let magnitude = a
        .aabb
        .iter()
        .chain(b.aabb.iter())
        .fold(0.0f32, |m, bound| m.max(bound.abs()));
    let pad = (magnitude * f32::EPSILON * 2.0) as f64;
    a.aabb[0] as f64 <= b.aabb[2] as f64 + pad
        && a.aabb[2] as f64 + pad >= b.aabb[0] as f64
        && a.aabb[1] as f64 <= b.aabb[3] as f64 + pad
        && a.aabb[3] as f64 + pad >= b.aabb[1] as f64
}

/// The coplanar pairs with a curve, which Intersection solves exactly: where
/// their chords cross off the true curve there is nothing to snap to, so such a
/// pair offers no apparent crossing (#3858). Each pair is solved once.
#[derive(Default)]
struct ExactPairs(rustc_hash::FxHashMap<(usize, usize), bool>);

impl ExactPairs {
    fn solves(&mut self, a: &WireModel, b: &WireModel) -> bool {
        *self
            .0
            .entry(pair_key(a, b))
            .or_insert_with(|| exact_curve_pair(a, b).is_some())
    }
}

impl SnapPick<'_> {
    /// Intersection: segment-segment intersections (pairwise, gated).
    pub(super) fn crossings<'w, W: WireSource + ?Sized>(
        &mut self,
        near: &Nearby<'w, W>,
        prepared: &mut Vec<Option<PreparedPlanCurves<'w>>>,
    ) {
        let SnapView { cursor_world, cursor_screen, view_rot, eye, bounds } = self.view;
        let wires = near.wires;
        // A whole-wire query (e.g. the grip reference plus the drawing)
        // can include entire survey contours for a tiny cursor aperture.
        // Above the pairwise limit, feed just the local segments to the
        // bounded sweep. Keep the original sources for both associations.
        let aperture = if near.unindexed && near.pairwise {
            None
        } else {
            plan_intersection_radius(
                view_rot, eye, bounds, cursor_world, cursor_screen, self.snapper.osnap_radius_px,
            )
        };
        let fallback = if near.pairwise {
            None
        } else {
            aperture.and_then(|radius| near.plan_segments(radius))
        };
        if near.unindexed && near.pairwise {
            self.self_crossings(near);
        }
        let segments = near.segments
            .as_ref()
            .or_else(|| fallback.as_ref().map(|(_, segs)| segs));
        if let Some(segments) = segments {
            let local_wires = match &fallback {
                Some((near, _)) => near.as_slice(),
                None => &near.crossing_wires(),
            };
            let source = |slot: u32| match &fallback {
                Some((near, _)) => near.get(slot as usize).copied(),
                None => wires.source_wire(slot),
            };
            let resolved = self.curve_crossings(local_wires, aperture, prepared);
            self.sweep_crossings(segments, &source, &resolved);
        } else if near.pairwise && near.crossing.len() >= 2 {
            self.pairwise_crossings(near);
        }
    }

    /// Unindexed fallback: also test non-adjacent segments belonging to the
    /// same wire. A polyline is one entity but its own segments may cross.
    fn self_crossings<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        for &wire in &near.crossing {
            let src = wire_source(wire);
            let segment_count = wire.points.len().saturating_sub(1);

            for ai in 0..segment_count {
                let a0 = wp_f64(wire, ai);
                let a1 = wp_f64(wire, ai + 1);

                let a_min_x = a0.x.min(a1.x);
                let a_max_x = a0.x.max(a1.x);
                let a_min_y = a0.y.min(a1.y);
                let a_max_y = a0.y.max(a1.y);

                for bi in (ai + 1)..segment_count {
                    let b0 = wp_f64(wire, bi);
                    let b1 = wp_f64(wire, bi + 1);

                    // Consecutive polyline segments meet at a normal vertex.
                    // That is already an Endpoint snap, not a self-intersection.
                    if segments_share_endpoint(a0, a1, b0, b1) {
                        continue;
                    }

                    // Cheap AABB rejection before the exact 3-D intersection.
                    if a_max_x < b0.x.min(b1.x)
                        || a_min_x > b0.x.max(b1.x)
                        || a_max_y < b0.y.min(b1.y)
                        || a_min_y > b0.y.max(b1.y)
                    {
                        continue;
                    }

                    if let Some(pt) = seg_intersect_3d(a0, a1, b0, b1) {
                        self.try_pt(pt, SnapType::Intersection, src, None);
                    }
                }
            }
        }
    }

    /// The crossings of every pair with a curve, solved exactly. Returns the
    /// pairs it answered for.
    /// The indexed segment sweep below already handles line-line
    /// intersections. Exact curve solving is needed only when at
    /// least one wire carries analytic curved geometry; testing
    /// every pair here made a large, mostly-linear drawing pay
    /// O(n²) curve-conversion work on every snap evaluation.
    fn curve_crossings<'w>(
        &mut self,
        local_wires: &[&'w WireModel],
        aperture: Option<f64>,
        prepared: &mut Vec<Option<PreparedPlanCurves<'w>>>,
    ) -> rustc_hash::FxHashSet<(usize, usize)> {
        let view = self.view;
        let mut resolved_pairs = rustc_hash::FxHashSet::default();
        let mut curve_work = 0usize;
        // A long survey polyline can carry a line descriptor for
        // every edge. Inspect those once, not once per curved neighbour.
        let curved: Vec<_> = local_wires.iter().map(|w| has_exact_curve(w)).collect();
        'exact_curves: for (idx, &wire_i) in local_wires.iter().enumerate() {
            if !curved[idx] {
                continue;
            }
            let plan = aperture.and_then(|radius| {
                let plane = wire_plane(wire_i)?;
                if plane.normal.abs() != DVec3::Z {
                    return None;
                }
                prepared.resize_with(local_wires.len(), || None);
                let frame = WirePlane {
                    origin: view.cursor_world.with_z(plane.origin.z),
                    axis_x: DVec3::X,
                    axis_y: DVec3::Y,
                    normal: DVec3::Z,
                };
                Some((frame, radius))
            });
            for (other_idx, &wire_j) in local_wires.iter().enumerate() {
                // A curved wire is compared against every later wire,
                // plus earlier straight wires. Curved/curved pairs are
                // handled by their earlier member and are not repeated.
                if other_idx == idx
                    || (other_idx < idx && curved[other_idx])
                    || !aabbs_overlap(wire_i, wire_j)
                {
                    continue;
                }
                curve_work += 1;
                if curve_work > MAX_INDEXED_PAIRWISE_WORK {
                    break 'exact_curves;
                }
                let crossings = if let Some((frame, radius)) = &plan {
                    for (slot, wire) in [(idx, wire_i), (other_idx, wire_j)] {
                        prepare_plan_curves(&mut prepared[slot], wire, frame, *radius);
                    }
                    let curves = |index: usize| prepared[index].as_ref()?.curves.as_deref();
                    curves(idx).zip(curves(other_idx)).map(|(a, b)| {
                        intersect_curves_in_frame(frame, a, b)
                    })
                } else {
                    exact_curve_intersections(wire_i, wire_j)
                };
                if let Some(points) = crossings {
                    // Two wires meet here; attribute the feature to the
                    // first. Association resolution requires both source paths.
                    let src = wire_source(wire_i);
                    for point in points {
                        self.try_pt(point, SnapType::Intersection, src, wire_source(wire_j));
                    }
                    resolved_pairs.insert(pair_key(wire_i, wire_j));
                }
            }
        }
        resolved_pairs
    }

    /// Exact cursor-local sweep: never discard a valid intersection
    /// in dense geometry. Min-X ordering plus Y overlap avoids
    /// comparing segment pairs whose bounds cannot meet. The
    /// pairwise-work budget is counted inside this same pass: hits
    /// are buffered and replayed only when the sweep finishes
    /// within budget, so exceeding the cap contributes nothing
    /// while an in-budget sweep no longer pays for a duplicate
    /// counting iteration. (A cursor within float tolerance of a
    /// segment breaks out before the cap and keeps its hits.)
    fn sweep_crossings<'w>(
        &mut self,
        segments: &[IndexedSegment],
        source: &impl Fn(u32) -> Option<&'w WireModel>,
        resolved_pairs: &rustc_hash::FxHashSet<(usize, usize)>,
    ) {
        let view = self.view;
        let mut local: Vec<&IndexedSegment> = segments.iter().collect();
        local.sort_by(|a, b| a.min_x().total_cmp(&b.min_x()));
        SWEEP_PENDING.with(|cell| {
            let mut pending = cell.borrow_mut();
            pending.clear();
            let mut work = 0usize;
            let mut within_budget = true;
            'intersection_sweep: for i in 0..local.len() {
                let a = local[i];
                for &b in local.iter().skip(i + 1) {
                    if b.min_x() > a.max_x() {
                        break;
                    }
                    work += 1;
                    if work > MAX_INDEXED_PAIRWISE_WORK {
                        within_budget = false;
                        break 'intersection_sweep;
                    }
                    let same_wire_neighbours =
                        a.wire == b.wire && segments_share_endpoint(a.a, a.b, b.a, b.b);

                    if same_wire_neighbours
                        || a.max_y() < b.min_y()
                        || a.min_y() > b.max_y()
                    {
                        continue;
                    }
                    if source(a.wire)
                        .zip(source(b.wire))
                        .is_some_and(|(wa, wb)| resolved_pairs.contains(&pair_key(wa, wb)))
                    {
                        continue;
                    }
                    if let Some(pt) = seg_intersect_3d(a.a, a.b, b.a, b.b) {
                        // One projection serves the aperture gate, the
                        // exact-cursor exit below, and the buffered
                        // replay: its values are bit-identical to what
                        // `try_pt` would compute, so the replay accepts
                        // exactly the hits a direct call would have
                        // evaluated and skips the duplicate projection.
                        let screen = view.screen(pt);
                        let d2 = dist2(screen, view.cursor_screen);
                        if self.in_bounds(screen) && d2 < self.radius2 {
                            pending.push((pt, screen, a.wire, b.wire));
                        }
                        if d2 <= f32::EPSILON {
                            break 'intersection_sweep;
                        }
                    }
                }
            }
            if within_budget {
                for (pt, screen, wire_a, wire_b) in pending.drain(..) {
                    let primary = source(wire_a).and_then(wire_source);

                    let secondary = if wire_a == wire_b {
                        None
                    } else {
                        source(wire_b).and_then(wire_source)
                    };

                    self.try_projected(pt, screen, SnapType::Intersection, primary, secondary);
                }
            }
        });
    }

    fn pairwise_crossings<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        for (i, &wire_i) in near.crossing.iter().enumerate() {
            for &wire_j in &near.crossing[i + 1..] {
                // Curved pairs are solved exactly (bug #1052); see
                // `exact_curve_intersections`'s doc comment.
                if let Some(pts) = exact_curve_intersections(wire_i, wire_j) {
                    let src = wire_source(wire_i);
                    for pt in pts {
                        self.try_pt(pt, SnapType::Intersection, src, wire_source(wire_j));
                    }
                    continue;
                }
                for ai in 0..wire_i.points.len().saturating_sub(1) {
                    // S: pre-convert outside inner loop
                    let a0 = wp_f64(wire_i, ai);
                    let a1 = wp_f64(wire_i, ai + 1);
                    let a_min_x = a0.x.min(a1.x);
                    let a_max_x = a0.x.max(a1.x);
                    let a_min_y = a0.y.min(a1.y);
                    let a_max_y = a0.y.max(a1.y);
                    for bi in 0..wire_j.points.len().saturating_sub(1) {
                        let b0 = wp_f64(wire_j, bi);
                        let b1 = wp_f64(wire_j, bi + 1);
                        // O: tight per-segment AABB overlap cull
                        if a_max_x < b0.x.min(b1.x)
                            || a_min_x > b0.x.max(b1.x)
                            || a_max_y < b0.y.min(b1.y)
                            || a_min_y > b0.y.max(b1.y)
                        {
                            continue;
                        }
                        if let Some(pt) = seg_intersect_3d(a0, a1, b0, b1) {
                            self.try_pt(
                                pt,
                                SnapType::Intersection,
                                wire_source(wire_i),
                                wire_source(wire_j),
                            );
                        }
                    }
                }
            }
        }
    }

    /// Apparent Intersection: where wires cross on screen (pairwise, gated).
    pub(super) fn apparent_crossings<W: WireSource + ?Sized>(&mut self, near: &Nearby<'_, W>) {
        let mut exact = ExactPairs::default();
        if let Some(segments) = &near.segments {
            self.sweep_apparent(near.wires, segments, &mut exact);
        } else if near.crossing.len() >= 2 {
            self.pairwise_apparent(near, &mut exact);
        }
    }

    fn sweep_apparent<W: WireSource + ?Sized>(
        &mut self,
        wires: &W,
        segments: &[IndexedSegment],
        exact: &mut ExactPairs,
    ) {
        let view = self.view;
        // Project once, then run an exact screen-AABB sweep. Unlike the
        // previous 512-item cap this cannot drop the true apparent
        // intersection in a dense aperture.
        let mut projected: Vec<(&IndexedSegment, Point, Point, [f32; 4])> = segments
            .iter()
            .map(|seg| {
                let a = view.screen(seg.a);
                let b = view.screen(seg.b);
                (
                    seg,
                    a,
                    b,
                    [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)],
                )
            })
            .collect();
        projected.sort_by(|a, b| a.3[0].total_cmp(&b.3[0]));
        // Budget fused into this same pass — see the world-space
        // sweep above for the buffering rationale. Hits are pre-gated
        // with the exact `try_pt` conditions and their bit-identical
        // projected screen is carried alongside, so the buffered
        // replay accepts exactly the hits a direct in-loop call would
        // have evaluated, in the same order, without projecting twice.
        SWEEP_PENDING.with(|cell| {
            let mut pending = cell.borrow_mut();
            pending.clear();
            let mut work = 0usize;
            let mut within_budget = true;
            'apparent_sweep: for i in 0..projected.len() {
                let (segment_a, screen_a0, screen_a1, aabb_a) = projected[i];
                for &(segment_b, screen_b0, screen_b1, aabb_b) in
                    projected.iter().skip(i + 1)
                {
                    if aabb_b[0] > aabb_a[2] {
                        break;
                    }
                    work += 1;
                    if work > MAX_INDEXED_PAIRWISE_WORK {
                        within_budget = false;
                        break 'apparent_sweep;
                    }
                    if segment_a.wire == segment_b.wire
                        || aabb_a[3] < aabb_b[1]
                        || aabb_a[1] > aabb_b[3]
                    {
                        continue;
                    }
                    if let Some((ta, _)) =
                        seg_intersect_2d(screen_a0, screen_a1, screen_b0, screen_b1)
                    {
                        if wires
                            .source_wire(segment_a.wire)
                            .zip(wires.source_wire(segment_b.wire))
                            .is_some_and(|(wa, wb)| exact.solves(wa, wb))
                        {
                            continue;
                        }
                        let world_pt =
                            segment_a.a + ta as f64 * (segment_a.b - segment_a.a);
                        let apparent_screen = Point::new(
                            screen_a0.x + ta * (screen_a1.x - screen_a0.x),
                            screen_a0.y + ta * (screen_a1.y - screen_a0.y),
                        );
                        let screen = view.screen(world_pt);
                        if self.in_bounds(screen)
                            && dist2(screen, view.cursor_screen) < self.radius2
                        {
                            pending.push((
                                world_pt,
                                screen,
                                segment_a.wire,
                                segment_b.wire,
                            ));
                        }
                        if dist2(apparent_screen, view.cursor_screen) <= f32::EPSILON {
                            break 'apparent_sweep;
                        }
                    }
                }
            }
            if within_budget {
                for (pt, screen, wire_a, wire_b) in pending.drain(..) {
                    self.try_projected(
                        pt,
                        screen,
                        SnapType::ApparentIntersection,
                        wires.source_wire(wire_a).and_then(wire_source),
                        wires.source_wire(wire_b).and_then(wire_source),
                    );
                }
            }
        });
    }

    fn pairwise_apparent<W: WireSource + ?Sized>(
        &mut self,
        near: &Nearby<'_, W>,
        exact: &mut ExactPairs,
    ) {
        let view = self.view;
        // L: pre-project each in-range wire's points to screen once, not once per segment pair.
        let screen_pts: Vec<Vec<Point>> = near.crossing
            .iter()
            .map(|w| {
                (0..w.points.len())
                    .map(|i| view.screen(wp_f64(w, i)))
                    .collect()
            })
            .collect();

        for (i, &wire_i) in near.crossing.iter().enumerate() {
            let si = &screen_pts[i];
            for (j, &wire_j) in near.crossing.iter().enumerate().skip(i + 1) {
                if exact.solves(wire_i, wire_j) {
                    continue;
                }
                let sj = &screen_pts[j];
                for ai in 0..wire_i.points.len().saturating_sub(1) {
                    let sa0 = si[ai];
                    let sa1 = si[ai + 1];
                    for bi in 0..wire_j.points.len().saturating_sub(1) {
                        let sb0 = sj[bi];
                        let sb1 = sj[bi + 1];
                        if let Some((ta, _)) = seg_intersect_2d(sa0, sa1, sb0, sb1) {
                            let wa0 = wp_f64(wire_i, ai);
                            let wa1 = wp_f64(wire_i, ai + 1);
                            self.try_pt(
                                wa0 + ta as f64 * (wa1 - wa0),
                                SnapType::ApparentIntersection,
                                wire_source(wire_i),
                                wire_source(wire_j),
                            );
                        }
                    }
                }
            }
        }
    }
}
