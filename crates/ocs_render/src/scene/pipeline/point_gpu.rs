//! The plain points of a view, one small instance each.
//!
//! Every point of a drawing has the same glyph, so its segments go up once in
//! a uniform and an instance only says where a point is and how it looks
//! ([`PointInstance`], 40 bytes). The vertex shader makes of each segment the
//! instance `wire.wgsl` would have been given for it and expands that one, so
//! a point draws as it did when it was a wire. A relative `PDSIZE` stays a
//! share of the view's height there: each view sizes it for itself.
//!
//! A chunk of a [`PointTable`] is one buffer. Views that show the same chunk
//! in the same colours draw the same buffer.

use std::hash::{Hash, Hasher};
use std::sync::{Arc, Weak};

use document::types::Handle;
use iced::wgpu;

use super::wire_gpu::{bg_rule_of, pack_color};
use crate::entities::point::PointGlyph;
use crate::scene::convert::tessellate::plain_point_wire;
use crate::scene::pick::interaction_index::ScreenRectFrustum;
use crate::scene::point_table::{PointChunk, PointRow, PointTable, Rect};
use crate::scene::slot_table::DrawDepthMap;

/// One point. Must match `PointIn` in wire.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PointInstance {
    pub pos: [f32; 3],
    pub pos_low: [f32; 3],
    pub color: [u8; 4],
    pub draw_depth: f32,
    /// Half the line width in pixels; negative for a point that is always
    /// drawn as the dot.
    pub half_width: f32,
    /// The background rule of the colour ([`bg_rule_of`]).
    pub bg_rule: f32,
}

impl PointInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &wgpu::vertex_attr_array![
            0 => Float32x3, 1 => Float32x3, 2 => Unorm8x4, 3 => Float32x3
        ];
        wgpu::VertexBufferLayout {
            array_stride: size_of::<Self>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: ATTRS,
        }
    }
}

/// Segments the glyph uniform has room for: the largest glyph is a cross in a
/// circle in a square. Must match `Glyph` in wire.wgsl.
const GLYPH_SEGMENTS: usize = 96;

/// The segments of the dot, then those of the drawing's glyph, each as the
/// XY of its two ends from the point.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphUniform {
    /// Segments of the dot, segments of the glyph, and the glyph's size as a
    /// percentage of the view's height (0 for a size in world units).
    params: [f32; 4],
    segments: [[f32; 4]; GLYPH_SEGMENTS],
}

impl GlyphUniform {
    fn of(glyph: PointGlyph) -> Self {
        let mut out = Self {
            params: [0.0; 4],
            segments: [[0.0; 4]; GLYPH_SEGMENTS],
        };
        let mut at = 0;
        for (slot, dot) in [true, false].into_iter().enumerate() {
            let shape = plain_point_wire([0.0; 3], dot, glyph, 1.0, None);
            let first = at;
            for end in 1..shape.points.len() {
                let (a, b) = (shape.points[end - 1], shape.points[end]);
                if a[0].is_finite() && b[0].is_finite() && at < GLYPH_SEGMENTS {
                    out.segments[at] = [a[0], a[1], b[0], b[1]];
                    at += 1;
                }
            }
            out.params[slot] = (at - first) as f32;
            if let Some(marker) = shape.point_marker.as_deref() {
                out.params[2] = marker.viewport_percent;
            }
        }
        out
    }

    /// Vertices drawn for each instance: enough for either shape.
    fn vertices(&self) -> u32 {
        6 * self.params[0].max(self.params[1]) as u32
    }
}

/// What the instances of a table's styles are filled from.
struct StyleGpu {
    color: [u8; 4],
    half_width: f32,
    bg_rule: f32,
    shown: bool,
}

fn styles_of(points: &PointTable) -> Vec<StyleGpu> {
    points
        .styles()
        .iter()
        .map(|style| {
            let look = &style.look;
            let (color, bg_rule) = bg_rule_of(&look.template, look.template.color);
            StyleGpu {
                color: pack_color(color),
                half_width: half_width(points.glyph(), look),
                bg_rule,
                shown: look.template.display_visible,
            }
        })
        .collect()
}

/// The signed half-width of [`PointInstance`].
fn half_width(glyph: PointGlyph, look: &crate::scene::point_table::PointLook) -> f32 {
    let shape = plain_point_wire([0.0; 3], look.dot, glyph, look.line_weight_px, None);
    let half = shape.line_weight_px.max(0.0) * 0.5;
    // Never zero for the dot: the sign tells it.
    if look.dot {
        -half.max(1e-6)
    } else {
        half
    }
}

/// Names what [`styles_of`] gives: chunks are shared by views whose tables
/// colour them alike, whatever table they come from.
fn styles_key(styles: &[StyleGpu]) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    for style in styles {
        (
            style.color,
            style.half_width.to_bits(),
            style.bg_rule.to_bits(),
            style.shown,
        )
            .hash(&mut hasher);
    }
    hasher.finish()
}

