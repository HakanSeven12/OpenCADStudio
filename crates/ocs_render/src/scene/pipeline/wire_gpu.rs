// Wire GPU buffers — instanced quad rendering for thick lines.
//
// Each segment [A→B] is one INSTANCE; the vertex shader expands a 6-vertex
// unit quad whose corners are derived from `@builtin(vertex_index)`. This
// cuts upload bandwidth by ~6.5× versus the old layout (which duplicated
// the segment payload across six vertex records).
//
// NaN sentinel: text glyphs pack multiple disconnected strokes into one
// WireModel, separated by [NaN, NaN, NaN] points. Segments where either
// endpoint contains NaN are silently skipped during emission.
//
// Instance layout (step_mode = Instance):
//   pos_a          [f32; 3]   — segment start (high half, world / offset-relative)
//   pos_a_low      [f32; 3]   — segment start low residual (double-single pair)
//   pos_b          [f32; 3]   — segment end (high)
//   pos_b_low      [f32; 3]   — segment end low residual
//   color          [u8;  4]   — RGBA, Unorm8x4 → vec4<f32> in shader
//   distance_a     f32        — arc-length at endpoint A
//   distance_b     f32        — arc-length at endpoint B
//   half_width     f32        — half line width in pixels
//   pattern_length f32        — dash pattern total length
//   pat0           [f32; 4]   — pattern elements 0-3
//   pat1           [f32; 4]   — pattern elements 4-7
//   draw_depth     f32        — normalized draw-order depth bias
// The high+low pair encodes the f64 source so the relative-to-eye shader
// stays precise at UTM-scale coordinates and after a cross-drawing paste.

use super::analytic_slots::BlockSlot;
use crate::scene::model::wire_model::DashClosure;
use crate::scene::model::wire_model::WireModel;
use iced::wgpu;
pub use crate::entities::common::MITER_LIMIT;

/// Allocate a VERTEX buffer and fill it through the queue.
///
/// This used to map at creation to skip the staging copy. Mapping panics on
/// the invalid buffer an out-of-memory device returns, and that panic aborts
/// the process from inside iced's redraw, so the staging copy is the price of
/// a session that survives a failed allocation. Chunking keeps the transient
/// staging cost bounded. See `super::gpu_upload`.
fn instance_buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    data: &[T],
) -> wgpu::Buffer {
    // COPY_SRC: a related viewport content copies it on the GPU.
    upload_instances(device, queue, label, data, wgpu::BufferUsages::empty())
}

fn upload_instances<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &str,
    data: &[T],
    more: wgpu::BufferUsages,
) -> wgpu::Buffer {
    super::gpu_upload::upload_buffer(
        device,
        queue,
        label,
        data,
        wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_SRC | more,
    )
}

// ── Instance layout ───────────────────────────────────────────────────────

// ── Storage path: slim per-segment instance + shared constants ──────────────
//
// Every segment of a wire used to carry the wire's color / line-weight / dash
// pattern / draw-depth (~44 B) on each instance — re-fetched once per segment
// even though it's constant along the wire. On native we hoist those into a
// per-wire `WireConst` storage buffer indexed by `wire_id`, so the instance
// keeps only the per-segment data (endpoints + arc-length distances). Cuts the
// instance from 104 B to one 64-byte cache line and removes the redundant
// per-segment re-fetch of the shared constants. WebGL2 has no vertex-stage
// storage buffers, so the compatibility path keeps the self-contained fat
// instance.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireInstance {
    pub pos_a: [f32; 3],
    pub pos_a_low: [f32; 3],
    pub pos_b: [f32; 3],
    pub pos_b_low: [f32; 3],
    pub distance_a: f32,
    pub distance_b: f32,
    /// Index into the per-wire `WireConst` storage buffer (group 1).
    pub wire_id: u32,
    /// Endpoint width / the per-wire maximum width, normalized by the vertex
    /// fetch unit. `[0, 0]` means use the constant width. Ratios retain the
    /// full f32 world-width scale in `WireConst` while making every instance
    /// exactly one 64-byte cache line. A constant-width band carries its
    /// joint miters (`band_miters`) here instead, and a thin wire its dash run's
    /// layout (`run_total_slots`).
    pub taper_ratio: [i16; 2],
}

impl WireInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        // Must match `InstanceIn` in wire_indexed.wgsl.
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, pos_a) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, pos_b) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, pos_a_low) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, pos_b_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, distance_a) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, distance_b) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, wire_id) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Uint32,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(WireInstance, taper_ratio) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Sint16x2,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<WireInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

/// Per-wire constants shared by every segment of a wire (storage path). std430
/// layout: three vec4, eight scalars, then three vec4 = 128 B, matching `WireConst` in
/// wire_indexed.wgsl. `align_total` carries a band's run layout (see
/// `wire_distances`); a thin wire's segments carry their own.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct WireConst {
    pub color: [f32; 4],
    pub pat0: [f32; 4],
    pub pat1: [f32; 4],
    pub half_width: f32,
    pub pattern_length: f32,
    pub draw_depth: f32,
    /// How the view's background resolves `color` (see [`bg_rule_of`]); 0
    /// draws it as it is.
    pub bg_rule: f32,
    pub align_total: f32,
    /// World-space half-width for a wide-polyline band. `0.0` = a normal wire
    /// (uses `half_width`, screen pixels). Non-zero = the vertex shader expands
    /// the quad by `world_half_width / world_per_pixel` so the band tracks zoom
    /// in drawing units.
    pub world_half_width: f32,
    pub is_tapered: f32,
    /// Non-zero hides every segment of the wire: arena slabs of hidden
    /// entities stay resident and are collapsed by the vertex shader.
    pub hidden: f32,
    /// Point-marker origin as a double-single pair. `marker_normal_scale.w`
    /// stores the viewport-height percentage; zero disables marker scaling.
    pub marker_origin_high: [f32; 4],
    pub marker_origin_low: [f32; 4],
    pub marker_normal_scale: [f32; 4],
}

impl WireConst {
    /// Bind-group layout for the per-wire storage buffer (group 1 of the wire /
    /// xray pipelines). Read-only storage, visible to the vertex stage.
    pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("wire_const.bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
    }
}

// ── Packed compatibility instance (no vertex-stage storage) ────────────────
//
// Selected at runtime for devices whose storage-buffer limits are insufficient,
// or when --compat-renderer is set.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PackedWireInstance {
    pub pos_a: [f32; 3],
    pub pos_a_low: [f32; 3],
    pub pos_b: [f32; 3],
    pub pos_b_low: [f32; 3],
    /// RGBA packed as `Unorm8x4` — the vertex shader receives a `vec4<f32>`
    /// in [0, 1] after the GPU does the conversion. 8 bits per channel is
    /// indistinguishable from f32 at 8-bit display output.
    pub color: [u8; 4],
    pub distance_a: f32,
    pub distance_b: f32,
    pub half_width: f32,
    pub pattern_length: f32,
    pub pat0: [f32; 4],
    pub pat1: [f32; 4],
    /// Normalized draw-order depth in (0,1); applied as a small clip-z bias
    /// in the shader so this wire orders against other entity types.
    pub draw_depth: f32,
    pub _reserved: f32,
    /// A band's run layout (see `wire_distances`).
    pub align_total: f32,
    /// World-space half-width for a wide-polyline band (see `WireConst`). `0.0`
    /// = a normal wire (uses `half_width`, screen pixels).
    pub world_half_width: f32,
    /// Per-endpoint world half-width for a tapered band (0 = use the constant
    /// `world_half_width`). The shader interpolates across the segment.
    pub world_hw_a: f32,
    pub world_hw_b: f32,
    pub marker_origin_high: [f32; 4],
    pub marker_origin_low: [f32; 4],
    pub marker_normal_scale: [f32; 4],
}

impl PackedWireInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        // Offsets come from the struct layout (must match the shader location
        // indices in wire.wgsl). Scalars ride in PACKED vec4/vec2 attributes —
        // WebGL2 / WebGPU cap vertex attributes at 16 and the one-scalar-per-
        // location layout had grown to 17, so the pipeline failed to build and
        // the web viewport drew no lines at all (#414). The struct fields are
        // laid out so each packed group is contiguous.
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pos_a) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pos_b) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, color) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Unorm8x4,
            },
            // dists = (distance_a, distance_b, half_width, pattern_length)
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, distance_a) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pat0) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pat1) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
            // misc = (draw_depth, reserved, align_total, world_half_width)
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, draw_depth) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pos_a_low) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, pos_b_low) as u64,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32x3,
            },
            // taper = (world_hw_a, world_hw_b)
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, world_hw_a) as u64,
                shader_location: 9,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, marker_origin_high) as u64,
                shader_location: 10,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, marker_origin_low) as u64,
                shader_location: 11,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(PackedWireInstance, marker_normal_scale) as u64,
                shader_location: 12,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<PackedWireInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

/// Wire and hatch pipelines switch together: the fast path uses storage
/// buffers; the compatibility path carries wire constants in packed vertex
/// attributes and hatch data in a texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirePipelineMode {
    IndexedStorage,
    Packed,
}

fn select_pipeline(
    capabilities: super::device_capabilities::DeviceCapabilities,
    forced: bool,
) -> WirePipelineMode {
    if forced || !capabilities.supports_wire_storage() {
        WirePipelineMode::Packed
    } else {
        WirePipelineMode::IndexedStorage
    }
}

impl WirePipelineMode {
    pub fn select(
        capabilities: super::device_capabilities::DeviceCapabilities,
        forced: bool,
    ) -> Self {
        select_pipeline(capabilities, forced)
    }

    pub fn uses_storage(self) -> bool {
        match self {
            Self::IndexedStorage => true,
            Self::Packed => false,
        }
    }

    pub fn layout<'a>(self) -> wgpu::VertexBufferLayout<'a> {
        match self {
            Self::IndexedStorage => WireInstance::layout(),
            Self::Packed => PackedWireInstance::layout(),
        }
    }
}

// ── GPU handle ────────────────────────────────────────────────────────────

#[derive(Clone)]
pub struct WireGpu {
    pub instance_buffer: wgpu::Buffer,
    /// First instance in a shared arena buffer. Standalone buffers start at 0.
    pub first_instance: u32,
    pub instance_count: u32,
    /// `true` when the source `WireModel` also carries `fill_tris`
    /// (i.e. it is a 3D mesh face — PolyfaceMesh / PolygonMesh — whose
    /// outline lives in `points`). The wire pass skips these instances
    /// in shaded modes so the surface reads as a clean solid; pure
    /// wireframe / HiddenLine / *WithEdges modes draw them.
    pub is_3d_mesh_edge: bool,
    /// Per-wire constants for this chunk (group 1); packed instances carry them inline.
    pub const_bind_group: Option<std::sync::Arc<wgpu::BindGroup>>,
    pub(super) const_buffer: Option<wgpu::Buffer>,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockWireVertex {
    pub pos_a: [f32; 3],
    pub pos_a_low: [f32; 3],
    pub pos_b: [f32; 3],
    pub pos_b_low: [f32; 3],
    pub distances: [f32; 2],
    pub taper_ratio: [i16; 2],
    /// The line's rank among its block's members. A placement's draw depth
    /// is its base plus this rank times its slot width (`BlockWireInstance::
    /// depth`), so every line of one definition shares one placement record.
    pub rank: f32,
}

impl BlockWireVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, pos_a) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, pos_b) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, pos_a_low) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, pos_b_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, distances) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, taper_ratio) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Sint16x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireVertex, rank) as u64,
                shader_location: 9,
                format: wgpu::VertexFormat::Float32,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockWireInstance {
    pub translation: [f32; 3],
    pub translation_low: [f32; 3],
    /// The placement's draw depth as base and slot width: a line of rank `r`
    /// in its block draws at `depth[0] + r * depth[1]` (see [`BlockRef::depth_parts`]).
    pub depth: [f32; 2],
    /// Rows of the turn (scale, mirror) applied to the block's points before
    /// `translation`; the identity for a plain move.
    pub linear: [[f32; 3]; 3],
}

/// `BlockWireInstance::linear` of a plain move.
pub const IDENTITY_ROWS: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl BlockWireInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, translation) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, translation_low) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, depth) as u64,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, linear) as u64,
                shader_location: 10,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, linear) as u64 + 12,
                shader_location: 11,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockWireInstance, linear) as u64 + 24,
                shader_location: 12,
                format: wgpu::VertexFormat::Float32x3,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

/// One packed upload shared by many block definitions.
///
/// A drawing of block-heavy plan content reaches thousands of definitions, and
/// a buffer per definition is what runs a device out of memory: the payloads
/// are a few hundred bytes each, but every allocation costs a page of its own —
/// on D3D12 enough of them to exhaust a 6 GB card at 12 MB of actual geometry.
/// So the definitions share one buffer set: their constants in one uniform
/// buffer addressed by dynamic offset, their segments in one geometry buffer
/// addressed by `first_vertex`, and their placements in one instance buffer
/// addressed by `first_instance`.
pub struct BlockArena {
    /// Packed mode only; `None` in storage mode, where the segments reach the
    /// shader through `bind_group` instead.
    pub vertex_buffer: Option<wgpu::Buffer>,
    pub instance_buffer: wgpu::Buffer,
    pub bind_group: std::sync::Arc<wgpu::BindGroup>,
    /// Device bytes of the three buffers, for the live-memory report.
    pub bytes: u64,
    /// The records the arena draws, kept to build its levels of detail; the
    /// copy of a viewport that freezes layers shares them.
    pub lod: Option<std::sync::Arc<super::wire_lod::BlockArenaLod>>,
    pub(super) draw_bounds: Option<BlockDrawBounds>,
    /// The small neighbouring batches one command draws (`block_runs`).
    pub(super) runs: Option<super::block_runs::BlockRuns>,
}

#[derive(Clone)]
pub struct BlockWireGpu {
    pub arena: std::sync::Arc<BlockArena>,
    /// First vertex of this definition's slice of the arena. The shader reads
    /// `vertex_index / 6` as the segment index and `vertex_index % 6` as the
    /// quad corner, so a slice that starts a whole number of segments in needs
    /// no shader change — the arithmetic lands on the right record either way.
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub first_instance: u32,
    pub instance_count: u32,
    /// Byte offset of this definition's `WireConst` in the arena's uniform
    /// buffer, passed as the bind group's dynamic offset.
    pub const_offset: u32,
    pub is_3d_mesh_edge: bool,
    /// The records of the first definition this batch draws. The buffers are
    /// rebuilt every build, so this is what tells a cache hit from a
    /// re-emission.
    pub geometry: std::sync::Arc<BlockGeometryRecords>,
    /// This batch's index among its arena's (`BlockArenaLod`), for the range
    /// a level of detail draws it with.
    pub lod_batch: u32,
}

/// Binding 0 is the definition's constants, one dynamic-offset slice of the
/// arena's uniform buffer. In storage mode binding 1 carries the arena's
/// segments, which every definition in it indexes through `first_vertex`.
pub fn block_const_bind_group_layout(
    device: &wgpu::Device,
    uses_storage: bool,
) -> wgpu::BindGroupLayout {
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: true,
            min_binding_size: std::num::NonZeroU64::new(std::mem::size_of::<WireConst>() as u64),
        },
        count: None,
    }];
    if uses_storage {
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        });
    }
    crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
        label: Some("block_wire_const.bgl"),
        entries: &entries,
    })
}

