// GPU buffers for triangle meshes.

use crate::scene::model::mesh_model::{MeshLodSet, MeshModel};
use crate::scene::slot_table::DrawDepthMap;
use iced::wgpu;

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

fn make_chunk(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    stubs: &MeshBatchStubs,
    verts: &[MeshVertex],
    indices: &[u32],
    transp_indices: &[u32],
    wire_indices: &[WireEnd],
    edge_verts: &[MeshEdgeVertex],
    highlight_ranges: &[MeshBatchRange],
    instances: &[MeshInstanceGpu],
    handles: &rustc_hash::FxHashSet<document::Handle>,
    bounds: Option<[f32; 6]>,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
    vertex_buffer_override: Option<wgpu::Buffer>,
    edge_buffer_override: Option<wgpu::Buffer>,
) -> MeshBatchChunk {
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
    for line in wire_indices.chunks_exact(2) {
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
        vertex_buffer: vertex_buffer_override.unwrap_or_else(|| {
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
        edge_vertex_buffer: edge_buffer_override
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

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct MaterialMapParams {
    /// diffuse, specular, reflection and opacity blend factors.
    blends0: [f32; 4],
    /// Presence bits for the same four maps.
    present0: [u32; 4],
    /// bump, refraction, normal and reserved blend factors.
    blends1: [f32; 4],
    /// Presence bits for the same four maps.
    present1: [u32; 4],
    /// Tiling modes for diffuse, specular, reflection and opacity.
    tiling0: [u32; 4],
    /// Tiling modes for bump, refraction, normal and reserved.
    tiling1: [u32; 4],
    /// Two-sided, normal-map method, global-illumination and final-gather modes.
    render_modes: [u32; 4],
    /// Advanced-data-present, anonymous and two reserved source-state bits.
    source_state: [u32; 4],
    /// Color-bleed scale and reserved render values.
    indirect: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshSurfaceParams {
    face_color: [f32; 4],
    material: [f32; 4],
    specular: [f32; 4],
    ambient: [f32; 4],
    advanced: [f32; 4],
    flags: [u32; 4],
}

fn valid_rgba_size(width: u32, height: u32, pixels: &[u8]) -> bool {
    width > 0
        && height > 0
        && (width as usize)
            .checked_mul(height as usize)
            .and_then(|size| size.checked_mul(4))
            == Some(pixels.len())
}

fn downscale_rgba_to_limit(
    width: u32,
    height: u32,
    rgba: &[u8],
    limit: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if limit == 0 || !valid_rgba_size(width, height, rgba) {
        return None;
    }
    let buffer = image::RgbaImage::from_raw(width, height, rgba.to_vec())?;
    let scale = (limit as f64 / width.max(height) as f64).min(1.0);
    let new_width = ((width as f64 * scale).round() as u32).clamp(1, limit);
    let new_height = ((height as f64 * scale).round() as u32).clamp(1, limit);
    let resized = image::imageops::resize(
        &buffer,
        new_width,
        new_height,
        image::imageops::FilterType::Triangle,
    );
    Some((new_width, new_height, resized.into_raw()))
}

fn upload_rgba_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    label: &'static str,
    image: Option<&crate::scene::model::material_model::MaterialImage>,
    fallback: [u8; 4],
    srgb: bool,
) -> wgpu::TextureView {
    let limit = device.limits().max_texture_dimension_2d.max(1);
    let resized;
    let image = image.filter(|image| valid_rgba_size(image.width, image.height, &image.rgba));
    let (width, height, pixels): (u32, u32, &[u8]) = match image {
        Some(image) if image.width > limit || image.height > limit => {
            match downscale_rgba_to_limit(image.width, image.height, &image.rgba, limit) {
                Some((w, h, buf)) => {
                    resized = buf;
                    (w, h, resized.as_slice())
                }
                None => (1, 1, fallback.as_slice()),
            }
        }
        Some(image) => (image.width, image.height, image.rgba.as_slice()),
        None => (1, 1, fallback.as_slice()),
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        },
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        texture.as_image_copy(),
        pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[derive(Clone)]
pub(super) struct MaterialMemory {
    resources: std::sync::Arc<MeshMaterialResources>,
    surface: wgpu::Buffer,
}

impl MaterialMemory {
    pub(super) fn gpu_bytes<'a>(&'a self, counter: &mut super::gpu_memory::ResourceCounter<'a>) -> u64 {
        let resources = &self.resources;
        let mut bytes = counter.buffer(&resources.params_buffer) + counter.buffer(&self.surface);
        for view in [
            &resources.diffuse_view,
            &resources.specular_view,
            &resources.reflection_view,
            &resources.opacity_view,
            &resources.bump_view,
            &resources.refraction_view,
            &resources.normal_view,
        ] {
            bytes += counter.texture(view.texture());
        }
        bytes
    }
}

pub struct MeshMaterialResources {
    diffuse_view: wgpu::TextureView,
    specular_view: wgpu::TextureView,
    reflection_view: wgpu::TextureView,
    opacity_view: wgpu::TextureView,
    bump_view: wgpu::TextureView,
    refraction_view: wgpu::TextureView,
    normal_view: wgpu::TextureView,
    diffuse_sampler: wgpu::Sampler,
    specular_sampler: wgpu::Sampler,
    reflection_sampler: wgpu::Sampler,
    opacity_sampler: wgpu::Sampler,
    bump_sampler: wgpu::Sampler,
    refraction_sampler: wgpu::Sampler,
    normal_sampler: wgpu::Sampler,
    params_buffer: wgpu::Buffer,
}

/// The uniform a material's maps are sampled with; with no images, the only
/// thing its GPU resources depend on.
fn material_map_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> MaterialMapParams {
    let channel_flags = material.map_or(0x7f, |material| material.channel_flags as u32);
    let channel_present = |channel: usize, bit: u32| {
        material.is_some_and(|material| {
            let maps = [
                &material.diffuse_map,
                &material.specular_map,
                &material.reflection_map,
                &material.opacity_map,
                &material.bump_map,
                &material.refraction_map,
                &material.normal_map,
            ];
            channel_flags & bit != 0 && maps[channel].image.is_some()
        }) as u32
    };
    MaterialMapParams {
        blends0: material.map_or([0.0; 4], |material| {
            [
                material.diffuse_map.blend_factor,
                material.specular_map.blend_factor,
                material.reflection_map.blend_factor,
                material.opacity_map.blend_factor,
            ]
        }),
        present0: material.map_or([0; 4], |_material| {
            [
                channel_present(0, 0x01),
                channel_present(1, 0x02),
                channel_present(2, 0x04),
                channel_present(3, 0x08),
            ]
        }),
        blends1: material.map_or([0.0; 4], |material| {
            [
                material.bump_map.blend_factor,
                material.refraction_map.blend_factor,
                material.normal_map.blend_factor,
                0.0,
            ]
        }),
        present1: material.map_or([0; 4], |material| {
            [
                channel_present(4, 0x10),
                channel_present(5, 0x20),
                material.normal_map.image.is_some() as u32
                    * (material.normal_map_method == 0) as u32,
                0,
            ]
        }),
        tiling0: material.map_or([1; 4], |material| {
            [
                material.diffuse_map.tiling as u32,
                material.specular_map.tiling as u32,
                material.reflection_map.tiling as u32,
                material.opacity_map.tiling as u32,
            ]
        }),
        tiling1: material.map_or([1; 4], |material| {
            [
                material.bump_map.tiling as u32,
                material.refraction_map.tiling as u32,
                material.normal_map.tiling as u32,
                1,
            ]
        }),
        render_modes: material.map_or([1, 0, 0, 0], |material| {
            [
                material.two_sided as u32,
                material.normal_map_method as u32,
                material.global_illumination as u32,
                material.final_gather as u32,
            ]
        }),
        source_state: material.map_or([0; 4], |material| {
            [
                material.advanced_data_present as u32,
                material.is_anonymous as u32,
                material.handle.is_some() as u32,
                0,
            ]
        }),
        indirect: material.map_or([1.0, 0.0, 0.0, 0.0], |material| {
            [material.color_bleed_scale, 0.0, 0.0, 0.0]
        }),
    }
}

pub fn create_material_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> MeshMaterialResources {
    let diffuse = material.and_then(|material| material.diffuse_map.image.as_deref());
    let specular = material.and_then(|material| material.specular_map.image.as_deref());
    let reflection = material.and_then(|material| material.reflection_map.image.as_deref());
    let opacity = material.and_then(|material| material.opacity_map.image.as_deref());
    let bump = material.and_then(|material| material.bump_map.image.as_deref());
    let refraction = material.and_then(|material| material.refraction_map.image.as_deref());
    let normal = material.and_then(|material| material.normal_map.image.as_deref());
    let diffuse_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.diffuse",
        diffuse,
        [255; 4],
        true,
    );
    let specular_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.specular",
        specular,
        [255; 4],
        true,
    );
    let reflection_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.reflection",
        reflection,
        [0, 0, 0, 255],
        true,
    );
    let opacity_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.opacity",
        opacity,
        [255; 4],
        false,
    );
    let bump_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.bump",
        bump,
        [128, 128, 128, 255],
        false,
    );
    let refraction_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.refraction",
        refraction,
        [255; 4],
        true,
    );
    let normal_view = upload_rgba_texture(
        device,
        queue,
        "mesh.material.normal",
        normal,
        [128, 128, 255, 255],
        false,
    );
    let sampler = |label: &'static str, tiling: u8| {
        let address = match tiling {
            0 | 1 => wgpu::AddressMode::Repeat,
            4 => wgpu::AddressMode::MirrorRepeat,
            _ => wgpu::AddressMode::ClampToEdge,
        };
        device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some(label),
            address_mode_u: address,
            address_mode_v: address,
            address_mode_w: address,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        })
    };
    let tiling = |channel: usize| {
        material.map_or(1, |material| {
            [
                material.diffuse_map.tiling,
                material.specular_map.tiling,
                material.reflection_map.tiling,
                material.opacity_map.tiling,
                material.bump_map.tiling,
                material.refraction_map.tiling,
                material.normal_map.tiling,
            ][channel]
        })
    };
    let diffuse_sampler = sampler("mesh.material.diffuse_sampler", tiling(0));
    let specular_sampler = sampler("mesh.material.specular_sampler", tiling(1));
    let reflection_sampler = sampler("mesh.material.reflection_sampler", tiling(2));
    let opacity_sampler = sampler("mesh.material.opacity_sampler", tiling(3));
    let bump_sampler = sampler("mesh.material.bump_sampler", tiling(4));
    let refraction_sampler = sampler("mesh.material.refraction_sampler", tiling(5));
    let normal_sampler = sampler("mesh.material.normal_sampler", tiling(6));
    let params = material_map_params(material);
    let params_buffer = super::gpu_upload::upload_buffer(
        device,
        queue,
        "mesh.material.params",
        std::slice::from_ref(&params),
        wgpu::BufferUsages::UNIFORM,
    );
    MeshMaterialResources {
        diffuse_view,
        specular_view,
        reflection_view,
        opacity_view,
        bump_view,
        refraction_view,
        normal_view,
        diffuse_sampler,
        specular_sampler,
        reflection_sampler,
        opacity_sampler,
        bump_sampler,
        refraction_sampler,
        normal_sampler,
        params_buffer,
    }
}

