// Face3D GPU buffer — batches all DXF 3DFACE entities into a single
// TriangleList buffer for efficient rendering.
//
// Each Face3D quad (4 corners) produces 2 triangles → 6 vertices.
// All entities are merged into one wgpu::Buffer → 1 draw call total.
//
// Vertex layout (28 bytes):
//   position  [f32; 3]   offset  0   12 B
//   color     [f32; 4]   offset 12   16 B
//                                ------
//                                 28 B / vertex
//
// 3D vs 2D split: `vertex_buffer_3d` holds 3DFACE quads + PolyfaceMesh /
// PolygonMesh face triangles (the "3D" geometry that participates in
// hidden-surface removal). `vertex_buffer_2d` holds the residual fills
// — text-LOD greek dim, MultiLeader background — whose source
// WireModels have an empty `points` list. Splitting them lets the
// render pass send the 3D side through a depth-only pipeline for
// HiddenLine while keeping the 2D side fully visible.

use crate::scene::model::wire_model::WireModel;
use iced::wgpu;

pub fn planar_solid_faces_view(wire: &WireModel, view_dir: glam::Vec3) -> bool {
    if !wire.fill_is_2d_solid || wire.fill_is_3d {
        return true;
    }
    let view = view_dir.as_dvec3().normalize_or_zero();
    // A solid in a block is told by the direction it was drawn with there,
    // not by where the reference of the block turned its triangles.
    if let Some(own) = wire.solid_normal {
        let own = glam::Vec3::from_array(own).as_dvec3().normalize_or_zero();
        if own.length_squared() > 0.0 {
            return own.dot(view).abs() >= 1.0 - 1.0e-5;
        }
    }
    let point = |index: usize| {
        let high = wire.fill_tris[index];
        let low = wire.fill_tris_low.get(index).copied().unwrap_or([0.0; 3]);
        glam::DVec3::new(
            high[0] as f64 + low[0] as f64,
            high[1] as f64 + low[1] as f64,
            high[2] as f64 + low[2] as f64,
        )
    };
    (0..wire.fill_tris.len() / 3).any(|triangle| {
        let first = point(triangle * 3);
        let second = point(triangle * 3 + 1);
        let third = point(triangle * 3 + 2);
        let normal = (second - first).cross(third - first).normalize_or_zero();
        normal.length_squared() > 0.0 && normal.dot(view).abs() >= 1.0 - 1.0e-5
    })
}

pub fn planar_solid_visibility_key(wires: &[WireModel], view_dir: glam::Vec3) -> u64 {
    let mut key = 0xcbf29ce484222325_u64;
    for wire in wires
        .iter()
        .filter(|wire| wire.fill_is_2d_solid && !wire.fill_is_3d)
    {
        key ^= planar_solid_faces_view(wire, view_dir) as u64;
        key = key.wrapping_mul(0x100000001b3);
    }
    key
}

// ── Vertex layout ──────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Face3DVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    /// Normalized draw-order depth in (0,1) for 2D fills / 3DFACE quads;
    /// applied as a small clip-z bias in the shader. 0.0 for true 3D mesh
    /// faces (PolyfaceMesh / PolygonMesh) so their real depth is preserved.
    pub draw_depth: f32,
    /// Double-single low residual of `position` so fills stay precise at
    /// UTM-scale coordinates (zero for 3DFACE quads built from key_vertices,
    /// which don't carry a residual).
    pub position_low: [f32; 3],
    /// How the view's background resolves `color` (`wire_gpu::bg_rule_of`):
    /// a 2-D fill painting the canvas (a text or dimension mask) or a colour
    /// 7 one. Shaded 3-D faces keep 0.
    pub bg_rule: f32,
}

impl Face3DVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DVertex, position) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DVertex, color) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x4,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DVertex, draw_depth) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DVertex, position_low) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DVertex, bg_rule) as u64,
                shader_location: 7,
                format: wgpu::VertexFormat::Float32,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Face3DVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }
}

// ── GPU handle ─────────────────────────────────────────────────────────────

