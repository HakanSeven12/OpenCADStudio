// Image GPU buffers — renders raster images as textured quads.
//
// Group 1 bindings per image:
//   binding 0 — texture_2d<f32>   (RGBA image texture)
//   binding 1 — sampler           (bilinear; nearest magnification for raster images)
//   binding 2 — ImageParams       (opacity uniform, 16 bytes)

use crate::scene::model::image_cut::{keep_side, push_fan};
use crate::scene::model::image_model::{ImageModel, ImageQuadVertex};
use iced::wgpu;
use std::sync::Arc;

// ── Vertex ────────────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ImageVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub pos_low: [f32; 3],
}

impl ImageVertex {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageVertex, pos) as u64,
                shader_location: 0,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageVertex, uv) as u64,
                shader_location: 1,
                format: wgpu::VertexFormat::Float32x2,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageVertex, pos_low) as u64,
                shader_location: 2,
                format: wgpu::VertexFormat::Float32x3,
            },
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ImageVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: ATTRS,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ImageInstance {
    pub translation: [f32; 3],
    pub translation_low: [f32; 3],
    pub draw_depth: f32,
    pub _pad: [f32; 3],
}

impl ImageInstance {
    pub fn layout<'a>() -> wgpu::VertexBufferLayout<'a> {
        const ATTRS: &[wgpu::VertexAttribute] = &[
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageInstance, translation) as u64,
                shader_location: 3,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageInstance, translation_low) as u64,
                shader_location: 4,
                format: wgpu::VertexFormat::Float32x3,
            },
            wgpu::VertexAttribute {
                offset: std::mem::offset_of!(ImageInstance, draw_depth) as u64,
                shader_location: 5,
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

// ── Uniform ───────────────────────────────────────────────────────────────

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ImageParams {
    opacity: f32,
    /// Signed draw-order depth (-1,1); applied as a clip-z bias in the shader
    /// so the raster orders against other entity types. 0.0 = neutral.
    draw_depth: f32,
    /// 1.0 when pixel alpha applies, 0.0 when pixels draw opaque.
    use_alpha: f32,
    _pad: f32,
} // 16 bytes

// ── Per-image GPU handle ──────────────────────────────────────────────────

pub struct ImageGpu {
    pub vertex_buffer: wgpu::Buffer,
    pub instance_buffer: Arc<wgpu::Buffer>,
    /// Number of triangle vertices in `vertex_buffer` — 6 for a plain quad, or
    /// more when the raster is clipped to a triangulated polygon.
    pub vertex_count: u32,
    pub instance_count: u32,
    pub bind_group: wgpu::BindGroup,
    source_level: (usize, u32),
    _texture: Arc<wgpu::Texture>,
    _sampler: Arc<wgpu::Sampler>,
    _params_buf: Arc<wgpu::Buffer>,
}

// Orthophotos have a whole-image preview and, on zoom, a separately
// decoded region. Only the preview has uniform texel spacing over the quad.
const OVERVIEW_SIDE: u32 = 512;

fn large_ecw(model: &ImageModel) -> bool {
    model.width.max(model.height) >= 2 * OVERVIEW_SIDE
        && std::path::Path::new(&model.file_path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ecw"))
}

// A floating viewport uses smooth filtering even for attached rasters.
// Restrict the extra work to large TIFFs that are not kept resident.
fn viewport_tiff(model: &ImageModel) -> bool {
    u64::from(model.width) * u64::from(model.height) >= 2 * 1024 * 1024
        && model.entity.is_some()
        && std::path::Path::new(&model.file_path)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff"))
}

/// First mip the viewport needs, or `None` for a placement outside its pan
/// margin. Use the same cropped projection and physical pixels as the render
/// target. A perspective view, a packed detail atlas or a tiled upload keeps
/// the original chain.
fn first_mip(
    model: &ImageModel,
    view: glam::Mat4,
    eye: glam::DVec3,
    size: [u32; 2],
    limit: u32,
    active_viewport: bool,
) -> Option<u32> {
    if !(large_ecw(model) || (active_viewport && viewport_tiff(model)))
        || view.row(3) != glam::Vec4::W
        || size.contains(&0)
    {
        return Some(0);
    }
    let half = glam::DVec2::from_array(size.map(f64::from)) * 0.5;
    let view = view.as_dmat4();
    let project = |i: usize| {
        let world = super::super::split_sum(model.corners[i], model.corners_low[i]);
        let relative = glam::DVec3::from_array(world) - eye;
        view.transform_point3(relative).truncate() * half
    };
    let points: [_; 4] = std::array::from_fn(project);
    if !points.iter().all(|p| p.is_finite()) {
        return Some(0);
    }
    let edge = half * (1.0 + 2.0 * f64::from(super::OFFSCREEN_MARGIN_FRAC));
    for axis in 0..2 {
        if points.iter().all(|p| p[axis] < -edge[axis])
            || points.iter().all(|p| p[axis] > edge[axis])
        {
            return None;
        }
    }
    let (mut width, mut height) = (model.width, model.height);
    if model.atlas.is_some() || width.max(height) > limit {
        return Some(0);
    }

    // Leave room for trilinear filtering on both axes. Rotation, skew and
    // partial visibility must not make a long edge look shorter.
    let u = (points[1] - points[0]).length() * 1.25;
    let v = (points[3] - points[0]).length() * 1.25;
    let mut level = 0;
    while width.max(height) / 2 >= OVERVIEW_SIDE
        && f64::from(width / 2) >= u
        && f64::from(height / 2) >= v
    {
        width /= 2;
        height /= 2;
        level += 1;
    }
    Some(level)
}

impl super::Pipeline {
    pub(in crate::scene) fn sync_images(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        images: &Arc<Vec<ImageModel>>,
        uniforms: &super::Uniforms,
        size: [u32; 2],
        active_viewport: bool,
    ) {
        if images.is_empty() {
            self.gpu_images.clear();
            self.cached_image_source = None;
            return;
        }
        let eye = super::super::split_sum(uniforms.eye_high, uniforms.eye_low);
        let limit = device.limits().max_texture_dimension_2d;
        let cached = self
            .cached_image_source
            .as_ref()
            .filter(|(source, _)| Arc::ptr_eq(source, images))
            .map(|(_, previous)| previous);
        let levels: Vec<_> = images
            .iter()
            .enumerate()
            .map(|(i, m)| {
                let first = first_mip(m, uniforms.view_rot, eye.into(), size, limit, active_viewport)?;
                // A finer texture already contains all the coarser levels.
                // Keep it on zoom-out while this placement remains in view.
                // On zoom-in skip an intermediate upload for the next tick.
                if active_viewport && viewport_tiff(m) {
                    if let Some(old) = cached.and_then(|previous| previous[i]) {
                        return Some(if old <= first { old } else { first.saturating_sub(1) });
                    }
                }
                Some(first)
            })
            .collect();
        if cached == Some(&levels) {
            return;
        }
        // Release obsolete levels before allocating their replacements. Keep
        // shared tiles alive so the weak cache still hits when panning.
        if !self.gpu_images.is_empty() {
            let needed: rustc_hash::FxHashSet<_> = images
                .iter()
                .zip(&levels)
                .filter_map(|(model, &level)| {
                    level.map(|first| (Arc::as_ptr(&model.pixels) as usize, first))
                })
                .collect();
            self.gpu_images
                .retain(|image| needed.contains(&image.source_level));
        }
        self.gpu_images =
            ImageGpu::with_levels(device, queue, images, &self.image_bgl1, |i| levels[i]);
        self.cached_image_source = Some((Arc::clone(images), levels));
    }
}

impl ImageGpu {
    pub(super) fn gpu_bytes<'a>(
        &'a self,
        counter: &mut super::gpu_memory::ResourceCounter<'a>,
    ) -> u64 {
        counter.buffer(&self.vertex_buffer)
            + counter.buffer(&self.instance_buffer)
            + counter.buffer(&self._params_buf)
            + counter.texture(&self._texture)
    }

    pub fn from_models(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        models: &[ImageModel],
        bgl1: &wgpu::BindGroupLayout,
    ) -> Vec<Self> {
        Self::with_levels(device, queue, models, bgl1, |_| Some(0))
    }

    fn with_levels(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        models: &[ImageModel],
        bgl1: &wgpu::BindGroupLayout,
        level_for: impl Fn(usize) -> Option<u32>,
    ) -> Vec<Self> {
        let mut slots = rustc_hash::FxHashMap::default();
        let mut groups: Vec<(Vec<&ImageModel>, u32)> = Vec::new();
        // Back to front: an image's see-through pixels (a PDF page's paper)
        // blend over what lies under it only when that is drawn first; the
        // depth test alone would leave it out wherever the upper one drew.
        let mut order: Vec<(usize, &ImageModel)> = models.iter().enumerate().collect();
        order.sort_by(|a, b| a.1.draw_depth.total_cmp(&b.1.draw_depth));
        for (index, model) in order {
            let Some(level) = level_for(index) else {
                continue;
            };
            // A copy that a clipped block cuts is drawn alone: each has a cut of
            // its own.
            let key = model
                .render_instance
                .filter(|_| !model.is_cut())
                .map(|instance| (true, instance.source_id))
                .unwrap_or((false, index as u64));
            let slot = *slots.entry(key).or_insert_with(|| {
                let slot = groups.len();
                groups.push((Vec::new(), level));
                slot
            });
            // Translated instances share the finest visible level.
            let (group, first) = &mut groups[slot];
            group.push(model);
            *first = (*first).min(level);
        }
        if groups.is_empty() {
            return Vec::new();
        }
        let sampler = |mag_filter| {
            Arc::new(device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("image.sampler"),
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                address_mode_w: wgpu::AddressMode::ClampToEdge,
                mag_filter,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }))
        };
        // Raster images show square pixels when magnified.
        let smooth = sampler(wgpu::FilterMode::Linear);
        let pixelated = sampler(wgpu::FilterMode::Nearest);
        groups
            .into_iter()
            .flat_map(|(group, first)| {
                let sampler = if group.first().is_some_and(|m| m.pixelated) {
                    &pixelated
                } else {
                    &smooth
                };
                Self::new(device, queue, &group, bgl1, sampler, first)
            })
            .collect()
    }

    fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        models: &[&ImageModel],
        bgl1: &wgpu::BindGroupLayout,
        sampler: &Arc<wgpu::Sampler>,
        first: u32,
    ) -> Vec<Self> {
        let Some(&model) = models.first() else {
            return Vec::new();
        };
        if model.pixels.is_empty() || model.width == 0 || model.height == 0 {
            return Vec::new();
        }

        let limit = device.limits().max_texture_dimension_2d.max(1);
        let x_tiles = tile_ranges(model.width, limit);
        let y_tiles = tile_ranges(model.height, limit);
        let base = model
            .render_instance
            .map_or([0.0; 3], |instance| instance.translation);
        let instances: Vec<ImageInstance> = models
            .iter()
            .map(|model| {
                let translation = model
                    .render_instance
                    .map_or([0.0; 3], |instance| instance.translation);
                let delta = [
                    translation[0] - base[0],
                    translation[1] - base[1],
                    translation[2] - base[2],
                ];
                let high = delta.map(|value| value as f32);
                ImageInstance {
                    translation: high,
                    translation_low: [
                        (delta[0] - high[0] as f64) as f32,
                        (delta[1] - high[1] as f64) as f32,
                        (delta[2] - high[2] as f64) as f32,
                    ],
                    draw_depth: model.draw_depth + super::mesh_gpu::backdrop_order(model.backdrop),
                    _pad: [0.0; 3],
                }
            })
            .collect();
        let instance_buffer = Arc::new(super::gpu_upload::upload_buffer(
            device,
            queue,
            "image.instances",
            &instances,
            wgpu::BufferUsages::VERTEX,
        ));
        let params = ImageParams {
            opacity: model.opacity.clamp(0.0, 1.0),
            draw_depth: 0.0,
            use_alpha: if model.use_alpha { 1.0 } else { 0.0 },
            _pad: 0.0,
        };
        let params_buf = Arc::new(super::gpu_upload::upload_buffer(
            device,
            queue,
            "image.params",
            std::slice::from_ref(&params),
            wgpu::BufferUsages::UNIFORM,
        ));

        let shown = model.shown_triangles();
        let mut output = Vec::with_capacity(x_tiles.len() * y_tiles.len());
        for y in &y_tiles {
            for x in &x_tiles {
                let verts = tile_vertices(model, &shown, *x, *y);
                if verts.is_empty() {
                    continue;
                }

                let width = x.data_end - x.data_start;
                let height = y.data_end - y.data_start;
                let tex_label = format!(
                    "image.texture:{}:{}:{}",
                    model.file_path, x.content_start, y.content_start
                );
                let texture = tile_texture(
                    device,
                    queue,
                    model,
                    [x.data_start, y.data_start, width, height],
                    first,
                    &tex_label,
                );
                let tex_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("image.bind_group1"),
                    layout: bgl1,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&tex_view),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::Sampler(sampler),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: params_buf.as_entire_binding(),
                        },
                    ],
                });
                let vertex_buffer = super::gpu_upload::upload_buffer(
                    device,
                    queue,
                    "image.vbuf",
                    &verts,
                    wgpu::BufferUsages::VERTEX,
                );
                output.push(Self {
                    vertex_buffer,
                    instance_buffer: Arc::clone(&instance_buffer),
                    vertex_count: verts.len() as u32,
                    instance_count: instances.len() as u32,
                    bind_group,
                    source_level: (Arc::as_ptr(&model.pixels) as usize, first),
                    _texture: texture,
                    _sampler: Arc::clone(sampler),
                    _params_buf: Arc::clone(&params_buf),
                });
            }
        }
        output
    }
}

