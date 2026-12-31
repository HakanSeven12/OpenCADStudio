//! Shared spatial broad phase for cursor and area interactions.
//!
//! Exact snap and selection rules remain in their consumers. This index only
//! narrows large resident wire sets to local wire/sub-primitive candidates:
//! compact world-XY grids for plan views and projected 3D BVHs for tilted or
//! perspective views.

use crate::scene::model::wire_model::WireModel;
use crate::scene::pick::hit_test::PaneView;
use crate::snap::wire_source::{
    GlyphRef, KeySegmentRef, KeyVertexRef, SegmentRef, SharedWireRuns, SnapPointRef, TriangleRef,
    WireIter, WireSource,
};
use glam::{DVec3, Mat4};
use iced::Rectangle;
use std::sync::Arc;

mod spatial;
mod queries;
mod candidates;
use spatial::*;
pub use candidates::*;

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

/// One conservative box per CAD entity, and the wires each of them holds.
struct BoxGroups {
    entities: SpatialSet<u64>,
    ranges: rustc_hash::FxHashMap<u64, std::ops::Range<usize>>,
    wire_indices: Vec<u32>,
    anonymous: SpatialSet<u32>,
}

impl BoxGroups {
    fn build(wire_entries: &[Entry3<u32>], wire_handles: &[Option<u64>]) -> Self {
        // Window/crossing selection starts with one conservative box per CAD
        // entity. Its wires remain grouped for exact boundary hit tests.
        let mut box_bounds = rustc_hash::FxHashMap::<u64, ([f64; 6], usize)>::default();
        let mut box_anonymous = Vec::new();
        for entry in wire_entries {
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
        for entry in wire_entries {
            let range = wire_handles[entry.value as usize]
                .and_then(|handle| box_entity_ranges.get_mut(&handle));
            if let Some(range) = range {
                box_wire_indices[range.end] = entry.value;
                range.end += 1;
            }
        }
        Self {
            entities: box_entities,
            ranges: box_entity_ranges,
            wire_indices: box_wire_indices,
            anonymous: SpatialSet::build(box_anonymous),
        }
    }
}

/// The entity of every wire, and which of its wires it is.
fn wire_ordinals(wires: &[WireModel]) -> (Vec<Option<u64>>, Vec<Option<u32>>) {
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
    (wire_handles, wire_ordinals)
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
        let (wire_handles, wire_ordinals) = wire_ordinals(wires);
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

        let BoxGroups {
            entities: box_entities,
            ranges: box_entity_ranges,
            wire_indices: box_wire_indices,
            anonymous: box_anonymous_wires,
        } = BoxGroups::build(&wire_entries, &wire_handles);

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
mod spatial_bvh2_tests;
#[cfg(test)]
mod area_query_tests;
