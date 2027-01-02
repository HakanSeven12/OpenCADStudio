//! Resident tessellation sets, the memo runs that share their wires, and the
//! sets parked while another sheet is on screen.

use super::*;

/// Snap points of the solids inside each block definition, by entity.
pub(super) type BlockSolidSnaps =
    HashMap<Handle, Vec<(glam::DVec3, crate::scene::model::wire_model::SnapHint)>>;

/// Mutable assembly metadata for one resident wire set. Keeping entity ranges
/// beside the flat render Vec lets a one-entity edit splice that run directly;
/// rebuilding this directory by grouping every WireModel was the dominant
/// edit-time CPU cost on dense drawings.
#[derive(Clone)]
pub struct ResidentWireSet {
    pub(super) estimated_bytes: usize,
    pub(super) epoch: u64,
    pub(super) gen: u64,
    /// [`resident_touch`] stamp of the last build or reuse: pruning gives up
    /// the least recently used set first.
    pub(super) used: std::cell::Cell<u64>,
    pub(super) wires: Arc<Vec<WireModel>>,
    /// The block's plain points, which have neither a wire, a run in
    /// `layout` nor a memo entry.
    pub(super) points: Arc<point_table::PointTable>,
    pub(super) layout: Option<ResidentWireLayout>,
    /// The block the set draws.
    pub(super) block: Handle,
    /// Neither viewport-frozen layers, a viewport style nor a layer walk
    /// filtered it: every visible entity of `block` is in it.
    pub(super) unfiltered: bool,
    /// [`Scene::resident_wire_family`]: sets of other annotation scales it
    /// can be derived from.
    pub(super) family: u64,
    /// [`Scene::annotation_context`] its annotative content was drawn in.
    pub(super) annotation: (u32, Option<Handle>),
}

impl ResidentWireSet {
    pub(super) fn view(&self) -> WireSet {
        WireSet::new(Arc::clone(&self.wires), Arc::clone(&self.points))
    }

    /// What the set holds, for the budgets that drive eviction.
    pub(super) fn bytes(&self) -> usize {
        self.estimated_bytes + self.points.heap_bytes()
    }
}

/// Monotonic stamp for [`ResidentWireSet::used`].
pub(super) fn resident_touch() -> u64 {
    static TOUCH: AtomicU64 = AtomicU64::new(0);
    TOUCH.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone)]
pub struct ResidentWireLayout {
    /// Entity handles in final submission order. A temporarily hidden entity
    /// remains here with no range so grip commit can restore it in place.
    pub(super) order: Vec<Handle>,
    /// Flat wire range `(start, len)` for each currently visible entity.
    pub(super) ranges: slot_table::RunRanges,
    /// Blanked ranges retained in the flat Vec. Undo/Redo and grip hide/show can
    /// restore a same-shaped entity in place without shifting every later run.
    pub(super) vacant: slot_table::RunRanges,
    /// Number of blank WireModel slots currently retained. Excessive waste
    /// triggers the normal full-build compaction fallback.
    pub(super) tombstoned_wires: usize,
    /// First synthesized marker wire. Markers have no entity handle and remain
    /// at the tail while entity runs are inserted/removed before them.
    pub(super) marker_start: usize,
    pub(super) grip_bounds: Vec<[f32; 4]>,
}

/// One memoized entity tessellation.
#[derive(Clone)]
pub enum MemoRun {
    /// The wires themselves: an entity with no run in the backing set
    /// (hidden, or tessellated after the set was built).
    Owned(Arc<Vec<WireModel>>),
    /// Still valid, and the same wires the backing resident set holds for the
    /// entity at `start..start + len`, so they are kept once instead of twice
    /// (#1542). The run carries its slots itself: the backing keeps no range
    /// directory of its own beside the memo's (#4429).
    InSet { start: u32, len: u32 },
    /// Tessellated into the resident set being built, which becomes the
    /// backing when it is done; until then the run reads as a miss.
    Pending,
}

impl MemoRun {
    /// An `InSet` run over the resident slots `(start, len)`; `None` for a
    /// range past what the run stores, which the caller then keeps no run for.
    pub fn in_set((start, len): (usize, usize)) -> Option<MemoRun> {
        Some(MemoRun::InSet {
            start: u32::try_from(start).ok()?,
            len: u32::try_from(len).ok()?,
        })
    }

