//! The phases of one block's wire build: which of its entities are shown,
//! their wires, from the memo where it holds them, and the draw order.

use super::*;

/// What a wire build reports on its PERF line.
#[derive(Default)]
pub(super) struct WiresReport {
    pub(super) sort_cache_ms: f64,
    pub(super) visible_ms: f64,
    pub(super) blk_ms: f64,
    pub(super) colors_ms: f64,
    pub(super) build_ms: f64,
    pub(super) sort_ms: f64,
    pub(super) sorted: bool,
    pub(super) visible_count: usize,
    pub(super) wires: usize,
    pub(super) memo_active: bool,
    pub(super) avp: Option<Handle>,
    pub(super) anno: f32,
    pub(super) annotation_scale_handle: Option<Handle>,
    pub(super) all_visible: bool,
    /// Which path the selection took, and how many candidates it looked at.
    pub(super) visible_path: &'static str,
    pub(super) visible_candidates: usize,
    /// Breakdown for index maintenance and handle resolution.
    pub(super) visible_index_ms: f64,
    pub(super) visible_probe_ms: f64,
    /// Ablation of the visibility predicate (see
    /// [`BlockFilter::time_block_entities`], which fills them). Each is a full
    /// pass, so their sum is also how much the diagnostic itself adds to
    /// `visible` on a PERF run.
    pub(super) vis_a_layer_ms: f64,
    pub(super) vis_a_hidden_ms: f64,
    pub(super) vis_a_invis_ms: f64,
    pub(super) vis_a_walk_ms: f64,
    pub(super) vis_a_block_ms: f64,
    pub(super) vis_a_full_ms: f64,
    /// Every build sets `tess_ms` and `memo_misses`; the other figures of the
    /// memo exist only on the memo path and stay zero without it.
    pub(super) tess_ms: f64,
    pub(super) memo_misses: usize,
    pub(super) classify_ms: f64,
    pub(super) hits_ms: f64,
    pub(super) materialize_ms: f64,
    pub(super) memo_hits: usize,
    /// Two consecutive identical resident builds both missed every entry,
    /// which a stable guard cannot explain — the memo is being cleared
    /// between them. Report the guard and the inputs that can move it.
    pub(super) guard: u64,
    pub(super) guard_was_stale: bool,
}

impl WiresReport {
    pub(super) fn record(&self, total_ms: f64) {
        crate::perf_record!(
            "[perf] wires-build total={:.1}ms sort_cache={:.1} visible={:.1} blk_cache={:.1} colors={:.1} \
build={:.1} [classify={:.1} hits={:.1} tess={:.1} materialize={:.1}] sort={:.1}({}) \
entities={} memo_hit={} memo_miss={} wires={} memo={} visible_path={} candidates={} \
guard={:016x} guard_stale={} avp={} anno={:.4} anno_h={} all_vis={} sdf_gen={} \
vis_index={:.1} visible_probe={:.1} \
vis_a[layer={:.1} hidden={:.1} invis={:.1} walk={:.1} block={:.1} full={:.1}]",
            total_ms,
            self.sort_cache_ms,
            self.visible_ms,
            self.blk_ms,
            self.colors_ms,
            self.build_ms,
            self.classify_ms,
            self.hits_ms,
            self.tess_ms,
            self.materialize_ms,
            self.sort_ms,
            if self.sorted { "applied" } else { "skipped" },
            self.visible_count,
            self.memo_hits,
            self.memo_misses,
            self.wires,
            if self.memo_active { "on" } else { "off" },
            self.visible_path,
            self.visible_candidates,
            self.guard,
            self.guard_was_stale,
            self.avp.map(|h| h.value()).unwrap_or(0),
            self.anno,
            self.annotation_scale_handle.map(|h| h.value()).unwrap_or(0),
            self.all_visible,
            crate::scene::text::sdf_atlas::generation(),
            self.visible_index_ms,
            self.visible_probe_ms,
            self.vis_a_layer_ms,
            self.vis_a_hidden_ms,
            self.vis_a_invis_ms,
            self.vis_a_walk_ms,
            self.vis_a_block_ms,
            self.vis_a_full_ms,
        );
    }
}

