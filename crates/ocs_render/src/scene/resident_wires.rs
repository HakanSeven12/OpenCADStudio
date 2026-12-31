use super::*;
use super::point_table::{PointPacker, PointTable};

impl ResidentWireLayout {
    // The full primitive index may be absent on large xrefs. Keep the much
    // smaller reject boxes with the slots, independent of any grip or camera.
    fn grip_bounds_for(wires: &[WireModel]) -> Vec<[f32; 4]> {
        if wires.len() < Scene::INTERACTION_INDEX_MIN_WIRES
            || !wires.iter().any(|w| w.stub().is_some())
        {
            return Vec::new();
        }
        use crate::par::prelude::*;
        wires
            .par_iter()
            .map(super::pick::interaction_index::grip_snap_bounds)
            .collect()
    }

    fn patch_grip_bounds(&mut self, wires: &[WireModel], changes: &[(Handle, ChangeKind)]) {
        if self.grip_bounds.is_empty() {
            return;
        }
        // Patches never shift unchanged entity runs. They blank old slots
        // and grow only at the tail. Blank slots are rejected by holds_nothing.
        if self.marker_start > self.grip_bounds.capacity() {
            self.grip_bounds
                .reserve_exact((self.marker_start - self.grip_bounds.len()).max(256));
        }
        self.grip_bounds.resize(self.marker_start, [0.0; 4]);
        for (handle, _) in changes {
            if let Some(&(start, len)) = self.ranges.get(handle) {
                let (start, len) = (start as usize, len as usize);
                for (b, w) in self.grip_bounds[start..start + len]
                    .iter_mut()
                    .zip(&wires[start..start + len])
                {
                    *b = super::pick::interaction_index::grip_snap_bounds(w);
                }
            }
        }
    }
}

/// How many new entities a patch looks at to tell whether it has to decline,
/// before it stops asking and goes on.
const DECLINE_PROBES: usize = 4;

/// CPU geometry shared by the draw and pointer paths in one padded view.
pub(super) struct ModelViewWires {
    epoch: u64,
    atlas: u64,
    bounds: [f32; 4],
    gen: u64,
    bytes: usize,
    wires: Arc<Vec<WireModel>>,
}

/// Retention budget shared by inactive drawing and layout views. The current
/// working view is protected even when its own data exceeds this amount.
pub const IDLE_CPU_VIEW_BUDGET: usize = 256 << 20;

/// One byte count for the last layout switch. A weak reference neither
/// keeps the wires alive nor lets a different allocation reuse its address.
/// A patch that takes the Vec out of its Arc or calls Arc::make_mut
/// invalidates that identity, even when the edited run has the same length.
pub(super) struct IdleWireCharge {
    inputs: Vec<(bool, std::sync::Weak<Vec<WireModel>>)>,
    bytes: usize,
}

impl IdleWireCharge {
    fn get<'a, I>(
        last: &mut Option<Self>,
        sources: impl Fn() -> I,
        measure: impl FnOnce() -> usize,
    ) -> usize
    where
        I: Iterator<Item = (bool, &'a Arc<Vec<WireModel>>)>,
    {
        // The flag distinguishes a model base (only shared geometry
        // matters) from a set or owned memo run charged to the idle view.
        if let Some(old) = last {
            let previous = old.inputs.iter().map(|(base, list)| (*base, list.as_ptr()));
            if previous.eq(sources().map(|(base, list)| (base, Arc::as_ptr(list)))) {
                return old.bytes;
            }
        }
        let bytes = measure();
        // Bound bookkeeping even for a memo with one list per entity.
        const LIMIT: usize = 1024;
        let inputs: Vec<_> = sources()
            .take(LIMIT + 1)
            .map(|(base, list)| (base, Arc::downgrade(list)))
            .collect();
        *last = (inputs.len() <= LIMIT).then_some(Self { inputs, bytes });
        bytes
    }
}

#[test]
fn idle_wire_count_follows_roles_replacements_and_in_place_edits() {
    let mut last = None;
    let mut list = Arc::new(vec![WireModel::default()]);
    let mut cost = |list: &Arc<Vec<WireModel>>, base, value| {
        IdleWireCharge::get(&mut last, || std::iter::once((base, list)), || value)
    };
    assert_eq!(cost(&list, true, 0), 0);
    assert_eq!(cost(&list, false, 10), 10);
    assert_eq!(cost(&list, false, 20), 10);
    Arc::make_mut(&mut list)[0].name = "edited".into();
    assert_eq!(cost(&list, false, 30), 30);
    let weak = Arc::downgrade(&list);
    drop(list);
    assert!(weak.upgrade().is_none());
    let replacement = Arc::new(vec![WireModel::default()]);
    assert_eq!(cost(&replacement, false, 40), 40);
    assert_eq!(IdleWireCharge::get(&mut last, std::iter::empty, || 0), 0);
}

/// What the views of one drawing may hold while memory is not short: a sixth
/// of the machine as long as a quarter of it is free, else nothing beyond the
/// fixed budgets. The fixed ones alone gave up the Model's or a viewport's
/// wires on a switch between them with half of the memory free, and a site
/// plan of 90 references took 20 to 30 s to make them again (#5862).
fn roomy_view_budget(total: u64, available: Option<u64>) -> usize {
    match available {
        Some(available) if total > 0 && available >= total / 4 => {
            usize::try_from(total / 6).unwrap_or(usize::MAX)
        }
        _ => 0,
    }
}

/// The model may just miss the fixed budget while the machine is below
/// the "roomy" threshold. Lend it at most one idle view budget,
/// from a quarter of the free space above a one-sixteenth RAM reserve.
fn shared_model_headroom(total: u64, available: Option<u64>) -> usize {
    if total == 0 {
        return 0;
    }
    let spare = available.unwrap_or(0).saturating_sub(total / 16);
    (spare / 4).min(IDLE_CPU_VIEW_BUDGET as u64) as usize
}

#[test]
fn shared_model_headroom_is_bounded_and_requires_free_memory() {
    const GB: u64 = 1 << 30;
    assert_eq!(shared_model_headroom(0, Some(GB)), 0);
    assert_eq!(shared_model_headroom(32 * GB, None), 0);
    assert_eq!(shared_model_headroom(32 * GB, Some(2 * GB)), 0);
    assert_eq!(shared_model_headroom(32 * GB, Some(5 * GB / 2)), 128 << 20);
    assert_eq!(
        shared_model_headroom(32 * GB, Some(7 * GB)),
        IDLE_CPU_VIEW_BUDGET
    );
}

#[cfg(test)]
#[test]
fn idle_views_stay_only_while_a_quarter_of_the_memory_is_free() {
    const GB: u64 = 1 << 30;
    assert_eq!(roomy_view_budget(30 * GB, Some(15 * GB)) as u64, 5 * GB);
    assert_eq!(roomy_view_budget(30 * GB, Some(7 * GB)), 0);
    assert_eq!(roomy_view_budget(30 * GB, None), 0);
    assert_eq!(roomy_view_budget(0, Some(GB)), 0);
}

#[cfg(test)]
#[test]
fn resident_budget_retires_only_unusable_primary_pick_indices() {
    use super::pick::interaction_index::InteractionIndex;

    let mut scene = Scene::new();
    let wires = Arc::new(vec![WireModel::solid(
        "1".into(),
        vec![[0., 0., 0.], [1., 0., 0.]],
        [1.; 4],
        false,
    )]);
    let index = Arc::new(InteractionIndex::build(&wires));
    let epoch = scene.epochs.geometry_epoch;
    scene.cache_interaction_index(epoch, Arc::clone(&wires), Arc::clone(&index));
    assert!(index.estimated_bytes() > 0);
    assert_eq!(scene.current_pick_index_bytes(), index.estimated_bytes());
    assert!(Arc::ptr_eq(
        &scene.cached_interaction_index(&wires).unwrap(),
        &index
    ));

    scene.epochs.geometry_epoch += 1;
    assert_eq!(scene.current_pick_index_bytes(), 0);
    assert!(scene.caches.interaction_index_cache.borrow().is_empty());
    let base = scene.caches.interaction_base_index_cache.borrow();
    assert!(Arc::ptr_eq(&base.as_ref().unwrap().2, &index));
    drop(base);

    scene.cache_interaction_index(scene.epochs.geometry_epoch, wires, index);
    assert_eq!(scene.current_pick_index_bytes(), 0);
    assert!(scene.caches.interaction_index_cache.borrow().is_empty());
}

impl Scene {
    fn interaction_cache_bytes(&self) -> usize {
        let primary = self.caches.interaction_index_cache.borrow();
        let base = self.caches.interaction_base_index_cache.borrow();
        let overlay = self.caches.interaction_overlay_index_cache.borrow();
        let mut seen = HashSet::default();
        let shared: usize = primary.iter().map(|(_, _, _, index)| index)
            .chain(base.iter().map(|(_, _, index)| index))
            .chain(overlay.iter().map(|cache| &cache.index))
            .filter(|index| seen.insert(Arc::as_ptr(index)))
            .map(|index| index.estimated_bytes())
            .sum();
        shared + self.caches.interaction_handle_index_cache.borrow().iter()
            .map(|(_, _, index)| index.estimated_bytes())
            .sum::<usize>()
    }

    fn gathered_text_bytes(&self) -> usize {
        let cache = self.memos.sdf_text_cache.borrow();
        let last = self.tessellation.last_sdf_text.borrow();
        let mut seen = HashSet::default();
        cache.values().chain(last.values().map(|(_, _, set)| set))
            .map(|set| set.bytes_once(&mut |chunk| seen.insert(chunk)))
            .sum()
    }

    fn wire_cache_bytes(&self) -> usize {
        let t = &self.tessellation;
        let resident: usize = t.resident_wire_sets.borrow().values().map(|set| {
            set.bytes() + set.layout.as_ref().map_or(0, |layout| {
                layout.order.capacity() * std::mem::size_of::<Handle>()
                    + layout.grip_bounds.capacity() * std::mem::size_of::<[f32; 4]>()
                    + layout.ranges.heap_bytes()
                    + layout.vacant.heap_bytes()
            })
        }).sum();
        resident
            + t.model_view_wires.borrow().as_ref().map_or(0, |view| view.bytes)
            + t.off_plan_wires.borrow().iter().map(|kept| kept.bytes).sum::<usize>()
            + self.hidden_cloud_wire_bytes()
    }

    /// Conservative byte estimate for the retained sets that drive eviction.
    pub fn retained_view_bytes(&self) -> usize {
        let t = &self.tessellation;
        let resident = t.resident_tess_memo.borrow();
        let culled = t.tess_memo.borrow();
        let parked = t.parked_resident_memo.borrow();
        let memo_tables = [&*resident, &*culled].into_iter()
            .chain(parked.iter().map(|memo| &memo.memo));
        let memo_bytes = memo_tables.map(|table| {
            table.heap_bytes()
                + table.values().map(|run| match run {
                    MemoRun::Owned(wires) => Self::resident_wire_bytes(wires),
                    _ => 0,
                }).sum::<usize>()
        }).sum::<usize>();
        self.wire_cache_bytes() + self.interaction_cache_bytes() + self.gathered_text_bytes() + memo_bytes
    }

    /// [`Self::retained_view_bytes`] with each wire geometry counted once.
    /// Sets that draw the same object alike hold one geometry: the plain
    /// lines of a reference beside its walked linetypes, in the shared base
    /// and in every viewport's set (`share_plain_geometry`). It walks every
    /// retained wire, so it is asked only once the plain sum is over budget.
    pub fn retained_view_bytes_shared_once(&self) -> usize {
        self.counted_view_bytes(false)
    }

    /// What a layout switch can give up: [`Self::retained_view_bytes_shared_once`]
    /// less the model every view of the drawing draws ([`Self::is_model_base`])
    /// and the memo that reads its runs from it. A set beside the base pays
    /// only for the geometry it does not share with it.
    pub fn idle_view_bytes_beside_model(&self) -> usize {
        self.counted_view_bytes(true)
    }

    /// A set of the model drawn whole: the Model tab's, and the base every
    /// viewport draws its model from. Every view of the drawing uses it, so
    /// it is never idle while the drawing is the one shown.
    fn is_model_base(set: &ResidentWireSet, model: Handle) -> bool {
        set.unfiltered && set.block == model
    }

    /// Whether the resident memo reads its runs from a set of the model base.
    fn memo_rides_on_model_base(&self, model: Handle) -> bool {
        let t = &self.tessellation;
        let backing = t.resident_memo_backing.borrow();
        let set = backing.set.as_ptr();
        backing.set.strong_count() > 0
            && t.resident_wire_sets
                .borrow()
                .values()
                .any(|candidate| Self::is_model_base(candidate, model) && std::ptr::eq(Arc::as_ptr(&candidate.wires), set))
    }

    fn counted_view_bytes(&self, beside_model: bool) -> usize {
        let t = &self.tessellation;
        let model = self.model_space_block_handle();
        let kept = |set: &ResidentWireSet| beside_model && Self::is_model_base(set, model);
        let sets = t.resident_wire_sets.borrow();
        let keep_memo = beside_model && self.memo_rides_on_model_base(model);
        let resident = t.resident_tess_memo.borrow();
        let culled = t.tess_memo.borrow();
        let parked = t.parked_resident_memo.borrow();
        let tables = || {
            (!keep_memo)
                .then_some(&*resident)
                .into_iter()
                .chain([&*culled])
                .chain(parked.iter().map(|memo| &memo.memo))
        };
        let sources = || {
            sets.values().map(|set| (kept(set), &set.wires)).chain(
                tables().flat_map(|table| table.values()).filter_map(|run| match run {
                    MemoRun::Owned(wires) => Some((false, wires)),
                    _ => None,
                }),
            )
        };
        let charge = || {
            let mut seen: HashSet<usize> = HashSet::default();
            for (_, wires) in sources().filter(|(base, _)| *base) {
                seen.extend(wires.iter().map(|wire| Arc::as_ptr(&wire.geom) as usize));
            }
            sources()
                .filter(|(base, _)| !base)
                .flat_map(|(_, wires)| wires.iter())
                .map(|wire| {
                    let bytes = wire.estimated_resident_bytes();
                    if seen.insert(Arc::as_ptr(&wire.geom) as usize) {
                        bytes
                    } else {
                        bytes.saturating_sub(wire.geom.estimated_bytes())
                    }
                })
                .sum::<usize>()
        };
        let mut bytes = if beside_model {
            IdleWireCharge::get(&mut t.idle_wire_charge.borrow_mut(), sources, charge)
        } else {
            charge()
        };
        // These can change independently of the wires, including while a
        // background pick index finishes. Always measure them afresh.
        for set in sets.values().filter(|set| !kept(set)) {
            bytes += set.points.heap_bytes()
                + set.layout.as_ref().map_or(0, |layout| {
                    layout.order.capacity() * std::mem::size_of::<Handle>()
                        + layout.grip_bounds.capacity() * std::mem::size_of::<[f32; 4]>()
                        + layout.ranges.heap_bytes()
                        + layout.vacant.heap_bytes()
                });
        }
        bytes += tables().map(|table| table.heap_bytes()).sum::<usize>();
        bytes += t.model_view_wires.borrow().as_ref().map_or(0, |view| view.bytes);
        bytes += t.off_plan_wires.borrow().iter().map(|kept| kept.bytes).sum::<usize>();
        bytes += self.hidden_cloud_wire_bytes();
        bytes + self.interaction_cache_bytes() + self.gathered_text_bytes()
    }

