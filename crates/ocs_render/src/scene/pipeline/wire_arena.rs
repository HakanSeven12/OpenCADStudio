// Persistent per-entity wire instance arena with storage and packed adapters.
//
// The normal wire path re-emits EVERY wire into a fresh instance buffer whenever
// the resident set's content id changes — so any edit on a drawing whose wires
// expand to millions of segments re-uploads the whole (hundreds-of-MB) buffer,
// which stalls for ~1s on a shared-memory GPU. This arena instead keeps one
// persistent instance buffer (plus its shared WireConst storage) laid out as
// per-entity *slabs*, so an edit only writes what changed:
//
//   * Modify in place — a move / rotate / scale / colour change keeps the
//     entity's segment count, so its slab is overwritten where it sits.
//   * Add — bump-allocate a fresh slab at the tail.
//   * A tail Modify whose segment count changed — resize its terminal slab in
//     place. A non-tail shape change rejects the patch before touching GPU state
//     so the caller can rebuild this wire arena cleanly.
//   * Erase — tombstone the slab (blank instances that render nothing).
//
// Two correctness points make add/remove safe:
//   * draw_depth_map uses stable sparse labels, so Add/Remove changes only the
//     named entity's depth. Existing slabs retain their WireConst values and no
//     whole-const-buffer upload is needed.
//   * A tail-appended entity draws last, which only mis-orders alpha-blended /
//     coincident wires. So when the set contains ANY transparent wire we bail to a
//     full rebuild instead of appending. Opaque overlap resolves by the z-bias, so
//     it is order-independent and safe to relocate.
//
// A tombstoned instance points at const slot 0, whose negative pattern length
// is a shader-level discard sentinel. When tombstone waste or capacity is
// exceeded, `patch` returns false and the caller compacts via a full rebuild.
// Because a full rebuild is always the fallback, correctness never rides on the
// fast path.
//
// Scope: a SINGLE batch — the set must have no mesh-edge fills (which force the
// draw-order-preserving multi-batch split) and no per-wire scissor (paper content
// viewports). Mixed 2D/3D or scissored sets fall back to the batched path.

use super::gpu_upload::{rebuild_is_cheaper, write_all, WriteBatch};
use super::wire_gpu::{
    append_wire_native, emit_wire_packed, wire_draw_depth, PackedWireInstance, WireConst, WireGpu,
    WireInstance,
};
use crate::scene::model::wire_model::WireModel;
use crate::scene::ChangeKind;
use document::Handle;
use iced::wgpu;
use rustc_hash::FxHashMap;

/// Spare capacity multiplier when (re)allocating, so a run of adds appends
/// without reallocating each time.
const HEADROOM_NUM: u64 = 3;
const HEADROOM_DEN: u64 = 2;
const MIN_INST_CAP: u64 = 4096;
const MIN_CONST_CAP: u64 = 1024;
#[derive(Clone)]
struct Slab {
    inst_off: u32,
    inst_len: u32,
    const_off: u32,
    const_len: u32,
    /// World bounds for draw-range culling. The XY extent is unbounded
    /// whenever a source wire does not carry a trustworthy entity AABB; the Z
    /// extent is what lets a tilted view project the box at all.
    bounds: RunBounds,
    /// Entity-level draw depth used when this slab was emitted. Individual
    /// consts may carry block-local offsets around it; structural edits shift
    /// the whole slab by the base-depth delta instead of flattening those
    /// offsets.
    base_depth: f32,
    /// `slab_content` of what the slab holds, so re-showing a hidden entity
    /// with unchanged geometry only clears its `hidden` flag. Unused (0) by
    /// the packed arena.
    content: u64,
    /// `slab_geometry` of its instances: a level of detail built from them
    /// still stands for the slab while this is unchanged. Unused (0) by the
    /// packed arena.
    geometry: u64,
}

struct PreparedPatchRun {
    insts: Vec<WireInstance>,
    csts: Vec<WireConst>,
    content: u64,
    geometry: u64,
    base_depth: f32,
    bounds: RunBounds,
    order_sensitive: bool,
}

fn can_resize_terminal_slab(
    slab: &Slab,
    inst_tail: u32,
    const_tail: u32,
    inst_cap: u32,
    const_cap: u32,
    new_inst_len: u32,
    new_const_len: u32,
    change_count: usize,
) -> bool {
    change_count == 1
        && slab.inst_off + slab.inst_len == inst_tail
        && slab.const_off + slab.const_len == const_tail
        && slab.inst_off + new_inst_len <= inst_cap
        && slab.const_off + new_const_len <= const_cap
}

pub struct WireArena {
    inst_buf: wgpu::Buffer,
    inst_cap: u32,
    inst_tail: u32,
    const_buf: wgpu::Buffer,
    const_bind_group: std::sync::Arc<wgpu::BindGroup>,
    const_cap: u32,
    const_tail: u32,
    /// CPU mirror of the const buffer, used for in-place tail resize/patches.
    consts_cpu: Vec<WireConst>,
    slabs: FxHashMap<Handle, Slab>,
    /// `slabs` in submission order, grouped for the camera cull; built on the
    /// first cull after a build or patch.
    cull_index: std::sync::OnceLock<WireCullIndex>,
    /// Temporarily hidden Modified slabs. Grip drag blanks these but keeps their
    /// offsets so commit/cancel can restore the original submission order.
    vacant: FxHashMap<Handle, Slab>,
    /// Tombstoned instances (blanked, not reclaimed) — past half the tail a patch
    /// bails so the caller compacts with a full rebuild.
    tombstoned: u32,
    /// Identity of this arena's layout for its levels of detail: a level
    /// built from it is installed here only.
    lod_id: u64,
    /// Patches applied since the arena was built: a level built before the
    /// last one may no longer stand for every slab.
    patch_gen: u64,
    /// Levels of detail: the slabs' instances thinned to a zoom step, drawn
    /// with this arena's constants.
    levels: Vec<super::wire_lod::WireLevel>,
    /// A level was put out to make room since the last `shed_levels`: slots
    /// that still hold it forget it.
    levels_evicted: bool,
    /// Whether this arena's wires are 3D mesh/solid edges (`is_3d_mesh_edge` on
    /// the draw batch): the draw loop hides them in clean-shaded modes and draws
    /// them black in filled-with-edges modes. The regular and mesh-edge subsets
    /// of the resident set each get their own arena so both patch incrementally.
    mesh_edge: bool,
    /// Conservative submission-order sensitivity of current arena content.
    order_sensitive: bool,
}

fn handle_of(w: &WireModel) -> Option<Handle> {
    crate::scene::Scene::handle_from_wire_name(&w.name)
}

/// Classification of a wire model for rendering pipelines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireKind {
    Invisible,
    Block,
    Circle,
    Ellipse,
    Regular,
    MeshEdge,
    Empty,
}

/// Fast, branch-predicted classification of a wire model.
///
/// Bypasses analytical circle/ellipse extraction for the 95%+ of wires that have
/// no tangent geometry or multiple tangent primitives, reducing overhead to ~2 ns.
#[inline]
pub fn classify_wire(wire: &WireModel) -> WireKind {
    if !wire.display_visible {
        return WireKind::Invisible;
    }
    if wire.render_instance.is_some() || wire.stub().is_some() {
        return WireKind::Block;
    }
    if !wire.tangent_geoms.is_empty()
        && wire.fill_tris.is_empty()
        && !wire.fill_is_3d
        && wire.text_verts.is_empty()
    {
        if super::circle_gpu::can_extract_circle_instances(wire) {
            return WireKind::Circle;
        }
        if super::ellipse_gpu::can_extract_ellipse_instances(wire) {
            return WireKind::Ellipse;
        }
    }
    if !wire.points.is_empty() {
        if wire.fill_is_3d {
            WireKind::MeshEdge
        } else {
            WireKind::Regular
        }
    } else {
        WireKind::Empty
    }
}

/// Handles behind the retained analytical uploads. Held as the per-run sets
/// the partition built them in: merging or copying one enormous set cost more
/// than the few membership questions that are ever asked of it.
#[derive(Clone, Default)]
pub struct ContributorSet {
    parts: Vec<std::sync::Arc<rustc_hash::FxHashSet<Handle>>>,
}

impl ContributorSet {
    fn single(set: rustc_hash::FxHashSet<Handle>) -> Self {
        Self {
            parts: vec![std::sync::Arc::new(set)],
        }
    }

    pub fn contains(&self, handle: &Handle) -> bool {
        self.parts.iter().any(|part| part.contains(handle))
    }

    /// Entries across the runs; a handle seen in two runs counts twice.
    pub fn len(&self) -> usize {
        self.parts.iter().map(|part| part.len()).sum()
    }
}

/// Result of a single-pass partitioning of viewport wires.
pub struct PartitionedWires<'a> {
    pub regular: Vec<&'a WireModel>,
    pub mesh: Vec<&'a WireModel>,
    pub instanced: Vec<super::wire_gpu::BlockRef<'a>>,
    pub circle_instances: Vec<super::circle_gpu::CircleInstance>,
    pub ellipse_instances: Vec<super::ellipse_gpu::EllipseInstance>,
    /// The reference each circle and ellipse instance came from, index for
    /// index (`Handle::NULL` for a wire that carries no handle).
    pub circle_owners: Vec<Handle>,
    pub ellipse_owners: Vec<Handle>,
    /// Handles that contributed to the retained analytical uploads.
    pub contributors: ContributorSet,
}

/// Whether this wire contributes to an upload retained across arena patches.
pub fn feeds_analytical_uploads(wire: &WireModel) -> bool {
    matches!(
        classify_wire(wire),
        WireKind::Block | WireKind::Circle | WireKind::Ellipse
    )
}

/// Single-pass classification and extraction of all viewport wire categories.
///
/// Traverses the wire slice exactly once, eliminating redundant passes and duplicate
/// analytical extractions across split_wires, upload_block_wires, upload_circles,
/// and upload_ellipses.
pub fn partition_wires<'a>(
    wires: &'a [WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> PartitionedWires<'a> {
    // Wires are independent, so partition fixed runs of them in parallel and
    // join the results in order, which keeps every list in submission order.
    #[cfg(not(target_arch = "wasm32"))]
    {
        use rayon::prelude::*;
        const RUN: usize = 8192;
        let mut parts = wires
            .par_chunks(RUN)
            .map(|run| partition_run(run, depth_map))
            .collect::<Vec<_>>()
            .into_iter();
        let Some(mut merged) = parts.next() else {
            return partition_run(wires, depth_map);
        };
        for part in parts {
            merged.regular.extend(part.regular);
            merged.mesh.extend(part.mesh);
            merged.instanced.extend(part.instanced);
            merged.circle_instances.extend(part.circle_instances);
            merged.ellipse_instances.extend(part.ellipse_instances);
            merged.circle_owners.extend(part.circle_owners);
            merged.ellipse_owners.extend(part.ellipse_owners);
            merged.contributors.parts.extend(part.contributors.parts);
        }
        merged
    }
    #[cfg(target_arch = "wasm32")]
    partition_run(wires, depth_map)
}

pub fn partition_run<'a>(
    wires: &'a [WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> PartitionedWires<'a> {
    let cap = wires.len();
    let mut regular = Vec::with_capacity(cap);
    let mut mesh = Vec::new();
    let mut instanced = Vec::new();
    let mut circle_instances = Vec::with_capacity(cap);
    let mut ellipse_instances = Vec::new();
    let mut circle_owners: Vec<Handle> = Vec::new();
    let mut ellipse_owners: Vec<Handle> = Vec::new();
    let mut contributors: rustc_hash::FxHashSet<Handle> = rustc_hash::FxHashSet::default();
    contributors.reserve(cap.min(1024));

    for wire in wires {
        if !wire.display_visible {
            continue;
        }
        if wire.render_instance.is_some() || wire.stub().is_some() {
            if let Some(handle) = handle_of(wire) {
                contributors.insert(handle);
            }
            super::wire_gpu::push_block_refs(wire, &mut instanced);
            super::wire_gpu::push_stub_analytical_instances(
                wire, depth_map, &mut circle_instances, &mut ellipse_instances,
            );
            let owner = handle_of(wire).unwrap_or(Handle::NULL);
            circle_owners.resize(circle_instances.len(), owner);
            ellipse_owners.resize(ellipse_instances.len(), owner);
            continue;
        }
        // Resolve draw depth only for wires eligible for analytical extraction.
        if !wire.tangent_geoms.is_empty()
            && wire.fill_tris.is_empty()
            && !wire.fill_is_3d
            && wire.text_verts.is_empty()
        {
            let depth = super::wire_gpu::wire_draw_depth(wire, depth_map);
            if super::circle_gpu::extract_circle_instances_into(wire, depth, &mut circle_instances)
            {
                circle_owners.resize(
                    circle_instances.len(),
                    handle_of(wire).unwrap_or(Handle::NULL),
                );
                if let Some(handle) = handle_of(wire) {
                    contributors.insert(handle);
                }
                continue;
            }
            if super::ellipse_gpu::extract_ellipse_instances_into(
                wire,
                depth,
                &mut ellipse_instances,
            ) {
                ellipse_owners.resize(
                    ellipse_instances.len(),
                    handle_of(wire).unwrap_or(Handle::NULL),
                );
                if let Some(handle) = handle_of(wire) {
                    contributors.insert(handle);
                }
                continue;
            }
        }
        if !wire.points.is_empty() {
            if wire.fill_is_3d {
                mesh.push(wire);
            } else {
                regular.push(wire);
            }
        }
    }

    PartitionedWires {
        regular,
        mesh,
        instanced,
        circle_instances,
        ellipse_instances,
        circle_owners,
        ellipse_owners,
        contributors: ContributorSet::single(contributors),
    }
}

/// Use the same regular/mesh partition for full uploads and changed runs.
/// Instanced blocks are uploaded separately by `BlockWireGpu`.
pub fn split_wires(wires: &[WireModel]) -> (Vec<&WireModel>, Vec<&WireModel>) {
    let mut regular = Vec::new();
    let mut mesh = Vec::new();
    for wire in wires {
        match classify_wire(wire) {
            WireKind::Regular => regular.push(wire),
            WireKind::MeshEdge => mesh.push(wire),
            _ => {}
        }
    }
    (regular, mesh)
}

/// True when appending a new entity at the tail could change the image, so the
/// arena must fall back to a full rebuild instead of relocating a slab. Two
/// cases where draw order (not the z-bias) decides the winning pixel:
///   * transparency — alpha blends in submission order;
///   * a wire with NO draw-order depth — 3D solids (Solid3D / Region / Body /
///     Surface) are excluded from `draw_depth_map`, so their fallback edge wires
///     get draw_depth 0.0. Two coincident opaque such wires share a z-bias and
///     resolve by submission order, which a tail relocation would flip.
fn order_sensitive(wires: &[&WireModel], depth_map: &crate::scene::slot_table::DrawDepthMap) -> bool {
    wires.iter().any(|w| {
        w.color[3] < 0.999 || handle_of(w).is_none_or(|h| !depth_map.contains_key(&h.value()))
    })
}

/// handle → wire-slot index for the selection / text-highlight overlays, built
/// from the resident Vec (independent of the arena's slab layout).
pub fn build_handle_index(wires: &[WireModel]) -> std::sync::Arc<FxHashMap<u64, Vec<u32>>> {
    let mut index: FxHashMap<u64, Vec<u32>> = FxHashMap::default();
    index.reserve(wires.len().min(4096));
    for (idx, w) in wires.iter().enumerate() {
        if let Some(h) = crate::scene::pipeline::wire_gpu::fast_parse_u64(&w.name) {
            index.entry(h).or_default().push(idx as u32);
        }
    }
    std::sync::Arc::new(index)
}

/// Apply the resident Vec's exact splice operations to the selection/text
/// handle index. Avoids reparsing every wire name after a one-entity patch.
pub fn patch_handle_index(
    index: &mut std::sync::Arc<FxHashMap<u64, Vec<u32>>>,
    edits: &[crate::scene::WireIndexEdit],
) {
    let index = std::sync::Arc::make_mut(index);
    // Past the last slot in use. Runs are added at the end, where no slot has
    // to move: looking for one in the whole index for each of thousands of
    // added objects took longer than uploading them.
    let mut end = if edits.iter().any(|edit| edit.new_len != edit.old_len) {
        index.values().flatten().max().map_or(0, |slot| *slot as usize + 1)
    } else {
        0
    };
    for edit in edits {
        index.remove(&edit.handle.value());
        let old_end = edit.start + edit.old_len;
        let delta = edit.new_len as isize - edit.old_len as isize;
        if delta != 0 && end > old_end {
            end = (end as isize + delta) as usize;
            for slots in index.values_mut() {
                for slot in slots {
                    if *slot as usize >= old_end {
                        *slot = (*slot as isize + delta) as u32;
                    }
                }
            }
        }
        if edit.visible && edit.new_len != 0 {
            index.insert(
                edit.handle.value(),
                (edit.start..edit.start + edit.new_len)
                    .map(|slot| slot as u32)
                    .collect(),
            );
            end = end.max(edit.start + edit.new_len);
        }
    }
}