/// One vertex buffer + draw count. Fill data is split into as many chunks
/// as the device's `max_buffer_size` requires: a mesh-heavy drawing can hold
/// tens of millions of fill triangles, and at
/// 44 B/vertex a single batched buffer blows past the default 256 MB limit
/// once enough layers are thawed — wgpu then raises an uncaptured
/// validation error and aborts the process (#358). Same scheme as the
/// solid-mesh batch chunking in `mesh_gpu.rs` (#203).
pub struct Face3DChunk {
    pub vertex_buffer: wgpu::Buffer,
    pub vertex_count: u32,
    /// 3-D faces with a transparency, which show what is behind them.
    pub see_through: bool,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Face3DInstance {
    pub translation: [f32; 3],
    pub translation_low: [f32; 3],
    pub draw_depth: f32,
    pub _pad: [f32; 3],
}

impl Face3DInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DInstance, translation) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DInstance, translation_low) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(Face3DInstance, draw_depth) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

/// One block's fill triangles drawn at its places. The buffers are shared
/// by many blocks: the triangles are `first_vertex..first_vertex +
/// vertex_count` of `vertex_buffer`, and the places start
/// `instance_offset` bytes into `instance_buffer`.
pub struct BlockFace3DChunk {
    pub vertex_buffer: wgpu::Buffer,
    pub instance_buffer: wgpu::Buffer,
    pub first_vertex: u32,
    pub vertex_count: u32,
    pub instance_offset: wgpu::BufferAddress,
    pub instance_count: u32,
    /// As [`Face3DChunk::see_through`].
    pub see_through: bool,
}

impl BlockFace3DChunk {
    /// The vertices this chunk draws from its vertex buffer.
    pub fn vertices(&self) -> std::ops::Range<u32> {
        self.first_vertex..self.first_vertex + self.vertex_count
    }

    /// The part of the instance buffer holding this chunk's places, bound
    /// from its start so the draw takes instances `0..instance_count`.
    pub fn instance_slice(&self) -> wgpu::BufferSlice<'_> {
        let len = self.instance_count as wgpu::BufferAddress
            * std::mem::size_of::<Face3DInstance>() as wgpu::BufferAddress;
        self.instance_buffer
            .slice(self.instance_offset..self.instance_offset + len)
    }
}

/// The wires the faces of a view are built from, and how they are drawn.
#[derive(Clone, Copy)]
pub struct FaceSource<'a> {
    pub face3d_wires: &'a [WireModel],
    pub all_wires: &'a [WireModel],
    pub show_2d_solid_fills: bool,
    pub view_dir: glam::Vec3,
    pub depth_map: &'a crate::scene::slot_table::DrawDepthMap,
}

pub struct Face3DGpu {
    /// 3DFACE quads + PolyfaceMesh / PolygonMesh face triangles.
    /// HiddenLine routes this through the depth-only pipeline so the
    /// fragments occlude what is behind them without drawing visible
    /// pixels.
    pub chunks_3d: Vec<Face3DChunk>,
    /// Text-LOD greek dim, MultiLeader background, etc. — fills whose
    /// source wire has an empty `points` list. Always rendered with the
    /// normal face3d pipeline (visible in every mode).
    pub chunks_2d: Vec<Face3DChunk>,
    pub block_chunks_3d: Vec<BlockFace3DChunk>,
    pub block_chunks_2d: Vec<BlockFace3DChunk>,
}

/// Whether any of `wires` fills 3-D faces: those of blocks come among them.
pub fn hold_faces(wires: &[WireModel]) -> bool {
    use crate::par::prelude::*;
    let fills = |wire: &WireModel| wire.fill_is_3d && !wire.fill_tris.is_empty();
    wires.par_iter().any(fills)
}

impl Face3DGpu {
    /// Whether it holds 3-D faces, and not flat fills alone.
    pub fn has_faces(&self) -> bool {
        !(self.chunks_3d.is_empty() && self.block_chunks_3d.is_empty())
    }

