//! Which wires can matter at the cursor.

use super::*;

const MAX_PAIRWISE_POINTS: usize = 3_000;

/// The wires the pairwise passes compare: only drawn segments or
/// analytic curves can cross another wire. A fill-only or snap-carrier
/// wire has no finite box, so it is in range everywhere; hundreds of
/// thousands of them made those passes quadratic and froze (#1952).
pub(super) fn can_cross(w: &WireModel) -> bool {
    w.points.len() >= 2 || !w.tangent_geoms.is_empty()
}

impl<'w, W: WireSource + ?Sized> Nearby<'w, W> {
    /// `segments` is left out: a live intersection first checks its budget.
    /// The per-wire snaps below skip out-of-aperture wires via `wire_in_range`,
    /// so they stay O(n) and snap at any zoom. Intersection / ApparentIntersection
    /// instead compare pairs of in-range segments — O(k²) — which hangs when the
    /// aperture spans the whole drawing. Count the in-range wires once and gate
    /// only those pairwise passes; the single-wire snaps always run.
    /// Intersection / ApparentIntersection compare every in-range segment
    /// against every other — O(total in-range segments²). Gate on the
    /// in-range *point* (≈ segment) count, not the wire count: a handful of
    /// curved wires, each hundreds of tessellated points, blows the
    /// quadratic up even though the wire count looks modest. (A dense survey
    /// cursor cell held ~1k wires / ~240k points → 15 s pre-gate.)
    pub(super) fn gather(wires: &'w W, view: SnapView, radius_px: f32) -> Self {
        let SnapView { view_rot, bounds, .. } = view;

        // World-space snap radius — derived from the view scale so wires whose
        // entire extent is clearly outside the snap circle can be skipped cheaply
        // before projecting any of their vertices to screen space.
        // Each XY column gives the screen-space length of one world axis.
        // Use both screen components so twisted plan views keep the same aperture.
        let world_snap_r = {
            let x_scale = (view_rot.x_axis.x * bounds.width)
                .hypot(view_rot.x_axis.y * bounds.height) * 0.5;
            let y_scale = (view_rot.y_axis.x * bounds.width)
                .hypot(view_rot.y_axis.y * bounds.height) * 0.5;
            let scale = x_scale.min(y_scale);
            if scale > 1e-6 {
                radius_px / scale
            } else {
                f32::MAX
            }
        };
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        let mut near = Self {
            wires,
            view,
            flat_ortho,
            world_snap_r,
            unindexed: wires.segments().is_none(),
            in_range: InRangeWires::new(),
            nodes: Vec::new(),
            crossing: Vec::new(),
            pairwise: true,
            segments: None,
        };
        let mut in_range_pts = 0usize;
        if near.unindexed {
            for w in wires.iter() {
                if w.is_node_marker() {
                    if near.wire_in_range(w) {
                        near.nodes.push(w);
                    }
                } else if !w.is_display_only() && near.wire_in_range(w) {
                    if can_cross(w) && !near.curve_far_from_cursor(w) {
                        // At least one unit each: a pair costs work even
                        // when neither wire carries points.
                        in_range_pts += w.points.len().max(1);
                        near.crossing.push(w);
                    }
                    near.in_range.push(w);
                }
            }
        }
        near.pairwise = in_range_pts <= MAX_PAIRWISE_POINTS;
        near
    }

