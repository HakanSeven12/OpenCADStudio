//! Chunked SDF text quads sharing one glyph atlas.

use iced::wgpu;

pub use crate::display::text_vertex::{split_ds, TextVertex};

use crate::scene::text::glyph_quads::GlyphQuad;
use crate::scene::text::sdf_atlas::{GlyphAtlas, SEGMENT_TEXTURE_WIDTH};
pub use crate::display::text_vertex::push_glyph_vertices;
use super::text_set::{TextChunk, TextSet};

// ── Vertex ────────────────────────────────────────────────────────────────

/// The vertex buffer layout of `TextVertex`.
pub fn text_vertex_layout<'a>() -> wgpu::VertexBufferLayout<'a> {
    const ATTRS: &[wgpu::VertexAttribute] = &[
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, pos) as u64,
            shader_location: 0,
            format: wgpu::VertexFormat::Float32x3,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, pos_low) as u64,
            shader_location: 1,
            format: wgpu::VertexFormat::Float32x3,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, uv) as u64,
            shader_location: 2,
            format: wgpu::VertexFormat::Float32x2,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, color) as u64,
            shader_location: 3,
            format: wgpu::VertexFormat::Float32x4,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, draw_depth) as u64,
            shader_location: 4,
            format: wgpu::VertexFormat::Float32,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, pen) as u64,
            shader_location: 8,
            format: wgpu::VertexFormat::Float32,
        },
        wgpu::VertexAttribute {
            offset: std::mem::offset_of!(TextVertex, bg_rule) as u64,
            shader_location: 9,
            format: wgpu::VertexFormat::Float32,
        },
    ];
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<TextVertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}


#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlockTextInstance {
    pub translation: [f32; 3],
    pub translation_low: [f32; 3],
    pub draw_depth: f32,
    pub _pad: [f32; 3],
}

impl BlockTextInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockTextInstance, translation) as u64,
                shader_location: 5,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockTextInstance, translation_low) as u64,
                shader_location: 6,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(BlockTextInstance, draw_depth) as u64,
                shader_location: 7,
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

#[derive(Clone)]
pub struct TextGpu {
    /// Four corners a glyph.
    pub vertex_buffer: wgpu::Buffer,
    pub triangles: QuadTriangles,
    pub quads: u32,
}

impl TextGpu {
    pub fn draw<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        self.triangles.bind(pass);
        pass.draw_indexed(QuadTriangles::of(0..self.quads), 0, 0..1);
    }
}

/// The two triangles of every glyph as indices of its four corners. They are
/// the same for all glyph buffers, which share them, so a glyph takes four
/// corners on the GPU and not six.
#[derive(Clone)]
pub struct QuadTriangles {
    pub index_buffer: wgpu::Buffer,
    quads: u32,
}

impl QuadTriangles {
    fn upload(device: &wgpu::Device, queue: &wgpu::Queue, quads: u32) -> Self {
        let indices: Vec<[u32; 6]> = (0..quads).map(quad_indices).collect();
        Self {
            index_buffer: super::gpu_upload::upload_buffer(
                device,
                queue,
                "text.quad_triangles",
                &indices,
                wgpu::BufferUsages::INDEX,
            ),
            quads,
        }
    }

    fn of(quads: std::ops::Range<u32>) -> std::ops::Range<u32> {
        quads.start * 6..quads.end * 6
    }

    fn bind<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        pass.set_index_buffer(self.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
    }
}

fn quad_indices(quad: u32) -> [u32; 6] {
    [0, 1, 2, 0, 2, 3].map(|corner| quad * 4 + corner)
}

/// One chunk of a [`TextSet`] on the GPU, with the glyphs its buffers hold.
#[derive(Clone)]
pub struct TextChunkGpu {
    source: std::sync::Arc<TextChunk>,
    pub buffers: Vec<TextGpu>,
}

impl TextChunkGpu {
    pub fn same_glyphs(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.source, &other.source)
    }
}

