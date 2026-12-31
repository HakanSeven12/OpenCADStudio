//! The spatial structures the index is made of: a world-XY grid and 2D and 3D
//! box trees.

use super::*;

const TARGET_ENTRIES_PER_CELL: usize = 8;
const MAX_SPAN_CELLS: u64 = 64;
const MAX_AXIS_CELLS: u32 = 8_192;


/// Round coarse boxes outward. Only the bounds are compacted, so a
/// slightly larger box may add candidates but every hit keeps its precision.
#[derive(Clone, Copy)]
pub(super) struct Bounds3([f32; 6]);

impl Bounds3 {
    pub(super) fn new(bounds: [f64; 6]) -> Self {
        Self(std::array::from_fn(|i| {
            let value = bounds[i];
            debug_assert!(value.is_finite());
            let rounded = value as f32;
            let decoded = f64::from(rounded);
            if i < 3 && decoded > value {
                rounded.next_down()
            } else if i >= 3 && decoded < value {
                rounded.next_up()
            } else {
                rounded
            }
        }))
    }

    pub(super) fn at(self, i: usize) -> f64 {
        // Extreme finite doubles outside the f32 range get the largest
        // finite bound in this direction, keeping the grid coordinates finite.
        f64::from(self.0[i]).clamp(-f64::MAX, f64::MAX)
    }

