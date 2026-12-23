//! Snap a grip in a cold viewport without building the full display set.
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

pub(super) struct GripWindow {
    viewport: Handle,
    view: u64,
    frozen: HashSet<Handle>,
    epoch: u64,
    block_epoch: u64,
    edited: Vec<Handle>,
    area: [f64; 4],
    wires: Arc<Vec<WireModel>>,
    bounds: Vec<[f32; 4]>,
    pub(super) bytes: usize,
}

impl GripWindow {
    fn contains(&self, query: [f64; 4]) -> bool {
        self.area[0] <= query[0]
            && self.area[1] <= query[1]
            && self.area[2] >= query[2]
            && self.area[3] >= query[3]
    }
    fn query(&self, query: [f64; 4]) -> InteractionCandidates {
        InteractionCandidates::grip_window(Arc::clone(&self.wires), query, &self.bounds)
            .materialize_stubs()
    }
}

impl Scene {
    /// Cache nearby insert geometry during a drag, never a snap result.
    #[allow(clippy::too_many_arguments)]
    pub fn grip_snap_candidates_near(
        &self,
        cache: &mut Option<Box<GripSnapCache>>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
        edited: &[Handle],
    ) -> InteractionCandidates {
        // A cold viewport must get first refusal: fetching the resident
        // source would build the very display set we are trying to avoid.
        if let Some(viewport) = self.session.active_viewport {
            let time = crate::perf::enabled().then(iced::time::Instant::now);
            if let Some(local) =
                self.cold_grip_snap(viewport, cursor, view_rot, bounds, radius_px, edited)
            {
                if time.is_some() {
                    crate::perf_record!(
                        "[perf] grip-source {:.2}ms candidates={}",
                        crate::perf::elapsed_ms(time),
                        local.len()
                    );
                }
                *cache = None;
                return local;
            }
        }
        let source = self.hit_test_wires();
        let margin = (radius_px * 12.0).clamp(0.0, 256.0);
        let rects = Self::grip_rects(cursor, view_rot, bounds, radius_px, radius_px + margin);
        if let Some((query, area)) = rects.filter(|_| {
            source.wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
                && self.interaction_source_is_resident(&source.wires, bounds.height)
        }) {
            let candidates = self.resident_grip_snap_xy(cache, source.wires, query, area);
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
        *cache = None;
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
        let expanded = self
            .unindexed_interaction_candidates(
                Arc::clone(&wires),
                false,
                Some(SnapQueryCategory::Full),
                Some(area),
            )
            .materialize_stubs();
        let fits = expanded.len() <= Self::INTERACTION_INDEX_MIN_WIRES
            && expanded
                .iter()
                .map(WireModel::estimated_resident_bytes)
                .sum::<usize>()
                <= 32 << 20;
        let local = cache.insert(Box::new(GripSnapCache {
            source: Arc::downgrade(&wires),
            epoch,
            block_epoch: self.epochs.block_epoch,
            area,
            expanded: fits.then(|| Arc::new(expanded.iter().cloned().collect())),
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

    fn cold_grip_snap(
        &self,
        viewport: Handle,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        bounds: iced::Rectangle,
        radius_px: f32,
        edited: &[Handle],
    ) -> Option<InteractionCandidates> {
        let block = self.model_space_block_handle();
        // Keep tilted views, live sections and dense top-level models on
        // their existing paths. This walk only bounds block expansion.
        if self.session.current_layout == "Model"
            || self.block_edit.block_edit_block.is_some()
            || self.session.document.entity_count() < Self::INTERACTION_INDEX_MIN_WIRES
            || self.constraint_shading_active()
        {
            return None;
        }
        let (query, area) = Self::grip_rects(
            cursor,
            view_rot,
            bounds,
            radius_px,
            (radius_px * 8.).max(128.),
        )?;
        let spec = self.wire_view_spec(&self.view_spec(
            block,
            Some(self.viewport_annotation_multiplier(viewport)),
            self.viewport_scale_handle(viewport),
            None,
            Some(viewport),
        ));
        let old = self
            .tessellation
            .viewport_complex_lt
            .replace(self.viewport_complex_lt(viewport, false));
        let key = self.resident_wire_key(&spec);
        self.tessellation.viewport_complex_lt.set(old);
        // Prefer an existing viewport set and its incremental patch path.
        if self
            .tessellation
            .resident_wire_sets
            .borrow()
            .contains_key(&key)
        {
            return None;
        }
        let frozen = self.viewport_hidden_handles(viewport);
        let mut slot = self.tessellation.grip_snap.borrow_mut();
        if let Some(cache) = slot.as_mut() {
            if cache.viewport == viewport
                && cache.view == key
                && cache.frozen == frozen
                && cache.block_epoch == self.epochs.block_epoch
                && cache.edited == edited
                && cache.contains(query)
                && (cache.epoch == self.epochs.geometry_epoch
                    || self.replay_since(cache.epoch).is_some_and(|changes| {
                        changes.iter().all(|(h, kind)| {
                            matches!(kind, ChangeKind::Modified) && edited.contains(h)
                        })
                    }))
            {
                cache.epoch = self.epochs.geometry_epoch;
                return Some(cache.query(query));
            }
        }
        if self.active_live_section(block).is_some() {
            return None;
        }
        {
            let members = self.block_members();
            let roots = members.1.get(&block)?;
            if roots.len() >= Self::INTERACTION_INDEX_MIN_WIRES {
                return None;
            }
            let mut inserted = false;
            for entity in roots
                .iter()
                .filter_map(|&h| self.session.document.get_entity(h))
            {
                // Top-level shells get their B-rep vertex snaps in the
                // resident path. A grip must still see those vertices.
                if Self::is_solid_shell_entity(entity) {
                    return None;
                }
                inserted |= matches!(entity, EntityType::Insert(_));
            }
            if !inserted {
                return None;
            }
        }
        // Release the previous window before expanding the next one.
        slot.take();
        drop(slot);
        let window = [
            (area[0] as f32).next_down(),
            (area[1] as f32).next_down(),
            (area[2] as f32).next_up(),
            (area[3] as f32).next_up(),
        ];
        if !window.iter().all(|v| v.is_finite()) {
            return None;
        }
        let old = self
            .tessellation
            .viewport_complex_lt
            .replace(self.viewport_complex_lt(viewport, false));
        let mut wires = self.block_wires_and_points(
            block,
            None,
            None,
            Some(&frozen),
            spec.anno_override,
            spec.annotation_scale,
            spec.all_visible,
            Some(viewport),
            None,
            None,
            Some(window),
        );
        self.tessellation.viewport_complex_lt.set(old);
        self.append_scene_markers(&mut wires, spec.bg);
        if !frozen.is_empty() {
            let hidden = vec![false; wires.len()];
            let layer_frozen = |name: &str| {
                !crate::scene::view::render::is_effective_layer_zero(name)
                    && self
                        .session
                        .document
                        .layers
                        .get(name)
                        .is_some_and(|layer| frozen.contains(&layer.handle))
            };
            if let Some(kept) = crate::scene::model::instance_model::without_objects_and_layers(
                &wires,
                &hidden,
                &layer_frozen,
            ) {
                wires = kept;
            }
        }
        // Use the same bounds and exact candidate test as a cold full set.
        // Building all feature indexes here would also switch the first
        // move to a different intersection solver halfway through a drag.
        let bounds: Vec<_> = wires
            .iter()
            .map(super::pick::interaction_index::grip_snap_bounds)
            .collect();
        let bytes =
            Self::resident_wire_bytes(&wires) + bounds.capacity() * std::mem::size_of::<[f32; 4]>();
        let local = GripWindow {
            bytes,
            viewport,
            view: key,
            frozen,
            epoch: self.epochs.geometry_epoch,
            block_epoch: self.epochs.block_epoch,
            edited: edited.to_vec(),
            area,
            wires: Arc::new(wires),
            bounds,
        };
        let answer = local.query(query);
        *self.tessellation.grip_snap.borrow_mut() = Some(local);
        Some(answer)
    }
}

#[cfg(test)]
mod tests;