/// What every entity of one build is tessellated with.
#[derive(Clone, Copy)]
pub(super) struct WireBuild<'a> {
    pub(super) doc: &'a Document,
    pub(super) sel: &'a HashSet<Handle>,
    pub(super) avp: Option<Handle>,
    pub(super) bg: [f32; 4],
    pub(super) anno: f32,
    pub(super) annotation_scale_handle: Option<Handle>,
    pub(super) blk_ref: Option<&'a cache::block_cache::BlockCache>,
    pub(super) view_aabb: Option<[f32; 4]>,
    pub(super) wpp: Option<f32>,
    pub(super) paper: Option<&'a viewport_walk::ViewportLt>,
    pub(super) marks: ocs_session::EntityMarks<'a>,
    pub(super) fades: cache::block_cache::DisplayOptions,
}

impl WireBuild<'_> {
    pub(super) fn wires_of(&self, e: &EntityType) -> Vec<WireModel> {
        tessellate_entity_in(
            self.doc,
            self.sel,
            self.avp,
            self.bg,
            self.anno,
            self.annotation_scale_handle,
            e,
            self.blk_ref,
            self.view_aabb,
            self.wpp,
            self.paper,
            self.marks,
            self.fades,
        )
    }

    /// The wires of all `visible` entities, past any memo.
    pub(super) fn wires_of_all(
        &self,
        visible: &[&EntityType],
        report: &mut WiresReport,
    ) -> Vec<WireModel> {
        use crate::par::prelude::*;
        let t_tess_all = crate::perf::enabled().then(iced::time::Instant::now);
        let out = visible.par_iter().flat_map(|e| self.wires_of(e)).collect();
        report.tess_ms = crate::perf::elapsed_ms(t_tess_all);
        report.memo_misses = report.visible_count;
        out
    }
}

type LayerRef<'a> = Option<&'a document::tables::layer::Layer>;

/// Which entities a block shows in one build. The resident incremental patch
/// asks [`Scene::resident_entity_visible_for_walk`], which must include or
/// exclude a changed entity exactly as this does (no divergence).
pub(super) struct BlockFilter<'doc, 'a> {
    scene: &'doc Scene,
    block_handle: Handle,
    frozen_layers: Option<&'a HashSet<Handle>>,
    annotation_scale_handle: Option<Handle>,
    all_visible: bool,
    pub(super) layer_walk: Option<&'doc HashSet<Handle>>,
    base_exclude: Option<Arc<HashSet<Handle>>>,
    has_temporary_hidden: bool,
    /// Each distinct layer name, resolved once for this candidate pass.
    layer_of: RefCell<rustc_hash::FxHashMap<&'doc str, LayerRef<'doc>>>,
}

impl<'doc, 'a> BlockFilter<'doc, 'a> {
    pub(super) fn new(
        scene: &'doc Scene,
        block_handle: Handle,
        frozen_layers: Option<&'a HashSet<Handle>>,
        annotation_scale_handle: Option<Handle>,
        all_visible: bool,
        style_viewport: Option<Handle>,
    ) -> Self {
        let has_temporary_hidden = scene.session.visibility.object_isolation.is_active()
            || !scene.previews.preview_hidden.is_empty()
            || !scene.previews.command_preview_hidden.is_empty()
            || !scene.parametrics.hidden_dynamic_dimensions.is_empty()
            || scene.session.visibility.mtext_editor_hidden.is_some()
            || scene.session.visibility.refedit_hidden.is_some()
            || (scene.session.visibility.hide_resolved_notes
                && !scene.session.visibility.resolved_notes.is_empty());
        Self {
            scene,
            block_handle,
            frozen_layers,
            annotation_scale_handle,
            all_visible,
            layer_walk: scene.render_space_layer_walk(block_handle, style_viewport),
            base_exclude: scene.tessellation.base_exclude.borrow().clone(),
            has_temporary_hidden,
            layer_of: RefCell::new(rustc_hash::FxHashMap::default()),
        }
    }