/// How many keys the top of the handle range keeps for runs of wires with no
/// entity handle (`is_fixed_run_key`).
const FIXED_RUN_KEYS: u64 = 1 << 32;

/// Whether `key` stands for a run of wires with no entity handle, such as
/// the printable-area guide of a sheet. No change list names such a
/// key, so a patch never touches its slab; a full build makes it again.
fn is_fixed_run_key(key: Handle) -> bool {
    key.value() > u64::MAX - FIXED_RUN_KEYS
}

/// Group `wires` (draw-order sorted, entity-contiguous) into per-handle ranges.
///
/// A run of wires with no entity handle in their name gets a key of its own
/// from the top of the handle range, so one marker wire does not keep the
/// whole set off the arena. `None` only when an entity handle is in that key
/// range too (the caller keeps the batched path).
fn handle_ranges(wires: &[&WireModel]) -> Option<Vec<(Handle, usize, usize)>> {
    let mut out: Vec<(Handle, usize, usize)> = Vec::new();
    let mut fixed_runs = 0u64;
    let mut handle_in_key_range = false;
    let mut i = 0;
    while i < wires.len() {
        let handle = handle_of(wires[i]);
        let mut j = i + 1;
        while j < wires.len() && handle_of(wires[j]) == handle {
            j += 1;
        }
        let key = match handle {
            Some(handle) => {
                handle_in_key_range |= is_fixed_run_key(handle);
                handle
            }
            None => {
                if fixed_runs >= FIXED_RUN_KEYS {
                    return None;
                }
                let key = Handle::new(u64::MAX - fixed_runs);
                fixed_runs += 1;
                key
            }
        };
        out.push((key, i, j));
        i = j;
    }
    if fixed_runs > 0 && handle_in_key_range {
        return None;
    }
    Some(out)
}

/// World bounds the arena keeps with each entity's slab: the XY footprint, and
/// the Z extent that lets the camera test box it in three dimensions. Without
/// Z a tilted or perspective view could only project the footprint.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunBounds {
    pub(crate) aabb: [f32; 4],
    pub(crate) z: [f32; 2],
}

/// The projection used for both full scans and visibility checks on edited slabs.
#[derive(Clone, Copy, PartialEq)]
pub struct WireCullView {
    projection: glam::Mat4,
    eye: glam::DVec3,
    width: u32,
    height: u32,
    ignores_depth: bool,
}

impl WireCullView {
    pub fn new(projection: glam::Mat4, eye: glam::DVec3, width: u32, height: u32) -> Self {
        Self {
            projection,
            eye,
            width,
            height,
            ignores_depth: super::parallel_view_ignores_depth(projection),
        }
    }

    pub(crate) fn offscreen(&self, bounds: RunBounds) -> bool {
        let [x0, y0, x1, y1] = bounds.aabb.map(f64::from);
        let [z0, z1] = bounds.z.map(f64::from);
        super::box_offscreen(
            [x0, y0, z0, x1, y1, z1],
            self.ignores_depth,
            self.projection,
            self.eye,
            self.width,
            self.height,
        )
    }

    /// Whether every box inside `bounds` is kept on screen (see
    /// [`super::box_onscreen`]).
    pub(crate) fn onscreen(&self, bounds: RunBounds) -> bool {
        let [x0, y0, x1, y1] = bounds.aabb.map(f64::from);
        let [z0, z1] = bounds.z.map(f64::from);
        super::box_onscreen(
            [x0, y0, z0, x1, y1, z1],
            self.ignores_depth,
            self.projection,
            self.eye,
            self.width,
            self.height,
        )
    }

    fn check_patch(reuse: &mut Option<Self>, slab: &Slab, bounds: RunBounds) {
        if slab.inst_len != 0
            && reuse.is_some_and(|view| view.offscreen(slab.bounds) != view.offscreen(bounds))
        {
            *reuse = None;
        }
    }
}

/// Bench hook: the bounds the arena stores with each entity's slab.
#[doc(hidden)]
pub fn wire_run_bounds(wires: &[&WireModel]) -> ([f32; 4], [f32; 2]) {
    let bounds = run_bounds(wires);
    (bounds.aabb, bounds.z)
}

fn run_bounds(wires: &[&WireModel]) -> RunBounds {
    let aabb = run_aabb(wires);
    if !aabb.iter().all(|v| v.is_finite()) {
        // Unbounded XY keeps every view, so no depth extent is needed.
        return RunBounds {
            aabb,
            z: [0.0, 0.0],
        };
    }
    let mut z0 = f32::INFINITY;
    let mut z1 = f32::NEG_INFINITY;
    let mut pad = 0.0f32;
    for wire in wires {
        // A wide band is extruded off its centreline in world space, which
        // reaches in Z on a non-horizontal segment; `run_aabb` pads XY the
        // same way.
        pad = pad.max((wire.world_width * 0.5).max(0.0));
        for point in &wire.points {
            if point[2].is_finite() {
                z0 = z0.min(point[2]);
                z1 = z1.max(point[2]);
            }
        }
    }
    RunBounds {
        aabb,
        z: if z0 <= z1 {
            [z0 - pad, z1 + pad]
        } else {
            [0.0, 0.0]
        },
    }
}

fn run_aabb(wires: &[&WireModel]) -> [f32; 4] {
    let mut out = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for wire in wires {
        let [x0, y0, x1, y1] = wire.aabb;
        if !x0.is_finite()
            || !y0.is_finite()
            || !x1.is_finite()
            || !y1.is_finite()
            || x0 > x1
            || y0 > y1
        {
            return WireModel::UNBOUNDED_AABB;
        }
        // The f32 box is rounded to the nearest float: at survey coordinates
        // (Y ≈ 4e6, a step of 0.25) a horizontal line's box can land off a
        // zoomed-in view that the line crosses (#4561). Widen it by a few
        // steps so rounding never culls what the f64 geometry draws.
        let slack = x0.abs().max(x1.abs()).max(y0.abs()).max(y1.abs()) * (2.0 * f32::EPSILON);
        let pad = (wire.world_width * 0.5).max(0.0) + slack;
        out[0] = out[0].min(x0 - pad);
        out[1] = out[1].min(y0 - pad);
        out[2] = out[2].max(x1 + pad);
        out[3] = out[3].max(y1 + pad);
    }
    if out[0].is_finite() {
        out
    } else {
        WireModel::UNBOUNDED_AABB
    }
}

impl WireArena {
    /// A copy of this arena with buffers of its own, copied on the GPU: the
    /// base a related content (the model at another viewport scale) patches
    /// forward instead of packing and uploading every wire again.
    fn duplicate(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
    ) -> Option<Self> {
        let usages = |buf: &wgpu::Buffer| buf.usage().contains(wgpu::BufferUsages::COPY_SRC);
        if !usages(&self.inst_buf) || !usages(&self.const_buf) {
            return None;
        }
        let copy_of = |buf: &wgpu::Buffer, label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: buf.size(),
                usage: buf.usage(),
                mapped_at_creation: false,
            })
        };
        let inst_buf = copy_of(&self.inst_buf, "wire_arena.ibuf");
        let const_buf = copy_of(&self.const_buf, "wire_arena.cbuf");
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("wire_arena.duplicate"),
        });
        encoder.copy_buffer_to_buffer(&self.inst_buf, 0, &inst_buf, 0, self.inst_buf.size());
        encoder.copy_buffer_to_buffer(&self.const_buf, 0, &const_buf, 0, self.const_buf.size());
        queue.submit([encoder.finish()]);
        Some(Self {
            inst_buf,
            inst_cap: self.inst_cap,
            inst_tail: self.inst_tail,
            const_bind_group: make_const_bg(device, const_bgl, &const_buf),
            const_buf,
            const_cap: self.const_cap,
            const_tail: self.const_tail,
            consts_cpu: self.consts_cpu.clone(),
            slabs: self.slabs.clone(),
            cull_index: std::sync::OnceLock::new(),
            vacant: self.vacant.clone(),
            tombstoned: self.tombstoned,
            // A copy draws its own levels once they are built for it.
            lod_id: super::wire_lod::next_id(),
            patch_gen: 0,
            levels: Vec::new(),
            levels_evicted: false,
            mesh_edge: self.mesh_edge,
            order_sensitive: self.order_sensitive,
        })
    }
}

fn make_const_bg(
    device: &wgpu::Device,
    bgl: &wgpu::BindGroupLayout,
    buf: &wgpu::Buffer,
) -> std::sync::Arc<wgpu::BindGroup> {
    std::sync::Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wire_arena.const.bg"),
        layout: bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    }))
}

fn alloc_const_initialized(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cap: u64,
    data: &[WireConst],
) -> wgpu::Buffer {
    super::gpu_upload::alloc_with_prefix(
        device,
        queue,
        "wire_arena.cbuf",
        cap * std::mem::size_of::<WireConst>() as u64,
        data,
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    )
}

fn blank_const() -> WireConst {
    let mut blank = <WireConst as bytemuck::Zeroable>::zeroed();
    // Negative pattern length is reserved for arena tombstones. A zero-length
    // segment still expands to a half-pixel when LWDISPLAY is off, so geometry
    // alone cannot make a tombstone invisible.
    blank.pattern_length = -1.0;
    blank
}

/// A single XREF can account for hundreds of thousands of wires. Split the
/// packing work, keeping one GPU slab (and one visibility flag per wire).
const WIRES_PER_CHUNK: usize = 2048;

/// Position-independent id of an emitted chunk: its instances with chunk-local
/// wire ids, then its consts with the visibility flag cleared.
fn chunk_content(insts: &[WireInstance], const_off: u32, csts: &[WireConst]) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for inst in insts {
        let mut local = *inst;
        local.wire_id -= const_off;
        hasher.write(bytemuck::bytes_of(&local));
    }
    for cst in csts {
        let mut shown = *cst;
        shown.hidden = 0.0;
        hasher.write(bytemuck::bytes_of(&shown));
    }
    hasher.finish()
}

/// Position-independent id of a slab's instances alone (slab-local wire
/// ids): what a level of detail is built from.
pub(super) fn slab_geometry<'a>(
    insts: impl IntoIterator<Item = &'a WireInstance>,
    const_off: u32,
) -> u64 {
    use std::hash::Hasher;
    let mut hasher = rustc_hash::FxHasher::default();
    for inst in insts {
        let mut local = *inst;
        local.wire_id -= const_off;
        hasher.write(bytemuck::bytes_of(&local));
    }
    hasher.finish()
}

/// Ordered, independent of GPU offsets and of the number of worker threads.
/// Include segment counts because some wires contain breaks or no segments.
fn slab_content(mut parts: impl ExactSizeIterator<Item = (usize, u64)>) -> u64 {
    use std::hash::Hasher;
    if parts.len() == 1 {
        return parts.next().unwrap().1;
    }
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (count, content) in parts {
        hasher.write_usize(count);
        hasher.write_u64(content);
    }
    hasher.finish()
}