/// Expand one `WireModel` into its per-segment instance stream (1 instance per
/// finite segment). Pulled out so both the single-wire and batched paths share
/// the same emission logic, and so the batched path can `par_iter` across
/// wires on cold open.
pub(super) fn pack_color(color: [f32; 4]) -> [u8; 4] {
    [
        (color[0].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (color[1].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (color[2].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        (color[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
    ]
}

/// How a wire lays out its dash pattern, per run. See [`wire_distances`].
#[derive(Default)]
pub struct WireDashes {
    /// Cumulative arc-length per point, restarting with each run.
    pub dists: Vec<f32>,
    /// Per point, the layout of the segment starting there: above zero an
    /// "A"-aligned run of that length, below zero a closed path of that length,
    /// and zero a pattern tiled from the distance.
    pub run_totals: Vec<f32>,
}

/// The dash layout of a wire. Shared by the wasm and native emission paths and
/// PDF dash materialization; the end dashes themselves are worked out at the
/// current linetype scale (`aligned_end_dash`, and `dash_layout.wgsl`).
///
/// AutoCAD-style linetypes are implicitly `A` (aligned): a dashed line must
/// begin AND end on a solid dash, keeping the interior dashes at their nominal
/// length and stretching/shrinking only the two end dashes symmetrically to
/// absorb the leftover (so parallel lines share an identical interior). Each run
/// of a wire aligns on its own: a polyline without PLINEGEN restarts at every
/// vertex, and a batched block wire holds one run per member.
pub fn wire_distances(wire: &WireModel) -> WireDashes {
    let n = wire.points.len();
    let pat_len = wire.pattern_length();
    if pat_len <= 1e-6 || n < 2 {
        return WireDashes::default();
    }
    let pattern = wire.pattern();
    let explicit = wire.pattern_stations.len() > n;
    let (mut dists, has_break, total) = if explicit {
        (
            wire.pattern_stations[..n].to_vec(),
            !wire.plinegen,
            wire.pattern_stations[n],
        )
    } else {
        let mut dists = vec![0.0_f32; n];
        let mut has_break = false;
        // Accumulate arc-length in f64 from double-single deltas (high + low).
        let mut acc = 0.0_f64;
        for i in 1..n {
            let p = wire.points[i - 1];
            let q = wire.points[i];
            if !p[0].is_finite() || !q[0].is_finite() {
                has_break = true;
                if !wire.plinegen && !p[0].is_finite() && q[0].is_finite() {
                    acc = 0.0;
                }
                dists[i] = acc as f32;
            } else {
                let pl = wire.points_low.get(i - 1).unwrap_or([0.0; 3]);
                let ql = wire.points_low.get(i).unwrap_or([0.0; 3]);
                let dx = (q[0] as f64 - p[0] as f64) + (ql[0] as f64 - pl[0] as f64);
                let dy = (q[1] as f64 - p[1] as f64) + (ql[1] as f64 - pl[1] as f64);
                let dz = (q[2] as f64 - p[2] as f64) + (ql[2] as f64 - pl[2] as f64);
                acc += (dx * dx + dy * dy + dz * dz).sqrt();
                dists[i] = acc as f32;
            }
        }
        let total = dists.last().copied().unwrap_or(0.0);
        (dists, has_break, total)
    };
    let mut run_totals = vec![0.0_f32; n];
    // An alternating pattern that BEGINS with a dash, or a dot, followed by a
    // gap — every standard linetype does (DASHED/DASHDOT/CENTER/HIDDEN/…), and
    // the drawing aligns a dot-first one the same way. Gap-first (the drawing
    // rejects it for this alignment), single-element, or consecutive-dash
    // patterns keep the legacy centred phase: the interior resume assumes the
    // element after the leading one is a gap.
    let aligns = pattern[0] >= 0.0 && pattern[1] < 0.0;

    if has_break {
        if aligns {
            // Only a thin wire has a slot per segment for its run's layout, and
            // only a restarting wire has runs of its own: a wire running on
            // across its breaks, or a band, pins each short run solid instead.
            let own_runs = !explicit && !wire.plinegen && wire.world_width <= 0.0;
            let mut start = 0;
            while start < n {
                if !wire.points[start][0].is_finite() {
                    start += 1;
                    continue;
                }
                let mut end = start;
                while end + 1 < n && wire.points[end + 1][0].is_finite() {
                    end += 1;
                }
                let length = (dists[end] - dists[start]).abs();
                if own_runs && end > start {
                    run_totals[start..end].fill(length);
                } else if end > start && length <= pat_len {
                    dists[start..=end].fill(0.0);
                }
                start = end + 1;
            }
        }
        return WireDashes { dists, run_totals };
    }
    if explicit && total < 0.0 {
        // Part of a closed path of that length.
        run_totals.fill(total);
        return WireDashes { dists, run_totals };
    }
    if total <= 1e-6 {
        return WireDashes { dists, run_totals };
    }

    // DGN line styles draw the pattern from the START vertex with continuous
    // phase and are NOT end-aligned. The raw arc-length distances already put
    // dist 0 at the first vertex, so a dash-first pattern begins a dash exactly
    // there. Return before the A-type / centring logic that standard linetypes
    // use (see `WireModel::dash_from_start`).
    if wire.dash_from_start {
        return WireDashes { dists, run_totals };
    }

    // Stations are a clipped wire's: what remains of the path is no longer closed.
    let closure = if explicit {
        DashClosure::Open
    } else {
        wire.dash_closure
    };
    match closure {
        DashClosure::Open => {}
        DashClosure::Curve => {
            run_totals.fill(-total);
            return WireDashes { dists, run_totals };
        }
        DashClosure::Polyline { start } => {
            let shift = dists.get(start as usize).copied().unwrap_or(0.0);
            dists.iter_mut().for_each(|dist| *dist -= shift);
            run_totals.fill(-total);
            return WireDashes { dists, run_totals };
        }
    }

    if aligns {
        run_totals.fill(total);
        return WireDashes { dists, run_totals };
    }

    // Legacy centred phase for non-aligned patterns (behaviour unchanged from
    // before A-type). The shader reads phase as `dist % pattern_length`, so a
    // constant offset shifts it; place the wire midpoint at the first dash's
    // centre so the two ends stay symmetric.
    let first_dash = pattern
        .iter()
        .copied()
        .find(|&v| v > 0.0)
        .unwrap_or_else(|| pattern[0].abs());
    let offset = first_dash * 0.5 + total * 0.5;
    for d in dists.iter_mut() {
        *d += offset;
    }
    WireDashes { dists, run_totals }
}

/// `aligned_end_dash` in dash_layout.wgsl, for the plot.
pub fn aligned_end_dash(run_total: f32, pat_len: f32, first: f32) -> f32 {
    if run_total <= 0.0 {
        return 0.0;
    }
    if run_total <= pat_len {
        return run_total;
    }
    let mut periods = (run_total / pat_len).floor().max(1.0);
    let mut end_dash = (run_total - periods * pat_len + first) * 0.5;
    if end_dash <= 1e-4 {
        periods = (periods - 1.0).max(0.0);
        end_dash = (run_total - periods * pat_len + first) * 0.5;
    }
    end_dash.clamp(1e-4, (run_total * 0.5).max(1e-4))
}

/// Whether a closed path is too short for its pattern and drawn solid. As in
/// `closed_dash_solid`.
pub fn closed_dash_solid(length: f32, pat_len: f32) -> bool {
    length < pat_len * 0.999
}

/// The periods a closed path holds, each stretched to fit: the nearest count,
/// the lower on a tie, and at least two. As in `closed_dash_phase`.
pub fn closed_dash_periods(length: f32, pat_len: f32) -> f32 {
    (length / pat_len - 0.5001).ceil().max(2.0)
}

/// The stretch `closed_dash_phase` in dash_layout.wgsl applies to a distance
/// along a closed path, for the plot.
pub fn closed_dash_stretch(length: f32, pat_len: f32) -> f32 {
    closed_dash_periods(length, pat_len) * pat_len / length
}

/// A thin segment's run layout in its two 16-bit slots (see `dash_run_total` in
/// dash_layout.wgsl): the bits of `run_total`, low half first.
pub fn run_total_slots(run_total: f32) -> [i16; 2] {
    let bits = run_total.to_bits();
    [bits as u16 as i16, (bits >> 16) as u16 as i16]
}

#[inline]
fn finite3(p: [f32; 3]) -> bool {
    p[0].is_finite() && p[1].is_finite() && p[2].is_finite()
}

fn marker_metadata(wire: &WireModel) -> ([f32; 4], [f32; 4], [f32; 4]) {
    let Some(marker) = wire.point_marker.as_deref().copied() else {
        for tg in &wire.tangent_geoms {
            match tg {
                crate::scene::model::wire_model::TangentGeom::Arc { axis_x, axis_y, .. }
                | crate::scene::model::wire_model::TangentGeom::PlanarCircle {
                    axis_x,
                    axis_y,
                    ..
                } => {
                    let ax = glam::DVec3::from_array(*axis_x);
                    let ay = glam::DVec3::from_array(*axis_y);
                    let n = ax.cross(ay).normalize_or(glam::DVec3::Z);
                    return (
                        [0.0; 4],
                        [0.0; 4],
                        [n.x as f32, n.y as f32, n.z as f32, 0.0],
                    );
                }
                crate::scene::model::wire_model::TangentGeom::PlanarEllipse { normal, .. } => {
                    let n = glam::DVec3::from_array(*normal).normalize_or(glam::DVec3::Z);
                    return (
                        [0.0; 4],
                        [0.0; 4],
                        [n.x as f32, n.y as f32, n.z as f32, 0.0],
                    );
                }
                _ => {}
            }
        }
        if wire.points.len() >= 3 {
            let p0 = glam::Vec3::from_array(wire.points[0]);
            for i in 1..wire.points.len() - 1 {
                let v1 = glam::Vec3::from_array(wire.points[i]) - p0;
                let v2 = glam::Vec3::from_array(wire.points[i + 1]) - p0;
                let cross = v1.cross(v2);
                if cross.length_squared() > 1e-6 {
                    let n = cross.normalize();
                    return ([0.0; 4], [0.0; 4], [n.x, n.y, n.z, 0.0]);
                }
            }
        }
        return ([0.0; 4], [0.0; 4], [0.0, 0.0, 1.0, 0.0]);
    };
    let origin = marker.origin;
    let (hx, lx) = WireModel::split_ds(origin.x);
    let (hy, ly) = WireModel::split_ds(origin.y);
    let (hz, lz) = WireModel::split_ds(origin.z);
    let normal = marker.normal.as_vec3().normalize_or(glam::Vec3::Z);
    (
        [hx, hy, hz, 0.0],
        [lx, ly, lz, 0.0],
        [normal.x, normal.y, normal.z, marker.viewport_percent],
    )
}

/// Per-segment miter factors `[k_a, k_b]` of a constant-width world band,
/// normalized by `MITER_LIMIT`. The shader slides each quad corner by
/// `k·side·half_width` along the segment, so neighbouring segments meet on
/// their joint's bisector instead of leaving a notch at the outer corner.
/// Empty for every other wire.
fn band_miters(wire: &WireModel, normal: [f32; 4]) -> Vec<[f32; 2]> {
    let n = wire.points.len();
    if wire.world_width <= 0.0 || !wire.taper_widths.is_empty() || n < 3 {
        return Vec::new();
    }
    let at = |i: usize| -> Option<glam::DVec3> {
        let h = wire.points[i];
        let l = wire.points_low.get(i).unwrap_or([0.0; 3]);
        finite3(h).then(|| {
            glam::DVec3::new(
                h[0] as f64 + l[0] as f64,
                h[1] as f64 + l[1] as f64,
                h[2] as f64 + l[2] as f64,
            )
        })
    };
    let same = |a: glam::DVec3, b: glam::DVec3| a.distance(b) <= 1e-9 * (1.0 + a.length());
    let first = (0..n).find_map(|i| at(i).map(|p| (i, p)));
    let last = (0..n).rev().find_map(|i| at(i).map(|p| (i, p)));
    let closed = matches!((first, last), (Some((i, a)), Some((j, b))) if i < j && same(a, b));
    // Direction leaving joint `from` (or arriving at it when `step` walks
    // back), skipping duplicate points and NaN breaks whose next run starts
    // at the same joint; a closed wire wraps around once.
    let neighbour = |from: usize, step: isize| -> Option<glam::DVec3> {
        let joint = at(from)?;
        let mut i = from as isize;
        let mut wrapped = false;
        let mut broken = false;
        loop {
            i += step;
            if i < 0 || i >= n as isize {
                if !closed || wrapped {
                    return None;
                }
                wrapped = true;
                i = if step > 0 {
                    first?.0 as isize
                } else {
                    last?.0 as isize
                };
                continue;
            }
            let Some(q) = at(i as usize) else {
                broken = true;
                continue;
            };
            if same(q, joint) {
                broken = false;
                continue;
            }
            if broken {
                return None;
            }
            let d = if step > 0 { q - joint } else { joint - q };
            return Some(d.normalize());
        }
    };
    let axis = glam::DVec3::new(normal[0] as f64, normal[1] as f64, normal[2] as f64);
    let axis = if axis.length() > 1e-4 {
        axis.normalize()
    } else {
        glam::DVec3::Z
    };
    // tan of half the signed turn from `d1` to `d2` about the band normal.
    let half_turn = |d1: glam::DVec3, d2: glam::DVec3| -> f32 {
        let cos = d1.dot(d2);
        if cos <= -1.0 + 1e-9 {
            return 0.0;
        }
        let t = axis.dot(d1.cross(d2)) / (1.0 + cos);
        if t.abs() > MITER_LIMIT {
            0.0
        } else {
            (t / MITER_LIMIT) as f32
        }
    };
    (0..n - 1)
        .map(|i| {
            let (Some(a), Some(b)) = (at(i), at(i + 1)) else {
                return [0.0; 2];
            };
            if same(a, b) {
                return [0.0; 2];
            }
            let d = (b - a).normalize();
            let k_a = neighbour(i, -1).map_or(0.0, |prev| half_turn(prev, d));
            let k_b = neighbour(i + 1, 1).map_or(0.0, |next| -half_turn(d, next));
            [k_a, k_b]
        })
        .collect()
}

/// Emit packed per-segment instances (each carries the wire's constants).
pub fn emit_wire_packed(
    wire: &WireModel,
    color: [f32; 4],
    draw_depth: f32,
) -> Vec<PackedWireInstance> {
    let (color, bg_rule) = bg_rule_of(wire, color);
    let color_u8 = pack_color(color);
    let pattern = wire.pattern();
    let pat0 = [pattern[0], pattern[1], pattern[2], pattern[3]];
    let pat1 = [pattern[4], pattern[5], pattern[6], pattern[7]];
    // The lineweight's own half-width, even under half a pixel: the shaders
    // keep every line at least half a pixel wide after the layout's scale,
    // and a floor here made every weight up to 0.26 mm one on paper (#3470).
    let half_width = wire.line_weight_px.max(0.0) * 0.5;
    let n = wire.points.len();
    let seg_count = n.saturating_sub(1);
    if seg_count == 0 {
        return Vec::new();
    }
    let pattern_length = wire.pattern_length();
    let has_pattern = pattern_length > 1e-6;
    let WireDashes { dists, run_totals } = if has_pattern {
        wire_distances(wire)
    } else {
        WireDashes::default()
    };
    let (marker_origin_high, marker_origin_low, marker_normal_scale) = marker_metadata(wire);
    let miters = band_miters(wire, marker_normal_scale);
    let low = |i: usize| -> [f32; 3] { wire.points_low.get(i).unwrap_or([0.0; 3]) };
    let is_tapered = !wire.taper_widths.is_empty();
    let tw = |i: usize| -> f32 {
        if is_tapered {
            wire.taper_widths.get(i).copied().unwrap_or(0.0) * 0.5
        } else {
            -1.0
        }
    };
    let mut instances: Vec<PackedWireInstance> = Vec::with_capacity(seg_count);
    for i in 0..seg_count {
        let a = wire.points[i];
        let b = wire.points[i + 1];
        if !finite3(a) || !finite3(b) {
            continue;
        }
        let (dist_a, dist_b) = if has_pattern && dists.len() > i + 1 {
            (dists[i], dists[i + 1])
        } else {
            (0.0, 0.0)
        };
        instances.push(PackedWireInstance {
            pos_a: a,
            pos_a_low: low(i),
            pos_b: b,
            pos_b_low: low(i + 1),
            color: color_u8,
            distance_a: dist_a,
            distance_b: dist_b,
            half_width,
            pattern_length,
            pat0,
            pat1,
            draw_depth,
            // `misc.y`: the background rule, as `WireConst::bg_rule`.
            _reserved: bg_rule,
            align_total: run_totals.get(i).copied().unwrap_or(0.0),
            world_half_width: wire.world_width * 0.5,
            world_hw_a: tw(i),
            world_hw_b: tw(i + 1),
            // The origin `w` slots are free: they carry the band miters.
            marker_origin_high: {
                let mut m = marker_origin_high;
                m[3] = miters.get(i).map_or(0.0, |k| k[0]);
                m
            },
            marker_origin_low: {
                let mut m = marker_origin_low;
                m[3] = miters.get(i).map_or(0.0, |k| k[1]);
                m
            },
            marker_normal_scale,
        });
    }
    instances
}

/// The colour to upload and its background rule: `1` adapts it to the
/// background as `adapt_to_bg` does (pure white and black swap by its
/// luminance, an index's marked screen colour takes its colour for it, by the
/// entry [`adapting`] names), `2` paints the background itself. A colour the
/// rule cannot explain from the recorded raw one (a highlight, a fade applied
/// after resolution) goes up as it is.
pub fn bg_rule_of(wire: &WireModel, color: [f32; 4]) -> ([f32; 4], f32) {
    let Some(adapt) = wire.bg_adapt.as_deref() else {
        return unrecorded_rule(wire, color);
    };
    if color != wire.color || adapt.contrast_bg.is_some() {
        return (color, 0.0);
    }
    if adapt.canvas_color {
        return (color, 2.0);
    }
    if adapt.preserve_color {
        return (color, 0.0);
    }
    let raw = adapt.raw_color;
    if adapts_from(raw, color) {
        adapting(raw)
    } else {
        (color, 0.0)
    }
}

/// Rule `1` for `color` and the colour to upload with it. An index's marked
/// screen colour goes up as its colour on a dark background with its
/// `screen_palette` entry, counted from 1, in bits 16-20 of the rule: the
/// shaders pick the colour for a light background by that number, since the
/// mark does not survive an 8-bit colour attribute.
fn adapting(color: [f32; 4]) -> ([f32; 4], f32) {
    match crate::display::screen_palette::entry_on_dark([color[0], color[1], color[2]]) {
        Some((entry, [r, g, b])) => ([r, g, b, color[3]], (1 + ((entry as u32 + 1) << 16)) as f32),
        None => (color, 1.0),
    }
}

/// True for a rule that adapts its colour to the background.
pub fn rule_adapts(rule: f32) -> bool {
    rule as u32 & 1 != 0
}

/// True when `color` is what adapting `raw` to some background gives.
fn adapts_from(raw: [f32; 4], color: [f32; 4]) -> bool {
    use crate::scene::view::render::adapt_to_bg;
    color[3] == raw[3]
        && (color == raw || color == adapt_to_bg(raw, [1.0; 4]) || color == adapt_to_bg(raw, [0.0, 0.0, 0.0, 1.0]))
}

/// The rule of a colour nothing recorded: pure white or black is what
/// `adapt_to_bg` makes of colour 7 (authored colours are nudged off both,
/// #1500), and an index's marked screen colour what it makes of that index;
/// adapting it again by the view's background gives what adapting the raw
/// colour would, whichever background it was adapted to.
/// A highlight colour (passed in place of the wire's own) goes up as it is.
fn unrecorded_rule(wire: &WireModel, color: [f32; 4]) -> ([f32; 4], f32) {
    let pure = color[..3] == [1.0f32; 3]
        || color[..3] == [0.0f32; 3]
        || crate::display::screen_palette::is_marked([color[0], color[1], color[2]]);
    if pure && (color == wire.color || wire.text_verts.iter().any(|vertex| vertex.color == color)) {
        adapting(color)
    } else {
        (color, 0.0)
    }
}

/// [`bg_rule_of`] for glyph vertex `index` of `wire`, against its recorded
/// raw glyph colour.
pub fn text_bg_rule_of(wire: &WireModel, index: usize, color: [f32; 4]) -> ([f32; 4], f32) {
    let Some(adapt) = wire.bg_adapt.as_deref() else {
        return unrecorded_rule(wire, color);
    };
    if adapt.preserve_color
        || adapt.contrast_bg.is_some()
        || adapt.text_raw_colors.len() != wire.text_verts.len()
    {
        return (color, 0.0);
    }
    let Some(&raw) = adapt.text_raw_colors.get(index) else {
        return (color, 0.0);
    };
    if adapts_from(raw, color) {
        adapting(raw)
    } else {
        (color, 0.0)
    }
}

/// Storage path: emit slim instances (positions + distances + `wire_id`)
/// plus the one `WireConst` record every segment of this wire shares.
pub fn emit_wire_native(
    wire: &WireModel,
    wire_id: u32,
    color: [f32; 4],
    draw_depth: f32,
) -> (Vec<WireInstance>, WireConst) {
    let mut instances = Vec::with_capacity(wire.points.len().saturating_sub(1));
    let constants = append_wire_native(&mut instances, wire, wire_id, color, draw_depth);
    (instances, constants)
}

/// A wire's instances as the arena emits them, for a level of detail, and
/// the constants their thinning reads (colour and draw depth do not count).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn append_wire_segments(
    instances: &mut Vec<WireInstance>,
    wire: &WireModel,
    wire_id: u32,
) -> WireConst {
    append_wire_native(instances, wire, wire_id, wire.color, 0.0)
}

pub(super) fn append_wire_native(
    instances: &mut Vec<WireInstance>,
    wire: &WireModel,
    wire_id: u32,
    color: [f32; 4],
    draw_depth: f32,
) -> WireConst {
    let n = wire.points.len();
    let seg_count = n.saturating_sub(1);
    let pattern_length = wire.pattern_length();
    let pattern = wire.pattern();
    let has_pattern = pattern_length > 1e-6 && seg_count > 0;
    let WireDashes { dists, run_totals } = if has_pattern {
        wire_distances(wire)
    } else {
        WireDashes::default()
    };
    let (marker_origin_high, marker_origin_low, marker_normal_scale) = marker_metadata(wire);
    let is_tapered = !wire.taper_widths.is_empty();
    let (color, bg_rule) = bg_rule_of(wire, color);
    let cst = WireConst {
        color,
        pat0: [pattern[0], pattern[1], pattern[2], pattern[3]],
        pat1: [pattern[4], pattern[5], pattern[6], pattern[7]],
        // Under half a pixel too, as in `emit_wire_packed` (#3470).
        half_width: wire.line_weight_px.max(0.0) * 0.5,
        pattern_length,
        draw_depth,
        bg_rule,
        // A band has no per-segment slot: it holds one layout, for the wire.
        align_total: run_totals.first().copied().unwrap_or(0.0),
        world_half_width: wire.world_width * 0.5,
        is_tapered: if is_tapered { 1.0 } else { 0.0 },
        hidden: 0.0,
        marker_origin_high,
        marker_origin_low,
        marker_normal_scale,
    };
    if seg_count == 0 {
        return cst;
    }
    let low = |i: usize| -> [f32; 3] { wire.points_low.get(i).unwrap_or([0.0; 3]) };
    let snorm = |v: f32| -> i16 { (v.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16 };
    let taper_ratio = |i: usize| -> i16 {
        if !is_tapered || wire.world_width <= 0.0 {
            0
        } else {
            let width = wire.taper_widths.get(i).copied().unwrap_or(0.0);
            snorm(width / wire.world_width)
        }
    };
    // A constant-width band reuses the slot for its joint miters.
    let miters = band_miters(wire, marker_normal_scale);
    for i in 0..seg_count {
        let a = wire.points[i];
        let b = wire.points[i + 1];
        if !finite3(a) || !finite3(b) {
            continue;
        }
        let (dist_a, dist_b) = if has_pattern && dists.len() > i + 1 {
            (dists[i], dists[i + 1])
        } else {
            (0.0, 0.0)
        };
        instances.push(WireInstance {
            pos_a: a,
            pos_a_low: low(i),
            pos_b: b,
            pos_b_low: low(i + 1),
            distance_a: dist_a,
            distance_b: dist_b,
            wire_id,
            taper_ratio: if wire.world_width <= 0.0 {
                run_total_slots(run_totals.get(i).copied().unwrap_or(0.0))
            } else {
                match miters.get(i) {
                    Some(k) => [snorm(k[0]), snorm(k[1])],
                    None => [taper_ratio(i), taper_ratio(i + 1)],
                }
            },
        });
    }
    cst
}

/// Fast ASCII decimal parsing for handle IDs, avoiding standard library unicode/formatting overhead.
#[inline]
pub fn fast_parse_u64(s: &str) -> Option<u64> {
    let bytes = s.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut val: u64 = 0;
    for &b in bytes {
        if !b.is_ascii_digit() {
            return None;
        }
        val = val.checked_mul(10)?.checked_add((b - b'0') as u64)?;
    }
    Some(val)
}

/// Looks up a wire's draw-order depth from the per-entity map using the
/// handle encoded in its `name`. Falls back to 0.0 (transient / preview
/// wires that carry no document handle). A wire carrying a block-local
/// `depth_override` (a wide-polyline band inside a block) composes it into
/// the insert's own sub-range so the band orders against its block siblings.
/// One block-instanced wire to draw: a wire of the set, or a prototype wire
/// reached through a stub, moved by `delta` with its depth shifted by
/// `depth_delta` and owned (named, depth-ordered) by the stub `owner`.
#[derive(Clone, Copy)]
pub struct BlockRef<'a> {
    pub wire: &'a WireModel,
    pub delta: [f64; 3],
    pub depth_delta: f32,
    pub owner: Option<&'a WireModel>,
    /// The turn applied before `delta` (rows), from a stub that turns its
    /// prototype; `None` is a plain move. Borrowed: such a prototype holds
    /// plain lines only (`InstanceStub::linear`), so no turn is composed.
    pub linear: Option<&'a [[f64; 3]; 3]>,
}

impl<'a> From<&'a WireModel> for BlockRef<'a> {
    fn from(wire: &'a WireModel) -> Self {
        Self {
            wire,
            delta: [0.0; 3],
            depth_delta: 0.0,
            owner: None,
            linear: None,
        }
    }
}

impl<'a> BlockRef<'a> {
    /// The wire whose name and visibility stand for this copy.
    pub fn named(&self) -> &'a WireModel {
        self.owner.unwrap_or(self.wire)
    }

    /// The copy's draw depth, its owner's slot with the prototype wire's
    /// block-local depth shifted for this copy, as a base and a slot width
    /// such that the depth is `base + rank * width`, `rank` being what the
    /// line's records carry. When that is the line's own
    /// [`rank`](Self::rank), the base depends on the copy alone, so every
    /// line of one copy shares it and they can share a placement record.
    pub fn depth_parts(
        &self,
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        rank: f32,
    ) -> [f32; 2] {
        let base = fast_parse_u64(&self.named().name).and_then(|h| depth_map.get(&h).copied());
        match (base, self.wire.depth_override()) {
            (Some([d, half]), Some(local)) => [d + (local - rank + self.depth_delta) * half, half],
            (Some([d, _]), None) => [d, 0.0],
            (None, _) => [0.0, 0.0],
        }
    }

    /// The rank this line's records carry: its block-local rank, 0 when it
    /// has none or is a 3D mesh edge, which draws at depth 0.
    pub fn rank(&self, mesh_edge: bool) -> f32 {
        if mesh_edge {
            0.0
        } else {
            self.wire.depth_override().unwrap_or(0.0)
        }
    }
}

/// Push the block-instanced wires `wire` stands for: itself, or every copy a
/// stub holds (stubs inside stubs included).
pub fn push_block_refs<'a>(wire: &'a WireModel, out: &mut Vec<BlockRef<'a>>) {
    visit_block_leaves(wire, |leaf| {
        if leaf.wire.render_instance.is_some() {
            out.push(leaf);
        }
    });
}

pub(in crate::scene) fn visit_block_leaves<'a>(wire: &'a WireModel, mut visit: impl FnMut(BlockRef<'a>)) {
    fn walk<'a>(
        leaf: BlockRef<'a>,
        owner: &'a WireModel,
        visit: &mut impl FnMut(BlockRef<'a>),
    ) {
        if let Some(stub) = leaf.wire.stub() {
            // A turned stub's prototype holds plain lines, so a turn is
            // never inside another; an outer one would turn this move too.
            debug_assert!(leaf.linear.is_none(), "a stub inside a turned stub");
            let delta = std::array::from_fn(|i| leaf.delta[i] + stub.delta[i]);
            let linear = stub.linear.as_ref().or(leaf.linear);
            for inner in stub.prototype.iter() {
                walk(
                    BlockRef {
                        wire: inner,
                        delta,
                        depth_delta: leaf.depth_delta + stub.depth_delta,
                        owner: Some(owner),
                        linear,
                    },
                    owner,
                    visit,
                );
            }
        } else {
            visit(leaf);
        }
    }
    walk(BlockRef::from(wire), wire, &mut visit);
}

pub(super) fn push_stub_analytical_instances(
    wire: &WireModel,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    circles: &mut Vec<super::circle_gpu::CircleInstance>,
    ellipses: &mut Vec<super::ellipse_gpu::EllipseInstance>,
) {
    if wire.stub().is_none() {
        return;
    }
    visit_block_leaves(wire, |leaf| {
        // A turned prototype holds plain lines only (`InstanceStub::linear`).
        if !leaf.wire.display_visible || leaf.linear.is_some() {
            return;
        }
        let [depth, _] = leaf.depth_parts(depth_map, 0.0);
        let translate = |high: &mut [f32; 3], low: &mut [f32; 3]| {
            for i in 0..3 {
                let (hi, lo) = crate::display::text_vertex::split_ds(
                    f64::from(high[i]) + f64::from(low[i]) + leaf.delta[i],
                );
                high[i] = hi;
                low[i] = lo;
            }
        };
        let start = circles.len();
        if super::circle_gpu::extract_circle_instances_into(leaf.wire, depth, circles) {
            for item in &mut circles[start..] {
                translate(&mut item.center_high, &mut item.center_low);
            }
        } else {
            let start = ellipses.len();
            if super::ellipse_gpu::extract_ellipse_instances_into(leaf.wire, depth, ellipses) {
                for item in &mut ellipses[start..] {
                    translate(&mut item.center_high, &mut item.center_low);
                }
            }
        }
    });
}

pub fn wire_draw_depth(
    wire: &WireModel,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> f32 {
    let base = fast_parse_u64(&wire.name).and_then(|h| depth_map.get(&h).copied());
    match (base, wire.depth_override()) {
        (Some([d, half]), Some(local)) => d + local * half,
        (Some([d, _]), None) => d,
        (None, _) => 0.0,
    }
}

/// Cached block geometry keyed by source, edge mode, colour and base translation.
/// Vertices use the first instance's world coordinates, so changing that base
/// must invalidate the geometry as well as rebuild the relative placements.
///
/// The cache holds the records rather than device buffers: the buffers are
/// packed arenas shared by every definition of a build, so they cannot be kept
/// per definition, and re-packing them is a handful of writes while re-emitting
/// the records is the expensive half.
pub type BlockGeometryCache =
    rustc_hash::FxHashMap<BlockGeometryKey, std::sync::Arc<BlockGeometryRecords>>;

/// How this device draws block wires. The layout and the mode are decided
/// together when the pipeline is built and are never chosen independently, so
/// they travel as one argument.
#[derive(Clone, Copy)]
pub struct BlockWireTarget<'a> {
    pub const_bgl: &'a wgpu::BindGroupLayout,
    pub mode: WirePipelineMode,
}

/// Leave the runs of these batches out, to compare the two ways to draw them.
#[cfg(any(test, feature = "test-hooks"))]
pub fn draw_one_by_one(batches: &mut [BlockWireGpu]) {
    for batch in batches {
        let arena = &batch.arena;
        batch.arena = std::sync::Arc::new(BlockArena {
            vertex_buffer: arena.vertex_buffer.clone(),
            instance_buffer: arena.instance_buffer.clone(),
            bind_group: std::sync::Arc::clone(&arena.bind_group),
            bytes: arena.bytes,
            lod: arena.lod.clone(),
            draw_bounds: None,
            runs: None,
        });
    }
}

/// Device bytes the arenas behind these batches hold, counting each arena once
/// however many batches draw out of it. `seen` carries the arenas already
/// counted, so slots that share a cached build are not counted twice.
pub fn block_arena_bytes(batches: &[BlockWireGpu], seen: &mut rustc_hash::FxHashSet<usize>) -> u64 {
    batches
        .iter()
        .filter(|batch| seen.insert(std::sync::Arc::as_ptr(&batch.arena) as usize))
        .map(|batch| batch.arena.bytes)
        .sum()
}

/// `(source_id, mesh_edge, colour bits, base translation bits, rank bits)`.
pub type BlockGeometryKey = (u64, bool, [u32; 4], [u64; 3], u32);

/// One return trip for the whole renderer. No device buffers or placements
/// survive here. A zoom in can leave an entire large block outside the view.
#[derive(Default)]
pub(in crate::scene) struct PreviousOverlay {
    source: Option<(u64, u64)>,
    draws: rustc_hash::FxHashMap<BlockGeometryKey, OverlayDraw>,
}

impl PreviousOverlay {
    pub(in crate::scene) fn forget(&mut self, instance: u64) {
        if self.source.is_some_and(|(id, _)| id == instance) {
            *self = Self::default();
        }
    }
}

/// Keep GPU draws only for this slot's current window. Separate arenas
/// prevent a single hit from pinning the rest of an old window. Small
/// definitions still pack together to avoid a device page per buffer.
#[derive(Default)]
pub(in crate::scene) struct OverlayBlocks {
    source: Option<(u64, u64)>,
    rebuilding: bool,
    /// Windowed layout blocks used to draw from the resident block arenas.
    pub(in crate::scene) use_lod: bool,
    current: rustc_hash::FxHashMap<BlockGeometryKey, OverlayDraw>,
    next: rustc_hash::FxHashMap<BlockGeometryKey, OverlayDraw>,
}

struct OverlayDraw {
    geom: std::sync::Weak<crate::display::wire_model::WireGeom>,
    geometry: std::sync::Arc<BlockGeometryRecords>,
    look: super::analytic_slots::WireLook,
    bg_rule: ([f32; 4], f32),
    placements: Vec<BlockWireInstance>,
    batches: Vec<BlockWireGpu>,
}

impl OverlayDraw {
    fn matches(&self, wire: &WireModel) -> bool {
        self.geom.as_ptr() == std::sync::Arc::as_ptr(&wire.geom)
            && self.look == wire_look(wire)
            && self.bg_rule == bg_rule_of(wire, wire.color)
    }
}

impl OverlayBlocks {
    // At least 1 MiB of segment records. Limit the placement copy as well.
    const MIN_SEGMENTS: usize = (1 << 20) / std::mem::size_of::<BlockWireVertex>();

    pub(in crate::scene) fn begin(&mut self, source: Option<(u64, u64)>, previous: &mut PreviousOverlay) {
        if self.source != source {
            self.current.clear();
        }
        if source.is_none() {
            if let Some((id, _)) = self.source {
                previous.forget(id);
            }
        } else if previous.source == source {
            self.current.extend(previous.draws.drain());
        }
        self.source = source;
        self.rebuilding = source.is_some();
        self.next.clear();
    }

    pub(super) fn active(&mut self) -> Option<&mut Self> {
        self.rebuilding.then_some(self)
    }

    pub(in crate::scene) fn finish(&mut self, previous: &mut PreviousOverlay) {
        // Ask the OS only on a real eviction. Share one cap across all views,
        // and give up on the return trip on machines without known headroom.
        let budget = if self.current.is_empty() || crate::scene::Scene::low_memory_viewing() {
            0
        } else {
            (ocs_base::sysinfo::available_memory().unwrap_or(0) / 16).min(256 << 20) as usize
        };
        self.finish_with_budget(previous, budget);
    }

    fn finish_with_budget(&mut self, previous: &mut PreviousOverlay, mut budget: usize) {
        if self.rebuilding {
            previous.source = self.source;
            previous.draws.clear();
            for (key, mut draw) in self.current.drain() {
                // Empty batches have already had their one chance to return.
                let bytes = draw.geometry.records.capacity() * std::mem::size_of::<BlockWireVertex>();
                if draw.batches.is_empty() || bytes > budget || self.next.contains_key(&key) {
                    continue;
                }
                budget -= bytes;
                draw.batches = Vec::new();
                draw.placements = Vec::new();
                previous.draws.insert(key, draw);
            }
        }
        self.rebuilding = false;
        std::mem::swap(&mut self.current, &mut self.next);
        self.next.clear();
    }
}

/// One block definition's geometry on the host: the constants its every
/// segment shares, and one record per segment.
///
/// Both pipeline modes pack from this. Packed mode writes six copies of each
/// record, one per corner of its quad; storage mode writes one and lets the
/// shader divide `vertex_index` by six. `vertex_count` is six per segment
/// either way.
pub struct BlockGeometryRecords {
    pub constant: WireConst,
    pub records: Vec<BlockWireVertex>,
}

/// Where the placements of one upload landed: each reference's slots, and the
/// instance buffer of every arena they index.
pub struct BlockTracking {
    pub slots: Vec<(document::Handle, BlockSlot)>,
    pub buffers: Vec<wgpu::Buffer>,
    /// The block-local geometry of each group, indexed by `BlockSlot::group`.
    pub shapes: Vec<Vec<[f32; 3]>>,
}

/// Group items by key: groups in the order their key first appears, members in
/// the order they were given. Sorting finds the same groups a sequential walk
/// with a map would, so it can use every core.
#[cfg(not(target_arch = "wasm32"))]
fn group_in_first_seen_order<T: Copy + Send + Sync>(
    items: Vec<((u64, bool), T)>,
) -> Vec<((u64, bool), Vec<T>)> {
    use rayon::prelude::*;
    let mut order: Vec<((u64, bool), u32)> = items
        .iter()
        .enumerate()
        .map(|(index, (key, _))| (*key, index as u32))
        .collect();
    // Stable, so members of one key stay in submission order.
    order.par_sort_by_key(|entry| entry.0);
    let mut groups: Vec<(u32, (u64, bool), Vec<T>)> = Vec::new();
    for (key, index) in order {
        let item = items[index as usize].1;
        match groups.last_mut() {
            Some((_, last, members)) if *last == key => members.push(item),
            _ => groups.push((index, key, vec![item])),
        }
    }
    groups.sort_unstable_by_key(|(first, _, _)| *first);
    groups
        .into_iter()
        .map(|(_, key, members)| (key, members))
        .collect()
}

#[cfg(target_arch = "wasm32")]
fn group_in_first_seen_order<T: Copy>(items: Vec<((u64, bool), T)>) -> Vec<((u64, bool), Vec<T>)> {
    group_with_map(items)
}

/// The sequential reference: one pass with a map from key to group.
#[cfg(any(target_arch = "wasm32", test))]
fn group_with_map<T: Copy>(items: Vec<((u64, bool), T)>) -> Vec<((u64, bool), Vec<T>)> {
    let mut slots: rustc_hash::FxHashMap<(u64, bool), usize> = rustc_hash::FxHashMap::default();
    let mut groups: Vec<((u64, bool), Vec<T>)> = Vec::new();
    for (key, item) in items {
        let slot = *slots.entry(key).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[slot].1.push(item);
    }
    groups
}

impl BlockWireGpu {
    /// Identity of the geometry this batch draws, comparable across pipeline
    /// modes.
    ///
    /// Identity of the geometry this batch draws, comparable across builds.
    ///
    /// The arena buffers are packed fresh every build, so they say nothing
    /// about whether the geometry changed. The records behind them do: a cache
    /// hit hands out the same `Arc`, and anything that invalidates the key —
    /// a new base instance, a colour change — emits new records.
    pub fn geometry_id(&self) -> *const BlockGeometryRecords {
        std::sync::Arc::as_ptr(&self.geometry)
    }

    pub fn from_wires(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[BlockRef<'_>],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        color_override: Option<[f32; 4]>,
        target: BlockWireTarget<'_>,
        cache: Option<&mut BlockGeometryCache>,
    ) -> Vec<Self> {
        Self::from_wires_impl(
            device,
            queue,
            wires,
            depth_map,
            color_override,
            target,
            cache,
            false,
            None,
        )
        .0
    }

    /// `from_wires`, also reporting where every placement landed so a later
    /// move can overwrite it in place. `None` when some placement cannot be
    /// attributed or sits in more than one arena.
    pub fn from_wires_tracked(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[BlockRef<'_>],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        target: BlockWireTarget<'_>,
        cache: Option<&mut BlockGeometryCache>,
    ) -> (Vec<Self>, Option<BlockTracking>) {
        Self::from_wires_impl(device, queue, wires, depth_map, None, target, cache, true, None)
    }

    pub(super) fn from_wires_impl(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[BlockRef<'_>],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        color_override: Option<[f32; 4]>,
        target: BlockWireTarget<'_>,
        mut cache: Option<&mut BlockGeometryCache>,
        track: bool,
        mut overlay: Option<&mut OverlayBlocks>,
    ) -> (Vec<Self>, Option<BlockTracking>) {
        let BlockWireTarget { const_bgl, mode } = target;
        let block_started = crate::perf::enabled().then(std::time::Instant::now);
        let block_mark = |stage: &str| {
            if let Some(started) = block_started {
                crate::perf_record!(
                    "[perf] block-wires {stage}={:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
        };
        let keyed: Vec<((u64, bool), BlockRef<'_>)> = wires
            .iter()
            .filter_map(|&block| block_key(&block, color_override).map(|key| (key, block)))
            .collect();
        let groups: Vec<(bool, Vec<BlockRef<'_>>)> = group_in_first_seen_order(keyed)
            .into_iter()
            .map(|((_, mesh_edge), members)| (mesh_edge, members))
            .collect();
        block_mark("grouped");

        let mut arena = BlockArenaBuilder::new(device, mode);
        arena.windowed = overlay.is_some() && mode.uses_storage();
        // A windowed paper viewport also keeps its block records. Use the
        // same levels as its full upload, with the same mode and switch.
        arena.lod = (cache.is_some() || overlay.as_ref().is_some_and(|window| window.use_lod))
            && mode.uses_storage()
            && super::wire_lod::enabled();
        let mut live_keys: rustc_hash::FxHashSet<BlockGeometryKey> =
            rustc_hash::FxHashSet::default();
        // Records emitted this call, so a cache that is earning its keep is
        // visible rather than assumed.
        let mut emitted_segments = 0usize;
        let mut large = rustc_hash::FxHashMap::default();
        // Definitions are resolved in order (the cache is mutable), then their
        // placements, which are independent of one another, are built across
        // the cores. They are packed in `pack_order`'s order.
        let mut prepared: Vec<(
            bool,
            Vec<BlockRef<'_>>,
            crate::scene::model::instance_model::RenderInstance,
            _,
        )> = Vec::new();
        let plans: Vec<BlockPlan<'_>> = groups
            .into_iter()
            .filter_map(|(mesh_edge, group)| {
                BlockPlan::of(mesh_edge, group, color_override, overlay.is_some())
            })
            .collect();
        // A definition whose records are held already keeps them; the others
        // are emitted across the cores, which on a switch between Model and a
        // layout is every line of every block (#5862).
        let emitted: Vec<Option<std::sync::Arc<BlockGeometryRecords>>> = {
            use crate::par::prelude::*;
            let cache = cache.as_deref();
            let held = overlay.as_deref().map(|window| &window.current);
            plans
                .par_iter()
                .map(|plan| {
                    let kept = cache.is_some_and(|cache| cache.contains_key(&plan.key))
                        || plan.reusable
                            && held
                                .and_then(|held| held.get(&plan.key))
                                .is_some_and(|draw| draw.matches(plan.source()));
                    if kept { None } else { plan.emit() }
                })
                .collect()
        };
        block_mark("emitted");
        for (plan, emitted) in plans.into_iter().zip(emitted) {
            live_keys.insert(plan.key);
            let held = overlay.as_deref_mut()
                .filter(|_| plan.reusable)
                .and_then(|o| o.current.remove(&plan.key))
                .filter(|draw| draw.matches(plan.source()));
            // Reuse this definition's records when they are already emitted.
            let geometry = match cache
                .as_deref()
                .and_then(|c| c.get(&plan.key))
                .or_else(|| held.as_ref().map(|draw| &draw.geometry))
                .map(std::sync::Arc::clone)
            {
                Some(hit) => hit,
                None => {
                    // Two groups can share a key, and the first took the draw
                    // that was held: the second is emitted here.
                    let Some(built) = emitted.or_else(|| plan.emit()) else {
                        continue;
                    };
                    emitted_segments += built.records.len();
                    // Records are device-independent, so a build the device
                    // rejected poisons nothing: the next one packs these same
                    // records into fresh buffers instead of caching a buffer
                    // the device condemned under a key that keeps hitting it.
                    if let Some(cache) = cache.as_deref_mut() {
                        cache.insert(plan.key, std::sync::Arc::clone(&built));
                    }
                    built
                }
            };
            if plan.reusable && geometry.records.len() >= OverlayBlocks::MIN_SEGMENTS {
                large.insert(prepared.len(), (plan.key, held));
            }
            prepared.push((plan.mesh_edge, plan.group, plan.base, geometry));
        }
        block_mark("prepared");
        let placed: Vec<Vec<BlockWireInstance>> = {
            use crate::par::prelude::*;
            prepared
                .par_iter()
                .map(|(mesh_edge, group, base, _)| {
                    block_instances(group, *base, *mesh_edge, depth_map)
                })
                .collect()
        };
        block_mark("placed");
        // The slots of each definition, kept in the order the definitions
        // were first seen rather than the order they are packed in: line by
        // line, each line copy by copy. A copy mostly lists its lines in that
        // same order, and an in-place patch looks for each line's slot from
        // the shape after the one it found last
        // (`analytic_slots::plan_reference`), so the search stays short.
        let mut tracked: Option<Vec<Vec<(document::Handle, BlockSlot)>>> =
            track.then(|| prepared.iter().map(|_| Vec::new()).collect());
        let mut shapes: Vec<Vec<[f32; 3]>> = Vec::new();
        let mut previous: Option<BlockDraw<'_, '_>> = None;
        // Definitions packed, joined ones included: fewer batches than that
        // are drawn.
        let mut definitions = 0usize;
        let mut out = Vec::new();
        let mut reused_segments = 0usize;
        for index in pack_order(&prepared, &placed) {
            let (mesh_edge, group, base, geometry) = &prepared[index];
            let instances = &placed[index];
            if instances.is_empty() {
                continue;
            }
            if let Some((key, held)) = large.remove(&index) {
                // Keep pack_order even for translucent lines. Neither neighbour
                // may join across this draw, including on the very first upload.
                previous = None;
                out.extend(arena.finish(device, queue, const_bgl));
                let draw = match held.filter(|draw| draw.placements == *instances) {
                    Some(draw) => {
                        reused_segments += geometry.records.len();
                        draw
                    }
                    None => {
                        let source = group[0].wire;
                        arena.push(geometry, instances, *mesh_edge, Packing::Separate);
                        OverlayDraw {
                            geom: std::sync::Arc::downgrade(&source.geom),
                            geometry: std::sync::Arc::clone(geometry),
                            look: wire_look(source),
                            bg_rule: bg_rule_of(source, source.color),
                            placements: instances.clone(),
                            batches: arena.finish(device, queue, const_bgl),
                        }
                    }
                };
                out.extend(draw.batches.iter().cloned());
                if let Some(window) = overlay.as_deref_mut() {
                    window.next.insert(key, draw);
                }
                definitions += 1;
                continue;
            }
            let draw = BlockDraw {
                mesh_edge: *mesh_edge,
                constant: &geometry.constant,
                base: base.translation,
                instances,
                members: group,
            };
            let join = previous
                .as_ref()
                .is_some_and(|previous| previous.shares_draw_with(&draw));
            previous = Some(draw);
            let packing = if join { Packing::Join } else { Packing::Append };
            let landed = arena.push(geometry, instances, *mesh_edge, packing);
            definitions += 1;
            let Some(lists) = tracked.as_mut() else {
                continue;
            };
            let Some((chunk, first)) = landed.filter(|_| instances.len() == group.len()) else {
                tracked = None;
                continue;
            };
            let list = &mut lists[index];
            let group_index = shapes.len() as u32;
            shapes.push(
                group
                    .first()
                    .map_or_else(Vec::new, |first| relative_points(first.wire).0),
            );
            for (position, member) in group.iter().enumerate() {
                let Some(handle) = crate::scene::Scene::handle_from_wire_name(&member.named().name)
                else {
                    tracked = None;
                    break;
                };
                list.push((
                    handle,
                    BlockSlot {
                        chunk: chunk as u32,
                        index: first + position as u32,
                        source_id: base.source_id,
                        mesh_edge: *mesh_edge,
                        base: base.translation,
                        group: group_index,
                        rank: group_rank(group, *mesh_edge),
                        style: wire_look(member.wire),
                    },
                ));
            }
        }
        // Release geometry that this build no longer uses.
        if let Some(cache) = cache {
            cache.retain(|key, _| live_keys.contains(key));
        }
        block_mark("pushed");
        let tail = arena.finish(device, queue, const_bgl);
        if out.is_empty() {
            out = tail;
        } else {
            out.extend(tail);
        }
        block_mark("finished");
        if crate::perf::enabled() && arena.segments + reused_segments > 0 {
            crate::perf_record!(
                "[perf] block-wire-geometry mode={} definitions={} arenas={} batches={} \
segments={} bytes={} bytes_if_per_definition={} emitted={} reused={}",
                if mode.uses_storage() {
                    "storage"
                } else {
                    "packed"
                },
                live_keys.len(),
                arena.arenas,
                out.len(),
                arena.segments + reused_segments,
                arena.bytes,
                BlockArenaBuilder::per_definition_bytes(definitions),
                emitted_segments,
                reused_segments,
            );
        }
        let tracking = tracked.map(|lists| {
            let slots = lists.into_iter().flatten().collect();
            // One arena per chunk, in chunk order: the batches name them in turn.
            let mut buffers: Vec<wgpu::Buffer> = Vec::new();
            let mut last: Option<*const BlockArena> = None;
            for batch in &out {
                let identity = std::sync::Arc::as_ptr(&batch.arena);
                if last != Some(identity) {
                    buffers.push(batch.arena.instance_buffer.clone());
                    last = Some(identity);
                }
            }
            BlockTracking {
                slots,
                buffers,
                shapes,
            }
        });
        (out, tracking)
    }
}

/// One definition of a block upload, before its records are looked up or
/// emitted.
struct BlockPlan<'a> {
    mesh_edge: bool,
    /// The placements, never empty.
    group: Vec<BlockRef<'a>>,
    base: crate::scene::model::instance_model::RenderInstance,
    color: [f32; 4],
    rank: f32,
    key: BlockGeometryKey,
    /// Whether a viewport's overlay may keep this draw for its next window.
    reusable: bool,
}

impl<'a> BlockPlan<'a> {
    fn of(
        mesh_edge: bool,
        group: Vec<BlockRef<'a>>,
        color_override: Option<[f32; 4]>,
        windowed: bool,
    ) -> Option<Self> {
        // A copy reached through a stub carries the prototype's geometry at
        // the prototype's placement, which is what `base` means; its own
        // `delta` only moves the instance.
        let source = group.first()?.wire;
        let base = source.render_instance.as_deref().copied()?;
        let color = color_override.unwrap_or(source.color);
        let rank = group_rank(&group, mesh_edge);
        let key = (
            base.source_id,
            mesh_edge,
            color.map(f32::to_bits),
            base.translation.map(f64::to_bits),
            rank.to_bits(),
        );
        let reusable = windowed
            && source.points.len() > OverlayBlocks::MIN_SEGMENTS
            && source.point_marker.is_none()
            && group.len() <= 1024;
        Some(Self { mesh_edge, group, base, color, rank, key, reusable })
    }

    fn source(&self) -> &'a WireModel {
        self.group[0].wire
    }

    /// The definition's records, `None` when it draws no segment.
    fn emit(&self) -> Option<std::sync::Arc<BlockGeometryRecords>> {
        let (segments, mut constant) = emit_wire_native(self.source(), 0, self.color, 0.0);
        if segments.is_empty() {
            return None;
        }
        constant.draw_depth = 0.0;
        // A thin line's records carry their own run layout, and the shaders
        // read the constant's only for a band (`WireConst`): kept, it would
        // set dashed lines of one look but of other lengths apart.
        if constant.world_half_width <= 0.0 {
            constant.align_total = 0.0;
        }
        let records = segments
            .iter()
            .map(|segment| BlockWireVertex {
                pos_a: segment.pos_a,
                pos_a_low: segment.pos_a_low,
                pos_b: segment.pos_b,
                pos_b_low: segment.pos_b_low,
                distances: [segment.distance_a, segment.distance_b],
                taper_ratio: segment.taper_ratio,
                rank: self.rank,
            })
            .collect();
        Some(std::sync::Arc::new(BlockGeometryRecords { constant, records }))
    }
}

/// One definition's draw as it is about to be packed: what decides whether
/// it can share the draw of the definition packed just before it.
struct BlockDraw<'p, 'a> {
    mesh_edge: bool,
    constant: &'p WireConst,
    /// Where the definition's records sit: its placements are relative to it.
    base: [f64; 3],
    instances: &'p [BlockWireInstance],
    /// The placements, in the order of `instances`; their names say which
    /// reference each one belongs to.
    members: &'p [BlockRef<'a>],
}

impl BlockDraw<'_, '_> {
    /// Whether `next` can be drawn by this draw: the same constants and base,
    /// and the same placements of the same references in the same order and
    /// at the same draw depths. Lines of one block definition usually are, so
    /// a block drawn many times would otherwise cost a draw per line of its
    /// definition in every viewport. Only neighbours join, and
    /// [`pack_order`] puts next to each other the lines of one look the block
    /// draws one after another. A joined draw goes copy by copy where
    /// separate draws went line by line. Its lines look alike, so that only
    /// shows where copies overlap: depth still
    /// decides which opaque line covers which, but their antialiased edges can
    /// blend in another order. The lines of a copy share its placement
    /// record, which an in-place move or hide writes once
    /// (`analytic_slots::plan_reference`). That is why the base must match
    /// too: the lines of a nested block drawn from its own expansion sit
    /// elsewhere, and a placement measured from there rounds apart from one
    /// measured from the block's own, so after a move the two would disagree
    /// on the record they share.
    fn shares_draw_with(&self, next: &BlockDraw<'_, '_>) -> bool {
        self.mesh_edge == next.mesh_edge
            && bytemuck::bytes_of(self.constant) == bytemuck::bytes_of(next.constant)
            && self.base.map(f64::to_bits) == next.base.map(f64::to_bits)
            && self.instances == next.instances
            && self.members.len() == next.members.len()
            && self
                .members
                .iter()
                .zip(next.members)
                .all(|(a, b)| a.named().name == b.named().name)
    }
}

/// Packs the definitions of one build into shared buffers, starting another
/// arena whenever constants, geometry or placements would outgrow the
/// per-buffer budget.
struct BlockArenaBuilder {
    mode: WirePipelineMode,
    /// Vertices written per segment: one in storage mode, six in packed mode.
    per_segment: usize,
    max_verts: usize,
    max_consts: usize,
    max_instances: usize,
    const_stride: usize,
    chunks: Vec<BlockArenaChunk>,
    /// Keep what each arena draws for its levels of detail.
    lod: bool,
    windowed: bool,
    /// Totals for the perf line.
    arenas: usize,
    segments: usize,
    bytes: u64,
}

#[derive(Default)]
struct BlockArenaChunk {
    verts: Vec<BlockWireVertex>,
    /// With levels of detail, the pending batches already own every slice
    /// needed for the upload. Count those records in place of copying them.
    deferred: usize,
    /// An isolated storage draw can upload the record slice directly.
    direct: Option<std::ops::Range<usize>>,
    consts: Vec<WireConst>,
    instances: Vec<BlockWireInstance>,
    batches: Vec<PendingBlockBatch>,
}

impl BlockArenaChunk {
    fn vertex_len(&self) -> usize {
        self.verts.len() + self.deferred
    }

    /// The batches of this arena one command can draw together.
    fn run_plan(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        storage: bool,
        const_stride: usize,
    ) -> Option<std::sync::Arc<super::block_runs::RunPlan>> {
        let placements = std::mem::size_of_val(self.instances.as_slice()) as u64;
        if !storage
            || !super::block_runs::supported(device)
            || placements > device.limits().max_storage_buffer_binding_size as u64
        {
            return None;
        }
        let batches: Vec<_> = self
            .batches
            .iter()
            .map(|batch| super::block_runs::Candidate {
                segments: batch.vertex_count / 6,
                first_instance: batch.first_instance,
                instances: batch.instance_count,
                mesh_edge: batch.is_3d_mesh_edge,
            })
            .collect();
        super::block_runs::RunPlan::new(device, queue, &batches, |index| {
            self.consts[self.batches[index].const_offset as usize / const_stride]
        })
        .map(std::sync::Arc::new)
    }

    /// The records batch `index` draws, in order.
    fn records_of(&self, index: usize) -> impl Iterator<Item = &BlockWireVertex> + Clone {
        let batch = &self.batches[index];
        let records = if let Some(range) = &self.direct {
            &batch.geometry.records[range.clone()]
        } else if batch.parts.is_empty() {
            let start = (batch.first_vertex / 6) as usize;
            &self.verts[start..start + (batch.vertex_count / 6) as usize]
        } else {
            &[][..]
        };
        records
            .iter()
            .chain(batch.parts.iter().flat_map(|(g, range)| &g.records[range.clone()]))
    }

    fn parts(&self) -> impl Iterator<Item = &[BlockWireVertex]> + Clone {
        self.batches
            .iter()
            .flat_map(|batch| batch.parts.iter())
            .map(|(geometry, range)| &geometry.records[range.clone()])
    }
}

/// A large plan block may span the whole drawing even when only a street
/// corner is in view. Keep the upload intact and bound consecutive runs in
/// draw order. Only immutable storage overlays have these bounds: placements
/// in a patchable arena can move independently of their original records.
#[derive(Default)]
pub(super) struct BlockDrawBounds {
    offsets: Vec<usize>,
    boxes: Vec<[f64; 4]>,
}

impl BlockDrawBounds {
    const RUN: u32 = 256;

    fn new(chunk: &BlockArenaChunk) -> Self {
        let mut index = Self::default();
        for (at, batch) in chunk.batches.iter().enumerate() {
            index.offsets.push(index.boxes.len());
            if batch.is_3d_mesh_edge || !Self::holds_width(&batch.geometry.constant) {
                continue;
            }
            let start = batch.first_instance as usize;
            let instances = &chunk.instances[start..start + batch.instance_count as usize];
            if instances.len() != 1 || instances[0].linear != IDENTITY_ROWS {
                // Splitting a draw with several placements could reorder
                // translucent lines from different instances.
                continue;
            }
            // Read exactly the records that finish() uploads. A batch can
            // join definitions or contain just a slice of a large one.
            index.append(&instances[0], chunk.records_of(at));
        }
        index.offsets.push(index.boxes.len());
        index
    }

    /// Whether the margin of a view's bounds covers the width of a line.
    fn holds_width(look: &WireConst) -> bool {
        look.marker_normal_scale[3] == 0.0
            && look.world_half_width == 0.0
            && look.is_tapered == 0.0
            && look.half_width.is_finite()
            && look.half_width.abs() <= 8.0
    }

    /// Bounds of every [`RUN`](Self::RUN) segments of the arena's runs, in the
    /// order their tables list them: one entry of `offsets` per run.
    fn of_runs(
        chunk: &BlockArenaChunk,
        runs: impl Iterator<Item = std::ops::Range<u32>>,
    ) -> Self {
        let mut index = Self::default();
        for run in runs {
            index.offsets.push(index.boxes.len());
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = -lo;
            // The largest coordinate that went into the box: what the shader
            // rounds, even where a turned point and its move cancel.
            let mut reach = 0.0f64;
            let mut valid = true;
            let mut held = 0;
            for at in run {
                let batch = &chunk.batches[at as usize];
                valid &= Self::holds_width(&batch.geometry.constant);
                let start = batch.first_instance as usize;
                for placement in &chunk.instances[start..start + batch.instance_count as usize] {
                    let [x, y, _] = placement.linear.map(|row| glam::Vec3::from(row).as_dvec3());
                    let shift = glam::DVec2::new(
                        f64::from(placement.translation[0]) + f64::from(placement.translation_low[0]),
                        f64::from(placement.translation[1]) + f64::from(placement.translation_low[1]),
                    );
                    for record in chunk.records_of(at as usize) {
                        if held == Self::RUN {
                            index.push_reached(lo, hi, reach, valid);
                            (lo, hi) = (glam::DVec2::splat(f64::INFINITY), glam::DVec2::splat(f64::NEG_INFINITY));
                            (reach, held) = (0.0, 0);
                            valid = Self::holds_width(&batch.geometry.constant);
                        }
                        held += 1;
                        for (high, low) in
                            [(record.pos_a, record.pos_a_low), (record.pos_b, record.pos_b_low)]
                        {
                            let point = glam::Vec3::from(high).as_dvec3() + glam::Vec3::from(low).as_dvec3();
                            let at = glam::DVec2::new(x.dot(point), y.dot(point)) + shift;
                            valid &= at.is_finite();
                            lo = lo.min(at);
                            hi = hi.max(at);
                            let turned = x.abs().max(y.abs()).dot(point.abs());
                            reach = reach.max(turned + shift.abs().max_element());
                        }
                    }
                }
            }
            index.push_reached(lo, hi, reach, valid);
        }
        index.offsets.push(index.boxes.len());
        index
    }

    fn push_reached(&mut self, lo: glam::DVec2, hi: glam::DVec2, reach: f64, valid: bool) {
        let error = glam::DVec2::splat(reach * 16.0 * f64::from(f32::EPSILON));
        self.push(lo - error, hi + error, valid);
    }

    fn append<'a>(
        &mut self,
        placement: &BlockWireInstance,
        records: impl Iterator<Item = &'a BlockWireVertex>,
    ) {
        let xy = |p: [f32; 3], low: [f32; 3]| {
            glam::DVec2::new(
                f64::from(p[0]) + f64::from(low[0]),
                f64::from(p[1]) + f64::from(low[1]),
            )
        };
        let shift = xy(placement.translation, placement.translation_low);
        let mut records = records.peekable();
        while records.peek().is_some() {
            let mut lo = glam::DVec2::splat(f64::INFINITY);
            let mut hi = -lo;
            let mut valid = shift.is_finite();
            for record in records.by_ref().take(Self::RUN as usize) {
                let a = xy(record.pos_a, record.pos_a_low);
                let b = xy(record.pos_b, record.pos_b_low);
                valid &= a.is_finite() && b.is_finite();
                lo = lo.min(a.min(b));
                hi = hi.max(a.max(b));
            }
            self.push_box(lo, hi, shift, valid);
        }
    }

    fn push_box(&mut self, lo: glam::DVec2, hi: glam::DVec2, shift: glam::DVec2, valid: bool) {
        // Allow for rounding in the shader's eye-relative subtraction and
        // translation, even when two large coordinates nearly cancel.
        let error = (lo.abs().max(hi.abs()) + shift.abs()) * (16.0 * f64::from(f32::EPSILON));
        self.push(lo + shift - error, hi + shift + error, valid);
    }

    fn push(&mut self, min: glam::DVec2, max: glam::DVec2, valid: bool) {
        self.boxes.push(if valid {
            [min.x, min.y, max.x, max.y]
        } else {
            [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY]
        });
    }

    /// Issue adjacent visible runs together. An empty index entry means
    /// that this batch must be drawn in full.
    pub(super) fn visible(
        &self,
        batch: usize,
        vertices: std::ops::Range<u32>,
        [left, bottom, right, top]: [f64; 4],
        mut draw: impl FnMut(std::ops::Range<u32>),
    ) {
        let boxes = &self.boxes[self.offsets[batch]..self.offsets[batch + 1]];
        let mut first = vertices.start;
        for (i, &[x0, y0, x1, y1]) in boxes.iter().enumerate() {
            if x1 < left || x0 > right || y1 < bottom || y0 > top {
                let at = vertices.start + i as u32 * (Self::RUN * 6);
                if first < at {
                    draw(first..at);
                }
                first = at + Self::RUN * 6;
            }
        }
        if first < vertices.end {
            draw(first..vertices.end);
        }
    }
}

enum Packing {
    Append,
    Join,
    Separate,
}

/// One definition's slice of an arena, waiting for the arena's buffers.
struct PendingBlockBatch {
    first_vertex: u32,
    vertex_count: u32,
    first_instance: u32,
    instance_count: u32,
    const_offset: u32,
    is_3d_mesh_edge: bool,
    geometry: std::sync::Arc<BlockGeometryRecords>,
    /// The records this batch draws, in order: the definitions it joined.
    parts: Vec<(std::sync::Arc<BlockGeometryRecords>, std::ops::Range<usize>)>,
    /// Every placement only moves the definition (no turn or scale).
    plain: bool,
}

impl BlockArenaBuilder {
    fn new(device: &wgpu::Device, mode: WirePipelineMode) -> Self {
        let storage = mode.uses_storage();
        // A uniform binding addressed by dynamic offset must start on the
        // device's alignment, so the constants are written on that stride.
        let align = (device.limits().min_uniform_buffer_offset_alignment as usize).max(1);
        let const_stride = std::mem::size_of::<WireConst>().max(1).div_ceil(align) * align;
        Self {
            mode,
            per_segment: if storage { 1 } else { 6 },
            max_verts: if storage {
                super::gpu_budget::max_storage_elements::<BlockWireVertex>(device)
            } else {
                super::gpu_budget::max_elements_grouped::<BlockWireVertex>(device, 6)
            },
            max_consts: (super::gpu_budget::buffer_budget(device) / const_stride).max(1),
            max_instances: super::gpu_budget::max_elements::<BlockWireInstance>(device),
            const_stride,
            chunks: Vec::new(),
            lod: false,
            windowed: false,
            arenas: 0,
            segments: 0,
            bytes: 0,
        }
    }

    /// Append one definition and its placements. With `Packing::Join`, the caller
    /// vouches that the definition pushed just before has the same constants
    /// and the same placements in the same order ([`BlockDraw::shares_draw_with`]);
    /// its segments then extend that definition's draw when they fit in the
    /// same arena, right after it, and draw at the same instances.
    fn push(
        &mut self,
        geometry: &std::sync::Arc<BlockGeometryRecords>,
        instances: &[BlockWireInstance],
        mesh_edge: bool,
        packing: Packing,
    ) -> Option<(usize, u32)> {
        if matches!(packing, Packing::Join) {
            if let Some(landed) = self.extend_last(geometry, instances.len(), mesh_edge) {
                return Some(landed);
            }
        }
        self.segments += geometry.records.len();
        // Where the placements landed, when that is a single run in a single
        // arena; a definition split across arenas keeps no in-place record.
        let mut pieces = 0usize;
        let mut landed = None;
        // A definition's geometry, constants and placements must land in the
        // same arena — one bind group and one instance buffer draw them — so a
        // definition too large for one arena is split into pieces that each
        // carry their own copy of the constants.
        for run in instances.chunks(self.max_instances) {
            let mut placed = 0usize;
            while placed < geometry.records.len() {
                let index = self.chunk_with_room(run.len());
                let chunk = &mut self.chunks[index];
                let room = (self.max_verts - chunk.vertex_len()) / self.per_segment;
                let take = room.min(geometry.records.len() - placed);
                // Segments already in this arena, times the six vertices the
                // shader spends on each: storage mode divides `vertex_index` by
                // six to index the record, packed mode finds the six copies.
                let first_vertex = (chunk.vertex_len() / self.per_segment) as u32 * 6;
                let records = &geometry.records[placed..placed + take];
                if self.lod {
                    debug_assert_eq!(self.per_segment, 1);
                    chunk.deferred += take;
                } else if self.per_segment == 1 && matches!(packing, Packing::Separate) {
                    debug_assert!(chunk.batches.is_empty());
                    chunk.direct = Some(placed..placed + take);
                } else if self.per_segment == 1 {
                    chunk.verts.extend_from_slice(records);
                } else {
                    for record in records {
                        chunk.verts.extend_from_slice(&[*record; 6]);
                    }
                }
                let const_offset = (chunk.consts.len() * self.const_stride) as u32;
                chunk.consts.push(geometry.constant);
                let first_instance = chunk.instances.len() as u32;
                chunk.instances.extend_from_slice(run);
                pieces += 1;
                landed = Some((index, first_instance));
                chunk.batches.push(PendingBlockBatch {
                    first_vertex,
                    vertex_count: take as u32 * 6,
                    first_instance,
                    instance_count: run.len() as u32,
                    const_offset,
                    is_3d_mesh_edge: mesh_edge,
                    geometry: std::sync::Arc::clone(geometry),
                    parts: if self.lod {
                        vec![(std::sync::Arc::clone(geometry), placed..placed + take)]
                    } else {
                        Vec::new()
                    },
                    plain: self.lod
                        && run.iter().all(|placement| placement.linear == IDENTITY_ROWS),
                });
                placed += take;
            }
        }
        if pieces == 1 {
            landed
        } else {
            None
        }
    }

    /// Add `geometry` to the last batch of the open arena, when that batch is
    /// the previous definition whole: its segments end where the arena's do,
    /// its placements are the arena's last `instances`, and `geometry` fits.
    fn extend_last(
        &mut self,
        geometry: &std::sync::Arc<BlockGeometryRecords>,
        instances: usize,
        mesh_edge: bool,
    ) -> Option<(usize, u32)> {
        let index = self.chunks.len().checked_sub(1)?;
        let chunk = &mut self.chunks[index];
        let room = (self.max_verts - chunk.vertex_len()) / self.per_segment;
        let end = (chunk.vertex_len() / self.per_segment) as u32 * 6;
        let last = chunk.batches.last_mut()?;
        let fits = room >= geometry.records.len()
            && last.is_3d_mesh_edge == mesh_edge
            && last.first_vertex + last.vertex_count == end
            && last.instance_count as usize == instances
            && last.first_instance as usize + instances == chunk.instances.len()
            && last.const_offset as usize == (chunk.consts.len() - 1) * self.const_stride;
        if !fits {
            return None;
        }
        if self.lod {
            chunk.deferred += geometry.records.len();
        } else if self.per_segment == 1 {
            chunk.verts.extend_from_slice(&geometry.records);
        } else {
            for record in &geometry.records {
                chunk.verts.extend_from_slice(&[*record; 6]);
            }
        }
        last.vertex_count += geometry.records.len() as u32 * 6;
        if self.lod {
            last.parts
                .push((std::sync::Arc::clone(geometry), 0..geometry.records.len()));
        }
        self.segments += geometry.records.len();
        Some((index, last.first_instance))
    }

    /// The open arena when it has room for one more segment, one more set of
    /// constants and `instances` placements; a fresh one otherwise. `instances`
    /// never exceeds one arena's budget, so a fresh arena always has room.
    fn chunk_with_room(&mut self, instances: usize) -> usize {
        let fits = self.chunks.last().is_some_and(|chunk| {
            chunk.direct.is_none()
                && self.max_verts - chunk.vertex_len() >= self.per_segment
                && chunk.consts.len() < self.max_consts
                && self.max_instances - chunk.instances.len() >= instances
        });
        if !fits {
            self.chunks.push(BlockArenaChunk::default());
        }
        self.chunks.len() - 1
    }

    /// Upload each arena and turn its pending slices into draw batches.
    fn finish(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
    ) -> Vec<BlockWireGpu> {
        let storage = self.mode.uses_storage();
        let mut out = Vec::new();
        for chunk in std::mem::take(&mut self.chunks) {
            let mut const_bytes = vec![0u8; chunk.consts.len() * self.const_stride];
            for (slot, cst) in chunk.consts.iter().enumerate() {
                let at = slot * self.const_stride;
                const_bytes[at..at + std::mem::size_of::<WireConst>()]
                    .copy_from_slice(bytemuck::bytes_of(cst));
            }
            let consts = super::gpu_upload::upload_bytes(
                device,
                queue,
                "block_wire.consts",
                &const_bytes,
                std::mem::size_of::<WireConst>(),
                wgpu::BufferUsages::UNIFORM,
            );
            let geometry = if self.lod {
                super::gpu_upload::upload_storage_parts(
                    device,
                    queue,
                    "block_wire.segments",
                    chunk.parts(),
                )
            } else {
                let vertices = match &chunk.direct {
                    Some(range) => &chunk.batches[0].geometry.records[range.clone()],
                    None => chunk.verts.as_slice(),
                };
                let (label, usage) = if storage {
                    ("block_wire.segments", wgpu::BufferUsages::STORAGE)
                } else {
                    ("block_wire.vertices", wgpu::BufferUsages::VERTEX)
                };
                super::gpu_upload::upload_buffer(device, queue, label, vertices, usage)
            };
            let run_plan = chunk.run_plan(device, queue, storage, self.const_stride);
            let instance_buffer = upload_instances(
                device,
                queue,
                "block_wire.instances",
                &chunk.instances,
                if run_plan.is_some() {
                    wgpu::BufferUsages::STORAGE
                } else {
                    wgpu::BufferUsages::empty()
                },
            );
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &consts,
                    offset: 0,
                    size: std::num::NonZeroU64::new(std::mem::size_of::<WireConst>() as u64),
                }),
            }];
            if storage {
                entries.push(wgpu::BindGroupEntry {
                    binding: 1,
                    resource: geometry.as_entire_binding(),
                });
            }
            let bind_group =
                std::sync::Arc::new(device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("block_wire.const.bg"),
                    layout: const_bgl,
                    entries: &entries,
                }));
            let runs = run_plan.as_ref().map(|plan| {
                let table = plan.table(device, queue, &geometry, |index| {
                    let batch = &chunk.batches[index];
                    (batch.first_vertex / 6, batch.vertex_count / 6)
                });
                let bounds = self.windowed.then(|| BlockDrawBounds::of_runs(&chunk, plan.batches()));
                super::block_runs::BlockRuns::new(
                    device,
                    std::sync::Arc::clone(plan),
                    table,
                    &instance_buffer,
                    bounds,
                )
            });
            let bytes = consts.size()
                + geometry.size()
                + instance_buffer.size()
                + runs.as_ref().map_or(0, super::block_runs::BlockRuns::bytes);
            self.arenas += 1;
            self.bytes += bytes;
            // In storage mode the bind group owns the segments; in packed mode
            // the draw binds them as vertex buffer 0.
            // Levels of detail draw the arena's own placements and constants
            // with thinned segments of their own (storage mode only).
            // A batch drawn as it is keeps only its count: no records.
            let draw_bounds = self.windowed.then(|| BlockDrawBounds::new(&chunk));
            let mut chunk = chunk;
            let lod = (self.lod && storage)
                .then(|| {
                    super::wire_lod::BlockArenaLod::new(
                        chunk
                            .batches
                            .iter_mut()
                            .enumerate()
                            .map(|(index, pending)| {
                                // A run draws a level's records only, those
                                // of the batches drawn as they are included.
                                let in_run =
                                    run_plan.as_ref().is_some_and(|plan| plan.holds(index));
                                let thin = (pending.plain && !pending.is_3d_mesh_edge)
                                    .then(|| super::wire_lod::thin_kind(&pending.geometry.constant))
                                    .flatten();
                                let parts = std::mem::take(&mut pending.parts);
                                super::wire_lod::BlockLodBatch {
                                    segments: (pending.vertex_count / 6) as usize,
                                    parts: if thin.is_some() || in_run { parts } else { Vec::new() },
                                    thin,
                                }
                            })
                            .collect(),
                        consts.clone(),
                        run_plan.clone(),
                    )
                })
                .flatten()
                .map(std::sync::Arc::new);
            let arena = std::sync::Arc::new(BlockArena {
                vertex_buffer: (!storage).then(|| geometry.clone()),
                instance_buffer,
                bind_group,
                bytes,
                lod,
                draw_bounds,
                runs,
            });
            out.extend(chunk.batches.into_iter().enumerate().map(|(index, pending)| BlockWireGpu {
                arena: std::sync::Arc::clone(&arena),
                first_vertex: pending.first_vertex,
                vertex_count: pending.vertex_count,
                first_instance: pending.first_instance,
                instance_count: pending.instance_count,
                const_offset: pending.const_offset,
                is_3d_mesh_edge: pending.is_3d_mesh_edge,
                geometry: pending.geometry,
                lod_batch: index as u32,
            }));
        }
        out
    }

    /// What a buffer per definition would have cost: payloads of a few hundred
    /// bytes, but a device page each, which is the footprint that ran a 6 GB
    /// card out of memory on a drawing holding 12 MB of block geometry.
    fn per_definition_bytes(definitions: usize) -> u64 {
        const PAGE: u64 = 64 * 1024;
        definitions as u64 * 2 * PAGE
    }
}

