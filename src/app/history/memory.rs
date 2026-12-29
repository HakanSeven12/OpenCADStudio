//! Undo budget estimates, not an allocator census. Count shared entity images
//! and raw DWG records once across both stacks. Capacity-based payload costs
//! cover the common large geometry/text/ACIS cases; structure/style estimates,
//! uncommon entity payloads and allocator overhead remain approximate.

use crate::app::tab_document::{HistorySnapshot, HistoryState};
use document::{entities::EntityCommon, EntityType};
use rustc_hash::FxHashMap;
use std::{
    mem::{size_of, size_of_val},
    sync::Arc,
};

#[derive(Default)]
struct SharedBytes(FxHashMap<usize, (usize, usize)>, usize);

impl SharedBytes {
    fn retain(&mut self, key: usize, cost: impl FnOnce() -> usize) -> Option<usize> {
        use std::collections::hash_map::Entry;
        let retained = match self.0.entry(key) {
            Entry::Occupied(mut entry) => {
                entry.get_mut().1 += 1;
                None
            }
            Entry::Vacant(entry) => {
                let bytes = cost();
                entry.insert((bytes, 1));
                Some(bytes)
            }
        };
        // Deletion tombstones can lower HashMap::capacity without freeing its
        // buckets. Keep the allocation high-water mark until an explicit rebuild.
        self.1 = self.1.max(self.0.capacity());
        retained
    }

    fn release(&mut self, key: usize) -> Option<usize> {
        let entry = self.0.get_mut(&key).expect("retained history allocation");
        entry.1 -= 1;
        if entry.1 == 0 {
            self.0.remove(&key).map(|entry| entry.0)
        } else {
            None
        }
    }
}

#[derive(Default)]
struct EntityBudget {
    entities: SharedBytes,
    records: SharedBytes,
}

impl EntityBudget {
    fn retain(&mut self, entity: &Arc<EntityType>) -> usize {
        let Some(mut bytes) = self
            .entities
            .retain(Arc::as_ptr(entity) as usize, || entity_bytes(entity))
        else {
            return 0;
        };
        if let Some(record) = &entity.common().raw_record {
            bytes = bytes.saturating_add(
                self.records
                    .retain(Arc::as_ptr(record) as usize, || {
                        size_of_val(record.as_ref())
                            + 2 * size_of::<usize>()
                            + record.data.capacity()
                    })
                    .unwrap_or(0),
            );
        }
        bytes
    }

    fn release(&mut self, entity: &Arc<EntityType>) -> usize {
        let Some(mut bytes) = self.entities.release(Arc::as_ptr(entity) as usize) else {
            return 0;
        };
        if let Some(record) = &entity.common().raw_record {
            bytes = bytes.saturating_add(
                self.records
                    .release(Arc::as_ptr(record) as usize)
                    .unwrap_or(0),
            );
        }
        bytes
    }

    fn snapshot(&mut self, snapshot: &HistorySnapshot, retain: bool) -> usize {
        let HistorySnapshot::Delta(delta) = snapshot else {
            return 0;
        };
        delta
            .entities
            .iter()
            .flat_map(|(_, before, after)| before.iter().chain(after))
            .fold(0usize, |bytes, entity| {
                bytes.saturating_add(if retain {
                    self.retain(entity)
                } else {
                    self.release(entity)
                })
            })
    }
}

/// Read-only stack access keeps every mutation on HistoryState's accounted
/// paths. In particular, callers cannot obtain an untracked `last_mut`.
/// The second list holds the command run of each entry, index for index
/// (0: made outside a command run). UNDO and REDO take back the entries of
/// one finished run as one step.
#[derive(Default, Clone)]
pub(in crate::app) struct HistoryStack(Vec<HistorySnapshot>, Vec<u64>, Vec<u64>);

impl HistoryStack {
    fn push(&mut self, snapshot: HistorySnapshot, run: u64, serial: u64) {
        self.0.push(snapshot);
        self.1.push(run);
        self.2.push(serial);
    }

    fn pop(&mut self) -> Option<(HistorySnapshot, u64, u64)> {
        let snapshot = self.0.pop()?;
        Some((
            snapshot,
            self.1.pop().unwrap_or(0),
            self.2.pop().unwrap_or(0),
        ))
    }

    fn take(&mut self) -> Vec<HistorySnapshot> {
        self.1.clear();
        self.2.clear();
        std::mem::take(&mut self.0)
    }

    fn drain_oldest(&mut self, count: usize) -> std::vec::Drain<'_, HistorySnapshot> {
        self.1.drain(..count);
        self.2.drain(..count);
        self.0.drain(..count)
    }

    /// The stable identity of the state reached by applying entry `index`.
    /// Checkpoints compare it so a trimmed or branched stack cannot restore
    /// to a different state that happens to sit at the same depth.
    pub(in crate::app) fn serial_at(&self, index: usize) -> Option<u64> {
        self.2.get(index).copied()
    }

    /// The entries that `steps` user steps take from the top of this stack.
    /// The entries of one command run are one step; so is each entry made
    /// outside a run, and each entry of `open_run`, the command that still
    /// runs: inside a command, U takes back one change at a time.
    pub(in crate::app) fn entries_in_steps(&self, steps: usize, open_run: Option<u64>) -> usize {
        let mut top = self.0.len();
        for _ in 0..steps {
            let Some(&run) = top.checked_sub(1).and_then(|index| self.1.get(index)) else {
                break;
            };
            top -= 1;
            if run != 0 && Some(run) != open_run {
                while top > 0 && self.1[top - 1] == run {
                    top -= 1;
                }
            }
        }
        self.0.len() - top
    }

    /// One label for each user step, the top step first: the label of the
    /// step's last entry to be applied, which UNDO and REDO report.
    pub(in crate::app) fn step_labels(&self, open_run: Option<u64>) -> Vec<String> {
        let mut labels = Vec::new();
        let mut top = self.0.len();
        while top > 0 {
            top -= self.entries_in_top_step(top, open_run);
            labels.push(self.0[top].display_label().into_owned());
        }
        labels
    }

    fn entries_in_top_step(&self, top: usize, open_run: Option<u64>) -> usize {
        let run = self.1[top - 1];
        if run == 0 || Some(run) == open_run {
            return 1;
        }
        self.1[..top]
            .iter()
            .rev()
            .take_while(|&&r| r == run)
            .count()
    }
}