/// Builds and patches use identical chunk boundaries and local wire IDs.
/// Append directly to the destination to avoid a temporary Vec per wire.
fn append_chunk(
    wires: &[&WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    mesh_edge: bool,
    first_id: u32,
    instances: &mut Vec<WireInstance>,
    consts: &mut Vec<WireConst>,
) -> (usize, u64) {
    let start = instances.len();
    let base = consts.len();
    for (local, &wire) in wires.iter().enumerate() {
        // Mesh outline edges must not take the draw-order bias.
        let depth = if mesh_edge {
            0.0
        } else {
            wire_draw_depth(wire, depth_map)
        };
        consts.push(append_wire_native(
            instances,
            wire,
            first_id + local as u32,
            wire.color,
            depth,
        ));
    }
    let emitted = &instances[start..];
    (
        emitted.len(),
        chunk_content(emitted, first_id, &consts[base..]),
    )
}

/// Merge const index ranges whose gap is small enough that one write beats two.
fn merge_const_ranges(mut ranges: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    const GAP: u32 = 256;
    ranges.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 + GAP => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// A tombstoned instance. Const slot 0 carries the shader discard sentinel.
fn blank_instance() -> WireInstance {
    WireInstance {
        pos_a: [0.0; 3],
        pos_a_low: [0.0; 3],
        pos_b: [0.0; 3],
        pos_b_low: [0.0; 3],
        distance_a: 0.0,
        distance_b: 0.0,
        wire_id: 0,
        taper_ratio: [0; 2],
    }
}

impl WireArena {
    /// Build a fresh arena from the full resident set, or `None` if it isn't a
    /// single scissor-free batch (caller keeps the batched path). Wires with
    /// no entity handle get fixed slabs of their own (`handle_ranges`).
    pub fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: &wgpu::BindGroupLayout,
        mesh_edge: bool,
    ) -> Option<Self> {
        Self::build_reusing(device, queue, wires, depth_map, const_bgl, mesh_edge, None)
    }

    pub(in crate::scene) fn build_reusing(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: &wgpu::BindGroupLayout,
        mesh_edge: bool,
        previous: Option<Self>,
    ) -> Option<Self> {
        let instance_limit = super::gpu_budget::max_arena_elements::<WireInstance>(device) as u64;
        let constant_limit =
            super::gpu_budget::max_arena_storage_elements::<WireConst>(device) as u64;
        let ranges = handle_ranges(wires)?;
        let perf = crate::perf::enabled();
        let total_started = iced::time::Instant::now();

        // Reject an oversized batch before parallel emission allocates hundreds
        // of megabytes. `points.len() - 1` is an upper bound because NaN-break
        // segments are skipped by append_wire_native.
        let max_instances: usize = wires.iter().map(|w| w.points.len().saturating_sub(1)).sum();
        if max_instances as u64 > instance_limit || wires.len() as u64 + 1 > constant_limit {
            return None;
        }

        struct BuildPlan {
            handle: Handle,
            start: usize,
            end: usize,
            full_run_end: Option<usize>,
            const_off: u32,
            base_depth: f32,
        }
        struct PackedChunk {
            handle: Handle,
            const_off: u32,
            base_depth: f32,
            bounds: Option<RunBounds>,
            content: u64,
            geometry: u64,
            instances: Vec<WireInstance>,
            consts: Vec<WireConst>,
        }

        // Assign global const slots serially so parallel workers can emit final
        // wire_id values directly. Indexed parallel collect preserves handle and
        // wire submission order.
        let mut next_const = 1u32;
        let slab_count = ranges.len();
        let mut plans = Vec::with_capacity(slab_count);
        for (handle, start, end) in ranges {
            let base_depth = if mesh_edge {
                0.0
            } else {
                depth_map.get(&handle.value()).map_or(0.0, |d| d[0])
            };
            for first in (start..end).step_by(WIRES_PER_CHUNK) {
                let last = (first + WIRES_PER_CHUNK).min(end);
                plans.push(BuildPlan {
                    handle,
                    start: first,
                    end: last,
                    // Bounds (including width padding) apply to the entire handle.
                    full_run_end: (first == start).then_some(end),
                    const_off: next_const,
                    base_depth,
                });
                next_const += (last - first) as u32;
            }
        }

        let pack_started = iced::time::Instant::now();
        use crate::par::prelude::*;
        let packed: Vec<PackedChunk> = plans
            .par_iter()
            .map(|plan| {
                let run = &wires[plan.start..plan.end];
                let capacity: usize = run.iter().map(|w| w.points.len().saturating_sub(1)).sum();
                let mut instances: Vec<WireInstance> = Vec::with_capacity(capacity);
                let mut consts: Vec<WireConst> = Vec::with_capacity(run.len());
                let (_, content) = append_chunk(
                    run,
                    depth_map,
                    mesh_edge,
                    plan.const_off,
                    &mut instances,
                    &mut consts,
                );
                PackedChunk {
                    handle: plan.handle,
                    const_off: plan.const_off,
                    base_depth: plan.base_depth,
                    bounds: plan
                        .full_run_end
                        .map(|end| run_bounds(&wires[plan.start..end])),
                    content,
                    geometry: if plan.full_run_end == Some(plan.end) && super::wire_lod::enabled() {
                        slab_geometry(&instances, plan.const_off)
                    } else {
                        0
                    },
                    instances,
                    consts,
                }
            })
            .collect();
        let pack_ms = pack_started.elapsed().as_secs_f64() * 1000.0;

        let inst_count: usize = packed.iter().map(|slab| slab.instances.len()).sum();
        let const_count: usize = 1 + packed.iter().map(|slab| slab.consts.len()).sum::<usize>();
        if inst_count as u64 > instance_limit || const_count as u64 > constant_limit {
            return None;
        }

        let inst_tail = inst_count as u32;
        let const_tail = const_count as u32;
        let inst_size = std::mem::size_of::<WireInstance>() as u64;
        let inst_cap = ((inst_tail as u64 * HEADROOM_NUM / HEADROOM_DEN)
            .max(MIN_INST_CAP)
            .min(instance_limit)) as u32;
        let const_cap = ((const_tail as u64 * HEADROOM_NUM / HEADROOM_DEN)
            .max(MIN_CONST_CAP)
            .min(constant_limit)) as u32;
        let upload_started = iced::time::Instant::now();
        let slab_for = |parts: &[PackedChunk], inst_off| {
            let first = &parts[0];
            let last = &parts[parts.len() - 1];
            Slab {
                inst_off,
                inst_len: parts.iter().map(|p| p.instances.len() as u32).sum(),
                const_off: first.const_off,
                const_len: last.const_off + last.consts.len() as u32 - first.const_off,
                bounds: first.bounds.expect("first chunk has the handle bounds"),
                base_depth: first.base_depth,
                content: slab_content(parts.iter().map(|p| (p.instances.len(), p.content))),
                // The detail worker fingerprints one contiguous run. Compute
                // the same geometry ID across chunk boundaries, including
                // chunks where a wire emitted no instances.
                geometry: if parts.len() == 1 {
                    first.geometry
                } else if super::wire_lod::enabled() {
                    slab_geometry(parts.iter().flat_map(|p| &p.instances), first.const_off)
                } else {
                    0
                },
            }
        };

        // A regional Model rebuild can remove point markers or block instances
        // without changing any of the regular segments. Compare each buffer
        // independently, using the existing CPU mirror and packed chunks.
        if let Some(mut old) = previous {
            let mut offset = 0;
            if old.mesh_edge == mesh_edge
                && old.inst_tail == inst_tail
                && old.const_tail == const_tail
                && old.inst_cap == inst_cap
                && old.const_cap == const_cap
                && old.tombstoned == 0
                && old.vacant.is_empty()
                && old.slabs.len() == slab_count
                && old.consts_cpu.len() == const_count
                && packed.chunk_by(|a, b| a.handle == b.handle).all(|parts| {
                    let Some(prev) = old.slabs.get_mut(&parts[0].handle) else {
                        return false;
                    };
                    let next = slab_for(parts, offset);
                    // The content ID is slab-local. Verify the absolute ranges too.
                    if prev.inst_off != next.inst_off
                        || prev.inst_len != next.inst_len
                        || prev.const_off != next.const_off
                        || prev.const_len != next.const_len
                        || prev.content != next.content
                        || prev.geometry != next.geometry
                    {
                        return false;
                    }
                    // Refresh bounds even if GPU data matches. On a later
                    // mismatch the entire candidate is dropped.
                    offset += next.inst_len;
                    *prev = next;
                    true
                })
                && packed.iter().all(|part| {
                    // In-place patches deliberately omit visibility from the
                    // content ID. Compare the actual constants including hidden.
                    let start = part.const_off as usize;
                    let current = &old.consts_cpu[start..start + part.consts.len()];
                    bytemuck::cast_slice::<_, u8>(current)
                        == bytemuck::cast_slice::<_, u8>(&part.consts)
                })
            {
                if perf {
                    crate::perf_record!(
                        "[perf] arena-build-detail total={:.1}ms pack={:.1} mapped-upload=0.0 handles={} wires={} instances={} instance-bytes={} consts={} reused=true",
                        total_started.elapsed().as_secs_f64() * 1000.0, pack_ms,
                        old.slabs.len(), wires.len(), inst_tail, inst_tail as usize * inst_size as usize, const_tail,
                    );
                }
                old.cull_index = std::sync::OnceLock::new();
                old.order_sensitive = order_sensitive(wires, depth_map);
                return Some(old);
            }
        }

        let inst_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("wire_arena.ibuf"),
            size: u64::from(inst_cap) * inst_size,
            // COPY_SRC: another viewport's arena of a related content is
            // copied from this one (`duplicate`).
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        // Copy each packed chunk straight to staging, avoiding another complete
        // copy of the CPU instance array before the queue can consume it.
        let mut staging = match wgpu::BufferSize::new(u64::from(inst_tail) * inst_size) {
            Some(size) => Some(queue.write_buffer_with(&inst_buf, 0, size)?),
            None => None,
        };
        // Chunks land back to back: split the staging view at each one and copy
        // them in parallel (~70 MB on a large drawing, ~40 ms on one core).
        if let Some(staging) = staging.as_mut() {
            let mut view = staging.slice(..);
            let len = view.len();
            // The address as an integer: `WriteOnly<[u8]>` is not `Send`.
            let base = view.as_raw_element_ptr().as_ptr() as usize;
            let mut jobs: Vec<(usize, &[WireInstance])> = Vec::with_capacity(packed.len());
            let mut offset = 0usize;
            for chunk in &packed {
                jobs.push((offset, &chunk.instances));
                offset += chunk.instances.len() * inst_size as usize;
            }
            assert!(offset <= len);
            jobs.into_par_iter().for_each(|(offset, src)| {
                let bytes: &[u8] = bytemuck::cast_slice(src);
                // SAFETY: every job writes its own range of the mapping,
                // `offset..offset + bytes.len()`, and the ranges are back to
                // back inside `len` (asserted above); `view` stays borrowed
                // until all of them have finished.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        bytes.as_ptr(),
                        (base + offset) as *mut u8,
                        bytes.len(),
                    );
                }
            });
            drop(view);
        }

        // const slot 0 = blank tombstone target.
        let mut consts_cpu: Vec<WireConst> = Vec::with_capacity(const_count);
        consts_cpu.push(blank_const());
        let mut slabs: FxHashMap<Handle, Slab> =
            FxHashMap::with_capacity_and_hasher(slab_count, Default::default());
        let mut inst_off = 0u32;
        for parts in packed.chunk_by(|a, b| a.handle == b.handle) {
            let slab = slab_for(parts, inst_off);
            for part in parts {
                debug_assert_eq!(part.const_off as usize, consts_cpu.len());
                consts_cpu.extend_from_slice(&part.consts);
            }
            inst_off += slab.inst_len;
            slabs.insert(parts[0].handle, slab);
        }
        debug_assert_eq!(inst_off, inst_tail);
        drop(packed);
        drop(staging);
        let const_buf = alloc_const_initialized(device, queue, const_cap as u64, &consts_cpu);
        let upload_ms = upload_started.elapsed().as_secs_f64() * 1000.0;
        let const_bind_group = make_const_bg(device, const_bgl, &const_buf);
        if perf {
            crate::perf_record!(
                "[perf] arena-build-detail total={:.1}ms pack={:.1} mapped-upload={:.1} handles={} wires={} instances={} instance-bytes={} consts={}",
                total_started.elapsed().as_secs_f64() * 1000.0,
                pack_ms,
                upload_ms,
                slabs.len(),
                wires.len(),
                inst_tail,
                inst_tail as usize * std::mem::size_of::<WireInstance>(),
                const_tail,
            );
        }

        Some(Self {
            inst_buf,
            inst_cap,
            inst_tail,
            const_buf,
            const_bind_group,
            const_cap,
            const_tail,
            consts_cpu,
            slabs,
            cull_index: std::sync::OnceLock::new(),
            vacant: FxHashMap::default(),
            tombstoned: 0,
            lod_id: super::wire_lod::next_id(),
            patch_gen: 0,
            levels: Vec::new(),
            levels_evicted: false,
            mesh_edge,
            order_sensitive: order_sensitive(wires, depth_map),
        })
    }

    /// Hold back the instances written at `off`: they reach the buffer at the
    /// end of the patch, joined with the ones beside them.
    fn write_insts(writes: &mut WriteBatch, off: u32, data: &[WireInstance]) {
        let sz = std::mem::size_of::<WireInstance>() as u64;
        writes.push(off as u64 * sz, bytemuck::cast_slice(data));
    }

    /// Apply the changed handles in place; returns false (⇒ full rebuild) when the
    /// arena can't absorb the change: not eligible, a transparent append, a
    /// capacity overflow, or too much tombstone waste.
    pub fn patch(
        &mut self,
        queue: &wgpu::Queue,
        changes: &[(Handle, ChangeKind)],
        runs: &FxHashMap<Handle, Vec<&WireModel>>,
        new_handles_are_suffix: bool,
        preserve_hidden: bool,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        reuse_cull: &mut Option<WireCullView>,
    ) -> bool {
        // Any slab may move, appear or go: the cull regroups them next time,
        // and each level finds again which slabs it still stands for.
        self.cull_index = std::sync::OnceLock::new();
        for level in &mut self.levels {
            level.forget_cull();
        }
        // Prepare and validate every visible run before mutating either GPU
        // buffer. Growing/shrinking a Modified slab used to tombstone the old
        // range and append a new one. Repeated live-polyline updates could then
        // leave the arena half-patched when a later guard requested a rebuild,
        // producing alternating old/new submissions. The terminal slab can
        // grow/shrink without relocation (the common live-polyline case);
        // other shape changes take the clean full-arena fallback while the
        // scene itself still re-tessellates only the named entity.
        let mut prepared: FxHashMap<Handle, PreparedPatchRun> = FxHashMap::default();
        for &(h, kind) in changes {
            let run = runs.get(&h).map(Vec::as_slice).unwrap_or(&[]);
            if matches!(kind, ChangeKind::Removed) || run.is_empty() {
                continue;
            }

            let mut insts: Vec<WireInstance> = Vec::new();
            let mut csts = Vec::with_capacity(run.len());
            let content = slab_content(run.chunks(WIRES_PER_CHUNK).map(|part| {
                append_chunk(
                    part,
                    depth_map,
                    self.mesh_edge,
                    csts.len() as u32,
                    &mut insts,
                    &mut csts,
                )
            }));
            let geometry = if self.levels.is_empty() && !super::wire_lod::enabled() {
                0
            } else {
                slab_geometry(&insts, 0)
            };
            prepared.insert(
                h,
                PreparedPatchRun {
                    insts,
                    csts,
                    content,
                    geometry,
                    base_depth: if self.mesh_edge {
                        0.0
                    } else {
                        depth_map.get(&h.value()).map_or(0.0, |d| d[0])
                    },
                    bounds: run_bounds(run),
                    order_sensitive: order_sensitive(run, depth_map),
                },
            );
        }

        // Every run that cannot be written where it is goes to the tail: a new
        // object, or one whose segment count changed (a reshaped polyline, a
        // block drawn with members left out). Both are checked here, before
        // either buffer changes, so the loop below cannot stop half way: a
        // run is moved only where nothing resolves overlap by submission
        // order, and only while the tail holds them all. Refusing every
        // reshaped run rebuilt the whole arena (~150 ms on a large drawing).
        {
            let sensitive = self.mesh_edge
                || self.order_sensitive
                || prepared.values().any(|run| run.order_sensitive);
            let (mut inst_need, mut const_need) = (0u32, 0u32);
            for (h, run) in &prepared {
                let (inst_len, const_len) = (run.insts.len() as u32, run.csts.len() as u32);
                let same = |slab: &Slab| slab.inst_len == inst_len && slab.const_len == const_len;
                let in_place = self.slabs.get(h).is_some_and(same);
                let revived = !self.slabs.contains_key(h) && self.vacant.get(h).is_some_and(same);
                let resized = self.slabs.get(h).is_some_and(|slab| {
                    can_resize_terminal_slab(
                        slab,
                        self.inst_tail,
                        self.const_tail,
                        self.inst_cap,
                        self.const_cap,
                        inst_len,
                        const_len,
                        changes.len(),
                    )
                });
                if in_place || revived || resized {
                    continue;
                }
                let is_new = !self.slabs.contains_key(h);
                if sensitive && !(is_new && new_handles_are_suffix) {
                    return false;
                }
                inst_need = inst_need.saturating_add(inst_len);
                const_need = const_need.saturating_add(const_len);
            }
            if self.inst_tail.saturating_add(inst_need) > self.inst_cap
                || self.const_tail.saturating_add(const_need) > self.const_cap
            {
                return false;
            }
        }

        // Const edits are mirrored on the CPU and uploaded once at the end in
        // merged spans: a layer toggle touches ~10^5 slabs, and a write per
        // slab cost more than the change itself.
        let mut dirty_consts: Vec<(u32, u32)> = Vec::new();
        // So are the instances, which a move of that many objects rewrites.
        let mut inst_writes = WriteBatch::default();
        for &(h, kind) in changes {
            let run = runs.get(&h).map(Vec::as_slice).unwrap_or(&[]);

            // Removed / now-hidden ⇒ tombstone the slab by flagging its consts
            // hidden; the instances stay put for an unchanged re-show. A handle
            // not in THIS arena's subset (it belongs to the other batch) simply
            // isn't in its slabs, so this is a no-op for it.
            if matches!(kind, ChangeKind::Removed) || run.is_empty() {
                if let Some(slab) = self.slabs.remove(&h) {
                    *reuse_cull = None;
                    let start = slab.const_off as usize;
                    let end = start + slab.const_len as usize;
                    for cst in &mut self.consts_cpu[start..end] {
                        cst.hidden = 1.0;
                    }
                    dirty_consts.push((slab.const_off, slab.const_off + slab.const_len));
                    self.tombstoned += slab.inst_len;
                    if matches!(kind, ChangeKind::Modified) {
                        self.vacant.insert(h, slab);
                    }
                }
                if matches!(kind, ChangeKind::Removed) {
                    self.vacant.remove(&h);
                }
                continue;
            }

            let PreparedPatchRun {
                mut insts,
                csts,
                content,
                geometry,
                base_depth,
                bounds,
                order_sensitive: run_order_sensitive,
            } = prepared
                .remove(&h)
                .expect("visible wire patch run was prepared");
            let inst_len = insts.len() as u32;
            let const_len = csts.len() as u32;

            if !self.slabs.contains_key(&h)
                && self
                    .vacant
                    .get(&h)
                    .is_some_and(|s| s.inst_len == inst_len && s.const_len == const_len)
            {
                *reuse_cull = None;
                let slab = self.vacant.remove(&h).unwrap();
                self.tombstoned = self.tombstoned.saturating_sub(slab.inst_len);
                self.slabs.insert(h, slab);
            }
            let in_place = self
                .slabs
                .get(&h)
                .map(|s| s.inst_len == inst_len && s.const_len == const_len)
                .unwrap_or(false);

            if in_place {
                let (inst_off, const_off, same_content) = {
                    let s = self.slabs.get(&h).unwrap();
                    (s.inst_off, s.const_off, s.content == content)
                };
                if !same_content {
                    for w in insts.iter_mut() {
                        w.wire_id += const_off;
                    }
                    Self::write_insts(&mut inst_writes, inst_off, &insts);
                }
                for (k, c) in csts.iter().enumerate() {
                    self.consts_cpu[const_off as usize + k] = *c;
                }
                // The consts reach the GPU in the merged upload below — an
                // in-place edit is NOT structural, so without it a colour change
                // or a re-show would never reach the shader.
                dirty_consts.push((const_off, const_off + const_len));
                let slab = self.slabs.get_mut(&h).unwrap();
                WireCullView::check_patch(reuse_cull, slab, bounds);
                slab.base_depth = base_depth;
                slab.bounds = bounds;
                slab.content = content;
                slab.geometry = geometry;
                // A run made see-through in place resolves overlaps by
                // submission order from now on.
                self.order_sensitive |= run_order_sensitive;
                continue;
            }

            // A live entity is normally the newest handle and therefore owns
            // the terminal slab. Resize that slab at the same offsets instead
            // of tombstoning it and rebuilding the whole arena as its segment
            // count grows on every click.
            *reuse_cull = None;
            let can_resize_tail = self.slabs.get(&h).is_some_and(|slab| {
                can_resize_terminal_slab(
                    slab,
                    self.inst_tail,
                    self.const_tail,
                    self.inst_cap,
                    self.const_cap,
                    inst_len,
                    const_len,
                    changes.len(),
                )
            });
            if can_resize_tail {
                let (inst_off, const_off) = {
                    let slab = self.slabs.get(&h).unwrap();
                    (slab.inst_off, slab.const_off)
                };
                for instance in &mut insts {
                    instance.wire_id += const_off;
                }
                Self::write_insts(&mut inst_writes, inst_off, &insts);
                self.consts_cpu.truncate(const_off as usize);
                self.consts_cpu.extend(csts.iter().copied());
                dirty_consts.push((const_off, const_off + const_len));
                self.inst_tail = inst_off + inst_len;
                self.const_tail = const_off + const_len;
                let slab = self.slabs.get_mut(&h).unwrap();
                slab.inst_len = inst_len;
                slab.const_len = const_len;
                slab.base_depth = base_depth;
                slab.bounds = bounds;
                slab.content = content;
                slab.geometry = geometry;
                self.order_sensitive |= run_order_sensitive;
                continue;
            }

            // Layout changed ⇒ append at the tail. Unsafe to relocate when the set
            // resolves overlap by submission order: transparency, a wire with no
            // draw-order depth, or the mesh-edge arena (all its wires are forced
            // to depth 0, so coincident edges resolve by submission order). Fall
            // back to a full rebuild instead.
            let is_new = !self.slabs.contains_key(&h);
            let preserves_submission_order = is_new && new_handles_are_suffix;
            if (self.order_sensitive || run_order_sensitive || self.mesh_edge)
                && !preserves_submission_order
            {
                return false;
            }
            if self.inst_tail + inst_len > self.inst_cap
                || self.const_tail + const_len > self.const_cap
            {
                return false;
            }
            self.vacant.remove(&h);
            if let Some(s) = self.slabs.remove(&h) {
                let blanks = vec![blank_instance(); s.inst_len as usize];
                Self::write_insts(&mut inst_writes, s.inst_off, &blanks);
                self.tombstoned += s.inst_len;
            }
            let inst_off = self.inst_tail;
            let const_off = self.const_tail;
            for w in insts.iter_mut() {
                w.wire_id += const_off;
            }
            Self::write_insts(&mut inst_writes, inst_off, &insts);
            for c in &csts {
                self.consts_cpu.push(*c);
            }
            // Appended instances immediately reference these constant slots.
            // Keep the GPU buffer in sync without relying on a full-scene upload.
            dirty_consts.push((const_off, const_off + const_len));
            self.inst_tail += inst_len;
            self.const_tail += const_len;
            self.slabs.insert(
                h,
                Slab {
                    inst_off,
                    inst_len,
                    const_off,
                    const_len,
                    bounds,
                    base_depth,
                    content,
                    geometry,
                },
            );
            self.order_sensitive |= run_order_sensitive;
        }

        let inst_writes = inst_writes.writes();
        if rebuild_is_cheaper(inst_writes.len(), self.inst_tail as u64) {
            return false;
        }
        write_all(queue, &self.inst_buf, &inst_writes);
        for (start, end) in merge_const_ranges(dirty_consts) {
            let size = std::mem::size_of::<WireConst>() as u64;
            queue.write_buffer(
                &self.const_buf,
                start as u64 * size,
                bytemuck::cast_slice(&self.consts_cpu[start as usize..end as usize]),
            );
        }
        if !preserve_hidden && self.tombstoned > self.inst_tail / 2 {
            return false;
        }
        self.blank_stale_levels(queue, changes);
        self.patch_gen += 1;
        true
    }

    /// One draw batch wrapping the persistent instance buffer. `instance_count`
    /// is the whole tail (tombstones included — they draw nothing).
    pub fn wire_gpus(&self) -> Vec<WireGpu> {
        if self.inst_tail == 0 {
            return vec![];
        }
        vec![WireGpu {
            instance_buffer: self.inst_buf.clone(),
            first_instance: 0,
            instance_count: self.inst_tail,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: Some(self.const_bind_group.clone()),
            const_buffer: Some(self.const_buf.clone()),
        }]
    }

    /// Draw only entity ranges that can reach the viewport. The instance buffer
    /// stays fully resident, so pan/zoom changes only this tiny list of
    /// offsets — no repack and no GPU upload. Each slab's stored Z extent lets
    /// a tilted or perspective view bound its box too.
    pub fn wire_gpus_visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Vec<WireGpu> {
        let perf = crate::perf::enabled();
        let perf_started = perf.then(iced::time::Instant::now);
        if self.inst_tail == 0 {
            return vec![];
        }
        let ranges = match hidden {
            Some(hidden) => {
                let mut barriers: Vec<(u32, u32)> = hidden
                    .iter()
                    .filter_map(|handle| self.slabs.get(handle))
                    .filter(|slab| slab.inst_len > 0)
                    .map(|slab| (slab.inst_off, slab.inst_off + slab.inst_len))
                    .collect();
                barriers.sort_unstable();
                visible_wire_ranges_around(
                    self.slabs
                        .iter()
                        .filter(|(handle, _)| !hidden.contains(*handle))
                        .map(|(_, slab)| cull_slab(slab)),
                    &barriers,
                    view_rot,
                    eye,
                    clip_w,
                    clip_h,
                )
            }
            None => self
                .cull_index
                .get_or_init(|| WireCullIndex::new(self.slabs.values().map(cull_slab)))
                .visible(view_rot, eye, clip_w, clip_h),
        };
        if ranges.is_empty() {
            return vec![];
        }

        if perf {
            let submitted: u64 = ranges.iter().map(|(start, end)| (end - start) as u64).sum();
            let elapsed_ms = perf_started
                .map(|started| started.elapsed().as_secs_f64() * 1000.0)
                .unwrap_or_default();
            if submitted < self.inst_tail as u64 || elapsed_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] wire-cull {:>7.1}ms submitted={} resident={} ranges={}",
                    elapsed_ms,
                    submitted,
                    self.inst_tail,
                    ranges.len(),
                );
            }
        }

        ranges
            .into_iter()
            .map(|(start, end)| WireGpu {
                instance_buffer: self.inst_buf.clone(),
                first_instance: start,
                instance_count: end - start,
                is_3d_mesh_edge: self.mesh_edge,
                const_bind_group: Some(self.const_bind_group.clone()),
                const_buffer: Some(self.const_buf.clone()),
            })
            .collect()
    }
}

