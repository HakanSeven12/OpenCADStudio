//! The hatches and wipeouts a view draws, and the fills a click can hit.

use super::*;

pub(super) fn hatch_interaction_aabb(hatch: &model::hatch_model::HatchModel) -> Option<[f64; 4]> {
    let mut aabb = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y] in hatch.boundary.iter().copied() {
        if !x.is_finite() || !y.is_finite() {
            continue;
        }
        let x = hatch.world_origin[0] + x as f64;
        let y = hatch.world_origin[1] + y as f64;
        aabb[0] = aabb[0].min(x);
        aabb[1] = aabb[1].min(y);
        aabb[2] = aabb[2].max(x);
        aabb[3] = aabb[3].max(y);
    }
    aabb.iter().all(|value| value.is_finite()).then_some(aabb)
}

/// Whether two fill sets draw the same fills: the same models in the same
/// order, over the same shared boundaries, with the same pattern, colour,
/// scale and placement. Shared data is compared by pointer first and by
/// value otherwise, since each build makes its own boundaries; floats are
/// compared exactly, so two sets are merged only when nothing they draw can
/// differ.
pub(super) fn same_fills(a: &[HatchModel], b: &[HatchModel]) -> bool {
    fn same_arc<T: ?Sized + PartialEq>(x: &Option<Arc<T>>, y: &Option<Arc<T>>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || x == y,
            (None, None) => true,
            _ => false,
        }
    }
    // Boundaries separate their rings with NaN, which no `==` matches:
    // points are compared bit for bit.
    fn same_points<const N: usize, F: Copy + Into<f64>>(x: &[[F; N]], y: &[[F; N]]) -> bool {
        x.len() == y.len()
            && x.iter().zip(y).all(|(x, y)| {
                x.iter().zip(y).all(|(&a, &b)| {
                    let (a, b): (f64, f64) = (a.into(), b.into());
                    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
                })
            })
    }
    fn same_boundary<F: Copy + Into<f64>>(x: &Option<Arc<Vec<[F; 2]>>>, y: &Option<Arc<Vec<[F; 2]>>>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y) || same_points(x, y),
            (None, None) => true,
            _ => false,
        }
    }
    use model::hatch_model::{FillPlane, GradientArea, HatchPattern};
    fn same_area(x: &Option<GradientArea>, y: &Option<GradientArea>) -> bool {
        match (x, y) {
            (Some(GradientArea::Frame(x)), Some(GradientArea::Frame(y))) => x == y,
            (Some(GradientArea::Outline(x)), Some(GradientArea::Outline(y))) => {
                Arc::ptr_eq(x, y) || same_points(x, y)
            }
            (None, None) => true,
            _ => false,
        }
    }
    fn same_plane(x: &Option<FillPlane>, y: &Option<FillPlane>) -> bool {
        match (x, y) {
            (Some(x), Some(y)) => x.origin == y.origin && x.x_axis == y.x_axis && x.y_axis == y.y_axis,
            (None, None) => true,
            _ => false,
        }
    }
    fn same_pattern(x: &HatchPattern, y: &HatchPattern) -> bool {
        match (x, y) {
            (HatchPattern::Solid, HatchPattern::Solid) => true,
            (HatchPattern::Pattern(x), HatchPattern::Pattern(y)) => {
                x.len() == y.len()
                    && x.iter().zip(y).all(|(x, y)| {
                        x.angle_deg == y.angle_deg
                            && x.x0 == y.x0
                            && x.y0 == y.y0
                            && x.dx == y.dx
                            && x.dy == y.dy
                            && x.dashes == y.dashes
                    })
            }
            (
                HatchPattern::Gradient { angle_deg, color2, kind, invert, shift, frame },
                HatchPattern::Gradient {
                    angle_deg: other_angle,
                    color2: other_color2,
                    kind: other_kind,
                    invert: other_invert,
                    shift: other_shift,
                    frame: other_frame,
                },
            ) => {
                angle_deg == other_angle
                    && color2 == other_color2
                    && kind == other_kind
                    && invert == other_invert
                    && shift == other_shift
                    && same_area(frame, other_frame)
            }
            _ => false,
        }
    }
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.entity == y.entity
                && (Arc::ptr_eq(&x.boundary, &y.boundary) || same_points(&x.boundary, &y.boundary))
                && same_boundary(&x.boundary_wcs, &y.boundary_wcs)
                && same_boundary(&x.fill_plane_boundary, &y.fill_plane_boundary)
                && same_arc(&x.boundary_exterior, &y.boundary_exterior)
                && same_arc(&x.boundary_sources, &y.boundary_sources)
                && same_arc(&x.boundary_paths, &y.boundary_paths)
                && same_arc(&x.effective_layer, &y.effective_layer)
                && same_plane(&x.fill_plane, &y.fill_plane)
                && same_pattern(&x.pattern, &y.pattern)
                && x.name == y.name
                && x.color == y.color
                && x.aci == y.aci
                && x.scale == y.scale
                && x.angle_offset == y.angle_offset
                && x.line_weight_px == y.line_weight_px
                && x.draw_depth == y.draw_depth
                && x.style == y.style
                && x.world_origin == y.world_origin
                && x.pattern_origin == y.pattern_origin
                && x.render_instance == y.render_instance
        })
}

/// The hosts of a kept fill list whose fills are made anew.
#[derive(Default)]
struct HatchRedo {
    hosts: rustc_hash::FxHashSet<Handle>,
    /// Those of `hosts` that are block references.
    inserts: rustc_hash::FxHashSet<Handle>,
    /// Those of `hosts` that are hatches of the space itself.
    direct: Vec<Handle>,
}