fn instance(row: &PointRow, style: &StyleGpu, depths: &DrawDepthMap) -> PointInstance {
    let high = row.location.map(|v| v as f32);
    PointInstance {
        pos: high,
        pos_low: std::array::from_fn(|axis| (row.location[axis] - f64::from(high[axis])) as f32),
        color: style.color,
        draw_depth: depths
            .get(&row.handle.value())
            .map_or(0.0, |&[depth, _]| depth),
        half_width: style.half_width,
        bg_rule: style.bg_rule,
    }
}

fn upload(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    instances: &[PointInstance],
) -> Option<(wgpu::Buffer, u32)> {
    (!instances.is_empty()).then(|| {
        let buffer = super::gpu_upload::upload_buffer(
            device,
            queue,
            "points.instances",
            instances,
            wgpu::BufferUsages::VERTEX,
        );
        (buffer, instances.len() as u32)
    })
}

/// A chunk on the GPU.
#[derive(Debug)]
pub struct PointChunkGpu {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    bounds: Rect,
    z: [f64; 2],
}

/// The address of a chunk, the colours and the draw order it is drawn in.
type ChunkKey = (usize, u64, u64);

/// The uploaded chunks of every view, by chunk, colours and draw order.
#[derive(Default)]
pub struct PointBuffers {
    chunks: rustc_hash::FxHashMap<ChunkKey, (Weak<PointChunk>, Weak<PointChunkGpu>)>,
}

impl PointBuffers {
    fn chunk(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        chunk: &Arc<PointChunk>,
        styles: (&[StyleGpu], u64),
        depths: (&DrawDepthMap, u64),
        scratch: &mut Vec<PointInstance>,
    ) -> Option<Arc<PointChunkGpu>> {
        let key = (Arc::as_ptr(chunk) as usize, styles.1, depths.1);
        // A live source at this address is this very chunk.
        if let Some(held) = self
            .chunks
            .get(&key)
            .filter(|(source, _)| source.strong_count() > 0)
            .and_then(|(_, held)| held.upgrade())
        {
            return Some(held);
        }
        scratch.clear();
        scratch.extend(chunk.live().filter_map(|row| {
            let style = &styles.0[row.style as usize];
            style.shown.then(|| instance(row, style, depths.0))
        }));
        let (buffer, count) = upload(device, queue, scratch)?;
        let uploaded = Arc::new(PointChunkGpu {
            buffer,
            count,
            bounds: chunk.bounds(),
            z: chunk.z_range(),
        });
        self.chunks
            .insert(key, (Arc::downgrade(chunk), Arc::downgrade(&uploaded)));
        Some(uploaded)
    }

    /// Forgets the chunks no view holds any more.
    pub fn prune(&mut self) {
        self.chunks
            .retain(|_, (source, held)| source.strong_count() > 0 && held.strong_count() > 0);
    }
}

/// The highlighted points of a view in one colour, and what they were made of.
#[derive(Default)]
struct Highlight {
    key: Option<[u64; 5]>,
    drawn: Option<(wgpu::Buffer, u32)>,
}

/// The points one pipeline slot draws.
#[derive(Default)]
pub struct PointPass {
    /// `(content, draw order)` of the chunks held.
    key: Option<(u64, u64)>,
    chunks: Vec<Arc<PointChunkGpu>>,
    /// The chunks in view, by number.
    visible: Vec<u32>,
    glyph: Option<(PointGlyph, u32, wgpu::BindGroup, wgpu::Buffer)>,
    selected: Highlight,
    hovered: Highlight,
}

/// What a highlight is drawn from: the handles, the generation that names
/// them, and the colour.
pub struct HighlightSource<'a> {
    pub handles: &'a rustc_hash::FxHashSet<Handle>,
    pub except: Option<&'a rustc_hash::FxHashSet<Handle>>,
    pub generation: [u64; 2],
    pub color: Option<[f32; 4]>,
}