impl std::ops::Deref for HistoryStack {
    type Target = [HistorySnapshot];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<'a> IntoIterator for &'a HistoryStack {
    type Item = &'a HistorySnapshot;
    type IntoIter = std::slice::Iter<'a, HistorySnapshot>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

#[derive(Default)]
pub(in crate::app) struct HistoryBudget {
    entities: EntityBudget,
    bytes: usize,
}

impl SharedBytes {
    fn metadata_bytes(&self) -> usize {
        // Conservative allowance for hash-table spare buckets/control bytes.
        // The budget remains an estimate, rather than an allocator census.
        self.1
            .saturating_mul(2 * (size_of::<(usize, (usize, usize))>() + 1))
    }

    fn compact(&mut self) {
        if self.0.is_empty() {
            self.0 = FxHashMap::default();
            self.1 = 0;
        } else if self.0.len() < self.1 / 4 {
            let mut compact = FxHashMap::with_capacity_and_hasher(
                self.0.len().saturating_mul(2),
                Default::default(),
            );
            compact.extend(self.0.drain());
            self.0 = compact;
            self.1 = self.0.capacity();
        }
    }
}

impl HistoryBudget {
    fn retain(&mut self, snapshot: &HistorySnapshot) {
        self.bytes = self
            .bytes
            .saturating_add(snapshot.estimated_overhead_bytes())
            .saturating_add(self.entities.snapshot(snapshot, true));
    }

    fn release(&mut self, snapshot: &HistorySnapshot) {
        self.bytes = self
            .bytes
            .saturating_sub(snapshot.estimated_overhead_bytes())
            .saturating_sub(self.entities.snapshot(snapshot, false));
    }

    fn total(&self) -> usize {
        self.bytes
            .saturating_add(self.entities.entities.metadata_bytes())
            .saturating_add(self.entities.records.metadata_bytes())
    }

    fn compact(&mut self) {
        self.entities.entities.compact();
        self.entities.records.compact();
    }
}

/// Re-account just the edited entry, including live after-images and structure
/// coalescing. The guard restores accounting on early returns as well.
pub(in crate::app) struct HistoryEdit<'a> {
    snapshot: &'a mut HistorySnapshot,
    budget: &'a mut Option<HistoryBudget>,
}

impl std::ops::Deref for HistoryEdit<'_> {
    type Target = HistorySnapshot;

    fn deref(&self) -> &Self::Target {
        self.snapshot
    }
}

impl std::ops::DerefMut for HistoryEdit<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.snapshot
    }
}

impl Drop for HistoryEdit<'_> {
    fn drop(&mut self) {
        if let Some(budget) = self.budget {
            budget.retain(self.snapshot);
            budget.compact();
        }
    }
}

/// Replay keeps the same entity images alive while moving an entry between
/// stacks. Only structure state may be swapped by apply_delta_state; refresh
/// its overhead without releasing/re-registering all the entity references.
#[must_use = "return replay entries to a stack with finish_replay"]
pub(in crate::app) struct HistoryReplay {
    pub(in crate::app) snapshot: HistorySnapshot,
    overhead: usize,
    run: u64,
    serial: u64,
}

impl HistoryState {
    #[cfg(test)]
    pub(in crate::app) fn push_undo(&mut self, snapshot: HistorySnapshot) {
        self.push_undo_in_run(snapshot, self.command_run);
    }

    /// [`Self::push_undo`] as an entry of `run`, or of no run.
    pub(in crate::app) fn push_undo_in_run(&mut self, snapshot: HistorySnapshot, run: Option<u64>) {
        if let Some(budget) = &mut self.budget {
            budget.retain(&snapshot);
        }
        self.next_entry_serial = self.next_entry_serial.wrapping_add(1).max(1);
        let serial = self.next_entry_serial;
        self.undo_stack.push(snapshot, run.unwrap_or(0), serial);
        self.undo_changes += 1;
    }

    #[cfg(test)]
    pub(in crate::app) fn push_redo(&mut self, snapshot: HistorySnapshot) {
        if let Some(budget) = &mut self.budget {
            budget.retain(&snapshot);
        }
        self.next_entry_serial = self.next_entry_serial.wrapping_add(1).max(1);
        let serial = self.next_entry_serial;
        self.redo_stack.push(snapshot, 0, serial);
    }

    pub(in crate::app) fn pop_undo(&mut self) -> Option<HistorySnapshot> {
        let (snapshot, _, _) = self.undo_stack.pop()?;
        self.undo_changes += 1;
        if let Some(budget) = &mut self.budget {
            budget.release(&snapshot);
            budget.compact();
        }
        Some(snapshot)
    }