    /// The slots of an `InSet` run in `set`, when they are all there.
    pub(super) fn slots(start: u32, len: u32, set: &[WireModel]) -> Option<&[WireModel]> {
        let start = start as usize;
        set.get(start..start.checked_add(len as usize)?)
    }
}

/// The resident set `MemoRun::InSet` runs live in. Held weakly so the set
/// stays uniquely owned and can be patched in place; `keep` holds a set an
/// abandoned patch took apart until the following full build has read it.
#[derive(Clone, Default)]
pub struct MemoBacking {
    pub(super) set: std::sync::Weak<Vec<WireModel>>,
    pub(super) keep: Option<Arc<Vec<WireModel>>>,
}

/// A resident memo kept aside while the background it was built under is not
/// the one shown: Model and a sheet each keep theirs, where a switch dropped
/// every reference, dimension and table run (38k of 94k entities on a large
/// sheet set) and re-tessellated them on the first build after it.
#[derive(Clone)]
pub struct ParkedMemo {
    pub(super) memo: slot_table::MemoRuns,
    pub(super) backing: MemoBacking,
    /// The content generation of the backing set when parked; its `InSet`
    /// runs are read back only from that very content.
    pub(super) backing_gen: Option<u64>,
    pub(super) parts: (u64, u64, u64),
    pub(super) atlas: u64,
    pub(super) complex_lt: u64,
    pub(super) epoch: u64,
    pub(super) drops: u64,
}

/// The content generation of the resident set `backing` reads from, if that
/// set is still one of `sets`.
pub(super) fn backing_gen(sets: &HashMap<u64, ResidentWireSet>, backing: &MemoBacking) -> Option<u64> {
    let set = backing.set.as_ptr();
    (backing.set.strong_count() > 0)
        .then(|| sets.values().find(|candidate| std::ptr::eq(Arc::as_ptr(&candidate.wires), set)))
        .flatten()
        .map(|candidate| candidate.gen)
}

/// [`Memos::instanced_fills`]: the walk's inputs, the scale apart.
#[derive(Clone)]
pub(crate) struct InstancedFills {
    pub(crate) epoch: u64,
    pub(crate) scale: Option<Handle>,
    pub(crate) fills: Arc<Vec<(Handle, HatchModel)>>,
    /// The model's fills with nothing frozen: what the Model tab and every
    /// viewport freezing nothing draw, and what one freezing layers derives
    /// its fills from. Kept over a layout switch and over the memo's bound.
    pub(crate) model: bool,
}

/// A memoized run resolved to its wires.
pub enum MemoHit {
    Owned(Arc<Vec<WireModel>>),
    Slice(Arc<Vec<WireModel>>, usize, usize),
}

impl MemoHit {
    pub(super) fn wires(&self) -> &[WireModel] {
        match self {
            MemoHit::Owned(wires) => wires,
            MemoHit::Slice(set, start, len) => &set[*start..*start + *len],
        }
    }
}

/// Hands the set an abandoned resident patch was taking apart back to the
/// memo, whose `InSet` runs still read from it.
pub(super) struct ReclaimOnDecline<'a> {
    pub(super) scene: &'a Scene,
    pub(super) wires: Option<Vec<WireModel>>,
    pub(super) backed: bool,
}

impl Drop for ReclaimOnDecline<'_> {
    fn drop(&mut self) {
        if let Some(wires) = self.wires.take() {
            if self.backed {
                self.scene.keep_memo_backing(wires);
            }
        }
    }
}

/// Kill-switch: `OCS_NO_RESIDENT_MEMO` reverts the resident set to the old
/// full re-tessellation on every edit, in case a mutation site is ever found
/// that edits geometry without dropping its handle from the memo.
pub(super) fn resident_memo_enabled() -> bool {
    static EN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EN.get_or_init(|| std::env::var("OCS_NO_RESIDENT_MEMO").is_err())
}