impl PointPass {
    pub fn glyph_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        super::shared_bind_group_layout(
            device,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("points.glyph.bind_group_layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(size_of::<GlyphUniform>() as u64),
                    },
                    count: None,
                }],
            },
        )
    }

    /// Bring the uploads up to `points`. Nothing is done for the content the
    /// slot already holds.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        shared: &mut PointBuffers,
        points: &PointTable,
        depths: (&DrawDepthMap, u64),
    ) {
        let key = (points.content_gen(), depths.1);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);
        if points.is_empty() {
            *self = Self {
                key: self.key,
                ..Self::default()
            };
            return;
        }
        let glyph = points.glyph();
        if self.glyph.as_ref().is_none_or(|(held, ..)| *held != glyph) {
            let uniform = GlyphUniform::of(glyph);
            let buffer = super::gpu_upload::upload_buffer(
                device,
                queue,
                "points.glyph",
                &[uniform],
                wgpu::BufferUsages::UNIFORM,
            );
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("points.glyph.bind_group"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            self.glyph = Some((glyph, uniform.vertices(), bind_group, buffer));
        }
        let styles = styles_of(points);
        let styles_key = styles_key(&styles);
        let mut scratch = Vec::new();
        self.chunks = points
            .chunks()
            .iter()
            .filter_map(|chunk| {
                shared.chunk(
                    device,
                    queue,
                    chunk,
                    (&styles, styles_key),
                    depths,
                    &mut scratch,
                )
            })
            .collect();
    }

    /// Choose the chunks a view of `size` pixels shows.
    pub fn cull(
        &mut self,
        points: &PointTable,
        view_rot: glam::Mat4,
        eye: glam::DVec3,
        size: [u32; 2],
    ) {
        self.visible.clear();
        if self.chunks.is_empty() {
            return;
        }
        let bounds = iced::Rectangle {
            x: 0.0,
            y: 0.0,
            width: size[0].max(1) as f32,
            height: size[1].max(1) as f32,
        };
        // The glyph past the edge, and the widest line.
        let world = points.reach(0.0);
        let px = points.reach_px(bounds.height, true) as f32 + 64.0;
        let frustum = ScreenRectFrustum::new(
            [-px, -px, bounds.width + px, bounds.height + px],
            view_rot,
            eye,
            bounds,
        );
        self.visible
            .extend(self.chunks.iter().enumerate().filter_map(|(at, chunk)| {
                let ([x0, y0, x1, y1], [z0, z1]) = (chunk.bounds, chunk.z);
                frustum
                    .aabb_intersects(
                        [x0 - world, y0 - world, z0 - world],
                        [x1 + world, y1 + world, z1 + world],
                    )
                    .then_some(at as u32)
            }));
    }

    /// Bring the highlight overlays up to date, each only when what it is
    /// made of changed.
    pub fn prepare_highlights(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        points: &PointTable,
        depths: (&DrawDepthMap, u64),
        selected: HighlightSource<'_>,
        hovered: HighlightSource<'_>,
    ) {
        for (held, source) in [(&mut self.selected, selected), (&mut self.hovered, hovered)] {
            let color = source.color.map(pack_color);
            let key = [
                points.content_gen(),
                depths.1,
                source.generation[0],
                source.generation[1],
                color.map_or(0, |color| 1 << 32 | u64::from(u32::from_le_bytes(color))),
            ];
            if held.key == Some(key) {
                continue;
            }
            held.key = Some(key);
            held.drawn = None;
            let Some(color) = color.filter(|_| !points.is_empty()) else {
                continue;
            };
            let styles = styles_of(points);
            let mut instances = Vec::new();
            let mut add = |row: &PointRow| {
                if source
                    .except
                    .is_some_and(|except| except.contains(&row.handle))
                {
                    return;
                }
                let style = &styles[row.style as usize];
                if style.shown {
                    instances.push(PointInstance {
                        color,
                        bg_rule: 0.0,
                        ..instance(row, style, depths.0)
                    });
                }
            };
            // The set can name every object of the drawing, or a few of a
            // large table.
            if source.handles.len() < points.len() {
                source
                    .handles
                    .iter()
                    .filter_map(|handle| points.row(handle))
                    .for_each(&mut add);
            } else {
                points
                    .rows()
                    .filter(|row| source.handles.contains(&row.handle))
                    .for_each(&mut add);
            }
            held.drawn = upload(device, queue, &instances);
        }
    }

    pub fn has_highlights(&self) -> bool {
        self.selected.drawn.is_some() || self.hovered.drawn.is_some()
    }

    /// Draw the points in view. The frame's own bind group is set already.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline) {
        let Some((_, vertices, bind_group, _)) = self.glyph.as_ref() else {
            return;
        };
        if self.visible.is_empty() || *vertices == 0 {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, bind_group, &[]);
        for &at in &self.visible {
            if let Some(chunk) = self.chunks.get(at as usize) {
                pass.set_vertex_buffer(0, chunk.buffer.slice(..));
                pass.draw(0..*vertices, 0..chunk.count);
            }
        }
    }

    /// Draw the selected and the hovered points over the frame.
    pub fn draw_highlights(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        pipeline: &wgpu::RenderPipeline,
    ) {
        let Some((_, vertices, bind_group, _)) = self.glyph.as_ref() else {
            return;
        };
        if !self.has_highlights() || *vertices == 0 {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(1, bind_group, &[]);
        for (buffer, count) in [&self.selected, &self.hovered]
            .into_iter()
            .filter_map(|held| held.drawn.as_ref())
        {
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw(0..*vertices, 0..*count);
        }
    }

    /// The device buffers held, for the memory report.
    pub fn buffers(&self) -> impl Iterator<Item = &wgpu::Buffer> {
        self.chunks
            .iter()
            .map(|chunk| &chunk.buffer)
            .chain(self.glyph.iter().map(|(.., buffer)| buffer))
            .chain(
                [&self.selected, &self.hovered]
                    .into_iter()
                    .filter_map(|held| held.drawn.as_ref().map(|(buffer, _)| buffer)),
            )
    }
}