// ── Levels of detail ───────────────────────────────────────────────────────

/// What became of a level handed to an arena.
pub enum Installed {
    Done,
    /// Every level the arena keeps is in use: asked for again later.
    NoRoom,
    /// Not this arena's.
    NotHere(super::wire_lod::WireLevel),
}

/// The runs of `wires` by object (`handle_ranges`), for a level built from
/// the wires an arena was built from.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(super) fn runs_by_handle(
    wires: &[&WireModel],
) -> Option<FxHashMap<Handle, std::ops::Range<usize>>> {
    Some(
        handle_ranges(wires)?
            .into_iter()
            .map(|(handle, start, end)| (handle, start..end))
            .collect(),
    )
}

impl WireArena {
    /// Instances of the slabs drawn now: the tail less the blanked ones.
    fn live_instances(&self) -> u64 {
        u64::from(self.inst_tail.saturating_sub(self.tombstoned))
    }

    /// The level a view at `desired` draws in frame `now`: the coarsest
    /// ready within half a pixel (`wire_lod::pick`), stamped as drawn.
    fn level_for(
        &self,
        desired: Option<i32>,
        now: super::wire_lod::Now,
    ) -> Option<&super::wire_lod::WireLevel> {
        let steps: Vec<i32> = self.levels.iter().map(|level| level.step).collect();
        let step = super::wire_lod::pick(&steps, desired?)?;
        let level = self.levels.iter().find(|level| level.step == step)?;
        level.stamp(now);
        Some(level)
    }

    /// The levels kept, as `wire_lod::place` weighs them.
    fn kept_levels(&self) -> Vec<(i32, super::wire_lod::Now)> {
        self.levels
            .iter()
            .map(|level| (level.step, level.drawn()))
            .collect()
    }

    /// Keep `level`, placed before the views of frame `now` draw, in place of
    /// the one of its step or of the least recently drawn of those no view
    /// drew in this frame or the one before; with every one in use, `false`.
    /// A level built before a patch of the arena blanks the slabs it no
    /// longer stands for, as the patch did in the levels it found
    /// ([`Self::blank_stale_levels`]).
    fn install_level(
        &mut self,
        mut level: super::wire_lod::WireLevel,
        queue: &wgpu::Queue,
        now: super::wire_lod::Now,
    ) -> bool {
        let at = match super::wire_lod::place(
            &self.kept_levels(),
            level.step,
            now.frame.saturating_sub(1),
        ) {
            Ok(at) => at,
            Err(()) => return false,
        };
        if level.gen != self.patch_gen {
            self.blank_stale(&mut level, queue);
        }
        // The view that asked for it draws it in this frame.
        level.stamp(now);
        match at {
            Some(index) => {
                self.levels[index] = level;
                self.levels_evicted = true;
            }
            None => self.levels.push(level),
        }
        true
    }

    /// Blank in `level` the instances of the slabs it no longer stands for,
    /// and forget them: a gap the cull closes over them draws nothing.
    fn blank_stale(&self, level: &mut super::wire_lod::WireLevel, queue: &wgpu::Queue) {
        let mut writes = WriteBatch::default();
        level.slabs.retain(|handle, kept| {
            let stands = Self::level_slab_stands(&self.slabs, &self.vacant, handle, kept);
            if !stands {
                let blanks = vec![blank_instance(); kept.inst_len as usize];
                Self::write_insts(&mut writes, kept.inst_off, &blanks);
            }
            stands
        });
        write_all(queue, &level.inst_buf, &writes.writes());
    }

    /// Let go of the levels off the screen in frame `now` and not drawn for
    /// `idle` milliseconds, but for the ones in `retained` (shown by a slot
    /// that keeps its frame); whether any went, here or to make room since
    /// the last call.
    fn shed_levels(
        &mut self,
        now: super::wire_lod::Now,
        idle: u64,
        retained: &rustc_hash::FxHashSet<u64>,
    ) -> bool {
        let before = self.levels.len();
        self.levels.retain(|level| {
            !super::wire_lod::unused(level.drawn(), now, idle) || retained.contains(&level.id)
        });
        let evicted = std::mem::take(&mut self.levels_evicted);
        self.levels.len() != before || evicted
    }

    /// Whether a level's instances `kept` still stand for `slab`: built from
    /// the same instances at the same constant slots.
    fn stands_for(kept: &super::wire_lod::LevelSlab, slab: &Slab) -> bool {
        slab.geometry != 0 && kept.geometry == slab.geometry && kept.const_off == slab.const_off
    }

    /// Whether a level's instances `kept` of `handle` may stay: they stand
    /// for its slab, or for the slab hidden in place (vacant, its constants
    /// hidden). A slab removed, or moved before it was hidden, left constant
    /// slots that may still draw: its instances are blanked.
    fn level_slab_stands(
        slabs: &FxHashMap<Handle, Slab>,
        vacant: &FxHashMap<Handle, Slab>,
        handle: &Handle,
        kept: &super::wire_lod::LevelSlab,
    ) -> bool {
        match slabs.get(handle) {
            Some(slab) => Self::stands_for(kept, slab),
            None => vacant
                .get(handle)
                .is_some_and(|slab| Self::stands_for(kept, slab)),
        }
    }

    /// `level`'s range of the slab of `handle`, when it still stands for it.
    fn covers(level: &super::wire_lod::WireLevel, handle: &Handle, slab: &Slab) -> Option<WireCullSlab> {
        let kept = level.slabs.get(handle)?;
        Self::stands_for(kept, slab).then_some(WireCullSlab {
            inst_off: kept.inst_off,
            inst_len: kept.inst_len,
            aabb: slab.bounds.aabb,
            z: slab.bounds.z,
        })
    }

    fn level_cull<'a>(&self, level: &'a super::wire_lod::WireLevel) -> &'a super::wire_lod::LevelCull {
        level.cull.get_or_init(|| {
            let mut entries: Vec<super::wire_lod::CullEntry> = self
                .slabs
                .iter()
                .filter(|(_, slab)| slab.inst_len > 0)
                .map(|(handle, slab)| {
                    let in_level = Self::covers(level, handle, slab);
                    super::wire_lod::CullEntry {
                        handle: *handle,
                        arena: cull_slab(slab),
                        level: level
                            .slabs
                            .get(handle)
                            .map(|kept| (kept.inst_off, kept.inst_off + kept.inst_len)),
                        covered: in_level.is_some(),
                    }
                })
                .collect();
            entries.sort_unstable_by_key(|entry| entry.arena.inst_off);
            let level_slab = |entry: &super::wire_lod::CullEntry| WireCullSlab {
                inst_off: entry.level.map_or(0, |range| range.0),
                inst_len: entry.level.map_or(0, |range| range.1 - range.0),
                ..entry.arena
            };
            let covered = WireCullIndex::new(
                entries
                    .iter()
                    .filter(|entry| entry.covered)
                    .map(level_slab),
            );
            let uncovered = WireCullIndex::new(
                entries
                    .iter()
                    .filter(|entry| !entry.covered)
                    .map(|entry| entry.arena),
            );
            super::wire_lod::LevelCull {
                any_uncovered: entries.iter().any(|entry| !entry.covered),
                covered,
                uncovered,
                entries,
            }
        })
    }

    /// After a patch, blank in every level the instances of the changed
    /// slabs the level no longer stands for: a gap the cull closes between
    /// two ranges of a level then draws nothing, never an object's old shape.
    /// A slab hidden or removed keeps its instances: its constants hide them.
    fn blank_stale_levels(&mut self, queue: &wgpu::Queue, changes: &[(Handle, ChangeKind)]) {
        for level in &mut self.levels {
            let mut writes = WriteBatch::default();
            for (handle, _) in changes {
                let Some(kept) = level.slabs.get(handle).copied() else {
                    continue;
                };
                let stands = Self::level_slab_stands(&self.slabs, &self.vacant, handle, &kept);
                if !stands {
                    let blanks = vec![blank_instance(); kept.inst_len as usize];
                    Self::write_insts(&mut writes, kept.inst_off, &blanks);
                    level.slabs.remove(handle);
                }
            }
            write_all(queue, &level.inst_buf, &writes.writes());
        }
    }

    /// [`Self::wire_gpus_visible`] drawing `level` where it stands for a
    /// slab and the arena where it does not (an object edited since). An
    /// arena that resolves overlaps by submission order draws a level only
    /// while it stands for every slab.
    fn wire_gpus_visible_at(
        &self,
        level: Option<&super::wire_lod::WireLevel>,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Vec<WireGpu> {
        let Some(level) = level else {
            return self.wire_gpus_visible(view_rot, eye, clip_w, clip_h, hidden);
        };
        let cull = self.level_cull(level);
        if cull.any_uncovered && (self.order_sensitive || self.mesh_edge) {
            return self.wire_gpus_visible(view_rot, eye, clip_w, clip_h, hidden);
        }
        let (in_level, in_arena) = match hidden {
            Some(hidden) => {
                // One pass over the slabs: a hidden one is a barrier in both
                // buffers, so that no gap closed across it draws it.
                let mut level_barriers = Vec::new();
                let mut arena_barriers = Vec::new();
                let mut level_slabs = Vec::new();
                let mut arena_slabs = Vec::new();
                for entry in &cull.entries {
                    if hidden.contains(&entry.handle) {
                        arena_barriers.push((
                            entry.arena.inst_off,
                            entry.arena.inst_off + entry.arena.inst_len,
                        ));
                        level_barriers.extend(entry.level);
                    } else if entry.covered {
                        let (start, end) = entry.level.unwrap_or_default();
                        level_slabs.push(WireCullSlab {
                            inst_off: start,
                            inst_len: end - start,
                            ..entry.arena
                        });
                    } else {
                        arena_slabs.push(entry.arena);
                    }
                }
                level_barriers.sort_unstable();
                arena_barriers.sort_unstable();
                (
                    visible_wire_ranges_around(
                        level_slabs.into_iter(),
                        &level_barriers,
                        view_rot,
                        eye,
                        clip_w,
                        clip_h,
                    ),
                    visible_wire_ranges_around(
                        arena_slabs.into_iter(),
                        &arena_barriers,
                        view_rot,
                        eye,
                        clip_w,
                        clip_h,
                    ),
                )
            }
            None => (
                cull.covered.visible(view_rot, eye, clip_w, clip_h),
                if cull.any_uncovered {
                    cull.uncovered.visible(view_rot, eye, clip_w, clip_h)
                } else {
                    Vec::new()
                },
            ),
        };
        let draw = |buffer: &wgpu::Buffer, (start, end): (u32, u32)| WireGpu {
            instance_buffer: buffer.clone(),
            first_instance: start,
            instance_count: end - start,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: Some(self.const_bind_group.clone()),
            const_buffer: Some(self.const_buf.clone()),
        };
        in_level
            .into_iter()
            .map(|range| draw(&level.inst_buf, range))
            .chain(in_arena.into_iter().map(|range| draw(&self.inst_buf, range)))
            .collect()
    }
}

