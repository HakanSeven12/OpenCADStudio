// GPU buffers for triangle meshes.

use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
use crate::scene::slot_table::DrawDepthMap;
use iced::wgpu;

mod batch;
mod instanced;
mod material;
pub use batch::build_mesh_batch_filtered;
use instanced::build_instanced_chunks;
pub use material::*;

// ── Vertex layout ─────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub position_low: [f32; 3],
    pub uv_diffuse: [f32; 2],
    pub uv_specular: [f32; 2],
    pub uv_reflection: [f32; 2],
    pub uv_opacity: [f32; 2],
    pub uv_bump: [f32; 2],
    pub uv_refraction: [f32; 2],
    pub uv_normal: [f32; 2],
}

impl MeshVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, position) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, normal) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, position_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, uv_diffuse) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, uv_specular) as u64,
                shader_location: 10,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, uv_opacity) as u64,
                shader_location: 11,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshVertex, uv_refraction) as u64,
                shader_location: 12,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }

    /// Surface-independent layout for mesh edge pipelines.
    pub fn edge_layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshEdgeVertex, position) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshEdgeVertex, color) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshEdgeVertex, position_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshEdgeVertex, order) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshEdgeVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshPlainVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub position_low: [f32; 3],
}

impl MeshPlainVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshPlainVertex, position) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshPlainVertex, normal) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshPlainVertex, position_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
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
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshEdgeVertex {
    pub position: [f32; 3],
    /// Edges are opaque, so the fourth value is free: it carries the mean
    /// distance to the next edge of the mesh, see [`edge_spacing`].
    pub color: [f32; 4],
    pub position_low: [f32; 3],
    /// The mesh's place in the draw order, by which a wireframe draws its
    /// edges. An instance adds its own
    /// ([`MeshInstanceGpu::translation_low`]).
    pub order: f32,
}

/// One end of a triangle edge drawn as a line.
#[derive(Copy, Clone)]
struct WireEnd {
    vertex: u32,
    order: f32,
}

fn triangle_edges([a, b, c]: [u32; 3], order: f32) -> [WireEnd; 6] {
    [a, b, b, c, c, a].map(|vertex| WireEnd { vertex, order })
}

/// Where the object of `set` lies in the draw order (`Scene::solid_draw_order`).
pub fn order_of(set: &MeshLodSet, orders: &DrawDepthMap) -> f32 {
    set.entity_handle()
        .and_then(|handle| orders.get(&handle.value()))
        .map_or(0.0, |[order, _]| *order)
}

/// How far apart the edges of a mesh lie on average, in its own units. The
/// black edges over a shaded fill use it to step back where they would cover
/// the fill: a ground model of a million small triangles seen from afar.
fn edge_spacing(set: &MeshLodSet) -> f32 {
    let (high, low) = set.geometry_edges();
    let at = |index: usize| {
        let residual = low.get(index).copied().unwrap_or([0.0; 3]);
        glam::DVec3::from_array(std::array::from_fn(|axis| {
            f64::from(high[index][axis]) + f64::from(residual[axis])
        }))
    };
    let length: f64 = (0..high.len() / 2)
        .map(|edge| at(2 * edge).distance(at(2 * edge + 1)))
        .sum();
    let spacing = 2.0 * set.metrics.surface_area / length;
    if spacing.is_finite() && spacing > 0.0 {
        spacing as f32
    } else {
        f32::MAX
    }
}

fn spaced(color: [f32; 4], spacing: f32) -> [f32; 4] {
    [color[0], color[1], color[2], spacing]
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SilhouetteVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    pub position_low: [f32; 3],
}

impl SilhouetteVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(SilhouetteVertex, position) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(SilhouetteVertex, color) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(SilhouetteVertex, position_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }
}

/// What the draw order of ground is raised by, for the shaders to know it
/// (`BACKDROP` in draw_order.wgsl).
pub(in crate::scene) fn backdrop_order(backdrop: bool) -> f32 {
    if backdrop { 4.0 } else { 0.0 }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SilhouetteInstance {
    pub translation: [f32; 3],
    /// `w` as in [`MeshInstanceGpu::translation_low`].
    pub translation_low: [f32; 4],
}

impl SilhouetteInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(SilhouetteInstance, translation) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(SilhouetteInstance, translation_low) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshInstanceGpu {
    pub model_row_0: [f32; 4],
    pub model_row_1: [f32; 4],
    pub model_row_2: [f32; 4],
    /// The fourth value is the instance's place in the draw order, with
    /// [`BACKDROP`] added for a mesh that lies beneath the drawing.
    pub translation_low: [f32; 4],
    pub normal_row_0: [f32; 4],
    pub normal_row_1: [f32; 4],
    pub normal_row_2: [f32; 4],
}

impl MeshInstanceGpu {
    /// The instance of meshes drawn where they are.
    fn in_place(backdrop: bool) -> Self {
        let mut instance = Self::identity();
        instance.translation_low[3] = backdrop_order(backdrop);
        instance
    }

    fn identity() -> Self {
        Self {
            model_row_0: [1.0, 0.0, 0.0, 0.0],
            model_row_1: [0.0, 1.0, 0.0, 0.0],
            model_row_2: [0.0, 0.0, 1.0, 0.0],
            translation_low: [0.0; 4],
            normal_row_0: [1.0, 0.0, 0.0, 0.0],
            normal_row_1: [0.0, 1.0, 0.0, 0.0],
            normal_row_2: [0.0, 0.0, 1.0, 0.0],
        }
    }

    fn from_transform(transform: document::types::Transform, order: f32) -> Self {
        let m = transform.matrix.m;
        let translation = [m[0][3], m[1][3], m[2][3]];
        let translation_high = [
            translation[0] as f32,
            translation[1] as f32,
            translation[2] as f32,
        ];
        let linear = glam::DMat3::from_cols_array(&[
            m[0][0], m[1][0], m[2][0], m[0][1], m[1][1], m[2][1], m[0][2], m[1][2], m[2][2],
        ]);
        let normal = if linear.determinant().abs() > 1e-18 {
            linear.inverse().transpose()
        } else {
            glam::DMat3::IDENTITY
        };
        let n = normal.to_cols_array();
        Self {
            model_row_0: [
                m[0][0] as f32,
                m[0][1] as f32,
                m[0][2] as f32,
                translation_high[0],
            ],
            model_row_1: [
                m[1][0] as f32,
                m[1][1] as f32,
                m[1][2] as f32,
                translation_high[1],
            ],
            model_row_2: [
                m[2][0] as f32,
                m[2][1] as f32,
                m[2][2] as f32,
                translation_high[2],
            ],
            translation_low: [
                (translation[0] - translation_high[0] as f64) as f32,
                (translation[1] - translation_high[1] as f64) as f32,
                (translation[2] - translation_high[2] as f64) as f32,
                order,
            ],
            normal_row_0: [n[0] as f32, n[3] as f32, n[6] as f32, 0.0],
            normal_row_1: [n[1] as f32, n[4] as f32, n[7] as f32, 0.0],
            normal_row_2: [n[2] as f32, n[5] as f32, n[8] as f32, 0.0],
        }
    }

    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, model_row_0) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, model_row_1) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, model_row_2) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, translation_low) as u64,
                shader_location: 8,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, normal_row_0) as u64,
                shader_location: 9,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, normal_row_1) as u64,
                shader_location: 13,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(MeshInstanceGpu, normal_row_2) as u64,
                shader_location: 14,
                format: wgpu::VertexFormat::Float32x4,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