/// Viewports requesting the same tile and first mip share one texture (#3225).
type TileKey = (usize, [u32; 4], u32);
type MipChain = Vec<(u32, u32, Arc<Vec<u8>>)>;

// Returning to the whole map must not filter every full-size source again.
// Keep only small CPU previews, bounded across all drawings on this thread.
const PREVIEW_CACHE_BYTES: usize = 64 << 20;

struct TileEntry {
    pixels: std::sync::Weak<Vec<u8>>,
    owner: wgpu::Device,
    texture: std::sync::Weak<wgpu::Texture>,
    // Keep small ordinary tiles with their pixels. Large tiles and ECW
    // levels are held only while a drawing slot still needs them.
    _resident: Option<Arc<wgpu::Texture>>,
    preview: Option<MipChain>,
}

// Per thread: wgpu handles are not `Sync` on wasm32, and rendering happens on
// one thread anyway.
thread_local! {
    static TILES: std::cell::RefCell<rustc_hash::FxHashMap<TileKey, TileEntry>> =
        Default::default();
}

/// Forget every tile indexed by this thread, and say how many entries there
/// were. A texture some slot still draws stays alive through that slot.
pub fn release_tile_cache() -> usize {
    TILES.with_borrow_mut(|tiles| {
        let count = tiles.len();
        tiles.clear();
        count
    })
}