/// The group a block placement is drawn in, or `None` when it is not drawn at
/// all. Shared by the upload and by in-place patching, so both agree on which
/// placements exist.
fn block_key(block: &BlockRef<'_>, color_override: Option<[f32; 4]>) -> Option<(u64, bool)> {
    let wire = block.wire;
    if color_override.is_none() && !(wire.display_visible && block.named().display_visible) {
        return None;
    }
    let instance = wire.render_instance.as_deref().copied()?;
    if wire.points.len() < 2 {
        return None;
    }
    let mesh_edge = color_override.is_none() && wire.fill_is_3d;
    Some((instance.source_id, mesh_edge))
}

/// A wire's points relative to its own translation: the block-local shape that
/// every placement of one definition shares, whatever its position, plus the
/// largest coordinate whose f32 rounding they carry. With split (high + low)
/// points that is the relative one, so far from the origin a turned or scaled
/// copy still differs from its old shape; without, the absolute one.
pub fn relative_points(wire: &WireModel) -> (Vec<[f32; 3]>, f32) {
    let translation = wire
        .render_instance
        .as_deref()
        .map_or([0.0; 3], |instance| instance.translation);
    let split = wire.points_low.len() == wire.points.len();
    let mut magnitude = 0.0f32;
    let points = wire
        .points
        .iter()
        .enumerate()
        .map(|(index, point)| {
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            let mut relative = [0.0f32; 3];
            for axis in 0..3 {
                let absolute = point[axis] as f64 + low[axis] as f64;
                relative[axis] = (absolute - translation[axis]) as f32;
                let rounded = if split {
                    relative[axis]
                } else {
                    absolute as f32
                };
                magnitude = magnitude.max(rounded.abs());
            }
            relative
        })
        .collect();
    (points, magnitude)
}