    /// Build a batched GPU buffer from Face3D wire models and mesh fill_tris.
    ///
    /// - `source.face3d_wires`: kernel-triangulated Face3D entities.
    /// - `source.all_wires`: all entity wires — `fill_tris` holds pre-triangulated
    ///   fill data. Fills with a non-empty `fill_tris_low` residual (real 3-D
    ///   surfaces — PolyfaceMesh / PolygonMesh) feed the 3D buffer at their
    ///   true depth; fills with empty `fill_tris_low` (2D fills — text greek,
    ///   MultiLeader / dimension backgrounds) feed the 2D draw-order buffer.
    /// - `keep_3d_mesh_fills`: when false (wireframe modes), the 3D side
    ///   is left empty.
    /// - `source.show_2d_solid_fills`: false only for Wireframe 3D; removes the
    ///   legacy planar SOLID interior while keeping other 2-D overlays.
    pub fn from_wires(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        source: FaceSource<'_>,
        keep_3d_mesh_fills: bool,
    ) -> Self {
        let FaceSource { face3d_wires, all_wires, show_2d_solid_fills, view_dir, depth_map } =
            source;
        let depth_of = |w: &WireModel| -> f32 { super::wire_gpu::wire_draw_depth(w, depth_map) };
        let mut verts_3d: Vec<Face3DVertex> = Vec::with_capacity(face3d_wires.len() * 6);
        let mut verts_see_through: Vec<Face3DVertex> = Vec::new();
        let mut verts_2d: Vec<Face3DVertex> = Vec::new();

        // Face3D kernel triangles — only when 3D fills are wanted.
        if keep_3d_mesh_fills {
            for wire in face3d_wires {
                if wire.fill_tris.is_empty() {
                    continue;
                }
                // Dimmed in the shader (rule bit 4), after the background
                // resolves the colour.
                let (fill_color, bg_rule) = super::wire_gpu::bg_rule_of(wire, wire.color);
                let verts = if is_see_through(wire) {
                    &mut verts_see_through
                } else {
                    &mut verts_3d
                };
                for (index, &position) in wire.fill_tris.iter().enumerate() {
                    verts.push(Face3DVertex {
                        position,
                        color: fill_color,
                        draw_depth: 0.0,
                        position_low: wire.fill_tris_low.get(index).copied().unwrap_or([0.0; 3]),
                        bg_rule: bg_rule + 4.0,
                    });
                }
            }
        }

        // PolyfaceMesh / PolygonMesh / unlit fills (text greek, MultiLeader
        // background). Wires whose `points` are empty carry pure 2-D fills
        // that should render at their literal color — applying the 0.45
        // AO-style dim to them would wash out user-picked colors. Wires
        // with both fill_tris and points (mesh edges + faces) keep the dim
        // so PolyfaceMesh / PolygonMesh still look 3-D-shaded.
        //
        // 2-D fills go to `verts_2d`; only legacy planar SOLID interiors are
        // omitted by Wireframe 3D.
        // 3-D mesh face data goes to `verts_3d` only when
        // `keep_3d_mesh_fills` is true.
        for wire in all_wires {
            if wire.fill_tris.is_empty() {
                continue;
            }
            if wire.render_instance.is_some() {
                continue;
            }
            if !show_2d_solid_fills && wire.fill_is_2d_solid {
                continue;
            }
            if !planar_solid_faces_view(wire, view_dir) {
                continue;
            }
            // A real 3-D surface fill (PolyfaceMesh / PolygonMesh) carries a
            // double-single low residual paired with `fill_tris` — it lives at
            // true world coordinates and must keep its real depth. 2-D fills
            // (text greek, MultiLeader / dimension backgrounds) deliberately
            // leave `fill_tris_low` empty and order by draw rank instead.
            //
            // NOTE: classifying by `!points.is_empty()` is wrong (a mesh emits
            // its edges and its fill as *separate* WireModels), and so is
            // `!fill_tris_low.is_empty()` — a 2-D overlay fill (SOLID arrowhead,
            // dimension text background) at UTM scale carries a low residual
            // too, and would be misrouted to the 3-D buffer where it only shows
            // in shaded modes. The tessellator flags real surfaces explicitly.
            let is_3d_mesh_face = wire.fill_is_3d;
            let [r, g, b, a] = wire.color;
            if is_3d_mesh_face {
                if !keep_3d_mesh_fills {
                    continue;
                }
                let (fill_color, bg_rule) = super::wire_gpu::bg_rule_of(wire, [r, g, b, a]);
                // True 3D surface: keep real depth (no draw-order bias) so
                // hidden-surface shading is preserved. Dimmed in the shader
                // (rule bit 4).
                let verts = if is_see_through(wire) {
                    &mut verts_see_through
                } else {
                    &mut verts_3d
                };
                for (i, &position) in wire.fill_tris.iter().enumerate() {
                    verts.push(Face3DVertex {
                        position,
                        color: fill_color,
                        draw_depth: 0.0,
                        position_low: wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]),
                        bg_rule: bg_rule + 4.0,
                    });
                }
            } else {
                let (fill_color, bg_rule) = super::wire_gpu::bg_rule_of(wire, [r, g, b, a]);
                let depth = if lies_in_one_plane(wire) {
                    depth_of(wire)
                } else {
                    0.0
                };
                for (i, &position) in wire.fill_tris.iter().enumerate() {
                    verts_2d.push(Face3DVertex {
                        position,
                        color: fill_color,
                        draw_depth: depth,
                        position_low: wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]),
                        bg_rule,
                    });
                }
            }
        }

        let (block_chunks_3d, block_chunks_2d) = upload_block_chunks(
            device,
            queue,
            all_wires,
            keep_3d_mesh_fills,
            show_2d_solid_fills,
            view_dir,
            depth_map,
        );
        let mut chunks_3d = upload_chunks(device, queue, &verts_3d, "face3d.vbuf.3d");
        let see_through = upload_chunks(device, queue, &verts_see_through, "face3d.vbuf.3d");
        chunks_3d.extend(see_through.into_iter().map(|chunk| Face3DChunk {
            see_through: true,
            ..chunk
        }));
        Self {
            chunks_3d,
            chunks_2d: upload_chunks(device, queue, &verts_2d, "face3d.vbuf.2d"),
            block_chunks_3d,
            block_chunks_2d,
        }
    }
}