impl Scene {
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn hatch_models_arc(&self) -> Arc<Vec<HatchModel>> {
        self.hatch_models_arc_for_view(true)
    }

    /// Whether `handle` is an INSERT that can place a hatch fill, because a
    /// block it references, directly or nested, holds one. An INSERT of plain
    /// geometry can move without touching any hatch cache. `memo` is the
    /// per-block answer shared across the handles of one validity check.
    pub(super) fn insert_may_place_hatches(
        &self,
        handle: Handle,
        memo: &RefCell<std::collections::HashMap<String, bool>>,
    ) -> bool {
        let Some(entity @ EntityType::Insert(_)) = self.session.document.get_entity(handle) else {
            return false;
        };
        render_graph::entity_render_block_uses(&self.session.document, entity, self.display_settings.annotation_scale)
            .into_iter()
            .filter(|block_use| block_use.active)
            .any(|block_use| {
                render_graph::block_contains_hatch(
                    &self.session.document,
                    &block_use.insert.block_name,
                    &mut memo.borrow_mut(),
                )
            })
    }

    /// Bring a stale resident hatch list up to date by redoing only the
    /// INSERTs that changed since it was built. `None` whenever that is not
    /// provably equivalent to a full rebuild (no replayable journal, a direct
    /// fill or an unknown reference changed), and the caller rebuilds.
    fn patch_hatch_models(
        &self,
        key: &super::state::FillKey,
        target_block: Handle,
        scale: Option<Handle>,
        sel_sig: u64,
    ) -> Option<Arc<Vec<HatchModel>>> {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let (epoch, cached) = {
            let cache = self.caches.hatch_cache.borrow();
            let (epoch, cached_sel, arc) = cache.get(key)?;
            if *cached_sel != sel_sig {
                return None;
            }
            (*epoch, Arc::clone(arc))
        };
        if !self.draw_depths_kept_since(epoch) {
            return None;
        }
        let hosts = {
            let held = self.memos.hatch_hosts.borrow();
            let (weak, hosts) = held.get(key)?;
            if !weak
                .upgrade()
                .is_some_and(|live| Arc::ptr_eq(&live, &cached))
                || hosts.len() != cached.len()
            {
                return None;
            }
            Arc::clone(hosts)
        };
        let changes = self.replay_since(epoch)?;
        let known_hosts: rustc_hash::FxHashSet<Handle> = hosts
            .iter()
            .copied()
            .filter(|host| !host.is_null())
            .collect();
        let redo = self.hatch_redo(&changes, &known_hosts, target_block)?;
        let fresh = if redo.inserts.is_empty() {
            Vec::new()
        } else {
            self.hatch_models_for_hosts(
                target_block,
                &redo.inserts,
                scale,
                self.annotation_all_visible(),
            )
        };
        let mut models = Vec::with_capacity(cached.len());
        let mut new_hosts = Vec::with_capacity(cached.len());
        for (model, host) in cached.iter().zip(hosts.iter()) {
            if redo.hosts.contains(host) {
                continue;
            }
            models.push(model.clone());
            new_hosts.push(*host);
        }
        if !redo.direct.is_empty() {
            let all_visible = self.annotation_all_visible();
            let bg = self.current_bg();
            let depths = self.draw_depth_map();
            for &handle in &redo.direct {
                if !self.hatch_fill_shown(handle, target_block, None, scale, all_visible) {
                    continue;
                }
                let (backdrop, fill) = self.synced_hatch_model(
                    handle,
                    &self.models.hatches[&handle],
                    scale,
                    None,
                    bg,
                    &depths,
                    false,
                );
                for model in backdrop.into_iter().chain(std::iter::once(fill)) {
                    models.push(model);
                    new_hosts.push(handle);
                }
            }
        }
        let fresh_count = fresh.len();
        for (host, model) in fresh {
            new_hosts.push(host);
            models.push(model);
        }
        let arc = Arc::new(models);
        self.caches.hatch_cache.borrow_mut().insert(
            key.clone(),
            (self.epochs.geometry_epoch, sel_sig, Arc::clone(&arc)),
        );
        self.memos.hatch_hosts
            .borrow_mut()
            .insert(key.clone(), (Arc::downgrade(&arc), Arc::new(new_hosts)));
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] hatch-models patch={:.1}ms hosts={} fresh={} models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                redo.hosts.len(),
                fresh_count,
                arc.len(),
            );
        }
        Some(arc)
    }

    /// Which hosts of a fill list `changes` make stale. `None` when they may
    /// reach fills a patch does not rebuild.
    fn hatch_redo(
        &self,
        changes: &[(Handle, ChangeKind)],
        known_hosts: &rustc_hash::FxHashSet<Handle>,
        target_block: Handle,
    ) -> Option<HatchRedo> {
        let mut memo = std::collections::HashMap::new();
        let HatchRedo { mut hosts, mut inserts, mut direct } = HatchRedo::default();
        for (handle, _) in changes {
            if self.models.hatches.contains_key(handle) {
                // Direct hatches can be updated by handle. A hatch inside a
                // block can affect many placements and still needs the full
                // path.
                let entity = self.session.document.get_entity(*handle)?;
                if !self.belongs_to_visible_block(
                    *handle,
                    entity.common().owner_handle,
                    target_block,
                ) {
                    return None;
                }
                hosts.insert(*handle);
                direct.push(*handle);
                continue;
            }
            match self.session.document.get_entity(*handle) {
                // Gone: harmless when it drew fills as a reference, unknown
                // otherwise (it may have been a direct fill).
                None => {
                    if !known_hosts.contains(handle) {
                        return None;
                    }
                    hosts.insert(*handle);
                }
                Some(EntityType::Insert(_)) => {
                    hosts.insert(*handle);
                    inserts.insert(*handle);
                }
                // Another kind of reference (a dimension's arrowhead block,
                // say) is not rebuilt per host here.
                Some(entity) => {
                    if known_hosts.contains(handle)
                        || render_graph::entity_render_block_uses(
                            &self.session.document,
                            entity,
                            self.display_settings.annotation_scale,
                        )
                        .into_iter()
                        .filter(|block_use| block_use.active)
                        .any(|block_use| {
                            render_graph::block_contains_hatch(
                                &self.session.document,
                                &block_use.insert.block_name,
                                &mut memo,
                            )
                        })
                    {
                        return None;
                    }
                }
            }
        }
        Some(HatchRedo { hosts, inserts, direct })
    }

    pub(super) fn hatch_models_arc_for_view(&self, requested_tint_selected: bool) -> Arc<Vec<HatchModel>> {
        let shaded = self.block_edit.block_edit_block.filter(|_| self.constraint_shading_active());
        if let Some(block) = shaded {
            let _ = self.block_constraint_report(block);
        }
        // Model-space selection is rendered as a tiny overlay. Keep the
        // resident model set stable across select/deselect so its expensive
        // tessellation/style sync and GPU buffers remain warm.
        let tint_selected = requested_tint_selected && self.session.current_layout != "Model";
        // Hatch models bake the selection tint (issue #71), so they depend on
        // the selected set in paper layouts, but NOT on hover. Keying on
        // `selection_generation` (which also bumps on every hover) made each
        // hover-over a new entity rebuild every hatch model.
        let sel_sig = if tint_selected {
            self.selected_hatch_sig()
        } else {
            0
        };
        let target_block = self.content_render_block_handle();
        let hatch_memo = RefCell::new(std::collections::HashMap::new());
        let key = (
            target_block,
            if self.constraint_shading_active() {
                format!("{}:constraint-status", self.session.current_layout)
            } else {
                self.session.current_layout.clone()
            },
            self.view_walk_sig(target_block),
        );
        {
            let reuse = {
                let cache = self.caches.hatch_cache.borrow();
                match cache.get(&key) {
                    // Selection tint is baked in, so the selected set must also
                    // match; category = a changed direct fill or an INSERT
                    // whose expanded block tree can contain hatch fills.
                    Some((cached_epoch, cached_sel, arc))
                        if *cached_sel == sel_sig
                            && self.category_cache_valid(
                                *cached_epoch,
                                CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INSERT_HATCH,
                                |h| {
                                    self.models.hatches.contains_key(&h)
                                        || self.insert_may_place_hatches(h, &hatch_memo)
                                        // An INSERT that drew fills before
                                        // the edit (repointed to a plain
                                        // block) still changes the list.
                                        || self.memos.hatch_hosts.borrow().get(&key).is_some_and(
                                            |(_, hosts)| hosts.contains(&h),
                                        )
                                },
                            ) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _, _)) = self.caches.hatch_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        // Out of date, but when the journal reaches back to the cached list
        // and only some INSERTs changed, redo just those references' fills.
        if !tint_selected && !self.constraint_shading_active() {
            if let Some(arc) = self.patch_hatch_models(&key, target_block, scale, sel_sig) {
                return arc;
            }
        }
        let build_started = crate::perf::enabled().then(iced::time::Instant::now);
        let (models, hosts) =
            self.synced_hatch_models_hosted(&self.view_spec(target_block, None, scale, None, None), tint_selected);
        let arc = Arc::new(models);
        self.memos.hatch_hosts
            .borrow_mut()
            .insert(key.clone(), (Arc::downgrade(&arc), Arc::new(hosts)));
        let build_ms = crate::perf::elapsed_ms(build_started);
        if build_ms >= 1.0 {
            crate::perf_record!(
                "[perf] hatch-models rebuild={build_ms:.1}ms models={} source_hatches={} selected={} tint_selected={tint_selected}",
                arc.len(),
                self.models.hatches.len(),
                self.session.selection_set.selected.len(),
            );
        }
        self.caches.hatch_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, sel_sig, Arc::clone(&arc)));
        arc
    }

    /// Order-independent signature of the selected set. Cheap (the set is
    /// normally a handful of entities) and unchanged by hover, so caches that
    /// only depend on what's *selected* don't thrash on rollover.
    pub(super) fn selected_set_sig(&self) -> u64 {
        let mut sig: u64 = self.session.selection_set.selected.len() as u64;
        for h in self.session.selection_set.selected.iter() {
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        sig
    }

    pub(super) fn selected_hatch_sig(&self) -> u64 {
        self.selection_summary().0
    }

    /// Whether a table is among the selected entities.
    pub(crate) fn table_selected(&self) -> bool {
        self.selection_summary().1
    }

    pub(super) fn selection_summary(&self) -> (u64, bool) {
        let set = &self.session.selection_set;
        let key = (
            set.selection_generation,
            self.epochs.geometry_epoch,
            set.selected.len(),
            self.models.hatches.len(),
        );
        if let Some((cached, summary)) = self.caches.selection_summary.get() {
            if cached == key {
                return summary;
            }
        }
        let mut sig = 0u64;
        let mut count = 0u64;
        let mut table = false;
        for &h in &set.selected {
            let entity = self.session.document.get_entity(h);
            table |= matches!(entity, Some(EntityType::Table(_)));
            if !self.models.hatches.contains_key(&h) && !matches!(entity, Some(EntityType::Insert(_))) {
                continue;
            }
            count += 1;
            sig ^= h.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        let summary = (sig ^ count, table);
        self.caches.selection_summary.set(Some((key, summary)));
        summary
    }

    /// Whether a wipeout-model set cached at `cached_epoch` is still current.
    ///
    /// The displayed set also contains masks expanded from INSERTs. COPY and
    /// grip edits modify or add INSERT handles without changing the child
    /// WIPEOUT entity, so both categories count, removed INSERTs included via
    /// the recorded removal bits. Moving plain geometry touches neither and
    /// leaves the set exactly as it was.
    ///
    /// Both cache paths ask through here, because they did not: the
    /// per-viewport one compared `geometry_epoch` outright, so a drag of plain
    /// geometry in a paper-space viewport rebuilt every mask in the drawing —
    /// 96 ms a frame, 153 frames of one measured drag, 14.8 s in all — while
    /// the same drag in model space kept them. Sharing the predicate is what
    /// stops the two drifting apart again.
    pub(super) fn wipeout_cache_current(&self, cached_epoch: u64, cached_empty: bool) -> bool {
        let any_wipeout = std::cell::OnceCell::<bool>::new();
        let mut block_wipeouts = std::collections::HashMap::new();
        let attached = &self.session.visibility.attached_graphics;
        let dependencies = self.caches.dependency_index_cache.borrow();
        let mask_hosts = dependencies
            .as_ref()
            .filter(|_| cached_empty && self.block_edit.block_edit_block.is_none())
            .map(|index| &index.wipeout_hosts);
        self.category_cache_valid_with_kind(
            cached_epoch,
            CACHE_CATEGORY_WIPEOUT | CACHE_CATEGORY_INSERT_HATCH,
            |h, kind| {
                if attached.masks_with(h) {
                    return true;
                }
                // An INSERT only matters when a block it places holds a mask;
                // moving plain geometry leaves the set as it was.
                match self.session.document.get_entity(h) {
                    Some(EntityType::Wipeout(_)) => true,
                    // An addition has no old placement to invalidate. Reuse
                    // the mask cache when the new reference contains none.
                    Some(EntityType::Insert(reference)) if kind == ChangeKind::Added => {
                        render_graph::block_contains_wipeout(
                            &self.session.document,
                            &reference.block_name,
                            &mut block_wipeouts,
                        )
                    }
                    // An empty cache has no old placements to remove. If the
                    // live graph also has no path from this entity to a mask,
                    // this edit cannot add one to the cached view.
                    Some(_) if mask_hosts.is_some() => {
                        mask_hosts.is_some_and(|hosts| hosts.contains(&h))
                    }
                    // Without a single mask in the drawing no INSERT can place
                    // one; skip walking the block tree of every edited INSERT.
                    Some(EntityType::Insert(_))
                        if !*any_wipeout.get_or_init(|| {
                            self.session.document
                                .entities()
                                .any(|e| matches!(e, EntityType::Wipeout(_)))
                        }) =>
                    {
                        false
                    }
                    // No host list is kept: the INSERT may have placed a mask
                    // before the edit (its block repointed), so any INSERT
                    // edit counts.
                    Some(EntityType::Insert(_)) => true,
                    _ => false,
                }
            },
        )
    }

    pub fn wipeout_models_arc(&self) -> Arc<Vec<HatchModel>> {
        let target_block = self.content_render_block_handle();
        let scale = if self.session.current_layout == "Model" {
            self.displayed_annotation_scale_handle()
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let view = (
            target_block,
            self.session.current_layout.clone(),
            self.view_walk_sig(target_block),
        );
        let key = (view, self.paper_mask_sig(target_block, scale));
        {
            let reuse = {
                let cache = self.caches.wipeout_cache.borrow();
                match cache.get(&key) {
                    Some((cached_epoch, arc))
                        if self.wipeout_cache_current(*cached_epoch, arc.is_empty()) =>
                    {
                        Some(Arc::clone(arc))
                    }
                    _ => None,
                }
            };
            if let Some(arc) = reuse {
                if let Some((e, _)) = self.caches.wipeout_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        let arc = Arc::new(self.wipeout_models(
            target_block,
            None,
            scale,
            self.annotation_all_visible(),
            None,
        ));
        if let Some(started) = rebuild_started {
            crate::perf_record!(
                "[perf] wipeout-models rebuild={:.1}ms models={}",
                started.elapsed().as_secs_f64() * 1000.0,
                arc.len(),
            );
        }
        self.caches.wipeout_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Hatch / 2-D-solid fills for a content viewport, with its frozen layers
    /// removed. Cached per frozen-set signature (viewports sharing a frozen set
    /// share the build). No frozen layers → the shared unfiltered set.
    pub fn hatch_models_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
        tint_selected: bool,
    ) -> Arc<Vec<HatchModel>> {
        let tint_selected = tint_selected && self.session.current_layout != "Model";
        if viewport.is_null() && frozen.is_empty() {
            return self.hatch_models_arc_for_view(tint_selected);
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport).filter(|_| self.fills_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61)
            ^ self.viewport_style_key(Some(viewport)).rotate_left(23);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        let sel = if tint_selected {
            self.selected_hatch_sig()
        } else {
            0
        };
        // Still the answer while no fill and no block reference changed: an
        // edit of a line used to rebuild and upload every viewport's fills.
        // Any changed INSERT counts, whatever block it now shows, since it
        // may have placed fills before.
        let reuse = match self.caches.frozen_hatch_cache.borrow().get(&key) {
            Some((e, s, arc))
                if *s == sel
                    && self.category_cache_valid(
                        *e,
                        CACHE_CATEGORY_HATCH | CACHE_CATEGORY_INSERT_HATCH,
                        |h| {
                            self.models.hatches.contains_key(&h)
                                || matches!(
                                    self.session.document.get_entity(h),
                                    Some(EntityType::Insert(_))
                                )
                        },
                    ) =>
            {
                Some(Arc::clone(arc))
            }
            _ => None,
        };
        if let Some(arc) = reuse {
            if let Some((e, _, _)) = self.caches.frozen_hatch_cache.borrow_mut().get_mut(&key) {
                *e = self.epochs.geometry_epoch;
            }
            return arc;
        }
        let spec = ViewSpec { all_visible, ..self.view_spec(target_block, None, scale, Some(frozen), Some(viewport)) };
        let built = self.synced_hatch_models(&spec, tint_selected);
        // A viewport whose scale, frozen layers and overrides change none of
        // its fills draws the very set another viewport keeps: that set is
        // shared, so its buffers are uploaded once for the sheet (each
        // viewport at another scale kept and uploaded a copy of its own).
        let shared = self.caches.frozen_hatch_cache.borrow().iter().find_map(|(other, (epoch, other_sel, fills))| {
            (other.0 == target_block
                && other.1 == self.session.current_layout
                && *other_sel == sel
                && *epoch == self.epochs.geometry_epoch
                && same_fills(fills, &built))
            .then(|| Arc::clone(fills))
        });
        let arc = shared.unwrap_or_else(|| Arc::new(built));
        self.caches.frozen_hatch_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, sel, Arc::clone(&arc)));
        arc
    }

    /// Wipeout fills for a content viewport, with its frozen layers removed.
    pub fn wipeout_models_for_viewport(
        &self,
        viewport: Handle,
        frozen: &HashSet<Handle>,
    ) -> Arc<Vec<HatchModel>> {
        if viewport.is_null() && frozen.is_empty() {
            return self.wipeout_models_arc();
        }
        let target_block = self.content_render_block_handle();
        let scale = self.viewport_scale_handle(viewport);
        let paper_masks = self.paper_mask_sig(target_block, scale);
        let scale = scale.filter(|_| paper_masks != 0 || self.fills_follow_scale());
        let all_visible = self.annotation_all_visible();
        let context_sig = paper_masks.rotate_left(17)
            ^ scale.map_or(0, |handle| handle.value())
            ^ u64::from(all_visible).rotate_left(61);
        let layer_walk =
            self.render_space_layer_walk(target_block, (!viewport.is_null()).then_some(viewport));
        let sig = Self::frozen_layers_sig(frozen) ^ context_sig ^ Self::layer_walk_sig(layer_walk);
        let key = (target_block, self.session.current_layout.clone(), sig);
        {
            let reuse = match self.caches.frozen_wipeout_cache.borrow().get(&key) {
                Some((cached_epoch, arc))
                    if self.wipeout_cache_current(*cached_epoch, arc.is_empty()) =>
                {
                    Some(Arc::clone(arc))
                }
                _ => None,
            };
            if let Some(arc) = reuse {
                // Carry the entry forward, as the model-space path does: left
                // at its original epoch it would eventually fall below
                // `geometry_journal_floor`, where no delta can be replayed and
                // every later edit rebuilds it again.
                if let Some((e, _)) = self.caches.frozen_wipeout_cache.borrow_mut().get_mut(&key) {
                    *e = self.epochs.geometry_epoch;
                }
                return arc;
            }
        }
        let built = self.wipeout_models(
            target_block,
            Some(frozen),
            scale,
            all_visible,
            (!viewport.is_null()).then_some(viewport),
        );
        // As for the fills: a viewport whose wipeouts are another's draws
        // that set, so the sheet uploads it once.
        let shared = self.caches.frozen_wipeout_cache.borrow().iter().find_map(|(other, (epoch, wipeouts))| {
            (other.0 == target_block
                && other.1 == self.session.current_layout
                && *epoch == self.epochs.geometry_epoch
                && same_fills(wipeouts, &built))
            .then(|| Arc::clone(wipeouts))
        });
        let arc = shared.unwrap_or_else(|| Arc::new(built));
        self.caches.frozen_wipeout_cache
            .borrow_mut()
            .insert(key, (self.epochs.geometry_epoch, Arc::clone(&arc)));
        arc
    }

    /// Only the handles of editable, visible HATCH entities. Modification
    /// commands need these in addition to the wire-based entity list: hatch
    /// fills are rendered separately and otherwise never reach TRIM.
    /// Unlike visible_hatches_for_click this never clones GPU hatch models.
    pub fn visible_hatch_handles_for_edit(&self) -> Vec<Handle> {
        let interactive = self.hatch_interaction_filter();
        self.models.hatches
            .keys()
            .copied()
            .filter(|handle| {
                interactive(*handle)
                    && matches!(
                        self.session.document.get_entity(*handle),
                        Some(EntityType::Hatch(_))
                    )
                    && !self.session.is_reference_only(*handle)
            })
            .collect()
    }

    /// The hatch of `owner` drawn on top at `point`, seen from above: inside
    /// its boundary and, for a pattern, within `tolerance` of a stroke.
    pub fn fill_at_point_xy(&self, owner: Handle, point: glam::DVec2, tolerance: f64) -> Option<Handle> {
        let depths = self.draw_depth_map();
        let depth = |handle: &Handle| depths.get(&handle.value()).copied().unwrap_or([0.0; 2]);
        self.visible_hatches_for_click(None)
            .into_iter()
            .filter(|(handle, hatch)| {
                let owned = self
                    .session.document
                    .get_entity(*handle)
                    .is_some_and(|entity| {
                        matches!(entity, EntityType::Hatch(_)) && entity.common().owner_handle == owner
                    });
                if !owned {
                    return false;
                }
                let ring: Vec<iced::Point> = hatch
                    .world_outline()
                    .into_iter()
                    .map(|[x, y, _]| iced::Point::new(x as f32, y as f32))
                    .collect();
                let local = iced::Point::new(
                    (point.x - hatch.world_origin[0]) as f32,
                    (point.y - hatch.world_origin[1]) as f32,
                );
                ring.len() >= 3
                    && pick::hit_test::point_in_polygon(local, &ring)
                    && (!hatch.lies_level()
                        || hatch
                            .pattern_distance([point.x, point.y])
                            .is_none_or(|distance| distance <= tolerance))
            })
            .map(|(handle, _)| handle)
            .max_by(|a, b| {
                let (da, db) = (depth(a), depth(b));
                da[0]
                    .total_cmp(&db[0])
                    .then(da[1].total_cmp(&db[1]))
                    .then(a.value().cmp(&b.value()))
            })
    }

    /// Hatches eligible for click / box / lasso hit-testing in the current
    /// layout. Filters out block-internal source hatches (stored in
    /// `self.models.hatches` at block-local coords for the block-defn position,
    /// which doesn't project correctly through the offset-rel view_proj
    /// and was causing the wrong hatch to be selected on click).
    pub fn visible_hatches_for_click(
        &self,
        candidate_handles: Option<&HashSet<Handle>>,
    ) -> HashMap<Handle, HatchModel> {
        let interactive = self.hatch_interaction_filter();
        // A fill on the sheet is picked where the sheet draws it.
        let drawn = self.sheet_drawn_hatch_model();
        let visible = |h: Handle, m: &HatchModel| {
            interactive(h).then(|| (h, drawn(h, m).unwrap_or_else(|| m.clone())))
        };
        if let Some(handles) = candidate_handles {
            handles
                .iter()
                .filter_map(|&handle| {
                    self.models.hatches
                        .get(&handle)
                        .and_then(|hatch| visible(handle, hatch))
                })
                .collect()
        } else {
            self.models.hatches
                .iter()
                .filter_map(|(&handle, hatch)| visible(handle, hatch))
                .collect()
        }
    }

    /// Whether a fill takes part in picking. The layout block and annotation
    /// state each search the document's objects, so they are resolved once
    /// per filter, not once per fill (#2023).
    pub(super) fn hatch_interaction_filter(&self) -> impl Fn(Handle) -> bool + '_ {
        let scale = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let block = self.interaction_block_handle();
        move |handle| {
            let Some(entity) = self.session.document.get_entity(handle) else {
                return false;
            };
            // Use the SOLID's WCS-aware wire fill for interaction as well as
            // drawing. Its cached HatchModel is flattened to XY for plotting
            // and must not leave an invisible selection target at z=0 (#617).
            if matches!(entity, EntityType::Solid(_)) {
                return false;
            }
            let common = entity.common();
            // First: most fills of a drawing with references sit in blocks.
            self.belongs_to_visible_block(handle, common.owner_handle, block)
                && !self.display_entity_invisible(common)
                && !self.entity_temporarily_hidden(handle)
                && !self.entity_layer_hidden(handle, &common.layer)
                && !self.entity_interaction_layer_frozen(handle, &common.layer)
                && !crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    common,
                    scale,
                    all_visible,
                )
        }
    }

    /// The fill the sheet draws for a hatch on it: the representation of the
    /// scale the sheet stores, rebuilt as `paper_canvas_hatches` does, while
    /// the cache holds the displayed scale's. `None` where the cached fill is
    /// the drawn one. The sheet and its scale are resolved once per call.
    pub(super) fn sheet_drawn_hatch_model(&self) -> impl Fn(Handle, &HatchModel) -> Option<HatchModel> + '_ {
        let sheet = self
            .current_sheet_block_handle()
            .map(|block| (block, self.session.paper_annotation_scale_handle()));
        move |handle: Handle, model: &HatchModel| {
            let (block, scale) = sheet?;
            let entity = self.session.document.get_entity(handle)?;
            if !matches!(entity, EntityType::Hatch(_))
                || !self.belongs_to_visible_block(handle, entity.common().owner_handle, block)
            {
                return None;
            }
            // Only an object with representations draws another fill.
            crate::scene::annotative::active_object_context_for_scale(
                &self.session.document,
                handle,
                scale,
            )?;
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                scale,
            );
            let EntityType::Hatch(dxf) = contextual.as_ref() else {
                return None;
            };
            let mut drawn = Self::hatch_model_from_dxf(dxf, model.color)?;
            drawn.entity = model.entity;
            Some(drawn)
        }
    }

    pub(super) fn hatch_pick_sources(&self) -> Option<Arc<render_graph::HatchSources>> {
        let document = &self.session.document;
        if document.entity_count() < 65_536 || Self::low_memory_viewing() {
            return None;
        }
        let mut cache = self.caches.hatch_sources.borrow_mut();
        let epoch = self.epochs.geometry_epoch;
        if let Some((stamp, sources)) = cache.as_mut() {
            if *stamp == epoch || self.view_masks_only_since(*stamp) {
                *stamp = epoch;
                return sources.clone();
            }
        }
        let sources = render_graph::HatchSources::build(document).map(Arc::new);
        *cache = Some((epoch, sources.clone()));
        sources
    }

    /// Instanced hatch models keyed by their block-backed host handle.
    pub fn insert_hatches_for_click(&self) -> Arc<HashMap<Handle, Vec<HatchModel>>> {
        let interaction_block = self.interaction_block_handle();
        let space_key = self.interaction_fill_space_key();
        {
            let c = self.caches.insert_hatch_cache.borrow();
            if let Some(&(epoch, _, ref arc)) = c.iter().find(|(_, space, _)| *space == space_key) {
                if self.category_cache_valid(epoch, CACHE_CATEGORY_INSERT_HATCH, |handle| {
                        self.session.document.get_entity(handle).is_some_and(|entity| {
                            render_graph::entity_render_block_uses(
                                &self.session.document,
                                entity,
                                self.display_settings.annotation_scale,
                            )
                            .into_iter()
                            .any(|block_use| block_use.active)
                        })
                    })
                {
                    let arc = Arc::clone(arc);
                    drop(c);
                    if let Some((cached_epoch, _, _)) = self
                        .caches
                        .insert_hatch_cache
                        .borrow_mut()
                        .iter_mut()
                        .find(|(_, space, _)| *space == space_key)
                    {
                        *cached_epoch = self.epochs.geometry_epoch;
                    }
                    return arc;
                }
            }
        }
        // Only some entities changed since the cached map was built (no
        // structural delta in between): rebuild the entries of those
        // entities alone. A paste of many INSERTs otherwise paid a walk of
        // every block reference in the drawing on the first click after it.
        let stale = {
            let mut cache = self.caches.insert_hatch_cache.borrow_mut();
            cache
                .iter()
                .position(|(_, space, _)| *space == space_key)
                .map(|position| cache.remove(position))
        };
        if let Some((epoch, cached_space, mut map)) = stale {
            if cached_space == space_key && self.draw_depths_kept_since(epoch) {
                if let Some(changes) = self.replay_since(epoch) {
                    let changed: Vec<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
                    let fresh = self.collect_insert_hatches(
                        interaction_block,
                        None,
                        changed
                            .iter()
                            .filter_map(|handle| self.session.document.get_entity(*handle)),
                    );
                    let entries = Arc::make_mut(&mut map);
                    for handle in &changed {
                        entries.remove(handle);
                    }
                    entries.extend(fresh);
                    keep_by_space(
                        &mut self.caches.insert_hatch_cache.borrow_mut(),
                        (self.epochs.geometry_epoch, space_key, Arc::clone(&map)),
                    );
                    return map;
                }
            }
        }
        if crate::perf::enabled() {
            let cache = self.caches.insert_hatch_cache.borrow();
            crate::perf_record!(
                "[perf] insert-hatches rebuild space={space_key:x} held={:?} epoch={}",
                cache.iter().map(|(epoch, space, _)| (*epoch, format!("{space:x}"))).collect::<Vec<_>>(),
                self.epochs.geometry_epoch
            );
        }
        let document = &self.session.document;
        let arc = Arc::new(if let Some(sources) = self.hatch_pick_sources() {
            if sources.is_empty() {
                HashMap::default()
            } else {
                self.collect_insert_hatches(
                    interaction_block,
                    Some(&sources),
                    sources.hosts(document, interaction_block),
                )
            }
        } else {
            self.collect_insert_hatches(interaction_block, None, document.entities())
        });
        keep_by_space(
            &mut self.caches.insert_hatch_cache.borrow_mut(),
            (self.epochs.geometry_epoch, space_key, Arc::clone(&arc)),
        );
        arc
    }

    /// Hatches inside the block references among `entities`, placed in
    /// world space, keyed by the reference that draws them.
    pub(super) fn collect_insert_hatches<'a>(
        &'a self,
        interaction_block: Handle,
        sources: Option<&render_graph::HatchSources>,
        entities: impl Iterator<Item = &'a EntityType>,
    ) -> HashMap<Handle, Vec<HatchModel>> {
        // No block definition holds a hatch, so no reference places one.
        if sources.is_none()
            && !render_graph::any_block_definition_holds(&self.session.document, |entity| {
                matches!(entity, EntityType::Hatch(_))
            })
        {
            return HashMap::default();
        }
        // Skip block subtrees that contain no hatch at all. The presence test
        // is memoised across instances.
        let mut hatch_memo: std::collections::HashMap<String, bool> =
            std::collections::HashMap::new();
        // Fills placed as the space worked in draws them: the sheet at the
        // scale it stores, whatever viewport is picked.
        let annotation_scale_handle = self.interaction_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let depth_map = self.draw_depth_map();
        let frozen: HashSet<Handle> = self
            .interaction_viewport_frozen_layers()
            .into_iter()
            .flatten()
            .copied()
            .collect();
        let visibility_reveal = self.visibility_reveal_handles();
        let graph = render_graph::RenderSceneGraph::new(
            &self.session.document,
            (!frozen.is_empty()).then_some(&frozen),
            annotation_scale_handle,
            all_visible,
            depth_map.as_ref(),
        )
        .with_refedit_placements(&self.caches.refedit_placements)
        .with_visibility_reveal(&visibility_reveal)
        .with_revealed(Some(&self.session.visibility.revealed))
        .for_hatch_picking(sources)
        // The cache is keyed on `interaction_space_key`, already walk-folded,
        // so this build always serves the walked interaction space.
        .with_layer_walk(self.interaction_layer_walk())
        .with_annotation_scale(self.display_settings.annotation_scale);
        let hosts = self.insert_hatch_hosts(interaction_block, entities, &mut hatch_memo);
        let document = &self.session.document;
        let layer_walk = self.interaction_layer_walk();
        let bg = self.current_bg();
        // Only members that place a block ask for the lock.
        let hatch_memo = std::sync::Mutex::new(hatch_memo);
        let holds_hatch = |member: &EntityType| {
            render_graph::entity_render_block_uses(document, member, 1.0).iter().any(|block_use| {
                block_use.active
                    && hatch_memo.lock().is_ok_and(|mut memo| {
                        render_graph::block_contains_hatch(document, &block_use.insert.block_name, &mut memo)
                    })
            })
        };
        // One reference can place a whole site plan, and the first hover in
        // a viewport waits for all of them (#5862).
        use crate::par::prelude::*;
        let placed: Vec<(Handle, Vec<HatchModel>)> = hosts
            .par_iter()
            .map(|(handle, revealed, block_uses)| {
                let mut fills = Vec::new();
                for block_use in block_uses {
                    graph.walk_block_use(
                        block_use,
                        *handle,
                        |entity, _| {
                            matches!(entity, EntityType::Hatch(_)) || holds_hatch(entity)
                        },
                        |entity, context| {
                            let EntityType::Hatch(source) = entity else {
                                return;
                            };
                            let layer = context.effective_layer(&source.common.layer);
                            if !revealed && layer_hidden_in(document, layer_walk, &layer) {
                                return;
                            }
                            let mut hatch = source.clone();
                            crate::entities::hatch::place_hatch(&mut hatch, &context.transform);
                            let color = crate::scene::view::render::adapt_to_bg(
                                context.style_for(document, entity).0,
                                bg,
                            );
                            let Some(mut model) = Self::hatch_model_from_dxf(&hatch, color) else {
                                return;
                            };
                            model.effective_layer = Some(Arc::from(layer));
                            let (clips, turned) = (&context.clips, &context.turned_clips);
                            if pick::xclip::clip_hatch(&mut model, clips, turned) {
                                fills.push(model);
                            }
                        },
                    );
                }
                (*handle, fills)
            })
            .collect();
        placed.into_iter().filter(|(_, fills)| !fills.is_empty()).collect()
    }

    /// The shown objects of a block that place blocks holding a hatch, each
    /// with whether it is revealed and with those blocks.
    fn insert_hatch_hosts<'a>(
        &self,
        interaction_block: Handle,
        entities: impl Iterator<Item = &'a EntityType>,
        hatch_memo: &mut std::collections::HashMap<String, bool>,
    ) -> Vec<(Handle, bool, Vec<render_graph::BlockUse>)> {
        let annotation_scale_handle = self.interaction_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        // As in the drawing: a layer that is off leaves the members of a
        // reference that show on other layers.
        let layer_hides_reference = |host: &EntityType| {
            let common = host.common();
            let record = self.session.document.layers.get(&common.layer);
            !self.session.is_revealed(common.handle)
                && (self.layer_walk_hidden(record)
                    || record.is_some_and(|layer| {
                        render_graph::layer_hides_entity(&self.session.document, host, layer)
                    }))
        };
        let mut hosts = Vec::new();
        for entity in entities {
            // Most objects of a drawing with references sit in their blocks.
            let owner = entity.common().owner_handle;
            if !owner.is_null() && !interaction_block.is_null() && owner != interaction_block {
                continue;
            }
            let contextual = crate::scene::annotative::entity_for_annotation_context(
                &self.session.document,
                entity,
                annotation_scale_handle,
            );
            let host = contextual.as_ref();
            let common = host.common();
            // Cheap, memoised filter first: most entities use no block that
            // holds a hatch, and the visibility tests below are far costlier
            // per entity than this lookup.
            let block_uses: Vec<_> =
                render_graph::entity_render_block_uses(&self.session.document, host, self.display_settings.annotation_scale)
                    .into_iter()
                    .filter(|block_use| {
                        block_use.active
                            && render_graph::block_contains_hatch(
                                &self.session.document,
                                &block_use.insert.block_name,
                                hatch_memo,
                            )
                    })
                    .collect();
            if block_uses.is_empty() {
                continue;
            }
            if self.display_entity_invisible(common)
                || self.entity_temporarily_hidden(common.handle)
                || layer_hides_reference(host)
                || self.entity_interaction_layer_frozen(common.handle, &common.layer)
                || crate::scene::annotative::annotative_offscale_for(
                    &self.session.document,
                    common,
                    annotation_scale_handle,
                    all_visible,
                )
            {
                continue;
            }
            if !self.belongs_to_visible_block(common.handle, common.owner_handle, interaction_block)
            {
                continue;
            }
            let revealed = self.session.is_revealed(common.handle);
            hosts.push((common.handle, revealed, block_uses));
        }
        hosts
    }
}