    /// Move the redo stack out while keeping both the stack and the budget
    /// untouched: entries are released from the budget while detached and
    /// retained again by [`Self::restore_redo`]. A transaction rollback
    /// detaches it so an uncommitted entry can be replayed back without
    /// losing redo entries that predate the scope.
    pub(in crate::app) fn detach_redo(&mut self) -> HistoryStack {
        let stack = std::mem::take(&mut self.redo_stack);
        if let Some(budget) = &mut self.budget {
            for snapshot in stack.iter() {
                budget.release(snapshot);
            }
            budget.compact();
        }
        stack
    }

    pub(in crate::app) fn restore_redo(&mut self, stack: HistoryStack) {
        if let Some(budget) = &mut self.budget {
            for snapshot in stack.iter() {
                budget.retain(snapshot);
            }
            budget.compact();
        }
        self.redo_stack = stack;
    }

    pub(in crate::app) fn take_redo(&mut self) -> Vec<HistorySnapshot> {
        let snapshots = self.redo_stack.take();
        if let Some(budget) = &mut self.budget {
            for snapshot in &snapshots {
                budget.release(snapshot);
            }
            budget.compact();
        }
        snapshots
    }

    pub(in crate::app) fn last_undo(&self) -> Option<&HistorySnapshot> {
        self.undo_stack.0.last()
    }

    pub(in crate::app) fn last_undo_mut(&mut self) -> Option<HistoryEdit<'_>> {
        let snapshot = self.undo_stack.0.last_mut()?;
        if let Some(budget) = &mut self.budget {
            budget.release(snapshot);
        }
        Some(HistoryEdit {
            snapshot,
            budget: &mut self.budget,
        })
    }

    pub(in crate::app) fn take_replay(&mut self, undo: bool) -> Option<HistoryReplay> {
        let (snapshot, run, serial) = if undo {
            &mut self.undo_stack
        } else {
            &mut self.redo_stack
        }
        .pop()?;
        if undo {
            self.undo_changes += 1;
        }
        let overhead = if self.budget.is_some() {
            snapshot.estimated_overhead_bytes()
        } else {
            0
        };
        Some(HistoryReplay {
            snapshot,
            overhead,
            run,
            serial,
        })
    }

    pub(in crate::app) fn finish_replay(&mut self, replay: HistoryReplay, undo: bool) {
        if let Some(budget) = &mut self.budget {
            budget.bytes = budget
                .bytes
                .saturating_sub(replay.overhead)
                .saturating_add(replay.snapshot.estimated_overhead_bytes());
        }
        if !undo {
            self.undo_changes += 1;
        }
        if undo {
            &mut self.redo_stack
        } else {
            &mut self.undo_stack
        }
        .push(replay.snapshot, replay.run, replay.serial);
    }

    /// Entries made from now on belong to a new command run, until
    /// [`Self::end_command_run`].
    pub(in crate::app) fn begin_command_run(&mut self) {
        self.runs_started += 1;
        self.command_run = Some(self.runs_started);
        self.command_run_name = None;
    }

    pub(in crate::app) fn end_command_run(&mut self) {
        self.command_run = None;
        self.command_run_name = None;
    }

    /// Entries made from now on are one step, until
    /// [`Self::end_undo_group`]. A group that is still open ends here.
    pub(in crate::app) fn begin_undo_group(&mut self) {
        self.runs_started += 1;
        self.undo_group = Some(self.runs_started);
    }

    /// Whether a group was open.
    pub(in crate::app) fn end_undo_group(&mut self) -> bool {
        self.undo_group.take().is_some()
    }

    /// The run of an entry made while `running` is the command that runs:
    /// none when no run is open. With no command running, the run's command
    /// has ended, and so has the run. A command that took
    /// the place of the run's command with no dispatch (a grip edit, a
    /// double-click) starts a run of its own, so two commands never share
    /// one step.
    pub(in crate::app) fn run_for_entry(&mut self, running: Option<&'static str>) -> Option<u64> {
        if self.undo_group.is_some() {
            return self.undo_group;
        }
        let Some(name) = running else {
            self.end_command_run();
            return None;
        };
        self.command_run?;
        match self.command_run_name {
            None => self.command_run_name = Some(name),
            Some(run_name) if run_name != name => {
                self.begin_command_run();
                self.command_run_name = Some(name);
            }
            Some(_) => {}
        }
        self.command_run
    }

    /// The undo entries from index `from` up become one step: one run of
    /// their own (an MCP request that drives several commands).
    pub(in crate::app) fn join_entries_from(&mut self, from: usize) {
        if self.undo_stack.len().saturating_sub(from) < 2 {
            return;
        }
        // Entries of a group that began before `from` stay in that group.
        let runs = &self.undo_stack.1;
        if from > 0 && runs[from] != 0 && runs[from] == runs[from - 1] {
            return;
        }
        self.runs_started += 1;
        let run = self.runs_started;
        for entry_run in &mut self.undo_stack.1[from..] {
            *entry_run = run;
        }
    }

    /// The newest undo entry, made in no run, joins `run` when the entry
    /// under it is the last entry of `run`. An editor that a command opens
    /// as it ends (the text of a new multileader) commits after the run has
    /// ended; this makes its change one step with the command's. With any
    /// other entry between the two, nothing changes.
    pub(in crate::app) fn join_run(&mut self, run: u64) {
        if let [.., below, newest] = self.undo_stack.1.as_mut_slice() {
            if *below == run && *newest == 0 {
                *newest = run;
            }
        }
    }

    /// The newest undo entry, made in no run, becomes one step with the
    /// entry under it: it joins that entry's run, or the two get a run of
    /// their own when the entry under it is a step by itself. A plugin's
    /// follow-up group joins the change it answers this way (#5445).
    pub(in crate::app) fn join_entry_below(&mut self) {
        let next = self.runs_started + 1;
        if let [.., below, newest] = self.undo_stack.1.as_mut_slice() {
            if *newest != 0 {
                return;
            }
            if *below == 0 {
                *below = next;
                self.runs_started = next;
            }
            *newest = *below;
        }
    }
}