// ── Batched mesh buffers ──────────────────────────────────────────────────
//
// One GPU allocation per solid means one vertex/index bind + draw call per solid —
// ~10k draw calls a frame on a heavy 3D model, which strangles the GPU front
// end. The batch concatenates every solid's LOD0 geometry into a handful of
// large buffers (split only to stay under the 256 MB per-buffer cap), so the
// whole mesh set draws in a few calls. Vertices already carry their own colour,
// so no per-mesh state is needed between draws. Built once per geometry epoch —
// selection/hover no longer rebuild it (that tint is dropped in the batch path).

#[derive(Clone)]
pub struct MeshBatchChunk {
    pub vertex_buffer: wgpu::Buffer,
    pub compact_vertices: bool,
    /// Opaque triangle indices (mesh colour alpha ≈ 1). Drawn with depth write.
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    /// Transparent triangle indices (mesh colour alpha < 1). Drawn after the
    /// opaque fills with depth write disabled so they blend over — rather than
    /// erase — the geometry behind them.
    pub transp_index_buffer: wgpu::Buffer,
    pub transp_index_count: u32,
    /// Expanded triangle-edge line list for plain meshes that carry no B-rep
    /// edges. Keeping the edge endpoints together avoids coupling this buffer
    /// to the surface mesh's indexing and vertex representation.
    pub wire_vertex_buffer: wgpu::Buffer,
    pub wire_vertex_count: u32,
    /// B-rep feature edges of ACIS solids, as a standalone LineList vertex
    /// buffer (pairs of endpoints), drawn non-indexed. Empty for plain meshes.
    pub edge_vertex_buffer: wgpu::Buffer,
    pub edge_vertex_count: u32,
    /// Vertices after the edges in the same buffer: where the faces of a solid in a
    /// clipped block end at the cut. A view that paints the faces draws them too.
    pub border_vertex_count: u32,
    pub instance_buffer: wgpu::Buffer,
    pub instance_count: u32,
    pub highlight_ranges: Vec<MeshBatchRange>,
    pub handles: rustc_hash::FxHashSet<document::Handle>,
    pub material: Option<crate::scene::model::material_model::MeshMaterial>,
    pub face_color: [f32; 4],
    pub material_bind_group: Option<wgpu::BindGroup>,
    pub(super) material_memory: Option<MaterialMemory>,
    /// Display LODs of the opaque triangles, when any mesh here has them:
    /// one entry per opaque part, in `index_buffer` order, covering it all.
    /// Empty draws `index_buffer` whole.
    pub lod_entries: Vec<MeshLodEntry>,
    /// The LOD 1 and LOD 2 index buffers the entries' ranges point into,
    /// over this chunk's own vertex buffer.
    pub lod_index_buffers: Vec<wgpu::Buffer>,
    /// Set on a chunk of instances that carries display LODs: the bounds
    /// that hold all of its instances. Its one entry in `lod_entries` then
    /// covers every opaque triangle and holds the box of the largest
    /// instance, and all the instances draw the level that box needs where
    /// these bounds come closest to the eye ([`instance_lod_boxes`]).
    pub instance_lod_bounds: Option<[f32; 6]>,
    /// The world box of all a chunk of instances draws, where it is known.
    pub bounds: Option<[f32; 6]>,
    /// The upload this chunk came with.
    pub upload: MeshUpload,
}

impl MeshBatchChunk {
    /// How many vertices of the edge buffer a view that paints the faces draws.
    pub fn painted_edge_count(&self) -> u32 {
        self.edge_vertex_count + self.border_vertex_count
    }
}

/// One packing of objects into chunks, and how many objects it packed. Chunks
/// of one upload lie next to each other in the resident batch.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshUpload {
    pub id: u64,
    pub objects: usize,
}

impl MeshUpload {
    /// Mark `chunks` as one upload of their own.
    pub fn stamp(chunks: &mut [MeshBatchChunk]) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let handles: rustc_hash::FxHashSet<_> =
            chunks.iter().flat_map(|chunk| chunk.handles.iter()).collect();
        let upload = Self {
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            objects: handles.len(),
        };
        for chunk in chunks {
            chunk.upload = upload;
        }
    }
}

/// One opaque part of a chunk at each display LOD: `ranges[level]` is
/// `(start, count)` in `index_buffer` for level 0 and in
/// `lod_index_buffers[level - 1]` above it; a count of 0 means the part has
/// no such level and draws level 0.
#[derive(Clone, Copy, Debug)]
pub struct MeshLodEntry {
    /// World bounds `[min_x, min_y, min_z, max_x, max_y, max_z]`.
    pub aabb: [f32; 6],
    pub ranges: [(u32, u32); 3],
}

#[derive(Clone, Copy)]
pub struct MeshBatchRange {
    pub handle: document::Handle,
    pub index_start: u32,
    pub index_count: u32,
    pub transparent: bool,
    pub instance_start: u32,
    pub instance_count: u32,
}

struct MeshBatchStubs {
    index: wgpu::Buffer,
    vertex: wgpu::Buffer,
}

impl MeshBatchStubs {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            index: super::gpu_upload::upload_buffer(
                device,
                queue,
                "mesh.batch.empty_ibuf",
                &[0u32],
                wgpu::BufferUsages::INDEX,
            ),
            vertex: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mesh.batch.empty_vbuf"),
                size: std::mem::size_of::<MeshVertex>() as u64,
                usage: wgpu::BufferUsages::VERTEX,
                mapped_at_creation: false,
            }),
        }
    }
}

/// Where chunks are uploaded to.
#[derive(Clone, Copy)]
struct MeshUploads<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    stubs: &'a MeshBatchStubs,
}