    /// Two views can need different colours, annotation or clipping for
    /// the same insert. Match within the owning entity and share only
    /// identical geometry. Each view keeps its own headers and draw order.
    fn share_model_geometry(
        wires: &mut [WireModel],
        layout: &ResidentWireLayout,
        other: &ResidentWireSet,
    ) {
        let Some(previous) = &other.layout else {
            return;
        };
        for (handle, &(start, len)) in layout.ranges.iter() {
            let Some(&(old, count)) = previous.ranges.get(&handle) else {
                continue;
            };
            let current = &mut wires[start as usize..(start + len) as usize];
            let prior = &other.wires[old as usize..(old + count) as usize];
            for (wire, held) in current.iter_mut().zip(prior) {
                if !Arc::ptr_eq(&wire.geom, &held.geom) && wire.geom.same_geometry(&held.geom) {
                    wire.geom = Arc::clone(&held.geom);
                }
            }
        }
    }

    /// Give the plain wires of `wires`, a fresh tessellation of `handle`, the
    /// geometry its last tessellation holds where they come out the same. Only
    /// an object with walked complex linetypes ([`WireModel::follows_scale`]):
    /// each viewport's set tessellates it again for its own scale, and its
    /// plain wires are the same at every scale.
    pub(super) fn share_plain_geometry(&self, handle: Handle, wires: &mut [WireModel]) {
        if !wires.iter().any(WireModel::follows_scale) {
            return;
        }
        let mut held = self.tessellation.walk_plain_geoms.borrow_mut();
        let previous = held.get(&handle);
        let mut geoms = Vec::new();
        for (index, wire) in wires.iter_mut().filter(|wire| !wire.follows_scale()).enumerate() {
            if let Some(old) = previous.and_then(|previous| previous.get(index)?.upgrade()) {
                if !Arc::ptr_eq(&old, &wire.geom) && old.same_geometry(&wire.geom) {
                    wire.geom = old;
                }
            }
            geoms.push(Arc::downgrade(&wire.geom));
        }
        // A viewport that freezes one of the object's layers draws fewer of
        // its wires, out of step with the others: it keeps what it made, and
        // the geometry held stays the one the other sets line up with.
        if previous.is_none_or(|previous| previous.len() == geoms.len()) {
            held.insert(handle, geoms);
        }
    }

    /// Discard disposable view copies without changing geometry and layout
    /// epochs, selection, the active operation, or the document.
    pub fn discard_idle_view_caches(&mut self) {
        self.discard_view_caches(false);
    }

    /// [`Self::discard_idle_view_caches`] for a layout switch: the model every
    /// view of the drawing draws stays ([`Self::is_model_base`]), with the
    /// memo that reads its runs from it and the fills found walking it. The
    /// next sheet shows that model too; dropping it had every switch on a
    /// large drawing tessellate the model and walk its fills again.
    pub fn discard_views_beside_model(&mut self) {
        self.discard_view_caches(true);
    }

    fn discard_interaction_indices(&mut self) {
        self.tessellation.interaction_index_pending_key.set(None);
        self.tessellation
            .interaction_overlay_changes
            .get_mut()
            .take();
        let c = &mut *self.caches;
        *c.interaction_index_cache.get_mut() = Vec::new();
        c.interaction_base_index_cache.get_mut().take();
        c.interaction_overlay_index_cache.get_mut().take();
        c.interaction_handle_index_cache.get_mut().clear();
    }

    fn discard_view_caches(&mut self, keep_model: bool) {
        self.caches.model_layer_restore.get_mut().take();
        let model = self.model_space_block_handle();
        let keep_memo = keep_model && self.memo_rides_on_model_base(model);
        let t = &mut *self.tessellation;
        for (key, set) in std::mem::take(t.resident_wire_sets.get_mut()) {
            if keep_model && Self::is_model_base(&set, model) {
                t.resident_wire_sets.get_mut().insert(key, set);
            } else {
                reaper::retire_wires(set);
            }
        }
        if !keep_model {
            t.walk_plain_geoms.get_mut().clear();
        }
        // What the viewports drew goes with their sets: their walks and the
        // overlays holding them stayed in memory on the Model tab (#5862).
        t.walks_ahead.get_mut().clear();
        t.viewport_sets.get_mut().clear();
        if !keep_memo {
            *t.resident_tess_memo.get_mut() = Default::default();
            *t.resident_memo_backing.get_mut() = MemoBacking::default();
        }
        t.parked_resident_memo.get_mut().take();
        *t.tess_memo.get_mut() = Default::default();
        t.model_view_wires.get_mut().take();
        t.off_plan_wires.get_mut().clear();
        t.layer_pick_source.get_mut().take();
        t.wire_cache.get_mut().take();
        t.last_sdf_text.get_mut().clear();
        self.discard_interaction_indices();

        let c = &mut *self.caches;
        c.overlay_cache.get_mut().clear();
        c.hidden_cloud_wires.get_mut().clear();
        c.interaction_mesh_cache.get_mut().take();
        c.insert_hatch_cache.get_mut().clear();
        if !keep_model || Self::low_memory_viewing() {
            c.hatch_sources.get_mut().take();
        }
        c.stub_expansion_cache.get_mut().take();
        c.viewport_frozen_member_cache.get_mut().clear();
        c.derived_points.get_mut().clear();
        c.frozen_hatch_cache.get_mut().clear();
        c.frozen_wipeout_cache.get_mut().clear();
        c.frozen_image_cache.get_mut().clear();
        c.frozen_mesh_cache.get_mut().clear();
        c.styled_wire_cache.get_mut().clear();
        c.styled_hatch_cache.get_mut().clear();
        c.styled_wire_fill_cache.get_mut().clear();
        self.memos.sdf_text_cache.get_mut().clear();
        if keep_model {
            self.memos.instanced_fills.get_mut().retain(|_, walk| walk.model);
        } else {
            self.memos.instanced_fills.get_mut().clear();
        }
    }

    pub(in crate::scene) fn record_view_memory(&self) {
        if !crate::perf::enabled() {
            return;
        }
        thread_local! {
            static LAST: std::cell::Cell<Option<iced::time::Instant>> = const { std::cell::Cell::new(None) };
        }
        let now = iced::time::Instant::now();
        if !LAST.with(|last| {
            if last.get().is_some_and(|time| now.duration_since(time).as_secs() < 2) {
                return false;
            }
            last.set(Some(now));
            true
        }) {
            return;
        }

        let entities = self.session.document.entities().count();
        let (rss, commit) = ocs_base::sysinfo::process_memory_bytes();
        let atlas = crate::scene::text::sdf_atlas::text_atlas()
            .try_lock().ok().map(|atlas| atlas.data().len());
        let text = self.gathered_text_bytes();
        let derived = self.model_derived_payload_bytes();
        crate::perf_record!("[perf] cpu-view-memory-json {}", serde_json::json!({
            "schema": 1,
            "layout": self.session.current_layout,
            "entities": entities,
            "entity_records_min_bytes": entities * std::mem::size_of::<EntityType>(),
            "resident_and_regional_wire_estimate_bytes": self.wire_cache_bytes(),
            "interaction_index_estimate_bytes": self.interaction_cache_bytes(),
            "gathered_text_estimate_bytes": text,
            "cpu_atlas_pixels_bytes": atlas,
            "derived_payload_estimate_bytes": derived,
            "retained_view_estimate_bytes": self.retained_view_bytes(),
            "process_rss_bytes": rss,
            "process_private_commit_bytes": commit,
        }));
    }

    pub fn has_regional_pick_source(&self) -> bool {
        Self::low_memory_viewing()
            && self.view_state.model_tiles.borrow().len() <= 1
            && self.tessellation.model_view_wires.borrow().is_some()
    }

    /// A pending idle pick can follow the next layer frame. Use the same
    /// region the draw actually built, without tessellating it again or
    /// keeping its wires alive after a later edit or camera change.
    pub fn request_layer_pick_source(&self) -> crate::scene::LayerPickReceiver {
        let (send, receive) = iced::futures::channel::oneshot::channel();
        self.tessellation
            .layer_pick_source
            .replace(Some((self.epochs.geometry_epoch, send)));
        receive
    }

    pub(super) fn take_layer_pick_source(&self) -> Option<crate::scene::LayerPickDelivery> {
        let (epoch, send) = self.tessellation.layer_pick_source.take()?;
        if send.is_canceled()
            || epoch != self.epochs.geometry_epoch
            || self.session.current_layout != "Model"
        {
            return None;
        }
        let views = self.tessellation.model_view_wires.borrow();
        let view = views.as_ref()?;
        if view.epoch != epoch {
            return None;
        }
        let wires = &view.wires;
        let (_, source) = self.interaction_index_build_key(wires, 1.0)?;
        self.mark_interaction_index_pending(epoch, source);
        Some(Box::new(std::sync::Mutex::new(Some((
            send,
            Arc::downgrade(wires),
        )))))
    }

    /// Whether `wires` is a set made for the view shown, a part of the model
    /// or the model seen from the side: not the resident set, nor a base for
    /// the views that share it.
    pub(super) fn is_bounded_model_source(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        self.tessellation.model_view_wires
            .borrow()
            .as_ref()
            .is_some_and(|view| Arc::ptr_eq(wires, &view.wires))
            || self.is_off_plan_set(wires)
    }

    pub(super) fn bounded_model_wires(
        &self,
        camera: &Camera,
        aspect: f32,
    ) -> Option<Arc<Vec<WireModel>>> {
        if !Self::low_memory_viewing() {
            return None;
        }
        let block = self.model_space_block_handle();
        if self.session.current_layout != "Model"
            || self.block_edit.block_edit_block.is_some()
            || self.view_state.model_tiles.borrow().len() > 1
            || camera.projection != view::camera::Projection::Orthographic
            || (camera.rotation * glam::Vec3::Z).truncate().length_squared() > 1e-12
            || !aspect.is_finite()
            || aspect <= 0.0
            || self.active_live_section(block).is_some()
        {
            self.tessellation.model_view_wires.borrow_mut().take();
            self.tessellation.tess_memo.borrow_mut().clear();
            return None;
        }
        let half_h = camera.ortho_size();
        let right = (camera.rotation * glam::Vec3::X).abs();
        let up = (camera.rotation * glam::Vec3::Y).abs();
        let half = (right * (half_h * aspect) + up * half_h).as_dvec3();
        if !camera.target.is_finite() || !half.is_finite() || half.x <= 0.0 || half.y <= 0.0 {
            return None;
        }
        let bounds = |margin: f64| {
            let min = camera.target - half * margin;
            let max = camera.target + half * margin;
            [
                (min.x as f32).next_down(),
                (min.y as f32).next_down(),
                (max.x as f32).next_up(),
                (max.y as f32).next_up(),
            ]
        };
        let visible = bounds(1.0);
        let atlas = crate::scene::text::sdf_atlas::generation();
        if let Some(view) = self.tessellation.model_view_wires.borrow().as_ref() {
            let b = view.bounds;
            if view.epoch == self.epochs.geometry_epoch
                && view.atlas == atlas
                && b[0] <= visible[0]
                && b[1] <= visible[1]
                && b[2] >= visible[2]
                && b[3] >= visible[3]
            {
                self.tessellation.last_model_wire_gen.set(view.gen);
                return Some(Arc::clone(&view.wires));
            }
        }
        let bounds = bounds(1.5);
        if !bounds.iter().all(|v| v.is_finite()) {
            return None;
        }
        let scale = crate::scene::annotative::scale_handle_by_name(
            &self.session.document,
            &self.session.document.header.current_annotation_scale,
        );
        let build = || {
            self.wires_for_block_culled(
                block,
                Some(bounds),
                None,
                None,
                None,
                scale,
                self.annotation_all_visible(),
                None,
                None,
            )
        };
        let mut wires = build();
        let mut baked_atlas = atlas;
        for _ in 0..3 {
            let current = crate::scene::text::sdf_atlas::generation();
            if baked_atlas == current {
                break;
            }
            self.caches.block_defn_cache.borrow_mut().clear();
            baked_atlas = current;
            // Assigning the new result would keep the old vector alive while
            // building it. An atlas change already made that vector stale.
            drop(wires);
            wires = build();
        }
        self.apply_refedit_fade(&mut wires, self.view_state.bg_color);
        wires.iter_mut().for_each(WireModel::compact_resident_geometry);
        WireModel::pack_resident_points(&mut wires);
        let wires = Arc::new(wires);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        *self.tessellation.model_view_wires.borrow_mut() = Some(ModelViewWires {
            epoch: self.epochs.geometry_epoch,
            atlas: baked_atlas,
            bounds,
            gen,
            bytes: Self::resident_wire_bytes(&wires),
            wires: Arc::clone(&wires),
        });
        Some(wires)
    }

    /// Unified static-hold wire builder — the ONE tessellation path every
    /// space renders through (Model tiles, BEDIT, the paper sheet block, and
    /// paper content viewports): the FULL, un-culled, LOD-free set of `block`,
    /// held resident per `(block, ambient bg, anno, frozen)` key and rebuilt
    /// only when `geometry_epoch` changes. Mints a stable
    /// [`WIRE_CONTENT_GEN`] id per build (relayed via `last_model_wire_gen`)
    /// so the GPU upload gate and `render_signature` skip unchanged content.
    /// Whether the per-viewport annotation scale changes wire output at all
    /// Cached per geometry epoch; the scan short-circuits on the first
    /// annotative entity. PSLTSCALE no longer participates because dash scaling
    /// is applied in the wire shader from the viewport uniform.
    pub fn annotation_affects_wires(&self) -> bool {
        // What plugins show with plain objects can follow the scale too (#6054).
        if self.session.visibility.attached_graphics.follows_scale() {
            return true;
        }
        if let Some((epoch, v)) = self.memos.annotation_affects_wires.get() {
            if epoch == self.epochs.geometry_epoch {
                return v;
            }
            // Skip the whole-document annotative scan when nothing annotative
            // changed since (PSLTSCALE toggles route through a full delta, which
            // fails this check and forces the recompute below).
            if self.category_unchanged_since(epoch, CACHE_CATEGORY_ANNOTATIVE, |h, _| {
                self.session.document
                    .get_entity(h)
                    .map(|e| crate::scene::annotative::is_annotative(&self.session.document, e))
                    .unwrap_or(false)
            }) {
                self.memos.annotation_affects_wires
                    .set(Some((self.epochs.geometry_epoch, v)));
                return v;
            }
        }
        let t_scan = crate::perf::enabled().then(iced::time::Instant::now);
        let v = self
            .session.document
            .entities()
            .any(|e| crate::scene::annotative::is_annotative(&self.session.document, e));
        if let Some(t) = t_scan {
            crate::perf_record!(
                "[perf] anno-scan {:.1}ms entities={} result={}",
                t.elapsed().as_secs_f64() * 1000.0,
                self.session.document.entity_count(),
                v
            );
        }
        self.memos.annotation_affects_wires
            .set(Some((self.epochs.geometry_epoch, v)));
        v
    }