/// Whether the faces of a wire show what is behind them, by the same alpha as a
/// see-through line (`left_to_other_pass` in draw_order.wgsl).
fn is_see_through(wire: &WireModel) -> bool {
    wire.color[3] < 0.999
}

/// Whether the fill of a wire is a flat overlay (2-D SOLID, greek text, the
/// background of a dimension or a multileader), level or in a plane of its own:
/// it keeps the draw-order bias that layers it in screen order. A fill whose
/// triangles do not lie in one plane is a genuine 3-D surface (an extruded
/// polyline tube). That one keeps its real depth, so the fill occludes correctly
/// and its own edge wires — coincident with the surface — win the depth test and
/// stay visible.
fn lies_in_one_plane(wire: &WireModel) -> bool {
    let heights = wire.fill_tris.iter().map(|p| p[2]);
    let (low, high) = heights.fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), z| {
        (low.min(z), high.max(z))
    });
    if high - low <= 1e-4 {
        return true;
    }
    // Far from the origin the high parts alone are too coarse to tell.
    let at = |i: usize| {
        let high = glam::Vec3::from(wire.fill_tris[i]).as_dvec3();
        let low = wire.fill_tris_low.get(i).copied().unwrap_or([0.0; 3]);
        high + glam::Vec3::from(low).as_dvec3()
    };
    let mut normal = glam::DVec3::ZERO;
    for triangle in 0..wire.fill_tris.len() / 3 {
        let [a, b, c] = [0, 1, 2].map(|corner| at(triangle * 3 + corner));
        let across = (b - a).cross(c - a);
        if across.length_squared() > normal.length_squared() {
            normal = across;
        }
    }
    let (from, normal) = (at(0), normal.normalize_or_zero());
    let corners = (0..wire.fill_tris.len()).map(|i| at(i) - from);
    let reach = corners.clone().map(|p| p.length()).fold(0.0, f64::max);
    corners
        .into_iter()
        .all(|p| p.dot(normal).abs() <= reach * 1e-4)
}