/// What goes into the buffers of a new chunk.
struct ChunkContents<'a> {
    verts: &'a [MeshVertex],
    indices: &'a [u32],
    transp_indices: &'a [u32],
    wire_indices: &'a [WireEnd],
    edge_verts: &'a [MeshEdgeVertex],
    highlight_ranges: &'a [MeshBatchRange],
    /// None stands for one, in place.
    instances: &'a [MeshInstanceGpu],
    handles: &'a rustc_hash::FxHashSet<document::Handle>,
    bounds: Option<[f32; 6]>,
    material: Option<&'a crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
    /// The buffers of a chunk that uploaded the same vertices and edges.
    shared_vertex_buffer: Option<wgpu::Buffer>,
    shared_edge_buffer: Option<wgpu::Buffer>,
}

impl<'a> ChunkContents<'a> {
    /// No geometry yet.
    fn none_of(
        handles: &'a rustc_hash::FxHashSet<document::Handle>,
        material: Option<&'a crate::scene::model::material_model::MeshMaterial>,
        face_color: [f32; 4],
    ) -> Self {
        Self {
            verts: &[],
            indices: &[],
            transp_indices: &[],
            wire_indices: &[],
            edge_verts: &[],
            highlight_ranges: &[],
            instances: &[],
            handles,
            bounds: None,
            material,
            face_color,
            shared_vertex_buffer: None,
            shared_edge_buffer: None,
        }
    }
}