/// Retain the reference census between edits. Ordinary checks are constant
/// time; adding, removing or editing a snapshot visits only that snapshot.
/// Unlimited byte budgets allocate no census. Prefixes still drain in batches.
pub(super) fn trim(
    history: &mut HistoryState,
    max_entries: usize,
    max_bytes: usize,
) -> Vec<HistorySnapshot> {
    if max_bytes == usize::MAX {
        history.budget = None;
    } else if history.budget.is_none() {
        let mut budget = HistoryBudget::default();
        for snapshot in history.undo_stack.iter().chain(&history.redo_stack) {
            budget.retain(snapshot);
        }
        history.budget = Some(budget);
    }
    let mut entries = history
        .undo_stack
        .len()
        .saturating_add(history.redo_stack.len());
    let mut undo = 0;
    let mut redo = 0;
    for (is_redo, snapshot) in history
        .undo_stack
        .iter()
        .map(|s| (false, s))
        .chain(history.redo_stack.iter().map(|s| (true, s)))
    {
        if entries <= max_entries
            && history.budget.as_ref().map_or(0, HistoryBudget::total) <= max_bytes
        {
            break;
        }
        entries -= 1;
        if let Some(budget) = &mut history.budget {
            budget.release(snapshot);
            budget.compact();
        }
        if is_redo {
            redo += 1;
        } else {
            undo += 1;
        }
    }
    let mut discarded = Vec::with_capacity(undo + redo);
    if undo > 0 {
        if let Some(last) = history.undo_stack.serial_at(undo - 1) {
            history.base_serial = last;
        }
    }
    discarded.extend(history.undo_stack.drain_oldest(undo));
    discarded.extend(history.redo_stack.drain_oldest(redo));
    discarded
}

fn capacity<T>(values: &Vec<T>) -> usize {
    values.capacity().saturating_mul(size_of::<T>())
}

fn common_bytes(common: &EntityCommon) -> usize {
    use document::xdata::XDataValue;
    let mut bytes = common.layer.capacity()
        + common.linetype.capacity()
        + common.color_name.as_ref().map_or(0, String::capacity)
        + common.graphic_data.as_ref().map_or(0, capacity)
        + capacity(&common.reactors)
        + common
            .r12_metadata
            .as_ref()
            .map_or(0, |metadata| capacity(&metadata.child_viewports))
        + capacity(&common.extended_data.raw_dwg_eed);
    for (_, data) in &common.extended_data.raw_dwg_eed {
        bytes = bytes.saturating_add(data.capacity());
    }
    // The records accessor exposes a slice, so its backing capacity is unknown.
    bytes = bytes.saturating_add(size_of_val(common.extended_data.records()));
    for record in common.extended_data.records() {
        bytes = bytes
            .saturating_add(record.application_name.capacity())
            .saturating_add(capacity(&record.values));
        for value in &record.values {
            bytes = bytes.saturating_add(match value {
                XDataValue::String(s) | XDataValue::ControlString(s) | XDataValue::LayerName(s) => {
                    s.capacity()
                }
                XDataValue::BinaryData(data) => data.capacity(),
                _ => 0,
            });
        }
    }
    bytes
}

fn acis_bytes(data: &document::entities::solid3d::AcisData) -> usize {
    let mut bytes = data.sat_data.capacity() + data.sab_data.capacity() + capacity(&data.materials);
    // Imported extra ACIS data can be chained. Walk it without recursive stack growth.
    let mut next = data.extra_acis_data.as_deref();
    while let Some(data) = next {
        bytes = bytes
            .saturating_add(size_of_val(data))
            .saturating_add(data.sat_data.capacity())
            .saturating_add(data.sab_data.capacity())
            .saturating_add(capacity(&data.materials));
        next = data.extra_acis_data.as_deref();
    }
    bytes
}

fn wires_bytes(
    wires: &Vec<document::entities::solid3d::Wire>,
    silhouettes: &Vec<document::entities::solid3d::Silhouette>,
) -> usize {
    capacity(wires)
        + wires
            .iter()
            .map(|wire| capacity(&wire.points))
            .sum::<usize>()
        + capacity(silhouettes)
        + silhouettes
            .iter()
            .map(|silhouette| {
                capacity(&silhouette.wires)
                    + silhouette
                        .wires
                        .iter()
                        .map(|wire| capacity(&wire.points))
                        .sum::<usize>()
            })
            .sum::<usize>()
}

fn paths_bytes(paths: &Vec<document::entities::hatch::BoundaryPath>) -> usize {
    use document::entities::hatch::BoundaryEdge;
    capacity(paths)
        + paths
            .iter()
            .map(|path| {
                capacity(&path.edges)
                    + capacity(&path.boundary_handles)
                    + path
                        .edges
                        .iter()
                        .map(|edge| match edge {
                            BoundaryEdge::Spline(spline) => {
                                capacity(&spline.knots)
                                    + capacity(&spline.control_points)
                                    + capacity(&spline.fit_points)
                            }
                            BoundaryEdge::Polyline(polyline) => capacity(&polyline.vertices),
                            _ => 0,
                        })
                        .sum::<usize>()
            })
            .sum::<usize>()
}