    /// Whether `wires` is one of the resident sets themselves, which only the
    /// scene may hold (see [`Self::try_resident_patch`]), and not a copy made
    /// from one.
    pub(in crate::scene) fn is_resident_wire_set(&self, wires: &Arc<Vec<WireModel>>) -> bool {
        self.tessellation.resident_wire_sets
            .borrow()
            .values()
            .any(|set| Arc::ptr_eq(&set.wires, wires))
    }

    pub fn resident_wires_for(&self, spec: &ViewSpec) -> WireSet {
        let spec = &self.wire_view_spec(spec);
        let ViewSpec {
            block,
            bg,
            anno_override: anno_scale_override,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen: frozen_layers,
            style_viewport,
        } = *spec;
        if self.constraint_shading_active() && self.block_edit.block_edit_block == Some(block) {
            let _ = self.block_constraint_report(block);
        }
        let key = self.resident_wire_key(spec);
        {
            let sets = self.tessellation.resident_wire_sets.borrow();
            if let Some(set) = sets.get(&key) {
                if set.epoch == self.epochs.geometry_epoch {
                    set.used.set(resident_touch());
                    self.tessellation.last_model_wire_gen.set(set.gen);
                    return set.view();
                }
            }
        }
        // A viewport-mask edit is represented by its own key (or filtered
        // after assembly). A set under this same key still has the same runs.
        {
            let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
            if let Some(set) = sets.get_mut(&key) {
                if self.view_masks_only_since(set.epoch) {
                    set.epoch = self.epochs.geometry_epoch;
                    set.used.set(resident_touch());
                    self.tessellation.last_model_wire_gen.set(set.gen);
                    return set.view();
                }
            }
        }
        // Incremental: bring the cached set up to date by replaying just the
        // changed entities into it, instead of re-cloning + re-sorting the whole
        // set. Falls back to the full build below when it can't (no cache entry,
        // journal un-replayable, or a structural assumption violated).
        // A live section changes the displayed wires of every intersected
        // solid, even when the delta journal contains only the section entity.
        // Rebuild the resident set in that case so an incremental patch cannot
        // retain the source solid's uncut edge cache.
        if self.active_live_section(block).is_none()
            && !self.constraint_shading_active()
            && resident_patch_enabled()
        {
            let t_patch = crate::perf::enabled().then(iced::time::Instant::now);
            let derived = self.seed_from_family(key, spec);
            let patched = self.try_resident_patch(key, spec, derived);
            if let Some(t) = t_patch {
                crate::perf_record!(
                    "[perf] resident-patch-attempt {:.1}ms hit={}",
                    t.elapsed().as_secs_f64() * 1000.0,
                    patched.is_some()
                );
            }
            if let Some(arc) = patched {
                return arc;
            }
        }
        // Build once: full tessellation, no cull, no zoom LOD — the resident
        // set is zoom-independent (GPU analytical circles/arcs/ellipses).
        let t_tess = iced::time::Instant::now();
        let mut atlas_gen = crate::scene::text::sdf_atlas::generation();
        self.tessellation.building_resident_set.set(true);
        let mut points = PointTable::default();
        let pack = self.packs_points_of(block);
        let mut wires = self.block_wires_and_points(
            block,
            None,
            None,
            frozen_layers,
            anno_scale_override,
            annotation_scale_handle,
            all_visible,
            style_viewport,
            None,
            pack.then_some(&mut points),
        );
        // Baking a drawing's glyphs for the first time can grow the SDF atlas
        // part-way through this pass (a CJK sheet set bakes thousands of
        // tiles). Text tessellated before the growth carries UVs that now
        // address the wrong tiles — visible as scrambled glyphs — and this
        // set is cached by geometry epoch, so nothing would ever re-lay it
        // out. The memo guard already folds the generation in, so rebuilding
        // once the atlas has settled re-tessellates only the stale text.
        for _ in 0..3 {
            let now = crate::scene::text::sdf_atlas::generation();
            if now == atlas_gen {
                break;
            }
            atlas_gen = now;
            // Block definitions tessellated earlier in this pass hold the
            // stale quads too, and their cache is keyed by block epoch (which
            // has not moved), so drop them or the rebuild would reuse them.
            self.caches.block_defn_cache.borrow_mut().clear();
            // The pass just built backs the memo meanwhile, so only its text
            // (dropped as stale) is tessellated again, not the drawing.
            let previous = Arc::new(std::mem::take(&mut wires));
            if self.uses_resident_memo(block, frozen_layers, style_viewport) && self.resident_runs_match_memo(block)
            {
                if let Some(layout) = Self::resident_wire_layout(&previous) {
                    self.bind_memo_to_set(&previous, &layout.ranges);
                }
            }
            wires = self.block_wires_and_points(
                block,
                None,
                None,
                frozen_layers,
                anno_scale_override,
                annotation_scale_handle,
                all_visible,
                style_viewport,
                None,
                pack.then_some(&mut points),
            );
        }
        self.tessellation.building_resident_set.set(false);
        // Trim only after all block expansions for this snapshot are finished.
        // Evicting during tessellation splits repeated inserts into separate
        // GPU definitions, increasing both CPU wires and upload allocations.
        for (_, cache) in self.caches.block_defn_cache.borrow().values() {
            cache.trim_completed_prototypes();
        }
        let perf = crate::perf::enabled();
        let t_fade = perf.then(iced::time::Instant::now);
        self.apply_refedit_fade(&mut wires, bg);
        wires.iter_mut().for_each(WireModel::compact_resident_geometry);
        let fade_ms = crate::perf::elapsed_ms(t_fade);
        let t_layout = perf.then(iced::time::Instant::now);
        // Before packing: a geometry another set already holds is shared as it
        // is, and packing leaves a shared geometry alone.
        let layout = Self::resident_wire_layout(&wires);
        if let Some(layout) = &layout {
            if block == self.model_space_block_handle()
                && self.tessellation.base_exclude.borrow().is_none()
            {
                let sets = self.tessellation.resident_wire_sets.borrow();
                if let Some(other) = sets
                    .iter()
                    .filter(|(k, set)| {
                        **k != key && Self::is_model_base(set, block) && set.layout.is_some()
                    })
                    .map(|(_, set)| set)
                    .max_by_key(|set| set.used.get())
                {
                    Self::share_model_geometry(&mut wires, layout, other);
                }
            }
            for (handle, &(start, len)) in layout.ranges.iter() {
                let run = &mut wires[start as usize..(start + len) as usize];
                if run.iter().any(WireModel::follows_scale) {
                    self.share_plain_geometry(handle, run);
                }
            }
        }
        WireModel::pack_resident_points(&mut wires);
        if perf {
            crate::perf_record!(
                "[perf] resident-post fade={:.1}ms layout={:.1}ms wires={}",
                fade_ms,
                crate::perf::elapsed_ms(t_layout),
                wires.len(),
            );
        }
        self.tessellation.last_tess_ms
            .set(t_tess.elapsed().as_secs_f32() * 1000.0);
        self.tessellation.last_tess_wires.set(wires.len());
        self.tessellation.resident_full_builds
            .set(self.tessellation.resident_full_builds.get() + 1);
        let arc = Arc::new(wires);
        let points = Arc::new(points);
        // The memo keeps one copy of what this set holds; read before the
        // previous set is evicted below, which may hold runs it still needs.
        let t_memo = perf.then(iced::time::Instant::now);
        if self.uses_resident_memo(block, frozen_layers, style_viewport) {
            match &layout {
                Some(layout) if self.resident_runs_match_memo(block) => {
                    self.bind_memo_to_set(&arc, &layout.ranges);
                }
                _ => self.detach_memo_backing(),
            }
        }
        if let Some(t) = t_memo {
            crate::perf_record!(
                "[perf] memo-bind {:.1}ms wires={}",
                t.elapsed().as_secs_f64() * 1000.0,
                arc.len()
            );
        }
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        // A full rebuild of the Model set — the GPU arena must rebuild too, not
        // apply a stale patch, so drop this set's pending handoff. Only this
        // viewport's: another viewport's set is a separate chain with its own
        // generations, and clearing it here is what left every viewport
        // patchless on a two-viewport layout.
        if block == self.model_space_block_handle() {
            self.tessellation.model_wire_gpu_patch
                .borrow_mut()
                .remove(&style_viewport);
        }
        // Every content viewport of the shown layout holds a set of its own;
        // a cap below their count cleared them all each frame and rebuilt
        // every viewport's wires on every redraw (#1769).
        let shown = if self.session.current_layout == "Model" {
            0
        } else {
            self.paper_viewport_handles().2.len()
        }
        .max(self.tessellation.transient_prune_floor.get());
        let cur_epoch = self.epochs.geometry_epoch;
        // A viewport without layer overrides draws the model like any
        // other: its set measures the model's extents as well.
        let unfiltered = frozen_layers.is_none_or(|layers| layers.is_empty())
            && self.viewport_style_key(style_viewport) == 0
            && self.render_space_layer_walk(block, style_viewport).is_none()
            && self.tessellation.base_exclude.borrow().is_none();
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        let evicted = sets.insert(
            key,
            ResidentWireSet {
                estimated_bytes: Self::resident_wire_bytes(&arc),
                epoch: cur_epoch,
                gen,
                used: std::cell::Cell::new(resident_touch()),
                wires: Arc::clone(&arc),
                points: Arc::clone(&points),
                layout,
                block,
                unfiltered,
                family: self.resident_wire_family(spec),
                annotation: self.annotation_context(spec),
            },
        );
        self.prune_resident_wire_sets(&mut sets, shown);
        // Tearing down the previous set walks every wire's String, layer Arc
        // and point Vec (~39 ms for 200k wires); drop it off the rebuild path.
        if let Some(evicted) = evicted {
            reaper::retire_wires(evicted);
        }
        WireSet::new(arc, points)
    }

    pub fn low_memory_viewing() -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::config::low_memory_viewing()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    pub fn resident_wire_bytes(wires: &[WireModel]) -> usize {
        wires.iter().map(WireModel::estimated_resident_bytes).sum()
    }

    pub(super) fn derived_cpu_budget(&self) -> usize {
        if Self::low_memory_viewing() {
            return 128 << 20;
        }
        // A twelfth of the machine, never under 512 MB. A flat 512 MB evicted
        // the Model set of a 500k-entity drawing on every switch to a layout,
        // so coming back re-tessellated the whole model.
        let total = ocs_base::sysinfo::system_info().ram_total;
        usize::try_from(total / 12).unwrap_or(usize::MAX).max(512 << 20)
    }

    /// [`roomy_view_budget`] of this machine now. It asks the system, so only
    /// once a fixed budget is exceeded.
    fn roomy_budget() -> usize {
        if Self::low_memory_viewing() {
            return 0;
        }
        roomy_view_budget(
            ocs_base::sysinfo::system_info().ram_total,
            ocs_base::sysinfo::available_memory(),
        )
    }

    /// Trim what the view being left holds beside the model on a layout switch.
    pub(super) fn prune_idle_views(&mut self) {
        // The plain sum first: counting shared geometry once walks every
        // retained wire, which only a sheet past the budget pays. The
        // model every view draws is not idle: the next layout shows it.
        // The resident sizes alone may already answer this. Counting
        // every owned memo run again would defeat the shared-wire shortcut.
        if self.wire_cache_bytes() <= IDLE_CPU_VIEW_BUDGET
            && self.retained_view_bytes() <= IDLE_CPU_VIEW_BUDGET
        {
            return;
        }
        let idle = self.idle_view_bytes_beside_model();
        if idle > IDLE_CPU_VIEW_BUDGET {
            self.trim_idle_views(idle, IDLE_CPU_VIEW_BUDGET.max(Self::roomy_budget()));
        }
    }

    pub(super) fn trim_idle_views(&mut self, idle: usize, budget: usize) {
        if idle <= budget {
            return;
        }
        // A pick index can exceed the idle budget by itself. Retiring it
        // already pays that bill when the other caches fit. Discarding the
        // sheet too rebuilt frozen hatches, wipeouts and meshes every time
        // the index finished building between switches.
        if !Self::low_memory_viewing()
            && idle.saturating_sub(self.interaction_cache_bytes()) <= budget
        {
            self.discard_interaction_indices();
        } else {
            self.discard_views_beside_model();
        }
    }

    pub(super) fn optional_interaction_cache_budget(&self) -> usize {
        let wire_bytes: usize = self.tessellation
            .resident_wire_sets
            .borrow()
            .values()
            .map(|set| set.estimated_bytes)
            .sum();
        self.derived_cpu_budget()
            .saturating_sub(self.model_derived_payload_bytes())
            .saturating_sub(wire_bytes)
    }

    /// Account for resident derived payloads that also serve non-wire passes.
    /// Shared backing buffers are counted once within each category.
    fn model_derived_payload_bytes(&self) -> usize {
        fn charge<T>(seen: &mut HashSet<usize>, items: &Vec<T>) -> usize {
            if items.capacity() == 0 || !seen.insert(items.as_ptr() as usize) {
                return 0;
            }
            items.capacity().saturating_mul(std::mem::size_of::<T>())
        }

        let mut seen = HashSet::default();
        let mut bytes = 0usize;
        for model in self.models.images.values() {
            bytes += charge(&mut seen, &model.pixels);
            bytes += charge(&mut seen, &model.verts);
        }
        for model in self.models.hatches.values() {
            bytes += charge(&mut seen, &model.boundary);
            if let Some(points) = &model.boundary_wcs {
                bytes += charge(&mut seen, points);
            }
            if let Some(points) = &model.fill_plane_boundary {
                bytes += charge(&mut seen, points);
            }
        }
        for model in self.models.meshes.values().chain(self.models.block_meshes.values()) {
            for lod in model.geometry_lods() {
                bytes += charge(&mut seen, &lod.verts);
                bytes += charge(&mut seen, &lod.verts_low);
                bytes += charge(&mut seen, &lod.normals);
                bytes += charge(&mut seen, &lod.indices);
                bytes += charge(&mut seen, &lod.triangle_colors);
                bytes += charge(&mut seen, &lod.triangle_material_handles);
            }
            bytes += charge(&mut seen, &model.edge_verts);
            bytes += charge(&mut seen, &model.edge_verts_low);
            for lod in model.display_lods.iter() {
                bytes += charge(&mut seen, &lod.indices);
            }
        }
        let text = self.memos.sdf_text_cache.borrow();
        for set in text.values() {
            bytes += set.bytes_once(&mut |chunk| seen.insert(chunk));
        }
        let regional = self.tessellation.model_view_wires.borrow();
        if let Some(view) = regional.as_ref() {
            bytes += view.bytes;
        }
        bytes + reaper::pending_wire_bytes()
    }