/// A signature of a wire's look. Placements of one definition share one set of
/// drawing constants, so a patch may only rewrite a placement whose wire still
/// looks the way it did when uploaded.
pub fn wire_look(wire: &WireModel) -> super::analytic_slots::WireLook {
    use std::hash::{Hash, Hasher};
    let mut dashes = rustc_hash::FxHasher::default();
    wire.pattern_length().to_bits().hash(&mut dashes);
    wire.pattern().map(f32::to_bits).hash(&mut dashes);
    wire.world_width.to_bits().hash(&mut dashes);
    wire.aci.hash(&mut dashes);
    wire.plinegen.hash(&mut dashes);
    wire.dash_from_start.hash(&mut dashes);
    wire.dash_closure.hash(&mut dashes);
    super::analytic_slots::WireLook {
        color: wire.color.map(f32::to_bits),
        selected: wire.selected,
        weight: wire.line_weight_px.to_bits(),
        dashes: dashes.finish(),
    }
}

/// What the given block placements are now, in the form an in-place patch
/// compares against the slots recorded at upload.
pub fn new_blocks(
    blocks: &[BlockRef<'_>],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<super::analytic_slots::NewBlock> {
    blocks
        .iter()
        .filter_map(|block| {
            let (source_id, mesh_edge) = block_key(block, None)?;
            let instance = block.wire.render_instance.as_deref().copied()?;
            let (points, magnitude) = relative_points(block.wire);
            Some(super::analytic_slots::NewBlock {
                source_id,
                mesh_edge,
                position: [
                    instance.translation[0] + block.delta[0],
                    instance.translation[1] + block.delta[1],
                    instance.translation[2] + block.delta[2],
                ],
                depth: if mesh_edge {
                    [0.0; 2]
                } else {
                    block.depth_parts(depth_map, block.rank(mesh_edge))
                },
                rank: block.rank(mesh_edge),
                style: wire_look(block.wire),
                points,
                magnitude,
            })
        })
        .collect()
}

/// The rank a group's records carry: its first member's. A member of another
/// rank keeps the difference in its placement's base depth.
fn group_rank(group: &[BlockRef<'_>], mesh_edge: bool) -> f32 {
    group.first().map_or(0.0, |first| first.rank(mesh_edge))
}

/// The order to pack `prepared` in, `placed` holding each one's placements.
///
/// The definitions one set of copies draws come out of their expansion one
/// after another, in the order of the block cache's style map, which follows
/// neither their look nor the block's draw order. Each such stretch is packed
/// in the block's draw order: its 3D mesh edges first, which draw at depth 0,
/// behind its lines, then its lines by rank, those of one rank grouped by
/// look and base. The lines of one look the block draws one after another
/// become neighbours, which share a draw ([`BlockDraw::shares_draw_with`]),
/// and a line the block draws between two of another look keeps its place
/// between them. A stretch ends where the copies change, or at a line whose
/// placements hold other depths than the stretch's first line: ranks over
/// other depths do not compare as the depths they draw at. That order decides
/// where depth does not: in previews drawn without it, where depths tie, and
/// where antialiased edges or transparent lines overlap. Elsewhere depth,
/// which every record carries, decides which line covers which.
fn pack_order(
    prepared: &[(
        bool,
        Vec<BlockRef<'_>>,
        crate::scene::model::instance_model::RenderInstance,
        std::sync::Arc<BlockGeometryRecords>,
    )],
    placed: &[Vec<BlockWireInstance>],
) -> Vec<usize> {
    let same_copies = |a: usize, b: usize| {
        let ((_, group_a, ..), (_, group_b, ..)) = (&prepared[a], &prepared[b]);
        group_a.len() == group_b.len()
            && group_a
                .iter()
                .zip(group_b)
                .all(|(x, y)| x.named().name == y.named().name)
    };
    // The placements' translations may differ: a nested block drawn from its
    // own expansion measures its placements from another base.
    let same_depths = |a: usize, b: usize| {
        placed[a].len() == placed[b].len()
            && placed[a]
                .iter()
                .zip(&placed[b])
                .all(|(x, y)| x.depth == y.depth)
    };
    let mesh_edge = |index: usize| prepared[index].0;
    // What lines of the same copies and of one rank are grouped by: what
    // they must share to share a draw.
    let look = |index: usize| {
        let (_, _, base, geometry) = &prepared[index];
        (
            bytemuck::bytes_of(&geometry.constant),
            base.translation.map(f64::to_bits),
        )
    };
    let rank = |index: usize| {
        let (mesh_edge, group, ..) = &prepared[index];
        group_rank(group, *mesh_edge)
    };
    let mut order = Vec::with_capacity(prepared.len());
    let mut start = 0;
    while start < prepared.len() {
        // A mesh edge draws at depth 0 in every copy, whatever its stretch.
        let mut first_line = None;
        let mut end = start;
        while end < prepared.len() && same_copies(start, end) {
            if !mesh_edge(end) {
                match first_line {
                    None => first_line = Some(end),
                    Some(first) if !same_depths(first, end) => break,
                    Some(_) => {}
                }
            }
            end += 1;
        }
        let mut stretch: Vec<usize> = (start..end).collect();
        stretch.sort_by(|&a, &b| {
            mesh_edge(b)
                .cmp(&mesh_edge(a))
                .then_with(|| rank(a).total_cmp(&rank(b)))
                .then_with(|| look(a).cmp(&look(b)))
        });
        order.extend(stretch);
        start = end;
    }
    order
}

/// Placements and draw depths relative to the group's first instance.
fn block_instances(
    group: &[BlockRef<'_>],
    base: crate::scene::model::instance_model::RenderInstance,
    mesh_edge: bool,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<BlockWireInstance> {
    let rank = group_rank(group, mesh_edge);
    group
        .iter()
        .filter_map(|block| {
            let instance = block.wire.render_instance.as_deref().copied()?;
            let delta = [
                instance.translation[0] + block.delta[0] - base.translation[0],
                instance.translation[1] + block.delta[1] - base.translation[1],
                instance.translation[2] + block.delta[2] - base.translation[2],
            ];
            let high = delta.map(|value| value as f32);
            Some(BlockWireInstance {
                translation: high,
                translation_low: [
                    (delta[0] - high[0] as f64) as f32,
                    (delta[1] - high[1] as f64) as f32,
                    (delta[2] - high[2] as f64) as f32,
                ],
                depth: if mesh_edge {
                    [0.0; 2]
                } else {
                    block.depth_parts(depth_map, rank)
                },
                linear: block
                    .linear
                    .map_or(IDENTITY_ROWS, |rows| rows.map(|row| row.map(|value| value as f32))),
            })
        })
        .collect()
}

/// Upload one constant chunk; its instances use chunk-local wire IDs.
pub(super) fn build_const_bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    bgl: &wgpu::BindGroupLayout,
    consts: &[WireConst],
) -> (std::sync::Arc<wgpu::BindGroup>, wgpu::Buffer) {
    // wgpu rejects zero-sized buffers; pad with one zeroed record when empty.
    let one = [<WireConst as bytemuck::Zeroable>::zeroed()];
    let data: &[WireConst] = if consts.is_empty() { &one } else { consts };
    let buf = super::gpu_upload::upload_buffer(
        device,
        queue,
        "wire_const.buf",
        data,
        wgpu::BufferUsages::STORAGE,
    );
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("wire_const.bg"),
        layout: bgl,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    });
    (std::sync::Arc::new(bg), buf)
}

/// wgpu adds a byte to a vertex buffer and aligns it for copies. A full
/// 32 MiB run would then need its own 64 MiB DX12 heap instead of sharing
/// one with a second run. Let the next chunk take the last segment.
fn native_wire_chunk_len(budget: usize) -> usize {
    let payload = budget.saturating_sub(wgpu::COPY_BUFFER_ALIGNMENT as usize);
    (payload / std::mem::size_of::<WireInstance>()).max(1)
}

// An overlay can hold millions of segments. When even one line in the view
// shows through, the late pass would submit them all and discard opaque
// fragments only after rasterization. Keep spans in the existing buffers.
// The shader still makes the final decision (display toggles and background
// rules can make a translucent colour opaque).
fn see_through_spans(possible: impl ExactSizeIterator<Item = bool>) -> Vec<std::ops::Range<u32>> {
    // Bridge short opaque gaps rather than issuing a draw per dashed line.
    // Bound the command count even if opaque and translucent objects alternate.
    const MIN_GAP: u32 = 128;
    const MAX_SPANS: usize = 128;
    let len = possible.len() as u32;
    let mut spans: Vec<std::ops::Range<u32>> = Vec::new();
    for (index, _) in possible.enumerate().filter(|&(_, keep)| keep) {
        let i = index as u32;
        if let Some(last) = spans.last_mut() {
            if i - last.end < MIN_GAP {
                last.end = i + 1;
                continue;
            }
        }
        if spans.len() == MAX_SPANS {
            spans.clear();
            spans.push(0..len);
            return spans;
        }
        spans.push(i..i + 1);
    }
    spans
}

impl WireGpu {
    fn append_see_through(&self, out: &mut Vec<Self>, possible: impl ExactSizeIterator<Item = bool>) {
        debug_assert_eq!(possible.len(), self.instance_count as usize);
        out.extend(see_through_spans(possible).into_iter().map(|span| Self {
            first_instance: self.first_instance + span.start,
            instance_count: span.end - span.start,
            ..self.clone()
        }));
    }

    #[allow(clippy::too_many_arguments)]
    fn upload_native(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        const_bgl: &wgpu::BindGroupLayout,
        mut instances: Vec<WireInstance>,
        consts: &[WireConst],
        mesh_edge: bool,
        label: &str,
        mut late: Option<&mut Vec<Self>>,
    ) -> Vec<Self> {
        let max_consts = super::gpu_budget::max_storage_elements::<WireConst>(device);
        let max_instances = native_wire_chunk_len(super::gpu_budget::buffer_budget(device));
        let mut out = Vec::new();
        let mut remaining = instances.as_mut_slice();
        for (group, constants) in consts.chunks(max_consts).enumerate() {
            let base = group * max_consts;
            let count =
                remaining.partition_point(|item| (item.wire_id as usize) < base + constants.len());
            let (items, rest) = remaining.split_at_mut(count);
            remaining = rest;
            if items.is_empty() {
                continue;
            }
            for item in items.iter_mut() {
                item.wire_id -= base as u32;
            }
            debug_assert!(items
                .iter()
                .all(|item| (item.wire_id as usize) < constants.len()));
            let (bind_group, const_buffer) =
                build_const_bind_group(device, queue, const_bgl, constants);
            for chunk in items.chunks(max_instances) {
                let batch = Self {
                    instance_buffer: instance_buffer(device, queue, label, chunk),
                    first_instance: 0,
                    instance_count: chunk.len() as u32,
                    is_3d_mesh_edge: mesh_edge,
                    const_bind_group: Some(bind_group.clone()),
                    const_buffer: Some(const_buffer.clone()),
                };
                if let Some(draws) = late.as_deref_mut() {
                    // wire_id is local to this chunk's constants after rebasing.
                    batch.append_see_through(
                        draws,
                        chunk.iter().map(|item| constants[item.wire_id as usize].color[3] != 1.0),
                    );
                }
                out.push(batch);
            }
        }
        out
    }

    /// Build a small selection/hover overlay from borrowed resident wires while
    /// overriding their colour. Avoids deep-cloning every point/text/fill array
    /// of a large selected polyline or block before packing the overlay.
    pub fn from_highlight_refs(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        color: [f32; 4],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: Option<&wgpu::BindGroupLayout>,
    ) -> Vec<Self> {
        if let Some(const_bgl) = const_bgl {
            use crate::par::prelude::*;
            let per: Vec<(Vec<WireInstance>, WireConst)> = wires
                .par_iter()
                .enumerate()
                .map(|(idx, &wire)| {
                    emit_wire_native(wire, idx as u32, color, wire_draw_depth(wire, depth_map))
                })
                .collect();
            let mut instances = Vec::with_capacity(per.iter().map(|(items, _)| items.len()).sum());
            let mut consts = Vec::with_capacity(per.len());
            for (mut items, constant) in per {
                instances.append(&mut items);
                consts.push(constant);
            }
            if instances.is_empty() {
                return Vec::new();
            }
            return Self::upload_native(
                device,
                queue,
                const_bgl,
                instances,
                &consts,
                false,
                "wire.highlight.ibuf",
                None,
            );
        }

        let _ = const_bgl;
        let max_packed_instances = super::gpu_budget::max_elements::<PackedWireInstance>(device);
        use crate::par::prelude::*;
        let per: Vec<Vec<PackedWireInstance>> = wires
            .par_iter()
            .map(|wire| emit_wire_packed(wire, color, wire_draw_depth(wire, depth_map)))
            .collect();
        let mut instances = Vec::with_capacity(per.iter().map(Vec::len).sum());
        for mut items in per {
            instances.append(&mut items);
        }
        instances
            .chunks(max_packed_instances)
            .map(|chunk| Self {
                instance_buffer: instance_buffer(
                    device,
                    queue,
                    "wire.highlight.compat.ibuf",
                    chunk,
                ),
                first_instance: 0,
                instance_count: chunk.len() as u32,
                is_3d_mesh_edge: false,
                const_bind_group: None,
                const_buffer: None,
            })
            .collect()
    }

    /// Upload borrowed wires when a partition exceeds the arena budget.
    pub fn from_run_refs(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        mesh_edge: bool,
        const_bgl: Option<&wgpu::BindGroupLayout>,
    ) -> Vec<Self> {
        Self::from_run_refs_with_late_pass(device, queue, wires, depth_map, mesh_edge, const_bgl, None)
    }

    pub(super) fn from_run_refs_with_late_pass(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[&WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        mesh_edge: bool,
        const_bgl: Option<&wgpu::BindGroupLayout>,
        late: Option<&mut Vec<Self>>,
    ) -> Vec<Self> {
        let Some(const_bgl) = const_bgl else {
            let max_instances = super::gpu_budget::max_elements::<PackedWireInstance>(device);
            use crate::par::prelude::*;
            let per: Vec<Vec<PackedWireInstance>> = wires
                .par_iter()
                .map(|&wire| {
                    let depth = if mesh_edge {
                        0.0
                    } else {
                        wire_draw_depth(wire, depth_map)
                    };
                    emit_wire_packed(wire, wire.color, depth)
                })
                .collect();
            let mut instances = Vec::with_capacity(per.iter().map(Vec::len).sum());
            for mut items in per {
                instances.append(&mut items);
            }
            let batches: Vec<_> = instances
                .chunks(max_instances)
                .map(|chunk| Self {
                    instance_buffer: instance_buffer(
                        device,
                        queue,
                        "wire.run.hybrid.compat.ibuf",
                        chunk,
                    ),
                    first_instance: 0,
                    instance_count: chunk.len() as u32,
                    is_3d_mesh_edge: mesh_edge,
                    const_bind_group: None,
                    const_buffer: None,
                })
                .collect();
            if let Some(draws) = late {
                for (batch, chunk) in batches.iter().zip(instances.chunks(max_instances)) {
                    batch.append_see_through(draws, chunk.iter().map(|item| item.color[3] != 255));
                }
            }
            return batches;
        };
        use crate::par::prelude::*;
        const WIRES_PER_PACK: usize = 512;
        let packs: Vec<_> = wires
            .par_chunks(WIRES_PER_PACK)
            .enumerate()
            .map(|(pack, wires)| {
                let mut instances = Vec::with_capacity(wires.len());
                let mut constants = Vec::with_capacity(wires.len());
                for (index, &wire) in wires.iter().enumerate() {
                    let depth = if mesh_edge { 0.0 } else { wire_draw_depth(wire, depth_map) };
                    let wire_id = (pack * WIRES_PER_PACK + index) as u32;
                    constants.push(append_wire_native(
                        &mut instances, wire, wire_id, wire.color, depth,
                    ));
                }
                (instances, constants)
            })
            .collect();
        let mut instances = Vec::with_capacity(packs.iter().map(|(items, _)| items.len()).sum());
        let mut consts = Vec::with_capacity(wires.len());
        for (items, constants) in packs {
            instances.extend(items);
            consts.extend(constants);
        }
        if instances.is_empty() {
            return Vec::new();
        }
        Self::upload_native(
            device,
            queue,
            const_bgl,
            instances,
            &consts,
            mesh_edge,
            "wire.run.hybrid.ibuf",
            late,
        )
    }

    /// Upload a run of wires in submission order, within the buffer budget.
    ///
    /// Unlike [`from_batch`], instance order is **guaranteed** to follow wire
    /// order (parallel `collect` is index-ordered; the flatten is sequential).
    /// The main wire pass depends on that — depth-biased overlap *and* alpha
    /// blending both resolve in submission order, so a reorder would change the
    /// image for transparent / coincident wires.
    pub fn from_run(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        mesh_edge: bool,
        const_bgl: Option<&wgpu::BindGroupLayout>,
    ) -> Vec<Self> {
        if let Some(const_bgl) = const_bgl {
            use crate::par::prelude::*;
            // Indexed collection preserves transparent and coincident wire order.
            let per: Vec<(Vec<WireInstance>, WireConst)> = wires
                .par_iter()
                .enumerate()
                .map(|(idx, w)| {
                    // 3D mesh outline edges are real geometry occluded by true
                    // depth — they must NOT take the draw-order z-bias (which
                    // pulls 2D wires toward the camera), or the hidden edges of a
                    // small / distant mesh peek through its own shaded fill.
                    let dd = if mesh_edge {
                        0.0
                    } else {
                        wire_draw_depth(w, depth_map)
                    };
                    emit_wire_native(w, idx as u32, w.color, dd)
                })
                .collect();
            let mut instances: Vec<WireInstance> =
                Vec::with_capacity(per.iter().map(|(v, _)| v.len()).sum());
            let mut consts: Vec<WireConst> = Vec::with_capacity(per.len());
            for (mut v, c) in per {
                instances.append(&mut v);
                consts.push(c);
            }
            if instances.is_empty() {
                return vec![];
            }
            return Self::upload_native(
                device,
                queue,
                const_bgl,
                instances,
                &consts,
                mesh_edge,
                "wire.run.ibuf",
                None,
            );
        }

        let _ = const_bgl;
        let max_packed_instances = super::gpu_budget::max_elements::<PackedWireInstance>(device);
        let per: Vec<Vec<PackedWireInstance>> = wires
            .iter()
            .map(|w| {
                let dd = if mesh_edge {
                    0.0
                } else {
                    wire_draw_depth(w, depth_map)
                };
                emit_wire_packed(w, w.color, dd)
            })
            .collect();
        let mut instances: Vec<PackedWireInstance> =
            Vec::with_capacity(per.iter().map(Vec::len).sum());
        for mut v in per {
            instances.append(&mut v);
        }
        if instances.is_empty() {
            return vec![];
        }
        instances
            .chunks(max_packed_instances)
            .map(|chunk| {
                let buf = instance_buffer(device, queue, "wire.run.compat.ibuf", chunk);
                Self {
                    instance_buffer: buf,
                    first_instance: 0,
                    instance_count: chunk.len() as u32,
                    is_3d_mesh_edge: mesh_edge,
                    const_bind_group: None,
                    const_buffer: None,
                }
            })
            .collect()
    }

    /// Upload wires in chunks that retain each wire’s color and pattern.
    pub fn from_batch(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wires: &[WireModel],
        depth_map: &crate::scene::slot_table::DrawDepthMap,
        const_bgl: Option<&wgpu::BindGroupLayout>,
    ) -> Vec<Self> {
        let total_segs: usize = wires.iter().map(|w| w.points.len().saturating_sub(1)).sum();
        if total_segs == 0 {
            return vec![];
        }
        if let Some(const_bgl) = const_bgl {
            use crate::par::prelude::*;
            // `block_cache` groups wires by style upstream; order within a batch
            // doesn't affect correctness, but indexed `collect` gives each wire a
            // stable `wire_id` into the shared WireConst buffer.
            let per: Vec<(Vec<WireInstance>, WireConst)> = wires
                .par_iter()
                .enumerate()
                .map(|(idx, w)| {
                    emit_wire_native(w, idx as u32, w.color, wire_draw_depth(w, depth_map))
                })
                .collect();
            let mut instances: Vec<WireInstance> =
                Vec::with_capacity(per.iter().map(|(v, _)| v.len()).sum());
            let mut consts: Vec<WireConst> = Vec::with_capacity(per.len());
            for (mut v, c) in per {
                instances.append(&mut v);
                consts.push(c);
            }
            if instances.is_empty() {
                return vec![];
            }
            return Self::upload_native(
                device,
                queue,
                const_bgl,
                instances,
                &consts,
                false,
                "wire.batch.ibuf",
                None,
            );
        }

        let _ = const_bgl;
        let max_packed_instances = super::gpu_budget::max_elements::<PackedWireInstance>(device);
        let instances: Vec<PackedWireInstance> = wires
            .iter()
            .flat_map(|w| emit_wire_packed(w, w.color, wire_draw_depth(w, depth_map)))
            .collect();
        if instances.is_empty() {
            return vec![];
        }
        instances
            .chunks(max_packed_instances)
            .enumerate()
            .map(|(i, chunk)| {
                let label = format!("wire.batch.compat.ibuf.{i}");
                let instance_buffer = instance_buffer(device, queue, &label, chunk);
                Self {
                    instance_buffer,
                    first_instance: 0,
                    instance_count: chunk.len() as u32,
                    is_3d_mesh_edge: false,
                    const_bind_group: None,
                    const_buffer: None,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod block_wire_storage_tests {
    use super::BlockWireVertex;

    fn module(source: &str) -> naga::Module {
        naga::front::wgsl::parse_str(source).expect("shader parses")
    }

    fn validate(module: &naga::Module) -> naga::valid::ModuleInfo {
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(module)
        .expect("shader validates")
    }

    /// A layout mismatch here is invisible until a block draws as garbage on a
    /// real device, so the stride is checked against the Rust record instead.
    #[test]
    fn segment_struct_matches_the_rust_record() {
        let module = module(draw_order_shader!("block_wire_storage.wgsl"));
        validate(&module);
        let mut layouter = naga::proc::Layouter::default();
        layouter
            .update(module.to_ctx())
            .expect("layouts are computable");
        for (name, size) in [
            ("Segment", std::mem::size_of::<BlockWireVertex>()),
            ("Placement", std::mem::size_of::<super::BlockWireInstance>()),
        ] {
            let (handle, _) = module
                .types
                .iter()
                .find(|(_, ty)| ty.name.as_deref() == Some(name))
                .expect("the record is declared");
            assert_eq!(
                layouter[handle].size as usize, size,
                "WGSL {name} and its Rust record must agree byte for byte; \
                 a vec3 member would pad to 16 and break this",
            );
            assert_eq!(layouter[handle].alignment * 1u32, 4);
        }
    }

    /// The two shaders must stay interchangeable: same entry points, same
    /// fragment behaviour. Only the geometry source differs.
    #[test]
    fn both_block_wire_shaders_expose_the_same_entry_points() {
        let packed = module(draw_order_shader!("block_wire.wgsl"));
        let storage = module(draw_order_shader!("block_wire_storage.wgsl"));
        validate(&packed);
        let names = |m: &naga::Module| {
            let mut n: Vec<String> = m.entry_points.iter().map(|e| e.name.clone()).collect();
            n.sort();
            n
        };
        let mut with_runs = names(&packed);
        with_runs.push("vs_run".into());
        with_runs.sort();
        assert_eq!(with_runs, names(&storage));
    }

    #[test]
    fn both_block_wire_shaders_honor_fixed_screen_width() {
        for source in [
            draw_order_shader!("block_wire.wgsl"),
            draw_order_shader!("block_wire_storage.wgsl"),
        ] {
            assert!(source.contains("if world_hw < 0.0"));
            assert!(source
                .contains("resolve_hw(0.0, wire_const.world_half_width, wire_const.half_width)"));
        }
    }

}

#[cfg(test)]
mod block_draw_tests {
    use super::{BlockDraw, BlockRef, BlockWireInstance, WireConst, WireModel};

    #[test]
    fn deferred_parts_match_flattened_records_after_joins_and_splits() {
        use super::{
            BlockArenaBuilder, BlockGeometryRecords, BlockWireVertex, Packing, WirePipelineMode,
        };
        use std::sync::Arc;

        let build = |lod| {
            let mut arena = BlockArenaBuilder {
                mode: WirePipelineMode::IndexedStorage,
                per_segment: 1,
                max_verts: 5,
                max_consts: 3,
                max_instances: 8,
                const_stride: 256,
                chunks: Vec::new(),
                lod,
                windowed: false,
                arenas: 0,
                segments: 0,
                bytes: 0,
            };
            let mut slots = Vec::new();
            for (range, packing) in [
                (0..2, Packing::Append),
                (2..4, Packing::Join),
                (4..12, Packing::Join),
                (12..15, Packing::Append),
                (15..16, Packing::Join),
            ] {
                let geometry = Arc::new(BlockGeometryRecords {
                    constant: constant(1.0),
                    records: range
                        .map(|n| BlockWireVertex {
                            pos_a: [n as f32, 0.0, 0.0],
                            pos_b: [n as f32 + 1.0, 0.0, 0.0],
                            rank: n as f32,
                            ..bytemuck::Zeroable::zeroed()
                        })
                        .collect(),
                });
                slots.push(arena.push(&geometry, &[placement(1.0, 0.5)], false, packing));
            }
            (arena.chunks, slots)
        };
        let (mut flat, slots) = build(false);
        let (parts, deferred_slots) = build(true);
        assert_eq!(slots, deferred_slots);
        assert_eq!(slots[0], slots[1]);
        assert_eq!(slots[2], None);
        assert_eq!(parts.len(), 4);
        assert_eq!(flat.len(), parts.len());
        for (old, new) in flat.iter().zip(&parts) {
            assert!(new.verts.is_empty());
            assert_eq!(old.vertex_len(), new.vertex_len());
            let packed: Vec<_> = new.parts().flatten().copied().collect();
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&packed),
                bytemuck::cast_slice::<_, u8>(&old.verts)
            );
            let a = super::BlockDrawBounds::new(old);
            let b = super::BlockDrawBounds::new(new);
            assert_eq!(a.boxes, b.boxes);
            assert_eq!(a.offsets, b.offsets);
            assert_eq!(a.boxes.len(), old.batches.len());
            assert_eq!(old.batches.len(), new.batches.len());
            for (a, b) in old.batches.iter().zip(&new.batches) {
                assert_eq!(a.first_vertex, b.first_vertex);
                assert_eq!(a.vertex_count, b.vertex_count);
                assert_eq!(a.const_offset, b.const_offset);
                assert_eq!(a.first_instance, b.first_instance);
            }
        }

        // A separate draw uploads a slice directly from the definition.
        // Give it just the second segment of the first definition.
        let chunk = &mut flat[0];
        chunk.batches.truncate(1);
        chunk.batches[0].vertex_count = 6;
        chunk.direct = Some(1..2);
        let [left, _, right, _] = super::BlockDrawBounds::new(chunk).boxes[0];
        assert!((left - 2.0).abs() < 1e-4 && (right - 3.0).abs() < 1e-4);
        chunk.instances[0].linear[0][0] = -1.0;
        assert!(super::BlockDrawBounds::new(chunk).boxes.is_empty());
        chunk.instances[0].linear = super::IDENTITY_ROWS;
        let geometry = Arc::get_mut(&mut chunk.batches[0].geometry).unwrap();
        geometry.constant.world_half_width = 1.0;
        assert!(super::BlockDrawBounds::new(chunk).boxes.is_empty());
    }

    /// A run is bounded where its copies stand, turned ones too.
    #[test]
    fn a_run_is_bounded_every_256_segments_across_batches_and_copies() {
        use super::{BlockArenaChunk, BlockDrawBounds, BlockWireVertex, PendingBlockBatch};
        let geometry = std::sync::Arc::new(super::BlockGeometryRecords {
            constant: constant(1.0),
            records: Vec::new(),
        });
        let mut chunk = BlockArenaChunk::default();
        // 150 batches of one segment, each placed twice: as it is, and turned
        // a quarter to the left and moved up by 1000.
        for n in 0..150u32 {
            chunk.verts.push(BlockWireVertex {
                pos_a: [n as f32, 0.0, 0.0],
                pos_b: [n as f32 + 1.0, 0.0, 0.0],
                ..bytemuck::Zeroable::zeroed()
            });
            let mut turned = placement(0.0, 0.5);
            turned.translation = [0.0, 1000.0, 0.0];
            turned.linear = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
            chunk.instances.extend([placement(0.0, 0.5), turned]);
            chunk.batches.push(PendingBlockBatch {
                first_vertex: n * 6,
                vertex_count: 6,
                first_instance: n * 2,
                instance_count: 2,
                const_offset: 0,
                is_3d_mesh_edge: false,
                geometry: std::sync::Arc::clone(&geometry),
                parts: Vec::new(),
                plain: false,
            });
        }
        let index = BlockDrawBounds::of_runs(&chunk, [0..150].into_iter());
        assert_eq!(index.offsets, [0, 2]);
        for (found, expected) in
            index.boxes.iter().zip([[0.0, 0.0, 128.0, 1128.0], [0.0, 0.0, 150.0, 1150.0]])
        {
            assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01), "{found:?}");
        }
        assert!(index.boxes[1][1] <= 0.0 && index.boxes[1][3] >= 1150.0);
    }

    #[test]
    fn block_runs_keep_crossings_partial_tails_and_draw_order() {
        use super::{BlockDrawBounds, BlockWireVertex};
        let run = BlockDrawBounds::RUN;
        let segment = |a, b| BlockWireVertex {
            pos_a: [a, 0.0, 0.0],
            pos_b: [b, 0.0, 0.0],
            ..bytemuck::Zeroable::zeroed()
        };
        let mut lines = vec![segment(100.0, 110.0); (4 * run + 1) as usize];
        lines[run as usize] = segment(-100.0, 100.0);
        lines[2 * run as usize] = segment(0.0, 0.0);
        lines[4 * run as usize] = segment(f32::NAN, 1.0);
        let mut index = BlockDrawBounds::default();
        let mut origin = placement(6_000_000.0, 0.5);
        origin.translation_low[1] = -1.0;
        index.append(&origin, lines.iter());
        index.offsets = vec![0, index.boxes.len(), index.boxes.len()];
        let view = [5_999_999.0, -1.0, 6_000_001.0, -1.0];
        let start = 42;
        let end = start + 6 * lines.len() as u32;
        let mut draws = Vec::new();
        index.visible(0, start..end, view, |range| draws.push(range));
        assert_eq!(draws, [start + 6 * run..start + 18 * run, start + 24 * run..end]);
        draws.clear();
        // An unindexed batch (e.g. a rotated block) stays intact.
        index.visible(1, start..end, view, |range| draws.push(range));
        assert_eq!(draws, [start..end]);
    }

    fn overlay_line(id: u64, segments: usize) -> WireModel {
        let mut wire = WireModel::solid(
            id.to_string(),
            (0..=segments).map(|i| [i as f32, (i % 2) as f32, 0.0]).collect(),
            [0.25, 0.5, 1.0, 0.4],
            false,
        );
        wire.render_instance = Some(Box::new(crate::scene::model::instance_model::RenderInstance {
            source_id: id,
            translation: [0.0; 3],
        }));
        wire
    }

    #[test]
    fn window_draw_requires_the_same_geometry_and_line_style() {
        let wire = overlay_line(10, 8);
        let draw = super::OverlayDraw {
            geom: std::sync::Arc::downgrade(&wire.geom),
            geometry: std::sync::Arc::new(super::BlockGeometryRecords {
                constant: constant(0.25),
                records: Vec::new(),
            }),
            look: super::wire_look(&wire),
            bg_rule: super::bg_rule_of(&wire, wire.color),
            placements: Vec::new(),
            batches: Vec::new(),
        };
        assert!(draw.matches(&wire.clone()));
        let mut changed = wire.clone();
        changed.geom_mut().points[1][0] += 1.0;
        assert!(!draw.matches(&changed));
        let mut dashed = wire.clone();
        dashed.set_dash_pattern(2.0, [1.0, -1.0, 0., 0., 0., 0., 0., 0.]);
        assert!(!draw.matches(&dashed));
        let mut faded = wire.clone();
        faded.color[3] = 0.2;
        assert!(!draw.matches(&faded));
        let mut wide = wire.clone();
        wide.world_width = 1.0;
        assert!(!draw.matches(&wide));
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn overlay_windows_keep_the_heavy_draw_in_order_and_release_it_when_it_leaves() {
        use super::{BlockWireGpu, BlockWireTarget, OverlayBlocks, WirePipelineMode};
        use std::sync::Arc;
        let (device, queue) = super::super::gpu_tests::test_device();
        for (mode, use_lod) in [
            (WirePipelineMode::Packed, false),
            (WirePipelineMode::IndexedStorage, false),
            (WirePipelineMode::IndexedStorage, true),
        ] {
            let layout = super::block_const_bind_group_layout(&device, mode.uses_storage());
            let target = BlockWireTarget { const_bgl: &layout, mode };
            let a = overlay_line(1, 2);
            let b = overlay_line(2, 2 * OverlayBlocks::MIN_SEGMENTS + 1);
            let c = overlay_line(3, 3);
            let mut slot = OverlayBlocks {
                use_lod,
                ..Default::default()
            };
            let mut previous = super::PreviousOverlay::default();
            let mut upload = |source, refs: &[BlockRef<'_>], depth| {
                let mut depths = crate::scene::slot_table::DrawDepthMap::default();
                depths.insert(2, [depth, 0.01]);
                slot.begin(Some((11, source)), &mut previous);
                let (draws, _) = BlockWireGpu::from_wires_impl(
                    &device, &queue, refs, &depths, None, target, None, false, slot.active(),
                );
                slot.finish_with_budget(&mut previous, 4 << 20);
                draws
            };
            let all = [BlockRef::from(&a), BlockRef::from(&b), BlockRef::from(&c)];
            let first = upload(1, &all, 0.3);
            let second = upload(1, &all[1..], 0.3);
            assert_eq!(first.len(), second.len() + 1);
            assert_eq!(first[0].vertex_count, 12);
            assert_eq!(second.last().unwrap().vertex_count, 18);
            for (old, new) in first[1..first.len() - 1].iter().zip(&second) {
                assert!(Arc::ptr_eq(&old.arena, &new.arena));
                assert_eq!((old.first_vertex, old.vertex_count), (new.first_vertex, new.vertex_count));
            }
            let depth = upload(1, &all[1..], 0.7);
            assert!(!Arc::ptr_eq(&second[0].arena, &depth[0].arena));
            assert!(Arc::ptr_eq(&second[0].geometry, &depth[0].geometry));
            let mut shifted = BlockRef::from(&b);
            shifted.delta = [6_500_000.1, 1.0, 0.0];
            let placed = upload(1, &[shifted], 0.7);
            assert!(!Arc::ptr_eq(&depth[0].arena, &placed[0].arena));
            let changed = upload(2, &[shifted], 0.7);
            assert!(!Arc::ptr_eq(&placed[0].arena, &changed[0].arena));
            let old = Arc::downgrade(&changed[0].arena);
            let records = Arc::downgrade(&changed[0].geometry);
            drop(changed);
            assert!(old.upgrade().is_some());
            upload(2, &all[..1], 0.7);
            assert!(old.upgrade().is_none());
            let back = upload(2, &[shifted], 0.7);
            assert!(Arc::ptr_eq(&records.upgrade().unwrap(), &back[0].geometry));
            drop(back);
            upload(2, &all[..1], 0.7);
            upload(2, &all[..1], 0.7);
            assert!(records.upgrade().is_none());
            let visible = upload(2, &[shifted], 0.7);
            let records = Arc::downgrade(&visible[0].geometry);
            drop(visible);
            slot.begin(Some((11, 2)), &mut previous);
            slot.finish_with_budget(&mut previous, 1 << 20);
            assert!(records.upgrade().is_none());
            queue.submit([]);
        }
    }

    fn placement(x: f32, depth: f32) -> BlockWireInstance {
        BlockWireInstance {
            translation: [x, 0.0, 0.0],
            translation_low: [0.0; 3],
            depth: [depth, 0.0],
            linear: super::IDENTITY_ROWS,
        }
    }

    fn constant(red: f32) -> WireConst {
        WireConst {
            color: [red, 1.0, 1.0, 1.0],
            ..bytemuck::Zeroable::zeroed()
        }
    }

    fn line_of(reference: &str) -> WireModel {
        WireModel::solid(
            reference.to_string(),
            vec![[0.0; 3], [1.0, 0.0, 0.0]],
            [1.0; 4],
            false,
        )
    }

    /// Whether a line drawn at `next` placements by references `next_owners`
    /// with `next_constant` shares the draw of one drawn by references 1 and 2
    /// at x = 0 and x = 10, depth 0.5, in white, both from base 0.
    fn shares(
        next_constant: WireConst,
        next: [BlockWireInstance; 2],
        next_owners: [&str; 2],
        mesh_edge: bool,
    ) -> bool {
        shares_from(next_constant, next, next_owners, mesh_edge, [0.0; 3])
    }

    /// [`shares`] for a line whose records sit at `next_base`.
    fn shares_from(
        next_constant: WireConst,
        next: [BlockWireInstance; 2],
        next_owners: [&str; 2],
        mesh_edge: bool,
        next_base: [f64; 3],
    ) -> bool {
        let first = [line_of("1"), line_of("2")];
        let second = next_owners.map(line_of);
        let first_members: Vec<BlockRef<'_>> = first.iter().map(Into::into).collect();
        let second_members: Vec<BlockRef<'_>> = second.iter().map(Into::into).collect();
        let white = constant(1.0);
        let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
        let previous = BlockDraw {
            mesh_edge: false,
            constant: &white,
            base: [0.0; 3],
            instances: &at,
            members: &first_members,
        };
        previous.shares_draw_with(&BlockDraw {
            mesh_edge,
            constant: &next_constant,
            base: next_base,
            instances: &next,
            members: &second_members,
        })
    }

    /// The draw depth the shaders give a line of `rank` at `parts`.
    fn drawn_at(parts: [f32; 2], rank: f32) -> f32 {
        parts[0] + rank * parts[1]
    }

    #[test]
    fn the_lines_of_one_copy_share_its_depth_and_keep_their_order() {
        let depths = [(1, [0.2, 0.1])].into_iter().collect();
        let mut lines = [line_of("1"), line_of("1")];
        lines[0].set_depth_override(Some(0.0));
        lines[1].set_depth_override(Some(1.0));
        let parts = lines.each_ref().map(|line| {
            let line = BlockRef::from(line);
            line.depth_parts(&depths, line.rank(false))
        });
        assert_eq!(parts[0], parts[1], "one placement record for both");
        assert_eq!(drawn_at(parts[0], 0.0), 0.2);
        assert!((drawn_at(parts[1], 1.0) - 0.3).abs() < 1e-6);
    }

    #[test]
    fn a_copy_of_another_rank_keeps_the_difference_in_its_base() {
        let depths = [(1, [0.2, 0.1])].into_iter().collect();
        let mut line = line_of("1");
        line.set_depth_override(Some(2.0));
        let line = BlockRef::from(&line);
        // Drawn with records of rank 0.5, it still lands at its own depth.
        let parts = line.depth_parts(&depths, 0.5);
        assert!((drawn_at(parts, 0.5) - 0.4).abs() < 1e-6);
        assert_eq!(line.rank(true), 0.0, "a 3D mesh edge draws at depth 0");
    }

    #[test]
    fn a_line_of_the_same_look_at_the_same_placements_shares_the_draw() {
        let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
        assert!(shares(constant(1.0), at, ["1", "2"], false));
    }

    #[test]
    fn a_line_of_another_look_draws_on_its_own() {
        let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
        assert!(!shares(constant(0.0), at, ["1", "2"], false));
        assert!(
            !shares(constant(1.0), at, ["1", "2"], true),
            "a 3D mesh edge"
        );
    }

    #[test]
    fn a_line_at_other_placements_or_depths_draws_on_its_own() {
        assert!(!shares(
            constant(1.0),
            [placement(0.0, 0.5), placement(20.0, 0.5)],
            ["1", "2"],
            false
        ));
        assert!(
            !shares(
                constant(1.0),
                [placement(0.0, 0.5), placement(10.0, 0.6)],
                ["1", "2"],
                false
            ),
            "a line ordered apart from its block siblings"
        );
    }

    #[test]
    fn a_line_of_other_references_draws_on_its_own() {
        // Same places, other references: a move of reference 2 would move a
        // placement reference 3 draws with.
        let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
        assert!(!shares(constant(1.0), at, ["1", "3"], false));
        assert!(!shares(constant(1.0), at, ["2", "1"], false));
    }

    #[test]
    fn a_line_whose_records_sit_elsewhere_draws_on_its_own() {
        // A nested block drawn from its own expansion: the same placements
        // now, but measured from another base they round apart after a move.
        let at = [placement(0.0, 0.5), placement(10.0, 0.5)];
        assert!(!shares_from(
            constant(1.0),
            at,
            ["1", "2"],
            false,
            [5.0, 0.0, 0.0]
        ));
    }

    /// Lines of reference "1", each given as (look, base, rank, placements),
    /// as (look, base, rank) in the order `pack_order` packs them. The look
    /// is the red channel of the colour, the base an x.
    fn packed(lines: &[(f32, f64, f32, &[BlockWireInstance])]) -> Vec<(f32, f64, f32)> {
        let lines: Vec<_> = lines.iter().map(|&line| (line, "1", false)).collect();
        packed_as(&lines)
    }

    /// [`packed`] for lines each given with the reference that draws it and
    /// whether it is a 3D mesh edge.
    fn packed_as(
        lines: &[((f32, f64, f32, &[BlockWireInstance]), &str, bool)],
    ) -> Vec<(f32, f64, f32)> {
        use crate::scene::model::instance_model::RenderInstance;
        let wires: Vec<WireModel> = lines
            .iter()
            .map(|&((_, _, rank, _), reference, _)| {
                let mut wire = line_of(reference);
                wire.set_depth_override(Some(rank));
                wire
            })
            .collect();
        let prepared: Vec<_> = lines
            .iter()
            .zip(&wires)
            .enumerate()
            .map(|(source_id, (&((look, base, ..), _, mesh_edge), wire))| {
                let geometry = super::BlockGeometryRecords {
                    constant: constant(look),
                    records: Vec::new(),
                };
                let base = RenderInstance {
                    source_id: source_id as u64,
                    translation: [base, 0.0, 0.0],
                };
                (
                    mesh_edge,
                    vec![BlockRef::from(wire)],
                    base,
                    std::sync::Arc::new(geometry),
                )
            })
            .collect();
        let placed: Vec<Vec<BlockWireInstance>> =
            lines.iter().map(|&((.., at), ..)| at.to_vec()).collect();
        super::pack_order(&prepared, &placed)
            .into_iter()
            .map(|index| {
                let ((look, base, rank, _), ..) = lines[index];
                (look, base, rank)
            })
            .collect()
    }

    #[test]
    fn lines_go_in_the_draw_order_of_the_block() {
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
        // The block draws its looks in turn, and lists the line it draws
        // last first.
        assert_eq!(
            packed(&[
                (0.0, 0.0, 3.0, at),
                (1.0, 0.0, 2.0, at),
                (0.0, 0.0, 1.0, at),
                (1.0, 0.0, 0.0, at),
            ]),
            vec![
                (1.0, 0.0, 0.0),
                (0.0, 0.0, 1.0),
                (1.0, 0.0, 2.0),
                (0.0, 0.0, 3.0)
            ]
        );
    }

    #[test]
    fn lines_of_one_look_the_block_draws_one_after_another_are_neighbours() {
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
        assert_eq!(
            packed(&[
                (0.0, 0.0, 2.0, at),
                (1.0, 0.0, 1.0, at),
                (0.0, 0.0, 3.0, at),
                (1.0, 0.0, 0.0, at),
            ]),
            vec![
                (1.0, 0.0, 0.0),
                (1.0, 0.0, 1.0),
                (0.0, 0.0, 2.0),
                (0.0, 0.0, 3.0)
            ]
        );
    }

    #[test]
    fn lines_of_one_rank_go_together_by_look_and_base() {
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5)];
        assert_eq!(
            packed(&[
                (1.0, 0.0, 0.0, at),
                (0.0, 0.0, 0.0, at),
                (1.0, 5.0, 0.0, at),
                (1.0, 0.0, 0.0, at),
            ]),
            vec![
                (0.0, 0.0, 0.0),
                (1.0, 0.0, 0.0),
                (1.0, 0.0, 0.0),
                (1.0, 5.0, 0.0)
            ],
            "the two lines that can share a draw are neighbours"
        );
    }

    #[test]
    fn a_line_of_other_copies_keeps_its_place() {
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5)];
        assert_eq!(
            packed_as(&[
                ((1.0, 0.0, 2.0, at), "1", false),
                ((0.0, 0.0, 1.0, at), "2", false),
                ((1.0, 0.0, 0.0, at), "1", false),
            ]),
            vec![(1.0, 0.0, 2.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0)],
            "lines are only reordered among neighbours drawn by the same copies"
        );
    }

    #[test]
    fn a_line_whose_placements_hold_other_depths_keeps_its_place() {
        // The second copy holds the middle line at another rank than the
        // first copy does, and keeps the difference in its base: that line's
        // rank no longer compares with the others' as their depths do.
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
        let apart: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.9)];
        assert_eq!(
            packed(&[
                (1.0, 0.0, 2.0, at),
                (0.0, 0.0, 1.0, apart),
                (1.0, 0.0, 0.0, at)
            ]),
            vec![(1.0, 0.0, 2.0), (0.0, 0.0, 1.0), (1.0, 0.0, 0.0)]
        );
    }

    #[test]
    fn a_line_measured_from_another_base_still_goes_in_draw_order() {
        // A nested block drawn from its own expansion measures the same
        // placements from another base.
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
        let measured_apart: &[BlockWireInstance] = &[placement(-5.0, 0.5), placement(5.0, 0.5)];
        assert_eq!(
            packed(&[
                (1.0, 0.0, 2.0, at),
                (0.0, 5.0, 1.0, measured_apart),
                (1.0, 0.0, 0.0, at)
            ]),
            vec![(1.0, 0.0, 0.0), (0.0, 5.0, 1.0), (1.0, 0.0, 2.0)]
        );
    }

    #[test]
    fn the_mesh_edges_of_a_stretch_go_first() {
        // A 3D mesh edge draws at depth 0, behind the lines of its block:
        // listed among them, it neither ends their stretch nor keeps its
        // place in it.
        let at: &[BlockWireInstance] = &[placement(0.0, 0.5), placement(10.0, 0.5)];
        let edge: &[BlockWireInstance] = &[placement(0.0, 0.0), placement(10.0, 0.0)];
        assert_eq!(
            packed_as(&[
                ((1.0, 0.0, 2.0, at), "1", false),
                ((0.5, 0.0, 0.0, edge), "1", true),
                ((1.0, 0.0, 0.0, at), "1", false),
                ((0.0, 0.0, 1.0, at), "1", false),
            ]),
            vec![
                (0.5, 0.0, 0.0),
                (1.0, 0.0, 0.0),
                (0.0, 0.0, 1.0),
                (1.0, 0.0, 2.0)
            ]
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod grouping_tests {
    use super::{group_in_first_seen_order, group_with_map};

    /// A small deterministic generator, so the cases are the same every run.
    fn next(state: &mut u64) -> u64 {
        *state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        *state >> 33
    }

    #[test]
    fn sorted_grouping_matches_the_sequential_walk() {
        let mut state = 7;
        for &(count, keys) in &[
            (0usize, 1u64),
            (1, 1),
            (50, 3),
            (5_000, 40),
            (40_000, 9_000),
        ] {
            let items: Vec<((u64, bool), u32)> = (0..count)
                .map(|index| {
                    let key = (next(&mut state) % keys, next(&mut state) % 2 == 0);
                    (key, index as u32)
                })
                .collect();
            assert_eq!(
                group_in_first_seen_order(items.clone()),
                group_with_map(items),
                "{count} items over {keys} keys"
            );
        }
    }
}

#[cfg(test)]
mod bg_rule_tests {
    use super::{bg_rule_of, emit_wire_packed, rule_adapts, WireModel};
    use crate::display::screen_palette::{screen_rgb, screen_rgb_on_light, ON_LIGHT};

    fn line(rgb: [f32; 3]) -> WireModel {
        WireModel::solid(
            "line".to_string(),
            vec![[0.0; 3], [1.0, 0.0, 0.0]],
            [rgb[0], rgb[1], rgb[2], 1.0],
            false,
        )
    }

    #[test]
    fn a_palette_colour_goes_up_dark_with_its_entry_in_the_rule() {
        for (entry, (index, _)) in ON_LIGHT.iter().enumerate() {
            let [r, g, b] = screen_rgb(*index);
            let expected = ([r, g, b, 1.0], (1 + ((entry as u32 + 1) << 16)) as f32);
            for drawn in [screen_rgb(*index), screen_rgb_on_light(*index)] {
                let wire = line(drawn);
                assert_eq!(bg_rule_of(&wire, wire.color), expected, "index {index}");
            }
            assert!(rule_adapts(expected.1));
        }
    }

    #[test]
    fn colour_7_and_a_colour_by_value_name_no_entry() {
        let white = line([1.0; 3]);
        assert_eq!(bg_rule_of(&white, white.color), ([1.0; 4], 1.0));
        let grey = line([101.0 / 255.0; 3]);
        assert_eq!(bg_rule_of(&grey, grey.color), (grey.color, 0.0));
        let black_250 = line(screen_rgb(250));
        let rule_250 = bg_rule_of(&black_250, black_250.color).1;
        assert_eq!(rule_250, (1 + (27u32 << 16)) as f32);
    }

    /// The packed path rounds a colour to 8 bits; the rule still names the entry.
    #[test]
    fn a_packed_wire_carries_the_entry_beside_its_8_bit_colour() {
        let wire = line(screen_rgb(255));
        let instances = emit_wire_packed(&wire, wire.color, 0.0);
        assert_eq!(instances[0].color, [255; 4]);
        assert_eq!(instances[0]._reserved, (1 + (26u32 << 16)) as f32);
    }
}

#[cfg(test)]
mod sheet_zoom_tests {
    use super::{native_wire_chunk_len, see_through_spans, WireInstance};

    #[test]
    fn native_wire_chunks_leave_room_for_the_vertex_buffer_padding() {
        let stride = std::mem::size_of::<WireInstance>();
        let padding = iced::wgpu::COPY_BUFFER_ALIGNMENT as usize;
        for budget in [1024 * 1024, 32 * 1024 * 1024] {
            let count = native_wire_chunk_len(budget);
            assert!(count * stride + padding <= budget);
            assert!((count + 1) * stride + padding > budget);
            assert_eq!(native_wire_chunk_len(budget + padding), count + 1);
        }
        assert_eq!(native_wire_chunk_len(0), 1);
    }

    #[test]
    fn opaque_runs_have_no_late_draw_and_transparent_runs_stay_in_order() {
        assert!(see_through_spans(std::iter::empty()).is_empty());
        assert!(see_through_spans([false; 512].into_iter()).is_empty());
        let possible = (0..1000).map(|i| matches!(i, 0 | 1 | 300 | 305 | 999));
        assert_eq!(see_through_spans(possible), [0..2, 300..306, 999..1000]);
    }

    #[test]
    fn limiting_draws_never_drops_or_repeats_a_transparent_segment() {
        for gap in [1, 2, 127, 128, 129, 256, 511] {
            let input: Vec<_> = (0..65536).map(|i| i % gap == 0).collect();
            let spans = see_through_spans(input.iter().copied());
            assert!(spans.len() <= 128);
            let kept: Vec<_> = spans
                .into_iter()
                .flatten()
                .filter(|&i| input[i as usize])
                .collect();
            assert!(kept.into_iter().eq((0..65536).step_by(gap)));
        }
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn late_spans_share_the_uploaded_buffers_and_follow_the_current_overlay() {
        use super::super::{gpu_tests::test_device, Pipeline};
        use super::{WireGpu, WireModel};

        let (device, queue) = test_device();
        let mut slot = Pipeline::new(&device, &queue, iced::wgpu::TextureFormat::Rgba8Unorm);
        let mut lines: Vec<_> = (0..640)
            .map(|index| {
                WireModel::solid(
                    index.to_string(),
                    vec![[0.0; 3], [1.0, index as f32, 0.0]],
                    [1.0; 4],
                    false,
                )
            })
            .collect();
        lines[10].color[3] = 0.5;
        lines[600].color[3] = 0.25;
        let refs: Vec<_> = lines.iter().collect();
        let depths = Default::default();
        for layout in [slot.wire_const_bgl.as_ref(), None] {
            let mut late = Vec::new();
            let all = WireGpu::from_run_refs_with_late_pass(
                &device, &queue, &refs, &depths, false, layout, Some(&mut late),
            );
            assert_eq!(all.len(), 1);
            assert_eq!(all[0].instance_count, 640);
            assert_eq!(late.len(), 2);
            for (draw, first) in late.iter().zip([10, 600]) {
                assert_eq!(draw.instance_buffer, all[0].instance_buffer);
                assert_eq!(draw.const_buffer, all[0].const_buffer);
                assert_eq!(draw.first_instance, first);
                assert_eq!(draw.instance_count, 1);
            }
        }

        slot.upload_overlay_wires(&device, &queue, &lines, &depths, true);
        let shared = slot.upload_shared_overlay(&device, &queue, &lines, &depths, true);
        slot.attach_shared_overlay(std::sync::Arc::new(shared));
        assert_eq!(slot.gpu_overlay_late.len(), 4);
        slot.upload_preview_wires(&device, &queue, &[], &depths);
        assert_eq!(slot.gpu_overlay_late.len(), 4);
        slot.upload_overlay_wires(&device, &queue, &[], &depths, false);
        assert!(slot.gpu_overlay_late.is_empty());
    }
}