// ── Packed arena adapter ───────────────────────────────────────────────────

/// Persistent arena for devices without vertex-stage storage buffers. Shared
/// wire constants stay duplicated in each packed instance, but residency,
/// entity-local patches, tombstones, headroom, and visibility ranges match the
/// indexed-storage arena above.
struct PackedWireArena {
    inst_buf: wgpu::Buffer,
    inst_cap: u32,
    inst_tail: u32,
    slabs: FxHashMap<Handle, Slab>,
    cull_index: std::sync::OnceLock<WireCullIndex>,
    vacant: FxHashMap<Handle, Slab>,
    tombstoned: u32,
    mesh_edge: bool,
    order_sensitive: bool,
}

struct PreparedPackedPatchRun {
    insts: Vec<PackedWireInstance>,
    base_depth: f32,
    bounds: RunBounds,
    order_sensitive: bool,
}

fn blank_packed_instance() -> PackedWireInstance {
    let mut blank = <PackedWireInstance as bytemuck::Zeroable>::zeroed();
    blank.pattern_length = -1.0;
    blank
}

fn can_resize_packed_terminal_slab(
    slab: &Slab,
    inst_tail: u32,
    inst_cap: u32,
    new_inst_len: u32,
    change_count: usize,
) -> bool {
    change_count == 1
        && slab.inst_off + slab.inst_len == inst_tail
        && slab.inst_off + new_inst_len <= inst_cap
}

fn alloc_packed_initialized(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cap: u64,
    data: &[PackedWireInstance],
) -> wgpu::Buffer {
    super::gpu_upload::alloc_with_prefix(
        device,
        queue,
        "wire_arena.packed.ibuf",
        cap * std::mem::size_of::<PackedWireInstance>() as u64,
        data,
        wgpu::BufferUsages::VERTEX,
    )
}

/// One entity slab as the camera cull sees it: its instance range and the
/// world bounds of the wires it holds.
#[doc(hidden)]
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireCullSlab {
    pub inst_off: u32,
    pub inst_len: u32,
    pub aabb: [f32; 4],
    pub z: [f32; 2],
}

fn cull_slab(slab: &Slab) -> WireCullSlab {
    WireCullSlab {
        inst_off: slab.inst_off,
        inst_len: slab.inst_len,
        aabb: slab.bounds.aabb,
        z: slab.bounds.z,
    }
}

/// GPU upload layout for one cull chunk (mirrors `cull_wire.wgsl`'s `CullChunk`).
#[doc(hidden)]
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireCullChunkGpu {
    pub slab_start: u32,
    pub slab_count: u32,
    pub run_start: u32,
    pub run_count: u32,
    pub aabb: [f32; 4],
    pub z: [f32; 2],
}

/// GPU upload layout for one instance run (mirrors `cull_wire.wgsl`'s `CullRun`).
#[doc(hidden)]
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireCullRunGpu {
    pub first: u32,
    pub count: u32,
}

/// Everything the GPU cull compute shader needs, ready for `bytemuck::cast_slice`.
///
/// Built once per `WireCullIndex` construction via [`WireCullIndex::gpu_data`];
/// upload the three slices to storage buffers and the GPU path is live.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct WireCullGpuData {
    pub slabs: Vec<WireCullSlab>,
    pub chunks: Vec<WireCullChunkGpu>,
    pub runs: Vec<WireCullRunGpu>,
}

/// Slabs per cull chunk: on 600k POINT a few thousand bounds tests per camera
/// move instead of 600k, while a chunk on the view's edge tests few slabs.
const WIRE_CULL_CHUNK: usize = 256;

/// The camera cull's view of an arena: its slabs in submission order, grouped
/// into chunks of consecutive slabs with the bounds of all of them.
///
/// A chunk wholly off screen is skipped and one wholly on screen keeps every
/// slab without testing them; only a chunk across the view's edge tests its
/// slabs one by one. The slabs inside a chunk's bounds answer as the chunk
/// does, so the ranges match a per-slab cull exactly, at a cost that follows
/// the chunks rather than the entities (#4429). The instance buffer keeps its
/// order: draw order is untouched.
#[doc(hidden)]
#[derive(Debug)]
pub struct WireCullIndex {
    slabs: Vec<WireCullSlab>,
    /// Each chunk's slabs joined where they touch.
    runs: Vec<(u32, u32)>,
    chunks: Vec<WireCullChunk>,
}

#[derive(Debug)]
struct WireCullChunk {
    slabs: std::ops::Range<usize>,
    runs: std::ops::Range<usize>,
    bounds: RunBounds,
}

impl WireCullIndex {
    pub fn new(slabs: impl Iterator<Item = WireCullSlab>) -> Self {
        let mut slabs: Vec<WireCullSlab> = slabs.filter(|slab| slab.inst_len > 0).collect();
        slabs.sort_unstable_by_key(|slab| slab.inst_off);
        let mut runs: Vec<(u32, u32)> = Vec::new();
        let mut chunks = Vec::with_capacity(slabs.len().div_ceil(WIRE_CULL_CHUNK));
        for (index, group) in slabs.chunks(WIRE_CULL_CHUNK).enumerate() {
            let first_run = runs.len();
            let mut aabb = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
            let mut z = [f32::INFINITY, f32::NEG_INFINITY];
            let mut bounded = true;
            for slab in group {
                let range = (slab.inst_off, slab.inst_off + slab.inst_len);
                let joins = runs.len() > first_run && runs.last().is_some_and(|last| last.1 == range.0);
                match runs.last_mut() {
                    Some(last) if joins => last.1 = range.1,
                    _ => runs.push(range),
                }
                bounded &= slab.aabb.iter().chain(&slab.z).all(|value| value.is_finite());
                aabb = [
                    aabb[0].min(slab.aabb[0]),
                    aabb[1].min(slab.aabb[1]),
                    aabb[2].max(slab.aabb[2]),
                    aabb[3].max(slab.aabb[3]),
                ];
                z = [z[0].min(slab.z[0]), z[1].max(slab.z[1])];
            }
            if !bounded {
                // A slab with no finite bounds is kept by every view; so is
                // its chunk, whose slabs are then tested one by one.
                aabb = [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY];
                z = [0.0, 0.0];
            }
            let start = index * WIRE_CULL_CHUNK;
            chunks.push(WireCullChunk {
                slabs: start..start + group.len(),
                runs: first_run..runs.len(),
                bounds: RunBounds { aabb, z },
            });
        }
        Self { slabs, runs, chunks }
    }

    /// [`visible_wire_ranges`] over the indexed slabs.
    pub fn visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) -> Vec<(u32, u32)> {
        use crate::par::prelude::*;
        let view = WireCullView::new(view_rot, eye, clip_w, clip_h);
        let parts: Vec<Vec<(u32, u32)>> = self
            .chunks
            .par_iter()
            .map(|chunk| {
                if view.offscreen(chunk.bounds) {
                    Vec::new()
                } else if view.onscreen(chunk.bounds) {
                    self.runs[chunk.runs.clone()].to_vec()
                } else {
                    self.slabs[chunk.slabs.clone()]
                        .iter()
                        .filter(|slab| {
                            !view.offscreen(RunBounds {
                                aabb: slab.aabb,
                                z: slab.z,
                            })
                        })
                        .map(|slab| (slab.inst_off, slab.inst_off + slab.inst_len))
                        .collect()
                }
            })
            .collect();
        // Chunks follow the buffer, so the parts come out sorted by offset.
        merge_wire_ranges(parts.into_iter().flatten().collect(), &[])
    }

    /// The arena's cull metadata in GPU-friendly layout, for the GPU-driven
    /// path (`cull_wire.wgsl`). The three arrays mirror `WireCullSlab`,
    /// `WireCullChunk` and the run list in submission order, so a compute
    /// shader can rebuild exactly the ranges [`Self::visible`] would return.
    ///
    /// Uploaded ONCE per `WireCullIndex` construction: none of this depends on
    /// the camera, so a pan/zoom never re-uploads it (unlike the CPU path,
    /// which re-runs `visible()` on every camera change).
    pub fn gpu_data(&self) -> WireCullGpuData {
        WireCullGpuData {
            slabs: self.slabs.clone(),
            chunks: self
                .chunks
                .iter()
                .map(|chunk| WireCullChunkGpu {
                    slab_start: chunk.slabs.start as u32,
                    slab_count: chunk.slabs.len() as u32,
                    run_start: chunk.runs.start as u32,
                    run_count: chunk.runs.len() as u32,
                    aabb: chunk.bounds.aabb,
                    z: chunk.bounds.z,
                })
                .collect(),
            runs: self
                .runs
                .iter()
                .map(|&(first, count)| WireCullRunGpu {
                    first,
                    count: count - first,
                })
                .collect(),
        }
    }
}

/// Ranges of the instance buffer that can reach the viewport, merged and capped
/// so the draw stays a handful of calls. Slabs are visited in map order and the
/// survivors sorted by offset, so the returned ranges keep submission order.
#[doc(hidden)]
pub fn visible_wire_ranges(
    slabs: impl Iterator<Item = WireCullSlab>,
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> Vec<(u32, u32)> {
    visible_wire_ranges_around(slabs, &[], view_rot, eye, clip_w, clip_h)
}

/// [`visible_wire_ranges`] that never closes a gap over one of `barriers`
/// (sorted instance ranges a view hides: its frozen layers' slabs).
pub fn visible_wire_ranges_around(
    slabs: impl Iterator<Item = WireCullSlab>,
    barriers: &[(u32, u32)],
    view_rot: glam::Mat4,
    eye: glam::DVec3,
    clip_w: u32,
    clip_h: u32,
) -> Vec<(u32, u32)> {
    use crate::par::prelude::*;
    let view = WireCullView::new(view_rot, eye, clip_w, clip_h);
    // One test per entity; a million-instance drawing has ~100k of them, so
    // they are tested side by side (each viewport culls on every view change).
    let slabs: Vec<WireCullSlab> = slabs.filter(|slab| slab.inst_len > 0).collect();
    let mut ranges: Vec<(u32, u32)> = slabs
        .par_iter()
        .filter(|slab| {
            !view.offscreen(RunBounds {
                aabb: slab.aabb,
                z: slab.z,
            })
        })
        .map(|slab| (slab.inst_off, slab.inst_off + slab.inst_len))
        .collect();
    ranges.sort_unstable_by_key(|range| range.0);
    merge_wire_ranges(ranges, barriers)
}

/// Visible instance ranges, sorted by offset, joined where they touch and
/// capped so the draw stays a handful of calls; a gap over one of `barriers`
/// is never closed.
fn merge_wire_ranges(ranges: Vec<(u32, u32)>, barriers: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some((_, previous_end)) = merged.last_mut() {
            if *previous_end == start {
                *previous_end = end;
                continue;
            }
        }
        merged.push((start, end));
    }

    // Cap CPU draw-call overhead on pathologically interleaved draw order by
    // closing the smallest gaps first. Merging fixed-size chunks end to end
    // drew most of the invisible drawing back in once the visible entities
    // were scattered through the buffer (zoomed out, or a viewport showing a
    // corner of a big sheet).
    const MAX_RANGES: usize = 256;
    if merged.len() > MAX_RANGES {
        let blocked = |start: u32, end: u32| {
            let at = barriers.partition_point(|barrier| barrier.1 <= start);
            barriers.get(at).is_some_and(|barrier| barrier.0 < end)
        };
        let mut gaps: Vec<(u32, usize)> = merged
            .windows(2)
            .enumerate()
            .map(|(index, pair)| {
                let gap = pair[1].0 - pair[0].1;
                (if blocked(pair[0].1, pair[1].0) { u32::MAX } else { gap }, index)
            })
            .collect();
        let close = merged.len() - MAX_RANGES;
        gaps.select_nth_unstable(close - 1);
        let mut joined = vec![false; merged.len()];
        for &(gap, index) in &gaps[..close] {
            joined[index] = gap != u32::MAX;
        }
        let mut capped: Vec<(u32, u32)> = Vec::with_capacity(MAX_RANGES);
        let mut open = merged[0];
        for (index, &range) in merged.iter().enumerate().skip(1) {
            if joined[index - 1] {
                open.1 = range.1;
            } else {
                capped.push(open);
                open = range;
            }
        }
        capped.push(open);
        merged = capped;
    }
    merged
}