fn make_chunk(uploads: MeshUploads<'_>, contents: ChunkContents<'_>) -> MeshBatchChunk {
    let MeshUploads { device, queue, stubs } = uploads;
    let ChunkContents {
        verts,
        indices,
        transp_indices,
        wire_indices,
        edge_verts,
        highlight_ranges,
        instances,
        handles,
        bounds,
        material,
        face_color,
        shared_vertex_buffer,
        shared_edge_buffer,
    } = contents;
    let mk_index = |data: &[u32], label: &'static str| {
        if data.is_empty() {
            return stubs.index.clone();
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: std::mem::size_of_val(data) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(data));
        buffer
    };
    let mk_vertex = |data: &[MeshVertex], label: &'static str| {
        if data.is_empty() {
            return stubs.vertex.clone();
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: std::mem::size_of_val(data) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(data));
        buffer
    };
    let compact_vertices = !material_has_textures(material);
    let mk_plain_vertex = |data: &[MeshVertex]| {
        if data.is_empty() {
            return stubs.vertex.clone();
        }
        let compact: Vec<MeshPlainVertex> = data
            .iter()
            .map(|vertex| MeshPlainVertex {
                position: vertex.position,
                normal: vertex.normal,
                position_low: vertex.position_low,
            })
            .collect();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh.batch.plain_vbuf"),
            size: std::mem::size_of_val(compact.as_slice()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&compact));
        buffer
    };
    let mk_edge_vertex = |data: &[MeshEdgeVertex], label: &'static str| {
        if data.is_empty() {
            return stubs.vertex.clone();
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: std::mem::size_of_val(data) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&buffer, 0, bytemuck::cast_slice(data));
        buffer
    };
    let identity = [MeshInstanceGpu::identity()];
    let instance_data = if instances.is_empty() {
        &identity[..]
    } else {
        instances
    };
    let mut wire_vertices = Vec::with_capacity(wire_indices.len());
    for line in wire_indices.as_chunks::<2>().0 {
        let (Some(start), Some(end)) = (
            verts.get(line[0].vertex as usize),
            verts.get(line[1].vertex as usize),
        ) else {
            continue;
        };
        for vertex in [start, end] {
            wire_vertices.push(MeshEdgeVertex {
                position: vertex.position,
                color: spaced(face_color, f32::MAX),
                position_low: vertex.position_low,
                order: line[0].order,
            });
        }
    }
    MeshBatchChunk {
        vertex_buffer: shared_vertex_buffer.unwrap_or_else(|| {
            if compact_vertices {
                mk_plain_vertex(verts)
            } else {
                mk_vertex(verts, "mesh.batch.vbuf")
            }
        }),
        compact_vertices,
        index_buffer: mk_index(indices, "mesh.batch.ibuf"),
        index_count: indices.len() as u32,
        transp_index_buffer: mk_index(transp_indices, "mesh.batch.transp_ibuf"),
        transp_index_count: transp_indices.len() as u32,
        wire_vertex_buffer: mk_edge_vertex(&wire_vertices, "mesh.batch.wire_vbuf"),
        wire_vertex_count: wire_vertices.len() as u32,
        edge_vertex_buffer: shared_edge_buffer
            .unwrap_or_else(|| mk_edge_vertex(edge_verts, "mesh.batch.edge_vbuf")),
        edge_vertex_count: edge_verts.len() as u32,
        border_vertex_count: 0,
        lod_entries: Vec::new(),
        lod_index_buffers: Vec::new(),
        instance_lod_bounds: None,
        bounds: bounds.filter(|bounds| bounds.iter().all(|v| v.is_finite())),
        instance_buffer: {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mesh.batch.instances"),
                size: std::mem::size_of_val(instance_data) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            queue.write_buffer(&buffer, 0, bytemuck::cast_slice(instance_data));
            buffer
        },
        instance_count: instance_data.len() as u32,
        highlight_ranges: highlight_ranges.to_vec(),
        handles: handles.clone(),
        material: material.cloned(),
        face_color,
        material_bind_group: None,
        material_memory: None,
        upload: MeshUpload::default(),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct MaterialBatchKey([u32; 40]);

fn material_key(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
) -> MaterialBatchKey {
    let mut key = [0u32; 40];
    key[2..6].copy_from_slice(&color.map(f32::to_bits));
    let Some(material) = material else {
        return MaterialBatchKey(key);
    };
    let handle = material.handle.map_or(0, |handle| handle.value());
    key[0] = handle as u32;
    key[1] = (handle >> 32) as u32;
    key[6..10].copy_from_slice(&material.diffuse.map(f32::to_bits));
    key[10..13].copy_from_slice(&material.ambient.map(f32::to_bits));
    key[13..16].copy_from_slice(&material.specular.map(f32::to_bits));
    key[16] = material.gloss.to_bits();
    key[17] = material.reflectivity.to_bits();
    key[18] = material.self_illumination.to_bits();
    key[19] = material.translucence.to_bits();
    key[20] = material.refraction_index.to_bits();
    key[21] = material.luminance.to_bits();
    key[22] = material.two_sided as u32;
    key[23] = material.illumination_model as u32;
    key[24] = material.channel_flags as u32;
    key[25] = material.mode as u32;
    key[26] = material.indirect_bump_scale.to_bits();
    key[27] = material.reflectance_scale.to_bits();
    key[28] = material.transmittance_scale.to_bits();
    key[29] = material.luminance_mode as u32;
    key[30] = material.normal_map_method as u32;
    key[31] = material.normal_map_strength.to_bits();
    key[32] = material.is_anonymous as u32;
    key[33] = material.global_illumination as u32;
    key[34] = material.final_gather as u32;
    key[35] = material.color_bleed_scale.to_bits();
    key[36] = material.advanced_data_present as u32;
    let mapper = material_mapper_key(material);
    key[37] = mapper as u32;
    key[38] = (mapper >> 32) as u32;
    key[39] = material.mapper.is_some() as u32;
    MaterialBatchKey(key)
}

fn material_mapper_key(material: &crate::scene::model::material_model::MeshMaterial) -> u64 {
    use std::hash::{Hash, Hasher};
    let Some(mapper) = material.mapper else {
        return 0;
    };
    let mut hasher = rustc_hash::FxHasher::default();
    mapper.origin.map(f64::to_bits).hash(&mut hasher);
    for row in mapper.inverse_basis {
        row.map(f64::to_bits).hash(&mut hasher);
    }
    hasher.finish()
}

fn morton_axis(mut value: u32) -> u64 {
    value &= 0x3ff;
    let mut result = 0u64;
    for bit in 0..10 {
        result |= ((value >> bit) as u64 & 1) << (bit * 3);
    }
    result
}

fn mesh_spatial_key(set: &MeshLodSet, bounds: [f32; 6]) -> u64 {
    let center = [
        (set.world_aabb[0] + set.world_aabb[2]) * 0.5,
        (set.world_aabb[1] + set.world_aabb[3]) * 0.5,
        (set.z_aabb[0] + set.z_aabb[1]) * 0.5,
    ];
    let quantize = |value: f32, min: f32, max: f32| {
        let span = max - min;
        if !value.is_finite() || !span.is_finite() || span <= f32::EPSILON {
            0
        } else {
            (((value - min) / span).clamp(0.0, 1.0) * 1023.0).round() as u32
        }
    };
    let x = quantize(center[0], bounds[0], bounds[3]);
    let y = quantize(center[1], bounds[1], bounds[4]);
    let z = quantize(center[2], bounds[2], bounds[5]);
    morton_axis(x) | (morton_axis(y) << 1) | (morton_axis(z) << 2)
}

struct MeshBatchPart<'a> {
    set: &'a MeshLodSet,
    mesh: &'a MeshModel,
    uv_mesh: &'a MeshModel,
    entity_handle: Option<document::Handle>,
    display_color: [f32; 4],
    material: Option<&'a crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
    indices: std::sync::Arc<[u32]>,
    index_hash: u64,
    /// The part's triangles at display LODs 1 and 2, where it has them.
    lods: [Option<std::sync::Arc<[u32]>>; 2],
    include_faces: bool,
    include_edges: bool,
    part_slot: u32,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FacePartitionKey {
    instanced: bool,
    source: u64,
    base_material: MaterialBatchKey,
    face_materials: Vec<(u64, MaterialBatchKey)>,
    visual_style: [u64; 12],
    display_color: [u32; 4],
    include_faces: bool,
    include_edges: bool,
}

#[derive(Clone)]
struct CachedFacePart<'a> {
    material: Option<&'a crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
    indices: std::sync::Arc<[u32]>,
    index_hash: u64,
    lods: [Option<std::sync::Arc<[u32]>>; 2],
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct InstanceGroupKey {
    material: MaterialBatchKey,
    source: u64,
    part_slot: u32,
    index_count: usize,
    index_hash: u64,
    include_faces: bool,
    include_edges: bool,
    edge_color: Option<[u32; 4]>,
}

fn index_hash(indices: &[u32]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    indices.hash(&mut hasher);
    hasher.finish()
}

/// An opaque part on its way into a chunk's [`MeshLodEntry`] list.
struct PendingLod {
    chunk: usize,
    aabb: [f32; 6],
    range: (u32, u32),
    lods: [Option<Vec<u32>>; 2],
}

/// Gives each chunk holding a part with display LODs its LOD index buffers
/// and entries. A chunk whose entries would not cover its whole opaque index
/// buffer keeps none, and so draws level 0 as before.
fn attach_lods(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    chunks: &mut [MeshBatchChunk],
    pending: Vec<PendingLod>,
) {
    let mut pending = pending.into_iter().peekable();
    while let Some(first) = pending.next() {
        let at = first.chunk;
        let mut group = vec![first];
        while let Some(next) = pending.next_if(|next| next.chunk == at) {
            group.push(next);
        }
        let Some(chunk) = chunks.get_mut(at) else {
            continue;
        };
        let covered: u64 = group.iter().map(|part| part.range.1 as u64).sum();
        if group.iter().all(|part| part.lods.iter().all(Option::is_none))
            || covered != chunk.index_count as u64
        {
            continue;
        }
        let mut buffers: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
        chunk.lod_entries = group
            .into_iter()
            .map(|part| {
                let mut ranges = [part.range, (0, 0), (0, 0)];
                for (level, lod) in part.lods.into_iter().enumerate() {
                    if let Some(lod) = lod.filter(|lod| !lod.is_empty()) {
                        ranges[level + 1] = (buffers[level].len() as u32, lod.len() as u32);
                        buffers[level].extend(lod);
                    }
                }
                MeshLodEntry {
                    aabb: part.aabb,
                    ranges,
                }
            })
            .collect();
        chunk.lod_index_buffers = buffers
            .iter()
            .map(|data| lod_index_buffer(device, queue, data))
            .collect();
    }
}

/// The index buffer of one display level. A level no part has still gets a
/// (never drawn) buffer, so `lod_index_buffers[level - 1]` always exists.
fn lod_index_buffer(device: &wgpu::Device, queue: &wgpu::Queue, data: &[u32]) -> wgpu::Buffer {
    let bytes: &[u8] = if data.is_empty() {
        &[0; 4]
    } else {
        bytemuck::cast_slice(data)
    };
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("mesh.batch.lod_ibuf"),
        size: bytes.len() as u64,
        usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    queue.write_buffer(&buffer, 0, bytes);
    buffer
}

/// Gives a chunk of instances the display LODs of the geometry it repeats:
/// the two coarser index lists, over the vertex buffer the instances share,
/// and one entry for all of its opaque triangles. `largest` is the box of
/// its largest instance and `bounds` hold every instance.
fn attach_instance_lods(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    chunk: &mut MeshBatchChunk,
    lods: &[Option<std::sync::Arc<[u32]>>; 2],
    largest: [f32; 6],
    bounds: [f32; 6],
) {
    let level = |at: usize| lods[at].as_deref().unwrap_or(&[]);
    if chunk.index_count == 0 || (level(0).is_empty() && level(1).is_empty()) {
        return;
    }
    chunk.lod_index_buffers = (0..2)
        .map(|at| lod_index_buffer(device, queue, level(at)))
        .collect();
    chunk.lod_entries = vec![MeshLodEntry {
        aabb: largest,
        ranges: [
            (0, chunk.index_count),
            (0, level(0).len() as u32),
            (0, level(1).len() as u32),
        ],
    }];
    chunk.instance_lod_bounds = Some(bounds);
}

/// The boxes to measure for a chunk of instances: `largest`, the box of its
/// largest instance, moved inside `bounds` (which hold every instance) to
/// where they come closest to `eye` and to each of their corners. No
/// instance shows larger than the largest of these, so the level that one
/// takes is fine enough for all of them. Under an orthographic view they
/// all measure the same.
pub fn instance_lod_boxes(largest: [f32; 6], bounds: [f32; 6], eye: glam::DVec3) -> [[f32; 6]; 9] {
    let eye = [eye.x as f32, eye.y as f32, eye.z as f32];
    let half: [f32; 3] = std::array::from_fn(|axis| (largest[axis + 3] - largest[axis]) * 0.5);
    // Where the centre of an instance can sit along each axis.
    let low: [f32; 3] = std::array::from_fn(|axis| bounds[axis] + half[axis]);
    let high: [f32; 3] = std::array::from_fn(|axis| bounds[axis + 3] - half[axis]);
    std::array::from_fn(|candidate| {
        let centre: [f32; 3] = std::array::from_fn(|axis| {
            if low[axis] > high[axis] {
                (bounds[axis] + bounds[axis + 3]) * 0.5
            } else if candidate == 8 {
                eye[axis].clamp(low[axis], high[axis])
            } else if (candidate >> axis) & 1 == 0 {
                low[axis]
            } else {
                high[axis]
            }
        });
        std::array::from_fn(|slot| {
            if slot < 3 {
                centre[slot] - half[slot]
            } else {
                centre[slot - 3] + half[slot - 3]
            }
        })
    })
}

/// Screen-size thresholds of the LOD ladder, in pixels of projected
/// bounding-box diagonal: above the first draws level 0, below the second
/// level 2.
const LOD_THRESHOLDS: [f32; 2] = [200.0, 50.0];
/// How far past a threshold a mesh must move before its level changes, as a
/// fraction of the threshold, so one sitting on it does not flicker.
const LOD_HYSTERESIS: f32 = 0.15;

/// The display level for a projected diagonal of `pixels`, kept at
/// `previous` while the size is within the hysteresis band around the
/// threshold between them.
pub fn lod_level(pixels: f32, previous: Option<u8>) -> u8 {
    let plain = |margin: f32| {
        if pixels > LOD_THRESHOLDS[0] * margin {
            0
        } else if pixels > LOD_THRESHOLDS[1] * margin {
            1
        } else {
            2
        }
    };
    let Some(previous) = previous else {
        return plain(1.0);
    };
    // Coarser only once clearly below a threshold, finer only once clearly
    // above it.
    let coarser = plain(1.0 - LOD_HYSTERESIS);
    if coarser > previous {
        return coarser;
    }
    let finer = plain(1.0 + LOD_HYSTERESIS);
    if finer < previous {
        return finer;
    }
    previous
}

/// The level `entry` draws when `level` is due: a part without that level
/// draws the next finer one it has.
pub fn drawn_level(entry: &MeshLodEntry, level: u8) -> usize {
    (0..=usize::from(level).min(2))
        .rev()
        .find(|&level| entry.ranges[level].1 != 0)
        .unwrap_or(0)
}

/// Whether nothing in a world box can show under the eye-relative view-projection `view_rot`: it
/// lies past one side of the screen, with a little to spare for the width of its edges.
pub fn off_screen(aabb: [f32; 6], view_rot: &glam::Mat4, eye: glam::DVec3) -> bool {
    const REACH: f32 = 1.05;
    // The box was rounded to `f32`: by half a unit at ten million.
    let aabb: [f64; 6] = std::array::from_fn(|side| {
        let (at, spare) = (aabb[side] as f64, aabb[side].abs() as f64 * f32::EPSILON as f64);
        if side < 3 { at - spare } else { at + spare }
    });
    let mut past = [true; 4];
    for corner in 0..8 {
        let world = glam::DVec3::new(
            aabb[if corner & 1 == 0 { 0 } else { 3 }],
            aabb[if corner & 2 == 0 { 1 } else { 4 }],
            aabb[if corner & 4 == 0 { 2 } else { 5 }],
        );
        let clip = *view_rot * (world - eye).as_vec3().extend(1.0);
        if !clip.is_finite() {
            return false;
        }
        let edge = clip.w * REACH;
        for (side, at) in past.iter_mut().zip([-clip.x, clip.x, -clip.y, clip.y]) {
            *side &= at > edge;
        }
    }
    past.contains(&true)
}

/// Projected diagonal, in pixels, of a world box under the eye-relative
/// view-projection `view_rot`; infinite when part of it is behind the eye.
pub fn projected_diagonal(
    aabb: [f32; 6],
    view_rot: &glam::Mat4,
    eye: glam::DVec3,
    viewport: [f32; 2],
) -> f32 {
    let (mut low, mut high) = (glam::Vec2::splat(f32::INFINITY), glam::Vec2::splat(f32::NEG_INFINITY));
    for corner in 0..8 {
        let world = glam::DVec3::new(
            aabb[if corner & 1 == 0 { 0 } else { 3 }] as f64,
            aabb[if corner & 2 == 0 { 1 } else { 4 }] as f64,
            aabb[if corner & 4 == 0 { 2 } else { 5 }] as f64,
        );
        let clip = *view_rot * (world - eye).as_vec3().extend(1.0);
        if clip.w <= 1e-6 || !clip.is_finite() {
            return f32::INFINITY;
        }
        let pixel = glam::Vec2::new(clip.x, clip.y) / clip.w * glam::Vec2::from(viewport) * 0.5;
        low = low.min(pixel);
        high = high.max(pixel);
    }
    (high - low).length()
}

fn optimize_triangle_indices(indices: &[u32], vertex_count: usize) -> std::sync::Arc<[u32]> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        meshopt::optimize::optimize_vertex_cache(indices, vertex_count).into()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = vertex_count;
        indices.into()
    }
}