    fn layer_for(&self, e: &'doc EntityType) -> LayerRef<'doc> {
        match self.layer_of.borrow_mut().entry(e.common().layer.as_str()) {
            std::collections::hash_map::Entry::Occupied(hit) => *hit.get(),
            std::collections::hash_map::Entry::Vacant(slot) => {
                *slot.insert(self.scene.session.document.layers.get(e.common().layer.as_str()))
            }
        }
    }

    fn walk_hides(&self, layer: LayerRef<'doc>) -> bool {
        self.layer_walk
            .is_some_and(|walk| layer.is_some_and(|layer| !walk.contains(&layer.handle)))
    }

    /// Whether the build shows `e`.
    pub(super) fn shows(&self, e: &'doc EntityType) -> bool {
        let c = e.common();
        if self.base_exclude.as_ref().is_some_and(|excluded| excluded.contains(&c.handle)) {
            return false;
        }
        if c.invisible && self.scene.display_entity_invisible(c) {
            return false;
        }
        if self.has_temporary_hidden && self.scene.entity_temporarily_hidden(c.handle) {
            return false;
        }
        if matches!(e, EntityType::Block(_) | EntityType::BlockEnd(_)) {
            return false;
        }
        let layer = self.layer_for(e);
        if (layer
            .map(|l| {
                crate::scene::render_graph::layer_hides_entity(&self.scene.session.document, e, l)
            })
            .unwrap_or(false)
            || self.walk_hides(layer))
            && !self.scene.session.is_revealed(c.handle)
        {
            return false;
        }
        if let Some(frozen) = self.frozen_layers {
            if !frozen.is_empty() {
                if frozen.contains(&c.handle) {
                    return false;
                }
                if let Some(lh) = layer.map(|l| l.handle) {
                    if frozen.contains(&lh) {
                        return false;
                    }
                }
            }
        }
        if !self.all_visible
            && crate::scene::annotative::annotative_offscale_for(
                &self.scene.session.document,
                c,
                self.annotation_scale_handle,
                self.all_visible,
            )
        {
            return false;
        }
        self.scene
            .belongs_to_visible_block(c.handle, c.owner_handle, self.block_handle)
    }

    /// The entities the build shows, in the order they are drawn, with the
    /// path the selection took and how many candidates it looked at.
    ///
    /// Phase 2.1 — quadtree-driven candidate selection. When a view
    /// AABB exists (Model layout with a settled camera), only iterate
    /// entities whose stored WCS bbox intersects the view; unindexable
    /// entities (Insert/Viewport) are appended via a small linear scan.
    /// Paper space and the first-frame "settle" path fall back to the
    /// full doc scan — preserving prior behaviour.
    pub(super) fn visible(
        &self,
        view_aabb: Option<[f32; 4]>,
        only: Option<&HashSet<Handle>>,
        report: &mut WiresReport,
    ) -> (Vec<&'doc EntityType>, &'static str, usize) {
        let scene = self.scene;
        if let Some(only) = only {
            debug_assert!(view_aabb.is_none(), "a restricted build is never culled");
            (self.visible_among(only), "only", only.len())
        } else if let Some(local_view) = view_aabb {
            let (out, candidates) = self.visible_in_view(local_view);
            (out, "quadtree", candidates)
        } else if self.block_handle.is_null() || scene.entity_block_map().is_empty() {
            // Either every entity qualifies, or the drawing declares no block
            // contents anywhere and `belongs_to_visible_block` turns permissive
            // — the legacy-DXF case. Both need the full walk, and both must
            // keep document order, which is draw order for the wire pass.
            let out = scene
                .session
                .document
                .entities()
                .filter(|e| self.shows(e))
                .collect();
            (out, "full-scan", scene.session.document.entity_count())
        } else {
            let (out, candidates) = self.visible_in_block(report);
            (out, "block-index", candidates)
        }
    }

    /// The shown ones of the handles `only`.
    fn visible_among(&self, only: &HashSet<Handle>) -> Vec<&'doc EntityType> {
        let scene = self.scene;
        // Same membership as the full-scan / block-index paths below: any
        // entity when no block ownership is known, else direct content of
        // this block by owner handle or, without one, by the block map.
        let members: Vec<&EntityType> = {
            let block_map = scene.entity_block_map();
            let any_block = self.block_handle.is_null() || block_map.is_empty();
            only.iter()
                .filter_map(|&handle| scene.session.document.get_entity(handle))
                .filter(|entity| {
                    let common = entity.common();
                    any_block
                        || if common.owner_handle.is_null() {
                            block_map.get(&common.handle) == Some(&self.block_handle)
                        } else {
                            common.owner_handle == self.block_handle
                        }
                })
                .collect()
        };
        members
            .into_iter()
            .filter(|entity| self.shows(entity))
            .collect()
    }