/// Block text for many block sources in one pair of GPU buffers. Each draw is
/// one source: the range of its glyphs and the range of instances that
/// place it. A drawing with thousands of text-bearing blocks otherwise paid
/// two buffer allocations per source on every upload.
#[derive(Clone)]
pub struct BlockTextGpu {
    pub vertex_buffer: wgpu::Buffer,
    pub instance_buffer: wgpu::Buffer,
    pub triangles: QuadTriangles,
    pub draws: Vec<(std::ops::Range<u32>, std::ops::Range<u32>)>,
}

impl BlockTextGpu {
    /// Bind the shared buffers once and issue one draw per source.
    pub fn draw<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.set_vertex_buffer(1, self.instance_buffer.slice(..));
        self.triangles.bind(pass);
        for (quads, instances) in &self.draws {
            pass.draw_indexed(QuadTriangles::of(quads.clone()), 0, instances.clone());
        }
    }
}

/// Glyph vertices and placements gathered for one pair of buffers.
#[derive(Default)]
struct BlockTextBatch {
    vertices: Vec<TextVertex>,
    instances: Vec<BlockTextInstance>,
    draws: Vec<(std::ops::Range<u32>, std::ops::Range<u32>)>,
}

impl BlockTextBatch {
    fn flush(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, out: &mut Vec<BlockTextGpu>) {
        if self.draws.is_empty() {
            return;
        }
        let batch = std::mem::take(self);
        out.push(BlockTextGpu {
            vertex_buffer: super::gpu_upload::upload_buffer(
                device,
                queue,
                "block_text.vertices",
                &batch.vertices,
                wgpu::BufferUsages::VERTEX,
            ),
            instance_buffer: super::gpu_upload::upload_buffer(
                device,
                queue,
                "block_text.instances",
                &batch.instances,
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: QuadTriangles::upload(device, queue, (batch.vertices.len() / 4) as u32),
            draws: batch.draws,
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn push_glyph_vertices_on_plane(
    out: &mut Vec<TextVertex>,
    quads: &[GlyphQuad],
    origin: [f64; 3],
    x_axis: [f64; 3],
    y_axis: [f64; 3],
    anno: f64,
    color: [f32; 4],
    draw_depth: f32,
) {
    for q in quads {
        let mk = |ci: usize, uv: [f32; 2]| -> TextVertex {
            let c = q.corners[ci];
            let x = c[0] as f64 * anno;
            let y = c[1] as f64 * anno;
            let world = [
                origin[0] + x_axis[0] * x + y_axis[0] * y,
                origin[1] + x_axis[1] * x + y_axis[1] * y,
                origin[2] + x_axis[2] * x + y_axis[2] * y,
            ];
            let (xh, xl) = split_ds(world[0]);
            let (yh, yl) = split_ds(world[1]);
            let (zh, zl) = split_ds(world[2]);
            TextVertex {
                pos: [xh, yh, zh],
                pos_low: [xl, yl, zl],
                uv,
                color,
                draw_depth,
                pen: q.pen,
                bg_rule: 0.0,
            }
        };
        let bl = [q.uv_min[0], q.uv_max[1]];
        let br = [q.uv_max[0], q.uv_max[1]];
        let tr = [q.uv_max[0], q.uv_min[1]];
        let tl = [q.uv_min[0], q.uv_min[1]];
        out.push(mk(0, bl));
        out.push(mk(1, br));
        out.push(mk(2, tr));
        out.push(mk(3, tl));
    }
}

/// Slide every glyph vertex by a world-space delta, re-splitting the
/// double-single position. Lets a grip drag move already-shaped text by
/// translating the drag-start glyphs each frame instead of re-tessellating
/// (re-shaping) the run on every cursor move (issue #316).
pub fn translate_verts(verts: &[TextVertex], delta: [f64; 3]) -> Vec<TextVertex> {
    verts
        .iter()
        .map(|v| {
            let wx = v.pos[0] as f64 + v.pos_low[0] as f64 + delta[0];
            let wy = v.pos[1] as f64 + v.pos_low[1] as f64 + delta[1];
            let wz = v.pos[2] as f64 + v.pos_low[2] as f64 + delta[2];
            let (xh, xl) = split_ds(wx);
            let (yh, yl) = split_ds(wy);
            let (zh, zl) = split_ds(wz);
            TextVertex {
                pos: [xh, yh, zh],
                pos_low: [xl, yl, zl],
                ..*v
            }
        })
        .collect()
}

// ── Atlas texture ───────────────────────────────────────────────────────────

/// The shared glyph atlas on the GPU: a single-channel (R8) SDF texture plus
/// its sampler and bind group.
pub struct TextAtlasGpu {
    pub bind_group: wgpu::BindGroup,
    _texture: wgpu::Texture,
    /// Per texel, its nearest stroke segment (`R32Uint`), laid out like
    /// `_texture`.
    nearest: wgpu::Texture,
    /// The stroke segments (`Rgba32Float`, [`SEGMENT_TEXTURE_WIDTH`] a row).
    segments: wgpu::Texture,
    /// Segments written to `segments` so far.
    segments_written: std::sync::atomic::AtomicUsize,
    _sampler: wgpu::Sampler,
    /// The atlas generation the texels came from (a reset rewinds packing).
    generation: u64,
    /// The atlas's shelf top at the last write: rows above it are final.
    shelf_top: std::sync::atomic::AtomicU32,
}

impl TextAtlasGpu {
    pub(super) fn counted_gpu_bytes<'a>(
        &'a self,
        counter: &mut super::gpu_memory::ResourceCounter<'a>,
    ) -> u64 {
        counter.texture(&self._texture) + counter.texture(&self.nearest) + counter.texture(&self.segments)
    }

    /// Device bytes this atlas holds: a byte per texel of the `R8` field,
    /// four per texel of the `R32Uint` nearest segments, and the segments.
    pub fn gpu_bytes(&self) -> u64 {
        u64::from(self._texture.width()) * u64::from(self._texture.height())
            + u64::from(self.nearest.width()) * u64::from(self.nearest.height()) * 4
            + u64::from(self.segments.width()) * u64::from(self.segments.height()) * 16
    }

    /// Bind-group layout for group 1: `{ R8 atlas texture, linear sampler,
    /// R32Uint nearest segments, Rgba32Float segments }`.
    pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        crate::scene::pipeline::shared_bind_group_layout(device, &wgpu::BindGroupLayoutDescriptor {
            label: Some("text.atlas.bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        })
    }

    /// Write only the rows packed since the last write: the current shelf
    /// and below. Re-uploading the whole atlas (up to 16 MB, under the atlas
    /// lock) for each new glyph stalled typing and text-heavy edits. `false`
    /// when the atlas grew or reset and the texture has to be made again.
    pub fn update(&self, queue: &wgpu::Queue, atlas: &GlyphAtlas) -> bool {
        use std::sync::atomic::Ordering;
        let (w, h) = (atlas.width(), atlas.height());
        let from = self.shelf_top.load(Ordering::Relaxed);
        if self._texture.width() != w
            || self._texture.height() != h
            || self.generation != crate::text::sdf_atlas::generation()
            || atlas.shelf_top() < from
            || segment_rows(atlas.segments().len()) > self.segments.height()
        {
            return false;
        }
        let nearest_w = atlas.nearest_width();
        let to = atlas.packed_rows();
        if to > from {
            let start = (from * w) as usize;
            let end = (to * w) as usize;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self._texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: from, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                &atlas.data()[start..end],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w),
                    rows_per_image: Some(to - from),
                },
                wgpu::Extent3d {
                    width: w,
                    height: to - from,
                    depth_or_array_layers: 1,
                },
            );
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.nearest,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: 0, y: from, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                bytemuck::cast_slice(&atlas.nearest()[(from * nearest_w) as usize..(to * nearest_w) as usize]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(nearest_w * 4),
                    rows_per_image: Some(to - from),
                },
                wgpu::Extent3d {
                    width: nearest_w,
                    height: to - from,
                    depth_or_array_layers: 1,
                },
            );
        }
        let written = self.segments_written.load(Ordering::Relaxed);
        if atlas.segments().len() > written {
            write_segments(queue, &self.segments, atlas.segments(), written);
            self.segments_written.store(atlas.segments().len(), Ordering::Relaxed);
        }
        self.shelf_top.store(atlas.shelf_top(), Ordering::Relaxed);
        true
    }

    /// Upload the atlas texels (R8Unorm) and build the bind group.
    pub fn upload(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        atlas: &GlyphAtlas,
        bgl1: &wgpu::BindGroupLayout,
    ) -> Self {
        let (w, h) = (atlas.width(), atlas.height());
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("text.atlas.texture"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            texture.as_image_copy(),
            atlas.data(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w), // R8: 1 byte per texel
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let texture_of = |label, width, height, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let nearest_w = atlas.nearest_width();
        let nearest = texture_of("text.atlas.nearest", nearest_w, h, wgpu::TextureFormat::R32Uint);
        queue.write_texture(
            nearest.as_image_copy(),
            bytemuck::cast_slice(atlas.nearest()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(nearest_w * 4),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: nearest_w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        // Room to grow before the texture has to be made again.
        let rows = segment_rows(atlas.segments().len()).next_power_of_two().max(16);
        let segments = texture_of(
            "text.atlas.segments",
            SEGMENT_TEXTURE_WIDTH,
            rows,
            wgpu::TextureFormat::Rgba32Float,
        );
        write_segments(queue, &segments, atlas.segments(), 0);
        let nearest_view = nearest.create_view(&wgpu::TextureViewDescriptor::default());
        let segments_view = segments.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("text.atlas.sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("text.atlas.bind_group"),
            layout: bgl1,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&nearest_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&segments_view),
                },
            ],
        });
        Self {
            bind_group,
            _texture: texture,
            segments_written: std::sync::atomic::AtomicUsize::new(atlas.segments().len()),
            nearest,
            segments,
            _sampler: sampler,
            generation: crate::text::sdf_atlas::generation(),
            shelf_top: std::sync::atomic::AtomicU32::new(atlas.shelf_top()),
        }
    }
}

/// Rows of the segment texture `count` segments fill.
fn segment_rows(count: usize) -> u32 {
    (count as u32).div_ceil(SEGMENT_TEXTURE_WIDTH)
}

/// Write the rows of `segments` from the one holding segment `from` on,
/// whole rows, the last padded.
fn write_segments(queue: &wgpu::Queue, texture: &wgpu::Texture, segments: &[[f32; 4]], from: usize) {
    let width = SEGMENT_TEXTURE_WIDTH as usize;
    let first = from / width;
    let rows = segment_rows(segments.len()) as usize;
    if rows <= first {
        return;
    }
    let mut texels = segments[first * width..].to_vec();
    texels.resize((rows - first) * width, [0.0; 4]);
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x: 0, y: first as u32, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        bytemuck::cast_slice(&texels),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SEGMENT_TEXTURE_WIDTH * 16),
            rows_per_image: Some((rows - first) as u32),
        },
        wgpu::Extent3d {
            width: SEGMENT_TEXTURE_WIDTH,
            height: (rows - first) as u32,
            depth_or_array_layers: 1,
        },
    );
}