impl PackedWireArena {
    fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        mesh_edge: bool,
    ) -> Option<Self> {
        let packed_limit =
            super::gpu_budget::max_arena_elements::<PackedWireInstance>(device) as u64;
        let ranges = handle_ranges(wires)?;
        let max_instances: usize = wires
            .iter()
            .map(|wire| wire.points.len().saturating_sub(1))
            .sum();
        if max_instances as u64 > packed_limit {
            return None;
        }

        struct PackedSlab {
            handle: Handle,
            base_depth: f32,
            bounds: RunBounds,
            instances: Vec<PackedWireInstance>,
        }

        use crate::par::prelude::*;
        let packed: Vec<PackedSlab> = ranges
            .par_iter()
            .map(|&(handle, start, end)| {
                let run = &wires[start..end];
                let base_depth = if mesh_edge {
                    0.0
                } else {
                    depth_map.get(&handle.value()).map_or(0.0, |depth| depth[0])
                };
                let mut instances = Vec::with_capacity(
                    run.iter()
                        .map(|wire| wire.points.len().saturating_sub(1))
                        .sum(),
                );
                for &wire in run {
                    let draw_depth = if mesh_edge {
                        0.0
                    } else {
                        wire_draw_depth(wire, depth_map)
                    };
                    instances.extend(emit_wire_packed(wire, wire.color, draw_depth));
                }
                PackedSlab {
                    handle,
                    base_depth,
                    bounds: run_bounds(run),
                    instances,
                }
            })
            .collect();

        let inst_count: usize = packed.iter().map(|slab| slab.instances.len()).sum();
        if inst_count as u64 > packed_limit {
            return None;
        }
        let mut instances = Vec::with_capacity(inst_count);
        let mut slabs = FxHashMap::with_capacity_and_hasher(packed.len(), Default::default());
        for mut packed_slab in packed {
            let inst_off = instances.len() as u32;
            let inst_len = packed_slab.instances.len() as u32;
            instances.append(&mut packed_slab.instances);
            slabs.insert(
                packed_slab.handle,
                Slab {
                    inst_off,
                    inst_len,
                    const_off: 0,
                    const_len: 0,
                    bounds: packed_slab.bounds,
                    base_depth: packed_slab.base_depth,
                    content: 0,
                    geometry: 0,
                },
            );
        }

        let inst_tail = instances.len() as u32;
        let inst_cap = ((inst_tail as u64 * HEADROOM_NUM / HEADROOM_DEN)
            .max(MIN_INST_CAP)
            .min(packed_limit)) as u32;
        let inst_buf = alloc_packed_initialized(device, queue, inst_cap as u64, &instances);

        Some(Self {
            inst_buf,
            inst_cap,
            inst_tail,
            slabs,
            cull_index: std::sync::OnceLock::new(),
            vacant: FxHashMap::default(),
            tombstoned: 0,
            mesh_edge,
            order_sensitive: order_sensitive(wires, depth_map),
        })
    }

    /// Hold back the instances written at `off`, as [`WireArena::write_insts`].
    fn write_insts(writes: &mut WriteBatch, off: u32, data: &[PackedWireInstance]) {
        let size = std::mem::size_of::<PackedWireInstance>() as u64;
        writes.push(off as u64 * size, bytemuck::cast_slice(data));
    }

    fn patch(
        &mut self,
        queue: &wgpu::Queue,
        changes: &[(Handle, ChangeKind)],
        runs: &FxHashMap<Handle, Vec<&WireModel>>,
        new_handles_are_suffix: bool,
        preserve_hidden: bool,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        reuse_cull: &mut Option<WireCullView>,
    ) -> bool {
        // Any slab may move, appear or go: the cull regroups them next time.
        self.cull_index = std::sync::OnceLock::new();
        let mut prepared: FxHashMap<Handle, PreparedPackedPatchRun> = FxHashMap::default();
        for &(handle, kind) in changes {
            let run = runs.get(&handle).map(Vec::as_slice).unwrap_or(&[]);
            if matches!(kind, ChangeKind::Removed) || run.is_empty() {
                continue;
            }
            let mut insts = Vec::new();
            for &wire in run {
                let draw_depth = if self.mesh_edge {
                    0.0
                } else {
                    wire_draw_depth(wire, depth_map)
                };
                insts.extend(emit_wire_packed(wire, wire.color, draw_depth));
            }
            let inst_len = insts.len() as u32;
            if matches!(kind, ChangeKind::Modified) {
                let known = self.slabs.get(&handle).or_else(|| self.vacant.get(&handle));
                let shape_changed = known.is_some_and(|slab| slab.inst_len != inst_len);
                let can_resize_tail = self.slabs.get(&handle).is_some_and(|slab| {
                    can_resize_packed_terminal_slab(
                        slab,
                        self.inst_tail,
                        self.inst_cap,
                        inst_len,
                        changes.len(),
                    )
                });
                if shape_changed && !can_resize_tail {
                    return false;
                }
            }
            prepared.insert(
                handle,
                PreparedPackedPatchRun {
                    insts,
                    base_depth: if self.mesh_edge {
                        0.0
                    } else {
                        depth_map.get(&handle.value()).map_or(0.0, |depth| depth[0])
                    },
                    bounds: run_bounds(run),
                    order_sensitive: order_sensitive(run, depth_map),
                },
            );
        }

        let mut inst_writes = WriteBatch::default();
        for &(handle, kind) in changes {
            let run = runs.get(&handle).map(Vec::as_slice).unwrap_or(&[]);
            if matches!(kind, ChangeKind::Removed) || run.is_empty() {
                if let Some(slab) = self.slabs.remove(&handle) {
                    *reuse_cull = None;
                    let blanks = vec![blank_packed_instance(); slab.inst_len as usize];
                    Self::write_insts(&mut inst_writes, slab.inst_off, &blanks);
                    self.tombstoned += slab.inst_len;
                    if matches!(kind, ChangeKind::Modified) {
                        self.vacant.insert(handle, slab);
                    }
                }
                if matches!(kind, ChangeKind::Removed) {
                    self.vacant.remove(&handle);
                }
                continue;
            }

            let PreparedPackedPatchRun {
                insts,
                base_depth,
                bounds,
                order_sensitive: run_order_sensitive,
            } = prepared
                .remove(&handle)
                .expect("visible packed wire patch run was prepared");
            let inst_len = insts.len() as u32;

            if !self.slabs.contains_key(&handle)
                && self
                    .vacant
                    .get(&handle)
                    .is_some_and(|slab| slab.inst_len == inst_len)
            {
                *reuse_cull = None;
                let slab = self.vacant.remove(&handle).unwrap();
                self.tombstoned = self.tombstoned.saturating_sub(slab.inst_len);
                self.slabs.insert(handle, slab);
            }

            if self
                .slabs
                .get(&handle)
                .is_some_and(|slab| slab.inst_len == inst_len)
            {
                let inst_off = self.slabs[&handle].inst_off;
                Self::write_insts(&mut inst_writes, inst_off, &insts);
                let slab = self.slabs.get_mut(&handle).unwrap();
                WireCullView::check_patch(reuse_cull, slab, bounds);
                slab.base_depth = base_depth;
                slab.bounds = bounds;
                continue;
            }

            *reuse_cull = None;
            let can_resize_tail = self.slabs.get(&handle).is_some_and(|slab| {
                can_resize_packed_terminal_slab(
                    slab,
                    self.inst_tail,
                    self.inst_cap,
                    inst_len,
                    changes.len(),
                )
            });
            if can_resize_tail {
                let inst_off = self.slabs[&handle].inst_off;
                Self::write_insts(&mut inst_writes, inst_off, &insts);
                self.inst_tail = inst_off + inst_len;
                let slab = self.slabs.get_mut(&handle).unwrap();
                slab.inst_len = inst_len;
                slab.base_depth = base_depth;
                slab.bounds = bounds;
                self.order_sensitive |= run_order_sensitive;
                continue;
            }

            let is_new = !self.slabs.contains_key(&handle);
            let preserves_submission_order = is_new && new_handles_are_suffix;
            if (self.order_sensitive || run_order_sensitive || self.mesh_edge)
                && !preserves_submission_order
            {
                return false;
            }
            if self.inst_tail + inst_len > self.inst_cap {
                return false;
            }
            self.vacant.remove(&handle);
            if let Some(slab) = self.slabs.remove(&handle) {
                let blanks = vec![blank_packed_instance(); slab.inst_len as usize];
                Self::write_insts(&mut inst_writes, slab.inst_off, &blanks);
                self.tombstoned += slab.inst_len;
            }
            let inst_off = self.inst_tail;
            Self::write_insts(&mut inst_writes, inst_off, &insts);
            self.inst_tail += inst_len;
            self.slabs.insert(
                handle,
                Slab {
                    inst_off,
                    inst_len,
                    const_off: 0,
                    const_len: 0,
                    bounds,
                    base_depth,
                    content: 0,
                    geometry: 0,
                },
            );
            self.order_sensitive |= run_order_sensitive;
        }

        let inst_writes = inst_writes.writes();
        if rebuild_is_cheaper(inst_writes.len(), self.inst_tail as u64) {
            return false;
        }
        write_all(queue, &self.inst_buf, &inst_writes);
        preserve_hidden || self.tombstoned <= self.inst_tail / 2
    }

    fn wire_gpus(&self) -> Vec<WireGpu> {
        if self.inst_tail == 0 {
            return Vec::new();
        }
        vec![WireGpu {
            instance_buffer: self.inst_buf.clone(),
            first_instance: 0,
            instance_count: self.inst_tail,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: None,
            const_buffer: None,
        }]
    }

    fn wire_gpus_visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
    ) -> Vec<WireGpu> {
        if self.inst_tail == 0 {
            return Vec::new();
        }
        self.cull_index
            .get_or_init(|| WireCullIndex::new(self.slabs.values().map(cull_slab)))
            .visible(view_rot, eye, clip_w, clip_h)
            .into_iter()
        .map(|(start, end)| WireGpu {
            instance_buffer: self.inst_buf.clone(),
            first_instance: start,
            instance_count: end - start,
            is_3d_mesh_edge: self.mesh_edge,
            const_bind_group: None,
            const_buffer: None,
        })
        .collect()
    }
}

enum PersistentWireArenaKind {
    Indexed(Vec<WireArena>),
    Packed(PackedWireArena),
}

/// Capability-selected arena façade. Callers work with one lifecycle while the
/// adapter preserves the best GPU representation the device supports.
pub struct PersistentWireArena {
    inner: PersistentWireArenaKind,
}

/// Persistent overlay const buffer for one (arena, tint) pair, used by
/// [`PersistentWireArena::highlight_dense`]. Full-size copy of the arena's
/// resident constants, allocated once and updated with partial
/// `queue.write_buffer` calls covering only the highlighted slabs' const
/// ranges. Instances index the storage buffer by absolute `wire_id`, so the
/// overlay must be the same length as the arena's constants — but only the
/// highlighted ranges ever change after creation.
#[derive(Debug)]
pub struct DenseHighlightConst {
    /// Tint every written range carries.
    pub(super) color: [f32; 4],
    /// Index of the arena inside the persistent arena list. A rebuilt arena
    /// with different identity is detected via the two length guards below.
    pub(super) arena_index: usize,
    /// `consts_cpu.len()` when the buffer was created.
    pub(super) consts_len: usize,
    /// Instance buffer size when the buffer was created.
    pub(super) inst_buf_size: u64,
    pub(super) buffer: wgpu::Buffer,
    pub(super) bind_group: std::sync::Arc<wgpu::BindGroup>,
    /// Const ranges (`start, end` indices) currently tinted in `buffer`.
    pub(super) written: Vec<(u32, u32)>,
}