    /// The shown entities whose box meets `local_view`, or that have none.
    /// Returns how many candidates it looked at, too.
    fn visible_in_view(&self, local_view: [f32; 4]) -> (Vec<&'doc EntityType>, usize) {
        let scene = self.scene;
        let view_wcs: [f64; 4] = [
            local_view[0] as f64,
            local_view[1] as f64,
            local_view[2] as f64,
            local_view[3] as f64,
        ];
        let (candidates, unbounded): (Vec<Handle>, Vec<Handle>) = {
            let idx = scene.entity_index();
            (idx.tree.query_rect(view_wcs), idx.unbounded_handles.clone())
        };
        let mut out: Vec<&EntityType> =
            Vec::with_capacity(candidates.len() + unbounded.len() + 16);
        let mut visible_candidates = candidates.len() + unbounded.len();
        for h in candidates {
            if let Some(e) = scene.session.document.get_entity(h) {
                if self.shows(e) {
                    out.push(e);
                }
            }
        }
        // Unbounded entities — always emit regardless of view, mirroring
        // legacy `entity_aabb`'s UNBOUNDED_AABB sentinel.
        for h in unbounded {
            if let Some(e) = scene.session.document.get_entity(h) {
                if self.shows(e) {
                    out.push(e);
                }
            }
        }
        // Inserts/Viewports/Block/BlockEnd — handled by their own paths
        // (block expansion, viewport rendering); always candidates. Taken
        // from the per-epoch list rather than by walking the document,
        // which preserves document order because the list is built that
        // way.
        {
            let unindexable = scene.unindexable_handles();
            visible_candidates += unindexable.1.len();
            for &h in &unindexable.1 {
                if let Some(e) = scene.session.document.get_entity(h) {
                    if self.shows(e) {
                        out.push(e);
                    }
                }
            }
        }
        (out, visible_candidates)
    }

    /// The shown direct contents of the block. Returns how many candidates it
    /// looked at, too.
    fn visible_in_block(&self, report: &mut WiresReport) -> (Vec<&'doc EntityType>, usize) {
        let scene = self.scene;
        let perf = crate::perf::enabled();
        // The per-epoch index preserves document order for each block.
        // Time index maintenance separately from the candidate loop.
        let t_members = perf.then(iced::time::Instant::now);
        let members = scene.block_members();
        report.visible_index_ms = crate::perf::elapsed_ms(t_members);
        let (_, by_block) = &*members;
        let claimed = by_block
            .get(&self.block_handle)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let mut out: Vec<&EntityType> = Vec::with_capacity(claimed.len());
        for &handle in claimed {
            if let Some(entity) = scene.session.document.get_entity(handle) {
                if self.shows(entity) {
                    out.push(entity);
                }
            }
        }
        if perf {
            self.time_block_entities(claimed, report);
        }
        (out, claimed.len())
    }

    /// Time the parts of the visibility test over the block's contents.
    fn time_block_entities(&self, claimed: &[Handle], report: &mut WiresReport) {
        let scene = self.scene;
        // PERF-only lower bound for warm handle resolution.
        let t_probe = iced::time::Instant::now();
        let mut resolved = 0usize;
        for &handle in claimed {
            if scene.session.document.get_entity(handle).is_some() {
                resolved += 1;
            }
        }
        std::hint::black_box(resolved);
        report.visible_probe_ms = t_probe.elapsed().as_secs_f64() * 1000.0;

        // Which part of the predicate owns the rest of `visible`.
        //
        // Behind its own variable, not plain `PERF=1`: these are six
        // extra passes over every candidate, and they run INSIDE the
        // `visible` region, so leaving them on inflates `visible` and
        // `wires-build` (measured: 2406 ms → 4389 ms) and makes a
        // PERF run incomparable with any other.
        //
        // Timing each call individually cannot answer this either: at
        // ~1.3 µs per entity the two `Instant::now()` reads cost more
        // than the work and report themselves (tried; the two halves
        // came back equal to 3 digits and `visible` went 350 ms →
        // 4650 ms). So each component gets ONE timer over the whole
        // list, and its cost is that run minus `visible_probe`.
        //
        // Read them as WARM figures. They run after the main loop has
        // already touched every entity, so they exclude the cold-miss
        // cost that dominates the real pass: `full` here is ~149 ms
        // against ~650 ms for the same work done first. Do not
        // conclude from a small `full` that the predicate is cheap.
        let ablate = |f: &dyn Fn(&'doc EntityType) -> bool| {
            let t = iced::time::Instant::now();
            let mut n = 0usize;
            for &handle in claimed {
                if let Some(e) = scene.session.document.get_entity(handle) {
                    n += f(e) as usize;
                }
            }
            std::hint::black_box(n);
            t.elapsed().as_secs_f64() * 1000.0
        };
        if std::env::var_os("OCS_PERF_ABLATE").is_some() {
            report.vis_a_layer_ms = ablate(&|e| self.layer_for(e).is_some());
            report.vis_a_hidden_ms =
                ablate(&|e| scene.entity_temporarily_hidden(e.common().handle));
            report.vis_a_invis_ms = ablate(&|e| scene.display_entity_invisible(e.common()));
            // Note this resolves the layer itself, so its figure
            // includes `layer`; subtract to get the walk test alone.
            report.vis_a_walk_ms = ablate(&|e| self.walk_hides(self.layer_for(e)));
            report.vis_a_block_ms = ablate(&|e| {
                let c = e.common();
                scene.belongs_to_visible_block(c.handle, c.owner_handle, self.block_handle)
            });
            report.vis_a_full_ms = ablate(&|e| self.shows(e));
        }
    }
}