fn visual_style_partition_key(
    style: Option<&crate::scene::model::visual_style_model::MeshVisualStyle>,
) -> [u64; 12] {
    let mut key = [0; 12];
    let Some(style) = style else {
        return key;
    };
    key[0] = style.face_lighting_model as u64;
    key[1] = style.face_color_mode as u64;
    key[2] = style.face_modifier as u64;
    key[3] = style.face_opacity.to_bits() as u64;
    if let Some(color) = style.mono_color {
        key[4] = 1;
        for (slot, value) in key[5..9].iter_mut().zip(color) {
            *slot = value.to_bits() as u64;
        }
    }
    key
}

#[derive(Default)]
struct InstancedBuildProfile {
    vertices: std::time::Duration,
    edges: std::time::Duration,
    instances: std::time::Duration,
    upload: std::time::Duration,
    vertex_count: usize,
    edge_count: usize,
    index_count: usize,
    chunk_count: usize,
}

impl InstancedBuildProfile {
    fn add(&mut self, profile: Self) {
        self.vertices += profile.vertices;
        self.edges += profile.edges;
        self.instances += profile.instances;
        self.upload += profile.upload;
        self.vertex_count += profile.vertex_count;
        self.edge_count += profile.edge_count;
        self.index_count += profile.index_count;
        self.chunk_count += profile.chunk_count;
    }

