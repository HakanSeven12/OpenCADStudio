//! The spatial index picking, snapping and hovering read, and the candidate
//! sets taken from it.

use super::*;
use crate::scene::pick::interaction_index::SnapCandidateParts;

/// Whether a wire's geometry meets a world-XY box `[min_x, min_y, max_x,
/// max_y]`. A wire with no finite stored box is measured from what it
/// carries (points, fills, snap features); one carrying nothing never meets.
fn wire_meets_xy_box(wire: &WireModel, query: [f64; 4]) -> bool {
    // The stored box is f32: allow its rounding at survey coordinates. Scaled
    // by the query, not the wire, so a construction line's huge far end does
    // not widen it.
    let pad = 1e-6 * query.iter().fold(1.0f64, |m, v| m.max(v.abs()));
    let meets = |[x0, y0, x1, y1]: [f64; 4]| {
        x1 + pad >= query[0] && x0 - pad <= query[2] && y1 + pad >= query[1] && y0 - pad <= query[3]
    };
    if wire.aabb.iter().all(|value| value.is_finite()) {
        return meets(wire.aabb.map(f64::from));
    }
    fn combine<'a>(
        high: &'a [[f32; 3]],
        low: model::point_residuals::ResidualView<'a>,
    ) -> impl Iterator<Item = [f64; 2]> + 'a {
        high.iter().enumerate().map(move |(index, point)| {
            let residual = low.get(index).unwrap_or([0.0; 3]);
            [
                point[0] as f64 + residual[0] as f64,
                point[1] as f64 + residual[1] as f64,
            ]
        })
    }
    let mut aabb = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for [x, y] in combine(&wire.points, wire.points_low.view())
        .chain(combine(
            &wire.fill_tris,
            model::point_residuals::ResidualView::Xyz(&wire.fill_tris_low),
        ))
        .chain(wire.key_vertices.iter().map(|point| [point[0], point[1]]))
        .chain(wire.iter_snap_points().map(|(point, _)| [point.x, point.y]))
    {
        if x.is_finite() && y.is_finite() {
            aabb = [
                aabb[0].min(x),
                aabb[1].min(y),
                aabb[2].max(x),
                aabb[3].max(y),
            ];
        }
    }
    aabb.iter().all(|value| value.is_finite()) && meets(aabb)
}

/// Coalesced geometry-journal replay for the overlay base, keyed by (base
/// epoch, geometry epoch, space key): the journal changes themselves.
pub(super) type OverlayChanges = (u64, u64, u64, Arc<Vec<(Handle, ChangeKind)>>);

/// What a query needs from the immutable overlay base: (base epoch, base
/// index, geometry-journal changes since it).
type OverlayBase = (
    u64,
    Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    Arc<Vec<(Handle, ChangeKind)>>,
);

/// Geometry and lookup tables for the live journal overlay. The ranges retain
/// each source entity's tessellation across subsequent geometry epochs.
pub(super) struct InteractionOverlayIndex {
    pub(super) epoch: u64,
    pub(super) base_epoch: u64,
    pub(super) space: u64,
    pub(super) wires: Arc<Vec<WireModel>>,
    pub(super) index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    pub(super) ranges: HashMap<Handle, std::ops::Range<usize>>,
    pub(super) slots: HashMap<(u64, u32), u32>,
}

/// A zero-copy overlay gather: shared wire runs plus the base and changed
/// slot maps remapping `(handle, ordinal)` keys onto run slots.
type OverlayGather = (
    Arc<crate::snap::wire_source::SharedWireRuns>,
    HashMap<(u64, u32), u32>,
    HashMap<(u64, u32), u32>,
);

/// One query of the interaction indexes with a rectangle on the screen: a snap
/// query of a category, or a pick query without one.
struct ScreenQuery {
    screen_rect: [f32; 4],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    bounds: iced::Rectangle,
    snap: Option<SnapQueryCategory>,
}

impl ScreenQuery {
    fn direct(&self, index: &InteractionIndex, wires: Arc<Vec<WireModel>>) -> InteractionCandidates {
        let (rect, view_rot, eye, bounds) = (self.screen_rect, self.view_rot, self.eye, self.bounds);
        match self.snap {
            Some(category) => index
                .query_snap_screen_with_category(wires, rect, view_rot, eye, bounds, category),
            None => index.query_pick_screen(wires, rect, view_rot, eye, bounds),
        }
    }

    /// What `index` finds for a snap query, `None` for a pick query.
    fn parts(&self, index: &InteractionIndex) -> Option<SnapCandidateParts> {
        self.snap.map(|category| {
            index.snap_candidate_parts_screen(
                self.screen_rect,
                self.view_rot,
                self.eye,
                self.bounds,
                category,
            )
        })
    }

    /// The wires the candidates of `index` lie on; `parts` are its
    /// [`Self::parts`].
    fn keys(&self, index: &InteractionIndex, parts: &Option<SnapCandidateParts>) -> Vec<(u64, u32)> {
        match parts {
            Some(parts) => index.snap_candidate_keys(parts),
            None => index.query_wire_keys_screen(
                self.screen_rect,
                self.view_rot,
                self.eye,
                self.bounds,
            ),
        }
    }

    /// The candidates of `index` in the gathered `wires`, whose places `slots`
    /// gives by wire key.
    fn remapped(
        &self,
        index: &InteractionIndex,
        wires: Arc<crate::snap::wire_source::SharedWireRuns>,
        slots: &HashMap<(u64, u32), u32>,
        parts: Option<SnapCandidateParts>,
    ) -> InteractionCandidates {
        let (rect, view_rot, eye, bounds) = (self.screen_rect, self.view_rot, self.eye, self.bounds);
        match (self.snap, parts) {
            (Some(category), Some(parts)) => index
                .query_remapped_snap_screen_from_parts_with_category(
                    wires,
                    slots,
                    parts,
                    rect,
                    crate::scene::pick::hit_test::PaneView { bounds, view_rot, eye },
                    category,
                ),
            _ => index.query_remapped_screen(wires, slots, rect, view_rot, eye, bounds),
        }
    }
}

/// The wires asked for around a cursor.
#[derive(Clone, Copy)]
struct NearQuery {
    cursor: glam::DVec3,
    view: PickView,
    radius_px: f32,
    /// Half the width of a wide wire adds to the reach.
    include_line_weight: bool,
    /// The answer may be empty while the index is still being built.
    allow_pending_empty: bool,
    snap: Option<SnapQueryCategory>,
}

impl Scene {
    /// Wires that should participate in hit-testing, snapping, and selection.
    ///
    /// - Model layout: the active model window when available, otherwise the
    ///   full model. World-coordinate queries request their own source.
    /// - PSPACE (paper layout, no active viewport): paper-space entities only —
    ///   viewport content is NOT interactive.
    /// - MSPACE (active viewport set): model-space content of the active viewport
    ///   only — paper-space entities are NOT interactive.
    pub fn hit_test_wires(&self) -> WireSet {
        if self.session.current_layout == "Model" {
            // Callers can hold the selection borrow (a click inside a
            // gesture); the whole model then answers the hit test.
            let size = Self::low_memory_viewing()
                .then(|| self.selection.try_borrow().ok().map(|s| s.view.vp_size))
                .flatten();
            if let Some((width, height)) = size {
                let camera = self.view_state.camera.borrow().clone();
                if let Some(wires) = self.bounded_model_wires(&camera, width / height) {
                    return wires.into();
                }
            }
        }
        self.whole_hit_test_wires()
    }

    pub fn whole_hit_test_wires(&self) -> WireSet {
        if self.session.current_layout == "Model" {
            return self.wires_seen_by(self.entity_wires_arc(), &self.navigation_camera(), None);
        }
        match self.session.active_viewport {
            None => self.paper_sheet_wires_arc(),
            // MSPACE editing already uses the viewport's model camera, so its
            // interaction source must stay in model coordinates too. The old
            // projected-Paper copy rebuilt a large Vec/Arc and interaction
            // index on entry even though the resident model set already exists.
            Some(vp_handle) => {
                let wires = self.model_wires_for_viewport_arc(vp_handle, 0.0);
                self.wires_seen_by(wires, &self.navigation_camera(), Some(vp_handle))
            }
        }
    }