/// How many tile entries this thread indexes.
pub fn tile_cache_len() -> usize {
    TILES.with_borrow(|tiles| tiles.len())
}

/// The texture for one tile (`[x, y, width, height]` in pixels) of `model`.
fn tile_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    model: &ImageModel,
    tile: [u32; 4],
    first: u32,
    label: &str,
) -> Arc<wgpu::Texture> {
    let key = (Arc::as_ptr(&model.pixels) as usize, tile, first);
    TILES.with_borrow_mut(|tiles| {
        if let Some(entry) = tiles.get(&key) {
            if entry.pixels.strong_count() > 0 && entry.owner == *device {
                if let Some(texture) = entry.texture.upgrade() {
                    return texture;
                }
            }
        }
        tiles.retain(|_, entry| {
            entry.pixels.strong_count() > 0
                && (entry.texture.strong_count() > 0 || entry.preview.is_some())
                && entry.owner == *device
        });
        let levels = tiles
            .remove(&key)
            .and_then(|entry| entry.preview)
            .unwrap_or_else(|| mip_chain(&model.pixels, model.width, tile, first));
        let (width, height, _) = levels[0];
        let texture = texture_of_levels(device, queue, &levels, label);
        let preview = if first > 0 && width.max(height) <= OVERVIEW_SIDE {
            let bytes = tiles
                .values()
                .filter_map(|entry| entry.preview.as_ref())
                .chain(std::iter::once(&levels))
                .flatten()
                .map(|(_, _, rgba)| rgba.len())
                .sum::<usize>();
            (bytes <= PREVIEW_CACHE_BYTES).then_some(levels)
        } else {
            None
        };
        let texture = Arc::new(texture);
        tiles.insert(
            key,
            TileEntry {
                pixels: Arc::downgrade(&model.pixels),
                owner: device.clone(),
                texture: Arc::downgrade(&texture),
                _resident: (!large_ecw(model) && tile[2].saturating_mul(tile[3]) < 2 * 1024 * 1024)
                    .then(|| Arc::clone(&texture)),
                preview,
            },
        );
        texture
    })
}