    fn record(&self) {
        crate::perf_record!(
            "[perf] mesh-instanced vertices={:.1} edges={:.1} instances={:.1} upload={:.1} chunks={} verts={} edge_verts={} indices={}",
            self.vertices.as_secs_f64() * 1000.0,
            self.edges.as_secs_f64() * 1000.0,
            self.instances.as_secs_f64() * 1000.0,
            self.upload.as_secs_f64() * 1000.0,
            self.chunk_count,
            self.vertex_count,
            self.edge_count,
            self.index_count,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct InstancedVertexKey {
    source: u64,
    material: u64,
    compact: bool,
}

#[derive(Default)]
struct InstancedBufferCache {
    vertices: rustc_hash::FxHashMap<InstancedVertexKey, wgpu::Buffer>,
    edges: rustc_hash::FxHashMap<(u64, [u32; 4]), wgpu::Buffer>,
}

fn material_has_textures(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> bool {
    material.is_some_and(|material| {
        [
            &material.diffuse_map,
            &material.specular_map,
            &material.reflection_map,
            &material.opacity_map,
            &material.bump_map,
            &material.refraction_map,
            &material.normal_map,
        ]
        .into_iter()
        .any(|map| map.image.is_some())
    })
}

fn material_has_box_projection(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> bool {
    material.is_some_and(|material| {
        [
            &material.diffuse_map,
            &material.specular_map,
            &material.reflection_map,
            &material.opacity_map,
            &material.bump_map,
            &material.refraction_map,
            &material.normal_map,
        ]
        .into_iter()
        .any(|map| map.image.is_some() && map.projection == 2)
    })
}

fn triangle_mapping_normal(mesh: &MeshModel, triangle: &[u32]) -> [f32; 3] {
    let vertex = |corner: usize| {
        let index = triangle[corner] as usize;
        (
            mesh.verts[index],
            mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]),
        )
    };
    let (a, a_low) = vertex(0);
    let (b, b_low) = vertex(1);
    let (c, c_low) = vertex(2);
    let ab = [
        (b[0] - a[0]) + (b_low[0] - a_low[0]),
        (b[1] - a[1]) + (b_low[1] - a_low[1]),
        (b[2] - a[2]) + (b_low[2] - a_low[2]),
    ];
    let ac = [
        (c[0] - a[0]) + (c_low[0] - a_low[0]),
        (c[1] - a[1]) + (c_low[1] - a_low[1]),
        (c[2] - a[2]) + (c_low[2] - a_low[2]),
    ];
    let normal = [
        ab[1] * ac[2] - ab[2] * ac[1],
        ab[2] * ac[0] - ab[0] * ac[2],
        ab[0] * ac[1] - ab[1] * ac[0],
    ];
    let length = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if length > f32::EPSILON {
        [normal[0] / length, normal[1] / length, normal[2] / length]
    } else {
        mesh.normals
            .get(triangle[0] as usize)
            .copied()
            .unwrap_or([0.0, 1.0, 0.0])
    }
}

fn mesh_bounds(mesh: &MeshModel) -> [f32; 6] {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for (index, high) in mesh.verts.iter().copied().enumerate() {
        let low = mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
        for axis in 0..3 {
            let value = high[axis] + low[axis];
            bounds[axis] = bounds[axis].min(value);
            bounds[axis + 3] = bounds[axis + 3].max(value);
        }
    }
    bounds
}

/// Concatenate every set's first non-empty LOD into a few large GPU buffers.
/// Returns the chunks plus the total triangle count drawn (for diagnostics).
///
/// Every emitted buffer stays under the device's `max_buffer_size` (default
/// 256 MB). Both the vertex buffer (`size_of::<MeshVertex>()` B/vert) and the
/// wire-index buffer (6 u32 = 24 B/triangle — the fattest index buffer) are
/// bounded; a single mesh too large for one chunk is split into triangle-soup
/// sub-chunks so an XREF-heavy model can never overflow a single buffer (#203).
/// Added objects packed on their own from this many on; fewer go to the small
/// working set, so drawing one at a time does not cost a draw call each.
const APPEND_FROM: usize = 256;
/// Uploads of about one size kept beside each other before they are packed
/// into one, each step of [`APPEND_FANOUT`] times as many objects being a size.
const APPEND_FANOUT: usize = 8;
/// Chunks of uploads of about one size that may lie beside each other: each
/// is a draw call, which costs far less than packing its objects again.
const APPEND_CHUNKS: usize = 256;

/// How many of `chunks` stay as they are when `added` objects join them; the
/// ones after are packed again together with the new. Uploads of one size are
/// packed into one of the next once they take many draw calls, so an object is
/// packed again a few times at most, however many batches come in. 0 packs
/// everything again. `None` when the new objects are too few for chunks
/// of their own. `drawn` tells whether a chunk still draws.
pub fn chunks_kept_by_append(
    uploads: &[MeshUpload],
    added: usize,
    drawn: impl Fn(usize) -> bool,
) -> Option<usize> {
    if added < APPEND_FROM {
        return None;
    }
    let mut kept = uploads.len();
    let mut objects = added;
    loop {
        let size = objects.ilog(APPEND_FANOUT);
        let (mut start, mut peers, mut joined) = (kept, 0, 0);
        while start > 0 {
            let upload = uploads[start - 1];
            let first = uploads[..start]
                .iter()
                .rposition(|other| other.id != upload.id)
                .map_or(0, |index| index + 1);
            if upload.objects.max(1).ilog(APPEND_FANOUT) > size || !(first..start).all(&drawn) {
                break;
            }
            peers += 1;
            joined += upload.objects;
            start = first;
        }
        if peers < APPEND_FANOUT - 1 || kept - start < APPEND_CHUNKS {
            break;
        }
        kept = start;
        objects += joined;
    }
    Some(kept)
}

pub fn build_mesh_batch(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sets: &[impl std::borrow::Borrow<MeshLodSet>],
    orders: &DrawDepthMap,
) -> (Vec<MeshBatchChunk>, u64) {
    build_mesh_batch_filtered(device, queue, sets, None, orders)
}

#[cfg(test)]
mod lod_selection_tests {
    use super::{drawn_level, instance_lod_boxes, lod_level, off_screen, projected_diagonal, MeshLodEntry};

    #[test]
    fn only_a_box_past_a_side_of_the_screen_is_off_it() {
        let eye = glam::DVec3::new(1000.0, 0.0, 0.0);
        let views = [
            glam::camera::rh::proj::directx::orthographic(-10.0, 10.0, -10.0, 10.0, -100.0, 100.0),
            // 10 to each side at 10 ahead.
            glam::camera::rh::proj::directx::perspective(std::f32::consts::FRAC_PI_2, 1.0, 0.1, 100.0),
        ];
        let at = |x: f32, y: f32, half: f32| {
            [1000.0 + x - half, y - half, -10.5, 1000.0 + x + half, y + half, -9.5]
        };
        for view in &views {
            for inside in [at(0.0, 0.0, 1.0), at(10.5, 0.0, 1.0), at(0.0, -10.5, 1.0), at(0.0, 0.0, 500.0)] {
                assert!(!off_screen(inside, view, eye), "{inside:?}");
            }
            for outside in [at(13.0, 0.0, 1.0), at(-13.0, 0.0, 1.0), at(0.0, 13.0, 1.0), at(0.0, -13.0, 1.0)] {
                assert!(off_screen(outside, view, eye), "{outside:?}");
            }
            assert!(!off_screen([f32::NAN; 6], view, eye));
        }
        // Far from the origin the box is rounded away from where the part is.
        let far = glam::DVec3::new(10_000_000.5, 0.0, 0.0);
        let close = glam::camera::rh::proj::directx::orthographic(-0.05, 0.05, -0.05, 0.05, -100.0, 100.0);
        let part = [far.x - 0.01, -0.01, -10.5, far.x + 0.01, 0.01, -9.5].map(|side| side as f32);
        assert!(!off_screen(part, &close, far));
        // Round the eye of a perspective view, part of it behind.
        assert!(!off_screen([990.0, -10.0, -10.0, 1010.0, 10.0, 10.0], &views[1], eye));
    }

    #[test]
    fn a_part_without_a_level_draws_the_next_finer_one() {
        let part = |ranges| MeshLodEntry {
            aabb: [0.0; 6],
            ranges,
        };
        let all = part([(0, 30), (0, 12), (0, 6)]);
        assert_eq!(drawn_level(&all, 2), 2);
        assert_eq!(drawn_level(&all, 1), 1);
        let no_level_2 = part([(0, 30), (0, 12), (0, 0)]);
        assert_eq!(drawn_level(&no_level_2, 2), 1);
        let none = part([(0, 30), (0, 0), (0, 0)]);
        assert_eq!(drawn_level(&none, 2), 0);
        assert_eq!(drawn_level(&none, 1), 0);
    }

    /// The largest size the boxes of [`instance_lod_boxes`] measure.
    fn largest_size(
        largest: [f32; 6],
        bounds: [f32; 6],
        view: &glam::Mat4,
        eye: glam::DVec3,
    ) -> f32 {
        instance_lod_boxes(largest, bounds, eye)
            .into_iter()
            .map(|aabb| projected_diagonal(aabb, view, eye, [200.0, 200.0]))
            .fold(0.0, f32::max)
    }

    #[test]
    fn instances_measure_as_one_of_them_under_an_orthographic_view() {
        // 1 world unit = 1 px. A 30 x 40 x 5 instance somewhere in a field
        // of them: 50 px wherever the field and the eye are.
        let ortho = glam::camera::rh::proj::directx::orthographic(-100.0, 100.0, -100.0, 100.0, -1000.0, 1000.0);
        let instance = [510.0, 210.0, 0.0, 540.0, 250.0, 5.0];
        let field = [-2000.0, -900.0, 0.0, 3000.0, 800.0, 60.0];
        for eye in [glam::DVec3::ZERO, glam::DVec3::new(900.0, -300.0, 500.0)] {
            let size = largest_size(instance, field, &ortho, eye);
            assert!((size - 50.0).abs() < 1e-2, "{size}");
        }
        // Every box keeps the size of the instance and stays in the field.
        for moved in instance_lod_boxes(instance, field, glam::DVec3::ZERO) {
            for axis in 0..3 {
                let size = moved[axis + 3] - moved[axis];
                assert!((size - (instance[axis + 3] - instance[axis])).abs() < 1e-3);
                assert!(
                    moved[axis] >= field[axis] - 1e-3 && moved[axis + 3] <= field[axis + 3] + 1e-3
                );
            }
        }
    }

    #[test]
    fn instances_measure_as_the_nearest_of_them_under_a_perspective_view() {
        // The eye looks down -Z from the origin at a field of unit cubes
        // between 10 and 100 away. None of them shows larger than the size
        // the boxes give, and the one nearest the eye shows about that size.
        let perspective = glam::camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 1000.0);
        let eye = glam::DVec3::ZERO;
        let field = [-40.0, -40.0, -100.0, 40.0, 40.0, -10.0];
        let cube = |x: f32, y: f32, z: f32| [x, y, z - 1.0, x + 1.0, y + 1.0, z];
        let limit = largest_size(cube(5.0, 5.0, -50.0), field, &perspective, eye);
        let mut seen = 0.0f32;
        for x in [-40.0, -17.0, -0.5, 12.0, 39.0] {
            for y in [-40.0, -3.0, 39.0] {
                for z in [-10.0, -33.0, -99.0] {
                    let size = projected_diagonal(cube(x, y, z), &perspective, eye, [200.0, 200.0]);
                    assert!(size <= limit * 1.001, "{size} > {limit} at {x} {y} {z}");
                    seen = seen.max(size);
                }
            }
        }
        assert!(seen > limit * 0.5, "{seen} of {limit}");
        // With the eye inside the field an instance can be as near as can be.
        let inside = largest_size(
            cube(5.0, 5.0, -50.0),
            [-40.0, -40.0, -100.0, 40.0, 40.0, 100.0],
            &perspective,
            eye,
        );
        assert!(inside.is_infinite());
    }

    #[test]
    fn an_instance_larger_than_its_field_is_measured_in_the_middle() {
        // Bounds narrower than the box on an axis (a rounding of either).
        let boxes = instance_lod_boxes(
            [0.0, 0.0, 0.0, 10.0, 10.0, 10.0],
            [100.0, 100.0, 100.0, 108.0, 130.0, 130.0],
            glam::DVec3::ZERO,
        );
        for moved in boxes {
            assert!((moved[0] - 99.0).abs() < 1e-4 && (moved[3] - 109.0).abs() < 1e-4);
        }
    }

    #[test]
    fn a_mesh_on_a_threshold_keeps_its_level_until_clearly_past_it() {
        assert_eq!(lod_level(300.0, None), 0);
        assert_eq!(lod_level(100.0, None), 1);
        assert_eq!(lod_level(20.0, None), 2);
        // Just under 200 px: a fresh mesh drops to 1, one already at 0 stays.
        assert_eq!(lod_level(195.0, None), 1);
        assert_eq!(lod_level(195.0, Some(0)), 0);
        assert_eq!(lod_level(165.0, Some(0)), 1);
        // And back up only once clearly above.
        assert_eq!(lod_level(205.0, Some(1)), 1);
        assert_eq!(lod_level(240.0, Some(1)), 0);
        // A jump across both thresholds lands in one step.
        assert_eq!(lod_level(10.0, Some(0)), 2);
        assert_eq!(lod_level(1000.0, Some(2)), 0);
    }

    #[test]
    fn a_box_projects_to_its_pixel_diagonal() {
        // Orthographic: 1 world unit = 1 px across a 200 px viewport.
        let ortho = glam::camera::rh::proj::directx::orthographic(-100.0, 100.0, -100.0, 100.0, -1000.0, 1000.0);
        let size = projected_diagonal(
            [10.0, 10.0, 0.0, 40.0, 50.0, 5.0],
            &ortho,
            glam::DVec3::ZERO,
            [200.0, 200.0],
        );
        assert!((size - 50.0).abs() < 1e-3, "{size}");
        // A box straddling the eye in perspective is as large as can be.
        let perspective = glam::camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 100.0);
        let behind = projected_diagonal(
            [-1.0, -1.0, -1.0, 1.0, 1.0, 1.0],
            &perspective,
            glam::DVec3::ZERO,
            [200.0, 200.0],
        );
        assert!(behind.is_infinite());
    }
}

#[cfg(test)]
mod texture_limit_tests {
    use super::{downscale_rgba_to_limit, opacity_image_is_binary_cutout};
    use crate::scene::model::material_model::MaterialImage;
    use std::sync::Arc;