    /// Wires of the space being edited that may cross a world-XY box: the
    /// indexed broad phase in model space, every wire elsewhere.
    pub fn interaction_candidates_xy(
        &self,
        aabb: [f64; 4],
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let WireSet { wires, points } = self.whole_hit_test_wires();
        let candidates = if self.session.current_layout != "Model"
            || !self.interaction_index_worthwhile(&wires)
        {
            self.materialize_stubs_cached(
                crate::scene::pick::interaction_index::InteractionCandidates::all(wires),
            )
        } else {
            self.indexed_interaction_candidates_xy(wires, aabb, false, false, false, None)
        };
        self.without_hidden_clouds(candidates)
            .with_points(points.wires_in(&aabb, points.stored_reach()))
    }

    /// Small simple sets are cheaper to scan. Either many wires or substantial
    /// sub-geometry (one giant polyline/text batch/mesh) enables the index.
    pub(super) const INTERACTION_INDEX_MIN_WIRES: usize = 4_000;
    const INTERACTION_INDEX_MIN_WORK: usize = 20_000;

    /// `InteractionCandidates::materialize_stubs`, but an unrestricted
    /// expansion of a wire set already expanded under this `geometry_epoch`
    /// is reused instead of recomputed. A restricted (XY- or index-limited)
    /// query depends on the query too, so it is passed straight through.
    pub(super) fn materialize_stubs_cached(
        &self,
        candidates: crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        if !candidates.expansion_is_unrestricted() {
            return candidates.materialize_stubs();
        }
        let Some(source) = candidates.snapshot_arc() else {
            return candidates.materialize_stubs();
        };
        if !candidates.has_stubs() {
            return candidates;
        }
        // Which guard rejected the entry, so the cost of a miss can be
        // attributed: `geometry` moves on any entity edit, `block` only when a
        // definition changes, and the expansion depends on the latter.
        let mut miss = "no-entry";
        if let Some((weak, epoch, block_epoch, wires)) = self.caches.stub_expansion_cache.borrow().as_ref()
        {
            let same_source = weak
                .upgrade()
                .is_some_and(|alive| Arc::ptr_eq(&alive, &source));
            let same_geometry = *epoch == self.epochs.geometry_epoch;
            let same_block = *block_epoch == self.epochs.block_epoch;
            if same_geometry && same_source {
                if crate::perf::enabled() {
                    crate::perf_record!(
                        "[perf] stub-cache hit wires={} source={}",
                        wires.len(),
                        source.len(),
                    );
                }
                return candidates.with_materialized(Arc::clone(wires));
            }
            miss = match (same_source, same_geometry, same_block) {
                (false, _, _) => "source",
                (true, false, true) => "geometry-only",
                (true, false, false) => "geometry-and-block",
                (true, true, _) => "unreachable",
            };
        }
        if crate::perf::enabled() {
            crate::perf_record!("[perf] stub-cache miss reason={}", miss);
        }
        let expanded = candidates.materialize_stubs();
        if let Some(wires) = expanded.snapshot_arc() {
            let budget = if Self::low_memory_viewing() { 16 } else { 64 } << 20;
            let mut cache = self.caches.stub_expansion_cache.borrow_mut();
            if wires.len() * std::mem::size_of::<WireModel>() > budget
                || Self::resident_wire_bytes(&wires) > budget
            {
                *cache = None;
                return expanded;
            }
            *cache = Some((
                Arc::downgrade(&source),
                self.epochs.geometry_epoch,
                self.epochs.block_epoch,
                wires,
            ));
        }
        expanded
    }

    fn interaction_index_worthwhile(&self, wires: &[WireModel]) -> bool {
        wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
            || crate::scene::pick::interaction_index::InteractionIndex::estimated_work(wires)
                >= Self::INTERACTION_INDEX_MIN_WORK
            // A slot can stand for a whole block. Keep aperture queries
            // indexed even when the number of resident slots is small.
            || wires.iter().any(|wire| wire.stub().is_some())
            || self.models.hatches.len() >= Self::INTERACTION_INDEX_MIN_WIRES
            || self.models.meshes.len().saturating_add(self.models.block_meshes.len())
                >= Self::INTERACTION_INDEX_MIN_WIRES
            || self
                .models.hatches
                .values()
                .any(|hatch| hatch.boundary.len() >= Self::INTERACTION_INDEX_MIN_WORK)
            || self
                .models.meshes
                .values()
                .chain(self.models.block_meshes.values())
                .any(|set| {
                    set.lods
                        .first()
                        .is_some_and(|mesh| mesh.verts.len() >= Self::INTERACTION_INDEX_MIN_WORK)
                })
    }

    pub fn view_needs_projected_interaction(&self) -> bool {
        let camera = self.navigation_camera();
        let (width, height) = self.selection.try_borrow().ok()
            .map(|selection| selection.view.vp_size)
            .unwrap_or((1.0, 1.0));
        let matrix = camera.view_proj_rte(iced::Rectangle {
            x: 0.0, y: 0.0, width: width.max(1.0), height: height.max(1.0),
        });
        camera.projection == view::camera::Projection::Perspective
            || (camera.rotation * glam::Vec3::Z).truncate().length_squared() > 1.0e-12
            || matrix.z_axis.x.abs() >= 1e-9
            || matrix.z_axis.y.abs() >= 1e-9
            || (matrix.w_axis.w - 1.0).abs() >= 1e-6
    }

    /// [`Self::view_needs_projected_interaction`], or a sheet holding a
    /// tilted or perspective viewport: picking through it, once entered, asks
    /// the same index in projection, so that part is built with the index
    /// instead of on the first hover there (~350 ms).
    pub fn interaction_may_need_projection(&self) -> bool {
        if self.view_needs_projected_interaction() {
            return true;
        }
        if self.session.current_layout == "Model" {
            return false;
        }
        let document = &self.session.document;
        self.layout_content_viewports().iter().any(|&handle| {
            matches!(
                document.get_entity(handle),
                Some(EntityType::Viewport(viewport))
                    if viewport.status.perspective
                        || viewport.view_direction.x.abs() > 1e-9
                        || viewport.view_direction.y.abs() > 1e-9
            )
        })
    }

    /// A projected pick of `wires` would build its index's broad phases on
    /// this thread first: start them on a worker instead and say so, so the
    /// caller picks once they are there. `false` on the web, which has no
    /// worker to build them on and builds them on the pick as before.
    pub fn projected_pick_pending(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if !self.view_needs_projected_interaction() {
                return false;
            }
            let index = self.full_space_interaction_overlay(wires)
                .map(|(_, base, _)| base)
                .or_else(|| self.cached_interaction_index(wires));
            match index {
                Some(index) if !index.screen_ready() => {
                    index.prepare_screen_in_background();
                    true
                }
                _ => false,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = wires;
            false
        }
    }