    // The usual sum of estimates is an upper bound. Only when that would
    // evict a view, count the geometry the sets actually hold in common.
    pub(super) fn shared_wire_bytes(sets: &HashMap<u64, ResidentWireSet>, needed: usize) -> usize {
        let mut seen = HashSet::default();
        let mut saved = 0usize;
        for set in sets.values() {
            for wire in set.wires.iter() {
                if Arc::strong_count(&wire.geom) > 1
                    && !seen.insert(Arc::as_ptr(&wire.geom) as usize)
                {
                    saved += wire.geom.estimated_bytes();
                    if saved >= needed {
                        return saved;
                    }
                }
            }
        }
        saved
    }

    // Use the same lifetime as cached_interaction_index. A background
    // pick can finish just before an edit (such as adding a viewport).
    // Waiting for the next pick to retire it can evict the entire Model
    // set first. The overlay's independent base is left intact.
    fn current_pick_index_bytes(&self) -> usize {
        let mut cache = self.caches.interaction_index_cache.borrow_mut();
        cache.retain(|(epoch, _, source, _)| {
            *epoch == self.epochs.geometry_epoch && source.strong_count() > 0
        });
        cache
            .iter()
            .map(|(_, _, _, index)| index.estimated_bytes())
            .sum()
    }

    /// Idle sets are bounded by bytes as well as count. Keep the visible
    /// layout and its content viewports even when one drawing exceeds budget.
    pub fn prune_resident_wire_sets(&self, sets: &mut HashMap<u64, ResidentWireSet>, shown: usize) {
        let floor = self.tessellation.geometry_journal_floor.get();
        let cap = shown.max(4) + 2;
        // The shared base (the model without what the annotation scale
        // reaches) is drawn beside the shown sets on every frame. Left out of
        // the count, a drawing over budget evicted the Model set to keep the
        // base and the base to keep the Model set, and every redraw rebuilt
        // both (#4605).
        let base_in_use = self
            .tessellation
            .base_reached
            .borrow()
            .as_ref()
            .is_some_and(|(index, _, reached)| {
                !reached.is_empty()
                    || index.upgrade().is_some_and(|index| index.annotation_wires.render_count() > 0)
            });
        let protected = shown + 1 + usize::from(base_in_use);
        // A single active Model set is kept regardless of its estimate.
        // Skip the drawing-wide mesh, hatch and raster accounting on edits
        // when there are no idle sets to evict.
        if sets.len() <= protected
            && sets.len() <= cap
            && sets.values().all(|set| set.epoch >= floor)
        {
            return;
        }
        let mut bytes: usize = sets.values().map(ResidentWireSet::bytes).sum();
        let mut budget = self
            .derived_cpu_budget()
            .saturating_sub(self.model_derived_payload_bytes())
            .saturating_sub(self.current_pick_index_bytes());
        let mut headroom = 0;
        if bytes > budget && !Self::low_memory_viewing() {
            let total = ocs_base::sysinfo::system_info().ram_total;
            let available = ocs_base::sysinfo::available_memory();
            let roomy = roomy_view_budget(total, available);
            if roomy == 0 {
                headroom = shared_model_headroom(total, available);
            }
            budget = budget.max(roomy);
        }

        // Journal-compatible stale sets can be patched on the next use.
        while let Some((&key, _)) = sets
            .iter()
            .filter(|(_, set)| {
                set.epoch < floor || sets.len() > cap || (sets.len() > protected && bytes > budget)
            })
            .min_by_key(|(_, set)| (set.epoch >= floor, set.used.get()))
        {
            if budget > 0 && sets[&key].epoch >= floor && sets.len() <= cap && bytes > budget {
                let over = bytes - budget;
                let shared = Self::shared_wire_bytes(sets, over);
                // Charge the whole collection against one allowance, even
                // while a viewport holds both sides of a linetype scale
                // change. Never lend more than the bytes actually shared.
                let extra = if Self::is_model_base(&sets[&key], self.model_space_block_handle()) {
                    headroom.min(shared)
                } else {
                    0
                };
                crate::perf_record!(
                    "[perf] resident-budget bytes={bytes} budget={budget} shared_at_least={shared} extra={extra} sets={}",
                    sets.len()
                );
                if over.saturating_sub(shared) <= extra {
                    break;
                }
            }
            if let Some(evicted) = sets.remove(&key) {
                bytes = bytes.saturating_sub(evicted.bytes());
                let source = Arc::as_ptr(&evicted.wires) as usize;
                self.caches.interaction_index_cache.borrow_mut().retain(|(_, ptr, _, _)| *ptr != source);
                reaper::retire_wires(evicted);
            }
        }
    }

    /// The ratio complex linetypes are baked at, for the resident key: with
    /// the scale override normalized away, a model tile (CANNOSCALE under
    /// MSLTSCALE) and a viewport (1.0) could otherwise share one set.
    fn complex_lt_ratio_key(&self, anno_scale_override: Option<f32>) -> u64 {
        if !crate::catalog::linetypes::defines_complex_lt(&self.session.document) {
            return 0;
        }
        let anno = self.effective_anno(anno_scale_override);
        let ratio = crate::scene::convert::tess::complex_linetype_anno(
            &self.session.document,
            anno,
            self.viewport_lt_for(anno_scale_override).map(|lt| lt.factor),
        );
        (ratio.to_bits() as u64 | 1 << 40).wrapping_mul(0xD6E8_FEB8_6659_FD93)
    }

    pub fn resident_wire_key(&self, spec: &ViewSpec) -> u64 {
        self.resident_wire_key_of(spec, false)
    }

    /// The model without the objects the annotation scale reaches (annotative
    /// objects, complex linetypes, the references holding them), shared by
    /// the Model view and every viewport of every scale, with its content
    /// generation. Each view draws the rest from a small overlay. `None`
    /// when there is nothing to leave out, or no dependency index to say what.
    pub fn model_base_wires(
        &self,
        style_viewport: Option<Handle>,
    ) -> Option<(WireSet, u64, Arc<HashSet<Handle>>)> {
        // An edit of a reference or block member drops the index; the base
        // needs it, else every view builds an arena of its own set.
        if self.caches.dependency_index_cache.borrow().is_none() {
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            let index = Arc::new(self.rebuild_dependency_index());
            *self.caches.dependency_index_cache.borrow_mut() = Some(index);
            if let Some(started) = started {
                crate::perf_record!("[perf] base-index-rebuild {:.1}ms", started.elapsed().as_secs_f64() * 1000.0);
            }
        }
        let index = self.caches.dependency_index_cache.borrow().clone()?;
        let (locked, xrefs, fade_sig) = self.base_fade_sources();
        let (late, late_sig) = self.late_scale_objects(&index);
        let fade_sig = fade_sig ^ late_sig;
        let reached = {
            let mut cached = self.tessellation.base_reached.borrow_mut();
            match cached.as_ref() {
                Some((of, sig, reached)) if of.ptr_eq(&Arc::downgrade(&index)) && *sig == fade_sig => {
                    Arc::clone(reached)
                }
                _ => {
                    // Objects faded toward the background (locked layers,
                    // references) join the overlay, so the base holds no
                    // colour that depends on it and serves every background.
                    let mut faded: HashSet<Handle> = HashSet::default();
                    for name in &locked {
                        if let Some(target) = index.layers.get(name) {
                            faded.extend(target.renders());
                        }
                    }
                    for name in &xrefs {
                        if let Some(roots) = index.block_roots.get(name) {
                            faded.extend(roots.iter().copied());
                        }
                    }
                    // A reference reached only through walked complex
                    // linetypes stays: each view draws those walks again.
                    let mut reached: HashSet<Handle> = index.annotation_whole_wires.renders().collect();
                    reached.extend(faded.iter().copied());
                    reached.extend(late.iter().copied());
                    let mut signature = index.annotation_whole_wires.render_count() as u64 ^ 0xBA5E_5E70_0000_0000;
                    for handle in index.annotation_whole_wires.renders() {
                        signature ^= handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
                    }
                    self.tessellation.base_family_sig.set(signature);
                    self.tessellation.base_exclude_sig.set(signature ^ fade_sig.rotate_left(19));
                    {
                        let mut handles = self.tessellation.base_fade_handles.borrow_mut();
                        let previous = std::mem::take(&mut handles.1);
                        *handles = (previous, Arc::new(faded));
                    }
                    let reached = Arc::new(reached);
                    *cached = Some((Arc::downgrade(&index), fade_sig, Arc::clone(&reached)));
                    reached
                }
            }
        };
        // Walked complex linetypes are left out of what the base draws as
        // well (`view_arena_base`): a drawing reaching nothing else still
        // shares one base among its views.
        if reached.is_empty() && index.annotation_wires.render_count() == 0 {
            return None;
        }
        let previous = self.tessellation.base_exclude.replace(Some(Arc::clone(&reached)));
        let complex = self.tessellation.viewport_complex_lt.replace(None);
        // A large Model tile builds this base immediately after the complete
        // tile. Keep the same annotation context for both passes. Switching
        // to None here and back after REFEDIT evicts every INSERT from the
        // tessellation memo when the edit has invalidated the dependency index.
        let scale = if self.session.current_layout == "Model" {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        } else {
            None
        };
        let spec = self.view_spec(self.model_space_block_handle(), None, scale, None, style_viewport);
        let wires = self.resident_wires_for(&spec);
        let gen = self.tessellation.last_model_wire_gen.get();
        self.tessellation.viewport_complex_lt.set(complex);
        *self.tessellation.base_exclude.borrow_mut() = previous;
        Some((wires, gen, reached))
    }

    /// The objects the annotation scale reaches only since the dependency
    /// index was built (an annotative text just drawn, an object a plugin now
    /// shows graphics of the scale with), and their signature: left in the
    /// base, every view would draw them at the scale of the Model view.
    fn late_scale_objects(&self, index: &SceneDependencyIndex) -> (Arc<Vec<Handle>>, u64) {
        let dirty = self.caches.dependency_dirty.borrow();
        if dirty.is_empty() {
            return Default::default();
        }
        let stamp = (self.epochs.geometry_epoch, dirty.len());
        let mut cached = self.tessellation.base_late.borrow_mut();
        if cached.0 != stamp {
            let late: Vec<Handle> = dirty
                .iter()
                .copied()
                .filter(|handle| {
                    !index.annotation_whole_wires.renders_contain(handle)
                        && self.session.document.get_entity(*handle).is_some_and(|entity| {
                            crate::scene::annotative::is_annotative(&self.session.document, entity)
                                || self.scale_reaches_plain_object(entity)
                        })
                })
                .collect();
            let signature = late.iter().fold(0u64, |signature, handle| {
                signature ^ handle.value().wrapping_mul(0xA24B_AED4_963E_E407)
            });
            *cached = (stamp, Arc::new(late), signature);
        }
        (Arc::clone(&cached.1), cached.2)
    }

    /// What the annotative content of a set of `spec` is drawn at.
    pub(super) fn annotation_context(&self, spec: &ViewSpec) -> (u32, Option<Handle>) {
        let spec = self.wire_view_spec(spec);
        (self.effective_anno(spec.anno_override).to_bits(), spec.annotation_scale)
    }

    /// The key of every set that differs from this one only in what the
    /// annotation scale reaches: annotative objects, complex linetypes and the
    /// references holding them. A set of a new scale is derived from one of
    /// its family by re-tessellating just those.
    pub(super) fn resident_wire_family(&self, spec: &ViewSpec) -> u64 {
        self.resident_wire_key_of(&ViewSpec { anno_override: None, annotation_scale: None, ..*spec }, true)
    }

    /// Normalized as [`Scene::resident_wires_for`] builds, so a set installed
    /// from elsewhere (the loader's) is found under its key.
    fn resident_wire_key_of(&self, spec: &ViewSpec, family: bool) -> u64 {
        let spec = &self.wire_view_spec(spec);
        let ViewSpec {
            block,
            bg,
            anno_override: anno_scale_override,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen: frozen_layers,
            style_viewport,
        } = *spec;
        let extra = if family { 0x0FA3_11E5 } else { self.complex_lt_ratio_key(anno_scale_override) }
            ^ if self.constraint_shading_active() {
                0xC057_A705_0000_0001
            } else {
                0
            };
        let mut key: u64 = 0xcbf2_9ce4_8422_2325;
        let mut mix =
            |value: u64| key = key.rotate_left(17) ^ value.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        mix(block.value());
        let bg = if self.tessellation.base_exclude.borrow().is_some() {
            self.key_bg_base(bg)
        } else {
            self.key_bg(bg)
        };
        for component in bg {
            mix(component.to_bits() as u64);
        }
        mix(anno_scale_override
            .map(|scale| scale.to_bits() as u64)
            .unwrap_or(u64::MAX));
        // The base set leaves out every object the scale (and ANNOALLVISIBLE)
        // reaches: one set for the Model view and every viewport scale.
        let excluded = self.tessellation.base_exclude.borrow();
        mix(annotation_scale_handle.filter(|_| excluded.is_none()).map_or(0, |h| h.value()));
        match excluded.as_ref() {
            Some(_) if family => mix(self.tessellation.base_family_sig.get()),
            Some(_) => mix(self.tessellation.base_exclude_sig.get()),
            None => mix(all_visible as u64),
        }
        mix(self.viewport_style_key(style_viewport));
        if !family {
            mix(self
                .tessellation.viewport_complex_lt
                .get()
                .map_or(u64::MAX, |lt| lt.key()));
        }
        // quantized_wpp removed: GPU analytical rendering for circles/arcs/
        // ellipses makes tessellation zoom-independent, so the resident set is
        // shared across all zoom levels.
        match frozen_layers {
            Some(frozen) => {
                let mut signature = 0u64;
                for handle in frozen {
                    signature ^= handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
                }
                mix(signature);
                mix(frozen.len() as u64);
            }
            None => mix(u64::MAX - 1),
        }
        // LAYWALK changes what the gate admits, so a walked build must get
        // its own key and never reuse (or be reused by) the un-walked set.
        match self.render_space_layer_walk(block, style_viewport) {
            Some(visible) => {
                let mut signature = 0u64;
                for handle in visible {
                    signature ^= handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
                }
                mix(signature);
                mix(visible.len() as u64 + 1);
            }
            None => mix(u64::MAX - 2),
        }
        key ^ extra
    }