fn upload_block_chunks(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wires: &[WireModel],
    keep_3d_mesh_fills: bool,
    show_2d_solid_fills: bool,
    view_dir: glam::Vec3,
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> (Vec<BlockFace3DChunk>, Vec<BlockFace3DChunk>) {
    let mut slots = rustc_hash::FxHashMap::default();
    let mut groups: Vec<(bool, Vec<&WireModel>)> = Vec::new();
    for wire in wires {
        let Some(instance) = wire.render_instance.as_deref().copied() else {
            continue;
        };
        if wire.fill_tris.is_empty()
            || (!show_2d_solid_fills && wire.fill_is_2d_solid)
            || !planar_solid_faces_view(wire, view_dir)
            || (wire.fill_is_3d && !keep_3d_mesh_fills)
        {
            continue;
        }
        let key = (instance.source_id, wire.fill_is_3d);
        let slot = *slots.entry(key).or_insert_with(|| {
            let slot = groups.len();
            groups.push((wire.fill_is_3d, Vec::new()));
            slot
        });
        groups[slot].1.push(wire);
    }

    // Every block's triangles and places go into a few shared buffers, each
    // under the device's limit: one buffer pair per block cost two
    // allocations and uploads per block, and a drawing with thousands of
    // dimensions (each with its own `*D` block) rebuilt them all after an
    // edit (#3231).
    let max_vertices = super::gpu_budget::max_elements_grouped::<Face3DVertex>(device, 3);
    let max_instances = super::gpu_budget::max_elements::<Face3DInstance>(device);
    let mut vertex_pages = Pages::new(max_vertices);
    let mut instance_pages = Pages::new(max_instances);
    let mut planned: Vec<PlannedChunk> = Vec::new();
    for (is_3d, group) in groups {
        let Some(&source) = group.first() else {
            continue;
        };
        let Some(base) = source.render_instance.as_deref().copied() else {
            continue;
        };
        let (color, bg_rule) = super::wire_gpu::bg_rule_of(source, source.color);
        // A shaded face is dimmed in the shader (rule bit 4).
        let bg_rule = if is_3d { bg_rule + 4.0 } else { bg_rule };
        let vertices: Vec<Face3DVertex> = source
            .fill_tris
            .iter()
            .enumerate()
            .map(|(index, &position)| Face3DVertex {
                position,
                color,
                draw_depth: 0.0,
                position_low: source.fill_tris_low.get(index).copied().unwrap_or([0.0; 3]),
                bg_rule,
            })
            .collect();
        if vertices.is_empty() {
            continue;
        }
        let instances: Vec<Face3DInstance> = group
            .iter()
            .filter_map(|wire| {
                let instance = wire.render_instance.as_deref().copied()?;
                let delta = [
                    instance.translation[0] - base.translation[0],
                    instance.translation[1] - base.translation[1],
                    instance.translation[2] - base.translation[2],
                ];
                let high = delta.map(|value| value as f32);
                let draw_depth = if is_3d || !lies_in_one_plane(wire) {
                    0.0
                } else {
                    super::wire_gpu::wire_draw_depth(wire, depth_map)
                };
                Some(Face3DInstance {
                    translation: high,
                    translation_low: [
                        (delta[0] - high[0] as f64) as f32,
                        (delta[1] - high[1] as f64) as f32,
                        (delta[2] - high[2] as f64) as f32,
                    ],
                    draw_depth,
                    _pad: [0.0; 3],
                })
            })
            .collect();
        let instance_runs: Vec<(usize, std::ops::Range<u32>)> = instances
            .chunks(max_instances)
            .map(|chunk| instance_pages.push(chunk))
            .collect();
        for vertex_chunk in vertices.chunks(max_vertices) {
            let (vertex_page, vertices) = vertex_pages.push(vertex_chunk);
            for (instance_page, instances) in &instance_runs {
                planned.push(PlannedChunk {
                    is_3d,
                    see_through: is_3d && is_see_through(source),
                    vertex_page,
                    vertices: vertices.clone(),
                    instance_page: *instance_page,
                    instances: instances.clone(),
                });
            }
        }
    }
    if planned.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let vertex_buffers = vertex_pages.upload(device, queue, "face3d.block.vertices");
    let instance_buffers = instance_pages.upload(device, queue, "face3d.block.instances");
    let instance_size = std::mem::size_of::<Face3DInstance>() as wgpu::BufferAddress;
    let mut chunks_3d = Vec::new();
    let mut chunks_2d = Vec::new();
    for plan in planned {
        let chunk = BlockFace3DChunk {
            vertex_buffer: vertex_buffers[plan.vertex_page].clone(),
            instance_buffer: instance_buffers[plan.instance_page].clone(),
            first_vertex: plan.vertices.start,
            vertex_count: plan.vertices.end - plan.vertices.start,
            instance_offset: plan.instances.start as wgpu::BufferAddress * instance_size,
            instance_count: plan.instances.end - plan.instances.start,
            see_through: plan.see_through,
        };
        if plan.is_3d {
            chunks_3d.push(chunk);
        } else {
            chunks_2d.push(chunk);
        }
    }
    (chunks_3d, chunks_2d)
}

/// A block fill placed in the shared pages, before they are uploaded.
struct PlannedChunk {
    is_3d: bool,
    see_through: bool,
    vertex_page: usize,
    vertices: std::ops::Range<u32>,
    instance_page: usize,
    instances: std::ops::Range<u32>,
}

/// Items gathered into pages of at most `max` each, one GPU buffer a page.
/// A run pushed at once stays whole on one page.
struct Pages<T> {
    pages: Vec<Vec<T>>,
    max: usize,
}

impl<T: bytemuck::Pod> Pages<T> {
    fn new(max: usize) -> Self {
        Self {
            pages: vec![Vec::new()],
            max: max.max(1),
        }
    }

    /// Append `run` (at most `max` items) to the last page, or to a new
    /// one when it does not fit: its page and its range there.
    fn push(&mut self, run: &[T]) -> (usize, std::ops::Range<u32>) {
        debug_assert!(run.len() <= self.max);
        if self
            .pages
            .last()
            .is_some_and(|page| page.len() + run.len() > self.max)
        {
            self.pages.push(Vec::new());
        }
        let index = self.pages.len() - 1;
        let page = &mut self.pages[index];
        let start = page.len() as u32;
        page.extend_from_slice(run);
        (index, start..page.len() as u32)
    }

    fn upload(&self, device: &wgpu::Device, queue: &wgpu::Queue, label: &str) -> Vec<wgpu::Buffer> {
        self.pages
            .iter()
            .map(|page| {
                super::gpu_upload::upload_buffer(
                    device,
                    queue,
                    label,
                    page,
                    wgpu::BufferUsages::VERTEX,
                )
            })
            .collect()
    }
}

/// Upload `verts` as one or more VERTEX buffers, each under 90% of the
/// device's `max_buffer_size`, split on whole-triangle boundaries. Also
/// keeps every chunk's vertex count well below `u32::MAX` so the draw
/// range never truncates.
fn upload_chunks(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    verts: &[Face3DVertex],
    label: &'static str,
) -> Vec<Face3DChunk> {
    // Round down to a multiple of 3 so triangles never straddle chunks.
    let max_verts = super::gpu_budget::max_elements_grouped::<Face3DVertex>(device, 3);
    verts
        .chunks(max_verts)
        .map(|c| Face3DChunk {
            vertex_buffer: super::gpu_upload::upload_buffer(
                device,
                queue,
                label,
                c,
                wgpu::BufferUsages::VERTEX,
            ),
            vertex_count: c.len() as u32,
            see_through: false,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use glam::DVec3;

    use super::*;
    use crate::display::wire_model::{WireExtras, WireGeom};

    /// A wire that fills a parallelogram on each of `sides`, from `from` on.
    fn filled(from: DVec3, sides: &[[DVec3; 2]]) -> WireModel {
        let corners = sides.iter().flat_map(|&[x, y]| {
            let [a, b, c, d] = [from, from + x, from + x + y, from + y];
            [a, b, c, a, c, d]
        });
        let corners: Vec<DVec3> = corners.collect();
        let high = corners.iter().map(|at| at.as_vec3());
        let low = corners
            .iter()
            .map(|at| (*at - at.as_vec3().as_dvec3()).as_vec3());
        let extras = WireExtras {
            fill_tris: high.map(|at| at.to_array()).collect(),
            fill_tris_low: low.map(|at| at.to_array()).collect(),
            ..Default::default()
        };
        WireModel {
            geom: std::sync::Arc::new(WireGeom {
                extras: extras.into_optional(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The mask of a label is an overlay in any plane, also far from the origin.
    /// The walls of an extruded band are a surface.
    #[test]
    fn a_fill_in_one_plane_orders_as_an_overlay() {
        let far = DVec3::new(512_340.17, 7_401_233.29, 85.4);
        let tilted = [DVec3::new(9.0, -9.0, 0.0), DVec3::new(1.0, 1.0, 2.0)];
        for from in [DVec3::ZERO, far] {
            for plane in [[DVec3::X, DVec3::Y], [DVec3::X, DVec3::Z], tilted] {
                assert!(
                    lies_in_one_plane(&filled(from, &[plane])),
                    "{plane:?} at {from}"
                );
            }
            let walls = [[DVec3::X, DVec3::Z], [DVec3::Y, DVec3::Z]];
            assert!(!lies_in_one_plane(&filled(from, &walls)), "walls at {from}");
        }
    }
}
