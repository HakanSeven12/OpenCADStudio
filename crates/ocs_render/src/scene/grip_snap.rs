//! In resident views, reuse a small expansion of nearby nested inserts.
use super::*;
use std::sync::Weak;

/// The weak reference guards against address reuse without retaining a
/// drawing or making the resident geometry immutable during a drag.
pub struct GripSnapCache {
    source: Weak<Vec<WireModel>>,
    epoch: u64,
    block_epoch: u64,
    area: [f64; 4],
    // A dense window remembers the miss instead of retrying on each event.
    expanded: Option<Arc<Vec<WireModel>>>,
}

impl GripSnapCache {
    fn covers(
        &self,
        source: &Arc<Vec<WireModel>>,
        epoch: u64,
        block_epoch: u64,
        query: [f64; 4],
    ) -> bool {
        self.epoch == epoch
            && self.block_epoch == block_epoch
            && self.source.as_ptr() == Arc::as_ptr(source)
            && self.area[0] <= query[0]
            && self.area[1] <= query[1]
            && self.area[2] >= query[2]
            && self.area[3] >= query[3]
    }
}

impl Scene {
    /// Cache nearby insert geometry during a drag, never a snap result.
    pub fn grip_snap_candidates_near(
        &self,
        cache: &mut Option<Box<GripSnapCache>>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> InteractionCandidates {
        let source = if let Some(viewport) = self.session.active_viewport {
            self.model_wires_for_viewport_arc(viewport, bounds.height)
        } else {
            self.hit_test_wires()
        };
        let margin = (radius_px * 12.0).clamp(0.0, 256.0);
        let rects = Self::grip_rects(cursor, view_rot, bounds, radius_px, radius_px + margin);
        if let Some((query, area)) = rects.filter(|_| {
            source.wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
                && self.interaction_source_is_resident(&source.wires, bounds.height)
        }) {
            let candidates =
                self.without_hidden_clouds(self.resident_grip_snap_xy(cache, source.wires, query, area));
            // Only expanded inserts are cached. Query the point table at
            // the current cursor position, just like an ordinary snap.
            if !source.points.is_empty() {
                if let Some(area) = PointArea::around(cursor, radius_px, view_rot, eye, bounds) {
                    return candidates.with_points(source.points.wires_near(&area, true));
                }
            }
            return candidates;
        }
        *cache = None;
        self.interaction_candidates_near(source, cursor, view_rot, eye, bounds, radius_px)
    }

    fn resident_grip_snap_xy(
        &self,
        cache: &mut Option<Box<GripSnapCache>>,
        wires: Arc<Vec<WireModel>>,
        query: [f64; 4],
        area: [f64; 4],
    ) -> InteractionCandidates {
        let epoch = self.epochs.geometry_epoch;
        if let Some(local) = cache
            .as_ref()
            .filter(|c| c.covers(&wires, epoch, self.epochs.block_epoch, query))
        {
            if let Some(expanded) = &local.expanded {
                return InteractionCandidates::from_grip_neighbourhood(Arc::clone(expanded), query);
            }
            return self.indexed_interaction_candidates_xy(
                wires,
                query,
                false,
                false,
                false,
                Some(SnapQueryCategory::Full),
            );
        }
        // A solid can change the epoch on every pointer event. In that case
        // the next event cannot reuse a broad expansion of the current view.
        let changed = cache
            .take()
            .is_some_and(|old| old.epoch != epoch || old.block_epoch != self.epochs.block_epoch);
        let exact = self.indexed_interaction_candidates_xy_stubbed(
            Arc::clone(&wires),
            query,
            false,
            false,
            false,
            Some(SnapQueryCategory::Full),
        );
        // A ready primitive index already handles narrow queries efficiently.
        if exact.segments().is_some() || !exact.has_stubs() {
            return self.materialize_stubs_cached(exact);
        }
        let expanded = if changed {
            None
        } else {
            self.unindexed_interaction_candidates(
                Arc::clone(&wires),
                false,
                Some(SnapQueryCategory::Full),
                Some(area),
            )
            .try_grip_neighbourhood(Self::INTERACTION_INDEX_MIN_WIRES, 32 << 20)
        };
        let local = cache.insert(Box::new(GripSnapCache {
            source: Arc::downgrade(&wires),
            epoch,
            block_epoch: self.epochs.block_epoch,
            area,
            expanded,
        }));
        match &local.expanded {
            Some(wires) => InteractionCandidates::from_grip_neighbourhood(Arc::clone(wires), query),
            None => self.materialize_stubs_cached(exact),
        }
    }

    // Convert both the exact aperture and its reuse margin with the
    // same flat-view scale as the ordinary interaction query.
    fn grip_rects(
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        bounds: iced::Rectangle,
        radius_px: f32,
        window_px: f32,
    ) -> Option<([f64; 4], [f64; 4])> {
        if !cursor.is_finite()
            || !view_rot.is_finite()
            || view_rot.z_axis.x.abs() >= 1e-9
            || view_rot.z_axis.y.abs() >= 1e-9
            || (view_rot.w_axis.w - 1.).abs() >= 1e-6
            || !(radius_px.is_finite() && radius_px > 0.)
        {
            return None;
        }
        let pixels = |axis: glam::Vec4| {
            ((axis.x * bounds.width * 0.5).powi(2) + (axis.y * bounds.height * 0.5).powi(2)).sqrt()
        };
        let scale = pixels(view_rot.x_axis).min(pixels(view_rot.y_axis));
        if !scale.is_finite() || scale <= 1e-6 {
            return None;
        }
        let rect = |px: f32| {
            let r = f64::from(px) / f64::from(scale);
            [cursor.x - r, cursor.y - r, cursor.x + r, cursor.y + r]
        };
        Some((rect(radius_px), rect(window_px)))
    }
}

#[cfg(test)]
mod tests;