fn surface_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
) -> MeshSurfaceParams {
    let (material_params, specular, ambient, advanced, flags) = material_vertex_params(material);
    MeshSurfaceParams {
        face_color,
        material: material_params,
        specular,
        ambient,
        advanced,
        flags,
    }
}

pub fn create_material_bind_group_from_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    resources: &MeshMaterialResources,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    face_color: [f32; 4],
) -> (wgpu::BindGroup, wgpu::Buffer) {
    let surface = surface_params(material, face_color);
    let surface_buffer = super::gpu_upload::upload_buffer(
        device,
        queue,
        "mesh.material.surface",
        std::slice::from_ref(&surface),
        wgpu::BufferUsages::UNIFORM,
    );
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mesh.material.bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&resources.diffuse_view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&resources.specular_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&resources.reflection_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&resources.opacity_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::TextureView(&resources.bump_view),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&resources.refraction_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(&resources.normal_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&resources.diffuse_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: wgpu::BindingResource::Sampler(&resources.specular_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 9,
                resource: wgpu::BindingResource::Sampler(&resources.reflection_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 10,
                resource: wgpu::BindingResource::Sampler(&resources.opacity_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 11,
                resource: wgpu::BindingResource::Sampler(&resources.bump_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 12,
                resource: wgpu::BindingResource::Sampler(&resources.refraction_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 13,
                resource: wgpu::BindingResource::Sampler(&resources.normal_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 14,
                resource: resources.params_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 16,
                resource: surface_buffer.as_entire_binding(),
            },
        ],
    });
    (bind_group, surface_buffer)
}

pub(super) fn create_material_bind_group(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> (wgpu::BindGroup, MaterialMemory) {
    let resources = std::sync::Arc::new(create_material_resources(device, queue, material));
    let color = material.map_or([0.8, 0.8, 0.8, 1.0], |material| material.diffuse);
    let (group, surface) = create_material_bind_group_from_resources(
        device, queue, layout, &resources, material, color,
    );
    (group, MaterialMemory { resources, surface })
}

/// Give every chunk its material bind group. Chunks are split by geometry
/// (instance source, buffer caps), so many of them carry the same material and
/// colour; those share one bind group. Each live bind group holds its views
/// and uniforms in a device-wide descriptor heap that is only 2048 entries on
/// D3D12, and one group per chunk exhausted it on large solid models (#1727).
pub fn upload_chunk_material_bind_groups(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    chunks: &mut [MeshBatchChunk],
) {
    // Resources by material handle; a material without one, and without
    // images, by its map parameters. Thousands of coloured meshes carry such
    // a material, and one set each ran D3D12 out of memory (#2343).
    let mut materials: rustc_hash::FxHashMap<
        (Option<u64>, Vec<u32>),
        std::sync::Arc<MeshMaterialResources>,
    > = Default::default();
    let mut bind_groups: rustc_hash::FxHashMap<
        ((Option<u64>, Vec<u32>), [u32; 24]),
        (wgpu::BindGroup, MaterialMemory),
    > = Default::default();
    for chunk in chunks {
        let material = chunk.material.as_ref();
        let key = match material {
            None => (None, Vec::new()),
            Some(material) => match material.handle {
                Some(handle) => (Some(handle.value()), Vec::new()),
                None if !material_has_images(material) => {
                    let params = material_map_params(Some(material));
                    (
                        None,
                        bytemuck::cast_slice(std::slice::from_ref(&params)).to_vec(),
                    )
                }
                None => {
                    let resources = std::sync::Arc::new(create_material_resources(
                        device,
                        queue,
                        Some(material),
                    ));
                    let (group, surface) = create_material_bind_group_from_resources(
                        device,
                        queue,
                        layout,
                        &resources,
                        Some(material),
                        chunk.face_color,
                    );
                    chunk.material_bind_group = Some(group);
                    chunk.material_memory = Some(MaterialMemory { resources, surface });
                    continue;
                }
            },
        };
        let surface = bytemuck::cast(surface_params(material, chunk.face_color));
        let (bind_group, memory) = bind_groups
            .entry((key.clone(), surface))
            .or_insert_with(|| {
                let resources = materials
                    .entry(key)
                    .or_insert_with(|| {
                        std::sync::Arc::new(create_material_resources(device, queue, material))
                    })
                    .clone();
                let (group, surface) = create_material_bind_group_from_resources(
                    device,
                    queue,
                    layout,
                    &resources,
                    material,
                    chunk.face_color,
                );
                (group, MaterialMemory { resources, surface })
            });
        chunk.material_bind_group = Some(bind_group.clone());
        chunk.material_memory = Some(memory.clone());
    }
}

fn material_has_images(material: &crate::scene::model::material_model::MeshMaterial) -> bool {
    [
        &material.diffuse_map,
        &material.specular_map,
        &material.reflection_map,
        &material.opacity_map,
        &material.bump_map,
        &material.refraction_map,
        &material.normal_map,
    ]
    .iter()
    .any(|map| map.image.is_some())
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
        if !(clip.w > 1e-6) || !clip.is_finite() {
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

fn build_instanced_chunks(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    stubs: &MeshBatchStubs,
    buffers: &mut InstancedBufferCache,
    parts: &[MeshBatchPart<'_>],
    orders: &DrawDepthMap,
    profile_enabled: bool,
) -> Option<(Vec<MeshBatchChunk>, u64, InstancedBuildProfile)> {
    let started = profile_enabled.then(iced::time::Instant::now);
    let first = parts.first()?;
    let source = first.set.instance_source.as_ref()?;
    let mesh = first.mesh;
    let material = first.material;
    let color = first.color;
    let source_key = source.key();
    let compact_vertices = !material_has_textures(material);
    let material_identity = if material_has_textures(material) {
        material.map_or(0, |material| {
            let handle = material
                .handle
                .map_or(material as *const _ as usize as u64, |handle| {
                    handle.value()
                });
            handle ^ material_mapper_key(material).rotate_left(17)
        })
    } else {
        0
    };
    let vertex_key = InstancedVertexKey {
        source: source_key,
        material: material_identity,
        compact: compact_vertices,
    };
    let budget = super::gpu_budget::buffer_budget(device);
    // A mesh made from a B-rep (its curved faces give silhouettes) draws its
    // B-rep edges or nothing: its triangulation is no edge of the part.
    let from_brep = !source.curved_gens.is_empty();
    let needs_wire_vertices = first.include_edges && !first.set.has_edges() && !from_brep;
    let split_geometry = (first.include_faces && material_has_box_projection(material))
        || mesh
            .verts
            .len()
            .saturating_mul(std::mem::size_of::<MeshVertex>())
            > budget
        || first
            .indices
            .len()
            .saturating_mul(std::mem::size_of::<u32>())
            > budget
        || (needs_wire_vertices
            && first
                .indices
                .len()
                .saturating_mul(2 * std::mem::size_of::<MeshEdgeVertex>())
                > budget)
        || (first.include_edges
            && source
                .edge_verts
                .len()
                .saturating_mul(std::mem::size_of::<MeshEdgeVertex>())
                > budget);
    let shared_vertex_buffer = (!split_geometry)
        .then(|| buffers.vertices.get(&vertex_key).cloned())
        .flatten();

    let has_normals = mesh.normals.len() == mesh.verts.len();
    let bounds = match &source.cut {
        Some(cut) => std::array::from_fn(|i| cut.whole[i / 3][i % 3]),
        None => mesh_bounds(mesh),
    };
    let vertex = |index: usize, mapping_normal: Option<[f32; 3]>| {
        let normal = if has_normals {
            mesh.normals[index]
        } else {
            [0.0, 1.0, 0.0]
        };
        let mapping_normal = mapping_normal.unwrap_or(normal);
        let position = mesh.verts[index];
        let position_low = mesh.verts_low.get(index).copied().unwrap_or([0.0; 3]);
        let uvs = material_uvs(
            material,
            position,
            position_low,
            mapping_normal,
            bounds,
            position,
            position_low,
            mapping_normal,
            bounds,
        );
        MeshVertex {
            position,
            normal,
            position_low,
            uv_diffuse: uvs[0],
            uv_specular: uvs[1],
            uv_reflection: uvs[2],
            uv_opacity: uvs[3],
            uv_bump: uvs[4],
            uv_refraction: uvs[5],
            uv_normal: uvs[6],
        }
    };
    let verts: Vec<_> =
        if !split_geometry && (shared_vertex_buffer.is_none() || needs_wire_vertices) {
            (0..mesh.verts.len())
                .map(|index| vertex(index, None))
                .collect()
        } else {
            Vec::new()
        };
    let vertices_at = profile_enabled.then(iced::time::Instant::now);
    let edge_base = first.set.edge_color.unwrap_or(first.display_color);
    let edge_color = first
        .set
        .visual_style
        .as_ref()
        .map_or(edge_base, |style| style.edge_color(edge_base));
    let edge_key = (source_key, edge_color.map(f32::to_bits));
    let shared_edge_buffer = (first.include_edges && !split_geometry)
        .then(|| buffers.edges.get(&edge_key).cloned())
        .flatten();
    let edge_verts: Vec<_> = if first.include_edges && shared_edge_buffer.is_none() {
        let color = spaced(edge_color, edge_spacing(first.set));
        let end = |high: &[[f32; 3]], low: &[[f32; 3]], index: usize| MeshEdgeVertex {
            position: high[index],
            color,
            position_low: low.get(index).copied().unwrap_or([0.0; 3]),
            order: 0.0,
        };
        let edges = (0..source.edge_verts.len())
            .map(|index| end(&source.edge_verts, &source.edge_verts_low, index));
        let border = source.cut.iter().flat_map(|cut| {
            (0..cut.border.len()).map(move |index| end(&cut.border, &cut.border_low, index))
        });
        edges.chain(border).collect()
    } else {
        Vec::new()
    };
    let has_feature_edges = first.include_edges && first.set.has_edges();
    let mut wire_indices = Vec::new();
    if first.include_edges && !has_feature_edges && !from_brep && !split_geometry {
        wire_indices.reserve(first.indices.len() * 2);
        for triangle in first.indices.chunks_exact(3) {
            wire_indices.extend(triangle_edges([triangle[0], triangle[1], triangle[2]], 0.0));
        }
    }
    let edges_at = profile_enabled.then(iced::time::Instant::now);
    let transparent = material_is_transparent(material, color);
    let face_indices = first.include_faces.then_some(first.indices.as_ref());
    let opaque_indices = if transparent {
        &[][..]
    } else {
        face_indices.unwrap_or(&[])
    };
    let transparent_indices = if transparent {
        face_indices.unwrap_or(&[])
    } else {
        &[][..]
    };
    let mut instances = Vec::with_capacity(parts.len());
    let mut highlights = Vec::with_capacity(parts.len());
    let mut handles = rustc_hash::FxHashSet::default();
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    // Whether every instance has a box.
    let mut placed = true;
    // The box of the largest instance, with its squared diagonal.
    let mut largest = ([0.0f32; 6], f32::NEG_INFINITY);
    for part in parts {
        let transform = part.set.instance_transform?;
        let instance_start = instances.len() as u32;
        let mut instance = MeshInstanceGpu::from_transform(transform, order_of(part.set, orders));
        instance.translation_low[3] += backdrop_order(part.set.backdrop);
        instances.push(instance);
        let own = [
            part.set.world_aabb[0],
            part.set.world_aabb[1],
            part.set.z_aabb[0],
            part.set.world_aabb[2],
            part.set.world_aabb[3],
            part.set.z_aabb[1],
        ];
        let diagonal: f32 = (0..3).map(|axis| (own[axis + 3] - own[axis]).powi(2)).sum();
        if diagonal.is_finite() && diagonal > largest.1 {
            largest = (own, diagonal);
        }
        for axis in 0..3 {
            bounds[axis] = bounds[axis].min(own[axis]);
            bounds[axis + 3] = bounds[axis + 3].max(own[axis + 3]);
        }
        placed &= own.iter().all(|v| v.is_finite());
        if let Some(handle) = part.entity_handle {
            handles.insert(handle);
            if first.include_faces {
                highlights.push(MeshBatchRange {
                    handle,
                    index_start: 0,
                    index_count: first.indices.len() as u32,
                    transparent,
                    instance_start,
                    instance_count: 1,
                });
            }
        }
    }
    let instances_at = profile_enabled.then(iced::time::Instant::now);
    let triangles = if first.include_faces {
        (first.indices.len() / 3) as u64 * instances.len() as u64
    } else {
        0
    };
    // Upload each source chunk once, then share it across all instance chunks.
    let mut geometry = Vec::new();
    if split_geometry {
        let max_triangles = (super::gpu_budget::max_elements::<MeshVertex>(device) / 3)
            .min(super::gpu_budget::max_elements::<u32>(device) / 3)
            .min(super::gpu_budget::max_elements::<MeshEdgeVertex>(device) / 6)
            .max(1);
        if first.include_faces || needs_wire_vertices {
            for triangles in first.indices.chunks(max_triangles * 3) {
                let mut vertices = Vec::with_capacity(triangles.len());
                for triangle in triangles.chunks_exact(3) {
                    let mapping_normal = material_has_box_projection(material)
                        .then(|| triangle_mapping_normal(mesh, triangle));
                    vertices.extend(
                        triangle
                            .iter()
                            .map(|index| vertex(*index as usize, mapping_normal)),
                    );
                }
                let indices: Vec<_> = (0..vertices.len() as u32).collect();
                let wire_indices: Vec<_> = if needs_wire_vertices {
                    indices
                        .chunks_exact(3)
                        .flat_map(|t| triangle_edges([t[0], t[1], t[2]], 0.0))
                        .collect()
                } else {
                    Vec::new()
                };
                geometry.push(make_chunk(
                    device,
                    queue,
                    stubs,
                    &vertices,
                    if first.include_faces && !transparent {
                        &indices
                    } else {
                        &[]
                    },
                    if first.include_faces && transparent {
                        &indices
                    } else {
                        &[]
                    },
                    &wire_indices,
                    &[],
                    &[],
                    &[],
                    &handles,
                    placed.then_some(bounds),
                    material,
                    color,
                    None,
                    None,
                ));
            }
        }
        let at_once = super::gpu_budget::max_elements_grouped::<MeshEdgeVertex>(device, 2);
        let (edges, border) = edge_verts.split_at(source.edge_verts.len().min(edge_verts.len()));
        let edges = edges.chunks(at_once).map(|edges| (edges, false));
        for (edges, border) in edges.chain(border.chunks(at_once).map(|border| (border, true))) {
            let mut chunk = make_chunk(
                device,
                queue,
                stubs,
                &[],
                &[],
                &[],
                &[],
                edges,
                &[],
                &[],
                &handles,
                placed.then_some(bounds),
                material,
                color,
                None,
                None,
            );
            if border {
                chunk.border_vertex_count = std::mem::take(&mut chunk.edge_vertex_count);
            }
            geometry.push(chunk);
        }
    } else {
        let mut chunk = make_chunk(
            device,
            queue,
            stubs,
            &verts,
            opaque_indices,
            transparent_indices,
            &wire_indices,
            &edge_verts,
            &[],
            &[],
            &handles,
            placed.then_some(bounds),
            material,
            color,
            shared_vertex_buffer,
            shared_edge_buffer,
        );
        if first.include_edges {
            // Cached buffers still carry the complete source edge count.
            chunk.edge_vertex_count = source.edge_verts.len() as u32;
            chunk.border_vertex_count = source.cut.as_ref().map_or(0, |cut| cut.border.len() as u32);
            buffers
                .edges
                .entry(edge_key)
                .or_insert_with(|| chunk.edge_vertex_buffer.clone());
        }
        buffers
            .vertices
            .entry(vertex_key)
            .or_insert_with(|| chunk.vertex_buffer.clone());
        // The coarser levels of the shared geometry, for the opaque fill.
        if first.include_faces && !transparent && largest.1.is_finite() {
            attach_instance_lods(device, queue, &mut chunk, &first.lods, largest.0, bounds);
        }
        geometry.push(chunk);
    }
    let mut chunks = Vec::new();
    let max_instances = super::gpu_budget::max_elements::<MeshInstanceGpu>(device);
    for (group, instance_data) in instances.chunks(max_instances).enumerate() {
        let start = group * max_instances;
        let end = start + instance_data.len();
        let instance_buffer = super::gpu_upload::upload_buffer(
            device,
            queue,
            "mesh.batch.instances",
            instance_data,
            wgpu::BufferUsages::VERTEX,
        );
        let group_handles: rustc_hash::FxHashSet<_> = parts[start..end]
            .iter()
            .filter_map(|part| part.entity_handle)
            .collect();
        for source_chunk in &geometry {
            let mut chunk = source_chunk.clone();
            chunk.instance_buffer = instance_buffer.clone();
            chunk.instance_count = instance_data.len() as u32;
            chunk.handles = group_handles.clone();
            let index_count = chunk.index_count + chunk.transp_index_count;
            chunk.highlight_ranges = highlights
                .iter()
                .filter(|range| {
                    (start..end).contains(&(range.instance_start as usize)) && index_count > 0
                })
                .map(|range| MeshBatchRange {
                    instance_start: range.instance_start - start as u32,
                    index_count,
                    ..*range
                })
                .collect();
            chunks.push(chunk);
        }
    }
    let uploaded_at = profile_enabled.then(iced::time::Instant::now);
    let chunk_count = chunks.len();
    Some((
        chunks,
        triangles,
        InstancedBuildProfile {
            vertices: started
                .zip(vertices_at)
                .map(|(start, end)| end.duration_since(start))
                .unwrap_or_default(),
            edges: vertices_at
                .zip(edges_at)
                .map(|(start, end)| end.duration_since(start))
                .unwrap_or_default(),
            instances: edges_at
                .zip(instances_at)
                .map(|(start, end)| end.duration_since(start))
                .unwrap_or_default(),
            upload: instances_at
                .zip(uploaded_at)
                .map(|(start, end)| end.duration_since(start))
                .unwrap_or_default(),
            vertex_count: if split_geometry && (first.include_faces || needs_wire_vertices) {
                first.indices.len()
            } else {
                verts.len()
            },
            edge_count: edge_verts.len(),
            index_count: first.indices.len(),
            chunk_count,
        },
    ))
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

fn material_is_transparent(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    color: [f32; 4],
) -> bool {
    color[3] < 0.999
        || material.is_some_and(|material| {
            material.translucence > 0.0
                || (material.channel_flags as u32 & 0x08 != 0
                    && material
                        .opacity_map
                        .image
                        .as_deref()
                        .is_some_and(|image| !opacity_image_is_binary_cutout(image)))
        })
}

fn opacity_image_is_binary_cutout(
    image: &crate::scene::model::material_model::MaterialImage,
) -> bool {
    let mut pixels = image.rgba.chunks_exact(4);
    !image.rgba.is_empty()
        && pixels.all(|pixel| matches!(pixel[0], 0 | 255))
        && pixels.remainder().is_empty()
}

fn material_map_uv(
    map: &crate::scene::model::material_model::MeshTextureMap,
    mapper: Option<&crate::scene::model::material_model::MeshMaterialMapper>,
    local_position: [f32; 3],
    local_position_low: [f32; 3],
    local_normal: [f32; 3],
    local_bounds: [f32; 6],
    model_position: [f32; 3],
    model_position_low: [f32; 3],
    model_normal: [f32; 3],
    model_bounds: [f32; 6],
) -> [f32; 2] {
    let (mut position, position_low, mut normal, mut bounds) = if map.auto_transform & 4 != 0 {
        (
            model_position,
            model_position_low,
            model_normal,
            model_bounds,
        )
    } else {
        (
            local_position,
            local_position_low,
            local_normal,
            local_bounds,
        )
    };
    if let Some(mapper) = mapper {
        position = mapper.map_position(position, position_low);
        normal = mapper.map_normal(normal);
        bounds = mapper.map_bounds(bounds);
    }
    if map.auto_transform & 2 != 0 {
        for axis in 0..3 {
            let extent = bounds[axis + 3] - bounds[axis];
            position[axis] = if extent.is_finite() && extent.abs() > f32::EPSILON {
                (position[axis] - bounds[axis]) / extent
            } else {
                0.0
            };
        }
    }
    let m = &map.transform;
    let p = [
        position[0] * m[0] + position[1] * m[1] + position[2] * m[2] + m[3],
        position[0] * m[4] + position[1] * m[5] + position[2] * m[6] + m[7],
        position[0] * m[8] + position[1] * m[9] + position[2] * m[10] + m[11],
    ];
    match map.projection {
        3 => [p[1].atan2(p[0]) / std::f32::consts::TAU + 0.5, p[2]],
        4 => {
            let radius = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if radius <= f32::EPSILON {
                [0.0; 2]
            } else {
                [
                    p[1].atan2(p[0]) / std::f32::consts::TAU + 0.5,
                    (p[2] / radius).clamp(-1.0, 1.0).acos() / std::f32::consts::PI,
                ]
            }
        }
        2 => {
            let n = [normal[0].abs(), normal[1].abs(), normal[2].abs()];
            if n[0] >= n[1] && n[0] >= n[2] {
                [p[1], p[2]]
            } else if n[1] >= n[2] {
                [p[0], p[2]]
            } else {
                [p[0], p[1]]
            }
        }
        _ => [p[0], p[1]],
    }
}

fn material_uvs(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
    local_position: [f32; 3],
    local_position_low: [f32; 3],
    local_normal: [f32; 3],
    local_bounds: [f32; 6],
    model_position: [f32; 3],
    model_position_low: [f32; 3],
    model_normal: [f32; 3],
    model_bounds: [f32; 6],
) -> [[f32; 2]; 7] {
    let Some(material) = material else {
        return [[0.0; 2]; 7];
    };
    let uv = |map: &crate::scene::model::material_model::MeshTextureMap| {
        if map.image.is_none() {
            [0.0; 2]
        } else {
            material_map_uv(
                map,
                material.mapper.as_ref(),
                local_position,
                local_position_low,
                local_normal,
                local_bounds,
                model_position,
                model_position_low,
                model_normal,
                model_bounds,
            )
        }
    };
    [
        uv(&material.diffuse_map),
        uv(&material.specular_map),
        uv(&material.reflection_map),
        uv(&material.opacity_map),
        uv(&material.bump_map),
        uv(&material.refraction_map),
        uv(&material.normal_map),
    ]
}

fn material_vertex_params(
    material: Option<&crate::scene::model::material_model::MeshMaterial>,
) -> ([f32; 4], [f32; 4], [f32; 4], [f32; 4], [u32; 4]) {
    let Some(material) = material else {
        return (
            [0.5, 0.0, 0.0, 0.0],
            [0.08, 0.08, 0.08, 1.0],
            [0.3, 0.3, 0.3, 0.0],
            [1.0; 4],
            [0, 127, 0, 0],
        );
    };
    (
        [
            material.gloss,
            material.reflectivity,
            material.self_illumination,
            material.luminance,
        ],
        [
            material.specular[0],
            material.specular[1],
            material.specular[2],
            material.refraction_index,
        ],
        [
            material.ambient[0],
            material.ambient[1],
            material.ambient[2],
            material.translucence,
        ],
        [
            material.normal_map_strength,
            material.indirect_bump_scale,
            material.reflectance_scale,
            material.transmittance_scale,
        ],
        [
            material.illumination_model as u32,
            material.channel_flags as u32,
            material.mode as u32,
            material.luminance_mode as u32,
        ],
    )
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

pub fn build_mesh_batch_filtered(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    sets: &[impl std::borrow::Borrow<MeshLodSet>],
    handles: Option<&rustc_hash::FxHashSet<document::Handle>>,
    orders: &DrawDepthMap,
) -> (Vec<MeshBatchChunk>, u64) {
    let perf_started = crate::perf::enabled().then(iced::time::Instant::now);
    // Derive the caps from the real device limit and vertex size. The previous
    // fixed 6 M-vertex cap assumed 40 B/vertex, but `position_low` (RTE) grew
    // MeshVertex to 52 B, so 6 M × 52 B = 312 MB blew past the 256 MB cap.
    let budget = super::gpu_budget::buffer_budget(device);
    let max_verts = super::gpu_budget::max_elements::<MeshVertex>(device).max(3);
    // A triangle contributes three line segments (six standalone edge
    // vertices). Bound chunks by the largest buffer produced for wire meshes.
    let max_tris = (budget / (6 * std::mem::size_of::<MeshEdgeVertex>())).max(1);
    let stubs = MeshBatchStubs::new(device, queue);

    let mut chunks = Vec::new();
    let mut verts: Vec<MeshVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut transp_indices: Vec<u32> = Vec::new();
    let mut wire_indices: Vec<WireEnd> = Vec::new();
    let mut edge_verts: Vec<MeshEdgeVertex> = Vec::new();
    let mut highlight_ranges: Vec<MeshBatchRange> = Vec::new();
    let mut chunk_handles: rustc_hash::FxHashSet<document::Handle> =
        rustc_hash::FxHashSet::default();
    let mut total_tris = 0u64;
    let mut ordered: Vec<MeshBatchPart<'_>> = Vec::new();
    type SourceIndices = (
        std::sync::Arc<[u32]>,
        u64,
        [Option<std::sync::Arc<[u32]>>; 2],
    );
    let mut source_indices: rustc_hash::FxHashMap<(bool, u64), SourceIndices> =
        rustc_hash::FxHashMap::default();
    let mut face_partitions: rustc_hash::FxHashMap<FacePartitionKey, Vec<CachedFacePart<'_>>> =
        rustc_hash::FxHashMap::default();
    for set in sets {
        let set: &MeshLodSet = set.borrow();
        let Some(mesh) = set
            .geometry_lods()
            .iter()
            .find(|mesh| !mesh.indices.is_empty())
        else {
            continue;
        };
        let display_handle = set.entity_handle();
        if handles
            .is_some_and(|wanted| display_handle.is_none_or(|handle| !wanted.contains(&handle)))
        {
            continue;
        }
        let display_color = set.display_color().unwrap_or(mesh.color);
        let source_identity = set.instance_source.as_ref().map_or_else(
            || (false, mesh as *const MeshModel as usize as u64),
            |source| (true, source.key()),
        );
        let triangle_count = mesh.indices.len() / 3;
        let has_face_materials = mesh.triangle_material_handles.len() == triangle_count
            && !set.face_materials.is_empty();
        let has_face_colors = mesh.triangle_colors.len() == triangle_count
            && mesh.triangle_colors.iter().any(Option::is_some);
        let include_faces = set
            .visual_style
            .as_ref()
            .is_none_or(|style| style.face_visible());
        let include_edges = set
            .visual_style
            .as_ref()
            .is_none_or(|style| style.edges_visible());
        if !has_face_materials && !has_face_colors {
            let base_color = set
                .material
                .as_ref()
                .map_or(display_color, |material| material.diffuse);
            let color = set
                .visual_style
                .as_ref()
                .map_or(base_color, |style| style.face_color(base_color));
            let (shared_indices, shared_hash, lods) = source_indices
                .entry(source_identity)
                .or_insert_with(|| {
                    let indices = optimize_triangle_indices(&mesh.indices, mesh.verts.len());
                    let hash = index_hash(indices.as_ref());
                    let lods = [1, 2].map(|level| {
                        set.display_lod(level)
                            .map(|lod| optimize_triangle_indices(&lod.indices, mesh.verts.len()))
                    });
                    (indices, hash, lods)
                })
                .clone();
            ordered.push(MeshBatchPart {
                set,
                mesh,
                uv_mesh: mesh,
                entity_handle: display_handle,
                display_color,
                material: set.material.as_ref(),
                color,
                indices: shared_indices,
                index_hash: shared_hash,
                lods,
                include_faces,
                include_edges,
                part_slot: 0,
            });
            continue;
        }
        let mut face_materials: Vec<_> = set
            .face_materials
            .iter()
            .map(|(handle, material)| {
                (
                    handle.value(),
                    material_key(Some(material), material.diffuse),
                )
            })
            .collect();
        face_materials.sort_by_key(|(handle, _)| *handle);
        let partition_key = FacePartitionKey {
            instanced: source_identity.0,
            source: source_identity.1,
            base_material: material_key(set.material.as_ref(), display_color),
            face_materials,
            visual_style: visual_style_partition_key(set.visual_style.as_ref()),
            display_color: display_color.map(f32::to_bits),
            include_faces,
            include_edges,
        };
        let cached_parts = if let Some(parts) = face_partitions.get(&partition_key) {
            parts.clone()
        } else {
            let mut groups: std::collections::BTreeMap<
                MaterialBatchKey,
                (
                    Option<&crate::scene::model::material_model::MeshMaterial>,
                    [f32; 4],
                    Vec<u32>,
                ),
            > = std::collections::BTreeMap::new();
            // A triangle's material and colour, from the per-triangle lists
            // of the full mesh or of a display LOD.
            let style = |handles: &[Option<document::Handle>],
                         colors: &[Option<[f32; 4]>],
                         triangle: usize| {
                let material = if has_face_materials {
                    handles
                        .get(triangle)
                        .copied()
                        .flatten()
                        .and_then(|handle| set.face_materials.get(&handle))
                        .or(set.material.as_ref())
                } else {
                    set.material.as_ref()
                };
                let base_color = material.map_or(display_color, |material| material.diffuse);
                let base_color = if has_face_colors {
                    colors
                        .get(triangle)
                        .copied()
                        .flatten()
                        .unwrap_or(base_color)
                } else {
                    base_color
                };
                let color = set
                    .visual_style
                    .as_ref()
                    .map_or(base_color, |style| style.face_color(base_color));
                (material, color)
            };
            for (triangle, indices) in mesh.indices.chunks_exact(3).enumerate() {
                let (material, color) = style(
                    &mesh.triangle_material_handles,
                    &mesh.triangle_colors,
                    triangle,
                );
                groups
                    .entry(material_key(material, color))
                    .or_insert_with(|| (material, color, Vec::new()))
                    .2
                    .extend_from_slice(indices);
            }
            // The same grouping of each display LOD's triangles.
            let lod_groups = [1, 2].map(|level| {
                let lod = set.display_lod(level)?;
                let mut by_key: rustc_hash::FxHashMap<MaterialBatchKey, Vec<u32>> =
                    rustc_hash::FxHashMap::default();
                for (triangle, indices) in lod.indices.chunks_exact(3).enumerate() {
                    let (material, color) = style(
                        &lod.triangle_material_handles,
                        &lod.triangle_colors,
                        triangle,
                    );
                    by_key
                        .entry(material_key(material, color))
                        .or_default()
                        .extend_from_slice(indices);
                }
                Some(by_key)
            });
            let parts: Vec<_> = groups
                .into_iter()
                .map(|(key, (material, color, indices))| {
                    let indices = optimize_triangle_indices(&indices, mesh.verts.len());
                    let index_hash = index_hash(indices.as_ref());
                    let lods = [0, 1].map(|level| {
                        let lod = lod_groups[level].as_ref()?.get(&key)?;
                        Some(optimize_triangle_indices(lod, mesh.verts.len()))
                    });
                    CachedFacePart {
                        material,
                        color,
                        indices,
                        index_hash,
                        lods,
                    }
                })
                .collect();
            face_partitions.insert(partition_key, parts.clone());
            parts
        };
        for (part_index, part) in cached_parts.into_iter().enumerate() {
            ordered.push(MeshBatchPart {
                set,
                mesh,
                uv_mesh: mesh,
                entity_handle: display_handle,
                display_color,
                material: part.material,
                color: part.color,
                indices: part.indices,
                index_hash: part.index_hash,
                lods: part.lods,
                include_faces,
                include_edges: include_edges && part_index == 0,
                part_slot: part_index as u32,
            });
        }
    }
    let prepared_at = iced::time::Instant::now();
    let spatial_bounds = sets.iter().fold(
        [
            f32::INFINITY,
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ],
        |mut bounds, set| {
            let set: &MeshLodSet = set.borrow();
            bounds[0] = bounds[0].min(set.world_aabb[0]);
            bounds[1] = bounds[1].min(set.world_aabb[1]);
            bounds[2] = bounds[2].min(set.z_aabb[0]);
            bounds[3] = bounds[3].max(set.world_aabb[2]);
            bounds[4] = bounds[4].max(set.world_aabb[3]);
            bounds[5] = bounds[5].max(set.z_aabb[1]);
            bounds
        },
    );
    ordered.sort_by_key(|part| {
        (
            material_key(part.material, part.color),
            mesh_spatial_key(part.set, spatial_bounds),
        )
    });
    let mut instance_groups: std::collections::BTreeMap<InstanceGroupKey, Vec<MeshBatchPart<'_>>> =
        std::collections::BTreeMap::new();
    let mut direct_parts = Vec::with_capacity(ordered.len());
    for part in ordered {
        let eligible = part.set.instance_transform.is_some()
            && part.set.instance_source.is_some()
            && part
                .indices
                .iter()
                .all(|index| (*index as usize) < part.mesh.verts.len());
        if eligible {
            let source = part
                .set
                .instance_source
                .as_ref()
                .expect("checked above")
                .key();
            instance_groups
                .entry(InstanceGroupKey {
                    material: material_key(part.material, part.color),
                    source,
                    part_slot: part.part_slot,
                    index_count: part.indices.len(),
                    index_hash: part.index_hash,
                    include_faces: part.include_faces,
                    include_edges: part.include_edges,
                    edge_color: part.set.edge_color.map(|color| color.map(f32::to_bits)),
                })
                .or_default()
                .push(part);
        } else {
            direct_parts.push(part);
        }
    }
    direct_parts.sort_by_key(|part| {
        (
            part.set.backdrop,
            material_key(part.material, part.color),
            mesh_spatial_key(part.set, spatial_bounds),
        )
    });
    let grouped_at = iced::time::Instant::now();
    let ordered = direct_parts;
    // Opaque parts of the accumulating chunk, with their display LODs: the
    // chunk they land in is the one pushed next (every other push flushes
    // the accumulator first), so `chunks.len()` names it.
    let mut lod_pending: Vec<PendingLod> = Vec::new();
    let mut active_key: Option<(bool, MaterialBatchKey)> = None;
    let mut active_instance = [MeshInstanceGpu::identity()];
    let mut active_material: Option<&crate::scene::model::material_model::MeshMaterial> = None;
    let mut active_color = [1.0; 4];
    for part in ordered {
        let set = part.set;
        let mesh = part.mesh;
        let material = part.material;
        let part_color = part.color;
        let entity_handle = part.entity_handle;
        let key = (set.backdrop, material_key(material, part_color));
        if active_key.is_some_and(|active| active != key)
            && (!verts.is_empty() || !edge_verts.is_empty())
        {
            chunks.push(make_chunk(
                device,
                queue,
                &stubs,
                &verts,
                &indices,
                &transp_indices,
                &wire_indices,
                &edge_verts,
                &highlight_ranges,
                &active_instance,
                &chunk_handles,
                None,
                active_material,
                active_color,
                None,
                None,
            ));
            verts.clear();
            indices.clear();
            transp_indices.clear();
            wire_indices.clear();
            edge_verts.clear();
            highlight_ranges.clear();
            chunk_handles.clear();
        }
        active_key = Some(key);
        active_instance = [MeshInstanceGpu::in_place(set.backdrop)];
        active_material = material;
        active_color = part_color;
        if let Some(handle) = entity_handle {
            chunk_handles.insert(handle);
        }
        let has_normals = mesh.normals.len() == mesh.verts.len();
        let uv_mesh = part.uv_mesh;
        let local_bounds = mesh_bounds(uv_mesh);
        let model_bounds = mesh_bounds(mesh);
        let order = order_of(set, orders);
        let edge_base = set.edge_color.unwrap_or(part.display_color);
        let edge_color = set
            .visual_style
            .as_ref()
            .map_or(edge_base, |style| style.edge_color(edge_base));
        let vtx = |vi: usize,
                   local_mapping_normal: Option<[f32; 3]>,
                   model_mapping_normal: Option<[f32; 3]>| {
            let normal = if has_normals {
                mesh.normals[vi]
            } else {
                [0.0, 1.0, 0.0]
            };
            let local_position = uv_mesh.verts.get(vi).copied().unwrap_or(mesh.verts[vi]);
            let local_position_low = uv_mesh
                .verts_low
                .get(vi)
                .copied()
                .unwrap_or_else(|| mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]));
            let local_normal = uv_mesh.normals.get(vi).copied().unwrap_or(normal);
            let uv = material_uvs(
                material,
                local_position,
                local_position_low,
                local_mapping_normal.unwrap_or(local_normal),
                local_bounds,
                mesh.verts[vi],
                mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]),
                model_mapping_normal.unwrap_or(normal),
                model_bounds,
            );
            MeshVertex {
                position: mesh.verts[vi],
                normal,
                position_low: mesh.verts_low.get(vi).copied().unwrap_or([0.0; 3]),
                uv_diffuse: uv[0],
                uv_specular: uv[1],
                uv_reflection: uv[2],
                uv_opacity: uv[3],
                uv_bump: uv[4],
                uv_refraction: uv[5],
                uv_normal: uv[6],
            }
        };
        // A solid whose baked colour is not fully opaque routes into the
        // transparent index stream so it is drawn last, without depth writes.
        let is_transp = material_is_transparent(material, part_color);
        let mesh_tris = part.indices.len() / 3;
        if part.include_faces {
            total_tris += mesh_tris as u64;
        }

        // Feature edges present (ACIS solid) → emit the B-rep edges as a line
        // list and skip the triangulation wireframe. Absent (plain mesh) → keep
        // the triangle edges so the mesh still shows a wireframe.
        let has_feat = !set.edge_verts.is_empty();
        // A mesh made from a B-rep with no edge lines left (every join smooth, no
        // isolines) shows none: drawing its triangles as edges covers curved
        // parts with the tessellation.
        let from_brep = !set.curved_gens.is_empty()
            || set.brep_snaps.is_some()
            || set
                .instance_source
                .as_ref()
                .is_some_and(|source| !source.curved_gens.is_empty());
        let triangle_wire = !has_feat && !from_brep;
        if has_feat && part.include_edges {
            // Feature edges use their own vertex buffer, so they need their
            // own cap. Large ACIS models can have relatively few faces but
            // millions of B-rep edge vertices; only checking `mesh.verts`
            // allowed `edge_vbuf` to exceed wgpu's max_buffer_size.
            let mut edge_start = 0;
            let edge_end = set.edge_verts.len() & !1usize;
            let spacing = edge_spacing(set);
            while edge_start < edge_end {
                let available = max_verts.saturating_sub(edge_verts.len());
                // LineList consumes pairs. Never split a segment between
                // chunks even when the vertex budget is odd.
                let take = available.min(edge_end - edge_start) & !1usize;
                if take == 0 {
                    chunks.push(make_chunk(
                        device,
                        queue,
                        &stubs,
                        &verts,
                        &indices,
                        &transp_indices,
                        &wire_indices,
                        &edge_verts,
                        &highlight_ranges,
                        &active_instance,
                        &chunk_handles,
                        None,
                        active_material,
                        active_color,
                        None,
                        None,
                    ));
                    verts.clear();
                    indices.clear();
                    transp_indices.clear();
                    wire_indices.clear();
                    edge_verts.clear();
                    highlight_ranges.clear();
                    chunk_handles.clear();
                    if let Some(handle) = entity_handle {
                        chunk_handles.insert(handle);
                    }
                    continue;
                }
                for i in edge_start..edge_start + take {
                    // An edge's own colour, unless a visual style draws
                    // every edge in one.
                    let own = set
                        .edge_vert_colors
                        .get(i)
                        .copied()
                        .flatten()
                        .filter(|_| edge_color == edge_base);
                    edge_verts.push(MeshEdgeVertex {
                        position: set.edge_verts[i],
                        color: spaced(own.unwrap_or(edge_color), spacing),
                        position_low: set.edge_verts_low.get(i).copied().unwrap_or([0.0; 3]),
                        order,
                    });
                }
                edge_start += take;
                if edge_start < edge_end {
                    chunks.push(make_chunk(
                        device,
                        queue,
                        &stubs,
                        &verts,
                        &indices,
                        &transp_indices,
                        &wire_indices,
                        &edge_verts,
                        &highlight_ranges,
                        &active_instance,
                        &chunk_handles,
                        None,
                        active_material,
                        active_color,
                        None,
                        None,
                    ));
                    verts.clear();
                    indices.clear();
                    transp_indices.clear();
                    wire_indices.clear();
                    edge_verts.clear();
                    highlight_ranges.clear();
                    chunk_handles.clear();
                    if let Some(handle) = entity_handle {
                        chunk_handles.insert(handle);
                    }
                }
            }
        }

        // A single mesh larger than a whole chunk: emit as triangle-soup
        // sub-chunks (corners expanded, no vertex sharing) so each buffer fits.
        let box_projected = part.include_faces && material_has_box_projection(material);
        if mesh.verts.len() > max_verts || mesh_tris > max_tris || box_projected {
            if !verts.is_empty() || !edge_verts.is_empty() {
                chunks.push(make_chunk(
                    device,
                    queue,
                    &stubs,
                    &verts,
                    &indices,
                    &transp_indices,
                    &wire_indices,
                    &edge_verts,
                    &highlight_ranges,
                    &active_instance,
                    &chunk_handles,
                    None,
                    active_material,
                    active_color,
                    None,
                    None,
                ));
                verts.clear();
                indices.clear();
                transp_indices.clear();
                wire_indices.clear();
                edge_verts.clear();
                highlight_ranges.clear();
                chunk_handles.clear();
                if let Some(handle) = entity_handle {
                    chunk_handles.insert(handle);
                }
            }
            let tris_per = (max_verts / 3).min(max_tris).max(1);
            let mut t = 0;
            while t < mesh_tris {
                let end = (t + tris_per).min(mesh_tris);
                let (mut sv, mut si, mut swi) = (Vec::new(), Vec::new(), Vec::new());
                for tri in t..end {
                    let ix = &part.indices[tri * 3..tri * 3 + 3];
                    let local_mapping_normal =
                        box_projected.then(|| triangle_mapping_normal(uv_mesh, ix));
                    let model_mapping_normal =
                        box_projected.then(|| triangle_mapping_normal(mesh, ix));
                    let b = sv.len() as u32;
                    sv.push(vtx(
                        ix[0] as usize,
                        local_mapping_normal,
                        model_mapping_normal,
                    ));
                    sv.push(vtx(
                        ix[1] as usize,
                        local_mapping_normal,
                        model_mapping_normal,
                    ));
                    sv.push(vtx(
                        ix[2] as usize,
                        local_mapping_normal,
                        model_mapping_normal,
                    ));
                    if part.include_faces {
                        si.extend_from_slice(&[b, b + 1, b + 2]);
                    }
                    if part.include_edges && triangle_wire {
                        swi.extend(triangle_edges([b, b + 1, b + 2], order));
                    }
                }
                // The whole mesh shares one colour, so a sub-chunk is entirely
                // opaque or entirely transparent.
                let sub_ranges: Vec<MeshBatchRange> = if part.include_faces {
                    entity_handle
                        .map(|handle| {
                            vec![MeshBatchRange {
                                handle,
                                index_start: 0,
                                index_count: si.len() as u32,
                                transparent: is_transp,
                                instance_start: 0,
                                instance_count: 1,
                            }]
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                if is_transp {
                    let sub_handles: rustc_hash::FxHashSet<_> = entity_handle.into_iter().collect();
                    chunks.push(make_chunk(
                        device,
                        queue,
                        &stubs,
                        &sv,
                        &[],
                        &si,
                        &swi,
                        &[],
                        &sub_ranges,
                        &active_instance,
                        &sub_handles,
                        None,
                        active_material,
                        active_color,
                        None,
                        None,
                    ));
                } else {
                    let sub_handles: rustc_hash::FxHashSet<_> = entity_handle.into_iter().collect();
                    chunks.push(make_chunk(
                        device,
                        queue,
                        &stubs,
                        &sv,
                        &si,
                        &[],
                        &swi,
                        &[],
                        &sub_ranges,
                        &active_instance,
                        &sub_handles,
                        None,
                        active_material,
                        active_color,
                        None,
                        None,
                    ));
                }
                t = end;
            }
            chunk_handles.clear();
            continue;
        }

        // Flush when adding this mesh would overflow either the surface vertex
        // buffer or the expanded wire-vertex buffer.
        if !verts.is_empty()
            && (verts.len() + mesh.verts.len() > max_verts
                || wire_indices.len() / 6 + mesh_tris > max_tris)
        {
            chunks.push(make_chunk(
                device,
                queue,
                &stubs,
                &verts,
                &indices,
                &transp_indices,
                &wire_indices,
                &edge_verts,
                &highlight_ranges,
                &active_instance,
                &chunk_handles,
                None,
                active_material,
                active_color,
                None,
                None,
            ));
            verts.clear();
            indices.clear();
            transp_indices.clear();
            wire_indices.clear();
            edge_verts.clear();
            highlight_ranges.clear();
            chunk_handles.clear();
            if let Some(handle) = entity_handle {
                chunk_handles.insert(handle);
            }
        }
        let base = verts.len() as u32;
        for i in 0..mesh.verts.len() {
            verts.push(vtx(i, None, None));
        }
        if part.include_faces {
            let fill = if is_transp {
                &mut transp_indices
            } else {
                &mut indices
            };
            let index_start = fill.len() as u32;
            for &idx in part.indices.iter() {
                fill.push(base + idx);
            }
            if !is_transp {
                lod_pending.push(PendingLod {
                    chunk: chunks.len(),
                    aabb: [
                        set.world_aabb[0],
                        set.world_aabb[1],
                        set.z_aabb[0],
                        set.world_aabb[2],
                        set.world_aabb[3],
                        set.z_aabb[1],
                    ],
                    range: (index_start, part.indices.len() as u32),
                    lods: part
                        .lods
                        .clone()
                        .map(|lod| lod.map(|lod| lod.iter().map(|idx| base + idx).collect())),
                });
            }
            if let Some(handle) = entity_handle {
                highlight_ranges.push(MeshBatchRange {
                    handle,
                    index_start,
                    index_count: part.indices.len() as u32,
                    transparent: is_transp,
                    instance_start: 0,
                    instance_count: 1,
                });
            }
        }
        if part.include_edges && triangle_wire {
            for tri in part.indices.chunks_exact(3) {
                let corners = [base + tri[0], base + tri[1], base + tri[2]];
                wire_indices.extend(triangle_edges(corners, order));
            }
        }
    }
    if !indices.is_empty()
        || !transp_indices.is_empty()
        || !wire_indices.is_empty()
        || !edge_verts.is_empty()
    {
        chunks.push(make_chunk(
            device,
            queue,
            &stubs,
            &verts,
            &indices,
            &transp_indices,
            &wire_indices,
            &edge_verts,
            &highlight_ranges,
            &active_instance,
            &chunk_handles,
            None,
            active_material,
            active_color,
            None,
            None,
        ));
    }
    attach_lods(device, queue, &mut chunks, lod_pending);
    let direct_at = iced::time::Instant::now();
    let mut instanced_profile = InstancedBuildProfile::default();
    let mut instanced_buffers = InstancedBufferCache::default();
    for parts in instance_groups.values() {
        if let Some((instanced, triangles, profile)) = build_instanced_chunks(
            device,
            queue,
            &stubs,
            &mut instanced_buffers,
            parts,
            orders,
            perf_started.is_some(),
        ) {
            total_tris += triangles;
            chunks.extend(instanced);
            instanced_profile.vertices += profile.vertices;
            instanced_profile.edges += profile.edges;
            instanced_profile.instances += profile.instances;
            instanced_profile.upload += profile.upload;
            instanced_profile.vertex_count += profile.vertex_count;
            instanced_profile.edge_count += profile.edge_count;
            instanced_profile.index_count += profile.index_count;
            instanced_profile.chunk_count += profile.chunk_count;
        }
    }
    if let Some(started) = perf_started {
        let done = iced::time::Instant::now();
        crate::perf_record!(
            "[perf] mesh-build-detail prepare={:.1} group={:.1} direct={:.1} instanced={:.1}",
            prepared_at.duration_since(started).as_secs_f64() * 1000.0,
            grouped_at.duration_since(prepared_at).as_secs_f64() * 1000.0,
            direct_at.duration_since(grouped_at).as_secs_f64() * 1000.0,
            done.duration_since(direct_at).as_secs_f64() * 1000.0,
        );
        crate::perf_record!(
            "[perf] mesh-instanced vertices={:.1} edges={:.1} instances={:.1} upload={:.1} chunks={} verts={} edge_verts={} indices={}",
            instanced_profile.vertices.as_secs_f64() * 1000.0,
            instanced_profile.edges.as_secs_f64() * 1000.0,
            instanced_profile.instances.as_secs_f64() * 1000.0,
            instanced_profile.upload.as_secs_f64() * 1000.0,
            instanced_profile.chunk_count,
            instanced_profile.vertex_count,
            instanced_profile.edge_count,
            instanced_profile.index_count,
        );
    }
    (chunks, total_tris)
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
            [3.0, 4.0, 5.0],
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 2.0, 3.0, 11.0, 12.0, 13.0],
            [3.0, 4.0, 5.0],
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1.0, 2.0, 3.0, 11.0, 12.0, 13.0],
        );
        let shifted_mapper = crate::scene::model::material_model::MeshMaterialMapper {
            origin: [1_200_001.0, -799_998.0, 3.0],
            inverse_basis: identity,
            normal_basis: identity,
        };
        let shifted = super::material_map_uv(
            &map,
            Some(&shifted_mapper),
            [1_200_003.0, -799_996.0, 5.0],
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1_200_001.0, -799_998.0, 3.0, 1_200_011.0, -799_988.0, 13.0],
            [1_200_003.0, -799_996.0, 5.0],
            [0.0; 3],
            [0.0, 0.0, 1.0],
            [1_200_001.0, -799_998.0, 3.0, 1_200_011.0, -799_988.0, 13.0],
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