/// One of the two per-entity tessellation memos, with what it was filled under.
struct MemoCells<'a> {
    /// The camera-independent memo of the resident set, not the culled one.
    resident: bool,
    memo: &'a RefCell<slot_table::MemoRuns>,
    guard: &'a std::cell::Cell<u64>,
    atlas: &'a std::cell::Cell<u64>,
    complex_lt: &'a std::cell::Cell<u64>,
}

impl Scene {
    /// Ensure the sort-order index is current.
    /// Replaces the old O(objects) find_map with one rebuild per epoch,
    /// after which every wires_for_block call is an O(1) HashMap lookup.
    pub(super) fn ensure_sort_cache(&self) {
        use document::objects::ObjectType;
        let needs_rebuild = self
            .caches.sort_cache
            .borrow()
            .as_ref()
            .map(|(e, _)| *e != self.epochs.geometry_epoch)
            .unwrap_or(true);

        if needs_rebuild {
            let mut idx: HashMap<Handle, HashMap<u64, u64>> = HashMap::default();
            for obj in self.session.document.objects.values() {
                if let ObjectType::SortEntitiesTable(t) = obj {
                    if !t.is_empty() {
                        let map = t
                            .entries()
                            .map(|e| (e.entity_handle.value(), e.sort_handle.value()))
                            .collect();
                        idx.insert(t.block_owner_handle, map);
                    }
                }
            }
            *self.caches.sort_cache.borrow_mut() = Some((self.epochs.geometry_epoch, idx));
        }
    }

    /// Move the plain points of `visible` into the table `points`; the wires
    /// then leave them out.
    pub(super) fn take_points(
        &self,
        build: &WireBuild<'_>,
        visible: &mut Vec<&EntityType>,
        points: &mut point_table::PointTable,
    ) {
        let uncull = WireBuild { view_aabb: None, wpp: None, ..*build };
        let tessellate = |e: &EntityType| uncull.wires_of(e);
        *points =
            point_table::PointPacker::new(self, &tessellate, build.bg, build.avp).build(visible);
        if !points.is_empty() {
            visible.retain(|e| {
                !matches!(e, EntityType::Point(_)) || !points.contains(&e.common().handle)
            });
        }
    }

    /// Per-entity tessellation memo. Same classify/tessellate logic, two
    /// SEPARATE stores so they can't thrash each other:
    ///
    ///   * culled path (`view_aabb == Some`) → `tess_memo`, guard keyed on the
    ///     per-view cull params (zoom/tol, frustum, entered viewport);
    ///   * resident path (`view_aabb == None`, no per-view cull, Model block) →
    ///     the camera-INDEPENDENT `resident_tess_memo`, guard keyed only on
    ///     anno / bg. This is the set the main GPU render holds
    ///     (`model_tile_wires_arc`), so memoizing it makes a single-entity edit
    ///     re-tessellate just the changed entity instead of the whole model.
    ///
    /// Frozen-layer / anno-override viewport paths bypass (their params would
    /// thrash a shared memo). Hit-test also passes `view_aabb == None` but is
    /// not the Model block, so it never lands on the resident branch.
    /// An empty vp-frozen set and an anno override are memo-compatible: the
    /// guard hash mixes anno/bg, so a param change invalidates rather
    /// than corrupts. Only a NON-empty frozen set (entity subset changes)
    /// bypasses the memo.
    ///
    /// Returns the memo of this build: `Some(true)` for the resident one,
    /// `Some(false)` for the culled one, `None` to bypass both.
    pub(super) fn memo_for_build(
        &self,
        is_model_block: bool,
        frozen_layers: Option<&HashSet<Handle>>,
        view_aabb: Option<[f32; 4]>,
    ) -> Option<bool> {
        let frozen_empty = frozen_layers.map(|f| f.is_empty()).unwrap_or(true);
        let base_ok = is_model_block && frozen_empty && !self.tessellation.off_plan.get();
        let resident = base_ok && view_aabb.is_none() && resident_memo_enabled();
        let memo_active = base_ok && (view_aabb.is_some() || resident);
        memo_active.then_some(resident)
    }

