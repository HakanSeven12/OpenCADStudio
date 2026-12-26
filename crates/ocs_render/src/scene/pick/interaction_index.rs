//! Shared spatial broad phase for cursor and area interactions.
//!
//! Exact snap and selection rules remain in their consumers. This index only
//! narrows large resident wire sets to local wire/sub-primitive candidates:
//! compact world-XY grids for plan views and projected 3D BVHs for tilted or
//! perspective views.

use crate::scene::model::wire_model::WireModel;
use crate::snap::wire_source::{
    GlyphRef, KeySegmentRef, KeyVertexRef, SegmentRef, SharedWireRuns, SnapPointRef, TriangleRef,
    WireIter, WireSource,
};
use glam::{DVec3, Mat4};
use iced::Rectangle;
use std::sync::Arc;

const TARGET_ENTRIES_PER_CELL: usize = 8;
const MAX_SPAN_CELLS: u64 = 64;
const MAX_AXIS_CELLS: u32 = 8_192;


/// Round coarse boxes outward. Only the bounds are compacted, so a
/// slightly larger box may add candidates but every hit keeps its precision.
#[derive(Clone, Copy)]
struct Bounds3([f32; 6]);

impl Bounds3 {
    fn new(bounds: [f64; 6]) -> Self {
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

    fn at(self, i: usize) -> f64 {
        // Extreme finite doubles outside the f32 range get the largest
        // finite bound in this direction, keeping the grid coordinates finite.
        f64::from(self.0[i]).clamp(-f64::MAX, f64::MAX)
    }

    fn xyz(self) -> [f64; 6] {
        std::array::from_fn(|i| self.at(i))
    }
}

#[derive(Clone, Copy)]
struct Entry3<T> {
    aabb: Bounds3,
    value: T,
}

impl<T> Entry3<T> {
    fn new(aabb: [f64; 6], value: T) -> Self {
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
struct SpatialBvh2 {
    bvh: parry2d_f64::partitioning::Bvh,
    /// Entry index of each BVH leaf (leaves are numbered `0..n`).
    ids: Vec<u32>,
}

impl SpatialBvh2 {
    fn build<T>(entries: &[Entry3<T>], order: Vec<u32>) -> Self {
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

    fn query<T>(&self, _entries: &[Entry3<T>], query: [f64; 4], out: &mut Vec<u32>) {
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

struct SpatialBvh3 {
    bvh: parry3d_f64::partitioning::Bvh,
}

impl SpatialBvh3 {
    fn build<T>(entries: &[Entry3<T>]) -> Self {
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

    fn query_screen<T: Copy + Ord>(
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
struct PrototypeScreenIndex {
    entries: Vec<Entry3<usize>>,
    tree: SpatialBvh3,
    unbounded: Vec<usize>,
}

impl PrototypeScreenIndex {
    fn build(prototype: &[WireModel]) -> Self {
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

    fn query(&self, query: ([f32; 4], Mat4, DVec3, Rectangle), offset: [f64; 3]) -> Vec<usize> {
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
fn prototype_wire_bounds(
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

fn prototype_screen_index(prototype: &Arc<Vec<WireModel>>) -> Option<Arc<PrototypeScreenIndex>> {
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

fn prepare_prototype_screen_indexes(wires: &[WireModel]) {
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

struct SpatialGrid {
    min: [f64; 2],
    cell: f64,
    cols: u32,
    rows: u32,
    cell_offsets: Vec<u32>,
    cell_entries: Vec<u32>,
    oversized: SpatialBvh2,
}

impl SpatialGrid {
    fn build<T: Sync>(entries: &[Entry3<T>]) -> Self {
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
        let cols = (((ext_x / cell).ceil() as u64) + 1).clamp(1, MAX_AXIS_CELLS as u64) as u32;
        let rows = (((ext_y / cell).ceil() as u64) + 1).clamp(1, MAX_AXIS_CELLS as u64) as u32;
        let cell_count = cols as usize * rows as usize;
        if cell_count > 1_048_576 {
            return Self::hierarchical(entries);
        }

        let col_of = |x: f64| (((x - min[0]) / cell).floor()).clamp(0.0, (cols - 1) as f64) as u32;
        let row_of = |y: f64| (((y - min[1]) / cell).floor()).clamp(0.0, (rows - 1) as f64) as u32;

        #[cfg(not(target_arch = "wasm32"))]
        let (counts, oversized) = {
            use crate::par::prelude::*;
            use std::sync::atomic::{AtomicU32, Ordering};

            let counts: Vec<AtomicU32> = (0..cell_count).map(|_| AtomicU32::new(0)).collect();
            let oversized: Vec<u32> = entries
                .par_iter()
                .enumerate()
                .filter_map(|(idx, entry)| {
                    let aabb = entry_aabb2(entry);
                    let c0 = col_of(aabb[0]);
                    let c1 = col_of(aabb[2]);
                    let r0 = row_of(aabb[1]);
                    let r1 = row_of(aabb[3]);
                    let span = (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64;
                    if span > MAX_SPAN_CELLS {
                        return Some(idx as u32);
                    }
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
        };
        #[cfg(target_arch = "wasm32")]
        let (counts, oversized) = {
            let mut counts = vec![0u32; cell_count];
            let mut oversized = Vec::new();
            for (idx, entry) in entries.iter().enumerate() {
                let aabb = entry_aabb2(entry);
                let c0 = col_of(aabb[0]);
                let c1 = col_of(aabb[2]);
                let r0 = row_of(aabb[1]);
                let r1 = row_of(aabb[3]);
                let span = (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64;
                if span > MAX_SPAN_CELLS {
                    oversized.push(idx as u32);
                    continue;
                }
                for row in r0..=r1 {
                    let base = row as usize * cols as usize;
                    for col in c0..=c1 {
                        counts[base + col as usize] += 1;
                    }
                }
            }
            (counts, oversized)
        };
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

        #[cfg(not(target_arch = "wasm32"))]
        let cell_entries = {
            use crate::par::prelude::*;
            use std::sync::atomic::{AtomicU32, Ordering};

            let cursors: Vec<AtomicU32> = cell_offsets[..cell_count]
                .iter()
                .copied()
                .map(AtomicU32::new)
                .collect();
            let slots: Vec<AtomicU32> = (0..*cell_offsets.last().unwrap_or(&0) as usize)
                .map(|_| AtomicU32::new(0))
                .collect();
            entries.par_iter().enumerate().for_each(|(idx, entry)| {
                let aabb = entry_aabb2(entry);
                let c0 = col_of(aabb[0]);
                let c1 = col_of(aabb[2]);
                let r0 = row_of(aabb[1]);
                let r1 = row_of(aabb[3]);
                let span = (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64;
                if span > MAX_SPAN_CELLS {
                    return;
                }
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
        };
        #[cfg(target_arch = "wasm32")]
        let cell_entries = {
            let mut cell_entries = vec![0u32; *cell_offsets.last().unwrap_or(&0) as usize];
            let mut cursors = cell_offsets[..cell_count].to_vec();
            for (idx, entry) in entries.iter().enumerate() {
                let aabb = entry_aabb2(entry);
                let c0 = col_of(aabb[0]);
                let c1 = col_of(aabb[2]);
                let r0 = row_of(aabb[1]);
                let r1 = row_of(aabb[3]);
                let span = (c1 - c0 + 1) as u64 * (r1 - r0 + 1) as u64;
                if span > MAX_SPAN_CELLS {
                    continue;
                }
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
        };
        let oversized = SpatialBvh2::build(entries, oversized);

        Self {
            min,
            cell,
            cols,
            rows,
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

    fn query<T: Copy + Ord>(&self, entries: &[Entry3<T>], query: [f64; 4]) -> Vec<T> {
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

struct SpatialSet<T> {
    entries: Vec<Entry3<T>>,
    xy: std::sync::OnceLock<SpatialGrid>,
    xyz: std::sync::OnceLock<SpatialBvh3>,
}

impl<T: Copy + Ord + Sync> SpatialSet<T> {
    fn build(entries: Vec<Entry3<T>>) -> Self {
        let set = Self::deferred(entries);
        set.xy_grid();
        set
    }

    fn deferred(mut entries: Vec<Entry3<T>>) -> Self {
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

    fn estimated_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<Entry3<T>>()
            + self.xy.get().map_or(0, |grid| {
                (grid.cell_offsets.capacity() + grid.cell_entries.capacity()) * 4
                    + grid.oversized.ids.capacity() * 96
            })
            + self.xyz.get().map_or(0, |_| self.entries.len() * 128)
    }

    fn query_xy(&self, aabb: [f64; 4]) -> Vec<T> {
        self.xy_grid().query(&self.entries, aabb)
    }

    fn screen_ready(&self) -> bool {
        self.xyz.get().is_some()
    }

    /// See [`SpatialGrid::query_unordered`] — same set, no sort, duplicates in.
    fn query_xy_unordered(&self, aabb: [f64; 4]) -> Vec<T> {
        self.xy_grid().query_unordered(&self.entries, aabb)
    }

    fn query_xy_selection(&self, aabb: [f64; 4], ordered: bool) -> Vec<T> {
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

    fn query_screen(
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

// Keep contiguous tessellation segments together in the broad phase. The
// exact hit test still evaluates the original world-space segment endpoints.
const SEGMENTS_PER_RUN: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SegmentRun {
    wire: u32,
    start: u32,
    valid: u8,
}

struct SegmentSet(SpatialSet<SegmentRun>);

impl SegmentSet {
    fn expand(runs: Vec<SegmentRun>) -> Vec<SegmentRef> {
        runs.into_iter()
            .flat_map(|run| {
                (0..SEGMENTS_PER_RUN as u32)
                    .filter(move |offset| run.valid & (1 << offset) != 0)
                    .map(move |offset| SegmentRef {
                        wire: run.wire,
                        start: run.start + offset,
                    })
            })
            .collect()
    }

    fn query_xy(&self, aabb: [f64; 4]) -> Vec<SegmentRef> {
        Self::expand(self.0.query_xy(aabb))
    }

    fn query_xy_selection(&self, aabb: [f64; 4], ordered: bool) -> Vec<SegmentRef> {
        Self::expand(self.0.query_xy_selection(aabb, ordered))
    }

    fn query_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<SegmentRef> {
        Self::expand(self.0.query_screen(screen_rect, view_rot, eye, bounds))
    }
}

pub struct InteractionIndex {
    #[cfg(not(target_arch = "wasm32"))]
    screen_preparing: std::sync::atomic::AtomicBool,
    wires: SpatialSet<u32>,
    // Instance stubs carry their features in a shared prototype. Discrete
    // snaps must find nearby stubs even without a local explicit feature.
    stub_wires: SpatialSet<u32>,
    unbounded_stubs: Vec<u32>,
    box_entities: SpatialSet<u64>,
    // Selection groups point into a single array of indices into the same
    // WireModel snapshot the renderer uses, including noncontiguous groups.
    box_entity_ranges: rustc_hash::FxHashMap<u64, std::ops::Range<usize>>,
    box_wire_indices: Vec<u32>,
    box_anonymous_wires: SpatialSet<u32>,
    /// Stable entity handle for each source wire. Lets a stale-but-valid base
    /// index feed an incremental overlay after small edits without retaining
    /// the old heavyweight wire set or trusting shifted vector indices.
    wire_handles: Vec<Option<u64>>,
    /// Stable occurrence number of each wire inside its owning entity run.
    /// Small-edit overlays use `(handle, ordinal)` to recover only the exact
    /// nearby wires from the current resident memo instead of cloning every
    /// wire emitted by a large INSERT.
    wire_ordinals: Vec<Option<u32>>,
    segments: SegmentSet,
    snap_points: SpatialSet<SnapPointRef>,
    key_vertices: SpatialSet<KeyVertexRef>,
    key_segments: SpatialSet<KeySegmentRef>,
    fill_triangles: SpatialSet<TriangleRef>,
    pick_triangles: SpatialSet<TriangleRef>,
    glyphs: SpatialSet<GlyphRef>,
    unbounded_wires: Vec<u32>,
    screen_unbounded_wires: Vec<u32>,
    max_line_half_width_px: f32,
    max_marker_radius_fraction: f32,
}

pub struct InteractionHandleIndex {
    handles: SpatialSet<u64>,
}

struct WireIndexEntries {
    wire_entries: Vec<Entry3<u32>>,
    segments: Vec<Entry3<SegmentRun>>,
    snap_points: Vec<Entry3<SnapPointRef>>,
    key_vertices: Vec<Entry3<KeyVertexRef>>,
    key_segments: Vec<Entry3<KeySegmentRef>>,
    fill_triangles: Vec<Entry3<TriangleRef>>,
    pick_triangles: Vec<Entry3<TriangleRef>>,
    glyphs: Vec<Entry3<GlyphRef>>,
    unbounded_wires: Vec<u32>,
    screen_unbounded_wires: Vec<u32>,
    max_line_half_width_px: f32,
    max_marker_radius_fraction: f32,
}

pub struct SnapCandidateParts {
    wire_indices: Vec<u32>,
    segments: Vec<SegmentRef>,
    snap_points: Vec<SnapPointRef>,
    key_vertices: Vec<KeyVertexRef>,
    key_segments: Vec<KeySegmentRef>,
}

/// The live preview resolves only discrete snap features. Continuous modes
/// still use the complete segment index after the cursor settles or on click.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapQueryCategory {
    DiscretePreview,
    Full,
}

impl SnapQueryCategory {
    fn includes_general_wires(self) -> bool {
        matches!(self, Self::Full)
    }

    fn includes_continuous_segments(self) -> bool {
        matches!(self, Self::Full)
    }
}

impl WireIndexEntries {
    fn with_capacity(chunk: &[WireModel]) -> Self {
        let (mut total_segs, mut total_snaps, mut total_key_verts, mut total_key_segs,
            mut total_fills, mut total_picks, mut total_glyphs) = (0, 0, 0, 0, 0, 0, 0);
        for wire in chunk.iter().filter(|wire| !wire.is_display_only()) {
            if wire.point_marker.is_none() {
                total_segs += wire.points.len().saturating_sub(1).div_ceil(SEGMENTS_PER_RUN);
            }
            total_snaps += wire.snap_point_count();
            total_key_verts += wire.key_vertices.len();
            total_key_segs += wire.key_vertices.len().saturating_sub(1);
            total_fills += wire.fill_tris.len() / 3;
            total_picks += wire.pick_tris.len() / 3;
            total_glyphs += wire.text_verts.len() / 4;
        }

        Self {
            wire_entries: Vec::with_capacity(chunk.len()),
            segments: Vec::with_capacity(total_segs),
            snap_points: Vec::with_capacity(total_snaps),
            key_vertices: Vec::with_capacity(total_key_verts),
            key_segments: Vec::with_capacity(total_key_segs),
            fill_triangles: Vec::with_capacity(total_fills),
            pick_triangles: Vec::with_capacity(total_picks),
            glyphs: Vec::with_capacity(total_glyphs),
            unbounded_wires: Vec::new(),
            screen_unbounded_wires: Vec::new(),
            max_line_half_width_px: 0.0,
            max_marker_radius_fraction: 0.0,
        }
    }
}

fn append_wire_index_entries(
    wire_idx: u32,
    wire: &WireModel,
    batch: &mut WireIndexEntries,
    prototype_heights: &mut PrototypeHeights,
) {
    // Drawn underlay content: neither picked nor snapped.
    if wire.is_display_only() {
        return;
    }
    if let Some(aabb) = finite_wire_aabb3_cached(wire, prototype_heights) {
        batch.wire_entries.push(Entry3::new(aabb, wire_idx));
    } else if !holds_nothing(wire) {
        // Every query lists a wire with no finite box. A blank slot of the
        // resident set has none either, and nothing to pick or snap.
        batch.unbounded_wires.push(wire_idx);
    }
    if wire.point_marker.is_some() {
        batch.screen_unbounded_wires.push(wire_idx);
    }
    if wire.line_weight_px.is_finite() {
        batch.max_line_half_width_px = batch
            .max_line_half_width_px
            .max((wire.line_weight_px * 0.5).max(0.0));
    }
    if let Some(marker) = wire.point_marker.as_deref().copied() {
        batch.max_marker_radius_fraction = batch
            .max_marker_radius_fraction
            .max(marker.viewport_percent.max(0.0) * 0.01 * std::f32::consts::SQRT_2);
    }

    // A POINT's glyph strokes are indexed for picking; the snapper skips
    // them, so the point still snaps as a Node only (#1570, #3954).
    if wire.point_marker.is_none() {
        let segment_count = wire.points.len().saturating_sub(1);
        for start in (0..segment_count).step_by(SEGMENTS_PER_RUN) {
            let end = (start + SEGMENTS_PER_RUN).min(segment_count);
            let mut bounds = [
                f64::INFINITY, f64::INFINITY, f64::INFINITY,
                f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY,
            ];
            let mut valid = 0;
            for i in start..end {
                if let Some(aabb) = points_aabb3([wire_point(wire, i), wire_point(wire, i + 1)]) {
                    for axis in 0..3 {
                        bounds[axis] = bounds[axis].min(aabb[axis]);
                        bounds[axis + 3] = bounds[axis + 3].max(aabb[axis + 3]);
                    }
                    valid |= 1 << (i - start);
                }
            }
            if valid != 0 {
                batch.segments.push(Entry3::new(
                    bounds,
                    SegmentRun { wire: wire_idx, start: start as u32, valid },
                ));
            }
        }
    }
    for (index, (point, _)) in wire.iter_snap_points().enumerate() {
        if point.is_finite() {
            batch.snap_points.push(Entry3::new(
                [point.x, point.y, point.z, point.x, point.y, point.z],
                SnapPointRef {
                    wire: wire_idx,
                    index: index as u32,
                },
            ));
        }
    }
    for (index, &point) in wire.key_vertices.iter().enumerate() {
        if point.iter().all(|value| value.is_finite()) {
            batch.key_vertices.push(Entry3::new(
                [point[0], point[1], point[2], point[0], point[1], point[2]],
                KeyVertexRef {
                    wire: wire_idx,
                    index: index as u32,
                },
            ));
        }
    }
    for start in 0..wire.key_vertices.len().saturating_sub(1) {
        let Some(aabb) = points_aabb3([wire.key_vertices[start], wire.key_vertices[start + 1]])
        else {
            continue;
        };
        batch.key_segments.push(Entry3::new(
            aabb,
            KeySegmentRef {
                wire: wire_idx,
                start: start as u32,
            },
        ));
    }
    append_triangle_entries(
        wire_idx,
        &wire.fill_tris,
        &wire.fill_tris_low,
        &mut batch.fill_triangles,
    );
    append_triangle_entries(
        wire_idx,
        &wire.pick_tris,
        &wire.pick_tris_low,
        &mut batch.pick_triangles,
    );
    for start in (0..wire.text_verts.len()).step_by(4) {
        let Some(quad) = wire.text_verts.get(start..start + 4) else {
            break;
        };
        let Some(aabb) = points_aabb3(quad.iter().map(|vertex| {
            [
                vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
                vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
                vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
            ]
        })) else {
            continue;
        };
        batch.glyphs.push(Entry3::new(
            aabb,
            GlyphRef {
                wire: wire_idx,
                start: start as u32,
            },
        ));
    }
}

impl InteractionHandleIndex {
    pub(in crate::scene) fn estimated_bytes(&self) -> usize {
        self.handles.estimated_bytes()
    }

    pub fn build(entries: impl IntoIterator<Item = (u64, [f64; 6])>) -> Self {
        Self {
            handles: SpatialSet::build(
                entries
                    .into_iter()
                    .filter(|(_, aabb)| {
                        aabb.iter().all(|value| value.is_finite())
                            && aabb[0] <= aabb[3]
                            && aabb[1] <= aabb[4]
                            && aabb[2] <= aabb[5]
                    })
                    .map(|(value, aabb)| Entry3::new(aabb, value))
                    .collect(),
            ),
        }
    }

    pub fn query_xy(&self, aabb: [f64; 4]) -> Vec<u64> {
        self.handles.query_xy(aabb)
    }

    pub fn query_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<u64> {
        self.handles
            .query_screen(screen_rect, view_rot, eye, bounds)
    }
}

impl InteractionIndex {
    pub(in crate::scene) fn estimated_bytes(&self) -> usize {
        self.wires.estimated_bytes()
            + self.stub_wires.estimated_bytes()
            + self.unbounded_stubs.capacity() * std::mem::size_of::<u32>()
            + self.box_entities.estimated_bytes()
            + self.box_anonymous_wires.estimated_bytes()
            + self.segments.0.estimated_bytes()
            + self.snap_points.estimated_bytes()
            + self.key_vertices.estimated_bytes()
            + self.key_segments.estimated_bytes()
            + self.fill_triangles.estimated_bytes()
            + self.pick_triangles.estimated_bytes()
            + self.glyphs.estimated_bytes()
            + self.box_entity_ranges.capacity() * std::mem::size_of::<(u64, std::ops::Range<usize>)>()
            + self.box_wire_indices.capacity() * std::mem::size_of::<u32>()
            + self.wire_handles.capacity() * std::mem::size_of::<Option<u64>>()
            + self.wire_ordinals.capacity() * std::mem::size_of::<Option<u32>>()
    }

    pub fn estimated_work(wires: &[WireModel]) -> usize {
        wires.iter().fold(0usize, |total, wire| {
            total
                .saturating_add(wire.points.len())
                .saturating_add(wire.key_vertices.len())
                .saturating_add(wire.snap_point_count() * 2)
                .saturating_add(wire.fill_tris.len())
                .saturating_add(wire.pick_tris.len())
                .saturating_add(wire.text_verts.len() / 2)
        })
    }

    pub fn build(wires: &[WireModel]) -> Self {
        prepare_prototype_screen_indexes(wires);
        #[cfg(not(target_arch = "wasm32"))]
        let perf = crate::perf::enabled();
        #[cfg(not(target_arch = "wasm32"))]
        let build_started = iced::time::Instant::now();
        let n_wires = wires.len();
        let mut wire_handles = Vec::with_capacity(n_wires);
        let mut wire_ordinals = Vec::with_capacity(n_wires);
        let mut next_ordinal: rustc_hash::FxHashMap<u64, u32> =
            rustc_hash::FxHashMap::with_capacity_and_hasher(n_wires.min(4096), Default::default());
        for wire in wires {
            let handle = crate::scene::pipeline::wire_gpu::fast_parse_u64(&wire.name);
            wire_handles.push(handle);
            wire_ordinals.push(handle.map(|h| {
                let entry = next_ordinal.entry(h).or_default();
                let ord = *entry;
                *entry += 1;
                ord
            }));
        }
        #[cfg(not(target_arch = "wasm32"))]
        let handles_elapsed = build_started.elapsed();
        #[cfg(not(target_arch = "wasm32"))]
        let collect_started = iced::time::Instant::now();

        // Write straight into final buffers. Flattening every worker's batch
        // kept a second copy of almost the entire index alive during open.
        let mut entries = WireIndexEntries::with_capacity(wires);
        let mut prototype_heights = PrototypeHeights::default();
        for (index, wire) in wires.iter().enumerate() {
            append_wire_index_entries(index as u32, wire, &mut entries, &mut prototype_heights);
        }
        drop(prototype_heights);
        let WireIndexEntries {
            wire_entries,
            segments: segment_entries,
            snap_points: snap_point_entries,
            key_vertices: key_vertex_entries,
            key_segments: key_segment_entries,
            fill_triangles: fill_triangle_entries,
            pick_triangles: pick_triangle_entries,
            glyphs: glyph_entries,
            unbounded_wires,
            screen_unbounded_wires,
            max_line_half_width_px,
            max_marker_radius_fraction,
        } = entries;
        #[cfg(not(target_arch = "wasm32"))]
        let collect_elapsed = collect_started.elapsed();
        #[cfg(not(target_arch = "wasm32"))]
        let spatial_started = iced::time::Instant::now();

        let stub_wires = SpatialSet::build(
            wire_entries.iter().copied()
                .filter(|entry| wires[entry.value as usize].stub().is_some()).collect(),
        );
        let unbounded_stubs = unbounded_wires.iter().copied()
            .filter(|&index| wires[index as usize].stub().is_some()).collect();

        // Window/crossing selection starts with one conservative box per CAD
        // entity. Its wires remain grouped for exact boundary hit tests.
        let mut box_bounds = rustc_hash::FxHashMap::<u64, ([f64; 6], usize)>::default();
        let mut box_anonymous = Vec::new();
        for entry in &wire_entries {
            let Some(handle) = wire_handles[entry.value as usize] else {
                box_anonymous.push(*entry);
                continue;
            };
            let (bounds, count) = box_bounds.entry(handle).or_insert_with(|| (entry.aabb.xyz(), 0));
            *count += 1;
            for axis in 0..3 {
                bounds[axis] = bounds[axis].min(entry.aabb.at(axis));
                bounds[axis + 3] = bounds[axis + 3].max(entry.aabb.at(axis + 3));
            }
        }
        let mut box_entity_ranges = rustc_hash::FxHashMap::default();
        box_entity_ranges.reserve(box_bounds.len());
        let mut next = 0;
        let box_entities = SpatialSet::build(box_bounds.into_iter().map(|(handle, (aabb, count))| {
            // Start with an empty range, then fill it in source order.
            box_entity_ranges.insert(handle, next..next);
            next += count;
            Entry3::new(aabb, handle)
        }).collect());
        let mut box_wire_indices = vec![0; next];
        for entry in &wire_entries {
            if let Some(handle) = wire_handles[entry.value as usize] {
                let range = box_entity_ranges.get_mut(&handle).expect("counted above");
                box_wire_indices[range.end] = entry.value;
                range.end += 1;
            }
        }
        let box_anonymous_wires = SpatialSet::build(box_anonymous);

        #[cfg(not(target_arch = "wasm32"))]
        let (
            ((wires, segments), (snap_points, key_vertices)),
            ((key_segments, fill_triangles), (pick_triangles, glyphs)),
        ) = crate::par::join(
            || {
                crate::par::join(
                    || {
                        crate::par::join(
                            || SpatialSet::build(wire_entries),
                            || SegmentSet(SpatialSet::build(segment_entries)),
                        )
                    },
                    || {
                        crate::par::join(
                            || SpatialSet::deferred(snap_point_entries),
                            || SpatialSet::deferred(key_vertex_entries),
                        )
                    },
                )
            },
            || {
                crate::par::join(
                    || {
                        crate::par::join(
                            || SpatialSet::deferred(key_segment_entries),
                            || SpatialSet::build(fill_triangle_entries),
                        )
                    },
                    || {
                        crate::par::join(
                            || SpatialSet::build(pick_triangle_entries),
                            || SpatialSet::build(glyph_entries),
                        )
                    },
                )
            },
        );
        #[cfg(target_arch = "wasm32")]
        let (
            wires,
            segments,
            snap_points,
            key_vertices,
            key_segments,
            fill_triangles,
            pick_triangles,
            glyphs,
        ) = (
            SpatialSet::build(wire_entries),
            SegmentSet(SpatialSet::build(segment_entries)),
            SpatialSet::deferred(snap_point_entries),
            SpatialSet::deferred(key_vertex_entries),
            SpatialSet::deferred(key_segment_entries),
            SpatialSet::build(fill_triangle_entries),
            SpatialSet::build(pick_triangle_entries),
            SpatialSet::build(glyph_entries),
        );
        #[cfg(not(target_arch = "wasm32"))]
        if perf {
            crate::perf_record!(
                "[perf] interaction-index-detail total={:.1}ms handles={:.1} collect={:.1} spatial={:.1}",
                build_started.elapsed().as_secs_f64() * 1000.0,
                handles_elapsed.as_secs_f64() * 1000.0,
                collect_elapsed.as_secs_f64() * 1000.0,
                spatial_started.elapsed().as_secs_f64() * 1000.0,
            );
        }

        Self {
            #[cfg(not(target_arch = "wasm32"))]
            screen_preparing: std::sync::atomic::AtomicBool::new(false),
            wires,
            stub_wires,
            unbounded_stubs,
            box_entities,
            box_entity_ranges,
            box_wire_indices,
            box_anonymous_wires,
            wire_handles,
            wire_ordinals,
            segments,
            snap_points,
            key_vertices,
            key_segments,
            fill_triangles,
            pick_triangles,
            glyphs,
            unbounded_wires,
            screen_unbounded_wires,
            max_line_half_width_px,
            max_marker_radius_fraction,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_screen_in_background(self: &Arc<Self>) {
        use std::sync::atomic::Ordering;

        if self.screen_preparing.swap(true, Ordering::Relaxed) {
            return;
        }
        let index = Arc::downgrade(self);
        if std::thread::Builder::new()
            .name("ocs-index-screen".into())
            .spawn(move || {
                if let Some(index) = index.upgrade() {
                    index.prepare_snap_screen();
                    index.prepare_screen();
                }
            })
            .is_err()
        {
            self.screen_preparing.store(false, Ordering::Relaxed);
        }
    }

    /// Whether projected entity picking can answer without building indexes.
    /// Snap-only trees have a separate readiness check.
    pub fn screen_ready(&self) -> bool {
        self.wires.screen_ready()
            && self.segments.0.screen_ready()
            && self.fill_triangles.screen_ready()
            && self.pick_triangles.screen_ready()
            && self.glyphs.screen_ready()
    }

    /// Prewarm only the projected broad phases used by entity picking.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn prepare_screen(&self) {
        crate::par::join(
            || crate::par::join(
                || self.wires.prepare_screen(),
                || self.segments.0.prepare_screen(),
            ),
            || crate::par::join(
                || self.fill_triangles.prepare_screen(),
                || crate::par::join(
                    || self.pick_triangles.prepare_screen(),
                    || self.glyphs.prepare_screen(),
                ),
            ),
        );
    }

    /// All projected object-snap broad phases, including the stub-only set.
    pub fn snap_screen_ready(&self) -> bool {
        self.wires.screen_ready()
            && self.stub_wires.screen_ready()
            && self.segments.0.screen_ready()
            && self.snap_points.screen_ready()
            && self.key_vertices.screen_ready()
            && self.key_segments.screen_ready()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_snap_screen(&self) {
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        crate::par::join(
            || crate::par::join(|| self.wires.prepare_screen(), || self.stub_wires.prepare_screen()),
            || crate::par::join(
                || crate::par::join(|| self.segments.0.prepare_screen(), || self.snap_points.prepare_screen()),
                || crate::par::join(|| self.key_vertices.prepare_screen(), || self.key_segments.prepare_screen()),
            ),
        );
        if crate::perf::enabled() {
            crate::perf_record!("[perf] snap-screen-index-bg {:.1}ms", crate::perf::elapsed_ms(started));
        }
    }

    pub fn pick_radius_px(
        &self,
        base_radius_px: f32,
        viewport_height_px: f32,
        include_line_weight: bool,
    ) -> f32 {
        let radius =
            base_radius_px.max(self.max_marker_radius_fraction * viewport_height_px.max(0.0));
        if include_line_weight {
            radius.max(self.max_line_half_width_px)
        } else {
            radius
        }
    }

    fn queried_wire_keys(
        &self,
        indices: impl IntoIterator<Item = u32>,
        include_screen_unbounded: bool,
    ) -> Vec<(u64, u32)> {
        let screen_unbounded: &[u32] = if include_screen_unbounded {
            &self.screen_unbounded_wires
        } else {
            &[]
        };
        self.wire_keys(
            indices.into_iter()
                .chain(self.unbounded_wires.iter().copied())
                .chain(screen_unbounded.iter().copied()),
        )
    }

    fn wire_keys(&self, indices: impl IntoIterator<Item = u32>) -> Vec<(u64, u32)> {
        let mut keys: Vec<(u64, u32)> = indices.into_iter()
            .filter_map(|index| {
                self.wire_handles
                    .get(index as usize)
                    .copied()
                    .flatten()
                    .zip(self.wire_ordinals.get(index as usize).copied().flatten())
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    pub fn query_wire_keys_xy(&self, aabb: [f64; 4]) -> Vec<(u64, u32)> {
        self.queried_wire_keys(self.wires.query_xy(aabb), false)
    }

    pub fn query_pick_wire_keys_xy(&self, aabb: [f64; 4]) -> Vec<(u64, u32)> {
        self.queried_wire_keys(self.wires.query_xy_unordered(aabb), true)
    }

    pub fn query_wire_keys_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<(u64, u32)> {
        self.queried_wire_keys(
            self.wires.query_screen(screen_rect, view_rot, eye, bounds),
            true,
        )
    }

    pub fn snap_candidate_parts_xy(
        &self,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> SnapCandidateParts {
        let mut wire_indices = if category.includes_general_wires() {
            self.wires.query_xy(aabb)
        } else {
            // The live preview consumes only the discrete feature indexes
            // below. Querying the general wire BVH here also returns thousands
            // of broad-phase wires that have no snap feature in the aperture.
            self.stub_wires.query_xy(aabb)
        };
        if category.includes_general_wires() {
            wire_indices.extend_from_slice(&self.unbounded_wires);
        } else {
            wire_indices.extend_from_slice(&self.unbounded_stubs);
        }
        let segments = if category.includes_continuous_segments() {
            self.segments.query_xy(aabb)
        } else {
            Vec::new()
        };
        let snap_points = self.snap_points.query_xy(aabb);
        let key_vertices = self.key_vertices.query_xy(aabb);
        let key_segments = self.key_segments.query_xy(aabb);
        wire_indices.extend(segments.iter().map(|reference| reference.wire));
        wire_indices.extend(snap_points.iter().map(|reference| reference.wire));
        wire_indices.extend(key_vertices.iter().map(|reference| reference.wire));
        wire_indices.extend(key_segments.iter().map(|reference| reference.wire));
        wire_indices.sort_unstable();
        wire_indices.dedup();
        SnapCandidateParts {
            wire_indices,
            segments,
            snap_points,
            key_vertices,
            key_segments,
        }
    }

    pub fn snap_candidate_parts_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        category: SnapQueryCategory,
    ) -> SnapCandidateParts {
        let mut wire_indices = if category.includes_general_wires() {
            self.wires.query_screen(screen_rect, view_rot, eye, bounds)
        } else {
            self.stub_wires.query_screen(screen_rect, view_rot, eye, bounds)
        };
        // Screen-sized point markers are needed by entity picking, but adding
        // every such marker to an OSNAP query turns a local cursor query into
        // a scan of thousands of unrelated POINT entities. Their actual snap
        // features are queried independently below.
        if category.includes_general_wires() {
            wire_indices.extend_from_slice(&self.unbounded_wires);
        } else {
            wire_indices.extend_from_slice(&self.unbounded_stubs);
        }
        let segments = if category.includes_continuous_segments() {
            self.segments
                .query_screen(screen_rect, view_rot, eye, bounds)
        } else {
            Vec::new()
        };
        let snap_points = self
            .snap_points
            .query_screen(screen_rect, view_rot, eye, bounds);
        let key_vertices = self
            .key_vertices
            .query_screen(screen_rect, view_rot, eye, bounds);
        let key_segments = self
            .key_segments
            .query_screen(screen_rect, view_rot, eye, bounds);
        wire_indices.extend(segments.iter().map(|reference| reference.wire));
        wire_indices.extend(snap_points.iter().map(|reference| reference.wire));
        wire_indices.extend(key_vertices.iter().map(|reference| reference.wire));
        wire_indices.extend(key_segments.iter().map(|reference| reference.wire));
        wire_indices.sort_unstable();
        wire_indices.dedup();
        SnapCandidateParts {
            wire_indices,
            segments,
            snap_points,
            key_vertices,
            key_segments,
        }
    }

    pub fn snap_candidate_keys(&self, parts: &SnapCandidateParts) -> Vec<(u64, u32)> {
        // Snap parts already contain the appropriate unbounded extension for
        // their category. Reintroducing every unbounded wire here defeats the
        // discrete preview's local feature query on an edited drawing.
        self.wire_keys(parts.wire_indices.iter().copied())
    }

    fn snap_candidates_from_parts(
        wires: CandidateWires,
        parts: SnapCandidateParts,
        query_aabb: Option<[f64; 4]>,
        screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>,
    ) -> InteractionCandidates {
        InteractionCandidates {
            wires,
            wire_indices: Some(parts.wire_indices),
            segments: Some(parts.segments),
            snap_points: Some(parts.snap_points),
            key_vertices: Some(parts.key_vertices),
            key_segments: Some(parts.key_segments),
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb,
            screen_rect: screen.map(|value| value.0),
            screen_view: screen.map(|(_, view, eye, bounds)| (view, eye, bounds)),
            whole: false,
        }
    }

    pub fn query_snap_xy_with_category(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        Self::snap_candidates_from_parts(
            CandidateWires::Snapshot(wires),
            self.snap_candidate_parts_xy(aabb, category),
            Some(aabb),
            None,
        )
    }

    pub fn query_remapped_snap_xy_from_parts_with_category(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        parts: SnapCandidateParts,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        let parts = SnapCandidateParts {
            wire_indices: self.remap_wire_indices(
                parts.wire_indices,
                &mut cache,
                category.includes_general_wires(),
                false,
            ),
            segments: Self::remap_refs(
                parts.segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            snap_points: Self::remap_refs(
                parts.snap_points,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_vertices: Self::remap_refs(
                parts.key_vertices,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_segments: Self::remap_refs(
                parts.key_segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
        };
        Self::snap_candidates_from_parts(CandidateWires::Shared(wires), parts, Some(aabb), None)
    }

    pub fn query_snap_screen_with_category(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        Self::snap_candidates_from_parts(
            CandidateWires::Snapshot(wires),
            self.snap_candidate_parts_screen(screen_rect, view_rot, eye, bounds, category),
            None,
            Some((screen_rect, view_rot, eye, bounds)),
        )
    }

    pub fn query_remapped_snap_screen_from_parts_with_category(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        parts: SnapCandidateParts,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        let parts = SnapCandidateParts {
            wire_indices: self.remap_wire_indices(
                parts.wire_indices,
                &mut cache,
                category.includes_general_wires(),
                category.includes_general_wires(),
            ),
            segments: Self::remap_refs(
                parts.segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            snap_points: Self::remap_refs(
                parts.snap_points,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_vertices: Self::remap_refs(
                parts.key_vertices,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_segments: Self::remap_refs(
                parts.key_segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
        };
        Self::snap_candidates_from_parts(
            CandidateWires::Shared(wires),
            parts,
            None,
            Some((screen_rect, view_rot, eye, bounds)),
        )
    }

    fn slot_remap_cache<'a>(
        &'a self,
        slots: &'a rustc_hash::FxHashMap<(u64, u32), u32>,
    ) -> SlotRemapCache<'a> {
        SlotRemapCache::new(self, slots)
    }

    fn remap_wire_index(
        &self,
        index: u32,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
    ) -> Option<u32> {
        let handle = self.wire_handles.get(index as usize).copied().flatten()?;
        let ordinal = self.wire_ordinals.get(index as usize).copied().flatten()?;
        slots.get(&(handle, ordinal)).copied()
    }

    fn remap_wire_indices(
        &self,
        mut indices: Vec<u32>,
        cache: &mut SlotRemapCache<'_>,
        include_unbounded: bool,
        include_screen_unbounded: bool,
    ) -> Vec<u32> {
        if include_unbounded {
            indices.extend_from_slice(&self.unbounded_wires);
        }
        if include_screen_unbounded {
            indices.extend_from_slice(&self.screen_unbounded_wires);
        }
        let mut write = 0usize;
        for read in 0..indices.len() {
            if let Some(mapped) = cache.resolve(indices[read]) {
                indices[write] = mapped;
                write += 1;
            }
        }
        indices.truncate(write);
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    fn remap_refs<T>(
        mut values: Vec<T>,
        cache: &mut SlotRemapCache<'_>,
        wire_of: impl Fn(&T) -> u32,
        set_wire: impl Fn(&mut T, u32),
    ) -> Vec<T> {
        values.retain_mut(|value| {
            let Some(wire) = cache.resolve(wire_of(value)) else {
                return false;
            };
            set_wire(value, wire);
            true
        });
        values
    }

    pub fn query_remapped_xy_area(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_xy_unordered(aabb),
                &mut cache,
                true,
                include_point_markers,
            )),
            segments: Some(Self::remap_refs(
                self.segments.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_remapped_xy(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_xy(aabb),
                &mut cache,
                true,
                false,
            )),
            segments: Some(Self::remap_refs(
                self.segments.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: Some(Self::remap_refs(
                self.snap_points.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            key_vertices: Some(Self::remap_refs(
                self.key_vertices.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            key_segments: Some(Self::remap_refs(
                self.key_segments.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_remapped_screen(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                true,
                true,
            )),
            segments: Some(Self::remap_refs(
                self.segments
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: None,
            screen_rect: Some(screen_rect),
            screen_view: Some((view_rot, eye, bounds)),
            whole: false,
        }
    }

    pub fn query_xy_area(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        self.query_xy_selection(wires, aabb, false)
    }

    /// Variant of [`Self::query_xy_area`] / [`Self::query_xy_selection`] for
    /// callers that immediately call `materialize_stubs`: if any queried wire
    /// is a stub, `materialize_stubs` discards all primitive reference lists,
    /// so we skip building them.
    pub fn query_xy_selection_for_materialize(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        self.query_xy_selection_inner(wires, aabb, include_point_markers, true)
    }

    /// A box tests whole entity wires, so it does not need a materialized list
    /// of every segment inside the box.
    pub fn query_xy_box_wires(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        let mut wire_indices = self.box_anonymous_wires.query_xy_unordered(aabb);
        for handle in self.box_entities.query_xy_unordered(aabb) {
            if let Some(range) = self.box_entity_ranges.get(&handle) {
                wire_indices.extend_from_slice(&self.box_wire_indices[range.clone()]);
            }
        }
        wire_indices.extend_from_slice(&self.unbounded_wires);
        for &wire in &self.unbounded_wires {
            if let Some(handle) = self.wire_handles[wire as usize] {
                if let Some(range) = self.box_entity_ranges.get(&handle) {
                    wire_indices.extend_from_slice(&self.box_wire_indices[range.clone()]);
                }
            }
        }
        wire_indices.sort_unstable();
        wire_indices.dedup();
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_xy_selection(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        self.query_xy_selection_inner(wires, aabb, include_point_markers, false)
    }

    fn query_xy_selection_inner(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
        skip_refs_if_stubbed: bool,
    ) -> InteractionCandidates {
        let mut wire_indices = self.wires.query_xy_unordered(aabb);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        if include_point_markers {
            wire_indices.extend_from_slice(&self.screen_unbounded_wires);
        }
        wire_indices.sort_unstable();
        wire_indices.dedup();
        if skip_refs_if_stubbed
            && wire_indices
                .iter()
                .any(|&idx| wires.get(idx as usize).is_some_and(|w| w.stub().is_some()))
        {
            return InteractionCandidates {
                wires: CandidateWires::Snapshot(wires),
                wire_indices: Some(wire_indices),
                segments: None,
                snap_points: None,
                key_vertices: None,
                key_segments: None,
                fill_triangles: None,
                pick_triangles: None,
                glyphs: None,
                query_aabb: Some(aabb),
                screen_rect: None,
                screen_view: None,
                whole: false,
            };
        }
        let (segments, ((fill_triangles, pick_triangles), glyphs)) = crate::par::join(
            || self.segments.query_xy_selection(aabb, include_point_markers),
            || {
                crate::par::join(
                    || {
                        crate::par::join(
                            || {
                                self.fill_triangles
                                    .query_xy_selection(aabb, include_point_markers)
                            },
                            || {
                                self.pick_triangles
                                    .query_xy_selection(aabb, include_point_markers)
                            },
                        )
                    },
                    || self.glyphs.query_xy_selection(aabb, include_point_markers),
                )
            },
        );
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(segments),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(fill_triangles),
            pick_triangles: Some(pick_triangles),
            glyphs: Some(glyphs),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_xy(&self, wires: Arc<Vec<WireModel>>, aabb: [f64; 4]) -> InteractionCandidates {
        self.query_xy_inner(wires, aabb, false)
    }

    /// Variant of [`Self::query_xy`] for callers that immediately call
    /// `materialize_stubs`: skips building primitive reference lists whenever
    /// any queried wire slot carries a stub, since stub expansion drops them.
    pub fn query_xy_for_materialize(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        self.query_xy_inner(wires, aabb, true)
    }

    fn query_xy_inner(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        skip_refs_if_stubbed: bool,
    ) -> InteractionCandidates {
        let mut wire_indices = self.wires.query_xy(aabb);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        wire_indices.sort_unstable();
        wire_indices.dedup();
        if skip_refs_if_stubbed
            && wire_indices
                .iter()
                .any(|&idx| wires.get(idx as usize).is_some_and(|w| w.stub().is_some()))
        {
            return InteractionCandidates {
                wires: CandidateWires::Snapshot(wires),
                wire_indices: Some(wire_indices),
                segments: None,
                snap_points: None,
                key_vertices: None,
                key_segments: None,
                fill_triangles: None,
                pick_triangles: None,
                glyphs: None,
                query_aabb: Some(aabb),
                screen_rect: None,
                screen_view: None,
                whole: false,
            };
        }
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(self.segments.query_xy(aabb)),
            snap_points: Some(self.snap_points.query_xy(aabb)),
            key_vertices: Some(self.key_vertices.query_xy(aabb)),
            key_segments: Some(self.key_segments.query_xy(aabb)),
            fill_triangles: Some(self.fill_triangles.query_xy(aabb)),
            pick_triangles: Some(self.pick_triangles.query_xy(aabb)),
            glyphs: Some(self.glyphs.query_xy(aabb)),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        self.query_screen_with_features(wires, screen_rect, view_rot, eye, bounds, true)
    }

    pub(in crate::scene) fn query_pick_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        self.query_screen_with_features(wires, screen_rect, view_rot, eye, bounds, false)
    }

    fn query_screen_with_features(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        include_snap: bool,
    ) -> InteractionCandidates {
        let perf = crate::perf::enabled();
        let t_total = perf.then(iced::time::Instant::now);
        let mut stages = String::new();
        let mut timed = |name: &str, started: Option<iced::time::Instant>, found: usize| {
            if let Some(started) = started {
                use std::fmt::Write;
                let _ = write!(stages, " {name}={:.1}/{found}", started.elapsed().as_secs_f64() * 1000.0);
            }
        };
        let t = perf.then(iced::time::Instant::now);
        let mut wire_indices = self.wires.query_screen(screen_rect, view_rot, eye, bounds);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        wire_indices.extend_from_slice(&self.screen_unbounded_wires);
        wire_indices.sort_unstable();
        wire_indices.dedup();
        timed("wires", t, wire_indices.len());
        let t = perf.then(iced::time::Instant::now);
        let segments = self.segments.query_screen(screen_rect, view_rot, eye, bounds);
        timed("segments", t, segments.len());
        let t = perf.then(iced::time::Instant::now);
        let snap_points = include_snap.then(|| self.snap_points.query_screen(screen_rect, view_rot, eye, bounds));
        timed("snaps", t, snap_points.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let key_vertices = include_snap.then(|| self.key_vertices.query_screen(screen_rect, view_rot, eye, bounds));
        timed("keyv", t, key_vertices.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let key_segments = include_snap.then(|| self.key_segments.query_screen(screen_rect, view_rot, eye, bounds));
        timed("keys", t, key_segments.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let fill_triangles = self.fill_triangles.query_screen(screen_rect, view_rot, eye, bounds);
        timed("fills", t, fill_triangles.len());
        let t = perf.then(iced::time::Instant::now);
        let pick_triangles = self.pick_triangles.query_screen(screen_rect, view_rot, eye, bounds);
        timed("picks", t, pick_triangles.len());
        let t = perf.then(iced::time::Instant::now);
        let glyphs = self.glyphs.query_screen(screen_rect, view_rot, eye, bounds);
        timed("glyphs", t, glyphs.len());
        if crate::perf::elapsed_ms(t_total) >= 10.0 {
            crate::perf_record!("[perf] index-query-screen{stages}");
        }
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(segments),
            snap_points,
            key_vertices,
            key_segments,
            fill_triangles: Some(fill_triangles),
            pick_triangles: Some(pick_triangles),
            glyphs: Some(glyphs),
            query_aabb: None,
            screen_rect: Some(screen_rect),
            screen_view: Some((view_rot, eye, bounds)),
            whole: false,
        }
    }
}

impl std::fmt::Debug for InteractionIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InteractionIndex")
            .field("wires", &self.wire_handles.len())
            .field("segments", &self.segments.0.entries.len())
            .field("fill_triangles", &self.fill_triangles.entries.len())
            .field("pick_triangles", &self.pick_triangles.entries.len())
            .finish()
    }
}

/// Zero-copy wire backing for post-edit overlay candidate sets: slot `i`
/// resolves through a shared memoized run at a stored offset instead of a
/// private deep clone, so a query never copies candidate geometry.
const REMAP_UNSET: u32 = u32::MAX;
const REMAP_MISSING: u32 = u32::MAX - 1;

/// Lazily memoizes `wire_index -> local_slot` across all primitive lists in a single
/// `query_remapped_*` call so each wire's `(handle, ordinal)` hash lookup runs at most once.
struct SlotRemapCache<'a> {
    index: &'a InteractionIndex,
    slots: &'a rustc_hash::FxHashMap<(u64, u32), u32>,
    wire_cache: Vec<u32>,
}

impl<'a> SlotRemapCache<'a> {
    fn new(
        index: &'a InteractionIndex,
        slots: &'a rustc_hash::FxHashMap<(u64, u32), u32>,
    ) -> Self {
        const CACHE_THRESHOLD: usize = 64;
        let wire_cache = if slots.len() >= CACHE_THRESHOLD {
            vec![REMAP_UNSET; index.wire_handles.len()]
        } else {
            Vec::new()
        };
        Self {
            index,
            slots,
            wire_cache,
        }
    }

    #[inline]
    fn resolve(&mut self, wire_idx: u32) -> Option<u32> {
        if let Some(entry) = self.wire_cache.get_mut(wire_idx as usize) {
            let cached = *entry;
            if cached < REMAP_MISSING {
                return Some(cached);
            }
            if cached == REMAP_MISSING {
                return None;
            }
            let resolved = self.index.remap_wire_index(wire_idx, self.slots);
            if let Some(slot) = resolved {
                if slot < REMAP_MISSING {
                    *entry = slot;
                }
                Some(slot)
            } else {
                *entry = REMAP_MISSING;
                None
            }
        } else {
            self.index.remap_wire_index(wire_idx, self.slots)
        }
    }
}


/// How an [`InteractionCandidates`] resolves its wire slots: a private
/// snapshot copy, or a zero-copy overlay gather over shared runs.
enum CandidateWires {
    Snapshot(Arc<Vec<WireModel>>),
    Shared(Arc<SharedWireRuns>),
}

impl CandidateWires {
    fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Snapshot(a), Self::Snapshot(b)) => Arc::ptr_eq(a, b),
            (Self::Shared(a), Self::Shared(b)) => Arc::ptr_eq(a, b),
            (Self::Snapshot(_), Self::Shared(_)) | (Self::Shared(_), Self::Snapshot(_)) => false,
        }
    }

    fn slot_count(&self) -> usize {
        match self {
            Self::Snapshot(wires) => wires.len(),
            Self::Shared(runs) => runs.len(),
        }
    }

    fn slot(&self, index: u32) -> Option<&WireModel> {
        match self {
            Self::Snapshot(wires) => wires.get(index as usize),
            Self::Shared(runs) => runs.get(index),
        }
    }

    fn clone_arc(&self) -> Self {
        match self {
            Self::Snapshot(wires) => Self::Snapshot(Arc::clone(wires)),
            Self::Shared(runs) => Self::Shared(Arc::clone(runs)),
        }
    }
}

pub struct InteractionCandidates {
    wires: CandidateWires,
    wire_indices: Option<Vec<u32>>,
    /// `wire_indices` is the whole set less what [`Self::exclude_wires`] left
    /// out, not the answer of an index.
    whole: bool,
    segments: Option<Vec<SegmentRef>>,
    snap_points: Option<Vec<SnapPointRef>>,
    key_vertices: Option<Vec<KeyVertexRef>>,
    key_segments: Option<Vec<KeySegmentRef>>,
    fill_triangles: Option<Vec<TriangleRef>>,
    pick_triangles: Option<Vec<TriangleRef>>,
    glyphs: Option<Vec<GlyphRef>>,
    query_aabb: Option<[f64; 4]>,
    screen_rect: Option<[f32; 4]>,
    screen_view: Option<(Mat4, DVec3, Rectangle)>,
}


impl InteractionCandidates {
    /// Restrict a whole-wire box query to affected entities. Preserve whether
    /// the source was indexed, since that controls the box pick's AABB
    /// fallback; materialized block stubs are shared without geometry clones.
    pub fn retain_box_handles(
        &mut self,
        handles: &rustc_hash::FxHashSet<document::Handle>,
    ) -> bool {
        if self.segments.is_some() {
            return false;
        }
        let wires = &self.wires;
        if let Some(indices) = &mut self.wire_indices {
            indices.retain(|&index| {
                wires.slot(index)
                    .and_then(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name))
                    .is_some_and(|handle| handles.contains(&handle))
            });
        } else {
            let keep = |wire: &WireModel| {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| handles.contains(&handle))
            };
            let filtered = match wires {
                CandidateWires::Snapshot(snapshot) => {
                    let mut filtered = SharedWireRuns::with_capacity(snapshot.len());
                    for (index, wire) in snapshot.iter().enumerate() {
                        if keep(wire) {
                            filtered.push(snapshot, index as u32);
                        }
                    }
                    filtered
                }
                CandidateWires::Shared(runs) => {
                    let slots = (0..runs.len() as u32)
                        .filter(|&slot| runs.get(slot).is_some_and(keep))
                        .filter_map(|slot| runs.slot_ref(slot))
                        .collect();
                    SharedWireRuns::from_parts(runs.runs().to_vec(), slots)
                }
            };
            self.wires = CandidateWires::Shared(Arc::new(filtered));
        }
        true
    }

    pub fn all(wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: None,
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb: None,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    /// Wrap an already-queried overlay [`SharedWireRuns`] so every slot is
    /// passed to `materialize_stubs` without building or remapping primitive
    /// reference vectors that stub expansion discards.
    pub fn shared_indexed_all(
        wires: Arc<SharedWireRuns>,
        query_aabb: Option<[f64; 4]>,
    ) -> Self {
        let indices = (0..wires.len() as u32).collect();
        Self {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(indices),
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    /// These candidates and `points`, the wires of plain points near the
    /// query, after them. Block copies must be expanded already: the points
    /// need not go through that.
    pub fn with_points(mut self, points: Vec<WireModel>) -> Self {
        if points.is_empty() {
            return self;
        }
        let first = self.wires.slot_count() as u32;
        if let Some(indices) = &mut self.wire_indices {
            indices.extend(first..first + points.len() as u32);
        }
        for (slot, wire) in (first..).zip(&points) {
            // A glyph of a relative size is tested whole, by its marker.
            if let Some(segments) = self.segments.as_mut().filter(|_| wire.point_marker.is_none()) {
                let drawn = |index: usize| wire.points[index][0].is_finite();
                segments.extend(
                    (1..wire.points.len())
                        .filter(|&end| drawn(end - 1) && drawn(end))
                        .map(|end| SegmentRef { wire: slot, start: end as u32 - 1 }),
                );
            }
            if let Some(snap_points) = &mut self.snap_points {
                snap_points.extend(
                    (0..wire.snap_point_count() as u32)
                        .map(|index| SnapPointRef { wire: slot, index }),
                );
            }
        }
        let points = Arc::new(points);
        self.wires = CandidateWires::Shared(Arc::new(match &self.wires {
            CandidateWires::Snapshot(wires) => SharedWireRuns::joined(Arc::clone(wires), points),
            CandidateWires::Shared(runs) => runs.followed_by(points),
        }));
        self
    }

    /// Like [`Self::all`], but records the region the caller is about to
    /// hit-test so the stub expansion can skip leaves outside it.
    ///
    /// The unindexed fallback used to drop the query region, and a pick on a
    /// large un-indexed set then expanded every stub in the drawing — 47 352
    /// wires into 202 830, ~190 ms — to hit-test an aperture a few pixels
    /// wide. Every indexed path already carries `query_aabb`, so this makes
    /// the fallback answer the same question they do instead of a larger one:
    /// a leaf the filter drops cannot intersect the aperture, so it could not
    /// have been hit.
    pub fn all_near(wires: Arc<Vec<WireModel>>, query_aabb: [f64; 4]) -> Self {
        Self {
            query_aabb: Some(query_aabb),
            ..Self::all(wires)
        }
    }

    /// Use the resident slot directory before opening individual wire
    /// payloads. The tail carries synthesized scene markers with no run.
    pub(in crate::scene) fn near_with_slot_bounds(
        wires: Arc<Vec<WireModel>>,
        area: [f64; 4],
        bounds: &[[f32; 4]],
    ) -> Self {
        if bounds.is_empty() || bounds.len() > wires.len() {
            return Self::all_near(wires, area);
        }
        let [x0, y0, x1, y1] = area.map(|x| x as f32);
        let mut slots = Vec::new();
        let mut add = |index: usize| {
            let w = &wires[index];
            if w.stub().is_some() || (!holds_nothing(w) && !misses_query(w, area)) {
                slots.push(index as u32);
            }
        };
        for (index, b) in bounds.iter().enumerate() {
            if !(b[2] < x0 || b[0] > x1 || b[3] < y0 || b[1] > y1) {
                add(index);
            }
        }
        for index in bounds.len()..wires.len() {
            add(index);
        }
        Self {
            wire_indices: Some(slots),
            ..Self::all_near(wires, area)
        }
    }

    /// Empty but explicitly indexed candidate set. Used while a large source
    /// is still being prepared off-thread so UI input never falls back to a
    /// full-scene scan.
    pub fn pending(wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(Vec::new()),
            segments: Some(Vec::new()),
            snap_points: Some(Vec::new()),
            key_vertices: Some(Vec::new()),
            key_segments: Some(Vec::new()),
            fill_triangles: Some(Vec::new()),
            pick_triangles: Some(Vec::new()),
            glyphs: Some(Vec::new()),
            query_aabb: None,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn is_indexed(&self) -> bool {
        self.wire_indices.is_some() && !self.whole
    }

    /// Whether these stand in for an index that is still being built. Every
    /// answered query names its region; points found near the cursor may be
    /// here already.
    pub fn is_pending(&self) -> bool {
        self.is_indexed() && self.query_aabb().is_none() && self.screen_query().is_none()
    }

    pub fn iter(&self) -> WireIter<'_> {
        match (&self.wires, &self.wire_indices) {
            (CandidateWires::Snapshot(wires), Some(indices)) => WireIter::Indexed {
                wires,
                indices: indices.iter(),
            },
            (CandidateWires::Snapshot(wires), None) => WireIter::All(wires.as_slice().iter()),
            (CandidateWires::Shared(runs), indices) => WireIter::Shared {
                runs,
                indices: indices.as_ref().map(|indices| indices.iter()),
                next: 0,
            },
        }
    }

    pub fn len(&self) -> usize {
        self.wire_indices
            .as_ref()
            .map_or(self.wires.slot_count(), Vec::len)
    }

    pub fn get(&self, index: usize) -> Option<&WireModel> {
        match &self.wire_indices {
            Some(indices) => indices
                .get(index)
                .copied()
                .and_then(|wire| self.wires.slot(wire)),
            None => self.wires.slot(index as u32),
        }
    }

    pub fn segments(&self) -> Option<&[SegmentRef]> {
        self.segments.as_deref()
    }

    pub fn snap_points(&self) -> Option<&[SnapPointRef]> {
        self.snap_points.as_deref()
    }

    pub fn key_vertices(&self) -> Option<&[KeyVertexRef]> {
        self.key_vertices.as_deref()
    }

    pub fn key_segments(&self) -> Option<&[KeySegmentRef]> {
        self.key_segments.as_deref()
    }

    pub fn fill_triangles(&self) -> Option<&[TriangleRef]> {
        self.fill_triangles.as_deref()
    }

    pub fn pick_triangles(&self) -> Option<&[TriangleRef]> {
        self.pick_triangles.as_deref()
    }

    pub fn glyphs(&self) -> Option<&[GlyphRef]> {
        self.glyphs.as_deref()
    }

    pub fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.wires.slot(index)
    }

    pub fn query_aabb(&self) -> Option<[f64; 4]> {
        self.query_aabb
    }

    pub fn screen_query(&self) -> Option<([f32; 4], Mat4, DVec3, Rectangle)> {
        self.screen_rect
            .zip(self.screen_view)
            .map(|(rect, (view, eye, bounds))| (rect, view, eye, bounds))
    }

    /// The wire set behind these candidates, when it is a plain snapshot, so
    /// a caller can key a cache on its identity. `None` for a shared-run
    /// source.
    pub fn snapshot_arc(&self) -> Option<Arc<Vec<WireModel>>> {
        match &self.wires {
            CandidateWires::Snapshot(wires) => Some(Arc::clone(wires)),
            CandidateWires::Shared(_) => None,
        }
    }

    /// Whether this is an unrestricted expansion — no XY query to clip the
    /// block copies against, so the result depends only on the source wires.
    pub fn expansion_is_unrestricted(&self) -> bool {
        self.query_aabb.is_none() && self.wire_indices.is_none()
    }

    /// True when there is a stub to expand at all; `materialize_stubs`
    /// returns `self` untouched otherwise.
    pub fn has_stubs(&self) -> bool {
        self.iter().any(|wire| wire.stub().is_some())
    }

    /// Adopt an already-expanded wire set as this query's candidates, as
    /// `materialize_stubs` would have produced it. Paired with
    /// `snapshot_source_id` + `expansion_is_unrestricted` so a caller can
    /// reuse one expansion across repeated identical queries.
    pub fn with_materialized(self, wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            query_aabb: self.query_aabb,
            screen_rect: self.screen_rect,
            screen_view: self.screen_view,
            whole: self.whole,
            ..Self::all(wires)
        }
    }

    /// Take the block-copy stubs whose whole box projects inside `frustum`
    /// out of an indexed query, before `materialize_stubs` expands them, and
    /// return their owners' names. A crossing box catches such a copy
    /// without testing its wires, so expanding it is wasted work: a window
    /// over 50 000 block references spent ~230 ms there (#1872).
    pub fn take_contained_stubs(&mut self, frustum: &ScreenRectFrustum) -> Vec<String> {
        let Some(indices) = self.wire_indices.as_mut() else {
            return Vec::new();
        };
        let wires = &self.wires;
        let mut prototypes: rustc_hash::FxHashMap<*const Vec<WireModel>, Option<(f64, f64)>> =
            rustc_hash::FxHashMap::default();
        let mut owners = Vec::new();
        indices.retain(|&index| {
            let Some(wire) = wires.slot(index) else {
                return true;
            };
            let Some(stub) = wire.stub() else {
                return true;
            };
            if wire.snap_only || wire.reference_only {
                return true;
            }
            let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
            if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                return true;
            }
            let Some((z0, z1)) = *prototypes
                .entry(Arc::as_ptr(&stub.prototype))
                .or_insert_with(|| prototype_pickable_z(&stub.prototype))
            else {
                return true;
            };
            // The stored box is f32: grow it by its rounding, so the test
            // stays on the safe side.
            let pad = [x0, y0, x1, y1].iter().fold(0.0f64, |m, v| m.max(v.abs()))
                * f64::from(f32::EPSILON)
                * 2.0;
            let contained = frustum.aabb_contained(
                [x0 - pad, y0 - pad, z0 + stub.delta[2]],
                [x1 + pad, y1 + pad, z1 + stub.delta[2]],
            );
            if contained {
                owners.push(wire.name.to_string());
            }
            !contained
        });
        owners
    }

    /// The candidates with every block-copy stub among them expanded into
    /// the wires it stands for, so snapping and picking see each copy. With
    /// an XY query, only the wires near it are kept, the copies' and the
    /// plain ones alike, and no blank slot.
    pub fn materialize_stubs(self) -> Self {
        self.materialize_stubs_impl(None)
    }

    /// A cursor-local projected snap can discard prototype children that cannot
    /// project into the aperture. Area/window selection still expands whole copies.
    pub fn materialize_screen_snap_stubs(self) -> Self {
        let query = self.screen_query();
        self.materialize_stubs_impl(query)
    }

    fn materialize_stubs_impl(self, screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>) -> Self {
        const STUB_PAR_THRESHOLD: usize = 512;
        const STUB_CHUNK_SIZE: usize = 512;

        if !self.has_stubs() {
            return self;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let source_candidates = self.len();
        if let Some(indices) = &self.wire_indices {
            // Keep plain wire slots zero-copy via a shared run table so
            // materialized candidates pay at most one run `Arc` per parallel
            // chunk instead of cloning/dropping an `Arc` and `Vec` per wire.
            let mut base_runs = match &self.wires {
                CandidateWires::Snapshot(wires) => vec![Arc::clone(wires)],
                CandidateWires::Shared(src_runs) => src_runs.runs().to_vec(),
            };
            let base_expanded_run = base_runs.len() as u32;

            let runs = if indices.len() < STUB_PAR_THRESHOLD {
                let (expanded, slots) = materialize_index_chunk(
                    indices,
                    self.query_aabb,
                    screen,
                    &self.wires,
                    base_expanded_run,
                );
                if !expanded.is_empty() {
                    base_runs.push(Arc::new(expanded));
                }
                SharedWireRuns::from_parts(base_runs, slots)
            } else {
                use crate::par::prelude::*;

                let chunk_count = indices.len().div_ceil(STUB_CHUNK_SIZE);
                let chunks: Vec<(Vec<WireModel>, Vec<(u32, u32)>)> = (0..chunk_count)
                    .into_par_iter()
                    .map(|chunk_idx| {
                        let start = chunk_idx * STUB_CHUNK_SIZE;
                        let end = (start + STUB_CHUNK_SIZE).min(indices.len());
                        materialize_index_chunk(
                            &indices[start..end],
                            self.query_aabb,
                            screen,
                            &self.wires,
                            base_expanded_run + chunk_idx as u32,
                        )
                    })
                    .collect();

                let total_slots: usize = chunks.iter().map(|(_, slots)| slots.len()).sum();
                let mut all_slots = Vec::with_capacity(total_slots);
                let empty_run = Arc::new(Vec::new());
                base_runs.reserve(chunks.len());
                for (expanded, slots) in chunks {
                    base_runs.push(if expanded.is_empty() {
                        Arc::clone(&empty_run)
                    } else {
                        Arc::new(expanded)
                    });
                    all_slots.extend_from_slice(&slots);
                }
                SharedWireRuns::from_parts(base_runs, all_slots)
            };

            let elapsed_ms = crate::perf::elapsed_ms(started);
            if elapsed_ms >= 3.0 {
                crate::perf_record!(
                    "[perf] stub-materialize {:.2}ms candidates={} expanded={} shared=true projected={}",
                    elapsed_ms,
                    source_candidates,
                    runs.len(),
                    screen.is_some(),
                );
            }
            return Self {
                wires: CandidateWires::Shared(Arc::new(runs)),
                query_aabb: self.query_aabb,
                screen_rect: self.screen_rect,
                screen_view: self.screen_view,
                whole: self.whole,
                ..Self::all(Arc::new(Vec::new()))
            };
        }

        let slot_count = self.wires.slot_count();
        let wires = if slot_count < STUB_PAR_THRESHOLD {
            materialize_unindexed_range(&self.wires, 0..slot_count, self.query_aabb)
        } else {
            use crate::par::prelude::*;

            let chunk_count = slot_count.div_ceil(STUB_CHUNK_SIZE);
            let chunks: Vec<Vec<WireModel>> = (0..chunk_count)
                .into_par_iter()
                .map(|chunk_idx| {
                    let start = chunk_idx * STUB_CHUNK_SIZE;
                    let end = (start + STUB_CHUNK_SIZE).min(slot_count);
                    materialize_unindexed_range(&self.wires, start..end, self.query_aabb)
                })
                .collect();
            let total: usize = chunks.iter().map(Vec::len).sum();
            let mut merged = Vec::with_capacity(total);
            for chunk in chunks {
                merged.extend(chunk);
            }
            merged
        };

        let elapsed_ms = crate::perf::elapsed_ms(started);
        if elapsed_ms >= 3.0 {
            crate::perf_record!(
                "[perf] stub-materialize {:.2}ms candidates={} expanded={} local_query={}",
                elapsed_ms,
                source_candidates,
                wires.len(),
                self.query_aabb.is_some(),
            );
        }
        Self {
            query_aabb: self.query_aabb,
            screen_rect: self.screen_rect,
            screen_view: self.screen_view,
            whole: self.whole,
            ..Self::all(Arc::new(wires))
        }
    }

    /// A drag can reuse the larger neighbourhood only if every nearby leaf
    /// fits. Stop inside nested INSERTs and discard the partial result.
    pub(in crate::scene) fn try_grip_neighbourhood(
        &self,
        mut count: usize,
        mut bytes: usize,
    ) -> Option<Arc<Vec<WireModel>>> {
        let mut expanded = Vec::new();
        let mut accept = |wire: &WireModel| {
            if count == 0 {
                return false;
            }
            count -= 1;
            let Some(left) = bytes.checked_sub(wire.estimated_resident_bytes()) else {
                return false;
            };
            bytes = left;
            true
        };
        for wire in self.iter() {
            if wire.stub().is_none()
                && self.query_aabb.is_some_and(|q| holds_nothing(wire) || misses_query(wire, q))
            {
                continue;
            }
            if !crate::scene::model::instance_model::try_expand_stub_selected_into(
                wire,
                self.query_aabb,
                &|_, _| None,
                &mut expanded,
                &mut accept,
            ) {
                return None;
            }
        }
        Some(Arc::new(expanded))
    }

    /// Reapply the ordinary unindexed aperture to a locally expanded
    /// drawing. Retain the same snap budgets as a fresh stub expansion.
    pub(in crate::scene) fn from_grip_neighbourhood(
        wires: Arc<Vec<WireModel>>,
        query: [f64; 4],
    ) -> Self {
        let mut candidates = Self::all_near(wires, query);
        candidates.exclude_wires(|w| holds_nothing(w) || misses_query(w, query));
        candidates
    }

    /// Leave out every wire `drop` matches, with the segments, points and
    /// triangles that belong to it.
    pub fn exclude_wires(&mut self, drop: impl Fn(&WireModel) -> bool) {
        let backing = self.wires.clone_arc();
        let dropped = |wire: u32| backing.slot(wire).is_some_and(&drop);
        match self.wire_indices.as_mut() {
            Some(indices) => indices.retain(|&wire| !dropped(wire)),
            None => {
                self.whole = true;
                self.wire_indices = Some(
                    (0..backing.slot_count() as u32)
                        .filter(|&wire| !dropped(wire))
                        .collect(),
                );
            }
        }
        fn keep<T>(
            refs: &mut Option<Vec<T>>,
            wire: impl Fn(&T) -> u32,
            dropped: impl Fn(u32) -> bool,
        ) {
            if let Some(refs) = refs.as_mut() {
                refs.retain(|item| !dropped(wire(item)));
            }
        }
        keep(&mut self.segments, |r| r.wire, dropped);
        keep(&mut self.snap_points, |r| r.wire, dropped);
        keep(&mut self.key_vertices, |r| r.wire, dropped);
        keep(&mut self.key_segments, |r| r.wire, dropped);
        keep(&mut self.fill_triangles, |r| r.wire, dropped);
        keep(&mut self.pick_triangles, |r| r.wire, dropped);
        keep(&mut self.glyphs, |r| r.wire, dropped);
    }

    pub fn extend_indexed_area(&mut self, other: Self) {
        debug_assert!(self.wires.same_source(&other.wires));

        fn append<T>(target: &mut Option<Vec<T>>, incoming: Option<Vec<T>>) {
            let (Some(target), Some(incoming)) = (target.as_mut(), incoming) else {
                return;
            };
            target.extend(incoming);
        }

        if let (Some(target), Some(incoming)) = (self.wire_indices.as_mut(), other.wire_indices) {
            target.extend(incoming);
            target.sort_unstable();
            target.dedup();
        }
        append(&mut self.segments, other.segments);
        append(&mut self.fill_triangles, other.fill_triangles);
        append(&mut self.pick_triangles, other.pick_triangles);
        append(&mut self.glyphs, other.glyphs);
    }

    pub fn extend_indexed(&mut self, other: Self) {
        debug_assert!(self.wires.same_source(&other.wires));

        fn extend<T: Ord>(target: &mut Option<Vec<T>>, incoming: Option<Vec<T>>) {
            let (Some(target), Some(incoming)) = (target.as_mut(), incoming) else {
                return;
            };
            target.extend(incoming);
            target.sort_unstable();
            target.dedup();
        }

        extend(&mut self.wire_indices, other.wire_indices);
        extend(&mut self.segments, other.segments);
        extend(&mut self.snap_points, other.snap_points);
        extend(&mut self.key_vertices, other.key_vertices);
        extend(&mut self.key_segments, other.key_segments);
        extend(&mut self.fill_triangles, other.fill_triangles);
        extend(&mut self.pick_triangles, other.pick_triangles);
        extend(&mut self.glyphs, other.glyphs);
    }
}

impl WireSource for InteractionCandidates {
    fn box_wires_only(&self) -> bool {
        self.wire_indices.is_some() && self.segments.is_none()
    }
    fn iter(&self) -> WireIter<'_> {
        self.iter()
    }

    fn len(&self) -> usize {
        self.len()
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        self.get(index)
    }

    fn segments(&self) -> Option<&[SegmentRef]> {
        self.segments()
    }

    fn snap_points(&self) -> Option<&[SnapPointRef]> {
        self.snap_points()
    }

    fn key_vertices(&self) -> Option<&[KeyVertexRef]> {
        self.key_vertices()
    }

    fn key_segments(&self) -> Option<&[KeySegmentRef]> {
        self.key_segments()
    }

    fn fill_triangles(&self) -> Option<&[TriangleRef]> {
        self.fill_triangles()
    }

    fn pick_triangles(&self) -> Option<&[TriangleRef]> {
        self.pick_triangles()
    }

    fn glyphs(&self) -> Option<&[GlyphRef]> {
        self.glyphs()
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.source_wire(index)
    }
}



/// Expand stubs within one chunk of indexed candidate slots while keeping plain
/// slots referencing their source run directly.
fn materialize_index_chunk(
    chunk_indices: &[u32],
    query_aabb: Option<[f64; 4]>,
    screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>,
    wires: &CandidateWires,
    expanded_run_id: u32,
) -> (Vec<WireModel>, Vec<(u32, u32)>) {
    let mut expanded = Vec::new();
    let mut slots = Vec::with_capacity(chunk_indices.len());
    for &slot in chunk_indices {
        let resolved = match wires {
            CandidateWires::Snapshot(src) => src.get(slot as usize).map(|wire| (wire, (0, slot))),
            CandidateWires::Shared(src_runs) => src_runs.slot_ref(slot).and_then(|(run_id, idx)| {
                src_runs
                    .runs()
                    .get(run_id as usize)
                    .and_then(|run| run.get(idx as usize))
                    .map(|wire| (wire, (run_id, idx)))
            }),
        };
        let Some((wire, plain_slot)) = resolved else {
            continue;
        };
        if wire.stub().is_some() {
            let start = expanded.len() as u32;
            crate::scene::model::instance_model::expand_stub_selected_into(
                wire,
                query_aabb,
                &|prototype, offset| {
                    let query = screen?;
                    if let Some(index) = prototype_screen_index(prototype) {
                        return Some(index.query(query, offset));
                    }
                    let (rect, view, eye, bounds) = query;
                    let frustum = ScreenRectFrustum::new(rect, view, eye - DVec3::from_array(offset), bounds);
                    let mut nested = rustc_hash::FxHashMap::default();
                    Some(prototype.iter().enumerate().filter_map(|(index, wire)| {
                        let inside = prototype_wire_bounds(wire, &mut nested).is_none_or(|aabb| {
                            frustum.aabb_intersects([aabb[0], aabb[1], aabb[2]], [aabb[3], aabb[4], aabb[5]])
                        });
                        inside.then_some(index)
                    }).collect())
                },
                &mut expanded,
            );
            for idx in start..expanded.len() as u32 {
                slots.push((expanded_run_id, idx));
            }
        } else {
            slots.push(plain_slot);
        }
    }
    (expanded, slots)
}

/// Expand stubs across an unindexed slot range, dropping blank or off-query
/// plain wires that the caller's XY aperture cannot hit.
fn materialize_unindexed_range(
    wires: &CandidateWires,
    range: std::ops::Range<usize>,
    query_aabb: Option<[f64; 4]>,
) -> Vec<WireModel> {
    let mut out = Vec::with_capacity(range.len());
    for slot in range {
        let Some(wire) = wires.slot(slot as u32) else {
            continue;
        };
        if wire.stub().is_none()
            && query_aabb.is_some_and(|query| holds_nothing(wire) || misses_query(wire, query))
        {
            continue;
        }
        crate::scene::model::instance_model::expand_stub_near_into(wire, query_aabb, &mut out);
    }
    out
}

/// Whether a wire holds nothing to pick or snap: a blank slot of the
/// resident set, left by a hidden entity or by a run that got shorter.
fn holds_nothing(wire: &WireModel) -> bool {
    wire.points.is_empty()
        && !wire.has_snap_points()
        && wire.key_vertices.is_empty()
        && wire.tangent_geoms.is_empty()
        && wire.fill_tris.is_empty()
        && wire.pick_tris.is_empty()
        && wire.text_verts.is_empty()
        && wire.searchable_text.is_empty()
        && wire.point_marker.is_none()
        && wire.stub().is_none()
}

/// Whether a wire's box lies outside `query` (world XY), together with
/// every snap point and key vertex it has. A wire with no finite box, or
/// drawn at a screen size, may reach anywhere.
fn misses_query(wire: &WireModel, query: [f64; 4]) -> bool {
    if wire.point_marker.is_some() {
        return false;
    }
    let [min_x, min_y, max_x, max_y] = wire.aabb;
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        // No stored box: the one the index measures from what the wire
        // carries, if it can.
        return finite_wire_aabb3(wire).is_some_and(|aabb| {
            aabb[3] < query[0] || aabb[0] > query[2] || aabb[4] < query[1] || aabb[1] > query[3]
        });
    }
    // The f32 slack the index gives the same box.
    let mag = wire.aabb.iter().fold(0.0f32, |m, c| m.max(c.abs()));
    let pad = (mag * f32::EPSILON * 2.0) as f64;
    let outside = |x: f64, y: f64| x < query[0] || x > query[2] || y < query[1] || y > query[3];
    (f64::from(max_x) + pad < query[0]
        || f64::from(min_x) - pad > query[2]
        || f64::from(max_y) + pad < query[1]
        || f64::from(min_y) - pad > query[3])
        && wire
            .iter_snap_points()
            .all(|(point, _)| outside(point.x, point.y))
        && wire
            .key_vertices
            .iter()
            .all(|point| outside(point[0], point[1]))
}

// The same nested prototype may be referenced thousands of times. Its Z
// range is independent of a translated instance's position, so walk it once
// per index build. Prototype arcs remain alive throughout the build.
type PrototypeHeights = rustc_hash::FxHashMap<*const Vec<WireModel>, [f64; 2]>;

/// Conservative XY bounds for the resident grip query. Only a coarse rejection:
/// the surviving slots still go through the same f64 tests and expansion.
/// Cast both the bounds and the query to f32, so rounding can only add hits.
pub(in crate::scene) fn grip_snap_bounds(wire: &WireModel) -> [f32; 4] {
    const ANY: [f32; 4] = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
    if wire.point_marker.is_some() {
        return ANY;
    }
    if wire.stub().is_some() {
        return ANY;
    }
    // Includes snap-only points, off-curve centres, key vertices and the
    // quantization allowance used by the ordinary interaction index.
    finite_wire_aabb3(wire)
        .map(|b| [b[0] as f32, b[1] as f32, b[3] as f32, b[4] as f32])
        .unwrap_or(ANY)
}

fn finite_wire_aabb3(wire: &WireModel) -> Option<[f64; 6]> {
    finite_wire_aabb3_cached(wire, &mut PrototypeHeights::default())
}

fn finite_wire_aabb3_cached(wire: &WireModel, prototype_heights: &mut PrototypeHeights) -> Option<[f64; 6]> {
    if let Some(marker) = wire.point_marker.as_deref().copied() {
        if !marker.origin.is_finite() {
            return None;
        }
        let normal = marker.normal.try_normalize().unwrap_or(DVec3::Z);
        let mut min_axial = 0.0f64;
        let mut max_axial = 0.0f64;
        for index in 0..wire.points.len() {
            let point = DVec3::from_array(wire_point(wire, index));
            if point.is_finite() {
                let axial = (point - marker.origin).dot(normal);
                min_axial = min_axial.min(axial);
                max_axial = max_axial.max(axial);
            }
        }
        return points_aabb3([
            (marker.origin + normal * min_axial).to_array(),
            (marker.origin + normal * max_axial).to_array(),
        ]);
    }
    let [min_x, min_y, max_x, max_y] = wire.aabb;
    let stored = min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite();
    // A wire with no stored box is measured by what it carries below: an
    // insert's marker by its insertion snap, so it is a candidate near that
    // point and not in every query. A block copy or an analytic curve
    // cannot be measured that way and keeps no box.
    if !stored && (wire.stub().is_some() || !wire.tangent_geoms.is_empty()) {
        return None;
    }
    let mut aabb = if stored {
        let mag = wire.aabb.iter().fold(0.0f32, |m, c| m.max(c.abs()));
        let pad = (mag * f32::EPSILON * 2.0) as f64;
        [
            min_x as f64 - pad,
            min_y as f64 - pad,
            f64::INFINITY,
            max_x as f64 + pad,
            max_y as f64 + pad,
            f64::NEG_INFINITY,
        ]
    } else {
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ]
    };
    let mut include = |point: [f64; 3]| {
        if point.iter().all(|value| value.is_finite()) {
            aabb[0] = aabb[0].min(point[0]);
            aabb[1] = aabb[1].min(point[1]);
            aabb[2] = aabb[2].min(point[2]);
            aabb[3] = aabb[3].max(point[0]);
            aabb[4] = aabb[4].max(point[1]);
            aabb[5] = aabb[5].max(point[2]);
        }
    };
    for index in 0..wire.points.len() {
        include(wire_point(wire, index));
    }
    for (point, _) in wire.iter_snap_points() {
        include(point.to_array());
    }
    for &point in &wire.key_vertices {
        include(point);
    }
    for (index, &point) in wire.fill_tris.iter().enumerate() {
        include(point_with_low(point, &wire.fill_tris_low, index));
    }
    for (index, &point) in wire.pick_tris.iter().enumerate() {
        include(point_with_low(point, &wire.pick_tris_low, index));
    }
    for vertex in &wire.text_verts {
        include([
            vertex.pos[0] as f64 + vertex.pos_low[0] as f64,
            vertex.pos[1] as f64 + vertex.pos_low[1] as f64,
            vertex.pos[2] as f64 + vertex.pos_low[2] as f64,
        ]);
    }
    if let Some(stub) = wire.stub() {
        let key = Arc::as_ptr(&stub.prototype);
        let [min_z, max_z] = if let Some(&heights) = prototype_heights.get(&key) {
            heights
        } else {
            let mut heights = [f64::INFINITY, f64::NEG_INFINITY];
            for inner in stub.prototype.iter() {
                if let Some(inner) = finite_wire_aabb3_cached(inner, prototype_heights) {
                    heights[0] = heights[0].min(inner[2]);
                    heights[1] = heights[1].max(inner[5]);
                }
            }
            prototype_heights.insert(key, heights);
            heights
        };
        aabb[2] = aabb[2].min(min_z + stub.delta[2]);
        aabb[5] = aabb[5].max(max_z + stub.delta[2]);
    }
    // Nothing measurable was carried.
    if aabb[0] > aabb[3] || aabb[1] > aabb[4] {
        return None;
    }
    if !aabb[2].is_finite() {
        aabb[2] = 0.0;
        aabb[5] = 0.0;
    }
    Some(aabb)
}

fn wire_point(wire: &WireModel, index: usize) -> [f64; 3] {
    let high = wire.points[index];
    let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
    [
        high[0] as f64 + low[0] as f64,
        high[1] as f64 + low[1] as f64,
        high[2] as f64 + low[2] as f64,
    ]
}

fn point_with_low(point: [f32; 3], low: &[[f32; 3]], index: usize) -> [f64; 3] {
    let residual = low.get(index).copied().unwrap_or([0.0; 3]);
    [
        point[0] as f64 + residual[0] as f64,
        point[1] as f64 + residual[1] as f64,
        point[2] as f64 + residual[2] as f64,
    ]
}

fn points_aabb3(points: impl IntoIterator<Item = [f64; 3]>) -> Option<[f64; 6]> {
    let mut aabb = [
        f64::INFINITY,
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut any = false;
    for point in points {
        if !point.iter().all(|value| value.is_finite()) {
            return None;
        }
        any = true;
        for axis in 0..3 {
            aabb[axis] = aabb[axis].min(point[axis]);
            aabb[axis + 3] = aabb[axis + 3].max(point[axis]);
        }
    }
    any.then_some(aabb)
}

fn append_triangle_entries(
    wire: u32,
    points: &[[f32; 3]],
    low: &[[f32; 3]],
    out: &mut Vec<Entry3<TriangleRef>>,
) {
    for start in (0..points.len()).step_by(3) {
        if start + 2 >= points.len() {
            break;
        }
        let Some(aabb) =
            points_aabb3((start..start + 3).map(|index| point_with_low(points[index], low, index)))
        else {
            continue;
        };
        out.push(Entry3::new(
            aabb,
            TriangleRef {
                wire,
                start: start as u32,
            },
        ));
    }
}

/// Precomputed 4-plane frustum + near-w guard for testing 3D world AABBs
/// against a 2D screen rectangle without projecting all 8 corners per node.
#[derive(Clone, Copy)]
pub struct ScreenRectFrustum {
    eye: DVec3,
    valid: bool,
    w_pos: glam::Vec3,
    w_neg: glam::Vec3,
    w_d: f32,
    planes: [(glam::Vec3, glam::Vec3, f32); 4],
}

impl ScreenRectFrustum {
    pub fn new(
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Self {
        let valid = bounds.width.is_finite()
            && bounds.width > 0.0
            && bounds.height.is_finite()
            && bounds.height > 0.0
            && screen_rect.iter().all(|v| v.is_finite())
            && eye.is_finite();
        if !valid {
            return Self {
                eye,
                valid: false,
                w_pos: glam::Vec3::ZERO,
                w_neg: glam::Vec3::ZERO,
                w_d: 0.0,
                planes: [(glam::Vec3::ZERO, glam::Vec3::ZERO, 0.0); 4],
            };
        }
        let r0 = view_rot.row(0);
        let r1 = view_rot.row(1);
        let r3 = view_rot.row(3);
        let nx0 = screen_rect[0] / bounds.width * 2.0 - 1.0;
        let nx1 = screen_rect[2] / bounds.width * 2.0 - 1.0;
        let ny0 = 1.0 - screen_rect[3] / bounds.height * 2.0;
        let ny1 = 1.0 - screen_rect[1] / bounds.height * 2.0;

        let make_plane = |v: glam::Vec4| -> (glam::Vec3, glam::Vec3, f32) {
            let n = v.truncate();
            (n.max(glam::Vec3::ZERO), n.min(glam::Vec3::ZERO), v.w)
        };
        let r3_n = r3.truncate();
        Self {
            eye,
            valid: true,
            w_pos: r3_n.max(glam::Vec3::ZERO),
            w_neg: r3_n.min(glam::Vec3::ZERO),
            w_d: r3.w,
            planes: [
                make_plane(r0 - r3 * nx0),
                make_plane(r3 * nx1 - r0),
                make_plane(r1 - r3 * ny0),
                make_plane(r3 * ny1 - r1),
            ],
        }
    }

    #[inline]
    pub fn aabb_intersects(&self, mins: [f64; 3], maxs: [f64; 3]) -> bool {
        if !self.valid {
            return true;
        }
        let lo = glam::Vec3::new(
            (mins[0] - self.eye.x) as f32,
            (mins[1] - self.eye.y) as f32,
            (mins[2] - self.eye.z) as f32,
        );
        let hi = glam::Vec3::new(
            (maxs[0] - self.eye.x) as f32,
            (maxs[1] - self.eye.y) as f32,
            (maxs[2] - self.eye.z) as f32,
        );
        let min_w = self.w_pos.dot(lo) + self.w_neg.dot(hi) + self.w_d;
        if !min_w.is_finite() || min_w <= 1e-6 {
            return true;
        }
        for &(p_pos, p_neg, d) in &self.planes {
            let max_val = p_pos.dot(hi) + p_neg.dot(lo) + d;
            if max_val < -1e-5 * (d.abs() + 1.0) {
                return false;
            }
        }
        true
    }

    /// Whether the whole box projects inside the rectangle, in front of
    /// the eye: every corner on the inner side of all four planes.
    #[inline]
    pub fn aabb_contained(&self, mins: [f64; 3], maxs: [f64; 3]) -> bool {
        if !self.valid {
            return false;
        }
        let lo = glam::Vec3::new(
            (mins[0] - self.eye.x) as f32,
            (mins[1] - self.eye.y) as f32,
            (mins[2] - self.eye.z) as f32,
        );
        let hi = glam::Vec3::new(
            (maxs[0] - self.eye.x) as f32,
            (maxs[1] - self.eye.y) as f32,
            (maxs[2] - self.eye.z) as f32,
        );
        let min_w = self.w_pos.dot(lo) + self.w_neg.dot(hi) + self.w_d;
        if !min_w.is_finite() || min_w <= 1e-6 {
            return false;
        }
        self.planes.iter().all(|&(p_pos, p_neg, d)| {
            let min_val = p_pos.dot(lo) + p_neg.dot(hi) + d;
            min_val.is_finite() && min_val >= 1e-5 * (d.abs() + 1.0)
        })
    }
}

/// The height range of a block copy's prototype, when one of its wires
/// would be caught by a crossing box that holds it: `None` when nothing in
/// it is pickable, or when a part of it has no box to measure.
fn prototype_pickable_z(prototype: &[WireModel]) -> Option<(f64, f64)> {
    fn pickable(wire: &WireModel) -> bool {
        if wire.snap_only || wire.reference_only {
            return false;
        }
        match wire.stub() {
            Some(stub) => stub.prototype.iter().any(pickable),
            None => wire.points.iter().any(|p| p.iter().all(|v| v.is_finite())),
        }
    }
    if !prototype.iter().any(pickable) {
        return None;
    }
    let mut z = (f64::INFINITY, f64::NEG_INFINITY);
    for inner in prototype {
        match finite_wire_aabb3(inner) {
            Some(b) => {
                z.0 = z.0.min(b[2]);
                z.1 = z.1.max(b[5]);
            }
            None if holds_nothing(inner) => {}
            None => return None,
        }
    }
    (z.0 <= z.1).then_some(z)
}

fn aabb_overlaps(a: [f64; 4], b: [f64; 4]) -> bool {
    a[2] >= b[0] && a[0] <= b[2] && a[3] >= b[1] && a[1] <= b[3]
}

#[cfg(test)]
mod spatial_bvh2_tests {
    use super::*;

    fn entry(x: f64, value: u32) -> Entry3<u32> {
        Entry3::new([x, 0.0, 0.0, x + 1.0, 1.0, 0.0], value)
    }

    fn hits(bvh: &SpatialBvh2, entries: &[Entry3<u32>], query: [f64; 4]) -> Vec<u32> {
        let mut out = Vec::new();
        bvh.query(entries, query, &mut out);
        out.sort_unstable();
        out
    }

    /// One or two oversized entries that are not the first entries used to
    /// panic inside parry ("key not present"), e.g. a single large table in a
    /// drawing that otherwise holds only an xref.
    #[test]
    fn one_or_two_leaves_with_any_entry_index() {
        let entries: Vec<_> = (0..5).map(|i| entry(f64::from(i) * 10.0, i)).collect();
        let one = SpatialBvh2::build(&entries, vec![3]);
        assert_eq!(hits(&one, &entries, [-100.0, -1.0, 100.0, 2.0]), vec![3]);
        let two = SpatialBvh2::build(&entries, vec![2, 4]);
        assert_eq!(hits(&two, &entries, [-100.0, -1.0, 100.0, 2.0]), vec![2, 4]);
        assert_eq!(hits(&two, &entries, [39.5, 0.2, 40.5, 0.8]), vec![4]);
        let three = SpatialBvh2::build(&entries, vec![1, 2, 4]);
        assert_eq!(hits(&three, &entries, [9.5, 0.2, 10.5, 0.8]), vec![1]);
    }
}

#[cfg(test)]
mod area_query_tests {
    #[test]
    fn resident_bounds_preserve_translated_leaves_and_large_coordinate_snaps() {
        let x = 6_517_637.1566;
        let y = 6_568_363.3497;
        let mut copy = crate::scene::model::instance_model::stub_wire(
            Arc::new(sample()),
            [-1., -1., 1., 1.],
            [x, y, 0.],
            0.,
        );
        copy.name = "21".into();
        let mut with_key = wire("22", vec![], [0., 0., 1., 1.]);
        with_key.key_vertices.push([x, y, 0.]);
        let mut unknown = WireModel::solid("23".into(), vec![[0., 0., 0.]], [1.; 4], false);
        unknown.aabb = WireModel::UNBOUNDED_AABB;
        let mut unbounded_copy = crate::scene::model::instance_model::stub_wire(
            Arc::new(vec![unknown]),
            WireModel::UNBOUNDED_AABB,
            [x, y, 0.],
            0.,
        );
        unbounded_copy.name = "24".into();
        let wires = Arc::new(vec![copy, with_key, unbounded_copy, marker("25")]);
        // The last wire stands for a synthesized marker outside the directory.
        let bounds: Vec<_> = wires[..3].iter().map(grip_snap_bounds).collect();
        for (u, v) in [(x, y), (x + 0.5, y + 0.5), (0., 0.), (100., 100.)] {
            let area = [u - 0.001, v - 0.001, u + 0.001, v + 0.001];
            let full = InteractionCandidates::all_near(Arc::clone(&wires), area).materialize_stubs();
            let fast = InteractionCandidates::near_with_slot_bounds(Arc::clone(&wires), area, &bounds).materialize_stubs();
            assert_eq!(names(&fast), names(&full));
        }
    }

    use super::*;
    use iced::{Point, Rectangle};

    fn wire(name: &str, pts: Vec<[f32; 3]>, aabb: [f32; 4]) -> WireModel {
        let mut w = WireModel::solid(name.to_string(), pts, [1.0; 4], false);
        w.aabb = aabb;
        w
    }

    fn sample() -> Vec<WireModel> {
        vec![
            wire(
                "5",
                vec![[-0.5, -0.5, 0.0], [0.5, 0.5, 0.0]],
                [-0.5, -0.5, 0.5, 0.5],
            ),
            wire(
                "9",
                vec![[0.1, -0.9, 0.0], [0.9, -0.1, 0.0]],
                [0.1, -0.9, 0.9, -0.1],
            ),
            wire(
                "13",
                vec![[-0.9, 0.2, 0.0], [-0.2, 0.9, 0.0]],
                [-0.9, 0.2, -0.2, 0.9],
            ),
        ]
    }

    #[test]
    fn box_selection_keeps_noncontiguous_wires_of_the_same_entity() {
        let mut wires = sample();
        wires[2].name = wires[0].name.clone();
        let wires = Arc::new(wires);
        let index = InteractionIndex::build(&wires);

        let hit = index.query_xy_box_wires(Arc::clone(&wires), [-0.86, 0.23, -0.77, 0.33]);

        assert_eq!(hit.wire_indices, Some(vec![0, 2]));
        assert!(Arc::ptr_eq(&hit.snapshot_arc().unwrap(), &wires));
    }

    #[test]
    fn area_query_matches_full_query_where_it_is_read() {
        let wires = sample();
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);
        let aabb = [-2.0, -2.0, 2.0, 2.0];

        let full = index.query_xy(Arc::clone(&arc), aabb);
        let area = index.query_xy_area(Arc::clone(&arc), aabb);

        fn normalise<T: Copy + Ord>(v: &Option<Vec<T>>) -> Option<Vec<T>> {
            v.as_ref().map(|items| {
                let mut items = items.clone();
                items.sort_unstable();
                items.dedup();
                items
            })
        }
        assert_eq!(area.wire_indices, full.wire_indices);
        assert_eq!(normalise(&area.segments), normalise(&full.segments));
        assert_eq!(
            normalise(&area.fill_triangles),
            normalise(&full.fill_triangles),
        );
        assert_eq!(
            normalise(&area.pick_triangles),
            normalise(&full.pick_triangles),
        );
        assert_eq!(normalise(&area.glyphs), normalise(&full.glyphs));
        assert_eq!(area.query_aabb, full.query_aabb);

        // The sample carries no hatches or text, so the equality above is
        // thin for those three. What matters is that they stay indexed at all:
        // dropping one to `None` is what would silently unselect a hatch.
        assert!(area.fill_triangles.is_some());
        assert!(area.pick_triangles.is_some());
        assert!(area.glyphs.is_some());

        assert!(area.snap_points.is_none());
        assert!(area.key_vertices.is_none());
        assert!(area.key_segments.is_none());
        assert!(full.snap_points.is_some(), "the full query still snaps");
    }

    #[test]
    fn snap_screen_query_omits_unrelated_viewport_sized_markers() {
        use crate::scene::model::wire_model::{PointMarker, SnapHint};

        let mut far = wire("5", vec![], [20.0, 20.0, 20.0, 20.0]);
        far.point_marker = Some(Box::new(PointMarker {
            origin: glam::DVec3::new(20.0, 20.0, 0.0),
            normal: glam::DVec3::Z,
            axis_x: glam::DVec3::X,
            axis_y: glam::DVec3::Y,
            viewport_percent: 5.0,
        }));
        far.snap_pts = vec![(glam::DVec3::new(20.0, 20.0, 0.0), SnapHint::Node)];

        let mut near = wire("9", vec![], [20.0, 20.0, 20.0, 20.0]);
        near.point_marker = Some(Box::new(PointMarker {
            origin: glam::DVec3::ZERO,
            normal: glam::DVec3::Z,
            axis_x: glam::DVec3::X,
            axis_y: glam::DVec3::Y,
            viewport_percent: 5.0,
        }));
        near.snap_pts = vec![(glam::DVec3::ZERO, SnapHint::Node)];

        let wires = Arc::new(vec![far, near]);
        let index = InteractionIndex::build(&wires);
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let screen_rect = [98.0, 98.0, 102.0, 102.0];
        assert!(index.snap_points.xy.get().is_none());
        assert!(index.key_vertices.xy.get().is_none());
        assert!(index.key_segments.xy.get().is_none());
        #[cfg(not(target_arch = "wasm32"))]
        {
            index.prepare_screen();
            assert!(index.screen_ready());
        }
        let full = index.query_pick_screen(
            Arc::clone(&wires),
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
        );
        assert!(full.snap_points().is_none());
        assert!(!index.snap_points.screen_ready());
        assert!(!index.key_vertices.screen_ready());
        assert!(!index.key_segments.screen_ready());
        let snap = index.query_snap_screen_with_category(
            Arc::clone(&wires),
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
            SnapQueryCategory::Full,
        );

        assert_eq!(full.len(), 2, "the general pick query includes markers");
        assert_eq!(snap.len(), 1, "OSNAP includes only the nearby node");
        assert!(index.snap_points.screen_ready());
        assert!(index.snap_points.xy.get().is_none());
        assert_eq!(
            index.snap_points.query_xy([-1.0, -1.0, 1.0, 1.0]),
            vec![SnapPointRef { wire: 1, index: 0 }],
        );
        assert!(index.snap_points.xy.get().is_some());
        assert_eq!(
            snap.snap_points(),
            Some(&[SnapPointRef { wire: 1, index: 0 }][..])
        );
        assert_eq!(
            snap.source_wire(1).map(|wire| wire.name.as_str()),
            Some("9")
        );

        let parts = || {
            index.snap_candidate_parts_screen(
                screen_rect,
                glam::Mat4::IDENTITY,
                glam::DVec3::ZERO,
                bounds,
                SnapQueryCategory::Full,
            )
        };
        assert_eq!(index.snap_candidate_keys(&parts()), vec![(9, 0)]);
        let local_wires = Arc::new(vec![wires[1].clone()]);
        let mut local_runs = SharedWireRuns::default();
        local_runs.push(&local_wires, 0);
        let slots = rustc_hash::FxHashMap::from_iter([((9, 0), 0)]);
        let remapped = index.query_remapped_snap_screen_from_parts_with_category(
            Arc::new(local_runs),
            &slots,
            parts(),
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
            SnapQueryCategory::Full,
        );
        assert_eq!(remapped.len(), 1);
        assert_eq!(
            remapped.snap_points(),
            Some(&[SnapPointRef { wire: 0, index: 0 }][..])
        );
        assert_eq!(
            remapped.source_wire(0).map(|wire| wire.name.as_str()),
            Some("9")
        );
    }

    #[test]
    fn discrete_preview_query_keeps_snap_features_without_general_segments() {
        use crate::scene::model::wire_model::SnapHint;

        let mut line = wire(
            "21",
            vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            [-1.0, 0.0, 1.0, 0.0],
        );
        line.snap_pts = vec![(glam::DVec3::ZERO, SnapHint::Node)];
        line.key_vertices = vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let wires = Arc::new(vec![line]);
        let index = InteractionIndex::build(&wires);
        let aabb = [-0.1, -0.1, 0.1, 0.1];

        let full_xy =
            index.query_snap_xy_with_category(Arc::clone(&wires), aabb, SnapQueryCategory::Full);
        let preview_xy = index.query_snap_xy_with_category(
            Arc::clone(&wires),
            aabb,
            SnapQueryCategory::DiscretePreview,
        );
        assert_eq!(preview_xy.len(), full_xy.len());
        assert_eq!(preview_xy.snap_points(), full_xy.snap_points());
        assert_eq!(preview_xy.key_vertices(), full_xy.key_vertices());
        assert_eq!(preview_xy.key_segments(), full_xy.key_segments());
        assert_eq!(preview_xy.segments(), Some(&[][..]));
        assert!(full_xy.segments().is_some_and(|items| !items.is_empty()));

        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let screen_rect = [99.0, 99.0, 101.0, 101.0];
        let full_screen = index.query_snap_screen_with_category(
            Arc::clone(&wires),
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
            SnapQueryCategory::Full,
        );
        let preview_screen = index.query_snap_screen_with_category(
            wires,
            screen_rect,
            glam::Mat4::IDENTITY,
            glam::DVec3::ZERO,
            bounds,
            SnapQueryCategory::DiscretePreview,
        );
        assert_eq!(preview_screen.len(), full_screen.len());
        assert_eq!(preview_screen.snap_points(), full_screen.snap_points());
        assert_eq!(preview_screen.key_vertices(), full_screen.key_vertices());
        assert_eq!(preview_screen.key_segments(), full_screen.key_segments());
        assert_eq!(preview_screen.segments(), Some(&[][..]));
        assert!(full_screen
            .segments()
            .is_some_and(|items| !items.is_empty()));
    }

    #[test]
    fn discrete_preview_uses_feature_sources_without_general_wire_candidates() {
        let mut indexed_endpoint = wire(
            "indexed-endpoint",
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::UNBOUNDED_AABB,
        );
        indexed_endpoint.key_vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let unindexed_wire = wire(
            "unindexed",
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::UNBOUNDED_AABB,
        );
        let broad_finite_wire = wire(
            "broad-finite",
            vec![[-1.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            [-1.0, -1.0, 1.0, 1.0],
        );
        let wires = Arc::new(vec![indexed_endpoint, unindexed_wire, broad_finite_wire]);
        let index = InteractionIndex::build(&wires);
        let aabb = [-0.1, -0.1, 0.1, 0.1];

        let preview = index.query_snap_xy_with_category(
            Arc::clone(&wires),
            aabb,
            SnapQueryCategory::DiscretePreview,
        );
        assert_eq!(preview.len(), 1);
        assert_eq!(preview.key_vertices().unwrap().len(), 1);
        assert_eq!(preview.source_wire(0).unwrap().name, "indexed-endpoint");

        let full = index.query_snap_xy_with_category(wires, aabb, SnapQueryCategory::Full);
        assert_eq!(full.len(), 3);
    }

    #[test]
    fn remapped_discrete_preview_does_not_restore_unbounded_wire_candidates() {
        let mut endpoint = wire(
            "21",
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::UNBOUNDED_AABB,
        );
        endpoint.key_vertices = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]];
        let unrelated = wire(
            "22",
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            WireModel::UNBOUNDED_AABB,
        );
        let base_wires = Arc::new(vec![endpoint.clone(), unrelated.clone()]);
        let local_wires = Arc::new(vec![endpoint, unrelated]);
        let local_runs = || {
            let mut runs = SharedWireRuns::default();
            runs.push(&local_wires, 0);
            runs.push(&local_wires, 1);
            Arc::new(runs)
        };
        let slots = rustc_hash::FxHashMap::from_iter([((21, 0), 0), ((22, 0), 1)]);
        let index = InteractionIndex::build(&base_wires);
        let aabb = [-0.1, -0.1, 0.1, 0.1];

        let remapped = |wires: Arc<SharedWireRuns>, category| {
            index.query_remapped_snap_xy_from_parts_with_category(
                wires,
                &slots,
                index.snap_candidate_parts_xy(aabb, category),
                aabb,
                category,
            )
        };
        let preview_parts = index.snap_candidate_parts_xy(aabb, SnapQueryCategory::DiscretePreview);
        assert_eq!(index.snap_candidate_keys(&preview_parts), vec![(21, 0)]);
        let preview = remapped(local_runs(), SnapQueryCategory::DiscretePreview);
        assert_eq!(preview.len(), 1);
        assert_eq!(preview.source_wire(0).unwrap().name, "21");

        let full = remapped(local_runs(), SnapQueryCategory::Full);
        assert_eq!(full.len(), 2, "full snap still includes unbounded wires");
    }

    #[test]
    fn projected_snap_materializes_only_aperture_children_of_large_nested_block() {
        use crate::scene::model::instance_model::stub_wire;
        let children = (0..1_000).map(|i| {
            let x = i as f32 * 2.0;
            wire("1", vec![[x, 0.0, 0.0], [x + 0.1, 0.1, 0.0]], [x, 0.0, x + 0.1, 0.1])
        }).collect::<Vec<_>>();
        let inner = stub_wire(Arc::new(children), [0.0, 0.0, 1998.1, 0.1], [0.0; 3], 0.0);
        let mut root = stub_wire(Arc::new(vec![inner]), [0.0, 0.0, 1998.1, 0.1], [10.0, 0.0, 0.0], 0.0);
        root.name = "42".into();
        let wires = Arc::new(vec![root]);
        let index = InteractionIndex::build(&wires);
        let bounds = Rectangle { x: 0.0, y: 0.0, width: 200.0, height: 200.0 };
        let query = || index.query_snap_screen_with_category(
            Arc::clone(&wires), [95.0, 85.0, 115.0, 105.0],
            Mat4::IDENTITY, DVec3::new(10.0, 0.0, 0.0), bounds,
            SnapQueryCategory::Full,
        );
        assert_eq!(query().len(), 1);
        let full = query().materialize_stubs();
        let local = query().materialize_screen_snap_stubs();
        assert_eq!(full.len(), 1_000);
        assert_eq!(local.len(), 1);
        assert_eq!(local.get(0).unwrap().name, "42");
        assert_eq!(local.get(0).unwrap().points[0], full.get(0).unwrap().points[0]);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn projected_snap_prewarm_builds_all_feature_trees() {
        let index = InteractionIndex::build(&sample());
        assert!(!index.snap_screen_ready());
        index.prepare_screen();
        assert!(!index.snap_screen_ready());
        index.prepare_snap_screen();
        assert!(index.snap_screen_ready());
    }

    #[test]
    fn discrete_preview_finds_features_inside_a_nearby_instance_stub() {
        let mut leaf = wire("1", vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]], [1.0, 1.0, 2.0, 1.0]);
        leaf.key_vertices = vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0]];
        let mut stub = crate::scene::model::instance_model::stub_wire(
            Arc::new(vec![leaf]), [1.0, 1.0, 2.0, 1.0], [10.0, 0.0, 0.0], 0.0,
        );
        stub.name = "23".into();
        let wires = Arc::new(vec![stub]);
        let index = InteractionIndex::build(&wires);
        let near = [10.9, 0.9, 11.1, 1.1];
        let parts = index.snap_candidate_parts_xy(near, SnapQueryCategory::DiscretePreview);
        assert_eq!(index.snap_candidate_keys(&parts), vec![(23, 0)]);
        let candidates = index.query_snap_xy_with_category(wires, near, SnapQueryCategory::DiscretePreview)
            .materialize_stubs();
        assert_eq!(candidates.len(), 1);
        assert_eq!(candidates.source_wire(0).unwrap().key_vertices[0], [11.0, 1.0, 0.0]);
        let far = index.snap_candidate_parts_xy([0.0, 0.0, 0.1, 0.1], SnapQueryCategory::DiscretePreview);
        assert!(index.snap_candidate_keys(&far).is_empty());
    }

    #[test]
    fn the_area_merge_dedups_wire_indices_and_nothing_else() {
        let arc = Arc::new(sample());
        let base = |indices: Vec<u32>, segments: Vec<SegmentRef>| InteractionCandidates {
            wires: CandidateWires::Snapshot(Arc::clone(&arc)),
            wire_indices: Some(indices),
            segments: Some(segments),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(Vec::new()),
            pick_triangles: Some(Vec::new()),
            glyphs: Some(Vec::new()),
            query_aabb: Some([-2.0, -2.0, 2.0, 2.0]),
            screen_rect: None,
            screen_view: None,
            whole: false,
        };
        let seg = |wire: u32| SegmentRef { wire, start: 0 };

        let mut merged = base(vec![2, 0], vec![seg(2), seg(0)]);
        merged.extend_indexed_area(base(vec![1, 0], vec![seg(1), seg(0)]));

        assert_eq!(merged.wire_indices, Some(vec![0, 1, 2]));
        assert_eq!(
            merged.segments,
            Some(vec![seg(2), seg(0), seg(1), seg(0)]),
            "the other categories are appended as they come",
        );
    }

    /// `Scene::materialize_stubs_cached` serves a repeated unrestricted query
    /// by handing a stored expansion to `with_materialized` instead of
    /// expanding again. That substitution is only sound if it produces the
    /// same candidates `materialize_stubs` would have, and if the two guards
    /// it relies on hold: the query is unrestricted, and the source is a
    /// plain snapshot whose identity can be compared.
    #[test]
    fn a_stored_expansion_stands_in_for_re_expanding_the_same_wires() {
        // Three leaves, so expanding the one stub genuinely grows the set —
        // a single-leaf prototype expands one-for-one and would let the
        // "did it expand at all" check below pass on nothing.
        let proto: Vec<WireModel> = (0..3)
            .map(|i| {
                let f = i as f32;
                wire(
                    &format!("leaf{i}"),
                    vec![[f, f, 0.0], [f + 1.0, f + 1.0, 0.0]],
                    [f, f, f + 1.0, f + 1.0],
                )
            })
            .collect();
        let stub = crate::scene::model::instance_model::stub_wire(
            Arc::new(proto),
            [0.0, 0.0, 4.0, 4.0],
            [10.0, 20.0, 0.0],
            1.0,
        );
        let mut wires = sample();
        wires.push(stub);
        let arc = Arc::new(wires);

        let fresh = InteractionCandidates::all(Arc::clone(&arc));
        assert!(
            fresh.expansion_is_unrestricted(),
            "a whole-set query is what the cache is allowed to reuse"
        );
        assert!(
            fresh.has_stubs(),
            "the fixture must have something to expand"
        );
        assert!(
            fresh.snapshot_arc().is_some_and(|a| Arc::ptr_eq(&a, &arc)),
            "the source identity is what the cache keys on"
        );

        let expanded = InteractionCandidates::all(Arc::clone(&arc)).materialize_stubs();
        let stored = expanded
            .snapshot_arc()
            .expect("an expansion is a plain snapshot");

        // The cache's path: same source, expansion handed over rather than redone.
        let reused = InteractionCandidates::all(Arc::clone(&arc)).with_materialized(stored);

        let names = |c: &InteractionCandidates| {
            let mut n: Vec<String> = c.iter().map(|w| w.name.to_string()).collect();
            n.sort();
            n
        };
        assert_eq!(names(&reused), names(&expanded));
        assert_eq!(reused.len(), expanded.len());
        assert!(
            expanded.len() > arc.len(),
            "the stub must actually have added a copy, or this proves nothing"
        );
    }

    #[test]
    fn a_local_expansion_keeps_every_leaf_the_aperture_could_hit() {
        // Leaves 100 units apart, so a few-unit aperture excludes most of
        // them and the restriction has something to skip.
        let proto: Vec<WireModel> = [0.0f32, 100.0, 200.0]
            .iter()
            .enumerate()
            .map(|(i, &o)| {
                wire(
                    &format!("leaf{i}"),
                    vec![[o, o, 0.0], [o + 1.0, o + 1.0, 0.0]],
                    [o, o, o + 1.0, o + 1.0],
                )
            })
            .collect();
        let stub = crate::scene::model::instance_model::stub_wire(
            Arc::new(proto),
            [0.0, 0.0, 201.0, 201.0],
            [0.0, 0.0, 0.0],
            0.0,
        );
        let mut wires = sample();
        wires.push(stub);
        let arc = Arc::new(wires);

        let aperture = [-5.0, -5.0, 5.0, 5.0];
        assert!(
            !InteractionCandidates::all_near(Arc::clone(&arc), aperture)
                .expansion_is_unrestricted(),
            "a region-bearing fallback must never be stored as a whole-set expansion"
        );

        let full = InteractionCandidates::all(Arc::clone(&arc)).materialize_stubs();
        let local = InteractionCandidates::all_near(Arc::clone(&arc), aperture).materialize_stubs();

        // Everything the aperture could actually hit, from either expansion.
        let reachable = |c: &InteractionCandidates| {
            let mut names: Vec<String> = c
                .iter()
                .filter(|w| {
                    let [x0, y0, x1, y1] = w.aabb.map(f64::from);
                    !(x1 < aperture[0] || x0 > aperture[2] || y1 < aperture[1] || y0 > aperture[3])
                })
                .map(|w| w.name.to_string())
                .collect();
            names.sort();
            names
        };

        assert_eq!(
            reachable(&local),
            reachable(&full),
            "restricting the expansion must not cost a candidate the caller could hit"
        );
        assert!(
            local.iter().count() < full.iter().count(),
            "the far leaves must actually have been skipped, or this proves nothing"
        );
    }

    /// A wire that only snaps and has no finite box, as an insert's marker.
    fn marker(name: &str) -> WireModel {
        use crate::scene::model::wire_model::SnapHint;
        let mut marker = WireModel::solid(name.to_string(), Vec::new(), [1.0; 4], false);
        marker.snap_pts = vec![(DVec3::ZERO, SnapHint::Insertion)];
        marker
    }

    /// The two blank slots the resident set leaves: a hidden entity's, with
    /// an empty box and no name, and the rest of a run that got shorter,
    /// under its entity's name with the default unbounded box.
    fn blank_slots() -> [WireModel; 2] {
        let mut hidden = WireModel::solid(String::new(), Vec::new(), [0.0; 4], false);
        hidden.aabb = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        let spare = WireModel::solid("5".to_string(), Vec::new(), [0.0; 4], false);
        [hidden, spare]
    }

    fn names(candidates: &InteractionCandidates) -> Vec<String> {
        let mut names: Vec<String> = candidates.iter().map(|w| w.name.to_string()).collect();
        names.sort();
        names
    }

    /// The resident set leaves blank slots behind: where an entity is hidden
    /// (an empty box) and where a run got shorter (the default unbounded
    /// box). They hold nothing to pick or snap, so no query lists them. A
    /// wire with no box that holds what cannot be measured, a block copy
    /// here, still reaches every query.
    #[test]
    fn blank_slots_are_not_candidates() {
        let mut copy = crate::scene::model::instance_model::stub_wire(
            Arc::new(sample()),
            WireModel::UNBOUNDED_AABB,
            [0.0, 0.0, 0.0],
            0.0,
        );
        copy.name = "21".to_string().into();
        let mut wires = sample();
        wires.extend(blank_slots());
        wires.push(copy);
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);

        let away = index.query_xy(Arc::clone(&arc), [50.0, 50.0, 51.0, 51.0]);
        assert_eq!(
            names(&away),
            ["21"],
            "away from every object only the block copy is listed, not the blank slots"
        );
        let on_five = index.query_xy(Arc::clone(&arc), [-0.45, -0.45, -0.3, 0.1]);
        assert_eq!(names(&on_five), ["21", "5"]);
    }

    /// A wire with no stored box is measured by what it carries. An insert's
    /// marker carries its insertion snap alone, so it is a candidate near
    /// that point and not in every query of the drawing, indexed or not.
    #[test]
    fn a_wire_that_only_snaps_is_a_candidate_near_its_snap_point() {
        let mut copy = crate::scene::model::instance_model::stub_wire(
            Arc::new(sample()),
            [0.0, 0.0, 1.0, 1.0],
            [200.0, 200.0, 0.0],
            0.0,
        );
        copy.name = "30".to_string().into();
        let mut wires = sample();
        wires.extend([marker("21"), copy]);
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);

        let away = [50.0, 50.0, 51.0, 51.0];
        let at_the_snap = [-0.05, -0.05, 0.05, 0.05];
        assert_eq!(
            names(&index.query_xy(Arc::clone(&arc), away)),
            [""; 0],
            "the marker's snap point is at the origin, 50 units away"
        );
        assert_eq!(
            names(&index.query_xy(Arc::clone(&arc), at_the_snap)),
            ["21", "5"]
        );
        // With no index yet, the fallback copies the same wires.
        let unindexed = |query| {
            names(&InteractionCandidates::all_near(Arc::clone(&arc), query).materialize_stubs())
        };
        assert_eq!(unindexed(away), [""; 0]);
        assert_eq!(unindexed(at_the_snap), ["21", "5"]);
    }

    /// With no index yet, the fallback copies the wires the caller is about
    /// to hit-test. A plain wire whose box misses the query is left out, as
    /// a block copy's leaf is: it could not be hit there. So is a blank
    /// slot. A far wire with a snap point in the query stays.
    #[test]
    fn a_local_expansion_leaves_out_plain_wires_away_from_the_aperture() {
        let proto = vec![wire(
            "leaf",
            vec![[0.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            [0.0, 0.0, 1.0, 1.0],
        )];
        let mut stub = crate::scene::model::instance_model::stub_wire(
            Arc::new(proto),
            [0.0, 0.0, 1.0, 1.0],
            [0.0, 0.0, 0.0],
            0.0,
        );
        stub.name = "30".to_string().into();
        let far = wire(
            "40",
            vec![[300.0, 300.0, 0.0], [301.0, 301.0, 0.0]],
            [300.0, 300.0, 301.0, 301.0],
        );
        let mut wires = sample();
        // An arc 300 units away whose centre, a snap point, is at the origin.
        let mut arc_far = wire(
            "50",
            vec![[300.0, -1.0, 0.0], [300.0, 1.0, 0.0]],
            [300.0, -1.0, 300.0, 1.0],
        );
        arc_far.snap_pts = vec![(
            DVec3::ZERO,
            crate::scene::model::wire_model::SnapHint::Center,
        )];
        wires.extend([stub, far, arc_far, marker("21")]);
        wires.extend(blank_slots());
        let arc = Arc::new(wires);

        let aperture = [-5.0, -5.0, 5.0, 5.0];
        let local = InteractionCandidates::all_near(Arc::clone(&arc), aperture).materialize_stubs();
        let bounds: Vec<_> = arc.iter().map(grip_snap_bounds).collect();
        let fast = InteractionCandidates::near_with_slot_bounds(Arc::clone(&arc), aperture, &bounds)
            .materialize_stubs();
        assert_eq!(names(&fast), names(&local));
        assert_eq!(
            names(&local),
            ["13", "21", "30", "5", "50", "9"],
            "the wires near the aperture, the block copy (30), the marker and \
             the arc centred there; not the plain wire 300 units away, nor \
             the blank slots"
        );
    }

    /// An index-restricted result depends on the query, not just the wires, so
    /// it must never be served from the whole-set cache.
    #[test]
    fn a_restricted_query_is_not_offered_to_the_expansion_cache() {
        let wires = sample();
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);
        let restricted = index.query_xy(Arc::clone(&arc), [-2.0, -2.0, 2.0, 2.0]);
        assert!(
            !restricted.expansion_is_unrestricted(),
            "a query-limited candidate set must bypass the cache"
        );
    }

    // World (x,y) → screen ((x+1)*100, (1-y)*100) over a 200×200 viewport, the
    // same identity ortho view the hit-test tests use.
    #[test]
    fn box_selection_picks_the_same_handles_from_either_query() {
        let wires = sample();
        let index = InteractionIndex::build(&wires);
        let arc = Arc::new(wires);
        let aabb = [-2.0, -2.0, 2.0, 2.0];
        let bounds = Rectangle {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 200.0,
        };
        let eye = glam::DVec3::ZERO;

        for crossing in [false, true] {
            let full = index.query_xy(Arc::clone(&arc), aabb);
            let area = index.query_xy_area(Arc::clone(&arc), aabb);
            let hit = |c: &InteractionCandidates| {
                let mut names = crate::scene::pick::hit_test::box_hit(
                    Point::new(0.0, 0.0),
                    Point::new(200.0, 200.0),
                    crossing,
                    c,
                    glam::Mat4::IDENTITY,
                    eye,
                    bounds,
                )
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>();
                names.sort();
                names
            };
            let from_full = hit(&full);
            assert!(!from_full.is_empty(), "the box covers the whole sample");
            assert_eq!(hit(&area), from_full, "crossing={crossing}");
        }
    }
}
