//! Patching the resident wires in place after an edit.

use super::*;

/// A copy of the wires of each changed object, for the GPU.
type GpuRuns = HashMap<Handle, Arc<Vec<WireModel>>>;

/// Why a resident set is not patched, named in the performance log.
type Declined = &'static str;

/// How a patch stands to the shared tessellation memo.
struct MemoUse {
    /// The set draws in a viewport's own style: the memo has no part in it.
    styled: bool,
    /// The patched set will hold the very runs of the memo.
    shareable: bool,
    /// The memo's `InSet` runs read from the set being patched.
    backed_here: bool,
    /// The memo's runs were built under this set's display context.
    context_here: bool,
    /// ... and with the glyph atlas as it is now, so they can be taken as is.
    reusable: bool,
}

/// The set a patch starts from.
struct PatchBase {
    epoch: u64,
    backed_here: bool,
    /// What copying the wire headers takes, while another reader holds them.
    shared_header_bytes: usize,
    objects: usize,
}

/// A patch that may go ahead: the set, what it changes and how.
struct PatchJob<'s> {
    key: u64,
    spec: &'s ViewSpec<'s>,
    styled: bool,
    shareable: bool,
    backed_here: bool,
    deriving: bool,
    /// Keep the slots of what is hidden, for when it is shown again.
    preserve_hidden: bool,
    layer_walk: Option<&'s HashSet<Handle>>,
    deltas: Vec<(Handle, ChangeKind)>,
    points: Arc<PointTable>,
    started: iced::time::Instant,
}

/// Tessellates single entities as a full build of a view's set does: no
/// selection, no cull, no level of detail.
struct RunTessellator<'s> {
    document: &'s Document,
    nothing_selected: HashSet<Handle>,
    viewport: Option<Handle>,
    bg: [f32; 4],
    anno: f32,
    annotation_scale: Option<Handle>,
    viewport_lt: Option<viewport_walk::ViewportLt>,
    marks: ocs_session::EntityMarks<'s>,
    options: cache::block_cache::DisplayOptions,
}

impl<'s> RunTessellator<'s> {
    fn new(scene: &'s Scene, spec: &ViewSpec) -> Self {
        Self {
            document: &scene.session.document,
            nothing_selected: HashSet::default(),
            viewport: scene.model_style_viewport(spec.style_viewport),
            bg: spec.bg,
            anno: scene.effective_anno(spec.anno_override),
            annotation_scale: spec.annotation_scale,
            viewport_lt: scene.viewport_lt_for(spec.anno_override),
            marks: scene.session.visibility.marks(),
            options: scene.display_options(),
        }
    }

    fn run(
        &self,
        entity: &EntityType,
        block_cache: Option<&cache::block_cache::BlockCache>,
    ) -> Vec<WireModel> {
        crate::scene::tessellate_entity_in(
            self.document,
            &self.nothing_selected,
            self.viewport,
            self.bg,
            self.anno,
            self.annotation_scale,
            entity,
            block_cache,
            None,
            None,
            self.viewport_lt.as_ref(),
            self.marks,
            self.options,
        )
    }
}

/// The view a patched set is drawn for.
struct PatchView<'s> {
    scene: &'s Scene,
    spec: &'s ViewSpec<'s>,
    layer_walk: Option<&'s HashSet<Handle>>,
    /// The set is made from that of another annotation scale.
    deriving: bool,
    /// When the patch began.
    started: iced::time::Instant,
    tessellator: RunTessellator<'s>,
    block_cache: std::cell::OnceCell<Arc<cache::block_cache::BlockCache>>,
    block_cache_time: std::cell::Cell<std::time::Duration>,
}

/// The new wires of the changed entities.
struct FreshRuns {
    runs: HashMap<Handle, Vec<WireModel>>,
    visible: HashSet<Handle>,
    from_memo: usize,
    made_ahead: usize,
    /// Those made ahead included.
    tessellated: usize,
    /// When the last one was tessellated, from the start of the patch.
    done: std::time::Duration,
}

impl<'s> PatchView<'s> {
    fn new(
        scene: &'s Scene,
        spec: &'s ViewSpec<'s>,
        layer_walk: Option<&'s HashSet<Handle>>,
        deriving: bool,
        started: iced::time::Instant,
    ) -> Self {
        Self {
            scene,
            spec,
            layer_walk,
            deriving,
            started,
            tessellator: RunTessellator::new(scene, spec),
            block_cache: std::cell::OnceCell::new(),
            block_cache_time: std::cell::Cell::new(std::time::Duration::ZERO),
        }
    }

    fn block_cache(&self) -> &cache::block_cache::BlockCache {
        self.block_cache.get_or_init(|| {
            let started = iced::time::Instant::now();
            let cache = self.scene.block_cache_arc_for(
                self.spec.annotation_scale,
                self.spec.all_visible,
                self.spec.style_viewport,
            );
            self.block_cache_time.set(started.elapsed());
            cache
        })
    }

    fn shows(&self, entity: &EntityType) -> bool {
        self.scene.resident_entity_visible_for_walk(
            entity,
            self.spec.block,
            self.spec.frozen,
            self.spec.annotation_scale,
            self.spec.all_visible,
            self.layer_walk,
        )
    }