    pub(super) fn xyz(self) -> [f64; 6] {
        std::array::from_fn(|i| self.at(i))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Entry3<T> {
    pub(super) aabb: Bounds3,
    pub(super) value: T,
}

impl<T> Entry3<T> {
    pub(super) fn new(aabb: [f64; 6], value: T) -> Self {
        Self {
            aabb: Bounds3::new(aabb),
            value,
        }
    }
}

fn entry_aabb2<T>(entry: &Entry3<T>) -> [f64; 4] {
    let bounds = entry.aabb;
    [bounds.at(0), bounds.at(1), bounds.at(3), bounds.at(4)]
}

#[derive(Default)]
pub(super) struct SpatialBvh2 {
    pub(super) bvh: parry2d_f64::partitioning::Bvh,
    /// Entry index of each BVH leaf (leaves are numbered `0..n`).
    ids: Vec<u32>,
}

impl SpatialBvh2 {
    pub(super) fn build<T>(entries: &[Entry3<T>], order: Vec<u32>) -> Self {
        use parry2d_f64::bounding_volume::Aabb;
        use parry2d_f64::math::Vector;
        use parry2d_f64::partitioning::{Bvh, BvhBuildStrategy};

        if order.is_empty() {
            return Self::default();
        }
        // Leaves are numbered 0..n and mapped back to entry indices on query:
        // parry's `Bvh::from_iter` only builds one- and two-leaf trees whose
        // leaf ids are 0 / 0 and 1 (other ids panic with "key not present").
        let leaves = order.iter().enumerate().map(|(leaf, &idx)| {
            let aabb = entry_aabb2(&entries[idx as usize]);
            (
                leaf,
                Aabb::new(Vector::new(aabb[0], aabb[1]), Vector::new(aabb[2], aabb[3])),
            )
        });
        Self {
            bvh: Bvh::from_iter(BvhBuildStrategy::Binned, leaves),
            ids: order,
        }
    }

    pub(super) fn query<T>(&self, _entries: &[Entry3<T>], query: [f64; 4], out: &mut Vec<u32>) {
        use parry2d_f64::bounding_volume::Aabb;
        use parry2d_f64::math::Vector;

        if self.bvh.is_empty() {
            return;
        }
        let query_aabb = Aabb::new(
            Vector::new(query[0], query[1]),
            Vector::new(query[2], query[3]),
        );
        out.extend(
            self.bvh
                .intersect_aabb(&query_aabb)
                .map(|leaf| self.ids[leaf as usize]),
        );
    }
}

pub(super) struct SpatialBvh3 {
    pub(super) bvh: parry3d_f64::partitioning::Bvh,
}

impl SpatialBvh3 {
    pub(super) fn build<T>(entries: &[Entry3<T>]) -> Self {
        use parry3d_f64::bounding_volume::Aabb;
        use parry3d_f64::math::Vector;
        use parry3d_f64::partitioning::{Bvh, BvhBuildStrategy};

        if entries.is_empty() {
            return Self { bvh: Bvh::new() };
        }
        let leaves = entries.iter().enumerate().map(|(idx, entry)| {
            let b = entry.aabb.xyz();
            (
                idx,
                Aabb::new(
                    Vector::new(b[0], b[1], b[2]),
                    Vector::new(b[3], b[4], b[5]),
                ),
            )
        });
        Self {
            bvh: Bvh::from_iter(BvhBuildStrategy::Binned, leaves),
        }
    }

    pub(super) fn query_screen<T: Copy + Ord>(
        &self,
        entries: &[Entry3<T>],
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<T> {
        use parry3d_f64::partitioning::TraversalAction;

        if self.bvh.is_empty() {
            return Vec::new();
        }
        let frustum = ScreenRectFrustum::new(screen_rect, view_rot, eye, bounds);
        let mut entry_indices = Vec::new();
        self.bvh.traverse(|node| {
            let mins = node.mins();
            let maxs = node.maxs();
            if !frustum.aabb_intersects(
                [mins.x, mins.y, mins.z],
                [maxs.x, maxs.y, maxs.z],
            ) {
                return TraversalAction::Prune;
            }
            if let Some(leaf_id) = node.leaf_data() {
                if let Some(entry) = entries.get(leaf_id as usize) {
                    entry_indices.push(entry.value);
                }
            }
            TraversalAction::Continue
        });
        entry_indices.sort_unstable();
        entry_indices.dedup();
        entry_indices
    }
}

/// Shared, local-coordinate broad phase for a large block prototype. Nested
/// stubs and geometry with incomplete bounds stay in the conservative list.
pub(super) struct PrototypeScreenIndex {
    pub(super) entries: Vec<Entry3<usize>>,
    pub(super) tree: SpatialBvh3,
    pub(super) unbounded: Vec<usize>,
}

impl PrototypeScreenIndex {
    pub(super) fn build(prototype: &[WireModel]) -> Self {
        let mut entries = Vec::with_capacity(prototype.len());
        let mut unbounded = Vec::new();
        let mut nested = rustc_hash::FxHashMap::default();
        for (index, wire) in prototype.iter().enumerate() {
            if let Some(bounds) = prototype_wire_bounds(wire, &mut nested) {
                entries.push(Entry3::new(bounds, index));
            } else {
                unbounded.push(index);
            }
        }
        let tree = SpatialBvh3::build(&entries);
        Self { entries, tree, unbounded }
    }

    pub(super) fn query(&self, query: ([f32; 4], Mat4, DVec3, Rectangle), offset: [f64; 3]) -> Vec<usize> {
        let (rect, view, eye, bounds) = query;
        let mut selected = self.tree.query_screen(&self.entries, rect, view, eye - DVec3::from_array(offset), bounds);
        selected.extend_from_slice(&self.unbounded);
        selected.sort_unstable();
        selected.dedup();
        selected
    }
}

/// Conservative bounds of a translated leaf or nested prototype in its own
/// coordinates. Unknown geometry stays unbounded, never silently discarded.
pub(super) fn prototype_wire_bounds(
    wire: &WireModel,
    nested: &mut rustc_hash::FxHashMap<usize, Option<[f64; 6]>>,
) -> Option<[f64; 6]> {
    use crate::scene::model::wire_model::TangentGeom;
    let mut bounds = if let Some(stub) = wire.stub() {
        if stub.linear.is_some() {
            return None;
        }
        let key = Arc::as_ptr(&stub.prototype) as usize;
        let local = if let Some(known) = nested.get(&key) {
            *known
        } else {
            let union = stub.prototype.iter().try_fold(
                [f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
                |mut union, child| {
                    let child = prototype_wire_bounds(child, nested)?;
                    for axis in 0..3 {
                        union[axis] = union[axis].min(child[axis]);
                        union[axis+3] = union[axis+3].max(child[axis+3]);
                    }
                    Some(union)
                },
            );
            nested.insert(key, union);
            union
        }?;
        std::array::from_fn(|axis| local[axis] + stub.delta[axis % 3])
    } else {
        if wire.point_marker.is_some() {
            return None;
        }
        finite_wire_aabb3(wire)?
    };
    // Arc/chord tessellation bounds can be slightly smaller than the analytic
    // curve. Inflate to a conservative sphere for every exact curve.
    for geom in &wire.tangent_geoms {
        let (center, radius) = match *geom {
            TangentGeom::Line { p1, p2 } => {
                if !p1.iter().chain(p2.iter()).all(|v| v.is_finite()) {
                    return None;
                }
                for axis in 0..3 {
                    bounds[axis] = bounds[axis].min(f64::from(p1[axis].min(p2[axis])));
                    bounds[axis + 3] = bounds[axis + 3].max(f64::from(p1[axis].max(p2[axis])));
                }
                continue;
            }
            TangentGeom::Circle { center, radius } => (center.map(f64::from), f64::from(radius).abs()),
            TangentGeom::PlanarCircle { center, axis_x, axis_y, radius }
            | TangentGeom::Arc { center, axis_x, axis_y, radius, .. } => (
                center, radius.abs() * (DVec3::from_array(axis_x).length() + DVec3::from_array(axis_y).length()),
            ),
            TangentGeom::PlanarEllipse { center, major_axis, minor_axis_ratio, .. } => (
                center, DVec3::from_array(major_axis).length() * (1.0 + minor_axis_ratio.abs()),
            ),
        };
        if !radius.is_finite() || !center.iter().all(|v| v.is_finite()) {
            return None;
        }
        for axis in 0..3 {
            bounds[axis] = bounds[axis].min(center[axis] - radius);
            bounds[axis+3] = bounds[axis+3].max(center[axis] + radius);
        }
    }
    bounds.iter().all(|v| v.is_finite()).then_some(bounds)
}

const PROTOTYPE_SCREEN_INDEX_MIN_WIRES: usize = 128;
type PrototypeScreenCacheEntry = (std::sync::Weak<Vec<WireModel>>, Arc<PrototypeScreenIndex>);

pub(super) fn prototype_screen_index(prototype: &Arc<Vec<WireModel>>) -> Option<Arc<PrototypeScreenIndex>> {
    if prototype.len() < PROTOTYPE_SCREEN_INDEX_MIN_WIRES {
        return None;
    }
    // Weak ownership keeps closed drawings and old block definitions reclaimable.
    // Bound the number and total size of indexes kept across active drawings.
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::VecDeque<PrototypeScreenCacheEntry>>> = std::sync::OnceLock::new();
    const MAX_ENTRIES: usize = 64;
    const MAX_WIRES: usize = 1_000_000;
    let cache = CACHE.get_or_init(Default::default);
    let weak = Arc::downgrade(prototype);
    let find = |cache: &mut std::collections::VecDeque<PrototypeScreenCacheEntry>| {
        cache.retain(|(source, _)| source.strong_count() > 0);
        let i = cache.iter().position(|(source, _)| source.ptr_eq(&weak))?;
        let entry = cache.remove(i)?;
        let result = Arc::clone(&entry.1);
        cache.push_back(entry);
        Some(result)
    };
    if let Some(index) = find(&mut cache.lock().unwrap_or_else(|e| e.into_inner())) {
        return Some(index);
    }
    let index = Arc::new(PrototypeScreenIndex::build(prototype));
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = find(&mut cache) {
        return Some(existing);
    }
    let mut count: usize = cache.iter().map(|(_, index)| index.entries.len() + index.unbounded.len()).sum();
    while !cache.is_empty() && (cache.len() >= MAX_ENTRIES || count + prototype.len() > MAX_WIRES) {
        if let Some((_, evicted)) = cache.pop_front() {
            count -= evicted.entries.len() + evicted.unbounded.len();
        }
    }
    cache.push_back((weak, Arc::clone(&index)));
    Some(index)
}

pub(super) fn prepare_prototype_screen_indexes(wires: &[WireModel]) {
    fn visit(wires: &[WireModel], visited: &mut rustc_hash::FxHashSet<usize>) {
        for wire in wires {
            if let Some(stub) = wire.stub() {
                if stub.linear.is_none() && visited.insert(Arc::as_ptr(&stub.prototype) as usize) {
                    prototype_screen_index(&stub.prototype);
                    visit(&stub.prototype, visited);
                }
            }
        }
    }
    visit(wires, &mut rustc_hash::FxHashSet::default());
}

pub(super) struct SpatialGrid {
    pub(super) min: [f64; 2],
    pub(super) cell: f64,
    cols: u32,
    pub(super) rows: u32,
    cell_offsets: Vec<u32>,
    cell_entries: Vec<u32>,
    pub(super) oversized: SpatialBvh2,
}

/// How a grid divides the plan.
struct GridCells {
    min: [f64; 2],
    cell: f64,
    cols: u32,
    rows: u32,
}

impl GridCells {
    /// First and last column, first and last row of a box; `None` when it
    /// covers more cells than one entry may be listed in.
    fn span<T>(&self, entry: &Entry3<T>) -> Option<[u32; 4]> {
        let Self { min, cell, cols, rows } = *self;
        let col_of = |x: f64| (((x - min[0]) / cell).floor()).clamp(0.0, (cols - 1) as f64) as u32;
        let row_of = |y: f64| (((y - min[1]) / cell).floor()).clamp(0.0, (rows - 1) as f64) as u32;
        let aabb = entry_aabb2(entry);
        let c0 = col_of(aabb[0]);
        let c1 = col_of(aabb[2]);
        let r0 = row_of(aabb[1]);
        let r1 = row_of(aabb[3]);
        let span = (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64;
        (span <= MAX_SPAN_CELLS).then_some([c0, c1, r0, r1])
    }

    /// How many boxes each cell lists, and the boxes that cover too many.
    #[cfg(not(target_arch = "wasm32"))]
    fn count<T: Sync>(&self, entries: &[Entry3<T>], cell_count: usize) -> (Vec<u32>, Vec<u32>) {
        let cols = self.cols;
        use crate::par::prelude::*;
        use std::sync::atomic::{AtomicU32, Ordering};

        let counts: Vec<AtomicU32> = (0..cell_count).map(|_| AtomicU32::new(0)).collect();
        let oversized: Vec<u32> = entries
            .par_iter()
            .enumerate()
            .filter_map(|(idx, entry)| {
                let Some([c0, c1, r0, r1]) = self.span(entry) else {
                    return Some(idx as u32);
                };
                for row in r0..=r1 {
                    let base = row as usize * cols as usize;
                    for col in c0..=c1 {
                        counts[base + col as usize].fetch_add(1, Ordering::Relaxed);
                    }
                }
                None
            })
            .collect();
        (
            counts
                .into_iter()
                .map(AtomicU32::into_inner)
                .collect::<Vec<u32>>(),
            oversized,
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn count<T: Sync>(&self, entries: &[Entry3<T>], cell_count: usize) -> (Vec<u32>, Vec<u32>) {
        let cols = self.cols;
        let mut counts = vec![0u32; cell_count];
        let mut oversized = Vec::new();
        for (idx, entry) in entries.iter().enumerate() {
            let Some([c0, c1, r0, r1]) = self.span(entry) else {
                oversized.push(idx as u32);
                continue;
            };
            for row in r0..=r1 {
                let base = row as usize * cols as usize;
                for col in c0..=c1 {
                    counts[base + col as usize] += 1;
                }
            }
        }
        (counts, oversized)
    }

    /// The boxes of every cell, one cell after another.
    #[cfg(not(target_arch = "wasm32"))]
    fn fill<T: Sync>(&self, entries: &[Entry3<T>], cell_starts: &[u32], listed: u32) -> Vec<u32> {
        let cols = self.cols;
        use crate::par::prelude::*;
        use std::sync::atomic::{AtomicU32, Ordering};

        let cursors: Vec<AtomicU32> = cell_starts
            .iter()
            .copied()
            .map(AtomicU32::new)
            .collect();
        let slots: Vec<AtomicU32> = (0..listed as usize)
            .map(|_| AtomicU32::new(0))
            .collect();
        entries.par_iter().enumerate().for_each(|(idx, entry)| {
            let Some([c0, c1, r0, r1]) = self.span(entry) else {
                return;
            };
            for row in r0..=r1 {
                let base = row as usize * cols as usize;
                for col in c0..=c1 {
                    let cell_idx = base + col as usize;
                    let cursor = cursors[cell_idx].fetch_add(1, Ordering::Relaxed);
                    slots[cursor as usize].store(idx as u32, Ordering::Relaxed);
                }
            }
        });
        slots.into_iter().map(AtomicU32::into_inner).collect()
    }

    #[cfg(target_arch = "wasm32")]
    fn fill<T: Sync>(&self, entries: &[Entry3<T>], cell_starts: &[u32], listed: u32) -> Vec<u32> {
        let cols = self.cols;
        let mut cell_entries = vec![0u32; listed as usize];
        let mut cursors = cell_starts.to_vec();
        for (idx, entry) in entries.iter().enumerate() {
            let Some([c0, c1, r0, r1]) = self.span(entry) else {
                continue;
            };
            for row in r0..=r1 {
                let base = row as usize * cols as usize;
                for col in c0..=c1 {
                    let cell_idx = base + col as usize;
                    let cursor = &mut cursors[cell_idx];
                    cell_entries[*cursor as usize] = idx as u32;
                    *cursor += 1;
                }
            }
        }
        cell_entries
    }
}

impl SpatialGrid {
    pub(super) fn build<T: Sync>(entries: &[Entry3<T>]) -> Self {
        if entries.is_empty() {
            return Self {
                min: [0.0; 2],
                cell: 1.0,
                cols: 1,
                rows: 1,
                cell_offsets: vec![0, 0],
                cell_entries: Vec::new(),
                oversized: SpatialBvh2::default(),
            };
        }

        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for entry in entries {
            let aabb = entry_aabb2(entry);
            min[0] = min[0].min(aabb[0]);
            min[1] = min[1].min(aabb[1]);
            max[0] = max[0].max(aabb[2]);
            max[1] = max[1].max(aabb[3]);
        }
        let ext_x = (max[0] - min[0]).max(1e-9);
        let ext_y = (max[1] - min[1]).max(1e-9);
        let target_cells = ((entries.len() / TARGET_ENTRIES_PER_CELL).max(1)) as f64;
        let cell = ((ext_x * ext_y) / target_cells)
            .sqrt()
            .max(ext_x / (MAX_AXIS_CELLS - 1) as f64)
            .max(ext_y / (MAX_AXIS_CELLS - 1) as f64)
            .max(1e-9);
        let cells = GridCells {
            min,
            cell,
            cols: (((ext_x / cell).ceil() as u64) + 1).clamp(1, MAX_AXIS_CELLS as u64) as u32,
            rows: (((ext_y / cell).ceil() as u64) + 1).clamp(1, MAX_AXIS_CELLS as u64) as u32,
        };
        let cell_count = cells.cols as usize * cells.rows as usize;
        if cell_count > 1_048_576 {
            return Self::hierarchical(entries);
        }

        let (counts, oversized) = cells.count(entries, cell_count);
        // A long entity can be replicated into up to MAX_SPAN_CELLS cells.
        // Use one tree entry per feature if that replication is too costly.
        let memberships = counts
            .iter()
            .fold(0usize, |sum, count| sum.saturating_add(*count as usize));
        if memberships > entries.len().saturating_mul(8).max(65_536) {
            return Self::hierarchical(entries);
        }
        let mut cell_offsets = Vec::with_capacity(cell_count + 1);
        cell_offsets.push(0);
        for count in counts {
            cell_offsets.push(cell_offsets.last().copied().unwrap_or(0) + count);
        }

        let cell_entries = cells.fill(entries, &cell_offsets[..cell_count], cell_offsets.last().copied().unwrap_or(0));
        let oversized = SpatialBvh2::build(entries, oversized);

        Self {
            min,
            cell,
            cols: cells.cols,
            rows: cells.rows,
            cell_offsets,
            cell_entries,
            oversized,
        }
    }

    fn hierarchical<T>(entries: &[Entry3<T>]) -> Self {
        let indices = (0..entries.len()).map(|index| index as u32).collect();
        Self {
            min: [0.0; 2],
            cell: 1.0,
            cols: 0,
            rows: 0,
            cell_offsets: Vec::new(),
            cell_entries: Vec::new(),
            oversized: SpatialBvh2::build(entries, indices),
        }
    }

    fn query_unordered<T: Copy>(&self, entries: &[Entry3<T>], query: [f64; 4]) -> Vec<T> {
        let mut indices = Vec::new();
        self.oversized.query(entries, query, &mut indices);
        let mut out: Vec<T> = indices
            .into_iter()
            .filter_map(|idx| {
                let entry = entries.get(idx as usize)?;
                aabb_overlaps(entry_aabb2(entry), query).then_some(entry.value)
            })
            .collect();

        let grid_max_x = self.min[0] + self.cols as f64 * self.cell;
        let grid_max_y = self.min[1] + self.rows as f64 * self.cell;
        if self.cols == 0
            || query[2] < self.min[0]
            || query[3] < self.min[1]
            || query[0] > grid_max_x
            || query[1] > grid_max_y
        {
            return out;
        }
        let col = |x: f64| {
            (((x - self.min[0]) / self.cell).floor()).clamp(0.0, (self.cols - 1) as f64) as u32
        };
        let row = |y: f64| {
            (((y - self.min[1]) / self.cell).floor()).clamp(0.0, (self.rows - 1) as f64) as u32
        };
        let (row_lo, row_hi) = (row(query[1]), row(query[3]));
        let (col_lo, col_hi) = (col(query[0]), col(query[2]));

        // One growth instead of a chain of reallocations: a box over the whole
        // drawing lands nearly every entry here.
        let spanned: usize = (row_lo..=row_hi)
            .map(|r| {
                let base = r as usize * self.cols as usize;
                let start = self.cell_offsets[base + col_lo as usize] as usize;
                let end = self.cell_offsets[base + col_hi as usize + 1] as usize;
                end.saturating_sub(start)
            })
            .sum();
        out.reserve(spanned);

        for r in row_lo..=row_hi {
            let base = r as usize * self.cols as usize;
            for c in col_lo..=col_hi {
                let cell_idx = base + c as usize;
                let start = self.cell_offsets[cell_idx] as usize;
                let end = self.cell_offsets[cell_idx + 1] as usize;
                out.extend(self.cell_entries[start..end].iter().filter_map(|&idx| {
                    let entry = entries.get(idx as usize)?;
                    aabb_overlaps(entry_aabb2(entry), query).then_some(entry.value)
                }));
            }
        }
        out
    }

    pub(super) fn query<T: Copy + Ord>(&self, entries: &[Entry3<T>], query: [f64; 4]) -> Vec<T> {
        let mut entry_indices = Vec::new();
        self.oversized.query(entries, query, &mut entry_indices);
        let grid_max_x = self.min[0] + self.cols as f64 * self.cell;
        let grid_max_y = self.min[1] + self.rows as f64 * self.cell;
        if self.cols != 0
            && query[2] >= self.min[0]
            && query[3] >= self.min[1]
            && query[0] <= grid_max_x
            && query[1] <= grid_max_y
        {
            let col = |x: f64| {
                (((x - self.min[0]) / self.cell).floor()).clamp(0.0, (self.cols - 1) as f64) as u32
            };
            let row = |y: f64| {
                (((y - self.min[1]) / self.cell).floor()).clamp(0.0, (self.rows - 1) as f64) as u32
            };
            for r in row(query[1])..=row(query[3]) {
                let base = r as usize * self.cols as usize;
                for c in col(query[0])..=col(query[2]) {
                    let cell_idx = base + c as usize;
                    let start = self.cell_offsets[cell_idx] as usize;
                    let end = self.cell_offsets[cell_idx + 1] as usize;
                    entry_indices.extend_from_slice(&self.cell_entries[start..end]);
                }
            }
        }

        entry_indices.sort_unstable();
        entry_indices.dedup();
        let mut out: Vec<T> = entry_indices
            .into_iter()
            .filter_map(|idx| {
                let entry = entries.get(idx as usize)?;
                aabb_overlaps(entry_aabb2(entry), query).then_some(entry.value)
            })
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

pub(super) struct SpatialSet<T> {
    pub(super) entries: Vec<Entry3<T>>,
    pub(super) xy: std::sync::OnceLock<SpatialGrid>,
    pub(super) xyz: std::sync::OnceLock<SpatialBvh3>,
}

impl<T: Copy + Ord + Sync> SpatialSet<T> {
    pub(super) fn build(entries: Vec<Entry3<T>>) -> Self {
        let set = Self::deferred(entries);
        set.xy_grid();
        set
    }

    pub(super) fn deferred(mut entries: Vec<Entry3<T>>) -> Self {
        // Reservations are upper bounds that include invalid points and
        // empty runs. Avoid holding large unused tails in the finished index.
        if entries.capacity().saturating_sub(entries.len()) > entries.len() / 4
            && entries.capacity().saturating_sub(entries.len()) * std::mem::size_of::<Entry3<T>>() >= 64 * 1024
        {
            entries.shrink_to_fit();
        }
        Self {
            entries,
            xy: std::sync::OnceLock::new(),
            xyz: std::sync::OnceLock::new(),
        }
    }

    fn xy_grid(&self) -> &SpatialGrid {
        self.xy.get_or_init(|| SpatialGrid::build(&self.entries))
    }

    pub(super) fn estimated_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<Entry3<T>>()
            + self.xy.get().map_or(0, |grid| {
                (grid.cell_offsets.capacity() + grid.cell_entries.capacity()) * 4
                    + grid.oversized.ids.capacity() * 96
            })
            + self.xyz.get().map_or(0, |_| self.entries.len() * 128)
    }

    pub(super) fn query_xy(&self, aabb: [f64; 4]) -> Vec<T> {
        self.xy_grid().query(&self.entries, aabb)
    }

    pub(super) fn screen_ready(&self) -> bool {
        self.xyz.get().is_some()
    }

    /// See [`SpatialGrid::query_unordered`] — same set, no sort, duplicates in.
    pub(super) fn query_xy_unordered(&self, aabb: [f64; 4]) -> Vec<T> {
        self.xy_grid().query_unordered(&self.entries, aabb)
    }

    pub(super) fn query_xy_selection(&self, aabb: [f64; 4], ordered: bool) -> Vec<T> {
        if ordered {
            self.query_xy(aabb)
        } else {
            self.query_xy_unordered(aabb)
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_screen(&self) {
        self.xyz.get_or_init(|| SpatialBvh3::build(&self.entries));
    }

    pub(super) fn query_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<T> {
        self.xyz
            .get_or_init(|| SpatialBvh3::build(&self.entries))
            .query_screen(&self.entries, screen_rect, view_rot, eye, bounds)
    }
}