    /// Navigation can start building a projected index before the first pick.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_projected_interaction(&self) {
        if !self.view_needs_projected_interaction() {
            return;
        }
        let cache = self.caches.interaction_index_cache.borrow();
        if let Some((_, _, _, index)) = cache.iter().rev().find(|(epoch, _, source, _)| {
            *epoch == self.epochs.geometry_epoch && source.strong_count() > 0
        }) {
            index.prepare_screen_in_background();
        }
    }

    pub(super) fn cached_interaction_index(
        &self,
        wires: &Arc<Vec<WireModel>>,
    ) -> Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>> {
        let source = Arc::as_ptr(wires) as usize;
        let mut cache = self.caches.interaction_index_cache.borrow_mut();
        cache
            .retain(|(epoch, _, weak, _)| *epoch == self.epochs.geometry_epoch && weak.strong_count() > 0);
        if let Some(position) = cache.iter().position(|(_, ptr, weak, _)| {
            *ptr == source
                && weak
                    .upgrade()
                    .is_some_and(|cached| Arc::ptr_eq(&cached, wires))
        }) {
            let entry = cache.remove(position);
            let index = Arc::clone(&entry.3);
            cache.push(entry);
            if self.session.current_layout == "Model" && !self.is_bounded_model_source(wires) {
                *self.caches.interaction_base_index_cache.borrow_mut() = Some((
                    self.epochs.geometry_epoch,
                    self.interaction_space_key(),
                    Arc::clone(&index),
                ));
            }
            return Some(index);
        }
        None
    }

    pub(super) fn cache_interaction_index(
        &self,
        epoch: u64,
        wires: Arc<Vec<WireModel>>,
        index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    ) {
        const MAX_CACHED_SOURCES: usize = 4;
        #[cfg(not(target_arch = "wasm32"))]
        if self.interaction_may_need_projection() {
            index.prepare_screen_in_background();
        }
        let source = Arc::as_ptr(&wires) as usize;
        let mut cache = self.caches.interaction_index_cache.borrow_mut();
        cache.retain(|(cached_epoch, ptr, weak, _)| {
            *cached_epoch == self.epochs.geometry_epoch
                && weak.strong_count() > 0
                && !(*cached_epoch == epoch && *ptr == source)
        });
        cache.push((epoch, source, Arc::downgrade(&wires), Arc::clone(&index)));
        if cache.len() > 1 {
            let budget = self.optional_interaction_cache_budget();
            let mut bytes: usize = cache.iter().map(|(_, _, _, index)| index.estimated_bytes()).sum();
            while cache.len() > MAX_CACHED_SOURCES || (cache.len() > 1 && bytes > budget) {
                let (_, _, _, evicted) = cache.remove(0);
                bytes = bytes.saturating_sub(evicted.estimated_bytes());
            }
        }
        if epoch == self.epochs.geometry_epoch
            && self.session.current_layout == "Model"
            && !self.is_bounded_model_source(&wires)
        {
            *self.caches.interaction_base_index_cache.borrow_mut() =
                Some((epoch, self.interaction_space_key(), index));
            self.caches.interaction_overlay_index_cache.borrow_mut().take();
        }
    }

    /// Return a stable build key when this source needs its large
    /// interaction index. The app uses it to deduplicate background builds.
    pub fn interaction_index_build_key(
        &self,
        wires: &Arc<Vec<WireModel>>,
        screen_height_px: f32,
    ) -> Option<(u64, usize)> {
        let key = (self.epochs.geometry_epoch, Arc::as_ptr(wires) as usize);
        if !self.interaction_source_is_resident(wires, screen_height_px.max(1.0))
            || !self.interaction_index_worthwhile(wires)
            || (!self.is_bounded_model_source(wires)
                && self.interaction_overlay_base().is_some_and(|(base_epoch, _, changes)| {
                    changes.len() < Self::INTERACTION_OVERLAY_REFRESH_HANDLES
                        && self.tessellation.geometry_deltas.borrow().iter().rev()
                            .take_while(|delta| delta.epoch > base_epoch)
                            .take(Self::INTERACTION_OVERLAY_REFRESH_HANDLES).count()
                            < Self::INTERACTION_OVERLAY_REFRESH_HANDLES
                }))
        {
            return None;
        }
        if self.cached_interaction_index(wires).is_some() {
            if self.tessellation.interaction_index_pending_key.get() == Some(key) {
                self.tessellation.interaction_index_pending_key.set(None);
            }
            return None;
        }
        Some(key)
    }

    pub fn mark_interaction_index_pending(&self, epoch: u64, source: usize) {
        self.tessellation.interaction_index_pending_key
            .set(Some((epoch, source)));
    }

    pub fn interaction_base_space_for(&self, wires: &Arc<Vec<WireModel>>) -> Option<u64> {
        (self.session.current_layout == "Model" && self.is_resident_wire_set(wires))
            .then(|| self.interaction_space_key())
    }

    /// Install a fully prepared background index only if its geometry/source
    /// still belongs to this scene.
    pub fn install_prepared_interaction_index(
        &self,
        epoch: u64,
        source: usize,
        wires: std::sync::Weak<Vec<WireModel>>,
        index: Arc<crate::scene::pick::interaction_index::InteractionIndex>,
    ) -> bool {
        self.install_prepared_interaction_index_for_space(epoch, source, wires, index, None)
    }

    /// A background snapshot may still become the base for the same model
    /// space when every intervening edit can be replayed by the overlay.
    pub fn install_prepared_interaction_index_for_space(
        &self,
        epoch: u64,
        source: usize,
        wires: std::sync::Weak<Vec<WireModel>>,
        index: impl Into<Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>>>,
        model_space: Option<u64>,
    ) -> bool {
        if self.tessellation.interaction_index_pending_key.get() == Some((epoch, source)) {
            self.tessellation.interaction_index_pending_key.set(None);
        }
        let Some(index) = index.into() else {
            return false;
        };
        if epoch < self.epochs.geometry_epoch {
            // Interactive edits can continue while the index is built. The
            // journal tombstones and replaces any keys touched since this snapshot.
            if let Some(space) = model_space {
                let mut base = self.caches.interaction_base_index_cache.borrow_mut();
                if self.session.current_layout == "Model"
                    && space == self.interaction_space_key()
                    && base.as_ref().is_none_or(|(existing, _, _)| *existing < epoch)
                    && self.replay_interaction_changes_since(epoch)
                        .is_some_and(|changes| changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
                {
                    *base = Some((epoch, space, index));
                    self.caches.interaction_overlay_index_cache.borrow_mut().take();
                    return true;
                }
            }
            return false;
        }
        let Some(wires) = wires.upgrade() else {
            return false;
        };
        if epoch != self.epochs.geometry_epoch
            || Arc::as_ptr(&wires) as usize != source
            || (self.session.current_layout == "Model"
                && !self.is_bounded_model_source(&wires)
                && !self.is_resident_wire_set(&wires))
        {
            return false;
        }
        self.cache_interaction_index(epoch, wires, index);
        true
    }

    // Refresh in the background before a long edit session accumulates a large
    // delta or a long polyline command exhausts the geometry journal.
    const INTERACTION_OVERLAY_REFRESH_HANDLES: usize = 128;
    const INTERACTION_OVERLAY_MAX_HANDLES: usize = 2_048;

    fn full_space_interaction_overlay(&self, wires: &Arc<Vec<WireModel>>) -> Option<OverlayBase> {
        if self.is_bounded_model_source(wires) {
            return None;
        }
        self.interaction_overlay_base()
    }

    pub(super) fn interaction_overlay_base(&self) -> Option<OverlayBase> {
        let space_key = self.interaction_space_key();
        let (epoch, index) = {
            let cache = self.caches.interaction_base_index_cache.borrow();
            let (epoch, cached_space, index) = cache.as_ref()?;
            if *epoch == self.epochs.geometry_epoch || *cached_space != space_key {
                return None;
            }
            (*epoch, Arc::clone(index))
        };
        {
            let cached = self.tessellation.interaction_overlay_changes.borrow();
            if let Some((base_epoch, geometry_epoch, cached_space, changes)) = cached.as_ref() {
                if *base_epoch == epoch
                    && *geometry_epoch == self.epochs.geometry_epoch
                    && *cached_space == space_key
                {
                    return (changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
                        .then_some((epoch, index, Arc::clone(changes)));
                }
            }
        }
        let changes = Arc::new(self.replay_interaction_changes_since(epoch)?);
        *self.tessellation.interaction_overlay_changes.borrow_mut() =
            Some((epoch, self.epochs.geometry_epoch, space_key, Arc::clone(&changes)));
        (changes.len() <= Self::INTERACTION_OVERLAY_MAX_HANDLES)
            .then_some((epoch, index, changes))
    }

    pub(super) fn interaction_overlay_changed_index(
        &self,
        base_epoch: u64,
        changes: &[(Handle, ChangeKind)],
        resident: Option<&Arc<Vec<WireModel>>>,
    ) -> Arc<InteractionOverlayIndex> {
        let space = self.interaction_space_key();
        let epoch = self.epochs.geometry_epoch;
        let previous = self.caches.interaction_overlay_index_cache.borrow().clone();
        if let Some(cache) = &previous {
            if cache.epoch == epoch && cache.base_epoch == base_epoch && cache.space == space {
                return Arc::clone(cache);
            }
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let reusable = previous.as_ref()
            .filter(|cache| cache.base_epoch == base_epoch && cache.space == space)
            .and_then(|cache| {
                let dirty: HashSet<Handle> = self.replay_since(cache.epoch)?
                    .into_iter().map(|(handle, _)| handle).collect();
                Some((cache, dirty))
            });
        let block = self.interaction_block_handle();
        let frozen: Option<HashSet<Handle>> = self
            .interaction_viewport_frozen_layers()
            .map(|layers| layers.iter().copied().collect());
        let annotation_scale_handle = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let context = std::cell::OnceCell::new();
        let tables: Vec<Arc<point_table::PointTable>> = self
            .tessellation
            .resident_wire_sets
            .borrow()
            .values()
            .filter(|set| set.epoch == epoch && set.block == block && !set.points.is_empty())
            .map(|set| Arc::clone(&set.points))
            .collect();
        let tabled = |handle: &Handle| tables.iter().any(|points| points.contains(handle));
        let mut wires = Vec::new();
        let mut ranges = HashMap::default();
        let mut rebuilt = 0;
        let mut resident_reused = 0;
        for &(handle, kind) in changes {
            if matches!(kind, ChangeKind::Removed) {
                continue;
            }
            let Some(entity) = self.session.document.get_entity(handle) else {
                continue;
            };
            if !self.resident_entity_visible(
                entity, block, frozen.as_ref(), annotation_scale_handle, all_visible,
            ) {
                continue;
            }
            // A plain point is asked of the table it is a row of.
            if tabled(&handle) {
                continue;
            }
            let start = wires.len();
            let old = reusable.as_ref().and_then(|(cache, dirty)| {
                if dirty.contains(&handle) {
                    return None;
                }
                cache.ranges.get(&handle).map(|range| &cache.wires[range.clone()])
            });
            if let Some(old) = old {
                wires.extend_from_slice(old);
            } else {
                // The draw path generally already patched this entity into
                // the current resident set. Its exact geometry is snap-ready,
                // except for hatches whose live boundaries are a separate path.
                let reused = resident.filter(|_| !matches!(entity, EntityType::Hatch(_)))
                    .is_some_and(|source| {
                        let sets = self.tessellation.resident_wire_sets.borrow();
                        let range = sets.values().find(|set| {
                            set.epoch == epoch && Arc::ptr_eq(&set.wires, source)
                        }).and_then(|set| set.layout.as_ref())
                            .and_then(|layout| layout.ranges.get(&handle));
                        if let Some(&(start, len)) = range {
                            if let Some(run) = MemoRun::slots(start, len, source) {
                                wires.extend_from_slice(run);
                                return true;
                            }
                        }
                        false
                    });
                if reused {
                    resident_reused += 1;
                } else {
                    // Keep block instances compact. Pointer queries materialize
                    // only the stubs intersecting their local aperture.
                    rebuilt += 1;
                    wires.extend(self.preview_wires_for_entity(&context, handle));
                    // The preview of a hatch is its boundary alone.
                    if self.display_settings.display_options.hatch_osnap && matches!(entity, EntityType::Hatch(_)) {
                        wires.extend(self.tessellate_one_in(&context, entity));
                    }
                }
            }
            ranges.insert(handle, start..wires.len());
        }
        let wires = Arc::new(wires);
        let tessellation_ms = crate::perf::elapsed_ms(started);
        let index = Arc::new(InteractionIndex::build(&wires));
        let mut slots = HashMap::default();
        let mut next_ordinal: HashMap<u64, u32> = HashMap::default();
        for (position, wire) in wires.iter().enumerate() {
            if let Some(handle) = pipeline::wire_gpu::fast_parse_u64(&wire.name) {
                let ordinal = next_ordinal.entry(handle).or_default();
                slots.insert((handle, *ordinal), position as u32);
                *ordinal += 1;
            }
        }
        let total_ms = crate::perf::elapsed_ms(started);
        if total_ms >= 10.0 {
            crate::perf_record!(
                "[perf] interaction-overlay-build total={total_ms:.1}ms tessellation={tessellation_ms:.1}ms rebuilt={rebuilt} resident_reused={resident_reused} live={} wires={}",
                ranges.len(), wires.len(),
            );
        }
        let cache = Arc::new(InteractionOverlayIndex {
            epoch, base_epoch, space, wires, index, ranges, slots,
        });
        *self.caches.interaction_overlay_index_cache.borrow_mut() = Some(Arc::clone(&cache));
        cache
    }

    fn interaction_overlay_wires(
        &self,
        base_keys: impl IntoIterator<Item = (u64, u32)>,
        changed_keys: impl IntoIterator<Item = (u64, u32)>,
        changes: &[(Handle, ChangeKind)],
        overlay: &InteractionOverlayIndex,
    ) -> OverlayGather {
        enum MemoSliceRef<'a> {
            Owned(&'a Arc<Vec<WireModel>>),
            Slice(&'a Arc<Vec<WireModel>>, usize, usize),
        }
        impl<'a> MemoSliceRef<'a> {
            #[inline]
            fn shared_at(&self, ordinal: usize) -> Option<(&'a Arc<Vec<WireModel>>, u32)> {
                match *self {
                    Self::Owned(wires) => {
                        (ordinal < wires.len()).then_some((wires, ordinal as u32))
                    }
                    Self::Slice(set, start, len) => {
                        (ordinal < len).then_some((set, (start + ordinal) as u32))
                    }
                }
            }
        }

        let changed: HashSet<Handle> = changes.iter().map(|(handle, _)| *handle).collect();
        let memo = self.tessellation.resident_tess_memo.borrow();
        let backing_ref = self.tessellation.resident_memo_backing.borrow();
        let backing_set = backing_ref.set.upgrade();
        let base_iter = base_keys.into_iter();
        let base_hint = base_iter.size_hint().0;
        let mut wires =
            crate::snap::wire_source::SharedWireRuns::with_capacity(base_hint);
        let mut base_slots = HashMap::with_capacity_and_hasher(base_hint, Default::default());
        let mut misses: HashMap<Handle, Vec<u32>> = HashMap::default();
        let mut prev_handle = Handle::NULL;
        let mut prev_hit: Option<MemoSliceRef<'_>> = None;
        let mut prev_valid = false;
        for (handle_value, ordinal) in base_iter {
            let handle = Handle::new(handle_value);
            if handle != prev_handle {
                prev_handle = handle;
                if changed.contains(&handle)
                    || self.entity_temporarily_hidden(handle)
                    || !self.session.document.get_entity(handle).is_some_and(|entity| {
                        self.session.document.layers.get(&entity.common().layer)
                            .is_none_or(|layer| {
                                !crate::scene::render_graph::layer_hides_entity(
                                    &self.session.document,
                                    entity,
                                    layer,
                                )
                            })
                    })
                {
                    prev_valid = false;
                    prev_hit = None;
                } else {
                    prev_valid = true;
                    prev_hit = match memo.get(&handle) {
                        Some(MemoRun::Owned(w)) => Some(MemoSliceRef::Owned(w)),
                        Some(&MemoRun::InSet { start, len }) => backing_set
                            .as_ref()
                            .filter(|set| MemoRun::slots(start, len, set).is_some())
                            .map(|set| MemoSliceRef::Slice(set, start as usize, len as usize)),
                        _ => None,
                    };
                }
            }
            if !prev_valid {
                continue;
            }
            if let Some((run, index)) = prev_hit
                .as_ref()
                .and_then(|hit| hit.shared_at(ordinal as usize))
            {
                base_slots.insert((handle_value, ordinal), wires.len() as u32);
                wires.push(run, index);
            } else {
                misses.entry(handle).or_default().push(ordinal);
            }
        }
        drop(backing_ref);
        drop(memo);
        // A memo miss is uncommon (guard change / legacy source). Preserve
        // correctness without expanding every nearby entity: regenerate that
        // handle, then retain only the exact wire ordinals the base index
        // reported.
        for (handle, ordinals) in misses {
            let entity_wires = Arc::new(
                self.preview_wires_for_entity(&std::cell::OnceCell::new(), handle),
            );
            for ordinal in ordinals {
                if entity_wires.get(ordinal as usize).is_some() {
                    base_slots.insert((handle.value(), ordinal), wires.len() as u32);
                    wires.push(&entity_wires, ordinal);
                }
            }
        }
        let mut changed_slots = HashMap::default();
        for key in changed_keys {
            if let Some(&position) = overlay.slots.get(&key) {
                if let std::collections::hash_map::Entry::Vacant(entry) = changed_slots.entry(key) {
                    entry.insert(wires.len() as u32);
                    wires.push(&overlay.wires, position);
                }
            }
        }
        (Arc::new(wires), base_slots, changed_slots)
    }

    pub(super) fn indexed_interaction_candidates_xy(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        allow_pending_empty: bool,
        area_only: bool,
        pick_only: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        // The stubbed query falls back to the whole unindexed set when no
        // index is cached yet, and that fallback is unrestricted — so it goes
        // through the cache, which passes a genuinely restricted result
        // straight on.
        self.materialize_stubs_cached(self.indexed_interaction_candidates_xy_stubbed(
            wires,
            aabb,
            allow_pending_empty,
            area_only,
            pick_only,
            snap,
        ))
    }

    /// `snap` narrows the query to the object-snap feature indexes (and,
    /// for the live preview, to discrete features only).
    pub(super) fn indexed_interaction_candidates_xy_stubbed(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        allow_pending_empty: bool,
        area_only: bool,
        pick_only: bool,
        snap: Option<SnapQueryCategory>,
    ) -> InteractionCandidates {
        let direct = |index: &InteractionIndex, wires| match snap {
            Some(category) => index.query_snap_xy_with_category(wires, aabb, category),
            None if pick_only => index.query_xy_selection_for_materialize(wires, aabb, true),
            None if area_only => index.query_xy_selection_for_materialize(wires, aabb, false),
            None => index.query_xy_for_materialize(wires, aabb),
        };
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(&wires) {
            let perf = crate::perf::enabled();
            let t0 = iced::time::Instant::now();
            let base_parts = snap.map(|category| base.snap_candidate_parts_xy(aabb, category));
            let keys = match &base_parts {
                Some(parts) => base.snap_candidate_keys(parts),
                None if pick_only => base.query_pick_wire_keys_xy(aabb),
                None => base.query_wire_keys_xy(aabb),
            };
            let key_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t_changed = iced::time::Instant::now();
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(&wires));
            let changed_index = &overlay.index;
            let changed_ms = t_changed.elapsed().as_secs_f64() * 1000.0;
            let changed_parts =
                snap.map(|category| changed_index.snap_candidate_parts_xy(aabb, category));
            let changed_keys = match &changed_parts {
                Some(parts) => changed_index.snap_candidate_keys(parts),
                None if pick_only => changed_index.query_pick_wire_keys_xy(aabb),
                None => changed_index.query_wire_keys_xy(aabb),
            };
            let t_local = iced::time::Instant::now();
            let (local, base_slots, changed_slots) = self.interaction_overlay_wires(
                keys.iter().copied(),
                changed_keys,
                &changes,
                &overlay,
            );
            let local_ms = t_local.elapsed().as_secs_f64() * 1000.0;
            let t_remap = iced::time::Instant::now();
            // `indexed_interaction_candidates_xy` runs `materialize_stubs` next,
            // which discards all primitive ref lists whenever any candidate
            // wire is a stub, so skip remapping them in that case.
            let result = if local.has_any_stub() {
                InteractionCandidates::shared_indexed_all(local, Some(aabb))
            } else {
                match (snap, base_parts, changed_parts) {
                    (Some(category), Some(base_parts), Some(changed_parts)) => {
                        let mut result = base.query_remapped_snap_xy_from_parts_with_category(
                            Arc::clone(&local),
                            &base_slots,
                            base_parts,
                            aabb,
                            category,
                        );
                        result.extend_indexed(
                            changed_index.query_remapped_snap_xy_from_parts_with_category(
                                local,
                                &changed_slots,
                                changed_parts,
                                aabb,
                                category,
                            ),
                        );
                        result
                    }
                    _ if area_only || pick_only => {
                        let mut result = base.query_remapped_xy_area(
                            Arc::clone(&local),
                            &base_slots,
                            aabb,
                            pick_only,
                        );
                        let replacements = changed_index.query_remapped_xy_area(
                            local,
                            &changed_slots,
                            aabb,
                            pick_only,
                        );
                        if pick_only {
                            result.extend_indexed(replacements);
                        } else {
                            result.extend_indexed_area(replacements);
                        }
                        result
                    }
                    _ => {
                        let mut result =
                            base.query_remapped_xy(Arc::clone(&local), &base_slots, aabb);
                        result.extend_indexed(changed_index.query_remapped_xy(
                            local,
                            &changed_slots,
                            aabb,
                        ));
                        result
                    }
                }
            };
            let remap_ms = t_remap.elapsed().as_secs_f64() * 1000.0;
            let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
            if perf && total_ms >= 50.0 {
                crate::perf_record!(
                    "[perf] interaction-overlay {:>7.1}ms keys={} wires={} query={:.1} changed={:.1} gather={:.1} remap={:.1}",
                    total_ms,
                    keys.len(),
                    result.len(),
                    key_ms,
                    changed_ms,
                    local_ms,
                    remap_ms,
                );
            }
            return result;
        }
        if let Some(index) = self.cached_interaction_index(&wires) {
            direct(&index, wires)
        } else {
            self.unindexed_interaction_candidates(wires, allow_pending_empty, snap, Some(aabb))
        }
    }

    /// No index for `wires` yet. A pending-empty caller gets an empty result
    /// while the index builds; the snap preview gets one for any large set,
    /// so it never scans the whole drawing on a pointer move.
    ///
    /// `near` is the region the caller is about to hit-test, when it has one.
    /// Passing it keeps the stub expansion local — the whole-set expansion of
    /// a stub-heavy drawing costs ~190 ms, against 7-13 ms for one aperture.
    pub(super) fn unindexed_interaction_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        allow_pending_empty: bool,
        snap: Option<SnapQueryCategory>,
        near: Option<[f64; 4]>,
    ) -> InteractionCandidates {
        let pending = allow_pending_empty
            && (snap.is_some() && wires.len() > 512
                || self.tessellation.interaction_index_pending_key.get()
                    == Some((self.epochs.geometry_epoch, Arc::as_ptr(&wires) as usize)));
        if pending {
            InteractionCandidates::pending(wires)
        } else {
            match near {
                Some(aabb) => {
                    let sets = self.tessellation.resident_wire_sets.borrow();
                    let bounds = sets.values()
                        .find(|set| Arc::ptr_eq(&set.wires, &wires))
                        .and_then(|set| set.layout.as_ref())
                        .map_or(&[][..], |layout| layout.grip_bounds.as_slice());
                    InteractionCandidates::near_with_slot_bounds(wires, aabb, bounds)
                }
                None => InteractionCandidates::all(wires),
            }
        }
    }

    fn indexed_interaction_candidates_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        query: &ScreenQuery,
        allow_pending_empty: bool,
    ) -> InteractionCandidates {
        let candidates =
            self.indexed_interaction_candidates_screen_stubbed(wires, query, allow_pending_empty);
        if query.snap.is_some() && candidates.screen_query().is_some() {
            candidates.materialize_screen_snap_stubs()
        } else {
            self.materialize_stubs_cached(candidates)
        }
    }

    fn indexed_interaction_candidates_screen_stubbed(
        &self,
        wires: Arc<Vec<WireModel>>,
        query: &ScreenQuery,
        allow_pending_empty: bool,
    ) -> InteractionCandidates {
        let snap = query.snap;
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(&wires) {
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !base.snap_screen_ready() {
                base.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            let perf = crate::perf::enabled();
            let t0 = iced::time::Instant::now();
            let base_parts = query.parts(&base);
            let keys = query.keys(&base, &base_parts);
            let key_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t_changed = iced::time::Instant::now();
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(&wires));
            let changed_index = &overlay.index;
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !changed_index.snap_screen_ready()
                && (overlay.wires.len() >= Self::INTERACTION_INDEX_MIN_WIRES
                    || InteractionIndex::estimated_work(&overlay.wires) >= Self::INTERACTION_INDEX_MIN_WORK)
            {
                changed_index.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            let changed_ms = t_changed.elapsed().as_secs_f64() * 1000.0;
            let changed_parts = query.parts(changed_index);
            let changed_keys = query.keys(changed_index, &changed_parts);
            let t_local = iced::time::Instant::now();
            let (local, base_slots, changed_slots) = self.interaction_overlay_wires(
                keys.iter().copied(),
                changed_keys,
                &changes,
                &overlay,
            );
            let local_ms = t_local.elapsed().as_secs_f64() * 1000.0;
            let t_remap = iced::time::Instant::now();
            let mut result = query.remapped(&base, Arc::clone(&local), &base_slots, base_parts);
            result.extend_indexed(query.remapped(changed_index, local, &changed_slots, changed_parts));
            let remap_ms = t_remap.elapsed().as_secs_f64() * 1000.0;
            let total_ms = t0.elapsed().as_secs_f64() * 1000.0;
            if perf && total_ms >= 50.0 {
                crate::perf_record!(
                    "[perf] interaction-overlay {:>7.1}ms keys={} wires={} query={:.1} changed={:.1} gather={:.1} remap={:.1}",
                    total_ms,
                    keys.len(),
                    result.len(),
                    key_ms,
                    changed_ms,
                    local_ms,
                    remap_ms,
                );
            }
            return result;
        }
        let t_query = crate::perf::enabled().then(iced::time::Instant::now);
        let (path, result) = if let Some(index) = self.cached_interaction_index(&wires) {
            #[cfg(not(target_arch = "wasm32"))]
            if snap.is_some() && allow_pending_empty && !index.snap_screen_ready() {
                index.prepare_screen_in_background();
                return InteractionCandidates::pending(wires);
            }
            ("indexed", query.direct(&index, wires))
        } else {
            ("unindexed", self.unindexed_interaction_candidates(wires, allow_pending_empty, snap, None))
        };
        if crate::perf::elapsed_ms(t_query) >= 10.0 {
            crate::perf_record!(
                "[perf] pick-screen {path} {:.1}ms candidates={}",
                crate::perf::elapsed_ms(t_query),
                result.len()
            );
        }
        result
    }

    fn indexed_interaction_pick_radius(
        &self,
        wires: &Arc<Vec<WireModel>>,
        base_radius_px: f32,
        viewport_height_px: f32,
        include_line_weight: bool,
    ) -> f32 {
        if let Some((base_epoch, base, changes)) = self.full_space_interaction_overlay(wires) {
            let overlay = self.interaction_overlay_changed_index(base_epoch, &changes, Some(wires));
            base.pick_radius_px(
                overlay.index.pick_radius_px(base_radius_px, viewport_height_px, include_line_weight),
                viewport_height_px,
                include_line_weight,
            )
        } else {
            self.cached_interaction_index(wires)
                .map_or(base_radius_px, |index| {
                    index.pick_radius_px(base_radius_px, viewport_height_px, include_line_weight)
                })
        }
    }

    pub(super) fn interaction_source_is_resident(
        &self,
        wires: &Arc<Vec<WireModel>>,
        screen_height_px: f32,
    ) -> bool {
        if self.session.current_layout == "Model" {
            return self.is_bounded_model_source(wires) || self.is_resident_wire_set(wires);
        }
        match self.session.active_viewport {
            Some(viewport) => {
                let resident = self.model_wires_for_viewport_arc(viewport, screen_height_px);
                Arc::ptr_eq(&resident.wires, wires) || self.is_off_plan_set(wires)
            }
            None => Arc::ptr_eq(&self.paper_sheet_wires_arc().wires, wires),
        }
    }

    /// Build the fill pick index while the drawing is still loading: it walks
    /// every block reference's fills (~115 ms on 500k objects), which the
    /// first hover after opening used to pay mid-gesture.
    pub fn warm_interaction_caches(&self) {
        let _ = self.interaction_handle_index();
    }

    pub(super) fn interaction_handle_index(
        &self,
    ) -> Arc<crate::scene::pick::interaction_index::InteractionHandleIndex> {
        let space_key = self.interaction_fill_space_key();
        {
            let reuse = {
                let cache = self.caches.interaction_handle_index_cache.borrow();
                match cache.iter().find(|(_, space, _)| *space == space_key) {
                    Some((epoch, _, index))
                        if self.category_cache_valid(
                                *epoch,
                                CACHE_CATEGORY_INTERACTION,
                                |handle| {
                                    self.models.hatches.contains_key(&handle)
                                        || self.models.meshes.contains_key(&handle)
                                        || self.models.block_meshes.contains_key(&handle)
                                        || matches!(
                                            self.session.document.get_entity(handle),
                                            Some(EntityType::Insert(_))
                                        )
                                },
                            ) =>
                    {
                        Some(Arc::clone(index))
                    }
                    _ => None,
                }
            };
            if let Some(index) = reuse {
                if let Some((epoch, _, _)) = self
                    .caches
                    .interaction_handle_index_cache
                    .borrow_mut()
                    .iter_mut()
                    .find(|(_, space, _)| *space == space_key)
                {
                    *epoch = self.epochs.geometry_epoch;
                }
                return index;
            }
        }
        let rebuild_started = crate::perf::enabled().then(iced::time::Instant::now);
        use crate::par::prelude::*;
        let boxed = |(handle, hatch): (Handle, &HatchModel)| {
            hatch_interaction_aabb(hatch).map(|[min_x, min_y, max_x, max_y]| {
                (handle.value(), [min_x, min_y, 0.0, max_x, max_y, 0.0])
            })
        };
        let interactive = self.hatch_interaction_filter();
        // A fill on the sheet is picked where the sheet draws it.
        let drawn = self.sheet_drawn_hatch_model();
        let direct: Vec<(Handle, std::borrow::Cow<'_, HatchModel>)> = self
            .models
            .hatches
            .iter()
            .filter(|(&handle, _)| interactive(handle))
            .map(|(&handle, hatch)| {
                let on_sheet = drawn(handle, hatch).map(std::borrow::Cow::Owned);
                (handle, on_sheet.unwrap_or(std::borrow::Cow::Borrowed(hatch)))
            })
            .collect();
        let mut entries: Vec<(u64, [f64; 6])> =
            direct.par_iter().filter_map(|(handle, hatch)| boxed((*handle, hatch))).collect();
        let direct_ms = crate::perf::elapsed_ms(rebuild_started);
        let placed = self.insert_hatches_for_click();
        let placed: Vec<(Handle, &HatchModel)> = placed
            .iter()
            .flat_map(|(&handle, hatches)| hatches.iter().map(move |hatch| (handle, hatch)))
            .collect();
        entries.extend(placed.par_iter().filter_map(|&fill| boxed(fill)).collect::<Vec<_>>());
        let inserts_ms = crate::perf::elapsed_ms(rebuild_started);
        let index =
            Arc::new(crate::scene::pick::interaction_index::InteractionHandleIndex::build(entries));
        if rebuild_started.is_some() {
            crate::perf_record!(
                "[perf] handle-index rebuild direct={:.1}ms through-inserts={:.1}ms total={:.1}ms",
                direct_ms,
                inserts_ms,
                crate::perf::elapsed_ms(rebuild_started),
            );
        }
        keep_by_space(
            &mut self.caches.interaction_handle_index_cache.borrow_mut(),
            (self.epochs.geometry_epoch, space_key, Arc::clone(&index)),
        );
        index
    }

    /// Cursor-local interaction candidates. `radius_px` is supplied by the
    /// consumer (OSNAP aperture or click tolerance), avoiding the old fixed
    /// 64-pixel neighbourhood. Returned wires stay borrowed from `wires`;
    /// no heavyweight `WireModel` clone occurs.
    pub fn interaction_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            NearQuery {
                cursor,
                view: PickView { view_rot, eye, bounds },
                radius_px,
                include_line_weight: false,
                allow_pending_empty: false,
                snap: Some(SnapQueryCategory::Full),
            },
        )
    }

    /// A full preview query may defer while its projected index is built.
    /// Clicks continue to use the authoritative, synchronous query above.
    pub fn interaction_snap_hover_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view: PickView,
        radius_px: f32,
        allow_pending: bool,
    ) -> InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            NearQuery {
                cursor,
                view,
                radius_px,
                include_line_weight: false,
                allow_pending_empty: allow_pending,
                snap: Some(SnapQueryCategory::Full),
            },
        )
    }

    /// Return moving-pointer candidates and whether they cover Intersection.
    /// Start with the discrete query so a dense aperture can skip fetching
    /// general wires and tessellated segments that would exceed the budget.
    pub fn interaction_snap_preview_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view: PickView,
        radius_px: f32,
        include_intersections: bool,
    ) -> (InteractionCandidates, bool) {
        let wires = wires.into();
        let query = |wires: WireSet, category| {
            self.interaction_candidates_near_impl(
                wires,
                NearQuery {
                    cursor,
                    view,
                    radius_px,
                    include_line_weight: false,
                    allow_pending_empty: true,
                    snap: Some(category),
                },
            )
        };
        let discrete = query(wires.clone(), SnapQueryCategory::DiscretePreview);
        if !include_intersections {
            return (discrete, false);
        }
        if !discrete.is_indexed() {
            // The unindexed solver budgets only wires near the cursor.
            return (discrete, true);
        }
        if discrete.len() > crate::snap::LIVE_INTERSECTION_MAX_WIRES
            || discrete.is_pending()
        {
            return (discrete, false);
        }
        (query(wires, SnapQueryCategory::Full), true)
    }

    pub fn interaction_pick_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            NearQuery {
                cursor,
                view: PickView { view_rot, eye, bounds },
                radius_px,
                include_line_weight: self.lineweights_shown(),
                allow_pending_empty: false,
                snap: None,
            },
        )
    }

    pub fn interaction_hover_candidates_near(
        &self,
        wires: impl Into<WireSet>,
        cursor: glam::DVec3,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
        radius_px: f32,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        self.interaction_candidates_near_impl(
            wires,
            NearQuery {
                cursor,
                view: PickView { view_rot, eye, bounds },
                radius_px,
                include_line_weight: self.lineweights_shown(),
                allow_pending_empty: true,
                snap: None,
            },
        )
    }

    /// The wire candidates and, after them, the wires of the plain points in
    /// reach of the cursor, which are found without an index of their own.
    fn interaction_candidates_near_impl(
        &self,
        source: impl Into<WireSet>,
        query: NearQuery,
    ) -> InteractionCandidates {
        let NearQuery {
            cursor,
            view: PickView { view_rot, eye, bounds },
            radius_px,
            include_line_weight,
            snap,
            ..
        } = query;
        let WireSet { wires, points } = source.into();
        let candidates = self.wire_candidates_near(wires, query);
        let candidates = self.without_hidden_clouds(candidates);
        if points.is_empty() {
            return candidates;
        }
        let half_width = if include_line_weight { points.max_line_weight_px() * 0.5 } else { 0.0 };
        let area = PointArea::around(cursor, radius_px.max(half_width), view_rot, eye, bounds);
        match area {
            Some(area) => candidates.with_points(points.wires_near(&area, snap.is_some())),
            None => candidates,
        }
    }

    fn wire_candidates_near(
        &self,
        wires: Arc<Vec<WireModel>>,
        query: NearQuery,
    ) -> InteractionCandidates {
        let NearQuery {
            cursor,
            view: PickView { view_rot, eye, bounds },
            radius_px,
            include_line_weight,
            allow_pending_empty,
            snap,
        } = query;
        let t_stage = crate::perf::enabled().then(iced::time::Instant::now);
        let resident = self.interaction_source_is_resident(&wires, bounds.height);
        let resident_ms = crate::perf::elapsed_ms(t_stage);
        // Short-circuits as before: only asked when the source is resident.
        let worthwhile = resident && self.interaction_index_worthwhile(&wires);
        let worthwhile_ms = crate::perf::elapsed_ms(t_stage);
        if worthwhile_ms >= 10.0 {
            crate::perf_record!("[perf] pick-stages resident={resident_ms:.1} worthwhile={worthwhile_ms:.1}");
        }
        if !resident || !worthwhile {
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] pick-unindexed resident={} worthwhile={} wires={}",
                    resident,
                    worthwhile,
                    wires.len(),
                );
            }
            return self.materialize_stubs_cached(InteractionCandidates::all(wires));
        }
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        // Flat picks bring marker wires in separately. One large PDSIZE
        // marker should never expand the search for every ordinary edge.
        let radius_px = if snap.is_some() {
            radius_px
        } else {
            self.indexed_interaction_pick_radius(
                &wires,
                radius_px,
                if flat_ortho { 0.0 } else { bounds.height },
                include_line_weight,
            )
        };
        if crate::perf::elapsed_ms(t_stage) >= 10.0 {
            crate::perf_record!("[perf] pick-stages radius-done={:.1}", crate::perf::elapsed_ms(t_stage));
        }
        if !flat_ortho {
            let clip = view_rot * (cursor - eye).as_vec3().extend(1.0);
            if !clip.is_finite() || clip.w <= 1e-6 {
                return self.materialize_stubs_cached(self.unindexed_interaction_candidates(
                    wires,
                    allow_pending_empty,
                    snap,
                    None,
                ));
            }
            let ndc = clip.truncate() / clip.w;
            let screen = iced::Point::new(
                (ndc.x + 1.0) * 0.5 * bounds.width,
                (1.0 - ndc.y) * 0.5 * bounds.height,
            );
            let radius = radius_px.max(0.0);
            return self.indexed_interaction_candidates_screen(
                wires,
                &ScreenQuery {
                    screen_rect: [
                        screen.x - radius,
                        screen.y - radius,
                        screen.x + radius,
                        screen.y + radius,
                    ],
                    view_rot,
                    eye,
                    bounds,
                    snap,
                },
                allow_pending_empty,
            );
        }
        let world_x_px = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
            + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
        .sqrt();
        let world_y_px = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
            + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
        .sqrt();
        let s = world_x_px.min(world_y_px);
        if s <= 1e-6 {
            return self.materialize_stubs_cached(self.unindexed_interaction_candidates(
                wires,
                allow_pending_empty,
                snap,
                None,
            ));
        }
        let radius = radius_px.max(0.0) as f64 / s as f64;
        let query = [
            cursor.x - radius,
            cursor.y - radius,
            cursor.x + radius,
            cursor.y + radius,
        ];
        self.indexed_interaction_candidates_xy(
            wires,
            query,
            allow_pending_empty,
            false,
            snap.is_none(),
            snap,
        )
    }

    /// Shared rectangular broad phase for box/lasso/fence and command windows.
    /// Flat orthographic views query world XY; tilted/perspective views query
    /// projected 3D bounds using the supplied screen rectangle.
    /// Candidates for an area selection: box, crossing, fence and lasso.
    ///
    /// Every caller feeds the result to the box/fence hit tests and to
    /// `interaction_candidate_handles`, none of which snap, so the flat-ortho
    /// path asks for the reduced category set. A caller that needs snapping
    /// belongs on `interaction_candidates_near` instead.
    ///
    /// These are the wires of a set. Its plain points are asked with
    /// [`point_table::PointTable::handles_hit`].
    pub fn interaction_box_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if flat_ortho && self.interaction_source_is_resident(&wires, bounds.height) {
            if let Some(index) = self.cached_interaction_index(&wires) {
                let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
                let x = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
                    + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
                .sqrt();
                let y = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
                    + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
                .sqrt();
                let scale = x.min(y);
                if scale > 1e-6 {
                    let pad = pad_px as f64 / scale as f64;
                    let padded = [aabb[0] - pad, aabb[1] - pad, aabb[2] + pad, aabb[3] + pad];
                    let candidates = self.materialize_stubs_cached(index.query_xy_box_wires(wires, padded));
                    return self.without_hidden_clouds(candidates);
                }
            }
        }
        self.interaction_candidates_in_aabb(wires, aabb, screen_rect, view_rot, eye, bounds)
    }

    /// `interaction_box_candidates` for a crossing box. In a tilted or
    /// perspective view the block copies that project wholly inside the box
    /// come back as caught handles instead of expanded candidates: the box
    /// catches them whatever their wires are, and expanding 50 000 of them
    /// was most of a whole-drawing crossing window (#1872).
    pub fn interaction_crossing_box_candidates(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> (
        crate::scene::pick::interaction_index::InteractionCandidates,
        Vec<Handle>,
    ) {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if flat_ortho
            || !self.interaction_source_is_resident(&wires, bounds.height)
            || !self.interaction_index_worthwhile(&wires)
        {
            let candidates =
                self.interaction_box_candidates(wires, aabb, screen_rect, view_rot, eye, bounds);
            return (candidates, Vec::new());
        }
        let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
        let mut candidates = self.indexed_interaction_candidates_screen_stubbed(
            wires,
            &ScreenQuery {
                screen_rect: [
                    screen_rect[0] - pad_px,
                    screen_rect[1] - pad_px,
                    screen_rect[2] + pad_px,
                    screen_rect[3] + pad_px,
                ],
                view_rot,
                eye,
                bounds,
                snap: None,
            },
            false,
        );
        // The pane clips the box, so a copy counts as inside only within
        // both.
        let inner = [
            screen_rect[0].max(0.0),
            screen_rect[1].max(0.0),
            screen_rect[2].min(bounds.width),
            screen_rect[3].min(bounds.height),
        ];
        let mut caught = Vec::new();
        if inner[0] <= inner[2] && inner[1] <= inner[3] {
            let frustum = crate::scene::pick::interaction_index::ScreenRectFrustum::new(
                inner, view_rot, eye, bounds,
            );
            let mut seen = HashSet::default();
            for name in candidates.take_contained_stubs(&frustum) {
                if let Some(handle) = Self::handle_from_wire_name(&name) {
                    if seen.insert(handle) {
                        caught.push(handle);
                    }
                }
            }
        }
        (self.without_hidden_clouds(self.materialize_stubs_cached(candidates)), caught)
    }

    /// An already prepared resident index is required by incremental box
    /// previews. Its identity also invalidates a preview when an index is
    /// replaced asynchronously during the gesture.
    pub fn box_preview_interaction_index(
        &self,
        wires: &Arc<Vec<WireModel>>,
        height: f32,
    ) -> Option<Arc<crate::scene::pick::interaction_index::InteractionIndex>> {
        self.interaction_source_is_resident(wires, height)
            .then(|| self.cached_interaction_index(wires))
            .flatten()
    }

    /// Fills and solid meshes have selection paths beyond the wire index.
    /// Recheck them conservatively instead of assuming their wire bounds
    /// describe every filled/instanced part of an entity.
    pub fn box_preview_non_wire_handles(&self) -> HashSet<Handle> {
        let mut handles: HashSet<Handle> = self.models.hatches.keys().copied().collect();
        handles.extend(self.insert_hatches_for_click().keys().copied());
        handles.extend(
            self.interaction_meshes_arc()
                .iter()
                .filter_map(|set| set.entity_handle()),
        );
        handles
    }

    pub fn interaction_candidates_in_aabb(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        screen_rect: [f32; 4],
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        bounds: iced::Rectangle,
    ) -> crate::scene::pick::interaction_index::InteractionCandidates {
        let flat_ortho = view_rot.z_axis.x.abs() < 1e-9
            && view_rot.z_axis.y.abs() < 1e-9
            && (view_rot.w_axis.w - 1.0).abs() < 1e-6;
        if !self.interaction_source_is_resident(&wires, bounds.height)
            || !self.interaction_index_worthwhile(&wires)
        {
            return self.without_hidden_clouds(self.materialize_stubs_cached(
                crate::scene::pick::interaction_index::InteractionCandidates::all(wires),
            ));
        }
        let pad_px = self.indexed_interaction_pick_radius(&wires, 0.0, bounds.height, true);
        let candidates = if flat_ortho {
            let world_x_px = ((view_rot.x_axis.x * bounds.width * 0.5).powi(2)
                + (view_rot.x_axis.y * bounds.height * 0.5).powi(2))
            .sqrt();
            let world_y_px = ((view_rot.y_axis.x * bounds.width * 0.5).powi(2)
                + (view_rot.y_axis.y * bounds.height * 0.5).powi(2))
            .sqrt();
            let scale = world_x_px.min(world_y_px);
            let pad = if scale > 1e-6 {
                pad_px as f64 / scale as f64
            } else {
                0.0
            };
            self.indexed_interaction_candidates_xy(
                wires,
                [aabb[0] - pad, aabb[1] - pad, aabb[2] + pad, aabb[3] + pad],
                false,
                true,
                false,
                None,
            )
        } else {
            self.indexed_interaction_candidates_screen(
                wires,
                &ScreenQuery {
                    screen_rect: [
                        screen_rect[0] - pad_px,
                        screen_rect[1] - pad_px,
                        screen_rect[2] + pad_px,
                        screen_rect[3] + pad_px,
                    ],
                    view_rot,
                    eye,
                    bounds,
                    snap: None,
                },
                false,
            )
        };
        self.without_hidden_clouds(candidates)
    }

    pub fn interaction_candidate_handles(
        &self,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> Option<HashSet<Handle>> {
        let handles = self.interaction_candidate_handles_all(candidates);
        // Reference-only entities (API v9) are plugin-owned display geometry:
        // their fills, solids and instanced meshes are not pickable, so the
        // click/hover fallback paths that consume this set skip them and a
        // click passes through to the editable entity underneath.
        handles.map(|mut handles| {
            handles.retain(|h| !self.session.is_reference_only(*h));
            handles
        })
    }

    fn interaction_candidate_handles_all(
        &self,
        candidates: &crate::scene::pick::interaction_index::InteractionCandidates,
    ) -> Option<HashSet<Handle>> {
        let mut handles: HashSet<Handle> = candidates
            .iter()
            .filter_map(|wire| Self::handle_from_wire_name(&wire.name))
            .collect();
        if candidates.is_indexed()
            && candidates.query_aabb().is_none()
            && candidates.screen_query().is_none()
        {
            return Some(handles);
        }
        if let Some(aabb) = candidates.query_aabb() {
            let index = self.entity_index();
            handles.extend(index.tree.query_rect(aabb));
            handles.extend(
                self.interaction_handle_index()
                    .query_xy(aabb)
                    .into_iter()
                    .map(Handle::new),
            );
            return Some(handles);
        }
        let (screen_rect, view_rot, eye, bounds) = candidates.screen_query()?;
        handles.extend(
            self.interaction_handle_index()
                .query_screen(screen_rect, view_rot, eye, bounds)
                .into_iter()
                .map(Handle::new),
        );
        Some(handles)
    }

    /// Handles whose geometry meets a world-XY box. The wire candidates are a
    /// broad phase: a wire without a finite box (an INSERT's snap carrier, a
    /// dimension part) comes back for any box, and an unindexed set returns
    /// every wire. STRETCH took all of them, so every block in the drawing
    /// joined it and vanished from its preview (#1891).
    pub fn interaction_handles_in_world_aabb(&self, aabb: [f64; 4]) -> HashSet<Handle> {
        let WireSet { wires, points } = self.whole_hit_test_wires();
        let candidates =
            self.without_hidden_clouds(self.indexed_interaction_candidates_xy(wires, aabb, false, false, false, None));
        let points = points.wires_in(&aabb, points.stored_reach());
        let mut handles: HashSet<Handle> = candidates
            .iter()
            .chain(&points)
            .filter(|wire| wire_meets_xy_box(wire, aabb))
            .filter_map(|wire| Self::handle_from_wire_name(&wire.name))
            .collect();
        let insert_hatches = self.insert_hatches_for_click();
        let meshes = self.interaction_meshes_arc();
        let interactive = self.hatch_interaction_filter();
        handles.extend(
            self.interaction_handle_index()
                .query_xy(aabb)
                .into_iter()
                .filter_map(|value| {
                    let handle = Handle::new(value);
                    (interactive(handle) || insert_hatches.contains_key(&handle)).then_some(handle)
                }),
        );
        handles.extend(meshes.iter().filter_map(|set| {
            let handle = set.entity_handle()?;
            let bounds = mesh_interaction_aabb(set)?;
            (bounds[3] >= aabb[0]
                && bounds[0] <= aabb[2]
                && bounds[4] >= aabb[1]
                && bounds[1] <= aabb[3])
                .then_some(handle)
        }));
        handles
    }
}