// ── Pipeline ─────────────────────────────────────────────────────────────────

pub struct TextPipelines {
    /// The texts below the highest see-through line or fill, drawn before it.
    pub under: wgpu::RenderPipeline,
    /// The others, drawn after it.
    pub over: wgpu::RenderPipeline,
    pub highlight: wgpu::RenderPipeline,
    pub block_under: wgpu::RenderPipeline,
    pub block_over: wgpu::RenderPipeline,
    pub block_highlight: wgpu::RenderPipeline,
}

/// `text_pass` in draw_order.wgsl.
#[derive(Clone, Copy)]
enum TextPass {
    All,
    Under,
    Over,
}

fn vertex_options(pass: TextPass) -> wgpu::PipelineCompilationOptions<'static> {
    wgpu::PipelineCompilationOptions {
        constants: match pass {
            TextPass::All => &[("text_pass", 0.0)],
            TextPass::Under => &[("text_pass", 1.0)],
            TextPass::Over => &[("text_pass", 2.0)],
        },
        ..Default::default()
    }
}

/// Build the base and highlight text pipelines. The base mirrors the image
/// pipeline (`LessEqual` depth with write); the highlight variant always draws
/// without changing depth, matching the selected-wire xray overlay.
/// `frame_bgl` is group 0 (shared uniforms), `atlas_bgl` is group 1 (the atlas).
pub fn create_pipelines(
    device: &wgpu::Device,
    frame_bgl: &wgpu::BindGroupLayout,
    atlas_bgl: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    sample_count: u32,
    content_stencil: &wgpu::StencilState,
) -> TextPipelines {
    let shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("text.wgsl"),
        source: wgpu::ShaderSource::Wgsl(draw_order_shader!("text.wgsl").into()),
    });
    let layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("text.pipeline.layout"),
        bind_group_layouts: &[frame_bgl, atlas_bgl].map(Some),
        immediate_size: 0,
    });
    let create = |label, pass, depth_write_enabled, depth_compare: Option<_>| {
        crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[text_vertex_layout()],
                compilation_options: vertex_options(pass),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: super::draw_order_options(
                    depth_compare.unwrap_or(wgpu::CompareFunction::LessEqual),
                ),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled,
                depth_compare,
                stencil: content_stencil.clone(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    };
    let block_shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("block_text.wgsl"),
        source: wgpu::ShaderSource::Wgsl(draw_order_shader!("block_text.wgsl").into()),
    });
    let create_block = |label, pass, depth_write_enabled, depth_compare: Option<_>| {
        crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &block_shader,
                entry_point: Some("vs_main"),
                buffers: &[text_vertex_layout(), BlockTextInstance::layout()],
                compilation_options: vertex_options(pass),
            },
            fragment: Some(wgpu::FragmentState {
                module: &block_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: color_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: super::draw_order_options(
                    depth_compare.unwrap_or(wgpu::CompareFunction::LessEqual),
                ),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth24PlusStencil8,
                depth_write_enabled,
                depth_compare,
                stencil: content_stencil.clone(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    };
    let less_equal = Some(wgpu::CompareFunction::LessEqual);
    // Depth-tested like the text itself (same vertices, same depth): the
    // highlight shows where the text shows. Through-everything drew the hidden
    // part of a glyph, and its halo edge, over a fill drawn in front (panel
    // numbers under a string arrow).
    TextPipelines {
        under: create("text.under.pipeline", TextPass::Under, Some(true), less_equal),
        over: create("text.pipeline", TextPass::Over, Some(true), less_equal),
        highlight: create("text.highlight.pipeline", TextPass::All, Some(false), less_equal),
        block_under: create_block("block_text.under.pipeline", TextPass::Under, Some(true), less_equal),
        block_over: create_block("block_text.pipeline", TextPass::Over, Some(true), less_equal),
        block_highlight: create_block(
            "block_text.highlight.pipeline",
            TextPass::All,
            Some(false),
            less_equal,
        ),
    }
}

/// Sample-count-one, depth-free glyph pipeline for the direct preview overlay
/// (see `circle_gpu::create_overlay_pipeline`).
pub fn create_overlay_pipeline(
    device: &wgpu::Device,
    frame_bgl: &wgpu::BindGroupLayout,
    atlas_bgl: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let shader = crate::scene::pipeline::shared_shader_module(device, wgpu::ShaderModuleDescriptor {
        label: Some("text.overlay.wgsl"),
        source: wgpu::ShaderSource::Wgsl(draw_order_shader!("text.wgsl").into()),
    });
    let layout = crate::scene::pipeline::shared_pipeline_layout(device, &wgpu::PipelineLayoutDescriptor {
        label: Some("text.overlay.pipeline.layout"),
        bind_group_layouts: &[frame_bgl, atlas_bgl].map(Some),
        immediate_size: 0,
    });
    crate::scene::pipeline::shared_render_pipeline(device, &wgpu::RenderPipelineDescriptor {
        label: Some("text_preview_overlay.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[text_vertex_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: color_format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: super::over_meshes_options(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

/// Background rule bit 3: the quad draws the halo of its glyph and not the
/// glyph (`halo_tone` in text_halo.wgsl).
const HALO_RULE: f32 = 8.0;

/// How many corners [`append_glyphs`] adds for `wire`.
pub fn corners_drawn(wire: &crate::scene::model::wire_model::WireModel) -> usize {
    wire.text_verts.len() * if wire.text_halo() { 2 } else { 1 }
}

/// The glyphs of `wire` in the colours the view's background resolves. Those
/// of a text with a halo come after all its halos, which so never cover a
/// letter beside them.
pub fn append_glyphs(wire: &crate::scene::model::wire_model::WireModel, out: &mut Vec<TextVertex>) {
    let start = out.len();
    out.extend(wire.text_verts.iter().enumerate().map(|(index, vertex)| {
        let (color, bg_rule) = super::wire_gpu::text_bg_rule_of(wire, index, vertex.color);
        TextVertex { color, bg_rule, ..*vertex }
    }));
    if wire.text_halo() {
        let glyphs = start..out.len();
        out.extend_from_within(glyphs.clone());
        for vertex in &mut out[glyphs] {
            vertex.bg_rule += HALO_RULE;
        }
    }
}

pub fn upload_block_vertices(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wires: &[crate::scene::model::wire_model::WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Vec<BlockTextGpu> {
    let refs: Vec<&crate::scene::model::wire_model::WireModel> = wires.iter().collect();
    upload_block_vertex_refs(device, queue, &refs, depth_map, None)
}

pub fn upload_block_vertex_refs(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    wires: &[&crate::scene::model::wire_model::WireModel],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
    tint: Option<[f32; 4]>,
) -> Vec<BlockTextGpu> {
    let mut slots = rustc_hash::FxHashMap::default();
    let mut groups: Vec<Vec<super::wire_gpu::BlockRef<'_>>> = Vec::new();
    let leaf_batches: Vec<Vec<_>> = {
        use crate::par::prelude::*;
        wires.par_chunks(1024).map(|batch| {
            let mut leaves = Vec::new();
            for &wire in batch {
                if tint.is_none() && !wire.display_visible {
                    continue;
                }
                super::wire_gpu::visit_block_leaves(wire, |leaf| {
                    if (tint.is_some() || leaf.wire.display_visible) && !leaf.wire.text_verts.is_empty() {
                        if let Some(instance) = leaf.wire.render_instance.as_deref() {
                            leaves.push((instance.source_id, leaf));
                        }
                    }
                });
            }
            leaves
        }).collect()
    };
    for (source_id, leaf) in leaf_batches.into_iter().flatten() {
        let slot = *slots.entry(source_id).or_insert_with(|| {
            let slot = groups.len();
            groups.push(Vec::new());
            slot
        });
        groups[slot].push(leaf);
    }
    let max_vertices = super::gpu_budget::max_elements_grouped::<TextVertex>(device, 4);
    let max_instances = super::gpu_budget::max_elements::<BlockTextInstance>(device);
    let mut out = Vec::new();
    let mut batch = BlockTextBatch::default();
    for group in groups {
        let Some(source) = group.first() else {
            continue;
        };
        let source = source.wire;
        let Some(base) = source.render_instance.as_deref().copied() else {
            continue;
        };
        let vertices: Vec<TextVertex> = if let Some(tint) = tint {
            source
                .text_verts
                .iter()
                .map(|vertex| TextVertex {
                    color: [tint[0], tint[1], tint[2], vertex.color[3]],
                    bg_rule: 0.0,
                    ..*vertex
                })
                .collect()
        } else {
            let mut vertices = Vec::with_capacity(corners_drawn(source));
            append_glyphs(source, &mut vertices);
            vertices
        };
        let vertices = vertices.as_chunks::<4>().0.as_flattened();
        let instances: Vec<BlockTextInstance> = group
            .iter()
            .filter_map(|leaf| text_placement(*leaf, base.translation, depth_map))
            .collect();
        if vertices.is_empty() || instances.is_empty() {
            continue;
        }
        // A source too large to share a buffer keeps buffers of its own,
        // split to the budget as before.
        if vertices.len() > max_vertices || instances.len() > max_instances {
            batch.flush(device, queue, &mut out);
            let vertex_chunks = upload_vertices(device, queue, vertices);
            for chunk in instances.chunks(max_instances) {
                let instance_buffer = super::gpu_upload::upload_buffer(
                    device,
                    queue,
                    "block_text.instances",
                    chunk,
                    wgpu::BufferUsages::VERTEX,
                );
                for text in &vertex_chunks {
                    out.push(BlockTextGpu {
                        vertex_buffer: text.vertex_buffer.clone(),
                        instance_buffer: instance_buffer.clone(),
                        triangles: text.triangles.clone(),
                        draws: vec![(0..text.quads, 0..chunk.len() as u32)],
                    });
                }
            }
            continue;
        }
        if batch.vertices.len() + vertices.len() > max_vertices
            || batch.instances.len() + instances.len() > max_instances
        {
            batch.flush(device, queue, &mut out);
        }
        let first_quad = (batch.vertices.len() / 4) as u32;
        let first_instance = batch.instances.len() as u32;
        batch.vertices.extend_from_slice(vertices);
        batch.instances.extend(instances);
        batch.draws.push((
            first_quad..(batch.vertices.len() / 4) as u32,
            first_instance..batch.instances.len() as u32,
        ));
    }
    batch.flush(device, queue, &mut out);
    out
}

fn text_placement(
    leaf: super::wire_gpu::BlockRef<'_>,
    base: [f64; 3],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) -> Option<BlockTextInstance> {
    let instance = leaf.wire.render_instance.as_deref()?;
    let delta = std::array::from_fn::<_, 3, _>(|i| instance.translation[i] - base[i] + leaf.delta[i]);
    let high = delta.map(|value| value as f32);
    Some(BlockTextInstance {
        translation: high,
        translation_low: std::array::from_fn(|i| (delta[i] - f64::from(high[i])) as f32),
        draw_depth: leaf.depth_parts(depth_map, 0.0)[0],
        _pad: [0.0; 3],
    })
}

/// Glyphs whose corners fit one buffer.
fn quads_per_buffer(device: &wgpu::Device) -> usize {
    super::gpu_budget::max_elements_grouped::<TextVertex>(device, 4) / 4
}

/// Upload whole glyph quads within the per-buffer budget.
pub fn upload_vertices(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    verts: &[TextVertex],
) -> Vec<TextGpu> {
    let most = (verts.len() / 4).min(quads_per_buffer(device));
    if most == 0 {
        return Vec::new();
    }
    let triangles = QuadTriangles::upload(device, queue, most as u32);
    upload_corners(device, queue, verts, &triangles)
}

fn upload_corners(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    verts: &[TextVertex],
    triangles: &QuadTriangles,
) -> Vec<TextGpu> {
    verts
        .as_chunks::<4>()
        .0
        .chunks(triangles.quads as usize)
        .map(|quads| TextGpu {
            vertex_buffer: super::gpu_upload::upload_buffer(
                device,
                queue,
                "text.vbuf",
                quads.as_flattened(),
                wgpu::BufferUsages::VERTEX,
            ),
            triangles: triangles.clone(),
            quads: quads.len() as u32,
        })
        .collect()
}

/// Upload `set`, keeping the buffers of `held` whose chunks it still has.
pub fn upload_set(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    set: &TextSet,
    held: &[TextChunkGpu],
) -> Vec<TextChunkGpu> {
    let kept = |index: usize, chunk| {
        held.get(index)
            .filter(|held| std::sync::Arc::ptr_eq(&held.source, chunk))
    };
    let most = set
        .chunks
        .iter()
        .enumerate()
        .filter(|&(index, chunk)| kept(index, chunk).is_none())
        .map(|(_, chunk)| chunk.vertices.len() / 4)
        .max()
        .unwrap_or(0)
        .min(quads_per_buffer(device)) as u32;
    let triangles = held
        .iter()
        .flat_map(|chunk| &chunk.buffers)
        .map(|text| &text.triangles)
        .find(|triangles| triangles.quads >= most)
        .cloned()
        .or_else(|| (most > 0).then(|| QuadTriangles::upload(device, queue, most)));
    set.chunks
        .iter()
        .enumerate()
        .map(|(index, chunk)| match kept(index, chunk) {
            Some(held) => held.clone(),
            None => TextChunkGpu {
                source: std::sync::Arc::clone(chunk),
                buffers: triangles
                    .as_ref()
                    .map(|triangles| upload_corners(device, queue, &chunk.vertices, triangles))
                    .unwrap_or_default(),
            },
        })
        .collect()
}

// ── Tests ─────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    fn recon(v: &TextVertex) -> [f64; 3] {
        [
            v.pos[0] as f64 + v.pos_low[0] as f64,
            v.pos[1] as f64 + v.pos_low[1] as f64,
            v.pos[2] as f64 + v.pos_low[2] as f64,
        ]
    }

    #[test]
    fn stubbed_text_uses_the_placement_owner_and_depth() {
        use crate::display::instance_model::{stub_wire, RenderInstance};
        use crate::scene::WireModel;
        let mut leaf = WireModel {
            render_instance: Some(Box::new(RenderInstance {
                source_id: 3,
                translation: [5.0, 6.0, 7.0],
            })),
            ..WireModel::default()
        };
        leaf.set_depth_override(Some(0.25));
        let mut stub = stub_wire(
            std::sync::Arc::new(vec![leaf]),
            [0.0, 0.0, 1.0, 1.0],
            [100.125, -10.0, 4.0],
            0.125,
        );
        stub.name = "42".to_owned().into();
        let depth_map = [(42, [0.5, 0.25])].into_iter().collect();
        let mut refs = Vec::new();
        super::super::wire_gpu::push_block_refs(&stub, &mut refs);
        assert_eq!(refs.len(), 1);
        let placement = text_placement(refs[0], [5.0, 6.0, 7.0], &depth_map).unwrap();
        assert_eq!(placement.translation, [100.125, -10.0, 4.0]);
        assert_eq!(placement.draw_depth, 0.59375);
    }

    #[test]
    fn quad_places_corners_and_uv() {
        let q = GlyphQuad {
            corners: [[0.0, 0.0], [8.0, 0.0], [8.0, 9.0], [0.0, 9.0]],
            uv_min: [0.10, 0.20],
            uv_max: [0.30, 0.40],
            pen: 0.0,
        };
        let mut out = Vec::new();
        // Large origin exercises the double-single precision path.
        push_glyph_vertices(
            &mut out,
            &[q],
            [1_000_000.0, 2_000_000.0, 0.0],
            1.0,
            [1.0; 4],
            0.0,
        );
        assert_eq!(out.len(), 4, "four stored corners per glyph");
        assert_eq!(quad_indices(0), [0, 1, 2, 0, 2, 3]);
        assert_eq!(quad_indices(3), [12, 13, 14, 12, 14, 15]);

        // Vertex 0 = BL corner (0,0) -> world origin, uv = (u_min, v_max).
        let bl = recon(&out[0]);
        assert!((bl[0] - 1_000_000.0).abs() < 1e-2 && (bl[1] - 2_000_000.0).abs() < 1e-2);
        assert_eq!(out[0].uv, [0.10, 0.40]);

        // Vertex 2 = TR corner (8,9) -> origin + (8,9), uv = (u_max, v_min).
        let tr = recon(&out[2]);
        assert!((tr[0] - 1_000_008.0).abs() < 1e-2 && (tr[1] - 2_000_009.0).abs() < 1e-2);
        assert_eq!(out[2].uv, [0.30, 0.20]);
    }

    #[test]
    fn annotation_scale_scales_corner_offsets() {
        let q = GlyphQuad {
            corners: [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]],
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
            pen: 0.0,
        };
        let mut out = Vec::new();
        push_glyph_vertices(&mut out, &[q], [0.0, 0.0, 0.0], 2.0, [1.0; 4], 0.0);
        // TR corner (10,10) at anno 2.0 -> (20, 20).
        let tr = recon(&out[2]);
        assert!((tr[0] - 20.0).abs() < 1e-4 && (tr[1] - 20.0).abs() < 1e-4);
    }

}