fn entity_bytes(entity: &EntityType) -> usize {
    let payload = match entity {
        EntityType::LwPolyline(p) => capacity(&p.vertices),
        EntityType::Polyline(p) => capacity(&p.vertices),
        EntityType::Polyline2D(p) => capacity(&p.vertices),
        EntityType::Polyline3D(p) => {
            capacity(&p.vertices) + p.vertices.iter().map(|v| v.layer.capacity()).sum::<usize>()
        }
        EntityType::Spline(s) => {
            capacity(&s.knots)
                + capacity(&s.control_points)
                + capacity(&s.weights)
                + capacity(&s.fit_points)
        }
        EntityType::Mesh(m) => {
            capacity(&m.vertices)
                + capacity(&m.faces)
                + capacity(&m.edges)
                + m.faces
                    .iter()
                    .map(|face| capacity(&face.vertices))
                    .sum::<usize>()
        }
        EntityType::PolyfaceMesh(m) => {
            capacity(&m.vertices)
                + capacity(&m.faces)
                + m.vertices
                    .iter()
                    .map(|v| common_bytes(&v.common))
                    .sum::<usize>()
                + m.faces
                    .iter()
                    .map(|f| common_bytes(&f.common))
                    .sum::<usize>()
        }
        EntityType::PolygonMesh(m) => {
            capacity(&m.vertices)
                + m.vertices
                    .iter()
                    .map(|v| common_bytes(&v.common))
                    .sum::<usize>()
        }
        EntityType::Text(t) => t.value.capacity() + t.style.capacity(),
        EntityType::Insert(insert) => {
            insert.block_name.capacity()
                + capacity(&insert.attributes)
                + insert
                    .attributes
                    .iter()
                    .map(|attribute| common_bytes(&attribute.common) + attribute_bytes(attribute))
                    .sum::<usize>()
        }
        EntityType::AttributeEntity(attribute) => attribute_bytes(attribute),
        EntityType::MText(t) => {
            size_of_val(t.as_ref())
                + t.value.capacity()
                + t.style.capacity()
                + capacity(&t.column_data.heights)
        }
        EntityType::Hatch(h) => {
            size_of_val(h.as_ref())
                + h.pattern.name.capacity()
                + h.pattern.description.capacity()
                + capacity(&h.pattern.lines)
                + h.pattern
                    .lines
                    .iter()
                    .map(|line| capacity(&line.dash_lengths))
                    .sum::<usize>()
                + paths_bytes(&h.paths)
                + paths_bytes(&h.mpolygon_invalid_loops)
                + capacity(&h.seed_points)
                + h.gradient_color.name.capacity()
                + capacity(&h.gradient_color.colors)
                + h.gradient_color
                    .colors
                    .iter()
                    .map(|color| {
                        color.color_name.as_ref().map_or(0, String::capacity)
                            + color.book_name.as_ref().map_or(0, String::capacity)
                    })
                    .sum::<usize>()
        }
        EntityType::Solid3D(s) => {
            s.uid.capacity() + acis_bytes(&s.acis_data) + wires_bytes(&s.wires, &s.silhouettes)
        }
        EntityType::Region(s) => {
            s.uid.capacity() + acis_bytes(&s.acis_data) + wires_bytes(&s.wires, &s.silhouettes)
        }
        EntityType::Body(s) => {
            s.uid.capacity() + acis_bytes(&s.acis_data) + wires_bytes(&s.wires, &s.silhouettes)
        }
        EntityType::Helix(value) => size_of_val(value.as_ref()),
        EntityType::Dimension(value) => size_of_val(value.as_ref()),
        EntityType::Viewport(value) => size_of_val(value.as_ref()),
        EntityType::MultiLeader(value) => size_of_val(value.as_ref()),
        EntityType::Surface(value) => size_of_val(value.as_ref()),
        EntityType::Table(value) => size_of_val(value.as_ref()),
        EntityType::Ole2Frame(value) => size_of_val(value.as_ref()),
        EntityType::Light(value) => size_of_val(value.as_ref()),
        EntityType::Extended(value) => size_of_val(value.as_ref()),
        _ => 0,
    };
    size_of::<EntityType>()
        .saturating_add(2 * size_of::<usize>())
        .saturating_add(common_bytes(entity.common()))
        .saturating_add(payload)
}