    /// The wires of the `visible` entities of a block whose runs a memo keeps:
    /// the resident one when `resident`, else the culled one. `walked` tells
    /// that LAYWALK leaves entities out of the build.
    pub(super) fn memoized_wires(
        &self,
        build: &WireBuild<'_>,
        visible: &[&EntityType],
        (resident, walked): (bool, bool),
        all_visible: bool,
        report: &mut WiresReport,
    ) -> Vec<WireModel> {
        use crate::par::prelude::*;
        let perf = crate::perf::enabled();
        self.drop_memos_for_moved_depths();
        let cells = if resident {
            MemoCells {
                resident,
                memo: &self.tessellation.resident_tess_memo,
                guard: &self.tessellation.resident_tess_guard,
                atlas: &self.tessellation.resident_tess_atlas,
                complex_lt: &self.tessellation.resident_tess_complex_lt,
            }
        } else {
            MemoCells {
                resident,
                memo: &self.tessellation.tess_memo,
                guard: &self.tessellation.tess_memo_guard,
                atlas: &self.tessellation.tess_memo_atlas,
                complex_lt: &self.tessellation.tess_memo_complex_lt,
            }
        };
        self.drop_stale_memo_runs(build, &cells, all_visible, report);
        // Classify (serial, cheap): reuse memoized Arcs, collect misses.
        let t_classify = perf.then(iced::time::Instant::now);
        let mut hit_arcs: Vec<MemoHit> = Vec::new();
        let mut misses: Vec<&EntityType> = Vec::new();
        {
            let memo = cells.memo.borrow();
            let mut unresolved = 0usize;
            for e in visible {
                let h = e.common().handle;
                let run = memo.get(&h);
                match run.and_then(|run| self.resolve_memo_run(run)) {
                    Some(hit) => hit_arcs.push(hit),
                    None => {
                        unresolved += run.is_some() as usize;
                        misses.push(*e)
                    }
                }
            }
            if perf && unresolved > 0 {
                crate::perf_record!("[perf] memo-unresolved {unresolved} of {}", memo.len());
            }
        }
        report.classify_ms = crate::perf::elapsed_ms(t_classify);
        report.memo_hits = hit_arcs.len();
        report.memo_misses = misses.len();
        // Materialize hits + tessellate misses, both in parallel.
        let t_hits = perf.then(iced::time::Instant::now);
        let hit_wires: Vec<WireModel> = hit_arcs
            .par_iter()
            .flat_map_iter(|hit| hit.wires().iter().cloned())
            .collect();
        report.hits_ms = crate::perf::elapsed_ms(t_hits);
        // Walked builds may read the raw run memo, but may not back it
        // with their filtered assembly. Store any new runs as owned.
        let is_building_resident = resident
            && !walked
            && self.tessellation.building_resident_set.get();
        let mut out = hit_wires;
        if is_building_resident {
            self.tessellate_into_set(build, &misses, cells.memo, &mut out, report);
        } else {
            self.tessellate_into_memo(build, &misses, cells.memo, &mut out, report);
        }
        out
    }