/// Kill-switch: `OCS_NO_RESIDENT_PATCH` assembles every resident set in full
/// after each edit instead of patching the changed entities into it, so a
/// patched frame can be compared with a full build.
pub(super) fn resident_patch_enabled() -> bool {
    static EN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *EN.get_or_init(|| std::env::var("OCS_NO_RESIDENT_PATCH").is_err())
}

impl Scene {
    /// Takes the parked memo as the live one, none being live, when it was
    /// parked under background `bg` and the journal can bring it up to date.
    /// Returns the guard parts it stands at.
    pub(super) fn adopt_parked_memo(&self, bg: u64) -> Option<(u64, u64, u64)> {
        let t = &self.tessellation;
        let parked = t.parked_resident_memo.borrow_mut().take()?;
        if parked.parts.2 != bg || parked.drops != t.resident_memo_drops.get() {
            *t.parked_resident_memo.borrow_mut() = Some(parked);
            return None;
        }
        let changes = if parked.epoch == self.epochs.geometry_epoch {
            Vec::new()
        } else {
            match self.replay_since(parked.epoch) {
                Some(changes) => changes,
                None => {
                    *t.parked_resident_memo.borrow_mut() = Some(parked);
                    return None;
                }
            }
        };
        Some(self.install_unparked_memo(*parked, &changes))
    }

    /// Makes `parked` the live memo, less the runs `changes` and the dirty
    /// dependants reach. Returns the guard parts it stands at.
    fn install_unparked_memo(
        &self,
        mut parked: ParkedMemo,
        changes: &[(Handle, ChangeKind)],
    ) -> (u64, u64, u64) {
        let t = &self.tessellation;
        for (handle, _) in changes {
            parked.memo.remove(handle);
        }
        for handle in self.caches.dependency_dirty.borrow().iter() {
            parked.memo.remove(handle);
        }
        // `InSet` runs are read back only from the content they were parked
        // over: a set patched since may have moved them.
        let current_gen = t
            .resident_wire_sets
            .try_borrow()
            .ok()
            .and_then(|sets| backing_gen(&sets, &parked.backing));
        if parked.backing_gen.is_none() || current_gen != parked.backing_gen {
            parked.backing = MemoBacking::default();
        }
        crate::perf_record!(
            "[perf] memo-unpark runs={} changes={} backing={}",
            parked.memo.len(),
            changes.len(),
            parked.backing.set.strong_count() > 0
        );
        *t.resident_tess_memo.borrow_mut() = parked.memo;
        *t.resident_memo_backing.borrow_mut() = parked.backing;
        t.resident_tess_atlas.set(parked.atlas);
        t.resident_tess_complex_lt.set(parked.complex_lt);
        parked.parts
    }

    /// The background a resident build tessellates under moved: park the live
    /// memo, and take back the one parked under the new background when the
    /// journal can still bring it up to date. Returns the guard parts the live
    /// memo now stands at, for the partial drops that follow.
    pub(super) fn swap_resident_memo_for_bg(&self, bg: u64, current: (u64, u64, u64)) -> (u64, u64, u64) {
        let t = &self.tessellation;
        let drops = t.resident_memo_drops.get();
        let parked = t.parked_resident_memo.borrow_mut().take();
        let unparked = parked
            .filter(|parked| parked.parts.2 == bg && parked.drops == drops)
            .and_then(|parked| {
                let changes = if parked.epoch == self.epochs.geometry_epoch {
                    Vec::new()
                } else {
                    self.replay_since(parked.epoch)?
                };
                Some((parked, changes))
            });
        let sets = t.resident_wire_sets.try_borrow().ok();
        let gen_of = |backing: &MemoBacking| sets.as_deref().and_then(|sets| backing_gen(sets, backing));
        let (memo, backing) = if unparked.is_some() {
            (
                std::mem::take(&mut *t.resident_tess_memo.borrow_mut()),
                std::mem::take(&mut *t.resident_memo_backing.borrow_mut()),
            )
        } else {
            (t.resident_tess_memo.borrow().clone(), t.resident_memo_backing.borrow().clone())
        };
        let live = ParkedMemo {
            backing_gen: gen_of(&backing),
            memo,
            backing,
            parts: current,
            atlas: t.resident_tess_atlas.get(),
            complex_lt: t.resident_tess_complex_lt.get(),
            epoch: self.epochs.geometry_epoch,
            drops,
        };
        drop(sets);
        let parts = match unparked {
            Some((parked, changes)) => self.install_unparked_memo(*parked, &changes),
            None => current,
        };
        *t.parked_resident_memo.borrow_mut() = Some(Box::new(live));
        parts
    }