    #[test]
    fn binary_opacity_image_uses_cutout_rendering() {
        let image = MaterialImage {
            width: 2,
            height: 1,
            rgba: Arc::new(vec![0, 0, 0, 255, 255, 255, 255, 255]),
            path: String::new(),
        };
        assert!(opacity_image_is_binary_cutout(&image));

        let blended = MaterialImage {
            rgba: Arc::new(vec![127, 127, 127, 255]),
            width: 1,
            height: 1,
            path: String::new(),
        };
        assert!(!opacity_image_is_binary_cutout(&blended));
    }

    #[test]
    fn object_mapped_uv_is_stable_at_large_coordinates() {
        let map = crate::scene::model::material_model::MeshTextureMap::default();
        let identity = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let local_mapper = crate::scene::model::material_model::MeshMaterialMapper {
            origin: [1.0, 2.0, 3.0],
            inverse_basis: identity,
            normal_basis: identity,
        };
        let local = super::material_map_uv(
            &map,
            Some(&local_mapper),
            super::MappedPoint {
                position: [3.0, 4.0, 5.0],
                position_low: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
                bounds: [1.0, 2.0, 3.0, 11.0, 12.0, 13.0],
            },
            super::MappedPoint {
                position: [3.0, 4.0, 5.0],
                position_low: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
                bounds: [1.0, 2.0, 3.0, 11.0, 12.0, 13.0],
            },
        );
        let shifted_mapper = crate::scene::model::material_model::MeshMaterialMapper {
            origin: [1_200_001.0, -799_998.0, 3.0],
            inverse_basis: identity,
            normal_basis: identity,
        };
        let shifted = super::material_map_uv(
            &map,
            Some(&shifted_mapper),
            super::MappedPoint {
                position: [1_200_003.0, -799_996.0, 5.0],
                position_low: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
                bounds: [1_200_001.0, -799_998.0, 3.0, 1_200_011.0, -799_988.0, 13.0],
            },
            super::MappedPoint {
                position: [1_200_003.0, -799_996.0, 5.0],
                position_low: [0.0; 3],
                normal: [0.0, 0.0, 1.0],
                bounds: [1_200_001.0, -799_998.0, 3.0, 1_200_011.0, -799_988.0, 13.0],
            },
        );
        assert_eq!(local, shifted);
    }