    /// Drop the memo runs that the inputs of this build have outdated.
    fn drop_stale_memo_runs(
        &self,
        build: &WireBuild<'_>,
        cells: &MemoCells<'_>,
        all_visible: bool,
        report: &mut WiresReport,
    ) {
        let resident = cells.resident;
        let bg = self.key_bg(build.bg);
        // Invalidate when any baked display input changes.
        let guard = tess_memo_guard(
            build.view_aabb,
            build.anno,
            build.annotation_scale_handle,
            all_visible,
            bg,
            build.avp,
        ) ^ if self.constraint_shading_active() {
            0xC057_A705_0000_0001
        } else {
            0
        };
        report.guard = guard;
        report.guard_was_stale = cells.guard.get() != guard;
        if report.guard_was_stale {
            // The resident memo keeps what the change cannot reach: a
            // switch between Model and a layout moves the background and
            // the annotation scale, and dropping every run made each
            // first layout open re-tessellate the whole drawing.
            let parts = tess_memo_guard_parts(
                build.view_aabb,
                build.anno,
                build.annotation_scale_handle,
                all_visible,
                bg,
                build.avp,
                self.constraint_shading_active(),
            );
            let mut previous = if resident {
                self.tessellation.resident_tess_guard_parts.get()
            } else {
                None
            };
            if let Some(current) = previous.filter(|previous| resident && previous.2 != parts.2) {
                previous = Some(self.swap_resident_memo_for_bg(parts.2, current));
            } else if resident && previous.is_none() && cells.memo.borrow().is_empty() {
                // Nothing live: an open that drew the sheets on a worker
                // parked the memo of the model they show. Model's first
                // build starts from it instead of every entity.
                previous = self.adopt_parked_memo(parts.2);
            }
            match previous {
                Some(previous) if previous.0 == parts.0 => {
                    if previous.1 != parts.1 {
                        self.drop_memo_runs_of_annotation(&mut cells.memo.borrow_mut());
                    }
                    if previous.2 != parts.2 {
                        let document = &self.session.document;
                        let mut memo = cells.memo.borrow_mut();
                        memo.retain(|handle, run| {
                            document
                                .get_entity(*handle)
                                .is_some_and(|entity| !bakes_background(document, entity))
                                && self.resolve_memo_run(run).is_some_and(|hit| {
                                    hit.wires().iter().all(|wire| !wire_bakes_background(wire))
                                })
                        });
                    }
                }
                _ => cells.memo.borrow_mut().clear(),
            }
            if resident {
                self.tessellation.resident_tess_guard_parts.set(Some(parts));
            }
            cells.guard.set(guard);
        }
        drop_stale_text(self, &mut cells.memo.borrow_mut(), cells.atlas);
        drop_stale_complex_lt(self, &mut cells.memo.borrow_mut(), cells.complex_lt);
    }

    /// Tessellate what the memo misses into `out`, the resident set being
    /// built. The memo entries wait for that set, which becomes their backing.
    fn tessellate_into_set(
        &self,
        build: &WireBuild<'_>,
        misses: &[&EntityType],
        memo_cell: &RefCell<slot_table::MemoRuns>,
        out: &mut Vec<WireModel>,
        report: &mut WiresReport,
    ) {
        use crate::par::prelude::*;
        let perf = crate::perf::enabled();
        // A site plan can be a hundred references with a million
        // lines in them: they must not share one chunk, which one
        // core then works through alone (11 s, #5862).
        let miss_chunk = (misses.len() / 64).clamp(1, 256);
        struct MissChunk {
            wires: Vec<WireModel>,
            handles: Vec<Handle>,
            solid_ranges: Vec<(Handle, usize, usize)>,
        }
        let t_tess_miss = perf.then(iced::time::Instant::now);
        // While a drawing opens: the block definitions came before,
        // the packing follows.
        let progress = self.tessellation.open_progress.borrow().clone();
        let done = std::sync::atomic::AtomicUsize::new(0);
        let advance = |count: usize| {
            if let Some(progress) = &progress {
                let done = done.fetch_add(count, std::sync::atomic::Ordering::Relaxed) + count;
                progress((300 + done * 250 / misses.len()) as u16);
            }
        };
        let chunks: Vec<MissChunk> = misses
            .par_chunks(miss_chunk)
            .map(|chunk| {
                let mut wires = Vec::with_capacity(chunk.len());
                let mut handles = Vec::with_capacity(chunk.len());
                let mut solid_ranges = Vec::new();
                for &e in chunk {
                    let h = e.common().handle;
                    let w = build.wires_of(e);
                    if Self::is_solid_shell_entity(e) {
                        let start = wires.len();
                        wires.extend(w);
                        let end = wires.len();
                        solid_ranges.push((h, start, end));
                    } else {
                        wires.extend(w);
                    }
                    handles.push(h);
                }
                advance(chunk.len());
                MissChunk {
                    wires,
                    handles,
                    solid_ranges,
                }
            })
            .collect();
        report.tess_ms = crate::perf::elapsed_ms(t_tess_miss);
        let t_materialize = perf.then(iced::time::Instant::now);
        let total_new_wires: usize = chunks.iter().map(|c| c.wires.len()).sum();
        // The assembled set is retained and patched in place. Leave
        // room for small edits so the first append doesn't relocate
        // every resident wire on the UI thread.
        const RESIDENT_APPEND_ROOM: usize = 256;
        if !out.is_empty() || total_new_wires != 0 {
            out.reserve_exact(total_new_wires + RESIDENT_APPEND_ROOM);
        }
        {
            let mut memo = memo_cell.borrow_mut();
            memo.reserve(misses.len());
            for chunk in chunks {
                let base = out.len();
                out.extend(chunk.wires);
                for (h, start, end) in chunk.solid_ranges {
                    self.attach_solid_snaps(h, &mut out[base + start..base + end]);
                }
                for h in chunk.handles {
                    // The resident set built from `out` becomes the
                    // memo's backing: no second copy (#1542, #1698).
                    memo.insert(h, MemoRun::Pending);
                }
            }
        }
        report.materialize_ms = crate::perf::elapsed_ms(t_materialize);
    }