    /// Runs the live resident memo just lost past the journal, gone from the
    /// parked one too.
    pub(crate) fn forget_parked_memo_runs<'a>(&self, handles: impl IntoIterator<Item = &'a Handle>) {
        if let Some(parked) = self.tessellation.parked_resident_memo.borrow_mut().as_mut() {
            for handle in handles {
                parked.memo.remove(handle);
            }
        }
    }

    /// The resident memo lost runs the geometry journal does not name: a
    /// parked memo can no longer be brought up to date.
    /// A reference's runs bake its members' ranks from the depth map, so a
    /// rebuild of the map that moved depths without an edit of the reference
    /// (a pasted block's members after BCLOSE, #5167) drops both memos, as a
    /// geometry bump does. Rare: incremental adds keep every depth.
    pub(crate) fn drop_memos_for_moved_depths(&self) {
        self.draw_depth_map();
        let generation = self.draw_depth_generation();
        if self.tessellation.memo_depth_generation.replace(generation) != generation {
            self.tessellation.tess_memo.borrow_mut().clear();
            self.tessellation.resident_tess_memo.borrow_mut().clear();
            *self.tessellation.resident_memo_backing.borrow_mut() = MemoBacking::default();
            self.note_resident_memo_drop();
        }
    }

    pub(crate) fn note_resident_memo_drop(&self) {
        let drops = &self.tessellation.resident_memo_drops;
        drops.set(drops.get() + 1);
        self.tessellation.parked_resident_memo.borrow_mut().take();
    }

    /// Drop the memoized runs whose tessellation follows the annotation scale
    /// (annotative objects, hatches, complex linetypes, and the references
    /// placing them), as a CANNOSCALE change invalidates them.
    pub(super) fn drop_memo_runs_of_annotation(&self, memo: &mut slot_table::MemoRuns) {
        if memo.is_empty() {
            return;
        }
        let before = memo.len();
        if let Some(index) = self.caches.dependency_index_cache.borrow().as_ref() {
            for handle in index.annotation_wires.renders() {
                memo.remove(&handle);
            }
            for handle in self.caches.dependency_dirty.borrow().iter() {
                memo.remove(handle);
            }
            crate::perf_record!(
                "[perf] memo-anno-drop indexed=true dropped={} of {before}",
                before - memo.len()
            );
            return;
        }
        // No index at hand (an edit dropped it): decide from each object
        // rather than rebuilding the index, which took 600 ms on a layout
        // switch. Anything drawn through a block may hold annotative
        // members, so all of those go, as the index's block users would.
        let document = &self.session.document;
        let complex_possible = crate::catalog::linetypes::defines_complex_lt(document);
        let mut complex: std::collections::HashMap<&str, bool> = std::collections::HashMap::new();
        memo.retain(|handle, _| {
            let Some(entity) = document.get_entity(*handle) else {
                return false;
            };
            if matches!(
                entity,
                EntityType::Insert(_)
                    | EntityType::Dimension(_)
                    | EntityType::MultiLeader(_)
                    | EntityType::Table(_)
                    | EntityType::Solid3D(_)
                    | EntityType::Surface(_)
                    | EntityType::Hatch(_)
                    | EntityType::MLine(_)
            ) || crate::entities::arch::places_blocks(entity)
                || crate::scene::annotative::is_annotative(document, entity)
                || self.scale_reaches_plain_object(entity)
            {
                return false;
            }
            if complex_possible {
                let name = view::render::linetype_name_for_viewport(document, entity, None);
                let is_complex = *complex.entry(name).or_insert_with(|| {
                    crate::catalog::linetypes::resolve_complex_lt(document, name).is_some()
                });
                if is_complex {
                    return false;
                }
            }
            true
        });
        crate::perf_record!(
            "[perf] memo-anno-drop indexed=false dropped={} of {before}",
            before - memo.len()
        );
    }
}