    /// Returns false when the wire's AABB does not overlap the snap circle —
    /// safe to skip all vertex work for this wire.
    /// UNBOUNDED_AABB (±infinity) passes through automatically without a
    /// special-case branch because the arithmetic is exact for infinities.
    pub(super) fn wire_in_range(&self, wire: &WireModel) -> bool {
        let view = &self.view;
        // In a tilted or perspective view `cursor_world` lies on the active
        // construction plane, while the visible vertex may be anywhere on
        // the same view ray. A world-XY AABB comparison can therefore reject
        // a 3-D solid corner that is directly under the cursor. The scene's
        // screen-space interaction index already performs the broad phase
        // for those views; small unindexed drawings are cheap enough to let
        // the exact screen-aperture checks below decide.
        if !self.flat_ortho {
            return true;
        }
        // The AABB is stored in f32, so at UTM-scale coordinates each bound
        // is quantized by up to ~1 ulp (≈ coord × 2⁻²³ ≈ 0.7 m at 5.7e6).
        // When zoomed in hard the snap radius shrinks below that, so the
        // raw f32 bound can wrongly exclude a wire the cursor is on. Pad the
        // test by the bound's own quantization so the cull never rejects a
        // genuinely in-range wire (it only ever over-includes, which the
        // per-vertex screen test below then rejects precisely).
        let mag = wire.aabb.iter().fold(0.0f32, |m, c| m.max(c.abs()));
        let pad = (mag * f32::EPSILON * 2.0) as f64;
        let r = self.world_snap_r as f64 + pad;
        view.cursor_world.x + r >= wire.aabb[0] as f64
            && view.cursor_world.x - r <= wire.aabb[2] as f64
            && view.cursor_world.y + r >= wire.aabb[1] as f64
            && view.cursor_world.y - r <= wire.aabb[3] as f64
    }

    /// A circle's box holds its centre, so a huge circle whose curve runs far
    /// outside the aperture is still "in range". It cannot cross anything
    /// here, and its thousands of tessellated points closed the pairwise
    /// gate below for every other wire in the drawing (#3858).
    pub(super) fn curve_far_from_cursor(&self, w: &WireModel) -> bool {
        let view = &self.view;
        self.flat_ortho
            && !w.tangent_geoms.is_empty()
            && w.tangent_geoms.iter().all(|geom| {
                let (center, radius) = match *geom {
                    TangentGeom::Circle { center, radius } => {
                        (DVec3::from(center.map(f64::from)), radius as f64)
                    }
                    TangentGeom::PlanarCircle {
                        center,
                        axis_x,
                        axis_y,
                        radius,
                    }
                    | TangentGeom::Arc {
                        center,
                        axis_x,
                        axis_y,
                        radius,
                        ..
                    } => {
                        let normal = DVec3::from(axis_x).cross(DVec3::from(axis_y));
                        if normal.x.abs() > 1e-9 || normal.y.abs() > 1e-9 {
                            return false;
                        }
                        (DVec3::from(center), radius)
                    }
                    _ => return false,
                };
                let ring = (view.cursor_world.truncate().distance(center.truncate()) - radius.abs())
                    .abs();
                let pad = (center.x.abs().max(center.y.abs()) + radius.abs()) * 1e-9;
                ring.is_finite() && ring > 2.0 * self.world_snap_r as f64 + pad
            })
    }

    pub(super) fn fits_live_intersection(&self) -> bool {
        let wires = self.wires;
        if let Some(segments) = wires.segments() {
            wires.len() <= LIVE_INTERSECTION_MAX_WIRES
                && live_intersection_fits(wires.iter(), Some(segments.len()))
        } else {
            self.crossing.len() <= LIVE_INTERSECTION_MAX_WIRES
                && live_intersection_fits(self.crossing.iter().copied(), None)
        }
    }

    /// The wires near the cursor that can cross another.
    pub(super) fn crossing_wires(&self) -> Vec<&'w WireModel> {
        let wires = self.wires;
        wires
            .iter()
            .filter(|wire| {
                can_cross(wire) && self.wire_in_range(wire) && !self.curve_far_from_cursor(wire)
            })
            .collect()
    }

    /// Few enough crossing segments near the cursor for the bounded sweep.
    pub(super) fn plan_segments(
        &self,
        radius: f64,
    ) -> Option<(Vec<&'w WireModel>, Vec<IndexedSegment>)> {
        plan_intersection_segments(
            &self.crossing,
            self.view.cursor_world,
            radius,
            MAX_PAIRWISE_POINTS,
        )
    }
}