impl PersistentWireArena {
    /// [`WireArena::duplicate`] of every buffer; `None` for the packed form.
    pub fn duplicate(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
    ) -> Option<Self> {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => Some(Self {
                inner: PersistentWireArenaKind::Indexed(
                    arenas
                        .iter()
                        .map(|arena| arena.duplicate(device, queue, const_bgl))
                        .collect::<Option<Vec<_>>>()?,
                ),
            }),
            PersistentWireArenaKind::Packed(_) => None,
        }
    }

    pub fn build(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: Option<&wgpu::BindGroupLayout>,
        mesh_edge: bool,
    ) -> Option<Self> {
        Self::build_reusing(device, queue, wires, depth_map, const_bgl, mesh_edge, None)
    }

    pub(in crate::scene) fn build_reusing(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: Option<&wgpu::BindGroupLayout>,
        mesh_edge: bool,
        previous: Option<Self>,
    ) -> Option<Self> {
        let inner = if let Some(const_bgl) = const_bgl {
            let instance_limit = super::gpu_budget::max_arena_elements::<WireInstance>(device);
            let const_limit =
                super::gpu_budget::max_arena_storage_elements::<WireConst>(device);
            let mut previous = match previous.map(|arena| arena.inner) {
                Some(PersistentWireArenaKind::Indexed(arenas)) => arenas.into_iter(),
                _ => Vec::new().into_iter(),
            };
            let mut build = |batch: &[&WireModel]| {
                if let Some(old) = previous.next() {
                    WireArena::build_reusing(
                        device,
                        queue,
                        batch,
                        depth_map,
                        const_bgl,
                        mesh_edge,
                        Some(old),
                    )
                } else {
                    WireArena::build(device, queue, batch, depth_map, const_bgl, mesh_edge)
                }
            };
            let mut arenas = Vec::new();
            let mut start = 0;
            let mut instances = 0;
            for (_, first, end) in handle_ranges(wires)? {
                let run_instances: usize = wires[first..end]
                    .iter()
                    .map(|wire| wire.points.len().saturating_sub(1))
                    .sum();
                // Keep each entity in one buffer and keep submission order
                // across buffers. Each buffer has its own constant binding.
                if first > start
                    && (instances + run_instances > instance_limit || end - start >= const_limit)
                {
                    arenas.push(build(&wires[start..first])?);
                    start = first;
                    instances = 0;
                }
                instances += run_instances;
            }
            arenas.push(build(&wires[start..])?);
            PersistentWireArenaKind::Indexed(arenas)
        } else {
            PersistentWireArenaKind::Packed(PackedWireArena::build(
                device, queue, wires, depth_map, mesh_edge,
            )?)
        };
        Some(Self { inner })
    }

    pub fn patch(
        &mut self,
        queue: &wgpu::Queue,
        changes: &[(Handle, ChangeKind)],
        runs: &FxHashMap<Handle, Vec<&WireModel>>,
        new_handles_are_suffix: bool,
        preserve_hidden: bool,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        reuse_cull: &mut Option<WireCullView>,
    ) -> bool {
        match &mut self.inner {
            PersistentWireArenaKind::Indexed(arenas) => {
                if let [arena] = arenas.as_mut_slice() {
                    return arena.patch(
                        queue,
                        changes,
                        runs,
                        new_handles_are_suffix,
                        preserve_hidden,
                        depth_map,
                        reuse_cull,
                    );
                }
                let last = arenas.len() - 1;
                let mut by_arena = vec![Vec::new(); arenas.len()];
                for &(handle, kind) in changes {
                    let owner = arenas.iter().position(|arena| {
                        arena.slabs.contains_key(&handle) || arena.vacant.contains_key(&handle)
                    });
                    if let Some(owner) = owner {
                        by_arena[owner].push((handle, kind));
                    } else if !matches!(kind, ChangeKind::Removed)
                        && runs.get(&handle).is_some_and(|run| !run.is_empty())
                    {
                        // A newly visible run with no reserved slot may belong
                        // before any of these buffers in submission order.
                        if !new_handles_are_suffix {
                            return false;
                        }
                        by_arena[last].push((handle, kind));
                    }
                }
                arenas.iter_mut().zip(by_arena).all(|(arena, changes)| {
                    changes.is_empty()
                        || arena.patch(
                            queue,
                            &changes,
                            runs,
                            new_handles_are_suffix,
                            preserve_hidden,
                            depth_map,
                            reuse_cull,
                        )
                })
            }
            PersistentWireArenaKind::Packed(arena) => {
                arena.patch(
                    queue, changes, runs, new_handles_are_suffix, preserve_hidden, depth_map, reuse_cull,
                )
            }
        }
    }

    pub fn wire_gpus(&self) -> Vec<WireGpu> {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => {
                arenas.iter().flat_map(WireArena::wire_gpus).collect()
            }
            PersistentWireArenaKind::Packed(arena) => arena.wire_gpus(),
        }
    }

    /// Reuse resident geometry for dense, complete entity runs. Only the
    /// small per-wire constants need a new selection colour.
    ///
    /// The per-wire constants live in a persistent overlay buffer per
    /// (arena, tint) — [`DenseHighlightConst`] passed in by the caller — so a
    /// highlight rebuild only writes the const ranges of the slabs that are
    /// highlighted (plus restoring the ones that left). The previous
    /// implementation cloned the ENTIRE `consts_cpu` — every wire in the
    /// scene, selected or not — and re-uploaded it on every selection change
    /// whenever any dense entity was highlighted.
    pub fn highlight_dense(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
        candidates: &FxHashMap<Handle, usize>,
        color: [f32; 4],
        overlay_consts: &mut Vec<DenseHighlightConst>,
    ) -> (Vec<WireGpu>, rustc_hash::FxHashSet<Handle>) {
        let PersistentWireArenaKind::Indexed(arenas) = &self.inner else {
            return (Vec::new(), rustc_hash::FxHashSet::default());
        };
        let mut output = Vec::new();
        let mut reused = rustc_hash::FxHashSet::default();
        for (arena_index, arena) in arenas.iter().enumerate() {
            let mut ranges = Vec::new();
            let mut const_ranges = Vec::new();
            for (&handle, &wire_count) in candidates {
                let Some(slab) = arena.slabs.get(&handle) else {
                    continue;
                };
                if slab.inst_len == 0 || slab.const_len as usize != wire_count {
                    continue;
                }
                // Hidden resident slabs must not substitute for visible overlays.
                let constants = &arena.consts_cpu[slab.const_off as usize
                    ..(slab.const_off + slab.const_len) as usize];
                if constants.iter().any(|c| c.hidden != 0.0) {
                    continue;
                }
                ranges.push((slab.inst_off, slab.inst_off + slab.inst_len));
                const_ranges.push((slab.const_off, slab.const_off + slab.const_len));
                reused.insert(handle);
            }
            if ranges.is_empty() { continue; }
            ranges.sort_unstable_by_key(|range| range.0);
            let mut merged: Vec<(u32, u32)> = Vec::new();
            for (start, end) in ranges {
                if let Some((_, previous_end)) = merged.last_mut() {
                    if *previous_end == start {
                        *previous_end = end;
                        continue;
                    }
                }
                merged.push((start, end));
            }
            const_ranges.sort_unstable_by_key(|range| range.0);
            let mut desired: Vec<(u32, u32)> = Vec::new();
            for (start, end) in const_ranges {
                if let Some((_, previous_end)) = desired.last_mut() {
                    if *previous_end == start {
                        *previous_end = end;
                        continue;
                    }
                }
                desired.push((start, end));
            }
            let consts_len = arena.consts_cpu.len();
            let inst_buf_size = arena.inst_buf.size();
            let entry_pos = overlay_consts.iter().position(|entry| {
                entry.color == color
                    && entry.arena_index == arena_index
                    && entry.consts_len == consts_len
                    && entry.inst_buf_size == inst_buf_size
            });
            let entry = match entry_pos {
                // LRU touch: move the used entry to the back.
                Some(pos) => {
                    let entry = overlay_consts.remove(pos);
                    overlay_consts.push(entry);
                    let last = overlay_consts.len() - 1;
                    &mut overlay_consts[last]
                }
                None => {
                    // A stale entry for this arena slot (rebuilt arena) is
                    // replaced; per-tint entries for other arenas stay.
                    overlay_consts.retain(|entry| {
                        !(entry.color == color && entry.arena_index == arena_index)
                    });
                    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("wire.dense_highlight.const"),
                        size: (consts_len.max(1) as u64)
                            * std::mem::size_of::<WireConst>() as u64,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&arena.consts_cpu));
                    let bind_group = std::sync::Arc::new(device.create_bind_group(
                        &wgpu::BindGroupDescriptor {
                            label: Some("wire.dense_highlight.bg"),
                            layout: const_bgl,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: buffer.as_entire_binding(),
                            }],
                        },
                    ));
                    overlay_consts.push(DenseHighlightConst {
                        color,
                        arena_index,
                        consts_len,
                        inst_buf_size,
                        buffer,
                        bind_group,
                        written: Vec::new(),
                    });
                    let last = overlay_consts.len() - 1;
                    &mut overlay_consts[last]
                }
            };
            // Ranges that left the highlight set go back to their resident
            // colors; ranges in the set are (re)tinted — always rewritten, so
            // a patched slab's fresh const values are never shown stale.
            for &(start, end) in entry.written.iter() {
                if desired.contains(&(start, end)) {
                    continue;
                }
                queue.write_buffer(
                    &entry.buffer,
                    start as u64 * std::mem::size_of::<WireConst>() as u64,
                    bytemuck::cast_slice(&arena.consts_cpu[start as usize..end as usize]),
                );
            }
            for &(start, end) in desired.iter() {
                let recolored: Vec<WireConst> = arena.consts_cpu[start as usize..end as usize]
                    .iter()
                    .map(|constant| WireConst { color, bg_rule: 0.0, ..*constant })
                    .collect();
                queue.write_buffer(
                    &entry.buffer,
                    start as u64 * std::mem::size_of::<WireConst>() as u64,
                    bytemuck::cast_slice(&recolored),
                );
            }
            entry.written = desired;
            let binding = entry.bind_group.clone();
            let const_buffer = entry.buffer.clone();
            output.extend(merged.into_iter().map(|(start, end)| WireGpu {
                instance_buffer: arena.inst_buf.clone(),
                first_instance: start,
                instance_count: end - start,
                is_3d_mesh_edge: false,
                const_bind_group: Some(binding.clone()),
                const_buffer: Some(const_buffer.clone()),
            }));
        }
        // A handful of tints exist (selected, hover); evict the oldest entries
        // beyond that so a cycling custom tint cannot grow the cache.
        if overlay_consts.len() > 4 {
            let excess = overlay_consts.len() - 4;
            overlay_consts.drain(0..excess);
        }
        (output, reused)
    }


    /// Device bytes this arena holds. The instance buffer is reserved with
    /// headroom, so this is the allocation, not the occupied prefix — which is
    /// what a memory budget has to answer for.
    #[cfg(all(test, feature = "performance-audit"))]
    pub fn performance_audit_legacy_gpu_bytes(&self) -> u64 {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => arenas.iter()
                .map(|arena| arena.inst_buf.size() + arena.const_buf.size()).sum(),
            PersistentWireArenaKind::Packed(arena) => arena.inst_buf.size(),
        }
    }

    pub(super) fn gpu_bytes<'a>(&'a self, counter: &mut super::gpu_memory::ResourceCounter<'a>) -> u64 {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => arenas
                .iter()
                .map(|arena| counter.buffer(&arena.inst_buf) + counter.buffer(&arena.const_buf))
                .sum(),
            PersistentWireArenaKind::Packed(arena) => counter.buffer(&arena.inst_buf),
        }
    }

    /// A mark of the levels of detail a view at `desired` draws in frame
    /// `now`, for the frame's signature: 0 for the full detail.
    pub fn lod_mark(&self, desired: Option<i32>, now: super::wire_lod::Now) -> u64 {
        self.lod_choice(desired, now).0
    }

    /// [`Self::lod_mark`] and the levels drawn, by id.
    pub fn lod_choice(&self, desired: Option<i32>, now: super::wire_lod::Now) -> (u64, Vec<u64>) {
        let PersistentWireArenaKind::Indexed(arenas) = &self.inner else {
            return (0, Vec::new());
        };
        let mut ids = Vec::new();
        let mark = arenas
            .iter()
            .filter_map(|arena| {
                arena.level_for(desired, now).map(|level| {
                    ids.push(level.id);
                    arena.lod_id ^ level.id
                })
            })
            .fold(0u64, |mark, part| mark.rotate_left(7) ^ part);
        (mark, ids)
    }

    /// [`Self::wire_gpus_visible`] drawing each part's level of detail for
    /// `desired`, where one is ready, in frame `now`.
    #[allow(clippy::too_many_arguments)]
    pub fn wire_gpus_visible_lod(
        &self,
        desired: Option<i32>,
        now: super::wire_lod::Now,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Vec<WireGpu> {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => arenas
                .iter()
                .flat_map(|arena| {
                    arena.wire_gpus_visible_at(
                        arena.level_for(desired, now),
                        view_rot,
                        eye,
                        clip_w,
                        clip_h,
                        hidden,
                    )
                })
                .collect(),
            PersistentWireArenaKind::Packed(arena) => {
                arena.wire_gpus_visible(view_rot, eye, clip_w, clip_h)
            }
        }
    }

    /// Hand `level` to the part it was built for, before the views of frame
    /// `now` draw.
    pub fn install_level(
        &mut self,
        arena: u64,
        level: super::wire_lod::WireLevel,
        queue: &wgpu::Queue,
        now: super::wire_lod::Now,
    ) -> Installed {
        let PersistentWireArenaKind::Indexed(arenas) = &mut self.inner else {
            return Installed::NotHere(level);
        };
        match arenas.iter_mut().find(|part| part.lod_id == arena) {
            Some(part) => {
                if part.install_level(level, queue, now) {
                    Installed::Done
                } else {
                    Installed::NoRoom
                }
            }
            None => Installed::NotHere(level),
        }
    }

    /// Let go of the levels off the screen in frame `now` and not drawn for
    /// `idle` milliseconds, but for those in `retained`; whether any went,
    /// here or to make room since the last call.
    pub fn shed_levels(
        &mut self,
        now: super::wire_lod::Now,
        idle: u64,
        retained: &rustc_hash::FxHashSet<u64>,
    ) -> bool {
        let mut shed = false;
        if let PersistentWireArenaKind::Indexed(arenas) = &mut self.inner {
            for arena in arenas {
                shed |= arena.shed_levels(now, idle, retained);
            }
        }
        shed
    }

    /// The buffer and range of `handle`'s slab in the first part's first
    /// level, for tests.
    #[cfg(test)]
    pub(super) fn level_range(&self, handle: Handle) -> Option<(wgpu::Buffer, u32, u32)> {
        let PersistentWireArenaKind::Indexed(arenas) = &self.inner else {
            return None;
        };
        let level = arenas.first()?.levels.first()?;
        let slab = level.slabs.get(&handle)?;
        Some((level.inst_buf.clone(), slab.inst_off, slab.inst_len))
    }

    /// Bytes of the levels of detail kept, each buffer once.
    pub(super) fn level_gpu_bytes<'a>(
        &'a self,
        counter: &mut super::gpu_memory::ResourceCounter<'a>,
    ) -> u64 {
        let PersistentWireArenaKind::Indexed(arenas) = &self.inner else {
            return 0;
        };
        arenas
            .iter()
            .flat_map(|arena| &arena.levels)
            .map(|level| counter.buffer(&level.inst_buf))
            .sum()
    }

    /// Ask `pool` for the levels at `step` the parts lack, built from
    /// `wires`, the set this arena was built from, once every view of frame
    /// `now` has drawn. Only parts large enough to pay for a level, not while
    /// one of a part's levels is being built or the step was turned down, and
    /// only where the level would find room; the wires are found and thinned
    /// on the pool's thread.
    #[allow(clippy::too_many_arguments)]
    pub fn request_levels(
        &self,
        step: i32,
        wires: &std::sync::Arc<Vec<WireModel>>,
        pool: &super::wire_lod::LevelPool,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        now: super::wire_lod::Now,
    ) {
        let PersistentWireArenaKind::Indexed(arenas) = &self.inner else {
            return;
        };
        for arena in arenas {
            if arena.mesh_edge
                || arena.live_instances() < super::wire_lod::MIN_BASE_INSTANCES
                || !pool.base_wants(arena.lod_id, step)
            {
                continue;
            }
            // A level of the step stays while it was built from the arena as
            // it is, or still stands for every slab (a patch that only hid
            // or recoloured objects); an edit since gets it built again.
            let current = arena.levels.iter().any(|level| {
                level.step == step
                    && (level.gen == arena.patch_gen || !arena.level_cull(level).any_uncovered)
            });
            // Only where the level would find room by the rule it lands by:
            // drawn in this frame or the one before is in use (views of other
            // widgets may draw theirs after this one).
            if current
                || super::wire_lod::place(&arena.kept_levels(), step, now.frame.saturating_sub(1))
                    .is_err()
            {
                continue;
            }
            let started = crate::perf::enabled().then(iced::time::Instant::now);
            // Noted in any order: the pool's thread sorts them.
            let slabs: Vec<super::wire_lod::SlabSnap> = arena
                .slabs
                .iter()
                .filter(|(_, slab)| slab.geometry != 0)
                .map(|(handle, slab)| super::wire_lod::SlabSnap {
                    handle: *handle,
                    inst_off: slab.inst_off,
                    const_off: slab.const_off,
                    const_len: slab.const_len,
                    geometry: slab.geometry,
                })
                .collect();
            if let Some(started) = started {
                crate::perf_record!(
                    "[perf] wire-lod request base step={} slabs={} snapshot={:.1}ms",
                    step,
                    slabs.len(),
                    started.elapsed().as_secs_f64() * 1000.0,
                );
            }
            pool.push_base(
                arena.lod_id,
                arena.patch_gen,
                step,
                std::sync::Arc::downgrade(wires),
                slabs,
                arena.live_instances(),
                device,
                queue,
            );
        }
    }

    /// The instance ranges that can reach the view; `hidden` objects' slabs
    /// are left out (a viewport's frozen layers over a shared base arena).
    pub fn wire_gpus_visible(
        &self,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        clip_w: u32,
        clip_h: u32,
        hidden: Option<&rustc_hash::FxHashSet<Handle>>,
    ) -> Vec<WireGpu> {
        match &self.inner {
            PersistentWireArenaKind::Indexed(arenas) => arenas
                .iter()
                .flat_map(|arena| arena.wire_gpus_visible(view_rot, eye, clip_w, clip_h, hidden))
                .collect(),
            PersistentWireArenaKind::Packed(arena) => {
                arena.wire_gpus_visible(view_rot, eye, clip_w, clip_h)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::view::camera::{Camera, Projection};

    fn named(name: &str) -> WireModel {
        WireModel::solid_f64(
            name.to_string(),
            vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
            [1.0; 4],
            false,
        )
    }

    fn ranges_of(names: &[&str]) -> Option<Vec<(Handle, usize, usize)>> {
        let wires: Vec<WireModel> = names.iter().map(|name| named(name)).collect();
        let refs: Vec<&WireModel> = wires.iter().collect();
        handle_ranges(&refs)
    }

    #[test]
    fn chunked_slab_matches_rebased_patch_and_detects_a_changed_last_wire() {
        let line = named("42");
        let gap = WireModel::solid(
            "42".to_string(),
            vec![[0.0; 3], [f32::NAN; 3], [1.0; 3]],
            [1.0; 4],
            false,
        );
        let mut wires = vec![&line; WIRES_PER_CHUNK * 2 + 1];
        wires[WIRES_PER_CHUNK..2 * WIRES_PER_CHUNK].fill(&gap);
        let depth = crate::scene::slot_table::DrawDepthMap::from_iter([(42, [0.25, 0.125])]);
        let content = |offset, wires: &[&WireModel]| {
            let mut instances = Vec::new();
            let mut consts = Vec::new();
            let id = slab_content(wires.chunks(WIRES_PER_CHUNK).map(|part| {
                let start = offset + consts.len() as u32;
                append_chunk(part, &depth, false, start, &mut instances, &mut consts)
            }));
            assert_eq!(instances.len(), WIRES_PER_CHUNK + 1);
            assert_eq!(
                instances.last().unwrap().wire_id,
                offset + 2 * WIRES_PER_CHUNK as u32
            );
            assert_eq!(consts.len(), wires.len());
            id
        };
        let original = content(17, &wires);
        assert_eq!(original, content(0, &wires));
        let mut changed = named("42");
        changed.color[3] = 0.25;
        *wires.last_mut().unwrap() = &changed;
        assert_ne!(original, content(0, &wires));
    }

    /// A drawing with a geographic location has one marker wire with no
    /// entity handle in its name. It must not stop the ranges of the others.
    #[test]
    fn a_marker_wire_gets_a_range_of_its_own() {
        let ranges = ranges_of(&["10", "10", "11", "geomarker-77"]).expect("ranges");
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[0], (Handle::new(10), 0, 2));
        assert_eq!(ranges[1], (Handle::new(11), 2, 3));
        let (key, start, end) = ranges[2];
        assert_eq!((start, end), (3, 4));
        assert!(is_fixed_run_key(key), "the marker's key is not a handle");
        assert!(!is_fixed_run_key(Handle::new(10)));
        assert!(!is_fixed_run_key(Handle::new(77)));
    }

    /// Wires with no handle that follow each other are one run; runs that
    /// an entity separates have different keys, so no slab replaces another.
    #[test]
    fn marker_runs_have_different_keys() {
        let ranges =
            ranges_of(&["geomarker-5", "camera-6", "camera-6", "20", "camera-7"]).expect("ranges");
        assert_eq!(ranges.len(), 3);
        assert_eq!((ranges[0].1, ranges[0].2), (0, 3));
        assert_eq!(ranges[1], (Handle::new(20), 3, 4));
        assert_eq!((ranges[2].1, ranges[2].2), (4, 5));
        assert_eq!(ranges[0].0, Handle::new(u64::MAX));
        assert_eq!(ranges[2].0, Handle::new(u64::MAX - 1));
    }

    /// The fixed-run keys are the top `FIXED_RUN_KEYS` values and no others.
    #[test]
    fn the_fixed_run_keys_are_only_the_top_of_the_range() {
        assert!(is_fixed_run_key(Handle::new(u64::MAX)));
        assert!(is_fixed_run_key(Handle::new(u64::MAX - FIXED_RUN_KEYS + 1)));
        assert!(!is_fixed_run_key(Handle::new(u64::MAX - FIXED_RUN_KEYS)));
        assert!(!is_fixed_run_key(Handle::new(1 << 40)));
        assert!(!is_fixed_run_key(Handle::new(0)));
    }

    #[test]
    fn a_set_of_markers_only_and_an_empty_set_have_ranges() {
        assert_eq!(ranges_of(&[]).expect("ranges").len(), 0);
        let ranges = ranges_of(&["geomarker-1"]).expect("ranges");
        assert_eq!(ranges.len(), 1);
        assert_eq!((ranges[0].1, ranges[0].2), (0, 1));
    }

    /// The ranges of a set with no marker wire are as before.
    #[test]
    fn entity_wires_keep_their_handles_as_keys() {
        let ranges = ranges_of(&["3", "3", "4", "5", "5", "5"]).expect("ranges");
        assert_eq!(
            ranges,
            vec![
                (Handle::new(3), 0, 2),
                (Handle::new(4), 2, 3),
                (Handle::new(5), 3, 6)
            ]
        );
    }

    /// A handle in the range of the fixed-run keys could take a marker's
    /// slab; such a set keeps the batched path, as an unnamed wire did before.
    #[test]
    fn a_handle_in_the_range_of_the_fixed_keys_gives_no_ranges() {
        let high = u64::MAX.to_string();
        assert!(ranges_of(&["10", "geomarker-1", &high]).is_none());
        assert!(ranges_of(&["10", &high]).is_some());
    }

    #[test]
    fn wire_partition_excludes_blocks_and_preserves_mixed_run_edges() {
        let line = WireModel {
            name: "line".into(),
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: vec![[0.0; 3], [1.0, 0.0, 0.0]].into(),
                ..crate::scene::WireGeom::default()
            }),
            ..Default::default()
        };
        let mesh = WireModel {
            name: "mesh".into(),
            fill_is_3d: true,
            ..line.clone()
        };
        let block = WireModel {
            render_instance: Some(Box::new(crate::scene::model::instance_model::RenderInstance {
                source_id: 1,
                translation: [0.0; 3],
            })),
            ..line.clone()
        };
        let block_mesh = WireModel {
            fill_is_3d: true,
            ..block.clone()
        };
        let hidden = WireModel {
            display_visible: false,
            ..line.clone()
        };
        let wires = [block, line, block_mesh, mesh, hidden, WireModel::default()];
        let (regular, edges) = split_wires(&wires);
        assert_eq!(
            regular.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
            ["line"]
        );
        assert_eq!(
            edges.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
            ["mesh"]
        );
    }

    fn slab() -> Slab {
        Slab {
            inst_off: 100,
            inst_len: 10,
            const_off: 20,
            const_len: 2,
            bounds: RunBounds {
                aabb: [0.0; 4],
                z: [0.0; 2],
            },
            base_depth: 0.0,
            content: 0,
            geometry: 0,
        }
    }

    #[test]
    fn terminal_slab_can_grow_without_relocating_the_arena() {
        assert!(can_resize_terminal_slab(
            &slab(),
            110,
            22,
            1000,
            100,
            18,
            3,
            1,
        ));
    }

    #[test]
    fn non_terminal_or_batched_resize_uses_clean_fallback() {
        assert!(!can_resize_terminal_slab(
            &slab(),
            111,
            22,
            1000,
            100,
            18,
            3,
            1,
        ));
        assert!(!can_resize_terminal_slab(
            &slab(),
            110,
            22,
            1000,
            100,
            18,
            3,
            2,
        ));
    }

    #[test]
    fn packed_terminal_resize_obeys_order_and_capacity() {
        assert!(can_resize_packed_terminal_slab(&slab(), 110, 1000, 18, 1,));
        assert!(!can_resize_packed_terminal_slab(&slab(), 111, 1000, 18, 1,));
        assert!(!can_resize_packed_terminal_slab(&slab(), 110, 117, 18, 1,));
        assert!(!can_resize_packed_terminal_slab(&slab(), 110, 1000, 18, 2,));
    }

    #[test]
    fn tombstones_use_the_shader_discard_sentinel() {
        assert!(blank_const().pattern_length < 0.0);
        assert!(blank_packed_instance().pattern_length < 0.0);
    }

    #[test]
    fn partition_wires_partitions_preview_analytical_curves() {
        use crate::scene::model::wire_model::TangentGeom;
        let mut circle_preview = WireModel::default();
        circle_preview
            .tangent_geoms
            .push(TangentGeom::PlanarCircle {
                center: [1.0, 2.0, 3.0],
                axis_x: [1.0, 0.0, 0.0],
                axis_y: [0.0, 1.0, 0.0],
                radius: 10.0,
            });

        let mut arc_preview = WireModel::default();
        arc_preview.tangent_geoms.push(TangentGeom::Arc {
            center: [4.0, 5.0, 6.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 8.0,
            start_angle: 0.1,
            end_angle: 2.0,
        });

        let mut ellipse_preview = WireModel::default();
        ellipse_preview
            .tangent_geoms
            .push(TangentGeom::PlanarEllipse {
                center: [7.0, 8.0, 9.0],
                major_axis: [5.0, 0.0, 0.0],
                normal: [0.0, 0.0, 1.0],
                minor_axis_ratio: 0.6,
                start_param: 0.0,
                end_param: std::f64::consts::TAU,
            });

        let mut regular_line = WireModel::default();
        regular_line.points.push([0.0, 0.0, 0.0]);
        regular_line.points.push([1.0, 1.0, 1.0]);

        let wires = vec![circle_preview, arc_preview, ellipse_preview, regular_line];
        let depth_map = crate::scene::slot_table::DrawDepthMap::default();
        let partitioned = partition_wires(&wires, &depth_map);

        assert_eq!(partitioned.circle_instances.len(), 2);
        assert_eq!(partitioned.ellipse_instances.len(), 1);
        assert_eq!(partitioned.regular.len(), 1);
    }

    #[test]
    fn stubbed_analytical_curve_keeps_its_draw_pipeline_and_owner() {
        use crate::display::instance_model::stub_wire;
        use crate::scene::model::wire_model::TangentGeom;

        let mut wire = WireModel::default();
        wire.set_depth_override(Some(0.25));
        wire.tangent_geoms.push(TangentGeom::PlanarCircle {
            center: [1_000_000.125, 2.0, 3.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 10.0,
        });
        let mut stub = stub_wire(
            std::sync::Arc::new(vec![wire]),
            [0.0, 0.0, 1.0, 1.0],
            [10.01, -20.0, -3.0],
            0.125,
        );
        stub.name = "42".to_owned().into();
        let depth_map = [(42, [0.5, 0.25])].into_iter().collect();
        let wires = [stub];
        let partitioned = partition_wires(&wires, &depth_map);
        assert!(partitioned.regular.is_empty());
        assert!(partitioned.instanced.is_empty());
        assert_eq!(partitioned.circle_owners, [Handle::new(42)]);
        let [circle] = partitioned.circle_instances.as_slice() else {
            panic!("expected one analytical circle");
        };
        let x = f64::from(circle.center_high[0]) + f64::from(circle.center_low[0]);
        assert!((x - 1_000_010.135).abs() < 1e-8);
        assert_eq!(circle.center_high[1..], [-18.0, 0.0]);
        assert_eq!(circle.params[2], 0.59375);
    }

    #[test]
    fn patterned_circle_and_arc_stay_in_regular_wire_pipeline() {
        use crate::scene::model::wire_model::TangentGeom;

        let mut circle = WireModel::default();
        circle.points = vec![[10.0, 0.0, 0.0], [0.0, 10.0, 0.0], [-10.0, 0.0, 0.0]].into();
        circle.tangent_geoms.push(TangentGeom::PlanarCircle {
            center: [0.0, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 10.0,
        });
        circle.set_dash_pattern(1.0, [0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

        let mut arc = WireModel::default();
        arc.points = vec![[10.0, 0.0, 0.0], [7.0, 7.0, 0.0], [0.0, 10.0, 0.0]].into();
        arc.tangent_geoms.push(TangentGeom::Arc {
            center: [0.0, 0.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 10.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::FRAC_PI_2,
        });
        arc.set_dash_pattern(1.0, [0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);

        let wires = vec![circle, arc];
        let depth_map = crate::scene::slot_table::DrawDepthMap::default();
        let partitioned = partition_wires(&wires, &depth_map);

        assert_eq!(
            partitioned.circle_instances.len(),
            0,
            "patterned circular curves must not use the analytical circle path"
        );
        assert_eq!(
            partitioned.regular.len(),
            2,
            "patterned circle and arc must fall back to the regular dashed-wire path"
        );
    }

    #[test]
    fn partition_wires_partitions_thick_and_tapered_arcs() {
        use crate::scene::model::wire_model::TangentGeom;

        // Wide arc with pick triangles
        let mut wide_arc = WireModel::default();
        wide_arc.tangent_geoms.push(TangentGeom::Arc {
            center: [10.0, 20.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 25.0,
            start_angle: 0.0,
            end_angle: std::f64::consts::PI,
        });
        wide_arc.world_width = 8.0;
        wide_arc.pick_tris = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        wide_arc.pick_tris_low = vec![[0.0; 3]; 3];

        // Tapered arc
        let mut tapered_arc = WireModel::default();
        tapered_arc.tangent_geoms.push(TangentGeom::Arc {
            center: [50.0, 60.0, 0.0],
            axis_x: [1.0, 0.0, 0.0],
            axis_y: [0.0, 1.0, 0.0],
            radius: 15.0,
            start_angle: 0.5,
            end_angle: 2.5,
        });
        tapered_arc.world_width = 10.0;
        tapered_arc.taper_widths = vec![2.0, 10.0];

        let wires = vec![wide_arc, tapered_arc];
        let depth_map = crate::scene::slot_table::DrawDepthMap::default();
        let partitioned = partition_wires(&wires, &depth_map);

        assert_eq!(partitioned.circle_instances.len(), 2);
        assert_eq!(partitioned.regular.len(), 0);
        assert_eq!(partitioned.circle_instances[0].start_width, 8.0);
        assert_eq!(partitioned.circle_instances[0].params[3], 8.0);
        assert_eq!(partitioned.circle_instances[1].start_width, 2.0);
        assert_eq!(partitioned.circle_instances[1].params[3], 10.0);
    }

    fn plan_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
        let mut cam = Camera::default();
        cam.target = target;
        cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        (cam.view_proj_rte(bounds), cam.eye())
    }

    fn tilted_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
        let mut cam = Camera::default();
        cam.target = target;
        cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
        cam.rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, -0.9, 0.0, 0.5);
        cam.projection = Projection::Perspective;
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        (cam.view_proj_rte(bounds), cam.eye())
    }

    /// The chunked cull keeps exactly the ranges a per-slab cull keeps, in
    /// plan, tilted, perspective and front views, near and far, with slabs in
    /// drawing order along a path, scattered ones, empty ones, gaps in the
    /// buffer and slabs with no finite bounds.
    #[test]
    fn the_chunked_cull_keeps_what_a_per_slab_cull_keeps() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut slabs = Vec::new();
        let mut offset = 0u32;
        for index in 0..5_000u32 {
            let len = (next() * 6.0) as u32;
            // Drawn along a path, as survey points and polylines are, with
            // every twentieth slab thrown somewhere else.
            let (x, y) = if index % 20 == 7 {
                (next() * 20_000.0 - 10_000.0, next() * 20_000.0 - 10_000.0)
            } else {
                (index as f64 * 3.0 - 7_500.0, (index as f64 * 0.01).sin() * 400.0)
            };
            let size = next() * 8.0;
            let aabb = if index % 997 == 3 {
                [f32::NEG_INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::INFINITY]
            } else {
                [x as f32, y as f32, (x + size) as f32, (y + size) as f32]
            };
            let z = if index % 3 == 0 {
                [0.0, 0.0]
            } else {
                [-(next() * 5.0) as f32, (next() * 5.0) as f32]
            };
            slabs.push(cull_entry(offset, len, aabb, z));
            // Tombstones and hidden runs leave gaps between live slabs.
            offset += len + u32::from(index % 11 == 0) * 4;
        }
        // The arena hands its slabs over in map order.
        let mut shuffled = slabs.clone();
        shuffled.reverse();
        let index = WireCullIndex::new(shuffled.iter().copied());

        let views = [
            plan_camera(glam::DVec3::ZERO, 20_000.0),
            plan_camera(glam::DVec3::ZERO, 2_000.0),
            plan_camera(glam::DVec3::new(-6_000.0, 100.0, 0.0), 300.0),
            plan_camera(glam::DVec3::new(4_000.0, -300.0, 0.0), 40.0),
            plan_camera(glam::DVec3::new(90_000.0, 0.0, 0.0), 10.0),
            tilted_camera(glam::DVec3::ZERO, 3_000.0),
            tilted_camera(glam::DVec3::new(2_000.0, 0.0, 0.0), 200.0),
            perspective_camera(5_000.0),
            perspective_camera(50.0),
            front_camera(glam::DVec3::ZERO, 1_000.0),
        ];
        let mut kept_some = 0;
        for (number, (view, eye)) in views.into_iter().enumerate() {
            let chunked = index.visible(view, eye, 800, 600);
            kept_some += usize::from(!chunked.is_empty());
            assert_eq!(
                chunked,
                visible_wire_ranges(slabs.iter().copied(), view, eye, 800, 600),
                "view {number}",
            );
        }
        assert!(kept_some >= 8, "most views must keep something to compare");
    }

    fn cull_entry(inst_off: u32, inst_len: u32, aabb: [f32; 4], z: [f32; 2]) -> WireCullSlab {
        WireCullSlab {
            inst_off,
            inst_len,
            aabb,
            z,
        }
    }

    fn front_camera(target: glam::DVec3, half_height: f64) -> (glam::Mat4, glam::DVec3) {
        let mut cam = Camera::default();
        cam.target = target;
        cam.distance = (half_height / (cam.fov_y * 0.5).tan() as f64) as f32;
        cam.rotation = glam::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        cam.projection = Projection::Orthographic;
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        (cam.view_proj_rte(bounds), cam.eye())
    }

    /// A perspective view from `(0, 0, eye_z)` looking down at the XY plane.
    fn perspective_camera(eye_z: f64) -> (glam::Mat4, glam::DVec3) {
        let mut cam = Camera::default();
        cam.target = glam::DVec3::ZERO;
        cam.rotation = glam::Quat::IDENTITY;
        cam.distance = eye_z as f32;
        cam.projection = Projection::Perspective;
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        (cam.view_proj_rte(bounds), cam.eye())
    }

    #[test]
    fn visible_wire_ranges_culls_plan_view_slabs_outside_the_viewport() {
        let (view, eye) = plan_camera(glam::DVec3::ZERO, 100.0);
        let slabs = [
            cull_entry(0, 10, [-10.0, -10.0, 10.0, 10.0], [0.0, 0.0]),
            cull_entry(10, 10, [5_000.0, 5_000.0, 5_010.0, 5_010.0], [0.0, 0.0]),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10)]
        );
    }

    #[test]
    fn visible_wire_ranges_merges_slabs_that_touch_in_submission_order() {
        let (view, eye) = plan_camera(glam::DVec3::ZERO, 100_000.0);
        let slabs = [
            cull_entry(40, 10, [-90.0, 0.0, -80.0, 10.0], [0.0, 0.0]),
            cull_entry(0, 10, [0.0, 0.0, 10.0, 10.0], [0.0, 0.0]),
            cull_entry(20, 20, [20.0, 0.0, 30.0, 10.0], [0.0, 0.0]),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10), (20, 50)]
        );
    }

    #[test]
    fn non_plan_views_cull_slabs_outside_the_frustum() {
        let (view, eye) = tilted_camera(glam::DVec3::ZERO, 500.0);
        let slabs = [
            cull_entry(0, 10, [-10.0, -10.0, 10.0, 10.0], [-1.0, 1.0]),
            cull_entry(
                10,
                10,
                [500_000.0, 500_000.0, 500_010.0, 500_010.0],
                [0.0, 0.0],
            ),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10)]
        );
    }

    #[test]
    fn elevated_wires_stay_drawn_in_a_front_view() {
        let (view, eye) = front_camera(glam::DVec3::new(0.0, 0.0, 50.0), 10.0);
        let slabs = [
            // The footprint alone sits far below this view; the wires span
            // z 40..60, which is what the camera sees.
            cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [40.0, 60.0]),
            cull_entry(10, 10, [5_000.0, -5.0, 5_010.0, 5.0], [40.0, 60.0]),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10)]
        );
    }

    #[test]
    fn front_view_tests_the_whole_depth_extent() {
        let (view, eye) = front_camera(glam::DVec3::new(0.0, 0.0, 50.0), 10.0);
        let slabs = [
            // Its near face is 50 units below the view; the far face is the
            // only part on screen.
            cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [0.0, 60.0]),
            // Entirely above the view.
            cull_entry(10, 10, [-5.0, -5.0, 5.0, 5.0], [100.0, 120.0]),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10)]
        );
    }

    #[test]
    fn perspective_view_keeps_boxes_that_cross_the_eye_plane() {
        let (view, eye) = perspective_camera(100.0);
        let slabs = [
            // Crosses the eye plane: the far corners mirror on screen, so the
            // box cannot be bounded and must stay drawn (#64).
            cull_entry(0, 10, [-5.0, -5.0, 5.0, 5.0], [30.0, 200.0]),
            // Entirely behind the eye.
            cull_entry(10, 10, [-5.0, -5.0, 5.0, 5.0], [200.0, 210.0]),
            // In front of it, filling the view.
            cull_entry(20, 10, [-5.0, -5.0, 5.0, 5.0], [-5.0, 5.0]),
            // Straddles it too, but its footprint is far off screen: still
            // kept, because no bound can say where the mirrored part lands.
            cull_entry(50, 10, [5_000.0, 5_000.0, 5_010.0, 5_010.0], [30.0, 200.0]),
        ];
        assert_eq!(
            visible_wire_ranges(slabs.into_iter(), view, eye, 800, 600),
            vec![(0, 10), (20, 30), (50, 60)]
        );
    }
}