    /// Tessellate what the memo misses into `out`, and keep each entity's
    /// wires in the memo.
    fn tessellate_into_memo(
        &self,
        build: &WireBuild<'_>,
        misses: &[&EntityType],
        memo_cell: &RefCell<slot_table::MemoRuns>,
        out: &mut Vec<WireModel>,
        report: &mut WiresReport,
    ) {
        use crate::par::prelude::*;
        let perf = crate::perf::enabled();
        let t_tess_miss = perf.then(iced::time::Instant::now);
        let miss_pairs: Vec<(Handle, bool, Vec<WireModel>)> = misses
            .par_iter()
            .map(|&e| {
                let w = build.wires_of(e);
                (e.common().handle, Self::is_solid_shell_entity(e), w)
            })
            .collect();
        report.tess_ms = crate::perf::elapsed_ms(t_tess_miss);
        // Materialize new wires while the memo retains their shared source.
        let t_materialize = perf.then(iced::time::Instant::now);
        let total_new_wires: usize = miss_pairs.iter().map(|(_, _, w)| w.len()).sum();
        out.reserve(total_new_wires);
        {
            let mut memo = memo_cell.borrow_mut();
            memo.reserve(miss_pairs.len());
            for (h, is_solid, mut wires) in miss_pairs {
                // Enrich solid shells with B-rep vertex snaps before the memo/assembly split.
                if is_solid {
                    self.attach_solid_snaps(h, &mut wires);
                }
                let a = Arc::new(wires);
                out.extend(a.iter().cloned());
                memo.insert(h, MemoRun::Owned(a));
            }
        }
        report.materialize_ms = crate::perf::elapsed_ms(t_materialize);
    }

    /// Normal Wireframe renders the persisted entity wires, whereas shaded
    /// and 3D Wireframe modes render the temporary sectioned mesh. Replace
    /// only the displayed wire run with one tessellated from that same
    /// temporary body so every visual style shows the identical live cut.
    pub(super) fn section_displayed_wires<'doc>(
        &'doc self,
        filter: &BlockFilter<'doc, '_>,
        build: &WireBuild<'_>,
        only: Option<&HashSet<Handle>>,
        wires: &mut Vec<WireModel>,
    ) {
        let Some(section) = self.active_live_section(filter.block_handle) else {
            return;
        };
        let handles: Vec<Handle> = self.models.meshes.keys().copied().collect();
        let mut replaced_names: HashSet<String> = HashSet::default();
        let mut replacements: Vec<WireModel> = Vec::new();
        for handle in handles {
            if only.is_some_and(|only| !only.contains(&handle)) {
                continue;
            }
            let Some(source) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !filter.shows(source) {
                continue;
            }
            let replacement = match self.sectioned_wire_entity(handle, &section) {
                Ok(Some(entity)) => Some(build.wires_of(&entity)),
                Ok(None) => Some(Vec::new()),
                Err(()) => None,
            };
            let Some(replacement) = replacement else {
                continue;
            };
            replaced_names.insert(handle.value().to_string());
            replacements.extend(replacement);
        }
        if !replaced_names.is_empty() {
            wires.retain(|wire| !replaced_names.contains(wire.name.as_str()));
            wires.extend(replacements);
        }
    }

    /// Apply draw order via the cached index (O(1) block lookup). Returns
    /// whether the block has one.
    pub(super) fn sort_by_draw_order(&self, block_handle: Handle, wires: &mut [WireModel]) -> bool {
        let cache = self.caches.sort_cache.borrow();
        if let Some((_, ref idx)) = *cache {
            if let Some(sort_map) = idx.get(&block_handle) {
                // Parse each handle once while preserving stable draw order.
                wires.sort_by_cached_key(|w| {
                    let key = Self::handle_from_wire_name(&w.name)
                        .map(|h| h.value())
                        .unwrap_or(u64::MAX);
                    // Entities absent from the table sort by their own
                    // handle — the same key space the table's sort handles
                    // live in — so reordered and untouched entities interleave
                    // correctly instead of all collapsing to one constant.
                    sort_map.get(&key).copied().unwrap_or(key)
                });
                return true;
            }
        }
        false
    }
}