    /// Quantize world units per pixel (`wpp`) into half-octave bands (~1.414x zoom ratio).
    ///
    /// This provides discrete, stable zoom bands so that panning (where wpp is constant)
    /// and small subpixel viewport drifts or mouse-wheel motions within a band do not
    /// cause re-tessellation or GPU buffer re-uploads, while zooming past a band threshold
    /// smoothly scales circle tessellation detail.
    pub fn quantize_wpp(wpp: Option<f32>) -> Option<f32> {
        let w = wpp.filter(|&w| w.is_finite() && w > 0.0)?;
        let step = (w.log2() * 2.0).floor() * 0.5;
        Some(2.0f32.powf(step))
    }

    /// The GPU wire-arena handoff for a viewport whose content id is `gen`:
    /// `(prev_gen, changed handles)` when the Model set reached `gen` via an
    /// incremental resident patch, else `None`. Read (not consumed) so every
    /// Model tile applies the same patch; gen-matching keeps it from applying to
    /// a viewport that rebuilt independently.
    pub fn model_wire_patch_for(&self, gen: u64) -> Option<(u64, Arc<WireGpuPatch>)> {
        if let Some((base, patch)) = self.tessellation.frozen_wire_gpu_patch.borrow().get(&gen) {
            return Some((*base, Arc::clone(patch)));
        }
        let mut pending = self.tessellation.model_wire_gpu_patch.borrow_mut();
        // The caller knows only the content generation it is rendering, not
        // which viewport produced it, so the entry is found by generation.
        // Generations come from one global counter, so at most one entry can
        // match, and the map holds one entry per content viewport.
        match pending.values_mut().find(|(_, new, _, _)| *new == gen) {
            Some((prev, _new, patch, delivered)) => {
                // Multiple viewport slots can request the same handoff while
                // preparing one frame. Keep it available to all of them, but
                // let the next geometry update know that the current version
                // has already been exposed to the renderer and should start a
                // fresh patch chain.
                *delivered = true;
                Some((*prev, Arc::clone(patch)))
            }
            _ => None,
        }
    }

    /// The patch leading to content `gen`, without marking it delivered.
    pub(super) fn peek_model_wire_patch(&self, gen: u64) -> Option<(u64, Arc<WireGpuPatch>)> {
        self.tessellation
            .model_wire_gpu_patch
            .borrow()
            .values()
            .find(|(_, new, _, _)| *new == gen)
            .map(|(base, _, patch, _)| (*base, Arc::clone(patch)))
    }

    /// The wires a memoized run stands for; `None` when an `InSet` run's
    /// backing set is gone, so the caller tessellates afresh.
    pub fn resolve_memo_run(&self, run: &MemoRun) -> Option<MemoHit> {
        match run {
            MemoRun::Owned(wires) => Some(MemoHit::Owned(Arc::clone(wires))),
            &MemoRun::InSet { start, len } => {
                let set = self.tessellation.resident_memo_backing.borrow().set.upgrade()?;
                MemoRun::slots(start, len, &set)?;
                Some(MemoHit::Slice(set, start as usize, len as usize))
            }
            MemoRun::Pending => None,
        }
    }

    /// Whether building `block` reads and fills the resident memo.
    fn uses_resident_memo(
        &self,
        block: Handle,
        frozen_layers: Option<&HashSet<Handle>>,
        style_viewport: Option<Handle>,
    ) -> bool {
        block == self.model_space_block_handle()
            && frozen_layers.is_none_or(|layers| layers.is_empty())
            // A walked assembly omits runs still kept in the memo.
            && self.render_space_layer_walk(block, style_viewport).is_none()
            && resident_memo_enabled()
    }

    /// Whether a resident set's entity runs are exactly the memo's: nothing
    /// recolours or replaces them after tessellation.
    pub fn resident_runs_match_memo(&self, block: Handle) -> bool {
        self.highlights.count_display.is_none()
            && self.session.visibility.refedit_keep.is_none()
            && !self.session.visibility.block_visibility_reveal
            && self.active_live_section(block).is_none()
    }

    /// Point the memo at `set`: an entity with a run there keeps no copy of
    /// its own; a run only the previous backing held is copied out first.
    pub fn bind_memo_to_set(
        &self,
        set: &Arc<Vec<WireModel>>,
        ranges: &crate::scene::slot_table::RunRanges,
    ) {
        let old = std::mem::take(&mut *self.tessellation.resident_memo_backing.borrow_mut());
        let old_set = old.set.upgrade();
        self.tessellation.resident_tess_memo.borrow_mut().retain(|handle, run| {
            if let Some(&(start, len)) = ranges.get(handle) {
                *run = MemoRun::InSet { start, len };
            } else if let MemoRun::Pending = run {
                return false;
            } else if let &mut MemoRun::InSet { start, len } = run {
                match old_set.as_deref().and_then(|wires| MemoRun::slots(start, len, wires)) {
                    Some(wires) => *run = MemoRun::Owned(Arc::new(wires.to_vec())),
                    None => return false,
                }
            }
            true
        });
        *self.tessellation.resident_memo_backing.borrow_mut() = MemoBacking {
            set: Arc::downgrade(set),
            keep: None,
        };
    }

    /// Give every `InSet` run a copy of its own and drop the backing, before
    /// a build whose set will not match the memo.
    pub fn detach_memo_backing(&self) {
        let old = std::mem::take(&mut *self.tessellation.resident_memo_backing.borrow_mut());
        let set = old.set.upgrade();
        self.tessellation.resident_tess_memo.borrow_mut().retain(|_, run| {
            if let MemoRun::Pending = run {
                return false;
            }
            if let &mut MemoRun::InSet { start, len } = run {
                match set.as_deref().and_then(|wires| MemoRun::slots(start, len, wires)) {
                    Some(wires) => *run = MemoRun::Owned(Arc::new(wires.to_vec())),
                    None => return false,
                }
            }
            true
        });
    }

    /// An abandoned patch took the backing set apart: keep it alive for the
    /// full build that follows. Runs the patch left untouched are intact, and
    /// the runs it blanked were copied out or dropped from the memo first.
    pub fn keep_memo_backing(&self, wires: Vec<WireModel>) {
        let keep = Arc::new(wires);
        let mut backing = self.tessellation.resident_memo_backing.borrow_mut();
        backing.set = Arc::downgrade(&keep);
        backing.keep = Some(keep);
    }

    pub fn resident_wire_layout(wires: &[WireModel]) -> Option<ResidentWireLayout> {
        let mut order = Vec::new();
        let mut ranges = crate::scene::slot_table::RunRanges::default();
        let mut current: Option<(Handle, usize)> = None;
        let mut marker_start = wires.len();

        for (index, wire) in wires.iter().enumerate() {
            let Some(handle) = Self::handle_from_wire_name(&wire.name) else {
                if let Some((handle, start)) = current.take() {
                    let start_u32 = u32::try_from(start).ok()?;
                    let len_u32 = u32::try_from(index - start).ok()?;
                    if ranges.insert(handle, (start_u32, len_u32)).is_some() {
                        return None;
                    }
                }
                marker_start = index;
                if wires[index..]
                    .iter()
                    .any(|tail| Self::handle_from_wire_name(&tail.name).is_some())
                {
                    return None;
                }
                break;
            };
            if current.map(|(h, _)| h) != Some(handle) {
                if let Some((previous, start)) = current.take() {
                    let start_u32 = u32::try_from(start).ok()?;
                    let len_u32 = u32::try_from(index - start).ok()?;
                    if ranges.insert(previous, (start_u32, len_u32)).is_some() {
                        return None;
                    }
                }
                if ranges.contains_key(&handle) {
                    return None;
                }
                order.push(handle);
                current = Some((handle, index));
            }
        }
        if let Some((handle, start)) = current {
            let start_u32 = u32::try_from(start).ok()?;
            let len_u32 = u32::try_from(marker_start - start).ok()?;
            if ranges.insert(handle, (start_u32, len_u32)).is_some() {
                return None;
            }
        }
        order.shrink_to_fit();
        Some(ResidentWireLayout {
            order,
            ranges,
            vacant: Default::default(),
            tombstoned_wires: 0,
            marker_start,
            grip_bounds: ResidentWireLayout::grip_bounds_for(&wires[..marker_start]),
        })
    }