pub(super) fn mipped_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixels: &Arc<Vec<u8>>,
    [width, height]: [u32; 2],
    label: &str,
) -> wgpu::Texture {
    texture_of_levels(device, queue, &mip_chain(pixels, width, [0, 0, width, height], 0), label)
}

fn texture_of_levels(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    levels: &MipChain,
    label: &str,
) -> wgpu::Texture {
    let (width, height, _) = levels[0];
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (level, (w, h, data)) in levels.iter().enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(*h),
            },
            wgpu::Extent3d {
                width: *w,
                height: *h,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

#[derive(Clone, Copy)]
struct TileRange {
    content_start: u32,
    content_end: u32,
    data_start: u32,
    data_end: u32,
}

/// Build the same mip pyramid as a full upload. The levels before `first`
/// are needed only to compute the next level. Let them go as we descend.
fn mip_chain(
    pixels: &Arc<Vec<u8>>,
    stride: u32,
    [x0, y0, mut w, mut h]: [u32; 4],
    first: u32,
) -> MipChain {
    // A whole image already has tightly packed rows. A tile with a gutter
    // needs its own contiguous copy before upload.
    let mut current =
        if x0 == 0 && y0 == 0 && w == stride && pixels.len() == w as usize * h as usize * 4 {
            Arc::clone(pixels)
        } else {
            let mut tile = Vec::with_capacity(w as usize * h as usize * 4);
            for y in y0..y0 + h {
                let start = (y as usize * stride as usize + x0 as usize) * 4;
                tile.extend_from_slice(&pixels[start..start + w as usize * 4]);
            }
            Arc::new(tile)
        };
    let mut levels = Vec::new();
    let mut level = 0;
    loop {
        if level >= first {
            levels.push((w, h, Arc::clone(&current)));
        }
        if w == 1 && h == 1 {
            break;
        }
        current = Arc::new(half_rgba(&current, w as usize, h as usize));
        w = (w / 2).max(1);
        h = (h / 2).max(1);
        level += 1;
    }
    levels
}

fn half_rgba(pixels: &[u8], width: usize, height: usize) -> Vec<u8> {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = vec![0; 4 * w * h];
    let pixels = pixels.as_chunks::<4>().0;
    let row = |(y, dst): (usize, &mut [u8])| {
        let start = 2 * y * width;
        let end = (2 * y + 1).min(height - 1) * width;
        let top = &pixels[start..start + width];
        let bottom = &pixels[end..end + width];
        if width == 1 {
            dst.copy_from_slice(&mip_texel([top[0], top[0], bottom[0], bottom[0]]));
            return;
        }
        for ((out, a), b) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(top.as_chunks::<2>().0)
            .zip(bottom.as_chunks::<2>().0)
        {
            *out = mip_texel([a[0], a[1], b[0], b[1]]);
        }
    };
    // A row pair reads only the preceding level. Split large reductions
    // across the existing worker pool and finish the small tail locally.
    #[cfg(not(target_arch = "wasm32"))]
    if w * h >= 256 * 256 && h >= 8 {
        use rayon::prelude::*;
        out.par_chunks_mut(w * 4)
            .with_min_len(8)
            .enumerate()
            .for_each(row);
        return out;
    }
    out.chunks_mut(w * 4).enumerate().for_each(row);
    out
}

/// Keep fine lines on transparent underlays. For mixed alpha the last
/// most opaque texel wins. Otherwise average the four colours, rounding up
/// at the half as in the original filter.
#[inline]
fn mip_texel([a, b, c, d]: [[u8; 4]; 4]) -> [u8; 4] {
    if a[3] == b[3] && a[3] == c[3] && a[3] == d[3] {
        let avg =
            |i: usize| ((a[i] as u16 + b[i] as u16 + c[i] as u16 + d[i] as u16 + 2) / 4) as u8;
        [avg(0), avg(1), avg(2), a[3]]
    } else {
        [b, c, d].into_iter().fold(a, |best, px| if px[3] >= best[3] { px } else { best })
    }
}

fn tile_ranges(size: u32, limit: u32) -> Vec<TileRange> {
    if size <= limit {
        return vec![TileRange {
            content_start: 0,
            content_end: size,
            data_start: 0,
            data_end: size,
        }];
    }
    let gutter = u32::from(limit > 2);
    let content_size = (limit - gutter * 2).max(1);
    let mut ranges = Vec::new();
    let mut start = 0;
    while start < size {
        let end = start.saturating_add(content_size).min(size);
        ranges.push(TileRange {
            content_start: start,
            content_end: end,
            data_start: start.saturating_sub(gutter),
            data_end: end.saturating_add(gutter).min(size),
        });
        start = end;
    }
    ranges
}

/// The part of `shown`, triangles of `model`, that a tile of its texture draws.
fn tile_vertices(
    model: &ImageModel,
    shown: &[ImageQuadVertex],
    x: TileRange,
    y: TileRange,
) -> Vec<ImageVertex> {
    let whole = x.content_start == 0
        && x.content_end == model.width
        && y.content_start == 0
        && y.content_end == model.height;
    let vertex = |vertex: &ImageQuadVertex| ImageVertex {
        pos: vertex.pos,
        uv: vertex.uv,
        pos_low: vertex.pos_low,
    };
    if whole {
        return shown.iter().map(vertex).collect();
    }

    // Which way along an axis of the picture the tile lies from each border.
    let bounds = [
        (0, x.content_start as f32 / model.width as f32, 1.0),
        (0, x.content_end as f32 / model.width as f32, -1.0),
        (1, y.content_start as f32 / model.height as f32, 1.0),
        (1, y.content_end as f32 / model.height as f32, -1.0),
    ];
    let mut inside = Vec::new();
    for triangle in shown.as_chunks::<3>().0 {
        let mut polygon = triangle.to_vec();
        for (axis, boundary, inward) in bounds {
            polygon = keep_side(&polygon, |vertex| {
                f64::from((vertex.uv[axis] - boundary) * inward)
            });
        }
        push_fan(&polygon, &mut inside);
    }

    let data_width = (x.data_end - x.data_start) as f32;
    let data_height = (y.data_end - y.data_start) as f32;
    let mut output: Vec<ImageVertex> = inside.iter().map(vertex).collect();
    for vertex in &mut output {
        vertex.uv = [
            ((vertex.uv[0] * model.width as f32 - x.data_start as f32) / data_width)
                .clamp(0.0, 1.0),
            ((vertex.uv[1] * model.height as f32 - y.data_start as f32) / data_height)
                .clamp(0.0, 1.0),
        ];
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::{DVec3, Mat4, Vec3};

    fn photo(rect: [f64; 4]) -> ImageModel {
        let mut model = ImageModel::from_rgba_rect(vec![255; 4], 1, 1, rect).unwrap();
        model.file_path = "tile.EcW".into();
        model.pixelated = true;
        model.width = 4096;
        model.height = 4096;
        model
    }

    /// Where a survey puts the corner of a picture.
    const E: f64 = 500_000.0;
    const N: f64 = 6_900_000.0;

    fn place(vertex: &ImageVertex) -> [f64; 2] {
        let [x, y, _] = super::super::super::split_sum(vertex.pos, vertex.pos_low);
        [x - E, y - N]
    }

    /// The tiles of a large picture meet where their pixels do. A coordinate of
    /// a survey in single precision is up to half a metre off.
    #[test]
    fn tiles_meet_at_the_coordinates_of_a_survey() {
        let model = photo([E, N, E + 200.0, N + 200.0]);
        for tile in tile_ranges(4096, 1500) {
            let drawn = tile_vertices(&model, &model.verts, tile, tile);
            let reach = |axis: usize| {
                let along = drawn.iter().map(|vertex| place(vertex)[axis]);
                along.fold([f64::MAX, f64::MIN], |[low, high], v| [low.min(v), high.max(v)])
            };
            let [from, to] = [tile.content_start, tile.content_end]
                .map(|pixel| f64::from(pixel) / 4096.0 * 200.0);
            for (found, expected) in [(reach(0), [from, to]), (reach(1), [200.0 - to, 200.0 - from])]
            {
                for k in 0..2 {
                    assert!((found[k] - expected[k]).abs() < 1e-3, "{found:?} {expected:?}");
                }
            }
        }
    }

    #[test]
    fn whole_image_upload_shares_the_source_and_skips_only_finer_mips() {
        let pixels = Arc::new((0..17 * 13 * 4).map(|i| (i * 43) as u8).collect());
        let tile = [0, 0, 17, 13];
        let full = mip_chain(&pixels, 17, tile, 0);
        assert!(Arc::ptr_eq(&pixels, &full[0].2));
        for first in 1..full.len() {
            let partial = mip_chain(&pixels, 17, tile, first as u32);
            assert_eq!(partial, full[first..]);
        }
    }

    #[test]
    fn mip_filter_preserves_alpha_ties_rounding_and_short_axes() {
        // With equal alpha, round channels up at the half. With different
        // alpha, the last most opaque pixel wins, including ties.
        let px = [
            [1, 0, 255, 7],
            [2, 1, 255, 7],
            [3, 0, 255, 7],
            [4, 1, 254, 7],
        ];
        assert_eq!(mip_texel(px), [3, 1, 255, 7]);
        let mut mixed = px;
        mixed[0][3] = 128;
        mixed[2][3] = 128;
        assert_eq!(mip_texel(mixed), mixed[2]);
        let line = [px[0], px[1], px[2], px[3], [0; 4]].concat();
        for (w, h) in [(1, 5), (5, 1)] {
            let reduced = half_rgba(&line, w, h);
            assert_eq!(reduced, [2, 1, 255, 7, 4, 1, 255, 7]);
        }
    }

    #[test]
    fn strided_mip_rows_match_the_reference_filter_on_odd_images() {
        let (w, h) = (527usize, 515usize);
        let stride = w + 9;
        let pixels = Arc::new(
            (0..stride * (h + 3))
                .flat_map(|i| {
                    let alpha = if i % 11 == 0 { 0 } else { 255 };
                    [i as u8, (i / 9) as u8, (i * 31) as u8, alpha]
                })
                .collect::<Vec<_>>(),
        );
        let tile = [3, 2, w as u32, h as u32];
        let levels = mip_chain(&pixels, stride as u32, tile, 0);
        let at = |x: usize, y: usize| {
            let start = 4 * ((y + 2) * stride + x + 3);
            &pixels[start..start + 4]
        };
        let (nw, nh, reduced) = &levels[1];
        assert_eq!((*nw, *nh), (263, 257));
        for y in 0..h / 2 {
            for x in 0..w / 2 {
                let (u, v) = (x * 2, y * 2);
                let block = [at(u, v), at(u + 1, v), at(u, v + 1), at(u + 1, v + 1)];
                let i = (y * (w / 2) + x) * 4;
                let output = &reduced[i..i + 4];
                if block.iter().all(|p| p[3] == block[0][3]) {
                    for channel in 0..4 {
                        let sum: u32 = block.iter().map(|p| p[channel] as u32).sum();
                        assert_eq!(output[channel], ((sum + 2) / 4) as u8);
                    }
                } else {
                    let max = block.iter().map(|p| p[3]).max().unwrap();
                    assert_eq!(
                        output,
                        block.into_iter().rev().find(|p| p[3] == max).unwrap()
                    );
                }
            }
        }
        assert_eq!(mip_chain(&pixels, stride as u32, tile, 2), levels[2..]);
    }

    #[test]
    fn large_tiff_uses_the_projected_resolution_and_restores_full_detail() {
        let mut model = photo([-1., -1., 1., 1.]);
        model.entity = Some(document::Handle::new(1));
        model.pixelated = false;
        let level = |m: &ImageModel, size, limit| {
            first_mip(m, Mat4::IDENTITY, DVec3::ZERO, size, limit, true)
        };
        for path in ["map.TIF", "map.TiFf"] {
            model.file_path = path.into();
            assert_eq!(level(&model, [256; 2], 8192), Some(3));
            assert_eq!(
                first_mip(&model, Mat4::IDENTITY, DVec3::ZERO, [256; 2], 8192, false),
                Some(0)
            );
            assert_eq!(level(&model, [256, 1500], 8192), Some(1));
            assert_eq!(level(&model, [4096; 2], 8192), Some(0));
            assert_eq!(level(&model, [256; 2], 2048), Some(0));
            assert_eq!(level(&model, [0; 2], 8192), Some(0));
        }
        model.entity = None;
        assert_eq!(level(&model, [256; 2], 8192), Some(0));
        model.entity = Some(document::Handle::new(1));
        model.width = 1024;
        model.height = 1024;
        assert_eq!(level(&model, [256; 2], 8192), Some(0));
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn tiff_zoom_returns_to_source_pixels_and_drops_unused_textures() {
        use super::super::{gpu_tests::test_device, Pipeline, Uniforms};
        let (device, queue) = test_device();
        let mut slot = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let mut image = photo([-1., -1., 1., 1.]);
        image.file_path = "map.tif".into();
        image.entity = Some(document::Handle::new(1));
        image.pixelated = false;
        image.width = 2048;
        image.height = 1024;
        image.pixels = Arc::new(vec![255; 2048 * 1024 * 4]);
        let images = Arc::new(vec![image]);
        let mut uniforms: Uniforms = bytemuck::Zeroable::zeroed();
        uniforms.view_rot = Mat4::IDENTITY;
        slot.sync_images(&device, &queue, &images, &uniforms, [160; 2], true);
        let preview = &slot.gpu_images[0]._texture;
        assert_eq!((preview.width(), preview.height()), (512, 256));
        let preview = Arc::downgrade(preview);
        // The intermediate level would suffice, but a second zoom-in
        // should not have to upload the same image again.
        slot.sync_images(&device, &queue, &images, &uniforms, [350; 2], true);
        assert!(preview.upgrade().is_none());
        assert_eq!(slot.gpu_images[0]._texture.width(), 2048);
        slot.sync_images(&device, &queue, &images, &uniforms, [2048; 2], true);
        let detail = &slot.gpu_images[0]._texture;
        assert_eq!((detail.width(), detail.height()), (2048, 1024));
        let detail = Arc::downgrade(detail);
        slot.sync_images(&device, &queue, &images, &uniforms, [160; 2], true);
        assert!(detail.ptr_eq(&Arc::downgrade(&slot.gpu_images[0]._texture)));
        uniforms.view_rot = Mat4::from_translation(Vec3::new(4., 0., 0.));
        slot.sync_images(&device, &queue, &images, &uniforms, [2048; 2], true);
        assert!(slot.gpu_images.is_empty());
        assert!(detail.upgrade().is_none());
        // A paper zoom over an inactive viewport uses the normal upload.
        uniforms.view_rot = Mat4::IDENTITY;
        slot.sync_images(&device, &queue, &images, &uniforms, [160; 2], false);
        assert_eq!(slot.gpu_images[0]._texture.width(), 2048);
        release_tile_cache();
    }


    #[test]
    fn ecw_levels_follow_both_projected_axes_and_device_pixels() {
        let mut model = photo([-0.5, -0.5, 0.5, 0.5]);
        let level = |size| first_mip(&model, Mat4::IDENTITY, DVec3::ZERO, size, 8192, false);
        assert_eq!(level([100, 100]), Some(3));
        assert_eq!(level([1200, 1200]), Some(2));
        assert_eq!(level([1200, 2400]), Some(1));
        assert_eq!(level([4000, 2400]), Some(0));
        model.height = 512;
        let rotated = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
        assert_eq!(
            first_mip(&model, rotated, DVec3::ZERO, [1000, 100], 8192, false),
            Some(0)
        );
    }

    #[test]
    fn ecw_culling_keeps_the_pan_margin_and_split_coordinates() {
        let x = 100_000_000.0;
        let model = photo([x, 0., x + 1., 1.]);
        let level = |dx| {
            first_mip(
                &model,
                Mat4::IDENTITY,
                DVec3::new(x + dx, 0., 0.),
                [600; 2],
                4096,
                false,
            )
        };
        assert_eq!(level(2.4), Some(3));
        assert_eq!(level(2.6), None);
        assert_eq!(level(-2.0), None);
        assert_eq!(level(0.5), Some(3));
    }

    #[test]
    fn ecw_fallbacks_preserve_detail() {
        let mut model = photo([0., 0., 1., 1.]);
        let perspective = glam::camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 10.0);
        let level = |m: &ImageModel, view, limit| first_mip(m, view, DVec3::ZERO, [100; 2], limit, false);
        assert_eq!(level(&model, perspective, 8192), Some(0));
        assert_eq!(level(&model, Mat4::IDENTITY, 2048), Some(0));
        model.corners[0][0] = f32::NAN;
        assert_eq!(level(&model, Mat4::IDENTITY, 8192), Some(0));
        model.corners[0][0] = 0.0;
        model.file_path = "tile.png".into();
        assert_eq!(level(&model, Mat4::IDENTITY, 8192), Some(0));
    }

    #[test]
    #[ignore = "requires a GPU adapter"]
    fn ecw_zoom_reuses_shared_tiles_and_releases_old_levels() {
        use super::super::{gpu_tests::test_device, Pipeline, Uniforms};
        let (device, queue) = test_device();
        let mut slot = Pipeline::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm);
        let mut image = photo([-1., -1., 1., 1.]);
        image.width = 1024;
        image.height = 1024;
        image.pixels = Arc::new(vec![255; 1024 * 1024 * 4]);
        let images = Arc::new(vec![image.clone(), image]);
        let mut uniforms: Uniforms = bytemuck::Zeroable::zeroed();
        uniforms.view_rot = Mat4::IDENTITY;
        slot.sync_images(&device, &queue, &images, &uniforms, [256; 2], false);
        let preview = &slot.gpu_images[0]._texture;
        assert_eq!(preview.width(), 512);
        assert!(Arc::ptr_eq(preview, &slot.gpu_images[1]._texture));
        let preview = Arc::downgrade(preview);
        let cached_pixels = || {
            TILES.with_borrow(|tiles| {
                let key = (
                    Arc::as_ptr(&images[0].pixels) as usize,
                    [0, 0, 1024, 1024],
                    1,
                );
                tiles[&key].preview.as_ref().unwrap()[0].2.as_ptr()
            })
        };
        let filtered = cached_pixels();
        let buffer = slot.gpu_images[0].vertex_buffer.clone();
        uniforms.view_rot = Mat4::from_translation(Vec3::new(0.1, 0., 0.));
        slot.sync_images(&device, &queue, &images, &uniforms, [256; 2], false);
        assert_eq!(buffer, slot.gpu_images[0].vertex_buffer);
        // Rebuild the draw list while only the first placement stays visible.
        let mut moved = images[1].clone();
        for corner in &mut moved.corners {
            corner[0] += 5.;
        }
        let shifted = Arc::new(vec![images[0].clone(), moved]);
        slot.sync_images(&device, &queue, &shifted, &uniforms, [256; 2], false);
        assert_eq!(slot.gpu_images.len(), 1);
        assert!(Arc::ptr_eq(
            &preview.upgrade().unwrap(),
            &slot.gpu_images[0]._texture
        ));
        slot.sync_images(&device, &queue, &images, &uniforms, [1024; 2], false);
        assert_eq!(slot.gpu_images[0]._texture.width(), 1024);
        assert!(preview.upgrade().is_none());
        let detail = Arc::downgrade(&slot.gpu_images[0]._texture);
        uniforms.view_rot = Mat4::from_translation(Vec3::new(4., 0., 0.));
        slot.sync_images(&device, &queue, &images, &uniforms, [1024; 2], false);
        assert!(slot.gpu_images.is_empty());
        assert!(detail.upgrade().is_none());
        assert_eq!(filtered, cached_pixels());
        uniforms.view_rot = Mat4::IDENTITY;
        slot.sync_images(&device, &queue, &images, &uniforms, [256; 2], false);
        assert_eq!(slot.gpu_images[0]._texture.width(), 512);
        assert_eq!(filtered, cached_pixels());
        release_tile_cache();
        assert_eq!(tile_cache_len(), 0);
    }

    /// Exercise the real GPU cache with two views holding the same raster.
    #[test]
    #[ignore = "requires a GPU adapter"]
    fn only_the_last_view_releases_a_large_raster_tile() {
        use iced::futures::executor::block_on;
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .expect("GPU adapter");
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .expect("GPU device");
        let image = ImageModel::from_rgba_rect(
            vec![0; 2048 * 1024 * 4],
            2048,
            1024,
            [0., 0., 2., 1.],
        )
        .unwrap();
        release_tile_cache();
        let get = || tile_texture(&device, &queue, &image, [0, 0, 2048, 1024], 0, "test");
        let a = get();
        let b = get();
        assert!(Arc::ptr_eq(&a, &b));
        let alive = Arc::downgrade(&a);
        drop(a);
        assert!(alive.upgrade().is_some());
        drop(b);
        assert!(alive.upgrade().is_none());
        release_tile_cache();
    }
}