    #[test]
    fn downscale_keeps_both_dimensions_within_the_limit() {
        // A wide-and-short image: the limit is only crossed by width, but
        // both dimensions must come out <= limit and aspect ratio preserved.
        let (w, h) = (500u32, 10u32);
        let rgba = vec![0u8; (w * h * 4) as usize];
        let (new_w, new_h, buf) =
            downscale_rgba_to_limit(w, h, &rgba, 200).expect("well-formed input must resize");
        assert!(
            new_w <= 200 && new_h <= 200,
            "both dimensions must respect the limit, got {new_w}x{new_h}"
        );
        assert_eq!(
            buf.len(),
            (new_w * new_h * 4) as usize,
            "the returned buffer must match its reported dimensions"
        );
        // Aspect ratio 50:1 should be preserved within rounding.
        let ratio = new_w as f64 / new_h as f64;
        assert!(
            (ratio - 50.0).abs() < 1.0,
            "expected aspect ratio near 50:1, got {ratio}"
        );
    }

    #[test]
    fn downscale_handles_a_square_image_over_the_limit() {
        let (w, h) = (300u32, 300u32);
        let rgba = vec![255u8; (w * h * 4) as usize];
        let (new_w, new_h, buf) =
            downscale_rgba_to_limit(w, h, &rgba, 128).expect("well-formed input must resize");
        assert_eq!(new_w, 128);
        assert_eq!(new_h, 128);
        assert_eq!(buf.len(), (128 * 128 * 4) as usize);
    }

    #[test]
    fn downscale_rejects_a_buffer_whose_length_does_not_match_its_dimensions() {
        // Corrupt/mismatched input (audit's "validate decoded byte length" ask):
        // must fail cleanly, not panic or silently misread the buffer.
        let rgba = vec![0u8; 10];
        assert!(downscale_rgba_to_limit(1000, 1000, &rgba, 512).is_none());
    }
    #[test]
    fn malformed_material_images_are_rejected_even_below_the_texture_limit() {
        for (width, height, pixels) in [
            (0, 1, vec![]),
            (1, 0, vec![]),
            (1, 1, vec![0; 3]),
            (1, 1, vec![0; 5]),
        ] {
            assert!(!super::valid_rgba_size(width, height, &pixels));
            assert!(downscale_rgba_to_limit(width, height, &pixels, 16).is_none());
        }
        assert!(downscale_rgba_to_limit(1, 1, &[0; 4], 0).is_none());
    }
}