fn attribute_bytes(attribute: &document::entities::AttributeEntity) -> usize {
    attribute.tag.capacity()
        + attribute.value.capacity()
        + attribute.text_style.capacity()
        + attribute.embedded_mtext.as_deref().map_or(0, |text| {
            size_of_val(text)
                + common_bytes(&text.common)
                + text.value.capacity()
                + text.style.capacity()
                + capacity(&text.column_data.heights)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tab_document::DeltaSnapshot;
    use document::{
        entities::{Line, LwPolyline},
        Handle,
    };

    pub(super) fn snapshot(entity: Arc<EntityType>) -> HistorySnapshot {
        HistorySnapshot::Delta(Box::new(DeltaSnapshot {
            visibility_states: None,
            entities: vec![(Handle::new(1), Some(entity.clone()), Some(entity))],
            current_layout_before: String::new(),
            current_layout_after: String::new(),
            selected_before: vec![],
            selected_after: vec![],
            dirty_before: false,
            dirty_after: true,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: None,
            parametric_constraints: vec![],
            reference_designations: vec![],
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: "memory test".into(),
        }))
    }

    fn line_entry() -> HistorySnapshot {
        snapshot(Arc::new(EntityType::Line(Line::default())))
    }

    #[test]
    fn a_finished_command_run_is_one_step_and_other_entries_one_each() {
        let mut history = HistoryState::default();
        history.push_undo(line_entry());
        history.begin_command_run();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        history.end_command_run();
        history.push_undo(line_entry());
        let stack = &history.undo_stack;
        assert_eq!(stack.entries_in_steps(1, None), 1, "an entry outside a run");
        assert_eq!(stack.entries_in_steps(2, None), 4, "then the run of three");
        assert_eq!(stack.entries_in_steps(3, None), 5);
        assert_eq!(
            stack.entries_in_steps(9, None),
            5,
            "no more than the stack holds"
        );
        assert_eq!(stack.step_labels(None).len(), 3);
    }

    #[test]
    fn the_open_run_gives_back_one_entry_at_a_time() {
        let mut history = HistoryState::default();
        history.begin_command_run();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        let open = history.command_run;
        assert_eq!(history.undo_stack.entries_in_steps(1, open), 1);
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 2);
    }

    #[test]
    fn redo_keeps_the_run_of_each_entry() {
        let mut history = HistoryState::default();
        history.begin_command_run();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        history.end_command_run();
        for _ in 0..2 {
            let replay = history.take_replay(true).unwrap();
            history.finish_replay(replay, true);
        }
        assert_eq!(history.redo_stack.entries_in_steps(1, None), 2);
    }

    #[test]
    fn a_command_that_takes_the_place_of_another_starts_its_own_run() {
        let mut history = HistoryState::default();
        history.begin_command_run();
        for running in ["LINE", "LINE", "GRIP_EDIT"] {
            let run = history.run_for_entry(Some(running));
            history.push_undo_in_run(line_entry(), run);
        }
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 1);
        assert_eq!(history.undo_stack.entries_in_steps(2, None), 3);
        assert_eq!(history.run_for_entry(None), None, "no command runs");
        assert_eq!(history.command_run, None, "and the run has ended");
    }

    #[test]
    fn a_group_is_one_step_across_commands_and_ends_with_the_next_group() {
        let mut history = HistoryState::default();
        let entry = |history: &mut HistoryState, running| {
            let run = history.run_for_entry(running);
            history.push_undo_in_run(line_entry(), run);
        };
        entry(&mut history, None);
        history.begin_undo_group();
        history.begin_command_run();
        entry(&mut history, Some("LINE"));
        history.end_command_run();
        entry(&mut history, None);
        let open = history.undo_group;
        assert_eq!(history.undo_stack.entries_in_steps(1, open), 1, "still open");
        history.join_entries_from(2);
        history.begin_undo_group();
        entry(&mut history, None);
        entry(&mut history, None);
        assert!(history.end_undo_group());
        assert!(!history.end_undo_group(), "no group is open");
        entry(&mut history, None);
        let stack = &history.undo_stack;
        assert_eq!(stack.entries_in_steps(1, None), 1);
        assert_eq!(stack.entries_in_steps(2, None), 3, "the second group");
        assert_eq!(stack.entries_in_steps(3, None), 5, "the first group");
        assert_eq!(stack.entries_in_steps(4, None), 6);
    }

    /// A history with one run of one entry, ended; and the run.
    fn after_a_run() -> (HistoryState, u64) {
        let mut history = HistoryState::default();
        history.begin_command_run();
        history.push_undo(line_entry());
        let run = history.command_run.unwrap();
        history.end_command_run();
        (history, run)
    }

    #[test]
    fn the_next_entry_joins_the_run_that_ended() {
        let (mut history, run) = after_a_run();
        history.push_undo(line_entry());
        history.join_run(run);
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 2);
    }

    #[test]
    fn an_entry_after_another_does_not_join_the_run() {
        let (mut history, run) = after_a_run();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        history.join_run(run);
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 1);
    }

    #[test]
    fn an_entry_of_another_run_does_not_join_the_run() {
        let (mut history, run) = after_a_run();
        history.begin_command_run();
        history.push_undo(line_entry());
        history.end_command_run();
        history.join_run(run);
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 1);
    }

    #[test]
    fn entries_outside_a_run_are_one_step_each_also_side_by_side() {
        let mut history = HistoryState::default();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        assert_eq!(history.undo_stack.entries_in_steps(1, None), 1);
        assert_eq!(history.undo_stack.step_labels(None).len(), 2);
    }

    #[test]
    fn take_redo_empties_the_redo_stack_and_its_runs() {
        let mut history = HistoryState::default();
        history.begin_command_run();
        history.push_undo(line_entry());
        history.push_undo(line_entry());
        for _ in 0..2 {
            let replay = history.take_replay(true).unwrap();
            history.finish_replay(replay, true);
        }
        assert_eq!(history.take_redo().len(), 2);
        assert!(history.redo_stack.is_empty());
        assert_eq!(history.redo_stack.entries_in_steps(1, None), 0);
    }

    #[test]
    fn trim_drops_the_runs_of_the_entries_it_drops() {
        let mut history = HistoryState::default();
        history.begin_command_run();
        for _ in 0..4 {
            history.push_undo(line_entry());
        }
        history.end_command_run();
        history.push_undo(line_entry());
        drop(trim(&mut history, 3, usize::MAX));
        assert_eq!(history.undo_stack.len(), 3);
        assert_eq!(
            history.undo_stack.entries_in_steps(2, None),
            3,
            "the rest of the run is one step"
        );
    }

    fn large_polyline() -> Arc<EntityType> {
        let mut line = LwPolyline::new();
        // Spare capacity is retained memory even when the vector is empty.
        line.vertices.reserve_exact(100_000);
        Arc::new(EntityType::LwPolyline(line))
    }

    #[test]
    fn undo_budget_counts_capacity_in_large_geometry_text_and_acis() {
        let polyline = large_polyline();
        assert!(entity_bytes(&polyline) > 1_000_000);
        let mut mesh = document::entities::Mesh::new();
        mesh.vertices.reserve_exact(100_000);
        assert!(
            entity_bytes(&EntityType::Mesh(Box::new(mesh)))
                >= 100_000 * size_of::<document::types::Vector3>()
        );
        let mut solid = document::entities::Solid3D::new();
        solid.acis_data.sab_data.reserve_exact(1_000_000);
        assert!(entity_bytes(&EntityType::Solid3D(Box::new(solid))) >= 1_000_000);
        let mut text = document::entities::MText::new();
        text.value.reserve_exact(1_000_000);
        assert!(entity_bytes(&EntityType::MText(Box::new(text))) >= 1_000_000);
        // Serialized sizes would miss these runtime-only graphic bytes.
        let mut line = Line::new();
        line.common.graphic_data = Some(Vec::with_capacity(1_000_000));
        assert!(entity_bytes(&EntityType::Line(line)) >= 1_000_000);
    }

    #[test]
    fn undo_budget_keeps_shared_payload_until_its_last_reference() {
        let entity = large_polyline();
        let mut budget = EntityBudget::default();
        let bytes = budget.retain(&entity);
        assert_eq!(budget.retain(&entity), 0);
        assert_eq!(budget.release(&entity), 0);
        assert_eq!(budget.release(&entity), bytes);
    }

    #[test]
    fn undo_budget_deduplicates_raw_records_between_distinct_entity_images() {
        let mut line = Line::new();
        line.common.raw_record = Some(Arc::new(document::entities::RawRecord {
            data: Vec::with_capacity(1_000_000),
            handle_bits: 0,
            version: document::DxfVersion::AC1032,
        }));
        // EntityCommon::clone deliberately drops passthrough DWG bytes.
        // Explicitly share the record to exercise two independent images.
        let mut previous = line.clone();
        previous.common.raw_record = line.common.raw_record.clone();
        let before = Arc::new(EntityType::Line(previous));
        let after = Arc::new(EntityType::Line(line));
        let mut budget = EntityBudget::default();
        let first = budget.retain(&before);
        let second = budget.retain(&after);
        assert!(first >= 1_000_000);
        assert!(second < 1_000_000);
        assert_eq!(budget.release(&before), entity_bytes(&before));
        assert_eq!(
            budget.release(&after),
            first + second - entity_bytes(&before)
        );
    }

    #[test]
    fn undo_budget_counts_shared_images_across_both_stacks_once() {
        let entity = large_polyline();
        let mut history = HistoryState::default();
        history.push_undo(snapshot(entity.clone()));
        history.push_redo(snapshot(entity.clone()));
        let overhead: usize = history
            .undo_stack
            .iter()
            .chain(&history.redo_stack)
            .map(HistorySnapshot::estimated_overhead_bytes)
            .sum();
        assert!(trim(&mut history, 256, usize::MAX - 1).is_empty());
        let budget = history.budget.as_ref().unwrap();
        assert_eq!(budget.bytes, overhead + entity_bytes(&entity));
        let limit = budget.total();
        assert!(trim(&mut history, 256, limit).is_empty());
        let discarded = trim(&mut history, 1, usize::MAX);
        assert_eq!(discarded.len(), 1);
        assert!(history.undo_stack.is_empty());
        assert_eq!(history.redo_stack.len(), 1);
    }

    #[test]
    fn undo_budget_evicts_large_old_entries_and_keeps_the_newest_small_edit() {
        let mut history = HistoryState::default();
        history.push_undo(snapshot(large_polyline()));
        history.push_undo(snapshot(Arc::new(EntityType::Line(Line::new()))));
        let discarded = trim(&mut history, 256, 64 * 1024);
        assert_eq!(discarded.len(), 1);
        assert_eq!(history.undo_stack.len(), 1);
        let HistorySnapshot::Delta(delta) = &history.undo_stack[0] else {
            panic!()
        };
        assert!(matches!(
            delta.entities[0].1.as_deref(),
            Some(EntityType::Line(_))
        ));
    }

    #[test]
    fn undo_budget_entry_limit_drains_prefixes_without_changing_order() {
        let entity = Arc::new(EntityType::Line(Line::new()));
        let mut history = HistoryState::default();
        for _ in 0..10 {
            history.push_undo(snapshot(entity.clone()));
        }
        for _ in 0..5 {
            history.push_redo(snapshot(entity.clone()));
        }
        assert_eq!(trim(&mut history, 3, usize::MAX).len(), 12);
        assert!(history.undo_stack.is_empty());
        assert_eq!(history.redo_stack.len(), 3);
        assert_eq!(trim(&mut history, 0, 0).len(), 3);
    }

    #[test]
    #[ignore = "manual history-accounting latency probe; use --release for comparisons"]
    fn undo_budget_dense_history_probe() {
        let entities: Vec<_> = (0..1000)
            .map(|_| Arc::new(EntityType::Line(Line::new())))
            .collect();
        let mut history = HistoryState::default();
        for _ in 0..256 {
            let mut entry = snapshot(entities[0].clone());
            let HistorySnapshot::Delta(delta) = &mut entry else {
                unreachable!()
            };
            delta.entities = entities
                .iter()
                .enumerate()
                .map(|(i, entity)| {
                    (
                        Handle::new(i as u64 + 1),
                        Some(entity.clone()),
                        Some(entity.clone()),
                    )
                })
                .collect();
            history.push_undo(entry);
        }
        let start = std::time::Instant::now();
        for _ in 0..5 {
            assert!(trim(&mut history, 256, 512 * 1024 * 1024).is_empty());
        }
        eprintln!(
            "undo budget: 256 entries x 1000 shared images, {:.3} ms/check ({})",
            start.elapsed().as_secs_f64() * 1000.0 / 5.0,
            if cfg!(debug_assertions) {
                "debug, not a release timing"
            } else {
                "release"
            }
        );
    }

    #[test]
    #[ignore = "manual before/after retention probe; allocates about 733 MiB per sequential arm"]
    fn undo_budget_before_after_retention_probe() {
        const ENTRIES: usize = 160;
        const VERTICES: usize = 100_000;
        const LIMIT: usize = 512 * 1024 * 1024;

        fn fixture() -> HistoryState {
            let mut history = HistoryState::default();
            for i in 0..ENTRIES {
                let mut polyline = LwPolyline::new();
                polyline.vertices.reserve_exact(VERTICES);
                for vertex in 0..VERTICES {
                    polyline.vertices.push(document::entities::LwVertex::new(
                        document::types::Vector2::new(vertex as f64, i as f64),
                    ));
                }
                let mut entry = snapshot(Arc::new(EntityType::LwPolyline(polyline)));
                let HistorySnapshot::Delta(delta) = &mut entry else {
                    unreachable!()
                };
                // An erased polyline is held only by its undo before-image.
                delta.entities[0].0 = Handle::new(i as u64 + 1);
                delta.entities[0].2 = None;
                history.push_undo(entry);
            }
            history
        }

        fn legacy_bytes(entry: &HistorySnapshot) -> usize {
            let HistorySnapshot::Delta(delta) = entry else {
                unreachable!()
            };
            // Exact pre-change estimate for this fixed entity-only fixture:
            // all other history channels are empty and the label is literal.
            assert!(
                delta.structure.is_none()
                    && delta.parametric_constraints.is_empty()
                    && delta.named_parameters.is_none()
                    && delta.visibility_states.is_none()
                    && delta.reference_designations.is_empty()
                    && delta.reference_session.is_none()
                    && delta.active_layer.is_none()
                    && delta.selected_before.is_empty()
                    && delta.selected_after.is_empty()
            );
            delta.entities.len() * 512 + entry.label().len()
        }

        fn retained_vertices(history: &HistoryState) -> usize {
            let mut seen = rustc_hash::FxHashSet::default();
            history
                .undo_stack
                .iter()
                .chain(&history.redo_stack)
                .map(|entry| {
                    let HistorySnapshot::Delta(delta) = entry else {
                        unreachable!()
                    };
                    delta
                        .entities
                        .iter()
                        .flat_map(|(_, before, after)| before.iter().chain(after))
                        .filter(|entity| seen.insert(Arc::as_ptr(entity) as usize))
                        .map(|entity| match entity.as_ref() {
                            EntityType::LwPolyline(polyline) => capacity(&polyline.vertices),
                            _ => unreachable!(),
                        })
                        .sum::<usize>()
                })
                .sum()
        }

        // Run arms sequentially so the baseline cannot keep the new arm's
        // allocations alive. Sample after discarded entries have been dropped.
        let before = {
            let mut history = fixture();
            let mut bytes: usize = history.undo_stack.iter().map(legacy_bytes).sum();
            let mut discarded = Vec::new();
            while history.undo_stack.len() > 256 || bytes > LIMIT {
                let entry = history.undo_stack.drain_oldest(1).next().unwrap();
                bytes -= legacy_bytes(&entry);
                discarded.push(entry);
            }
            drop(discarded);
            (history.undo_stack.len(), retained_vertices(&history), bytes)
        };
        let after = {
            let mut history = fixture();
            drop(trim(&mut history, 256, LIMIT));
            let mut entities = EntityBudget::default();
            let estimated: usize = history
                .undo_stack
                .iter()
                .map(|entry| entry.estimated_overhead_bytes() + entities.snapshot(entry, true))
                .sum();
            assert!(estimated <= LIMIT);
            (
                history.undo_stack.len(),
                retained_vertices(&history),
                estimated,
            )
        };
        assert_eq!(before.0, ENTRIES);
        assert!(after.0 < before.0 && after.1 < before.1);
        eprintln!(
            "{}",
            serde_json::json!({
                "benchmark": "undo_budget_before_after_retention", "schema": 1,
                "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
                "entries": ENTRIES, "vertices_per_entry": VERTICES,
                "vertex_size_bytes": size_of::<document::entities::LwVertex>(),
                "limit_bytes": LIMIT, "entry_limit": 256,
                "before": {"retained_entries": before.0, "retained_vertex_capacity_bytes": before.1, "budget_estimate_bytes": before.2},
                "after": {"retained_entries": after.0, "retained_vertex_capacity_bytes": after.1, "budget_estimate_bytes": after.2},
                "scope": "unique retained polyline vertex-buffer capacity after eviction and synchronous drop; excludes other allocations, allocator overhead, RSS and deferred-drop backlog; baseline is the pre-change policy on the same populated fixture"
            })
        );
    }
}

#[cfg(all(test, feature = "performance-audit"))]
#[path = "memory_audit.rs"]
mod performance_audit;

#[cfg(test)]
#[path = "memory_incremental.rs"]
mod incremental_tests;