    /// A new run can only go in at the tail (see the placement below). A
    /// new entity that the order update below will list before a run this
    /// patch leaves alone therefore declines the patch, unless it is
    /// hidden or draws nothing. One such entity is enough to tell, before
    /// every changed entity is looked up and tessellated for a patch that
    /// will not go in: undoing an erase the set had since been built again
    /// without spent 0.6 s on 100,000 of them, and the full build then
    /// tessellated them again.
    fn needs_a_middle_run(
        &self,
        layout: &ResidentWireLayout,
        deltas: &[(Handle, ChangeKind)],
    ) -> bool {
        let scene = self.scene;
        let has_run = |handle: &Handle| {
            layout.ranges.contains_key(handle) || layout.vacant.contains_key(handle)
        };
        let is_new = |&(handle, kind): &(Handle, ChangeKind)| {
            !matches!(kind, ChangeKind::Removed) && !has_run(&handle)
        };
        if deltas.iter().any(is_new) {
            let changed: HashSet<Handle> = deltas.iter().map(|&(handle, _)| handle).collect();
            let cache = scene.caches.sort_cache.borrow();
            let sort_map = cache.as_ref().and_then(|(_, index)| index.get(&self.spec.block));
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
                    let Some(entity) = scene.session.document.get_entity(handle) else {
                        continue;
                    };
                    if !self.shows(entity) {
                        continue;
                    }
                    scene.tessellation.resident_patch_tessellated
                        .set(scene.tessellation.resident_patch_tessellated.get() + 1);
                    let cache = scene.tessellation_needs_cache(entity).then(|| self.block_cache());
                    if !self.tessellator.run(entity, cache).is_empty() {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// The wires of the changed entities the view shows, from the memo where
    /// it still has them. What is tessellated goes into the memo.
    fn fresh_runs(
        &self,
        layout: &ResidentWireLayout,
        owned: &[WireModel],
        deltas: &[(Handle, ChangeKind)],
        points: &PointTable,
        memo: &MemoUse,
    ) -> FreshRuns {
        let scene = self.scene;
        let mut runs: HashMap<Handle, Vec<WireModel>> = HashMap::default();
        let mut memo_updates: Vec<(Handle, MemoRun)> = Vec::new();
        let mut visible: HashSet<Handle> = HashSet::default();
        let mut from_memo = 0usize;
        // What is tessellated afresh, in groups that run side by side. The
        // references to one block share a group and keep their order in it,
        // so the block's full run still goes to the one that held it; any
        // other entity is a group of its own.
        let mut groups: Vec<Vec<(Handle, &EntityType)>> = Vec::new();
        let mut group_of_block: HashMap<&str, usize> = HashMap::default();
        let mut made_ahead: Vec<(Handle, Vec<WireModel>)> = Vec::new();
        for (h, kind) in &tessellation_order(layout, deltas) {
            if matches!(kind, ChangeKind::Removed) {
                continue;
            }
            // Drawn from the table now: the run it had goes.
            if points.contains(h) {
                continue;
            }
            let Some(e) = scene.session.document.get_entity(*h) else {
                continue;
            };
            if !self.shows(e) {
                continue;
            }
            visible.insert(*h);
            if let Some(mut faded) = self.memo_run(*h, layout, owned, memo) {
                // A run kept across a background change (see
                // `tess_memo_guard_parts`) carries the colours of the
                // background it was built under: redo them from the raw ones.
                crate::scene::view::render::resolve_colors_for_bg(&mut faded, self.spec.bg);
                scene.apply_refedit_fade(&mut faded, self.spec.bg);
                runs.insert(*h, faded);
                from_memo += 1;
                continue;
            }
            if self.deriving && matches!(e, EntityType::Insert(_)) {
                if let Some(run) = scene.run_made_ahead(*h, self.spec) {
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
                .any(|&(_, entity)| scene.tessellation_needs_cache(entity))
                .then(|| self.block_cache());
            let tessellator = &self.tessellator;
            groups
                .par_iter()
                .flat_map_iter(move |group| group.iter().map(move |&(h, e)| (h, tessellator.run(e, cache))))
                .collect()
        };
        let done = self.started.elapsed();
        let ahead_runs = made_ahead.len();
        let tessellated = tessellated.into_iter().map(|(h, raw)| (h, raw, false));
        for (h, mut raw, ahead) in tessellated.chain(made_ahead.into_iter().map(|(h, raw)| (h, raw, true))) {
            // Solid B-rep corners snap via the mesh edge list (their wire
            // path is an empty shell). Enrich before the memo/assembly split
            // so both share the same snap-bearing wires.
            // A run made ahead has all three in what it keeps.
            if !ahead {
                scene.attach_solid_snaps(h, &mut raw);
                raw.iter_mut().for_each(WireModel::compact_resident_geometry);
                scene.share_plain_geometry(h, &mut raw);
            }
            // A set the memo shares its runs with holds these wires as they
            // are: the memo is bound to it below and needs no copy of its
            // own. Should the patch decline first, a pending entry counts as
            // a miss and the full build tessellates the entity again.
            memo_updates.push((
                h,
                if memo.shareable {
                    MemoRun::Pending
                } else {
                    MemoRun::Owned(Arc::new(raw.clone()))
                },
            ));
            let mut faded = raw;
            scene.apply_refedit_fade(&mut faded, self.spec.bg);
            runs.insert(h, faded);
        }
        // After the memo took its copies: those serve views without a walk.
        if let Some(walk) = self.layer_walk {
            for run in runs.values_mut() {
                *run = scene.without_walked_out_members(std::mem::take(run), walk);
            }
        }
        let tessellated = memo_updates.len();
        scene.tessellation.resident_patch_tessellated
            .set(scene.tessellation.resident_patch_tessellated.get() + tessellated as u64);
        // A copy of its own built under another context than the memo's
        // would be taken back by a build under the memo's.
        if !memo.styled && (memo.shareable || memo.context_here) {
            let mut kept = scene.tessellation.resident_tess_memo.borrow_mut();
            for (h, run) in memo_updates {
                kept.insert(h, run);
            }
        }
        FreshRuns {
            runs,
            visible,
            from_memo,
            made_ahead: ahead_runs,
            tessellated,
            done,
        }
    }

    /// The run the memo keeps for `h`. Every geometry edit drops its handle's
    /// memo entry, so an entry that survived its delta marks a visibility-only
    /// change: its wires come back from the memo, provided it was built under
    /// this display context.
    fn memo_run(
        &self,
        h: Handle,
        layout: &ResidentWireLayout,
        owned: &[WireModel],
        memo: &MemoUse,
    ) -> Option<Vec<WireModel>> {
        if !memo.reusable {
            return None;
        }
        let kept = self.scene.tessellation.resident_tess_memo.borrow();
        match kept.get(&h)? {
            MemoRun::Owned(wires) => Some(wires.as_ref().clone()),
            MemoRun::InSet { .. } if memo.backed_here => {
                let &(start, len) = layout.ranges.get(&h)?;
                let (start, len) = (start as usize, len as usize);
                owned.get(start..start + len).map(<[WireModel]>::to_vec)
            }
            run => self
                .scene
                .resolve_memo_run(run)
                .map(|hit| hit.wires().to_vec()),
        }
    }
}

/// The changed entities, longest old runs first.
///
/// References to a block re-expanded after its definition changed
/// share one prototype: the first one comes back with the full run
/// and the others as a stub of it. Longest runs first gives the full
/// run back to the reference whose slots held it; in the journal's
/// order another reference could get it and grow past its slots.
fn tessellation_order(
    layout: &ResidentWireLayout,
    deltas: &[(Handle, ChangeKind)],
) -> Vec<(Handle, ChangeKind)> {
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
    decorated.into_iter().map(|(_, _, handle, kind)| (handle, kind)).collect()
}

/// The changed entities in the order their runs go into the set.
struct Placement {
    changes: Vec<(Handle, ChangeKind)>,
    /// How many of them, all at the front, the set already knows.
    known: usize,
    new_handles: HashSet<Handle>,
    /// Where in the order the new entities start at the earliest.
    from: usize,
}

impl Placement {
    /// A new run can only go in at the tail, so the new entities are placed
    /// last and in the order of the list: each one then goes in behind the
    /// one before it. In the journal's order, which is no order, the second
    /// of two new entities could come first, leave the other with a run
    /// after its place, and send the whole set to a full build.
    fn new(
        layout: &ResidentWireLayout,
        deltas: &[(Handle, ChangeKind)],
        append_start: Option<usize>,
    ) -> Self {
        let from = append_start.unwrap_or(0);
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
        let mut changes: Vec<(Handle, ChangeKind)> = deltas
            .iter()
            .copied()
            .filter(|(handle, _)| !new_handles.contains(handle))
            .collect();
        let known = changes.len();
        {
            let mut new_in_order: Vec<(usize, Handle, ChangeKind)> = Vec::new();
            if !new_handles.is_empty() {
                let kinds: HashMap<Handle, ChangeKind> = deltas.iter().copied().collect();
                for (offset, handle) in layout.order[from..].iter().enumerate() {
                    if new_handles.contains(handle) {
                        new_in_order.push((from + offset, *handle, kinds[handle]));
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
            changes.extend(missing);
            changes.extend(new_in_order.iter().map(|&(_, handle, kind)| (handle, kind)));
        }
        Self { changes, known, new_handles, from }
    }

    /// For each new entity, where the next run after its place starts, or
    /// `None` at the tail.
    fn next_run_starts(&self, layout: &ResidentWireLayout) -> HashMap<Handle, Option<usize>> {
        let mut after = None;
        let mut starts = HashMap::default();
        for listed in layout.order[self.from..].iter().rev() {
            if self.new_handles.contains(listed) {
                starts.insert(*listed, after);
            } else if let Some(range) = layout.ranges.get(listed) {
                after = Some(range.0 as usize);
            }
        }
        starts
    }
}

/// Puts changed runs into the flat wires of a set and keeps its layout and the
/// edits of the handle index in step.
struct RunPlacer<'a> {
    owned: &'a mut Vec<WireModel>,
    layout: &'a mut ResidentWireLayout,
    index_edits: Vec<WireIndexEdit>,
}

impl RunPlacer<'_> {
    /// Put a run in behind all entity runs.
    fn append(&mut self, handle: Handle, new_run: Vec<WireModel>) -> Result<(), Declined> {
        let new_len = new_run.len();
        let insertion = self.layout.marker_start;
        let (Ok(ins_u32), Ok(new_len_u32)) = (u32::try_from(insertion), u32::try_from(new_len))
        else {
            return Err("range-overflow");
        };
        self.index_edits.push(WireIndexEdit {
            handle,
            start: insertion,
            old_len: 0,
            new_len,
            visible: true,
        });
        self.owned.splice(insertion..insertion, new_run);
        self.layout.marker_start += new_len;
        self.layout.ranges.insert(handle, (ins_u32, new_len_u32));
        Ok(())
    }

    /// Blank the slots of an entity that is no longer drawn. With `memo`, its
    /// memo run lives in these slots: it moves out as they are blanked, for
    /// when it is shown again.
    fn hide(
        &mut self,
        handle: Handle,
        (start_u32, old_len_u32): (u32, u32),
        memo: Option<&RefCell<slot_table::MemoRuns>>,
    ) -> Result<(), Declined> {
        let (start, old_len) = (start_u32 as usize, old_len_u32 as usize);
        if start + old_len > self.layout.marker_start {
            return Err("hide-outside-entity-runs");
        }
        let blank = blank_resident_wire;
        let mut moved_out = false;
        if let Some(memo) = memo {
            if let Some(run) = memo.borrow_mut().get_mut(&handle) {
                if matches!(run, MemoRun::InSet { .. }) {
                    *run = MemoRun::Owned(Arc::new(
                        self.owned[start..start + old_len]
                            .iter_mut()
                            .map(|slot| std::mem::replace(slot, blank()))
                            .collect(),
                    ));
                    moved_out = true;
                }
            }
        }
        if !moved_out {
            for slot in &mut self.owned[start..start + old_len] {
                *slot = blank();
            }
        }
        self.layout.vacant.insert(handle, (start_u32, old_len_u32));
        self.layout.tombstoned_wires = self.layout.tombstoned_wires.saturating_add(old_len);
        self.index_edits.push(WireIndexEdit {
            handle,
            start,
            old_len,
            new_len: old_len,
            visible: false,
        });
        Ok(())
    }

    /// Fill the blank slots of an entity shown again.
    fn restore(
        &mut self,
        handle: Handle,
        (start_u32, vacant_len_u32): (u32, u32),
        new_run: Vec<WireModel>,
    ) -> Result<(), Declined> {
        let new_len = new_run.len();
        let (start, vacant_len) = (start_u32 as usize, vacant_len_u32 as usize);
        if start + vacant_len > self.layout.marker_start {
            return Err("restore-outside-entity-runs");
        }
        if vacant_len != new_len {
            // Shown again with a different shape: its blank slots stay
            // blank (already counted as tombstones) and the run goes
            // in at the end, as a grown run does below.
            return self.append(handle, new_run);
        }
        for (slot, wire) in self.owned[start..start + vacant_len].iter_mut().zip(new_run) {
            *slot = wire;
        }
        self.layout.ranges.insert(handle, (start_u32, vacant_len_u32));
        self.layout.tombstoned_wires = self.layout.tombstoned_wires.saturating_sub(vacant_len);
        self.index_edits.push(WireIndexEdit {
            handle,
            start,
            old_len: vacant_len,
            new_len,
            visible: true,
        });
        Ok(())
    }

    /// Put the new run of an entity that is drawn in place of its old one.
    fn replace(
        &mut self,
        handle: Handle,
        (start_u32, old_len_u32): (u32, u32),
        mut new_run: Vec<WireModel>,
    ) -> Result<(), Declined> {
        let new_len = new_run.len();
        let (start, old_len) = (start_u32 as usize, old_len_u32 as usize);
        if start + old_len > self.layout.marker_start || self.layout.marker_start > self.owned.len() {
            return Err("run-outside-entity-runs");
        }
        // A shorter run that is not the last one keeps all its slots,
        // so no later run moves and the handle index stays as it is:
        // switching a layer off inside a block shortens every
        // reference to that block, all through the set. The unused
        // slots hold blank wires under the entity's name, with the
        // default unbounded box: a window selection passes over such
        // a wire, where an empty box would leave the entity out.
        if new_len < old_len && start + old_len != self.layout.marker_start {
            let name = crate::display::wire_model::WireName::from_handle(handle);
            new_run.resize_with(old_len, || {
                WireModel::solid_named(name.clone(), Vec::new(), [0.0; 4], false)
            });
        }
        if old_len == new_run.len() {
            for (slot, wire) in self.owned[start..start + old_len].iter_mut().zip(new_run) {
                *slot = wire;
            }
            self.layout.ranges.insert(handle, (start_u32, old_len_u32));
            return Ok(());
        }
        // A run that grows anywhere but at the end moves to the end:
        // its old slots are blanked (counted toward compaction) and
        // no other run shifts. Drawing order comes from each entity's
        // draw depth, not its place in the set. Declining here rebuilt
        // the whole drawing whenever a layer change regrew the
        // references to a block (1.1 s on a 500k-entity sheet).
        if start + old_len != self.layout.marker_start {
            if u32::try_from(self.layout.marker_start).is_err() || u32::try_from(new_len).is_err() {
                return Err("range-overflow");
            }
            for slot in &mut self.owned[start..start + old_len] {
                *slot = blank_resident_wire();
            }
            self.layout.tombstoned_wires = self.layout.tombstoned_wires.saturating_add(old_len);
            self.index_edits.push(WireIndexEdit {
                handle,
                start,
                old_len,
                new_len: old_len,
                visible: false,
            });
            return self.append(handle, new_run);
        }
        let Ok(new_len_u32) = u32::try_from(new_len) else {
            return Err("range-overflow");
        };
        self.index_edits.push(WireIndexEdit {
            handle,
            start,
            old_len,
            new_len,
            visible: true,
        });
        self.owned.splice(start..start + old_len, new_run);
        let delta = new_len as isize - old_len as isize;
        self.layout.marker_start = (self.layout.marker_start as isize + delta) as usize;
        self.layout.ranges.insert(handle, (start_u32, new_len_u32));
        Ok(())
    }
}

impl Scene {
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
        match self.resident_patch(key, spec, derived) {
            Ok(set) => Some(set),
            Err(reason) => {
                // Each early exit here costs a full wire assembly, so say which one.
                if crate::perf::enabled() {
                    crate::perf_record!("[perf] resident-patch-skip reason={reason}");
                }
                None
            }
        }
    }

    fn resident_patch(
        &self,
        key: u64,
        spec: &ViewSpec,
        derived: Option<Vec<(Handle, ChangeKind)>>,
    ) -> Result<WireSet, Declined> {
        let ViewSpec { block, frozen: frozen_layers, style_viewport, .. } = *spec;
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
        let deriving = derived.is_some();
        let base = self.patch_base(key, shareable, deriving)?;
        let layer_walk = self.render_space_layer_walk(block, style_viewport);
        let mut deltas = self.replay_since(base.epoch).ok_or("journal-too-old")?;
        // A set seeded from another scale's: the objects that scale reaches.
        if let Some(derived) = derived {
            let seen: HashSet<Handle> = deltas.iter().map(|(handle, _)| *handle).collect();
            deltas.extend(derived.into_iter().filter(|(handle, _)| !seen.contains(handle)));
        }
        if !deriving && self.only_on_other_sheets(block, &deltas) {
            return self.untouched_set(key, deltas.len()).ok_or("no-entry");
        }
        // More objects added than the set holds (a DGN import of 180k objects
        // into a nearly empty drawing) patch slower than a full build: each
        // is tessellated on its own and placed into the old layout, 5.4 s
        // against 2.4 s for that import. Objects shown again (a layer turned
        // on) keep their wires and still patch.
        const BULK_CHANGE: usize = 4096;
        if !deriving && deltas.len() > BULK_CHANGE {
            let added = deltas.iter().filter(|(_, kind)| *kind == ChangeKind::Added).count();
            if added > BULK_CHANGE && added > base.objects {
                return Err("bulk-change");
            }
        }
        // The plain points among the changes go to the set's table, and only
        // what draws wires is left to patch.
        let points = self.patch_points(key, spec, layer_walk, &mut deltas).ok_or("no-entry")?;
        if deltas.is_empty() {
            return self.set_with_points(key, points, t_patch).ok_or("no-entry");
        }
        let visibility_only = self.visibility_changes_only_since(base.epoch);
        let preserve_hidden = visibility_only && !Self::low_memory_viewing();
        let shared_header_bytes = self.headers_still_shared(key, base.shared_header_bytes);
        // A background index can briefly own the old list. For a small edit
        // and a bounded list, copy the wire headers and keep their geometry
        // shared so this edit can still patch the existing GPU buffers.
        if !deriving
            && shared_header_bytes != 0
            && (shared_header_bytes > (24 << 20) || (deltas.len() > 256 && !preserve_hidden))
        {
            return Err("shared-wire-budget");
        }

        self.patch_taken_set(PatchJob {
            key,
            spec,
            styled,
            shareable,
            backed_here: base.backed_here,
            deriving,
            preserve_hidden,
            layer_walk,
            deltas,
            points,
            started: t_patch,
        })
    }

    /// Take the set of `job` apart, replace the runs of the changed entities
    /// and keep it again.
    fn patch_taken_set(&self, job: PatchJob) -> Result<WireSet, Declined> {
        let PatchJob {
            key,
            spec,
            styled,
            shareable,
            backed_here,
            deriving,
            preserve_hidden,
            layer_walk,
            deltas,
            points,
            started: t_patch,
        } = job;
        let ViewSpec { block, style_viewport, .. } = *spec;
        // Take ownership of the cached assembly where possible.
        // `prev_gen` is the content id the GPU currently holds for this set — the
        // base the wire-arena patch replays from.
        let (prev_gen, estimated_bytes, owned, mut layout) =
            self.take_resident_set(key).ok_or("no-entry")?;
        // Every early return below abandons the patch; the memo's `InSet`
        // runs then still need this set, so the guard hands it back.
        let mut reclaim = ReclaimOnDecline {
            scene: self,
            wires: Some(owned),
            backed: backed_here,
        };
        let owned = reclaim.wires.as_mut().ok_or("no-wires")?;
        if layout.marker_start > owned.len() {
            return Err("layout-past-wires");
        }

        // Re-tessellate the changed entities, replicating the full build's exact
        // context (anno derivation, empty selection, no cull / no LOD). Faded
        // copy goes into the assembly; the raw copy refreshes the memo, matching
        // wires_for_block_culled (memo stores pre-fade wires).
        let tess_started = t_patch.elapsed();
        let view = PatchView::new(self, spec, layer_walk, deriving, t_patch);
        self.drop_memos_for_moved_depths();
        let context_here = self.memo_context_is(&view);
        let memo = MemoUse {
            styled,
            shareable,
            backed_here,
            context_here,
            reusable: !styled
                && context_here
                && self.tessellation.resident_tess_atlas.get()
                    == crate::scene::text::sdf_atlas::generation(),
        };
        if view.needs_a_middle_run(&layout, &deltas) {
            return Err("new-run-not-at-the-tail");
        }
        let fresh = view.fresh_runs(&layout, owned, &deltas, &points, &memo);
        let tess_done = t_patch.elapsed();
        let old_capacity = owned.capacity();
        let old_passes = Self::passes_of_old_runs(&layout, owned, &deltas);
        let estimated_bytes =
            Self::bytes_with_runs(estimated_bytes, &layout, owned, &deltas, &fresh.runs);
        let append_start = self.list_new_entities(block, &mut layout, &deltas, &fresh.visible);
        let placement = Placement::new(&layout, &deltas, append_start);
        let made_ahead = fresh.made_ahead;
        let (gpu_runs, index_edits) =
            self.place_runs(owned, &mut layout, &placement, fresh.runs, memo.backed_here)?;
        // Avoid compacting halfway through successive LAYOFF picks. The
        // existing slots let a later LAYON restore instead of append and sort.
        if !preserve_hidden && layout.tombstoned_wires > layout.marker_start / 2 {
            return Err("too-many-tombstones");
        }
        let mut next_patch = WireGpuPatch {
            preserve_hidden,
            changes: Arc::new(placement.changes),
            runs: Arc::new(gpu_runs),
            index_edits: Arc::new(index_edits),
            new_handles_are_suffix: Self::additions_are_last(&layout, &deltas, append_start),
            face_pass_changed: old_passes.0,
            text_pass_changed: old_passes.1,
            rebuild_handle_index: false,
        };
        self.note_new_passes(&mut next_patch, &deltas);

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
            self.hand_patch_to_gpu(style_viewport, prev_gen, gen, next_patch);
        }
        let gpu_done = t_patch.elapsed();
        self.bind_memo_after_patch(&memo, &view, &arc, &layout, &deltas);
        let bind_done = t_patch.elapsed();
        self.store_resident_set(
            key,
            spec,
            BuiltSet {
                estimated_bytes,
                gen,
                wires: Arc::clone(&arc),
                points: Arc::clone(&points),
                layout: Some(layout),
            },
        );
        if crate::perf::enabled() {
            let block_cache_time = view.block_cache_time.get();
            let ms = |from: std::time::Duration, to: std::time::Duration| {
                to.saturating_sub(from).as_secs_f64() * 1000.0
            };
            crate::perf_record!(
                "[perf] resident-patch {:>7.1}ms [start={:.1} blk_cache={:.1} tess={:.1} finish={:.1} place={:.1} gpu_patch={:.1} memo_bind={:.1}] wires={} changes={} tessellated={} made_ahead={made_ahead} from_memo={} capacity={}->{}",
                t_patch.elapsed().as_secs_f64() * 1000.0,
                tess_started.as_secs_f64() * 1000.0,
                block_cache_time.as_secs_f64() * 1000.0,
                ms(tess_started + block_cache_time, fresh.done),
                ms(fresh.done, tess_done),
                ms(tess_done, place_done),
                ms(place_done, gpu_done),
                ms(gpu_done, bind_done),
                arc.len(),
                deltas.len(),
                fresh.tessellated - made_ahead,
                fresh.from_memo,
                old_capacity,
                arc.capacity(),
            );
        }
        Ok(WireSet::new(arc, points))
    }

    /// The set cached under `key`, as far as a patch may start from it.
    fn patch_base(
        &self,
        key: u64,
        shareable: bool,
        deriving: bool,
    ) -> Result<PatchBase, Declined> {
        // Work from one compatible stale assembly. Geometry is shared by
        // the wire headers, so a small edit can survive a concurrent reader.
        let sets = self.tessellation.resident_wire_sets.borrow();
        let Some(entry) = sets.get(&key) else {
            drop(sets);
            if crate::perf::enabled() {
                crate::perf_record!("[perf] resident-patch-missing key={key:x}");
            }
            return Err("no-entry");
        };
        if entry.epoch == self.epochs.geometry_epoch && !deriving {
            return Err("up-to-date");
        }
        if entry.layout.is_none() {
            drop(sets);
            return Err("no-layout");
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
        Ok(PatchBase {
            epoch: entry.epoch,
            backed_here,
            shared_header_bytes,
            objects: entry.wires.len() + entry.points.len(),
        })
    }

    /// Objects added to or edited on another layout's sheet (a viewport
    /// made on a sheet, say) are not in this set. It stays as it is and
    /// keeps its content id: a new id built every GPU copy of the model
    /// again, ~100 ms per viewport for each viewport drawn.
    fn only_on_other_sheets(&self, block: Handle, deltas: &[(Handle, ChangeKind)]) -> bool {
        let elsewhere = |owner: Handle| owner != block && !owner.is_null();
        !deltas.is_empty()
            && deltas.iter().all(|(handle, kind)| {
                *kind != ChangeKind::Removed
                    && self
                        .session
                        .document
                        .get_entity(*handle)
                        .is_some_and(|entity| elsewhere(entity.common().owner_handle))
            })
            && {
                let layouts = self.session.layout_block_handles();
                deltas.iter().all(|(handle, _)| {
                    self.session
                        .document
                        .get_entity(*handle)
                        .is_some_and(|entity| layouts.contains(&entity.common().owner_handle))
                })
            }
    }

    /// The set `key` as it is, brought to this epoch.
    fn untouched_set(&self, key: u64, changes: usize) -> Option<WireSet> {
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        let entry = sets.get_mut(&key)?;
        entry.epoch = self.epochs.geometry_epoch;
        self.tessellation.last_model_wire_gen.set(entry.gen);
        if crate::perf::enabled() {
            crate::perf_record!("[perf] resident-patch untouched changes={}", changes);
        }
        Some(entry.view())
    }

    /// The set `key` with another point table and the wires it has.
    fn set_with_points(
        &self,
        key: u64,
        points: Arc<PointTable>,
        t_patch: iced::time::Instant,
    ) -> Option<WireSet> {
        let mut sets = self.tessellation.resident_wire_sets.borrow_mut();
        let entry = sets.get_mut(&key)?;
        entry.epoch = self.epochs.geometry_epoch;
        entry.used.set(resident_touch());
        entry.points = points;
        self.tessellation.last_model_wire_gen.set(entry.gen);
        self.tessellation.resident_patch_hits
            .set(self.tessellation.resident_patch_hits.get() + 1);
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] resident-patch points only {:.1}ms",
                t_patch.elapsed().as_secs_f64() * 1000.0
            );
        }
        Some(entry.view())
    }

    /// What copying the wire headers of the set `key` takes. A level of detail
    /// gathering these wires lets them go first: held by it alone, the set is
    /// not shared.
    fn headers_still_shared(&self, key: u64, shared_header_bytes: usize) -> usize {
        if shared_header_bytes != 0 {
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
        }
    }

    /// The content id, size, wires and layout of the set `key`, taken out of
    /// the cache.
    fn take_resident_set(
        &self,
        key: u64,
    ) -> Option<(u64, usize, Vec<WireModel>, ResidentWireLayout)> {
        let removed = self.tessellation.resident_wire_sets.borrow_mut().remove(&key)?;
        // A level of detail that started gathering it since lets it go.
        crate::scene::pipeline::wire_lod::let_go_wires(&removed.wires);
        let wires = Arc::try_unwrap(removed.wires);
        Some((
            removed.gen,
            removed.estimated_bytes,
            // A set seeded from another scale's is shared: copy its
            // wire headers on all cores (geometry stays shared).
            match wires {
                Ok(wires) => wires,
                Err(shared) => {
                    use crate::par::prelude::*;
                    shared.par_iter().cloned().collect()
                }
            },
            removed.layout?,
        ))
    }

    /// Whether the memo's runs were built under the display context of `view`.
    /// A set derived for another viewport's annotation scale is built under
    /// another one.
    fn memo_context_is(&self, view: &PatchView) -> bool {
        self.tessellation.resident_tess_guard.get() == self.memo_guard_of(view)
            && self.tessellation.resident_tess_complex_lt.get() == self.viewport_complex_lt_guard()
    }

    fn memo_guard_of(&self, view: &PatchView) -> u64 {
        tess_memo_guard(
            None,
            view.tessellator.anno,
            view.spec.annotation_scale,
            view.spec.all_visible,
            self.key_bg(view.spec.bg),
            view.tessellator.viewport,
        )
    }

    /// Whether the old runs of the changed entities fed the Face3D/fill pass,
    /// and whether they fed the text pass.
    fn passes_of_old_runs(
        layout: &ResidentWireLayout,
        owned: &[WireModel],
        deltas: &[(Handle, ChangeKind)],
    ) -> (bool, bool) {
        // Capture whether any replaced/removed OLD run fed the Face3D/fill
        // pass before blanking its resident slots. Treating every removal as a
        // face change made deleting an ordinary line rescan/re-upload the whole
        // fill pass on large drawings.
        // One pass computing both flags (each is a pure OR over the same
        // runs): the two-scan version walked every changed run twice on
        // plain linework, where both stay false.
        let (mut old_face_pass_changed, mut old_text_pass_changed) = (false, false);
        for (handle, _) in deltas {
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
        (old_face_pass_changed, old_text_pass_changed)
    }

    /// The size of a set of `estimated_bytes` with the changed runs replaced.
    fn bytes_with_runs(
        mut estimated_bytes: usize,
        layout: &ResidentWireLayout,
        owned: &[WireModel],
        deltas: &[(Handle, ChangeKind)],
        new_runs: &HashMap<Handle, Vec<WireModel>>,
    ) -> usize {
        for (handle, _) in deltas {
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
        estimated_bytes
    }

    /// Keep the submission-order directory current. Adds are inserted by
    /// the same effective SortEntitiesTable key used by the full builder;
    /// hidden Modified entities retain a zero-length placeholder so grip
    /// commit restores them at their original position.
    ///
    /// Returns where the new entities start in the order, when they all went
    /// in at its end.
    fn list_new_entities(
        &self,
        block: Handle,
        layout: &mut ResidentWireLayout,
        deltas: &[(Handle, ChangeKind)],
        visible_changed: &HashSet<Handle>,
    ) -> Option<usize> {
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
    }

    /// Patch changed runs without shifting the resident Vec. Delete/hide
    /// blanks the old slots; same-shaped Undo/Redo restores them in place.
    /// Only a true tail add/resize touches Vec length (and shifts the handful
    /// of synthesized marker wires, never the drawing's entity runs).
    ///
    /// Returns the copies of the placed runs for the GPU, and the edits of the
    /// handle index.
    fn place_runs(
        &self,
        owned: &mut Vec<WireModel>,
        layout: &mut ResidentWireLayout,
        placement: &Placement,
        mut new_runs: HashMap<Handle, Vec<WireModel>>,
        backed_here: bool,
    ) -> Result<(GpuRuns, Vec<WireIndexEdit>), Declined> {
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
        let mut placer = RunPlacer { owned, layout, index_edits: Vec::new() };
        // Read when the first new entity is placed: the known entities are
        // all placed by then.
        let mut next_run_start: Option<HashMap<Handle, Option<usize>>> = None;
        for (placed, &(handle, kind)) in placement.changes.iter().enumerate() {
            if placed >= placement.known && next_run_start.is_none() {
                next_run_start = Some(placement.next_run_starts(placer.layout));
            }
            let new_run = if matches!(kind, ChangeKind::Removed) {
                Vec::new()
            } else {
                new_runs.remove(&handle).unwrap_or_default()
            };
            if let Some(run) = gpu_copies.remove(&handle) {
                gpu_runs.insert(handle, run);
            }
            let old_range = placer.layout.ranges.remove(&handle);

            if new_run.is_empty() {
                if let Some(range) = old_range {
                    let memo = (backed_here && !matches!(kind, ChangeKind::Removed))
                        .then_some(&self.tessellation.resident_tess_memo);
                    placer.hide(handle, range, memo)?;
                }
                continue;
            }
            if let Some(vacant) = placer.layout.vacant.remove(&handle) {
                placer.restore(handle, vacant, new_run)?;
                continue;
            }
            if let Some(range) = old_range {
                placer.replace(handle, range, new_run)?;
                continue;
            }

            // A genuinely new handle must append after all live entity runs.
            // Monotonic document handles make this the ordinary Add path. A
            // middle insertion (custom sort key) falls back to a full rebuild.
            let next = next_run_start
                .as_ref()
                .and_then(|starts| starts.get(&handle))
                .ok_or("new-run-not-listed")?;
            if next.is_some_and(|start| start != placer.layout.marker_start) {
                return Err("new-run-not-at-the-tail");
            }
            placer.append(handle, new_run)?;
        }
        if !new_runs.is_empty() {
            return Err("unplaced-runs-left");
        }
        Ok((gpu_runs, placer.index_edits))
    }

    /// Whether every added entity stands behind all others in the order.
    fn additions_are_last(
        layout: &ResidentWireLayout,
        deltas: &[(Handle, ChangeKind)],
        append_start: Option<usize>,
    ) -> bool {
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
        new_handles_are_suffix
    }

    /// Mark the passes the new runs of `patch` feed as changed.
    fn note_new_passes(&self, patch: &mut WireGpuPatch, deltas: &[(Handle, ChangeKind)]) {
        patch.face_pass_changed = patch.face_pass_changed || deltas.iter().any(|&(handle, _)| {
            matches!(
                self.session.document.get_entity(handle),
                Some(EntityType::Face3D(_))
            ) || patch
                .runs
                .get(&handle)
                .is_some_and(|run| run.iter().any(|wire| !wire.fill_tris.is_empty()))
        });
        patch.text_pass_changed = patch.text_pass_changed || patch
            .runs
            .values()
            .any(|run| run.iter().any(WireModel::has_block_text));
    }

    /// Queue `next_patch`, which takes the set `prev_gen` to `gen`, for the
    /// wire arena, behind the one it has not taken yet.
    fn hand_patch_to_gpu(
        &self,
        style_viewport: Option<Handle>,
        prev_gen: u64,
        gen: u64,
        next_patch: WireGpuPatch,
    ) {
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

    /// Point the memo at the patched `set`, which holds its runs.
    fn bind_memo_after_patch(
        &self,
        memo_use: &MemoUse,
        view: &PatchView,
        set: &Arc<Vec<WireModel>>,
        layout: &ResidentWireLayout,
        deltas: &[(Handle, ChangeKind)],
    ) {
        if memo_use.backed_here {
            // A successful patch only changes slots of handles in the
            // journal. Even a resize or insertion only shifts scene markers
            // at the tail, so keep the memo offsets of untouched entities.
            let mut memo = self.tessellation.resident_tess_memo.borrow_mut();
            let mut backing = self.tessellation.resident_memo_backing.borrow_mut();
            for &(handle, _) in deltas {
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
            backing.set = Arc::downgrade(set);
        } else if memo_use.shareable {
            self.bind_memo_to_set(set, &layout.ranges);
        }
        if memo_use.shareable && !memo_use.context_here {
            // The memo now holds this set's runs. Its guard named another
            // context: a build under that one took this set's runs of
            // annotative objects back as its own, at this viewport's scale.
            // It names this set's context now, and keeps no run of the old.
            self.tessellation.resident_tess_memo.borrow_mut().retain(|handle, run| {
                matches!(run, MemoRun::InSet { .. }) && layout.ranges.contains_key(handle)
            });
            self.tessellation.resident_tess_guard.set(self.memo_guard_of(view));
            self.tessellation.resident_tess_guard_parts.set(Some(tess_memo_guard_parts(
                None,
                view.tessellator.anno,
                view.spec.annotation_scale,
                view.spec.all_visible,
                self.key_bg(view.spec.bg),
                view.tessellator.viewport,
                self.constraint_shading_active(),
            )));
            self.tessellation.resident_tess_complex_lt.set(self.viewport_complex_lt_guard());
        }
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
        let tessellator = RunTessellator::new(self, spec);
        let tessellate = |entity: &EntityType| tessellator.run(entity, None);
        let mut packer = PointPacker::new(self, &tessellate, spec.bg, tessellator.viewport);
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