    /// A set not built yet whose family has a current one (the model at
    /// another viewport scale): seed `key` with that set and return what the
    /// scale reaches, for the patch to re-tessellate. Building it whole took
    /// ~180 ms per new scale on a 500k-object sheet set, and its GPU copy
    /// another ~220 ms that the patch's diff now spares.
    fn seed_from_family(&self, key: u64, spec: &ViewSpec) -> Option<Vec<(Handle, ChangeKind)>> {
        let ViewSpec {
            block,
            bg: _,
            anno_override: _,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen: frozen_layers,
            style_viewport,
        } = *spec;
        let base = self.tessellation.base_exclude.borrow().is_some();
        let existing = self
            .tessellation
            .resident_wire_sets
            .borrow()
            .get(&key)
            .map(|set| (set.epoch == self.epochs.geometry_epoch, set.used.get()));
        if existing.is_some_and(|(current, _)| current || !base) {
            return None;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let index = self.caches.dependency_index_cache.borrow().clone()?;
        let family = self.resident_wire_family(spec);
        // A base of another lock set: an older one is brought up to date by
        // the patch replaying the journal since, on top of the re-gated faded
        // objects, so a lock toggle doesn't rebuild the whole base.
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        // A stale base of this same lock set (toggled back): derive from the
        // base used last instead, whose GPU arena the patch then moves on —
        // patching the stale one forced a full arena of it.
        if let Some((_, used)) = existing {
            let fresher = sets.iter().any(|(other, set)| {
                *other != key && set.family == family && set.block == block && set.layout.is_some() && set.used.get() > used
            });
            if !fresher {
                return None;
            }
            sets.remove(&key);
        }
        let sibling = sets
            .values()
            .filter(|set| {
                set.family == family
                    && set.block == block
                    && (base || set.epoch == self.epochs.geometry_epoch)
                    && set.layout.is_some()
            })
            .max_by_key(|set| set.used.get())?;
        let seeded = ResidentWireSet {
            estimated_bytes: sibling.estimated_bytes,
            epoch: sibling.epoch,
            gen: sibling.gen,
            used: std::cell::Cell::new(resident_touch()),
            wires: Arc::clone(&sibling.wires),
            points: Arc::clone(&sibling.points),
            layout: sibling.layout.clone(),
            block,
            unfiltered: sibling.unfiltered,
            family,
            annotation: sibling.annotation,
        };
        // Drawn at the same annotation scale, only the walked complex
        // linetypes differ. A reference that draws none of those is the same
        // in both sets: expanding seven large ones again held a wheel zoom
        // back by 1.5 s (#5862). One whose walks are all clipped away here may
        // show them at the next scale, so the index is asked as well.
        let same_annotation = sibling.epoch == self.epochs.geometry_epoch
            && sibling.annotation == self.annotation_context(spec);
        let holds_still = |handle: &Handle| {
            same_annotation
                && !index.linetype_wires.renders_contain(handle)
                && matches!(self.session.document.get_entity(*handle), Some(EntityType::Insert(_)))
                && sibling
                    .layout
                    .as_ref()
                    .and_then(|layout| layout.ranges.get(handle))
                    .and_then(|&(start, len)| sibling.wires.get(start as usize..(start + len) as usize))
                    .is_some_and(|run| !run.is_empty() && !run.iter().any(WireModel::follows_scale))
        };
        // Only what changes in this set: a run it has, or an object it shows
        // at this scale. Objects of another sheet, or hidden at both scales,
        // listed as changes made every GPU upload of the copy count as touched.
        let layer_walk = self.render_space_layer_walk(block, style_viewport);
        let in_set = |handle: &Handle| {
            sibling.layout.as_ref().is_some_and(|layout| layout.ranges.contains_key(handle))
                || self.session.document.get_entity(*handle).is_some_and(|entity| {
                    entity.common().owner_handle == block
                        && self.resident_entity_visible_for_walk(
                            entity,
                            block,
                            frozen_layers,
                            annotation_scale_handle,
                            all_visible,
                            layer_walk,
                        )
                })
        };
        let mut changes: Vec<(Handle, ChangeKind)> = index
            .annotation_wires
            .renders()
            .filter(|handle| in_set(handle) && !holds_still(handle))
            .map(|handle| (handle, ChangeKind::Modified))
            .collect();
        if base {
            let handles = self.tessellation.base_fade_handles.borrow();
            changes.extend(
                handles
                    .0
                    .iter()
                    .chain(handles.1.iter())
                    .filter(|handle| in_set(handle))
                    .map(|&handle| (handle, ChangeKind::Modified)),
            );
        }
        sets.insert(key, seeded);
        changes.extend(
            self.caches
                .dependency_dirty
                .borrow()
                .iter()
                .map(|&handle| (handle, ChangeKind::Modified)),
        );
        if let Some(started) = started {
            crate::perf_record!(
                "[perf] resident-derive key={key:x} changes={} {:.1}ms",
                changes.len(),
                crate::perf::elapsed_ms(Some(started))
            );
        }
        Some(changes)
    }

    /// Bring the resident set for `key` up to the current epoch by replaying only
    /// the changed entities into the cached assembly. Returns the patched `Arc`,
    /// or `None` to fall back to a full rebuild — the safe default whenever the
    /// fast path can't apply: no cache entry, the journal can't be replayed
    /// (a `full` delta or ring overflow), the cached `Arc` is still shared (so
    /// its wires can't be moved out), or a structural assumption is violated
    /// (a wire not named with its entity handle, or an entity's wires not
    /// contiguous). Because every failure falls back to the identical full
    /// build, correctness never depends on the fast path being taken.
    pub fn try_resident_patch(
        &self,
        key: u64,
        spec: &ViewSpec,
        derived: Option<Vec<(Handle, ChangeKind)>>,
    ) -> Option<WireSet> {
        let ViewSpec {
            block,
            bg,
            anno_override: anno_scale_override,
            annotation_scale: annotation_scale_handle,
            all_visible,
            frozen: frozen_layers,
            style_viewport,
        } = *spec;
        let perf = crate::perf::enabled();
        // Each early exit here costs a full wire assembly, so say which one.
        let declined = |reason: &str| -> Option<WireSet> {
            if perf {
                crate::perf_record!("[perf] resident-patch-skip reason={reason}");
            }
            None
        };
        // A viewport with layer overrides draws its own colours: its patch
        // tessellates the changed objects in that viewport's style and keeps
        // them out of the shared memo, which holds unstyled runs. Declining
        // here rebuilt such a viewport's whole set on every edit.
        let styled = self.viewport_style_key(style_viewport) != 0;
        let t_patch = iced::time::Instant::now();
        // A patch whose set will not equal the memo's runs leaves the memo
        // holding its own copies, taken while the set is still whole.
        let shareable = !styled
            && self.uses_resident_memo(block, frozen_layers, style_viewport)
            && self.resident_runs_match_memo(block);
        if !styled && self.uses_resident_memo(block, frozen_layers, style_viewport) && !shareable {
            self.detach_memo_backing();
        }
        // Work from one compatible stale assembly. Geometry is shared by
        // the wire headers, so a small edit can survive a concurrent reader.
        let (cached_epoch, backed_here, shared_header_bytes, cached_objects) = {
            let sets = self.tessellation.resident_wire_sets.borrow();
            let Some(entry) = sets.get(&key) else {
                drop(sets);
                if perf {
                    crate::perf_record!("[perf] resident-patch-missing key={key:x}");
                }
                return declined("no-entry");
            };
            if entry.epoch == self.epochs.geometry_epoch && derived.is_none() {
                return None;
            }
            if entry.layout.is_none() {
                drop(sets);
                return declined("no-layout");
            }
            let shared_header_bytes = if Arc::strong_count(&entry.wires) > 1 {
                entry.wires.len().saturating_mul(std::mem::size_of::<WireModel>())
            } else {
                0
            };
            let backed_here = shareable
                && self
                    .tessellation.resident_memo_backing
                    .borrow()
                    .set
                    .ptr_eq(&Arc::downgrade(&entry.wires));
            (entry.epoch, backed_here, shared_header_bytes, entry.wires.len() + entry.points.len())
        };
        let layer_walk = self.render_space_layer_walk(block, style_viewport);
        let Some(mut deltas) = self.replay_since(cached_epoch) else {
            return declined("journal-too-old");
        };
        // A set seeded from another scale's: the objects that scale reaches.
        let deriving = derived.is_some();
        if let Some(derived) = derived {
            let seen: HashSet<Handle> = deltas.iter().map(|(handle, _)| *handle).collect();
            deltas.extend(derived.into_iter().filter(|(handle, _)| !seen.contains(handle)));
        }
        // Objects added to or edited on another layout's sheet (a viewport
        // made on a sheet, say) are not in this set. It stays as it is and
        // keeps its content id: a new id built every GPU copy of the model
        // again, ~100 ms per viewport for each viewport drawn.
        let elsewhere = |owner: Handle| owner != block && !owner.is_null();
        if !deriving
            && !deltas.is_empty()
            && deltas.iter().all(|(handle, kind)| {
                *kind != ChangeKind::Removed
                    && self
                        .session
                        .document
                        .get_entity(*handle)
                        .is_some_and(|entity| elsewhere(entity.common().owner_handle))
            })
        {
            let layouts = self.session.layout_block_handles();
            let on_sheets = deltas.iter().all(|(handle, _)| {
                self.session
                    .document
                    .get_entity(*handle)
                    .is_some_and(|entity| layouts.contains(&entity.common().owner_handle))
            });
            if on_sheets {
                let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
                let entry = sets.get_mut(&key)?;
                entry.epoch = self.epochs.geometry_epoch;
                self.tessellation.last_model_wire_gen.set(entry.gen);
                if perf {
                    crate::perf_record!("[perf] resident-patch untouched changes={}", deltas.len());
                }
                return Some(entry.view());
            }
        }
        // More objects added than the set holds (a DGN import of 180k objects
        // into a nearly empty drawing) patch slower than a full build: each
        // is tessellated on its own and placed into the old layout, 5.4 s
        // against 2.4 s for that import. Objects shown again (a layer turned
        // on) keep their wires and still patch.
        const BULK_CHANGE: usize = 4096;
        if !deriving && deltas.len() > BULK_CHANGE {
            let added = deltas.iter().filter(|(_, kind)| *kind == ChangeKind::Added).count();
            if added > BULK_CHANGE && added > cached_objects {
                return declined("bulk-change");
            }
        }
        // The plain points among the changes go to the set's table, and only
        // what draws wires is left to patch.
        let points = self.patch_points(key, spec, layer_walk, &mut deltas)?;
        if deltas.is_empty() {
            let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
            let entry = sets.get_mut(&key)?;
            entry.epoch = self.epochs.geometry_epoch;
            entry.used.set(resident_touch());
            entry.points = points;
            self.tessellation.last_model_wire_gen.set(entry.gen);
            self.tessellation.resident_patch_hits
                .set(self.tessellation.resident_patch_hits.get() + 1);
            if perf {
                crate::perf_record!(
                    "[perf] resident-patch points only {:.1}ms",
                    t_patch.elapsed().as_secs_f64() * 1000.0
                );
            }
            return Some(entry.view());
        }
        let visibility_only = self.visibility_changes_only_since(cached_epoch);
        let preserve_hidden = visibility_only && !Self::low_memory_viewing();
        // A level of detail gathering these wires lets them go first: held
        // by it alone, the set is not shared.
        let shared_header_bytes = if shared_header_bytes != 0 {
            let sets = self.tessellation.resident_wire_sets.borrow();
            sets.get(&key).map_or(shared_header_bytes, |entry| {
                crate::scene::pipeline::wire_lod::let_go_wires(&entry.wires);
                if Arc::strong_count(&entry.wires) > 1 {
                    entry.wires.len().saturating_mul(std::mem::size_of::<WireModel>())
                } else {
                    0
                }
            })
        } else {
            0
        };
        // A background index can briefly own the old list. For a small edit
        // and a bounded list, copy the wire headers and keep their geometry
        // shared so this edit can still patch the existing GPU buffers.
        if !deriving
            && shared_header_bytes != 0
            && (shared_header_bytes > (24 << 20) || (deltas.len() > 256 && !preserve_hidden))
        {
            return declined("shared-wire-budget");
        }

        // Take ownership of the cached assembly where possible.
        // `prev_gen` is the content id the GPU currently holds for this set — the
        // base the wire-arena patch replays from.
        let (prev_gen, mut estimated_bytes, owned, mut layout) = {
            let removed = self.tessellation.resident_wire_sets.borrow_mut().remove(&key)?;
            (
                removed.gen,
                removed.estimated_bytes,
                // A set seeded from another scale's is shared: copy its
                // wire headers on all cores (geometry stays shared). A level
                // of detail that started gathering it since lets it go.
                match {
                    crate::scene::pipeline::wire_lod::let_go_wires(&removed.wires);
                    Arc::try_unwrap(removed.wires)
                } {
                    Ok(wires) => wires,
                    Err(shared) => {
                        use crate::par::prelude::*;
                        shared.par_iter().cloned().collect()
                    }
                },
                removed.layout?,
            )
        };
        // Every early return below abandons the patch; the memo's `InSet`
        // runs then still need this set, so the guard hands it back.
        let mut reclaim = ReclaimOnDecline {
            scene: self,
            wires: Some(owned),
            backed: backed_here,
        };
        let owned = reclaim.wires.as_mut()?;
        if layout.marker_start > owned.len() {
            return None;
        }

        // Re-tessellate the changed entities, replicating the full build's exact
        // context (anno derivation, empty selection, no cull / no LOD). Faded
        // copy goes into the assembly; the raw copy refreshes the memo, matching
        // wires_for_block_culled (memo stores pre-fade wires).
        let anno = self.effective_anno(anno_scale_override);
        let tess_started = t_patch.elapsed();
        let block_cache = std::cell::OnceCell::new();
        let block_cache_time = std::cell::Cell::new(std::time::Duration::ZERO);
        let get_block_cache = || {
            block_cache.get_or_init(|| {
                let started = iced::time::Instant::now();
                let cache =
                    self.block_cache_arc_for(annotation_scale_handle, all_visible, style_viewport);
                block_cache_time.set(started.elapsed());
                cache
            })
        };
        let empty_sel: HashSet<Handle> = HashSet::default();
        let mut new_runs: HashMap<Handle, Vec<WireModel>> = HashMap::default();
        let mut memo_updates: Vec<(Handle, MemoRun)> = Vec::new();
        let mut visible_changed: HashSet<Handle> = HashSet::default();
        // Every geometry edit drops its handle's memo entry, so an entry that
        // survived its delta marks a visibility-only change: its wires come
        // back from the memo, provided it was built under this display context.
        let avp = self.model_style_viewport(style_viewport);
        self.drop_memos_for_moved_depths();
        // The display context this set is built under; the memo's guard names
        // the one its runs were built under. A set derived for another
        // viewport's annotation scale is built under another one.
        let guard_here =
            tess_memo_guard(None, anno, annotation_scale_handle, all_visible, self.key_bg(bg), avp);
        let memo_context_here = self.tessellation.resident_tess_guard.get() == guard_here
            && self.tessellation.resident_tess_complex_lt.get() == self.viewport_complex_lt_guard();
        let memo_ok = !styled
            && memo_context_here
            && self.tessellation.resident_tess_atlas.get() == crate::scene::text::sdf_atlas::generation();
        let tessellate = {
            let document = &self.session.document;
            let selection = &empty_sel;
            let viewport_lt = self.viewport_lt_for(anno_scale_override);
            let marks = self.session.visibility.marks();
            let fades = self.display_options();
            move |e: &EntityType, block_cache: Option<&cache::block_cache::BlockCache>| {
                crate::scene::tessellate_entity_in(
                    document,
                    selection,
                    avp,
                    bg,
                    anno,
                    annotation_scale_handle,
                    e,
                    block_cache,
                    None,
                    None,
                    viewport_lt.as_ref(),
                    marks,
                    fades,
                )
            }
        };
        // A new run can only go in at the tail (see the placement below). A
        // new entity that the order update below will list before a run this
        // patch leaves alone therefore declines the patch, unless it is
        // hidden or draws nothing. One such entity is enough to tell, before
        // every changed entity is looked up and tessellated for a patch that
        // will not go in: undoing an erase the set had since been built again
        // without spent 0.6 s on 100,000 of them, and the full build then
        // tessellated them again.
        {
            let has_run = |handle: &Handle| {
                layout.ranges.contains_key(handle) || layout.vacant.contains_key(handle)
            };
            let is_new = |&(handle, kind): &(Handle, ChangeKind)| {
                !matches!(kind, ChangeKind::Removed) && !has_run(&handle)
            };
            if deltas.iter().any(is_new) {
                let changed: HashSet<Handle> = deltas.iter().map(|&(handle, _)| handle).collect();
                let cache = self.caches.sort_cache.borrow();
                let sort_map = cache.as_ref().and_then(|(_, index)| index.get(&block));
                let effective = |handle: Handle| {
                    sort_map
                        .and_then(|map| map.get(&handle.value()))
                        .copied()
                        .unwrap_or(handle.value())
                };
                // The last run in the order that the patch leaves alone.
                let kept = layout.order.iter().rposition(|handle| {
                    !changed.contains(handle) && layout.ranges.contains_key(handle)
                });
                if let Some(kept) = kept {
                    let kept_key = effective(layout.order[kept]);
                    let mut probes = 0;
                    for &(handle, _) in deltas.iter().filter(|delta| is_new(delta)) {
                        // The usual add: a key after every listed one.
                        let key = effective(handle);
                        if key >= kept_key {
                            continue;
                        }
                        let place = layout
                            .order
                            .partition_point(|&existing| effective(existing) <= key);
                        if place > kept {
                            continue;
                        }
                        if probes == DECLINE_PROBES {
                            break;
                        }
                        probes += 1;
                        // One the order already lists stands where it is, and
                        // is left to the placement.
                        if layout.order.contains(&handle) {
                            continue;
                        }
                        let Some(entity) = self.session.document.get_entity(handle) else {
                            continue;
                        };
                        if !self.resident_entity_visible_for_walk(
                            entity,
                            block,
                            frozen_layers,
                            annotation_scale_handle,
                            all_visible,
                            layer_walk,
                        ) {
                            continue;
                        }
                        self.tessellation.resident_patch_tessellated
                            .set(self.tessellation.resident_patch_tessellated.get() + 1);
                        let cache = self
                            .tessellation_needs_cache(entity)
                            .then(|| get_block_cache().as_ref());
                        if !tessellate(entity, cache).is_empty() {
                            return declined("new-run-not-at-the-tail");
                        }
                    }
                }
            }
        }
        // References to a block re-expanded after its definition changed
        // share one prototype: the first one comes back with the full run
        // and the others as a stub of it. Longest runs first gives the full
        // run back to the reference whose slots held it; in the journal's
        // order another reference could get it and grow past its slots.
        let mut from_memo = 0usize;
        // What is tessellated afresh, in groups that run side by side. The
        // references to one block share a group and keep their order in it,
        // so the block's full run still goes to the one that held it; any
        // other entity is a group of its own.
        let mut groups: Vec<Vec<(Handle, &EntityType)>> = Vec::new();
        let mut group_of_block: HashMap<&str, usize> = HashMap::default();
        // Decorate once with the run length and the original index, then
        // sort_unstable: the index tiebreak reproduces the stable sort's
        // order exactly, without re-probing the range maps per key
        // extraction or the stable sort's auxiliary buffer.
        let mut decorated: Vec<(std::cmp::Reverse<usize>, usize, Handle, ChangeKind)> = deltas
            .iter()
            .enumerate()
            .map(|(index, (handle, kind))| {
                (
                    std::cmp::Reverse(
                        layout
                            .ranges
                            .get(handle)
                            .or_else(|| layout.vacant.get(handle))
                            .map_or(0usize, |&(_, len)| len as usize),
                    ),
                    index,
                    *handle,
                    *kind,
                )
            })
            .collect();
        decorated.sort_unstable_by_key(|entry| (entry.0, entry.1));
        let tess_order: Vec<(Handle, ChangeKind)> =
            decorated.into_iter().map(|(_, _, handle, kind)| (handle, kind)).collect();
        let mut made_ahead: Vec<(Handle, Vec<WireModel>)> = Vec::new();
        for (h, kind) in &tess_order {
            if matches!(kind, ChangeKind::Removed) {
                continue;
            }
            // Drawn from the table now: the run it had goes.
            if points.contains(h) {
                continue;
            }
            let Some(e) = self.session.document.get_entity(*h) else {
                continue;
            };
            if !self.resident_entity_visible_for_walk(
                e,
                block,
                frozen_layers,
                annotation_scale_handle,
                all_visible,
                layer_walk,
            ) {
                continue;
            }
            visible_changed.insert(*h);
            let memoized = memo_ok
                .then(|| {
                    let memo = self.tessellation.resident_tess_memo.borrow();
                    match memo.get(h)? {
                        MemoRun::Owned(wires) => Some(wires.as_ref().clone()),
                        MemoRun::InSet { .. } if backed_here => {
                            let &(start, len) = layout.ranges.get(h)?;
                            let (start, len) = (start as usize, len as usize);
                            owned.get(start..start + len).map(<[WireModel]>::to_vec)
                        }
                        run => self
                            .resolve_memo_run(run)
                            .map(|hit| hit.wires().to_vec()),
                    }
                })
                .flatten();
            if let Some(mut faded) = memoized {
                // A run kept across a background change (see
                // `tess_memo_guard_parts`) carries the colours of the
                // background it was built under: redo them from the raw ones.
                crate::scene::view::render::resolve_colors_for_bg(&mut faded, bg);
                self.apply_refedit_fade(&mut faded, bg);
                new_runs.insert(*h, faded);
                from_memo += 1;
                continue;
            }
            if deriving && matches!(e, EntityType::Insert(_)) {
                if let Some(run) = self.run_made_ahead(*h, spec) {
                    made_ahead.push((*h, run));
                    continue;
                }
            }
            let group = match e {
                EntityType::Insert(insert) => *group_of_block
                    .entry(insert.block_name.as_str())
                    .or_insert_with(|| {
                        groups.push(Vec::new());
                        groups.len() - 1
                    }),
                _ => {
                    groups.push(Vec::new());
                    groups.len() - 1
                }
            };
            groups[group].push((*h, e));
        }
        // A layer switched off inside a block changes thousands of
        // references at once: tessellate on all cores, as the full build does.
        let tessellated: Vec<(Handle, Vec<WireModel>)> = {
            use crate::par::prelude::*;
            let cache = groups
                .iter()
                .flatten()
                .any(|&(_, entity)| self.tessellation_needs_cache(entity))
                .then(|| get_block_cache().as_ref());
            let tessellate = &tessellate;
            groups
                .par_iter()
                .flat_map_iter(move |group| group.iter().map(move |&(h, e)| (h, tessellate(e, cache))))
                .collect()
        };
        let fresh_done = t_patch.elapsed();
        let ahead_runs = made_ahead.len();
        let tessellated = tessellated.into_iter().map(|(h, raw)| (h, raw, false));
        for (h, mut raw, ahead) in tessellated.chain(made_ahead.into_iter().map(|(h, raw)| (h, raw, true))) {
            // Solid B-rep corners snap via the mesh edge list (their wire
            // path is an empty shell). Enrich before the memo/assembly split
            // so both share the same snap-bearing wires.
            // A run made ahead has all three in what it keeps.
            if !ahead {
                self.attach_solid_snaps(h, &mut raw);
                raw.iter_mut().for_each(WireModel::compact_resident_geometry);
                self.share_plain_geometry(h, &mut raw);
            }
            // A set the memo shares its runs with holds these wires as they
            // are: the memo is bound to it below and needs no copy of its
            // own. Should the patch decline first, a pending entry counts as
            // a miss and the full build tessellates the entity again.
            memo_updates.push((
                h,
                if shareable {
                    MemoRun::Pending
                } else {
                    MemoRun::Owned(Arc::new(raw.clone()))
                },
            ));
            let mut faded = raw;
            self.apply_refedit_fade(&mut faded, bg);
            new_runs.insert(h, faded);
        }
        let tessellated = memo_updates.len();
        self.tessellation.resident_patch_tessellated
            .set(self.tessellation.resident_patch_tessellated.get() + tessellated as u64);
        // A copy of its own built under another context than the memo's
        // would be taken back by a build under the memo's.
        if !styled && (shareable || memo_context_here) {
            let mut memo = self.tessellation.resident_tess_memo.borrow_mut();
            for (h, run) in memo_updates {
                memo.insert(h, run);
            }
        }
        let tess_done = t_patch.elapsed();
        let old_capacity = owned.capacity();
        // Capture whether any replaced/removed OLD run fed the Face3D/fill
        // pass before blanking its resident slots. Treating every removal as a
        // face change made deleting an ordinary line rescan/re-upload the whole
        // fill pass on large drawings.
        // One pass computing both flags (each is a pure OR over the same
        // runs): the two-scan version walked every changed run twice on
        // plain linework, where both stay false.
        let (mut old_face_pass_changed, mut old_text_pass_changed) = (false, false);
        for (handle, _) in &deltas {
            if let Some(&(start, len)) = layout.ranges.get(handle) {
                let (start, len) = (start as usize, len as usize);
                if start + len <= layout.marker_start {
                    for wire in &owned[start..start + len] {
                        old_face_pass_changed |= !wire.fill_tris.is_empty();
                        old_text_pass_changed |= wire.has_block_text();
                        if old_face_pass_changed && old_text_pass_changed {
                            break;
                        }
                    }
                }
            }
            if old_face_pass_changed && old_text_pass_changed {
                break;
            }
        }

        for (handle, _) in &deltas {
            if let Some(&(start, len)) = layout.ranges.get(handle) {
                let (start, len) = (start as usize, len as usize);
                if let Some(old) = owned.get(start..start + len) {
                    estimated_bytes = estimated_bytes.saturating_sub(Self::resident_wire_bytes(old));
                }
            }
            if let Some(new) = new_runs.get(handle) {
                estimated_bytes = estimated_bytes.saturating_add(Self::resident_wire_bytes(new));
            }
        }
        // Keep the submission-order directory current. Adds are inserted by
        // the same effective SortEntitiesTable key used by the full builder;
        // hidden Modified entities retain a zero-length placeholder so grip
        // commit restores them at their original position.
        let append_start = {
            let cache = self.caches.sort_cache.borrow();
            let sort_map = cache.as_ref().and_then(|(_, index)| index.get(&block));
            let effective = |handle: Handle| {
                sort_map
                    .and_then(|map| map.get(&handle.value()))
                    .copied()
                    .unwrap_or(handle.value())
            };
            // Hashed once: a linear `order.contains` per re-shown entity made
            // turning a big layer back on quadratic. A run in the set (live
            // or blanked) is always listed in the order, so an edit of drawn
            // entities alone (a move, its undo) needs no lookup at all.
            let has_run = |handle: &Handle| {
                layout.ranges.contains_key(handle) || layout.vacant.contains_key(handle)
            };
            let last_key = layout.order.last().copied().map(effective);
            let needs_lookup = visible_changed.iter().any(|handle| {
                !has_run(handle) && last_key.is_some_and(|key| effective(*handle) <= key)
            });
            let ordered: HashSet<Handle> = if needs_lookup {
                layout.order.iter().copied().collect()
            } else {
                HashSet::default()
            };
            let listed = |handle: &Handle| has_run(handle) || ordered.contains(handle);
            // A removed entity keeps its order entry as a tombstone. Undo/Redo
            // can then restore the exact physical slot and submission position.
            //
            // The journal gives the changes in no order. Lowest key first, each
            // new entity goes in behind the ones before it: at the end of the
            // list for the usual add, with nothing to move. In the journal's
            // order a copy of many entities moved the others for each one.
            let mut unlisted: Vec<(u64, Handle)> = deltas
                .iter()
                .filter(|&&(handle, kind)| {
                    !matches!(kind, ChangeKind::Removed)
                        && visible_changed.contains(&handle)
                        && !listed(&handle)
                })
                .map(|&(handle, _)| (effective(handle), handle))
                .collect();
            unlisted.sort_unstable_by_key(|&(key, handle)| (key, handle.value()));
            let append_start = (!needs_lookup).then_some(layout.order.len());
            for (key, handle) in unlisted {
                let position = layout
                    .order
                    .partition_point(|&existing| effective(existing) <= key);
                layout.order.insert(position, handle);
            }
            append_start
        };

        // Patch changed runs without shifting the resident Vec. Delete/hide
        // blanks the old slots; same-shaped Undo/Redo restores them in place.
        // Only a true tail add/resize touches Vec length (and shifts the handful
        // of synthesized marker wires, never the drawing's entity runs).
        // The GPU patch takes a copy of every changed run. With thousands of
        // them, the copies are made side by side.
        let mut gpu_copies: HashMap<Handle, Arc<Vec<WireModel>>> = {
            use crate::par::prelude::*;
            new_runs
                .par_iter()
                .map(|(handle, run)| (*handle, Arc::new(run.clone())))
                .collect()
        };
        let mut gpu_runs: HashMap<Handle, Arc<Vec<WireModel>>> = HashMap::default();
        let mut index_edits = Vec::new();
        // A new run can only go in at the tail, so the new entities are placed
        // last and in the order of the list: each one then goes in behind the
        // one before it. In the journal's order, which is no order, the second
        // of two new entities could come first, leave the other with a run
        // after its place, and send the whole set to a full build.
        let is_new = |handle: &Handle, kind: ChangeKind| {
            !matches!(kind, ChangeKind::Removed)
                && !layout.ranges.contains_key(handle)
                && !layout.vacant.contains_key(handle)
        };
        let new_handles: HashSet<Handle> = deltas
            .iter()
            .filter(|&&(handle, kind)| is_new(&handle, kind))
            .map(|&(handle, _)| handle)
            .collect();
        let mut placement: Vec<(Handle, ChangeKind)> = deltas
            .iter()
            .copied()
            .filter(|(handle, _)| !new_handles.contains(handle))
            .collect();
        let known = placement.len();
        {
            let mut new_in_order: Vec<(usize, Handle, ChangeKind)> = Vec::new();
            if !new_handles.is_empty() {
                let kinds: HashMap<Handle, ChangeKind> = deltas.iter().copied().collect();
                let start = append_start.unwrap_or(0);
                for (offset, handle) in layout.order[start..].iter().enumerate() {
                    if new_handles.contains(handle) {
                        new_in_order.push((start + offset, *handle, kinds[handle]));
                    }
                }
            }
            // One that the list does not hold is placed with the known ones,
            // where it declines the patch as it did.
            let found: HashSet<Handle> =
                new_in_order.iter().map(|&(_, handle, _)| handle).collect();
            let missing: Vec<(Handle, ChangeKind)> = deltas
                .iter()
                .copied()
                .filter(|(handle, _)| new_handles.contains(handle) && !found.contains(handle))
                .collect();
            placement.extend(missing);
            placement.extend(new_in_order.iter().map(|&(_, handle, kind)| (handle, kind)));
        }
        // For each new entity, where the next run after its place starts, or
        // `None` at the tail. Read when the first new entity is placed: the
        // known entities are all placed by then.
        let mut next_run_start: Option<HashMap<Handle, Option<usize>>> = None;
        for (placed, &(handle, kind)) in placement.iter().enumerate() {
            if placed >= known && next_run_start.is_none() {
                let mut after = None;
                let mut starts = HashMap::default();
                let start = append_start.unwrap_or(0);
                for listed in layout.order[start..].iter().rev() {
                    if new_handles.contains(listed) {
                        starts.insert(*listed, after);
                    } else if let Some(range) = layout.ranges.get(listed) {
                        after = Some(range.0 as usize);
                    }
                }
                next_run_start = Some(starts);
            }
            let new_run = if matches!(kind, ChangeKind::Removed) {
                Vec::new()
            } else {
                new_runs.remove(&handle).unwrap_or_default()
            };
            if let Some(run) = gpu_copies.remove(&handle) {
                gpu_runs.insert(handle, run);
            }
            let new_len = new_run.len();
            let old_range = layout.ranges.remove(&handle);

            if new_len == 0 {
                if let Some((start_u32, old_len_u32)) = old_range {
                    let (start, old_len) = (start_u32 as usize, old_len_u32 as usize);
                    if start + old_len > layout.marker_start {
                        return declined("hide-outside-entity-runs");
                    }
                    let blank = blank_resident_wire;
                    // A hidden entity's memo run lives in these slots: it
                    // moves out as they are blanked, for when it is shown
                    // again.
                    let mut moved_out = false;
                    if backed_here && !matches!(kind, ChangeKind::Removed) {
                        let mut memo = self.tessellation.resident_tess_memo.borrow_mut();
                        if let Some(run) = memo.get_mut(&handle) {
                            if matches!(run, MemoRun::InSet { .. }) {
                                *run = MemoRun::Owned(Arc::new(
                                    owned[start..start + old_len]
                                        .iter_mut()
                                        .map(|slot| std::mem::replace(slot, blank()))
                                        .collect(),
                                ));
                                moved_out = true;
                            }
                        }
                    }
                    if !moved_out {
                        for slot in &mut owned[start..start + old_len] {
                            *slot = blank();
                        }
                    }
                    layout.vacant.insert(handle, (start_u32, old_len_u32));
                    layout.tombstoned_wires = layout.tombstoned_wires.saturating_add(old_len);
                    index_edits.push(WireIndexEdit {
                        handle,
                        start,
                        old_len,
                        new_len: old_len,
                        visible: false,
                    });
                }
                continue;
            }

            if let Some((start_u32, vacant_len_u32)) = layout.vacant.remove(&handle) {
                let (start, vacant_len) = (start_u32 as usize, vacant_len_u32 as usize);
                if start + vacant_len > layout.marker_start {
                    return declined("restore-outside-entity-runs");
                }
                if vacant_len != new_len {
                    // Shown again with a different shape: its blank slots stay
                    // blank (already counted as tombstones) and the run goes
                    // in at the end, as a grown run does below.
                    let insertion = layout.marker_start;
                    let (Ok(ins_u32), Ok(new_len_u32)) =
                        (u32::try_from(insertion), u32::try_from(new_len))
                    else {
                        return declined("range-overflow");
                    };
                    index_edits.push(WireIndexEdit {
                        handle,
                        start: insertion,
                        old_len: 0,
                        new_len,
                        visible: true,
                    });
                    owned.splice(insertion..insertion, new_run);
                    layout.marker_start += new_len;
                    layout.ranges.insert(handle, (ins_u32, new_len_u32));
                    continue;
                }
                for (slot, wire) in owned[start..start + vacant_len].iter_mut().zip(new_run) {
                    *slot = wire;
                }
                layout.ranges.insert(handle, (start_u32, vacant_len_u32));
                layout.tombstoned_wires = layout.tombstoned_wires.saturating_sub(vacant_len);
                index_edits.push(WireIndexEdit {
                    handle,
                    start,
                    old_len: vacant_len,
                    new_len,
                    visible: true,
                });
                continue;
            }

            if let Some((start_u32, old_len_u32)) = old_range {
                let (start, old_len) = (start_u32 as usize, old_len_u32 as usize);
                if start + old_len > layout.marker_start || layout.marker_start > owned.len() {
                    return declined("run-outside-entity-runs");
                }
                // A shorter run that is not the last one keeps all its slots,
                // so no later run moves and the handle index stays as it is:
                // switching a layer off inside a block shortens every
                // reference to that block, all through the set. The unused
                // slots hold blank wires under the entity's name, with the
                // default unbounded box: a window selection passes over such
                // a wire, where an empty box would leave the entity out.
                let mut new_run = new_run;
                if new_len < old_len && start + old_len != layout.marker_start {
                    let name = crate::display::wire_model::WireName::from_handle(handle);
                    new_run.resize_with(old_len, || {
                        WireModel::solid_named(name.clone(), Vec::new(), [0.0; 4], false)
                    });
                }
                if old_len == new_run.len() {
                    for (slot, wire) in owned[start..start + old_len].iter_mut().zip(new_run) {
                        *slot = wire;
                    }
                    layout.ranges.insert(handle, (start_u32, old_len_u32));
                    continue;
                }
                // A run that grows anywhere but at the end moves to the end:
                // its old slots are blanked (counted toward compaction) and
                // no other run shifts. Drawing order comes from each entity's
                // draw depth, not its place in the set. Declining here rebuilt
                // the whole drawing whenever a layer change regrew the
                // references to a block (1.1 s on a 500k-entity sheet).
                if start + old_len != layout.marker_start {
                    let insertion = layout.marker_start;
                    let (Ok(ins_u32), Ok(new_len_u32)) =
                        (u32::try_from(insertion), u32::try_from(new_len))
                    else {
                        return declined("range-overflow");
                    };
                    for slot in &mut owned[start..start + old_len] {
                        *slot = blank_resident_wire();
                    }
                    layout.tombstoned_wires = layout.tombstoned_wires.saturating_add(old_len);
                    index_edits.push(WireIndexEdit {
                        handle,
                        start,
                        old_len,
                        new_len: old_len,
                        visible: false,
                    });
                    index_edits.push(WireIndexEdit {
                        handle,
                        start: insertion,
                        old_len: 0,
                        new_len,
                        visible: true,
                    });
                    owned.splice(insertion..insertion, new_run);
                    layout.marker_start += new_len;
                    layout.ranges.insert(handle, (ins_u32, new_len_u32));
                    continue;
                }
                let Ok(new_len_u32) = u32::try_from(new_len) else {
                    return declined("range-overflow");
                };
                index_edits.push(WireIndexEdit {
                    handle,
                    start,
                    old_len,
                    new_len,
                    visible: true,
                });
                owned.splice(start..start + old_len, new_run);
                let delta = new_len as isize - old_len as isize;
                layout.marker_start = (layout.marker_start as isize + delta) as usize;
                layout.ranges.insert(handle, (start_u32, new_len_u32));
                continue;
            }

            // A genuinely new handle must append after all live entity runs.
            // Monotonic document handles make this the ordinary Add path. A
            // middle insertion (custom sort key) falls back to a full rebuild.
            let insertion = next_run_start
                .as_ref()
                .and_then(|starts| starts.get(&handle))?
                .unwrap_or(layout.marker_start);
            if insertion != layout.marker_start {
                return declined("new-run-not-at-the-tail");
            }
            let (Ok(ins_u32), Ok(new_len_u32)) =
                (u32::try_from(insertion), u32::try_from(new_len))
            else {
                return declined("range-overflow");
            };
            index_edits.push(WireIndexEdit {
                handle,
                start: insertion,
                old_len: 0,
                new_len,
                visible: true,
            });
            owned.splice(insertion..insertion, new_run);
            layout.marker_start += new_len;
            layout.ranges.insert(handle, (ins_u32, new_len_u32));
        }
        if !new_runs.is_empty() {
            return declined("unplaced-runs-left");
        }
        // Avoid compacting halfway through successive LAYOFF picks. The
        // existing slots let a later LAYON restore instead of append and sort.
        if !preserve_hidden && layout.tombstoned_wires > layout.marker_start / 2 {
            return declined("too-many-tombstones");
        }
        let added: HashSet<Handle> = deltas
            .iter()
            .filter_map(|&(handle, kind)| matches!(kind, ChangeKind::Added).then_some(handle))
            .collect();
        let mut saw_added = false;
        let mut new_handles_are_suffix = true;
        let all_additions_appended = !added.is_empty() && append_start.is_some_and(|start| {
            layout.order[start..].iter().filter(|handle| added.contains(handle)).count()
                == added.len()
        });
        if !added.is_empty() && !all_additions_appended {
            for handle in &layout.order {
                if added.contains(handle) {
                    saw_added = true;
                } else if saw_added && layout.ranges.contains_key(handle) {
                    new_handles_are_suffix = false;
                    break;
                }
            }
        }
        let face_pass_changed = old_face_pass_changed
            || deltas.iter().any(|&(handle, _)| {
                matches!(
                    self.session.document.get_entity(handle),
                    Some(EntityType::Face3D(_))
                ) || gpu_runs
                    .get(&handle)
                    .is_some_and(|run| run.iter().any(|wire| !wire.fill_tris.is_empty()))
            });
        let text_pass_changed = old_text_pass_changed
            || gpu_runs
                .values()
                .any(|run| run.iter().any(WireModel::has_block_text));

        let place_done = t_patch.elapsed();
        let arc = Arc::new(reclaim.wires.take().unwrap_or_default());
        layout.patch_grip_bounds(&arc, &deltas);
        self.tessellation.last_tess_wires.set(arc.len());
        self.tessellation.resident_patch_hits
            .set(self.tessellation.resident_patch_hits.get() + 1);
        let gen = WIRE_CONTENT_GEN.fetch_add(1, Ordering::Relaxed);
        self.tessellation.last_model_wire_gen.set(gen);
        // Hand the exact changed handles to the GPU wire arena so it patches just
        // those entities' slabs. Only for the Model set (the arena is model-only);
        // the render layer verifies prev_gen against what the GPU actually holds.
        if wire_gpu_patch_enabled() && block == self.model_space_block_handle() {
            let next_patch = WireGpuPatch {
                preserve_hidden,
                changes: Arc::new(placement),
                runs: Arc::new(gpu_runs),
                index_edits: Arc::new(index_edits),
                new_handles_are_suffix,
                face_pass_changed,
                text_pass_changed,
                rebuild_handle_index: false,
            };
            let mut pending = self.tessellation.model_wire_gpu_patch.borrow_mut();
            let combined = match pending.remove(&style_viewport) {
                Some((base, pending_gen, previous, false)) if pending_gen == prev_gen => (
                    base,
                    gen,
                    Arc::new(compose_wire_gpu_patches(&previous, next_patch)),
                    false,
                ),
                _ => (prev_gen, gen, Arc::new(next_patch), false),
            };
            pending.insert(style_viewport, combined);
            // One entry per content viewport is the working set; switching
            // layouts would otherwise leave an entry — and its patch's changed
            // handles and runs — behind for every viewport ever rendered.
            // Generations only grow, so the lowest is the stalest.
            const MAX_PENDING_WIRE_PATCHES: usize = 8;
            while pending.len() > MAX_PENDING_WIRE_PATCHES {
                let stalest = pending
                    .iter()
                    .min_by_key(|(_, (_, new, _, _))| *new)
                    .map(|(key, _)| *key);
                match stalest {
                    Some(key) => {
                        pending.remove(&key);
                    }
                    None => break,
                }
            }
        }
        let gpu_done = t_patch.elapsed();
        if backed_here {
            // A successful patch only changes slots of handles in the
            // journal. Even a resize or insertion only shifts scene markers
            // at the tail, so keep the memo offsets of untouched entities.
            let mut memo = self.tessellation.resident_tess_memo.borrow_mut();
            let mut backing = self.tessellation.resident_memo_backing.borrow_mut();
            for &(handle, _) in &deltas {
                if let Some(&range) = layout.ranges.get(&handle) {
                    if let Some(run) = memo.get_mut(&handle) {
                        match MemoRun::in_set((range.0 as usize, range.1 as usize)) {
                            Some(in_set) => *run = in_set,
                            None => {
                                memo.remove(&handle);
                            }
                        }
                    }
                } else {
                    // Hide moves a kept run into an Owned entry above.
                    if matches!(memo.get(&handle), Some(MemoRun::InSet { .. } | MemoRun::Pending)) {
                        memo.remove(&handle);
                    }
                }
            }
            backing.set = Arc::downgrade(&arc);
        } else if shareable {
            self.bind_memo_to_set(&arc, &layout.ranges);
        }
        if shareable && !memo_context_here {
            // The memo now holds this set's runs. Its guard named another
            // context: a build under that one took this set's runs of
            // annotative objects back as its own, at this viewport's scale.
            // It names this set's context now, and keeps no run of the old.
            self.tessellation.resident_tess_memo.borrow_mut().retain(|handle, run| {
                matches!(run, MemoRun::InSet { .. }) && layout.ranges.contains_key(handle)
            });
            self.tessellation.resident_tess_guard.set(guard_here);
            self.tessellation.resident_tess_guard_parts.set(Some(tess_memo_guard_parts(
                None,
                anno,
                annotation_scale_handle,
                all_visible,
                self.key_bg(bg),
                avp,
                self.constraint_shading_active(),
            )));
            self.tessellation.resident_tess_complex_lt.set(self.viewport_complex_lt_guard());
        }
        let bind_done = t_patch.elapsed();
        let cur_epoch = self.epochs.geometry_epoch;
        // Same bound as the full build: this path used to rely on the epoch
        // prune alone, so weakening that without a cap here would let
        // abandoned keys accumulate full sets.
        let shown = if self.session.current_layout == "Model" {
            0
        } else {
            self.paper_viewport_handles().2.len()
        }
        .max(self.tessellation.transient_prune_floor.get());
        // A viewport without layer overrides draws the model like any
        // other: its set measures the model's extents as well.
        let unfiltered = frozen_layers.is_none_or(|layers| layers.is_empty())
            && self.viewport_style_key(style_viewport) == 0
            && self.render_space_layer_walk(block, style_viewport).is_none()
            && self.tessellation.base_exclude.borrow().is_none();
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        sets.insert(
            key,
            ResidentWireSet {
                estimated_bytes,
                epoch: cur_epoch,
                gen,
                used: std::cell::Cell::new(resident_touch()),
                wires: Arc::clone(&arc),
                points: Arc::clone(&points),
                layout: Some(layout),
                block,
                unfiltered,
                family: self.resident_wire_family(spec),
                annotation: self.annotation_context(spec),
            },
        );
        self.prune_resident_wire_sets(&mut sets, shown);
        if perf {
            let ms = |from: std::time::Duration, to: std::time::Duration| {
                to.saturating_sub(from).as_secs_f64() * 1000.0
            };
            crate::perf_record!(
                "[perf] resident-patch {:>7.1}ms [blk_cache={:.1} tess={:.1} finish={:.1} place={:.1} gpu_patch={:.1} memo_bind={:.1}] wires={} changes={} tessellated={} made_ahead={ahead_runs} from_memo={} capacity={}->{}",
                t_patch.elapsed().as_secs_f64() * 1000.0,
                block_cache_time.get().as_secs_f64() * 1000.0,
                ms(tess_started + block_cache_time.get(), fresh_done),
                ms(fresh_done, tess_done),
                ms(tess_done, place_done),
                ms(place_done, gpu_done),
                ms(gpu_done, bind_done),
                arc.len(),
                deltas.len(),
                tessellated - ahead_runs,
                from_memo,
                old_capacity,
                arc.capacity(),
            );
        }
        Some(WireSet::new(arc, points))
    }

    /// Brings the point table of the set `key` up to date with the plain
    /// points among `deltas`, and takes out of `deltas` what concerns no wire.
    /// `None` when there is no such set.
    fn patch_points(
        &self,
        key: u64,
        spec: &ViewSpec,
        layer_walk: Option<&HashSet<Handle>>,
        deltas: &mut Vec<(Handle, ChangeKind)>,
    ) -> Option<Arc<PointTable>> {
        let sets = self.tessellation.resident_wire_sets.borrow();
        let set = sets.get(&key)?;
        let held = Arc::clone(&set.points);
        let document = &self.session.document;
        let point = |handle: Handle| matches!(document.get_entity(handle), Some(EntityType::Point(_)));
        if !self.packs_points_of(spec.block)
            || !deltas.iter().any(|&(handle, _)| held.contains(&handle) || point(handle))
        {
            return Some(held);
        }
        let layout = set.layout.as_ref()?;
        let anno = self.effective_anno(spec.anno_override);
        let avp = self.model_style_viewport(spec.style_viewport);
        let viewport_lt = self.viewport_lt_for(spec.anno_override);
        let nothing_selected = HashSet::default();
        let tessellate = |entity: &EntityType| {
            crate::scene::tessellate_entity_in(
                document,
                &nothing_selected,
                avp,
                spec.bg,
                anno,
                spec.annotation_scale,
                entity,
                None,
                None,
                None,
                viewport_lt.as_ref(),
                self.session.visibility.marks(),
                self.display_options(),
            )
        };
        let mut packer = PointPacker::new(self, &tessellate, spec.bg, avp);
        let mut table = (*held).clone();
        table.set_glyph(packer.glyph());
        let mut finder = table.finder(deltas.iter().map(|&(handle, _)| handle));
        let mut changes = Vec::new();
        deltas.retain(|&(handle, kind)| {
            let in_table = held.contains(&handle);
            if !in_table && !point(handle) {
                return true;
            }
            let shown = (kind != ChangeKind::Removed)
                .then(|| document.get_entity(handle))
                .flatten()
                .filter(|entity| {
                    self.resident_entity_visible_for_walk(
                        entity,
                        spec.block,
                        spec.frozen,
                        spec.annotation_scale,
                        spec.all_visible,
                        layer_walk,
                    )
                });
            let entry = shown.and_then(|entity| packer.entry(&mut table, &mut finder, entity));
            let draws_wires = shown.is_some() && entry.is_none();
            if in_table || entry.is_some() {
                changes.push((handle, entry));
            }
            draws_wires
                || layout.ranges.contains_key(&handle)
                || (entry.is_none() && layout.vacant.contains_key(&handle))
        });
        table.patch(changes);
        #[cfg(test)]
        table.check();
        Some(Arc::new(table))
    }
}

/// The work that the display did, for the work count tests.
#[cfg(any(test, feature = "test-hooks"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisplayWork {
    /// Resident sets assembled whole.
    pub full_builds: u64,
    /// Resident sets brought up to date by a patch.
    pub patches: u64,
    /// Tessellation contexts resolved on this thread (a scan of the
    /// drawing's objects each).
    pub contexts: u64,
}

#[cfg(any(test, feature = "test-hooks"))]
impl Scene {
    /// The counters now. Subtract two readings for the work of a step.
    pub fn display_work(&self) -> DisplayWork {
        DisplayWork {
            full_builds: self.tessellation.resident_full_builds.get(),
            patches: self.tessellation.resident_patch_hits.get(),
            contexts: TESSELLATION_CONTEXTS.with(|count| count.get()) as u64,
        }
    }
}

/// A vacated slot of a resident set: no entity, no geometry, an empty box.
pub(super) fn blank_resident_wire() -> WireModel {
    let mut wire = WireModel::solid(String::new(), Vec::new(), [0.0; 4], false);
    wire.aabb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
    wire
}
